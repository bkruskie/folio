//! Windows Job Object limits for one child process.
//!
//! This is the only `unsafe` code in Folio: four Win32 calls with no safe wrapper that offers a
//! *hard* per-process memory limit (win32job 2.0.3 only sets the soft working-set size). Each call
//! is documented with why it is sound. Verified on Windows CI (`tests/limits.rs`).
#![allow(unsafe_code)]

use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_LIMIT_PROCESS_TIME,
};

use crate::Limits;

/// Owns a Job Object handle. Closing it (drop) kills the child if it is still running
/// (`KILL_ON_JOB_CLOSE`), so a child never outlives the request or Folio itself.
pub struct Job(HANDLE);

// The handle is an opaque kernel object reference; it may be used and closed from any thread.
unsafe impl Send for Job {}

impl Job {
    pub fn limit(child: &Child, limits: &Limits) -> Result<Self, String> {
        // SAFETY: both arguments may be null (default security, unnamed job). Returns a new handle
        // or null on failure, which we check.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(format!(
                "CreateJobObjectW failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let job = Job(handle);

        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | if limits.cpu_time == std::time::Duration::MAX {
                0 // long-lived child (supervised server): no CPU time limit
            } else {
                JOB_OBJECT_LIMIT_PROCESS_TIME
            }
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
        info.ProcessMemoryLimit = limits.memory_bytes;
        // 100-nanosecond units.
        info.BasicLimitInformation.PerProcessUserTimeLimit =
            i64::try_from(limits.cpu_time.as_nanos() / 100).unwrap_or(i64::MAX);
        // Exactly one process: the child may not start others.
        info.BasicLimitInformation.ActiveProcessLimit = 1;

        // SAFETY: `info` is a fully initialised JOBOBJECT_EXTENDED_LIMIT_INFORMATION that lives for
        // the duration of the call, and we pass its exact size with the matching class.
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(format!(
                "SetInformationJobObject failed: {}",
                std::io::Error::last_os_error()
            ));
        }

        // SAFETY: `child` is alive (we hold it), so its raw handle is a valid process handle for
        // the duration of this call; `job.0` is the valid job handle created above.
        let ok = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            return Err(format!(
                "AssignProcessToJobObject failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(job)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a handle we own and close exactly once.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

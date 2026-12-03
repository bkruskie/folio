//! Linux: a child dies with Folio.
//!
//! Windows does this with the Job Object (`KILL_ON_JOB_CLOSE`, see `job.rs`). On Linux the kernel's
//! parent-death signal does the same: the child is sent SIGKILL when the thread that started it
//! ends, including when Folio is killed. Without it a supervised model server outlives a
//! crashed or killed Folio and keeps its memory.
#![allow(unsafe_code)]

use std::os::unix::process::CommandExt;
use std::process::Command;

/// Arrange for the child started by `cmd` to be killed when the starting thread (and so
/// Folio) goes away. With `heap`, the child's data segment (heap and private writable mappings,
/// `RLIMIT_DATA`) is limited to that many bytes: an allocation past it fails in the child (a
/// decompression bomb stops there) instead of taking the computer's memory.
pub fn die_with_parent(cmd: &mut Command, heap: Option<usize>) {
    let parent = std::process::id() as libc::pid_t;
    let heap = heap.map(|h| h as libc::rlim_t);
    // SAFETY: the closure runs in the child between fork and exec, where only async-signal-safe
    // calls are allowed: prctl, setrlimit, getppid and _exit are. It touches no Rust allocations
    // or locks.
    unsafe {
        cmd.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if let Some(h) = heap {
                let lim = libc::rlimit {
                    rlim_cur: h,
                    rlim_max: h,
                };
                if libc::setrlimit(libc::RLIMIT_DATA, &lim) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            // If Folio already died before the signal was armed, do not start orphaned.
            if libc::getppid() != parent {
                libc::_exit(1);
            }
            Ok(())
        });
    }
}

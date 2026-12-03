//! Windows: one sandboxed run inside Folio's AppContainer (audit 2026-12, O2).
//!
//! An AppContainer is Windows' own sandbox for ordinary programs; making one needs no
//! administrator rights. A process started in it:
//!
//! * **has no network**: Folio grants it no capabilities, so it holds neither `internetClient`
//!   nor `privateNetworkClientServer`, and Windows refuses its connections to the internet, the
//!   local network and this computer's own loopback (127.0.0.1, ::1; only an administrator can
//!   exempt an AppContainer from that, by its name);
//! * **can write only where its SID is granted**: Folio grants it the run's own folder (and
//!   nothing else). Windows itself gives every AppContainer its own profile folder
//!   (`%LOCALAPPDATA%\Packages\folio.coderun`) and registry key; nothing outside the container
//!   runs from them. Everything else the student can write (their documents, start-up folder,
//!   registry Run keys) is refused;
//! * **reads only what allows "ALL APPLICATION PACKAGES" or its SID**: Windows' own folders and
//!   Program Files do. An interpreter installed elsewhere (python.org's default per-user install
//!   under `AppData\Local\Programs`) is made readable to this container by adding one read and
//!   execute entry for its SID to that folder (see [`grant_interpreter`]); the folder is
//!   otherwise unchanged. Interpreters whose files still cannot be read do not start inside the
//!   container; the caller then runs them without it and records that (`isolation: none`).
//!
//! Like Linux's Unix sockets, an AppContainer can still talk to local services that admit every
//! AppContainer (some named pipes and RPC endpoints); stated here, not claimed away.
//!
//! The process is started suspended, put in a Job Object (memory, CPU, one process, killed when
//! the job closes), then resumed, so it never runs a single instruction outside its limits. Only
//! its three standard handles are inherited (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`).
#![allow(unsafe_code)]

use std::ffi::{c_void, OsStr};
use std::fs::File;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::{
    GetNamedSecurityInfoW, SetEntriesInAclW, SetNamedSecurityInfoW, EXPLICIT_ACCESS_W, GRANT_ACCESS,
    NO_MULTIPLE_TRUSTEE, SE_FILE_OBJECT, TRUSTEE_IS_SID, TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
};
use windows_sys::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeriveAppContainerSidFromAppContainerName,
};
use windows_sys::Win32::Security::{
    EqualSid, FreeSid, GetAce, ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    PSID, SECURITY_ATTRIBUTES, SECURITY_CAPABILITIES, SUB_CONTAINERS_AND_OBJECTS_INHERIT,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetExitCodeProcess, InitializeProcThreadAttributeList,
    ResumeThread, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject, CREATE_NO_WINDOW,
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, PROCESS_INFORMATION,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, STARTF_USESTDHANDLES,
    STARTUPINFOEXW,
};

use crate::job::Job;
use crate::Limits;

/// The container's name (one for all of Folio's runs).
const NAME: &str = "folio.coderun";
/// `HRESULT_FROM_WIN32(ERROR_ALREADY_EXISTS)`: the profile was made on an earlier run.
const ALREADY_EXISTS: i32 = 0x8007_00B7_u32 as i32;
/// File rights (winnt.h): everything, for the run's folder.
const FILE_ALL_ACCESS: u32 = 0x001F_01FF;
/// `FILE_GENERIC_READ | FILE_GENERIC_EXECUTE`, for an interpreter's folder.
const FILE_READ_EXECUTE: u32 = 0x0012_0089 | 0x0012_00A0;
/// `ACCESS_ALLOWED_ACE_TYPE`.
const ACCESS_ALLOWED: u8 = 0;

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

/// The container's SID (freed on drop).
pub struct ContainerSid(PSID);

impl Drop for ContainerSid {
    fn drop(&mut self) {
        // SAFETY: the SID was allocated by CreateAppContainerProfile or
        // DeriveAppContainerSidFromAppContainerName, which document FreeSid; freed once.
        unsafe {
            FreeSid(self.0);
        }
    }
}

/// Folio's AppContainer: made on first use (per Windows user), found afterwards. Made by one
/// thread at a time: concurrent first calls can fail with `E_UNEXPECTED`.
pub fn container() -> Result<ContainerSid, String> {
    static MADE: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let name = wide(OsStr::new(NAME));
    if *made {
        return derive(&name);
    }
    let display = wide(OsStr::new("Folio code runs"));
    let about = wide(OsStr::new(
        "Runs a student's code with no network; it may write only in its own run folder.",
    ));
    let mut sid: PSID = null_mut();
    // SAFETY: three valid NUL-terminated strings that outlive the call; no capabilities (null,
    // 0); `sid` receives a SID we free in ContainerSid's drop.
    let hr = unsafe {
        CreateAppContainerProfile(
            name.as_ptr(),
            display.as_ptr(),
            about.as_ptr(),
            null(),
            0,
            &mut sid,
        )
    };
    if hr >= 0 && !sid.is_null() {
        *made = true;
        return Ok(ContainerSid(sid));
    }
    if hr != ALREADY_EXISTS {
        return Err(format!("CreateAppContainerProfile failed ({hr:#010x})"));
    }
    *made = true;
    derive(&name)
}

fn derive(name: &[u16]) -> Result<ContainerSid, String> {
    let mut sid: PSID = null_mut();
    // SAFETY: the name is a valid NUL-terminated string; `sid` receives a SID freed on drop.
    let hr = unsafe { DeriveAppContainerSidFromAppContainerName(name.as_ptr(), &mut sid) };
    if hr >= 0 && !sid.is_null() {
        Ok(ContainerSid(sid))
    } else {
        Err(format!(
            "DeriveAppContainerSidFromAppContainerName failed ({hr:#010x})"
        ))
    }
}

/// Frees memory LocalAlloc'd by the security functions.
struct Local(*mut c_void);
impl Drop for Local {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the pointer came from GetNamedSecurityInfoW / SetEntriesInAclW, which
            // document LocalFree; freed once.
            unsafe {
                LocalFree(self.0);
            }
        }
    }
}

/// Does this DACL already allow `sid` at least `access`?
fn allows(acl: *const ACL, sid: PSID, access: u32) -> bool {
    if acl.is_null() {
        return false;
    }
    // SAFETY: `acl` is a valid DACL returned by GetNamedSecurityInfoW and alive (its security
    // descriptor is held by the caller); GetAce returns pointers into it; every ACE starts with
    // ACE_HEADER, and an ACCESS_ALLOWED ACE's SID starts at `SidStart`.
    unsafe {
        for i in 0..u32::from((*acl).AceCount) {
            let mut ace: *mut c_void = null_mut();
            if GetAce(acl, i, &mut ace) == 0 || ace.is_null() {
                continue;
            }
            let a = ace.cast::<ACCESS_ALLOWED_ACE>();
            if (*a).Header.AceType == ACCESS_ALLOWED
                && (*a).Mask & access == access
                && EqualSid((&raw const (*a).SidStart).cast_mut().cast(), sid) != 0
            {
                return true;
            }
        }
    }
    false
}

/// Give the container `access` to `dir` and everything beneath it (an inheritable entry),
/// unless it already has it. Windows applies the entry to what is already inside.
fn grant(dir: &Path, sid: &ContainerSid, access: u32) -> Result<(), String> {
    let path = wide(dir.as_os_str());
    let mut dacl: *mut ACL = null_mut();
    let mut sd: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: `path` is NUL-terminated and outlives the call; the out pointers are valid; the
    // returned descriptor (which holds `dacl`) is freed by `_sd`.
    let e = unsafe {
        GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut dacl,
            null_mut(),
            &mut sd,
        )
    };
    let _sd = Local(sd);
    if e != 0 {
        return Err(format!("could not read the folder's permissions (error {e})"));
    }
    if allows(dacl, sid.0, access) {
        return Ok(());
    }
    let entry = EXPLICIT_ACCESS_W {
        grfAccessPermissions: access,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: SUB_CONTAINERS_AND_OBJECTS_INHERIT,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_WELL_KNOWN_GROUP,
            ptstrName: sid.0.cast(),
        },
    };
    let mut new: *mut ACL = null_mut();
    // SAFETY: one valid entry whose SID outlives the call; `dacl` is the folder's current DACL
    // (or null); `new` receives a LocalAlloc'd ACL freed by `_new`.
    let e = unsafe { SetEntriesInAclW(1, &entry, dacl, &mut new) };
    let _new = Local(new.cast());
    if e != 0 {
        return Err(format!("could not add the sandbox's permission (error {e})"));
    }
    // SAFETY: `path` as above; `new` is a valid ACL; owner, group and SACL are left unchanged.
    let e = unsafe {
        SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            new,
            null(),
        )
    };
    if e != 0 {
        return Err(format!("could not change the folder's permissions (error {e})"));
    }
    Ok(())
}

/// Let the container write in the run's own folder (a fresh folder Folio made for this run).
pub fn grant_run_folder(dir: &Path, sid: &ContainerSid) -> Result<(), String> {
    grant(dir, sid, FILE_ALL_ACCESS)
}

/// Let the container read and run an interpreter installed outside Windows' and Program Files'
/// folders (which every AppContainer may already read): its own folder, and for a program in
/// a `Scripts` or `bin` folder the folder above (where its libraries are). Only read and execute
/// are granted, only to this container. Failures are ignored: the run then fails to start in
/// the container, and the caller says so.
pub fn grant_interpreter(program: &Path, sid: &ContainerSid) {
    let Some(dir) = program.parent() else { return };
    let readable_already = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|v| v.to_string_lossy().to_lowercase())
        .filter(|v| !v.is_empty())
        .any(|root| dir.to_string_lossy().to_lowercase().starts_with(&root));
    if readable_already {
        return;
    }
    let _ = grant(dir, sid, FILE_READ_EXECUTE);
    let named = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if named == "scripts" || named == "bin" {
        if let Some(up) = dir.parent() {
            let _ = grant(up, sid, FILE_READ_EXECUTE);
        }
    }
}

/// A handle closed on drop unless taken.
struct Owned(HANDLE);
impl Owned {
    fn take(mut self) -> HANDLE {
        std::mem::replace(&mut self.0, null_mut())
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle this module created and still owns; closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// An anonymous pipe; both ends inheritable (the caller makes its own end not inheritable).
fn pipe() -> Result<(Owned, Owned), String> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let (mut r, mut w): (HANDLE, HANDLE) = (null_mut(), null_mut());
    // SAFETY: valid out pointers and attributes for the duration of the call.
    if unsafe { CreatePipe(&mut r, &mut w, &sa, 0) } == 0 {
        return Err(format!(
            "could not create a pipe: {}",
            std::io::Error::last_os_error()
        ));
    }
    Ok((Owned(r), Owned(w)))
}

fn keep_to_ourselves(h: &Owned) -> Result<(), String> {
    // SAFETY: `h.0` is a valid handle we own.
    if unsafe { SetHandleInformation(h.0, HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err("could not set up the run's pipes".into());
    }
    Ok(())
}

/// One argument quoted as Windows' C runtime reads it back (the rules std uses): quotes around
/// anything empty or holding a space, tab or quote; backslashes doubled before a quote.
pub fn quote(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    out.extend(std::iter::repeat_n('\\', backslashes));
    out.push('"');
}

/// The environment block: `KEY=value\0…\0`, sorted (case-insensitively), as Windows expects.
fn env_block(env: &[(String, String)]) -> Vec<u16> {
    let mut vars: Vec<&(String, String)> = env.iter().collect();
    vars.sort_by_key(|(k, _)| k.to_uppercase());
    let mut b: Vec<u16> = Vec::new();
    for (k, v) in vars {
        b.extend(OsStr::new(&format!("{k}={v}")).encode_wide());
        b.push(0);
    }
    if b.is_empty() {
        b.push(0);
    }
    b.push(0);
    b
}

/// A run started inside the container.
pub struct Contained {
    process: HANDLE,
    job: Job,
    pub stdin: Option<File>,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

// The handles are kernel object references usable from any thread.
unsafe impl Send for Contained {}

impl Contained {
    /// `Some(exit code)` once it has ended.
    pub fn poll(&mut self) -> std::io::Result<Option<i32>> {
        // SAFETY: `self.process` is our open process handle; a zero timeout only polls.
        if unsafe { WaitForSingleObject(self.process, 0) } != WAIT_OBJECT_0 {
            return Ok(None);
        }
        let mut code = 0u32;
        // SAFETY: as above; `code` is a valid out pointer.
        if unsafe { GetExitCodeProcess(self.process, &mut code) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Some(code as i32))
    }

    /// Stop it and everything it started (the whole job).
    pub fn kill(&mut self) {
        self.job.terminate();
        // SAFETY: our open process handle; waiting at most 5 s for it to be gone.
        unsafe {
            TerminateProcess(self.process, 1);
            WaitForSingleObject(self.process, 5_000);
        }
    }
}

impl Drop for Contained {
    fn drop(&mut self) {
        self.job.terminate();
        // SAFETY: our process handle, closed once.
        unsafe {
            CloseHandle(self.process);
        }
    }
}

/// Start `program` inside the container, suspended, in its job, then let it run.
pub fn spawn(
    program: &Path,
    args: &[String],
    cwd: &Path,
    env: &[(String, String)],
    sid: &ContainerSid,
    limits: &Limits,
) -> Result<Contained, String> {
    let (in_r, in_w) = pipe()?;
    let (out_r, out_w) = pipe()?;
    let (err_r, err_w) = pipe()?;
    for ours in [&in_w, &out_r, &err_r] {
        keep_to_ourselves(ours)?;
    }

    // Two attributes: the container, and the handles the child may inherit (only its three).
    let mut size = 0usize;
    // SAFETY: a size query with a null list, as documented; it fails with
    // ERROR_INSUFFICIENT_BUFFER and fills `size`.
    unsafe {
        InitializeProcThreadAttributeList(null_mut(), 2, 0, &mut size);
    }
    let mut buf: Vec<usize> = vec![0; size.div_ceil(std::mem::size_of::<usize>()).max(1)];
    let list = buf.as_mut_ptr().cast::<c_void>();
    // SAFETY: `buf` is at least `size` bytes, pointer-aligned, and outlives every use of `list`
    // (the guard below deletes the list before `buf` is dropped).
    if unsafe { InitializeProcThreadAttributeList(list, 2, 0, &mut size) } == 0 {
        return Err("could not prepare the sandbox's start-up attributes".into());
    }
    struct ListGuard(*mut c_void);
    impl Drop for ListGuard {
        fn drop(&mut self) {
            // SAFETY: a list initialised above, deleted once, before its buffer is freed.
            unsafe { DeleteProcThreadAttributeList(self.0) }
        }
    }
    let _list = ListGuard(list);
    let caps = SECURITY_CAPABILITIES {
        AppContainerSid: sid.0,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let inherit: [HANDLE; 3] = [in_r.0, out_w.0, err_w.0];
    // SAFETY: `caps` and `inherit` live until after CreateProcessW below; sizes are exact.
    let ok = unsafe {
        UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&raw const caps).cast(),
            std::mem::size_of::<SECURITY_CAPABILITIES>(),
            null_mut(),
            null(),
        ) != 0
            && UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                inherit.as_ptr().cast(),
                std::mem::size_of_val(&inherit),
                null_mut(),
                null(),
            ) != 0
    };
    if !ok {
        return Err("could not set the sandbox's start-up attributes".into());
    }

    let mut si = STARTUPINFOEXW::default();
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = in_r.0;
    si.StartupInfo.hStdOutput = out_w.0;
    si.StartupInfo.hStdError = err_w.0;
    si.lpAttributeList = list;

    let app = wide(program.as_os_str());
    let mut line = String::new();
    quote(&program.to_string_lossy(), &mut line);
    for a in args {
        line.push(' ');
        quote(a, &mut line);
    }
    let mut line: Vec<u16> = OsStr::new(&line).encode_wide().chain(Some(0)).collect();
    let block = env_block(env);
    let dir = wide(cwd.as_os_str());
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: every pointer is valid and outlives the call (`app`, `line` (mutable, as the API
    // requires), `block`, `dir`, `si` with its attribute list, `pi`); handles are inherited only
    // as the handle list allows.
    let ok = unsafe {
        CreateProcessW(
            app.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            block.as_ptr().cast(),
            dir.as_ptr(),
            (&raw const si).cast(),
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(format!(
            "{} could not start inside the sandbox: {}",
            program.display(),
            std::io::Error::last_os_error()
        ));
    }
    let process = Owned(pi.hProcess);
    let thread = Owned(pi.hThread);
    let job = match Job::limit_process(process.0, limits) {
        Ok(j) => j,
        Err(e) => {
            // SAFETY: the suspended process we just created; stopped before it ran.
            unsafe {
                TerminateProcess(process.0, 1);
            }
            return Err(format!("could not apply limits: {e}"));
        }
    };
    // SAFETY: the primary thread of the process we created suspended.
    if unsafe { ResumeThread(thread.0) } == u32::MAX {
        job.terminate();
        return Err("could not start the run".into());
    }
    drop(thread);
    // The child's ends are closed here, so our reads see end-of-file when it exits.
    drop((in_r, out_w, err_w));
    // SAFETY: each handle is a pipe end we own and hand over to a File exactly once.
    let file = |h: Owned| unsafe { File::from_raw_handle(h.take()) };
    Ok(Contained {
        process: process.take(),
        job,
        stdin: Some(file(in_w)),
        stdout: Some(file(out_r)),
        stderr: Some(file(err_r)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_reads_them() {
        let q = |a: &str| {
            let mut s = String::new();
            quote(a, &mut s);
            s
        };
        assert_eq!(q("plain"), "plain");
        assert_eq!(q(""), "\"\"");
        assert_eq!(q("two words"), "\"two words\"");
        assert_eq!(q(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(q(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(q(r"C:\no\space"), r"C:\no\space");
    }

    #[test]
    fn the_environment_block_is_sorted_and_double_terminated() {
        let b = env_block(&[("b".into(), "2".into()), ("A".into(), "1".into())]);
        let s = String::from_utf16_lossy(&b);
        assert_eq!(s, "A=1\0b=2\0\0");
        assert_eq!(String::from_utf16_lossy(&env_block(&[])), "\0\0");
    }
}

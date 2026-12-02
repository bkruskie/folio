//! # Running the student's code: a sandboxed child process
//!
//! Folio runs code blocks (Python, R, Julia, Node) and Lean checks with the interpreter already
//! installed on the student's computer, never one it downloads. Each run is one child process:
//!
//! * **No network.** Linux: the child gets its own, empty network namespace before it starts
//!   (only a loopback device, down), via an unprivileged user namespace when Folio is not root.
//!   macOS: the child runs under `sandbox-exec` with a profile that denies all network access.
//!   Windows: no per-process network isolation is available to an ordinary program; the run is
//!   marked "not isolated". Either way the environment is cleared (no proxy variables survive).
//!   [`Network::Required`] (Folio's strict isolation setting) refuses to start a run whose
//!   isolation cannot be put in place, and says so; [`Network::BestEffort`] runs it and reports
//!   [`Isolation::None`]. What was in place is always reported, never assumed.
//! * **Limits.** Wall-clock time (all platforms); CPU time, address space, size of files written
//!   and no core files (`setrlimit`, Linux and macOS — macOS does not enforce the memory limit);
//!   Windows: the Job Object's memory and CPU limits. Output: each stream is cut at
//!   `max_output_bytes` and the run stopped, keeping what was written.
//! * **Killable.** The child leads its own process group; a timeout, an output flood or the
//!   student's Stop kills the whole group, including anything it started.
//! * **Where it runs.** The caller chooses the working directory (the project's scratch area)
//!   and the few environment variables the interpreter needs.

#![allow(unsafe_code)]

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Whether network isolation must be in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    /// Refuse to run without it (strict isolation).
    Required,
    /// Use it where the computer allows; report when it was not in place.
    BestEffort,
}

/// What kept the run off the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    /// Linux: its own empty network namespace.
    NetworkNamespace,
    /// macOS: `sandbox-exec` with network access denied.
    SandboxProfile,
    /// Nothing: the run could reach the network if the code tried.
    None,
}

impl Isolation {
    pub fn as_str(self) -> &'static str {
        match self {
            Isolation::NetworkNamespace => "network_namespace",
            Isolation::SandboxProfile => "sandbox_profile",
            Isolation::None => "none",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxLimits {
    pub wall_time: Duration,
    pub cpu_time: Duration,
    pub memory_bytes: u64,
    /// Per stream (stdout, stderr).
    pub max_output_bytes: usize,
    /// Largest file the code may write.
    pub max_file_bytes: u64,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            wall_time: Duration::from_secs(60),
            cpu_time: Duration::from_secs(60),
            memory_bytes: 2 * 1024 * 1024 * 1024,
            max_output_bytes: 1024 * 1024,
            max_file_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The whole environment of the child (nothing else is inherited).
    pub env: Vec<(String, String)>,
    pub stdin: Vec<u8>,
    pub limits: SandboxLimits,
    pub network: Network,
}

/// How the run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Exited(i32),
    /// Stopped by a signal (Unix): SIGXCPU is the CPU limit, SIGXFSZ the file-size limit.
    Signalled(i32),
    TimedOut,
    OutputLimit,
    Cancelled,
}

impl Ended {
    pub fn as_str(self) -> String {
        match self {
            Ended::Exited(c) => format!("exited:{c}"),
            Ended::Signalled(s) => format!("signal:{s}"),
            Ended::TimedOut => "timed_out".into(),
            Ended::OutputLimit => "output_limit".into(),
            Ended::Cancelled => "cancelled".into(),
        }
    }
    /// In words, for the student.
    pub fn describe(self) -> String {
        match self {
            Ended::Exited(0) => "Finished.".into(),
            Ended::Exited(c) => format!("Stopped with an error (exit code {c})."),
            Ended::Signalled(24) => "Stopped: it used more than its CPU time.".into(),
            Ended::Signalled(25) => "Stopped: it tried to write a file larger than allowed.".into(),
            Ended::Signalled(9) => "Stopped: it was killed (often: it used more memory than allowed).".into(),
            Ended::Signalled(s) => format!("Stopped by signal {s}."),
            Ended::TimedOut => "Stopped: it ran longer than allowed.".into(),
            Ended::OutputLimit => {
                "Stopped: it printed more than allowed; what it printed first is kept.".into()
            }
            Ended::Cancelled => "Stopped by you.".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxOutcome {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub ended: Ended,
    pub isolation: Isolation,
    pub wall: Duration,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SandboxError {
    #[error("could not start {0}")]
    Spawn(String),
    /// Strict isolation is on and this computer would not let Folio cut the run off the network.
    #[error("network isolation could not be put in place: {0}")]
    NoIsolation(String),
}

/// Whether this computer will actually isolate a run from the network. On Linux this is found
/// out once by starting a tiny run under required isolation: some systems (e.g. Ubuntu 24.04's
/// AppArmor policy, many CI runners) allow user namespaces to be created but not used to make a
/// network namespace, so the kernel setting alone can't tell.
pub fn isolation_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        static PROBED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *PROBED.get_or_init(|| {
            let Some(truth) = ["/bin/true", "/usr/bin/true"]
                .into_iter()
                .map(std::path::PathBuf::from)
                .find(|p| p.exists())
            else {
                return false;
            };
            let spec = SandboxSpec {
                program: truth,
                args: Vec::new(),
                cwd: std::env::temp_dir(),
                env: Vec::new(),
                stdin: Vec::new(),
                limits: SandboxLimits {
                    wall_time: Duration::from_secs(5),
                    ..SandboxLimits::default()
                },
                network: Network::Required,
            };
            matches!(
                run_sandboxed(&spec, &AtomicBool::new(false)),
                Ok(o) if o.isolation == Isolation::NetworkNamespace
            )
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        cfg!(target_os = "macos") && std::path::Path::new(SANDBOX_EXEC).exists()
    }
}

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const SANDBOX_EXEC: &str = "/nonexistent/sandbox-exec";

/// Sentinel errno for "isolation required but not possible" from the child before exec.
#[cfg(unix)]
const NO_ISOLATION_ERRNO: i32 = libc::ENOTSUP;

/// Run one program under the sandbox. `cancel` stops it (and everything it started) at once.
pub fn run_sandboxed(spec: &SandboxSpec, cancel: &AtomicBool) -> Result<SandboxOutcome, SandboxError> {
    let started = Instant::now();
    let (mut cmd, planned) = command(spec)?;
    cmd.current_dir(&spec.cwd)
        .env_clear()
        .envs(spec.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    let report = linux::prepare(&mut cmd, spec)?;
    #[cfg(target_os = "macos")]
    unix_limits(&mut cmd, &spec.limits);

    let spawned = cmd.spawn();
    #[cfg(target_os = "linux")]
    let isolated = report.read_after_spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            #[cfg(unix)]
            if e.raw_os_error() == Some(NO_ISOLATION_ERRNO) {
                return Err(SandboxError::NoIsolation(
                    "this computer does not allow Folio to give the run its own network namespace \
                     (unprivileged user namespaces are turned off)"
                        .into(),
                ));
            }
            return Err(SandboxError::Spawn(format!("{}: {e}", spec.program.display())));
        }
    };
    #[cfg(target_os = "linux")]
    let isolation = {
        let _ = planned;
        if isolated {
            Isolation::NetworkNamespace
        } else {
            Isolation::None
        }
    };
    #[cfg(not(target_os = "linux"))]
    let isolation = planned;

    #[cfg(windows)]
    let _job = {
        let l = crate::Limits {
            memory_bytes: spec.limits.memory_bytes as usize,
            cpu_time: spec.limits.cpu_time,
            wall_time: spec.limits.wall_time,
            max_output_bytes: spec.limits.max_output_bytes,
        };
        match crate::job::Job::limit(&child, &l) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(SandboxError::Spawn(format!("could not apply limits: {e}")));
            }
        }
    };

    let stdin = child.stdin.take();
    let input = spec.stdin.clone();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        if let Some(mut s) = stdin {
            let _ = s.write_all(&input);
        }
    });
    let max = spec.limits.max_output_bytes;
    let out = child.stdout.take().map(|s| reader(s, max));
    let err = child.stderr.take().map(|s| reader(s, max));
    let deadline = started + spec.limits.wall_time;
    let pid = child.id();
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break exit_of(status),
            Ok(None) => {}
            Err(e) => {
                kill_tree(&mut child, pid);
                return Err(SandboxError::Spawn(e.to_string()));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            kill_tree(&mut child, pid);
            break Ended::Cancelled;
        }
        if out.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst))
            || err.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst))
        {
            kill_tree(&mut child, pid);
            break Ended::OutputLimit;
        }
        if Instant::now() >= deadline {
            kill_tree(&mut child, pid);
            break Ended::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // A flood can end the child (a closed pipe) before the loop sees the flag.
    let flooded = out.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst))
        || err.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst));
    let ended = if flooded && matches!(ended, Ended::Exited(_) | Ended::Signalled(_)) {
        Ended::OutputLimit
    } else {
        ended
    };
    // Anything the child started is stopped with it, even when the child itself ended.
    #[cfg(unix)]
    kill_group(pid);
    let _ = writer.join();
    let stdout = out.map(|r| r.0.join().unwrap_or_default()).unwrap_or_default();
    let stderr = err.map(|r| r.0.join().unwrap_or_default()).unwrap_or_default();
    Ok(SandboxOutcome {
        stdout,
        stderr,
        ended,
        isolation,
        wall: started.elapsed(),
    })
}

/// The command to spawn and the isolation it will have (Linux decides in the child).
fn command(spec: &SandboxSpec) -> Result<(Command, Isolation), SandboxError> {
    #[cfg(target_os = "macos")]
    {
        if std::path::Path::new(SANDBOX_EXEC).exists() {
            let mut c = Command::new(SANDBOX_EXEC);
            c.arg("-p")
                .arg("(version 1)(allow default)(deny network*)")
                .arg(&spec.program)
                .args(&spec.args);
            return Ok((c, Isolation::SandboxProfile));
        }
    }
    #[cfg(not(target_os = "linux"))]
    if spec.network == Network::Required {
        return Err(SandboxError::NoIsolation(if cfg!(windows) {
            "Windows gives an ordinary program no way to keep one process off the network".into()
        } else {
            "sandbox-exec is not available on this computer".into()
        }));
    }
    let mut c = Command::new(&spec.program);
    c.args(&spec.args);
    Ok((c, Isolation::None))
}

fn exit_of(status: std::process::ExitStatus) -> Ended {
    if let Some(c) = status.code() {
        return Ended::Exited(c);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(s) = status.signal() {
            return Ended::Signalled(s);
        }
    }
    Ended::Exited(-1)
}

type Captured = (std::thread::JoinHandle<Vec<u8>>, std::sync::Arc<AtomicBool>);

/// Read a pipe on its own thread, keeping at most `max` bytes and flagging when more came.
fn reader(mut src: impl Read + Send + 'static, max: usize) -> Captured {
    let flag = std::sync::Arc::new(AtomicBool::new(false));
    let f = flag.clone();
    let h = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        loop {
            match src.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = max.saturating_sub(bytes.len());
                    bytes.extend_from_slice(&buf[..n.min(room)]);
                    if n > room {
                        f.store(true, Ordering::SeqCst);
                        break;
                    }
                }
            }
        }
        bytes
    });
    (h, flag)
}

fn kill_tree(child: &mut std::process::Child, pid: u32) {
    #[cfg(unix)]
    kill_group(pid);
    let _ = pid;
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn kill_group(pid: u32) {
    // SAFETY: kill(2) with a negative pid signals the process group the child leads (it was
    // made its own group leader before exec); no memory is shared.
    unsafe {
        libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
    }
}

/// CPU, memory, file size and core limits, set in the child before exec; its own process group.
#[cfg(unix)]
fn unix_limits(cmd: &mut Command, l: &SandboxLimits) {
    use std::os::unix::process::CommandExt;
    let cpu = l.cpu_time.as_secs().max(1) as libc::rlim_t;
    #[cfg(not(target_os = "macos"))]
    let mem = l.memory_bytes as libc::rlim_t;
    let fsize = l.max_file_bytes as libc::rlim_t;
    cmd.process_group(0);
    // SAFETY: runs between fork and exec; setrlimit is async-signal-safe and the closure uses
    // only the integers it captured.
    unsafe {
        cmd.pre_exec(move || {
            let set = |res, cur: libc::rlim_t, max: libc::rlim_t| {
                let lim = libc::rlimit {
                    rlim_cur: cur,
                    rlim_max: max,
                };
                if libc::setrlimit(res, &lim) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            };
            set(libc::RLIMIT_CPU, cpu, cpu.saturating_add(1))?;
            // macOS accepts but does not enforce an address-space limit; it is not set there.
            #[cfg(not(target_os = "macos"))]
            set(libc::RLIMIT_AS, mem, mem)?;
            set(libc::RLIMIT_FSIZE, fsize, fsize)?;
            set(libc::RLIMIT_CORE, 0, 0)?;
            Ok(())
        });
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::ffi::CString;
    use std::os::unix::process::CommandExt;

    /// The child tells the parent, over a close-on-exec pipe, whether its network namespace
    /// was put in place ('1') or not ('0').
    pub struct Report {
        read_fd: libc::c_int,
        write_fd: libc::c_int,
    }

    impl Report {
        pub fn read_after_spawn(&self) -> bool {
            // SAFETY: both fds are ours (pipe2 below). The write end is closed in this process so
            // the read sees end-of-file once the child has exec'd or exited.
            unsafe {
                libc::close(self.write_fd);
                let mut b = [0u8; 1];
                let n = libc::read(self.read_fd, b.as_mut_ptr().cast(), 1);
                libc::close(self.read_fd);
                n == 1 && b[0] == b'1'
            }
        }
    }

    pub fn prepare(cmd: &mut Command, spec: &SandboxSpec) -> Result<Report, SandboxError> {
        unix_limits(cmd, &spec.limits);
        crate::pdeath::die_with_parent(cmd);
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: fds is a valid array of two ints for pipe2 to fill.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(SandboxError::Spawn("could not create a pipe".into()));
        }
        let (read_fd, write_fd) = (fds[0], fds[1]);
        let required = spec.network == Network::Required;
        // Prepared before fork: nothing may allocate between fork and exec.
        // SAFETY: getuid/getgid cannot fail.
        let (uid, gid) = unsafe { (libc::getuid(), libc::getgid()) };
        let uid_map = format!("{uid} {uid} 1");
        let gid_map = format!("{gid} {gid} 1");
        let paths = (
            CString::new("/proc/self/setgroups").unwrap_or_default(),
            CString::new("/proc/self/uid_map").unwrap_or_default(),
            CString::new("/proc/self/gid_map").unwrap_or_default(),
        );
        // SAFETY: the closure runs in the child between fork and exec. It calls only
        // async-signal-safe functions (unshare, open, write, close) on buffers allocated before
        // the fork, and allocates nothing itself.
        unsafe {
            cmd.pre_exec(move || {
                let write_file = |path: &CString, data: &[u8]| -> bool {
                    let fd = libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC);
                    if fd < 0 {
                        return false;
                    }
                    let n = libc::write(fd, data.as_ptr().cast(), data.len());
                    libc::close(fd);
                    n == data.len() as isize
                };
                // Root may create a network namespace directly; anyone else needs a user
                // namespace of their own first, mapping their own ids.
                let mut ok = libc::unshare(libc::CLONE_NEWNET) == 0;
                if !ok && libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) == 0 {
                    ok = write_file(&paths.0, b"deny")
                        && write_file(&paths.1, uid_map.as_bytes())
                        && write_file(&paths.2, gid_map.as_bytes());
                }
                let b: [u8; 1] = [if ok { b'1' } else { b'0' }];
                libc::write(write_fd, b.as_ptr().cast(), 1);
                if !ok && required {
                    return Err(std::io::Error::from_raw_os_error(NO_ISOLATION_ERRNO));
                }
                Ok(())
            });
        }
        Ok(Report { read_fd, write_fd })
    }
}

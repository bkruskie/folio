//! # Running the student's code: a sandboxed child process
//!
//! Folio runs code blocks (Python, R, Julia, Node) and Lean checks with the interpreter already
//! installed on the student's computer, never one it downloads. Each run is one child process:
//!
//! * **No network.** Linux: the child gets its own, empty network namespace before it starts
//!   (only a loopback device, down), via an unprivileged user namespace when Folio is not root.
//!   Where the computer refuses that (Ubuntu 24.04's AppArmor policy, many CI runners), a
//!   seccomp-BPF system-call filter is installed instead, which needs no privileges: every
//!   `socket`/`socketpair` call except for Unix-domain sockets fails with `EACCES` (so 127.0.0.1
//!   is unreachable too), io_uring is unavailable, and taking another process's sockets
//!   (`pidfd_getfd`, `ptrace`, `process_vm_writev`) is refused; a system call from another ABI
//!   (32-bit `socketcall`, x32) kills the run. See ADR-0049.
//!   macOS: the child runs under `sandbox-exec` with a profile that denies all network access.
//!   Windows: the child runs inside Folio's AppContainer with no capabilities (no internet, no
//!   local network, no loopback; `appcontainer.rs`), when the caller made the run's folder
//!   ([`SandboxSpec::own_folder`]); otherwise it is marked "not isolated". Either way the
//!   environment is cleared (no proxy variables survive).
//!   [`Network::Required`] (Folio's strict isolation setting) refuses to start a run whose
//!   isolation cannot be put in place, and says so; [`Network::BestEffort`] runs it and reports
//!   [`Isolation::None`]. What was in place is always reported, never assumed.
//! * **Limits.** Wall-clock time (all platforms); CPU time, address space, size of files written
//!   and no core files (`setrlimit`, Linux and macOS — macOS does not enforce the memory limit);
//!   Windows: the Job Object's memory and CPU limits. Output: each stream is cut at
//!   `max_output_bytes` and the run stopped, keeping what was written.
//! * **Killable.** The child leads its own process group; a timeout, an output flood or the
//!   student's Stop kills the whole group, including anything it started.
//! * **Writes only in its folder** (audit 2026-12, O1–O2): Linux with Landlock; macOS through
//!   the same `sandbox-exec` profile (`deny file-write*` except beneath the run's folder and a
//!   few devices); Windows inside the AppContainer (the run's folder is the only place granted
//!   to it). Reported as [`SandboxOutcome::files_confined`], never assumed.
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
    /// Linux: a seccomp-BPF filter refusing every socket except Unix-domain ones.
    SyscallFilter,
    /// macOS: `sandbox-exec` with network access denied.
    SandboxProfile,
    /// Windows: Folio's AppContainer, granted no network capability.
    AppContainer,
    /// Nothing: the run could reach the network if the code tried.
    None,
}

impl Isolation {
    pub fn as_str(self) -> &'static str {
        match self {
            Isolation::NetworkNamespace => "network_namespace",
            Isolation::SyscallFilter => "syscall_filter",
            Isolation::SandboxProfile => "sandbox_profile",
            Isolation::AppContainer => "app_container",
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
    /// `cwd` is a fresh folder made for this run alone. Windows needs this to run it inside the
    /// AppContainer, because the folder's permissions are changed to let the container write
    /// there (a folder that is not the run's own, such as a Lean project, is never changed). On
    /// Linux and macOS writes are confined to `cwd` either way.
    pub own_folder: bool,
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
    /// The run could write only inside its working directory: Linux with Landlock (and
    /// `/dev/null`, `/dev/shm`); macOS under the `sandbox-exec` profile (and `/dev/null`, a few
    /// other devices); Windows inside the AppContainer (and the container's own profile folder,
    /// which Windows gives every AppContainer). Reading and running programs are unaffected.
    /// False where none was in place (Linux before 5.13; macOS without `sandbox-exec`; Windows
    /// outside the container).
    pub files_confined: bool,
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

/// Whether runs on this computer can be confined to writing inside their own folder: Linux with
/// Landlock (5.13 or later), macOS with `sandbox-exec`, Windows when the AppContainer works.
/// Elsewhere a run may write wherever the student can.
pub fn files_confinement_supported() -> bool {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: the version query passes no pointer the kernel reads.
        unsafe {
            libc::syscall(
                libc::SYS_landlock_create_ruleset,
                std::ptr::null::<u8>(),
                0usize,
                1u32,
            ) >= 1
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        isolation_method().is_some()
    }
}

/// Whether this computer will actually isolate a run from the network. On Linux this is found
/// out once per method by starting a tiny run under required isolation: some systems (e.g.
/// Ubuntu 24.04's AppArmor policy, many CI runners) allow user namespaces to be created but not
/// used to make a network namespace, so the kernel setting alone can't tell. Either method
/// (network namespace or system-call filter) counts.
pub fn isolation_supported() -> bool {
    isolation_method().is_some()
}

/// The isolation a run started now would get on this computer, or `None` when none can be put
/// in place. Linux prefers the network namespace, then the system-call filter.
pub fn isolation_method() -> Option<Isolation> {
    #[cfg(target_os = "linux")]
    {
        static NAMESPACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        static FILTER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let (ns, filter) = testing::methods();
        if ns && *NAMESPACE.get_or_init(|| probe(true, false, Isolation::NetworkNamespace)) {
            return Some(Isolation::NetworkNamespace);
        }
        if filter && *FILTER.get_or_init(|| probe(false, true, Isolation::SyscallFilter)) {
            return Some(Isolation::SyscallFilter);
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        std::path::Path::new(SANDBOX_EXEC)
            .exists()
            .then_some(Isolation::SandboxProfile)
    }
    #[cfg(windows)]
    {
        static CONTAINER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        (*CONTAINER.get_or_init(windows_probe)).then_some(Isolation::AppContainer)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        None
    }
}

/// Start `cmd.exe /d /c exit 0` in the AppContainer, in a fresh folder, under required
/// isolation.
#[cfg(windows)]
fn windows_probe() -> bool {
    let Some(root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let dir = std::env::temp_dir().join(format!("folio-probe-{}", std::process::id()));
    if std::fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let spec = SandboxSpec {
        program: PathBuf::from(&root).join("System32").join("cmd.exe"),
        args: vec!["/d".into(), "/c".into(), "exit 0".into()],
        cwd: dir.clone(),
        env: vec![("SystemRoot".into(), root.to_string_lossy().into_owned())],
        stdin: Vec::new(),
        limits: SandboxLimits {
            wall_time: Duration::from_secs(15),
            ..SandboxLimits::default()
        },
        network: Network::Required,
        own_folder: true,
    };
    let ok = matches!(
        run_sandboxed(&spec, &AtomicBool::new(false)),
        Ok(o) if o.isolation == Isolation::AppContainer && o.ended == Ended::Exited(0)
    );
    let _ = std::fs::remove_dir_all(&dir);
    ok
}

/// Start `/bin/true` under required isolation with only the given methods allowed.
#[cfg(target_os = "linux")]
fn probe(namespace: bool, filter: bool, expected: Isolation) -> bool {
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
        own_folder: false,
    };
    testing::with_methods(namespace, filter, || {
        matches!(
            run_sandboxed(&spec, &AtomicBool::new(false)),
            Ok(o) if o.isolation == expected && o.ended == Ended::Exited(0)
        )
    })
}

/// Tests only: turn the Linux isolation methods off on the calling thread, to exercise the
/// system-call filter on a machine that has network namespaces, or the refusal when neither is
/// available. Folio itself never calls this.
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub mod testing {
    use std::cell::Cell;

    thread_local! {
        static METHODS: Cell<(bool, bool)> = const { Cell::new((true, true)) };
    }

    /// (network namespace allowed, system-call filter allowed) on this thread.
    pub(crate) fn methods() -> (bool, bool) {
        METHODS.with(Cell::get)
    }

    /// Run `f` on this thread with only the allowed methods; restored afterwards (even on panic).
    pub fn with_methods<R>(namespace: bool, filter: bool, f: impl FnOnce() -> R) -> R {
        struct Restore((bool, bool));
        impl Drop for Restore {
            fn drop(&mut self) {
                METHODS.with(|m| m.set(self.0));
            }
        }
        let _restore = Restore(METHODS.with(|m| m.replace((namespace, filter))));
        f()
    }
}

#[cfg(target_os = "macos")]
const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Sentinel errno for "isolation required but not possible" from the child before exec.
#[cfg(unix)]
const NO_ISOLATION_ERRNO: i32 = libc::ENOTSUP;

/// A started run that the supervision loop polls and stops.
trait Running {
    /// `Some` once it has ended.
    fn poll(&mut self) -> std::io::Result<Option<Ended>>;
    /// Stop it and everything it started.
    fn kill(&mut self);
    /// After it ended: stop anything it left behind.
    fn finish(&mut self) {}
}

/// A child started with `std::process::Command` (Linux, macOS; Windows outside the container).
struct StdRun {
    child: std::process::Child,
    pid: u32,
    #[cfg(windows)]
    _job: crate::job::Job,
}

impl Running for StdRun {
    fn poll(&mut self) -> std::io::Result<Option<Ended>> {
        Ok(self.child.try_wait()?.map(exit_of))
    }
    fn kill(&mut self) {
        kill_tree(&mut self.child, self.pid);
    }
    fn finish(&mut self) {
        // Anything the child started is stopped with it, even when the child itself ended.
        #[cfg(unix)]
        kill_group(self.pid);
    }
}

#[cfg(windows)]
impl Running for crate::appcontainer::Contained {
    fn poll(&mut self) -> std::io::Result<Option<Ended>> {
        Ok(crate::appcontainer::Contained::poll(self)?.map(Ended::Exited))
    }
    fn kill(&mut self) {
        crate::appcontainer::Contained::kill(self);
    }
    fn finish(&mut self) {
        // The job ends whatever the run left behind (it was one process; this is belt and braces).
        crate::appcontainer::Contained::kill(self);
    }
}

type Pipes = (
    Option<Box<dyn std::io::Write + Send>>,
    Option<Box<dyn Read + Send>>,
    Option<Box<dyn Read + Send>>,
);

/// Run one program under the sandbox. `cancel` stops it (and everything it started) at once.
pub fn run_sandboxed(spec: &SandboxSpec, cancel: &AtomicBool) -> Result<SandboxOutcome, SandboxError> {
    let started = Instant::now();
    #[cfg(windows)]
    if spec.own_folder {
        match contained(spec) {
            Ok(mut run) => {
                let pipes: Pipes = (
                    run.stdin
                        .take()
                        .map(|f| Box::new(f) as Box<dyn std::io::Write + Send>),
                    run.stdout.take().map(|f| Box::new(f) as Box<dyn Read + Send>),
                    run.stderr.take().map(|f| Box::new(f) as Box<dyn Read + Send>),
                );
                return supervise(
                    &mut run,
                    pipes,
                    spec,
                    cancel,
                    started,
                    Isolation::AppContainer,
                    true,
                );
            }
            Err(why) if spec.network == Network::Required => {
                return Err(SandboxError::NoIsolation(why));
            }
            Err(why) => {
                tracing::warn!(reason = %why, "the run could not start in the AppContainer; running it without")
            }
        }
    }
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
    let (isolated, files_confined) = report.read_after_spawn();
    // macOS: the profile confines writes whenever sandbox-exec runs the program.
    #[cfg(not(target_os = "linux"))]
    let files_confined = planned == Isolation::SandboxProfile;
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) => {
            #[cfg(unix)]
            if e.raw_os_error() == Some(NO_ISOLATION_ERRNO) {
                return Err(SandboxError::NoIsolation(
                    "this computer allows neither a network namespace of its own for the run \
                     (unprivileged user namespaces are turned off or restricted) nor a system-call \
                     filter"
                        .into(),
                ));
            }
            return Err(SandboxError::Spawn(format!("{}: {e}", spec.program.display())));
        }
    };
    #[cfg(target_os = "linux")]
    let isolation = {
        let _ = planned;
        isolated
    };
    #[cfg(not(target_os = "linux"))]
    let isolation = planned;

    #[cfg(windows)]
    let job = {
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
    let pipes: Pipes = (
        child
            .stdin
            .take()
            .map(|s| Box::new(s) as Box<dyn std::io::Write + Send>),
        child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
        child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let pid = child.id();
    let mut run = StdRun {
        child,
        pid,
        #[cfg(windows)]
        _job: job,
    };
    supervise(&mut run, pipes, spec, cancel, started, isolation, files_confined)
}

/// Windows: start the run inside the AppContainer (its folder granted, the interpreter's
/// folder made readable when it lies outside Windows' and Program Files' folders).
#[cfg(windows)]
fn contained(spec: &SandboxSpec) -> Result<crate::appcontainer::Contained, String> {
    use crate::appcontainer as ac;
    let sid = ac::container()?;
    ac::grant_run_folder(&spec.cwd, &sid)?;
    ac::grant_interpreter(&spec.program, &sid);
    let l = crate::Limits {
        memory_bytes: spec.limits.memory_bytes as usize,
        cpu_time: spec.limits.cpu_time,
        wall_time: spec.limits.wall_time,
        max_output_bytes: spec.limits.max_output_bytes,
    };
    // Windows derives the container's own folders (its LOCALAPPDATA, TEMP) from these when it
    // starts an AppContainer process, and refuses to start one without them (error 203).
    let mut env = spec.env.clone();
    for k in ["USERPROFILE", "LOCALAPPDATA", "APPDATA", "SystemDrive"] {
        if !env.iter().any(|(e, _)| e.eq_ignore_ascii_case(k)) {
            if let Some(v) = std::env::var_os(k) {
                env.push((k.to_string(), v.to_string_lossy().into_owned()));
            }
        }
    }
    ac::spawn(&spec.program, &spec.args, &spec.cwd, &env, &sid, &l)
}

/// Feed the input, read the output (each stream cut at the limit), and stop the run on timeout,
/// output flood or the student's Stop.
fn supervise(
    run: &mut dyn Running,
    pipes: Pipes,
    spec: &SandboxSpec,
    cancel: &AtomicBool,
    started: Instant,
    isolation: Isolation,
    files_confined: bool,
) -> Result<SandboxOutcome, SandboxError> {
    let (stdin, stdout, stderr) = pipes;
    let input = spec.stdin.clone();
    let writer = std::thread::spawn(move || {
        use std::io::Write;
        if let Some(mut s) = stdin {
            let _ = s.write_all(&input);
        }
    });
    let max = spec.limits.max_output_bytes;
    let out = stdout.map(|s| reader(s, max));
    let err = stderr.map(|s| reader(s, max));
    let deadline = started + spec.limits.wall_time;
    let ended = loop {
        match run.poll() {
            Ok(Some(e)) => break e,
            Ok(None) => {}
            Err(e) => {
                run.kill();
                return Err(SandboxError::Spawn(e.to_string()));
            }
        }
        if cancel.load(Ordering::SeqCst) {
            run.kill();
            break Ended::Cancelled;
        }
        if out.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst))
            || err.as_ref().is_some_and(|r| r.1.load(Ordering::SeqCst))
        {
            run.kill();
            break Ended::OutputLimit;
        }
        if Instant::now() >= deadline {
            run.kill();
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
    run.finish();
    let _ = writer.join();
    let stdout = out.map(|r| r.0.join().unwrap_or_default()).unwrap_or_default();
    let stderr = err.map(|r| r.0.join().unwrap_or_default()).unwrap_or_default();
    Ok(SandboxOutcome {
        stdout,
        stderr,
        ended,
        isolation,
        files_confined,
        wall: started.elapsed(),
    })
}

/// macOS: the `sandbox-exec` profile. No network at all; writing (creating, changing, removing,
/// renaming, linking) only beneath the run's folder, passed as `RUN_DIR` (its real path: the
/// profile matches resolved paths, and `/var`, `/tmp` are links to `/private/...`), plus the
/// devices interpreters write to. Reading and running programs are unchanged (audit O1).
pub const MACOS_PROFILE: &str = "(version 1)(allow default)(deny network*)\
(deny file-write*)\
(allow file-write* (subpath (param \"RUN_DIR\")) (literal \"/dev/null\") (literal \"/dev/zero\") \
(literal \"/dev/tty\") (literal \"/dev/dtracehelper\") (regex #\"^/dev/fd/[0-9]+$\"))";

/// The command to spawn and the isolation it will have (Linux decides in the child).
fn command(spec: &SandboxSpec) -> Result<(Command, Isolation), SandboxError> {
    #[cfg(target_os = "macos")]
    {
        if std::path::Path::new(SANDBOX_EXEC).exists() {
            let dir = std::fs::canonicalize(&spec.cwd)
                .map_err(|e| SandboxError::Spawn(format!("{}: {e}", spec.cwd.display())))?;
            let mut c = Command::new(SANDBOX_EXEC);
            c.arg("-D")
                .arg(format!("RUN_DIR={}", dir.display()))
                .arg("-p")
                .arg(MACOS_PROFILE)
                .arg(&spec.program)
                .args(&spec.args);
            return Ok((c, Isolation::SandboxProfile));
        }
    }
    #[cfg(not(target_os = "linux"))]
    if spec.network == Network::Required {
        return Err(SandboxError::NoIsolation(if cfg!(windows) {
            "this run cannot be started inside Folio's AppContainer (its folder is not one Folio \
             made for it, or Windows refused the container)"
                .into()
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

    /// The child tells the parent, over a close-on-exec pipe, what was put in place: first '1'
    /// its own network namespace, '2' the system-call filter, '0' nothing; then 'f' when its
    /// writes were confined to its working directory (Landlock), '-' when not.
    pub struct Report {
        read_fd: libc::c_int,
        write_fd: libc::c_int,
    }

    impl Report {
        pub fn read_after_spawn(&self) -> (Isolation, bool) {
            // SAFETY: both fds are ours (pipe2 below). The write end is closed in this process so
            // the read sees end-of-file once the child has exec'd or exited.
            let (n, b) = unsafe {
                libc::close(self.write_fd);
                let mut b = [0u8; 2];
                let mut n = 0isize;
                while (n as usize) < b.len() {
                    let r = libc::read(
                        self.read_fd,
                        b.as_mut_ptr().add(n as usize).cast(),
                        b.len() - n as usize,
                    );
                    if r <= 0 {
                        break;
                    }
                    n += r;
                }
                libc::close(self.read_fd);
                (n, b)
            };
            let isolation = match (n >= 1, b[0]) {
                (true, b'1') => Isolation::NetworkNamespace,
                (true, b'2') => Isolation::SyscallFilter,
                _ => Isolation::None,
            };
            (isolation, n == 2 && b[1] == b'f')
        }
    }

    pub fn prepare(cmd: &mut Command, spec: &SandboxSpec) -> Result<Report, SandboxError> {
        unix_limits(cmd, &spec.limits);
        crate::pdeath::die_with_parent(cmd, None);
        let mut fds = [0 as libc::c_int; 2];
        // SAFETY: fds is a valid array of two ints for pipe2 to fill.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
            return Err(SandboxError::Spawn("could not create a pipe".into()));
        }
        let (read_fd, write_fd) = (fds[0], fds[1]);
        let required = spec.network == Network::Required;
        let (try_namespace, try_filter) = testing::methods();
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
        let program = if try_filter { filter::program() } else { None };
        // Where the run may write (Landlock): its own working directory, and the two device
        // paths interpreters write to (/dev/null; /dev/shm for Python's multiprocessing).
        let writable = (
            CString::new(spec.cwd.as_os_str().as_encoded_bytes()).ok(),
            CString::new("/dev/null").unwrap_or_default(),
            CString::new("/dev/shm").unwrap_or_default(),
        );
        // SAFETY: the closure runs in the child between fork and exec. It calls only
        // async-signal-safe functions (unshare, open, write, close, prctl) on buffers allocated
        // before the fork, and allocates nothing itself.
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
                let mut put = b'0';
                if try_namespace {
                    // Root may create a network namespace directly; anyone else needs a user
                    // namespace of their own first, mapping their own ids.
                    let mut ok = libc::unshare(libc::CLONE_NEWNET) == 0;
                    if !ok && libc::unshare(libc::CLONE_NEWUSER | libc::CLONE_NEWNET) == 0 {
                        ok = write_file(&paths.0, b"deny")
                            && write_file(&paths.1, uid_map.as_bytes())
                            && write_file(&paths.2, gid_map.as_bytes());
                    }
                    if ok {
                        put = b'1';
                    }
                }
                if put == b'0' {
                    if let Some(p) = &program {
                        if filter::install(p) {
                            put = b'2';
                        }
                    }
                }
                // Last, after the namespace's own /proc writes: confine writing to the run's
                // folder, so code cannot leave something behind (a shell start-up file, an
                // autostart entry) that would run later outside the sandbox, with the network.
                let confined = writable
                    .0
                    .as_ref()
                    .is_some_and(|dir| landlock::confine(dir, &writable.1, &writable.2));
                let b: [u8; 2] = [put, if confined { b'f' } else { b'-' }];
                libc::write(write_fd, b.as_ptr().cast(), 2);
                if put == b'0' && required {
                    return Err(std::io::Error::from_raw_os_error(NO_ISOLATION_ERRNO));
                }
                Ok(())
            });
        }
        Ok(Report { read_fd, write_fd })
    }

    /// Landlock (Linux 5.13+), written by hand like the filter: the run may write only beneath
    /// its working directory. Reading and executing are not restricted (interpreters and their
    /// libraries live everywhere). Unprivileged; inherited by everything the run starts; cannot
    /// be lifted. Called between fork and exec: no allocation, only system calls.
    pub mod landlock {
        use std::ffi::CStr;

        const CREATE_RULESET_VERSION: u32 = 1;
        const RULE_PATH_BENEATH: libc::c_int = 1;
        const WRITE_FILE: u64 = 1 << 1;
        // ABI 1: everything that writes or makes (remove dir/file, make char/dir/reg/sock/fifo/
        // block/sym); ABI 2 adds REFER (linking or renaming across folders), ABI 3 TRUNCATE.
        const WRITES_V1: u64 = WRITE_FILE | (0b1_1111_1111 << 4);
        const REFER: u64 = 1 << 13;
        const TRUNCATE: u64 = 1 << 14;

        #[repr(C)]
        struct RulesetAttr {
            handled_access_fs: u64,
        }

        #[repr(C, packed)]
        struct PathBeneath {
            allowed_access: u64,
            parent_fd: i32,
        }

        /// Confine writing to beneath `dir` (and the `/dev/null` file and `/dev/shm` folder).
        /// False, with nothing changed, when the kernel has no Landlock.
        pub fn confine(dir: &CStr, dev_null: &CStr, dev_shm: &CStr) -> bool {
            // SAFETY: plain system calls on stack structures; every fd opened here is closed.
            unsafe {
                let abi = libc::syscall(
                    libc::SYS_landlock_create_ruleset,
                    std::ptr::null::<RulesetAttr>(),
                    0usize,
                    CREATE_RULESET_VERSION,
                );
                if abi < 1 {
                    return false;
                }
                let mut handled = WRITES_V1;
                if abi >= 2 {
                    handled |= REFER;
                }
                let file_rights = if abi >= 3 {
                    WRITE_FILE | TRUNCATE
                } else {
                    WRITE_FILE
                };
                if abi >= 3 {
                    handled |= TRUNCATE;
                }
                let attr = RulesetAttr {
                    handled_access_fs: handled,
                };
                let rs = libc::syscall(
                    libc::SYS_landlock_create_ruleset,
                    &attr as *const RulesetAttr,
                    std::mem::size_of::<RulesetAttr>(),
                    0u32,
                ) as libc::c_int;
                if rs < 0 {
                    return false;
                }
                let add = |path: &CStr, access: u64| -> bool {
                    let fd = libc::open(path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC);
                    if fd < 0 {
                        return false;
                    }
                    let rule = PathBeneath {
                        allowed_access: access,
                        parent_fd: fd,
                    };
                    let r = libc::syscall(
                        libc::SYS_landlock_add_rule,
                        rs,
                        RULE_PATH_BENEATH,
                        &rule as *const PathBeneath,
                        0u32,
                    );
                    libc::close(fd);
                    r == 0
                };
                // The run's own folder must be writable, or the run could not work: no
                // confinement then. The device paths are best effort.
                let ok = add(dir, handled);
                if ok {
                    let _ = add(dev_null, file_rights);
                    let _ = add(dev_shm, handled);
                }
                let done = ok
                    && libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
                    && libc::syscall(libc::SYS_landlock_restrict_self, rs, 0u32) == 0;
                libc::close(rs);
                done
            }
        }
    }

    /// The seccomp-BPF filter: written by hand (no dependency), for the ABI Folio was built for.
    pub mod filter {
        use libc::sock_filter;

        #[cfg(target_arch = "x86_64")]
        const AUDIT_ARCH: u32 = 0xC000_003E; // AUDIT_ARCH_X86_64
        #[cfg(target_arch = "aarch64")]
        const AUDIT_ARCH: u32 = 0xC000_00B7; // AUDIT_ARCH_AARCH64
        /// x32 system calls arrive with the x86_64 arch value and this bit set in the number.
        #[cfg(target_arch = "x86_64")]
        const X32_SYSCALL_BIT: u32 = 0x4000_0000;

        // Offsets in `struct seccomp_data`: nr, arch, instruction pointer, args[6] (u64 each;
        // the low word of args[0] comes first on these little-endian targets).
        const OFF_NR: u32 = 0;
        const OFF_ARCH: u32 = 4;
        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        const OFF_ARG0_LOW: u32 = 16;

        const LD_ABS: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
        const JEQ: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
        #[cfg(target_arch = "x86_64")]
        const JSET: u16 = (libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K) as u16;
        const RET: u16 = (libc::BPF_RET | libc::BPF_K) as u16;

        const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;
        const KILL: u32 = libc::SECCOMP_RET_KILL_PROCESS;
        fn errno(e: i32) -> u32 {
            libc::SECCOMP_RET_ERRNO | (e as u32 & libc::SECCOMP_RET_DATA)
        }

        fn op(code: u16, k: u32) -> sock_filter {
            sock_filter {
                code,
                jt: 0,
                jf: 0,
                k,
            }
        }
        fn jump(code: u16, k: u32, jt: u8, jf: u8) -> sock_filter {
            sock_filter { code, jt, jf, k }
        }

        /// The filter's instructions, or `None` where Folio has no filter for this architecture.
        pub fn program() -> Option<Vec<sock_filter>> {
            #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
            {
                None
            }
            #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
            {
                let nr = |n: libc::c_long| n as u32;
                let mut p = vec![
                    // Another ABI (i386 / arm32 compat, with `socketcall`): kill the run.
                    op(LD_ABS, OFF_ARCH),
                    jump(JEQ, AUDIT_ARCH, 1, 0),
                    op(RET, KILL),
                    op(LD_ABS, OFF_NR),
                ];
                #[cfg(target_arch = "x86_64")]
                p.extend([jump(JSET, X32_SYSCALL_BIT, 0, 1), op(RET, KILL)]);
                // socket(domain, …) and socketpair(domain, …): Unix-domain only.
                for call in [libc::SYS_socket, libc::SYS_socketpair] {
                    p.extend([
                        jump(JEQ, nr(call), 0, 4),
                        op(LD_ABS, OFF_ARG0_LOW),
                        jump(JEQ, libc::AF_UNIX as u32, 0, 1),
                        op(RET, ALLOW),
                        op(RET, errno(libc::EACCES)),
                    ]);
                }
                // io_uring can open sockets without the socket() call (IORING_OP_SOCKET);
                // ENOSYS lets runtimes that try it (Node's libuv) fall back quietly. Taking a
                // socket from another process, or driving one, is refused.
                for (call, e) in [
                    (libc::SYS_io_uring_setup, libc::ENOSYS),
                    (libc::SYS_io_uring_enter, libc::ENOSYS),
                    (libc::SYS_io_uring_register, libc::ENOSYS),
                    (libc::SYS_pidfd_getfd, libc::EPERM),
                    (libc::SYS_ptrace, libc::EPERM),
                    (libc::SYS_process_vm_writev, libc::EPERM),
                ] {
                    p.extend([jump(JEQ, nr(call), 0, 1), op(RET, errno(e))]);
                }
                p.push(op(RET, ALLOW));
                Some(p)
            }
        }

        /// Install the filter on the calling process (child, before exec). Async-signal-safe.
        ///
        /// # Safety
        /// Must be called between fork and exec (or in a process that may be filtered for good).
        pub unsafe fn install(program: &[sock_filter]) -> bool {
            let prog = libc::sock_fprog {
                len: program.len() as libc::c_ushort,
                filter: program.as_ptr().cast_mut(),
            };
            // SAFETY: prctl with these arguments only reads `prog` and the instructions it
            // points to, which outlive the call.
            unsafe {
                libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
                    && libc::prctl(
                        libc::PR_SET_SECCOMP,
                        libc::SECCOMP_MODE_FILTER as libc::c_ulong,
                        &prog as *const libc::sock_fprog,
                    ) == 0
            }
        }
    }
}

//! # runtime: child processes with limits (T3.4, ADR-0012)
//!
//! Untrusted work (parsing files) and heavy work (inference, M4) run in child processes, never in
//! the app process, so a crash or runaway parse cannot take Folio down.
//!
//! * [`run_limited`]: one request, one answer. Input on stdin, output on stdout; wall-clock
//!   timeout; output size cap; on Windows a Job Object enforces a hard memory limit, CPU time
//!   limit, no child processes and kill-when-Folio-exits.
//! * [`Supervisor`]: keeps a long-lived child running, restarting it with exponential backoff and
//!   giving up after repeated failures (used for `llama-server` in M4).
//!
//! On Linux the timeout and output cap apply, children die with Folio, and [`run_limited`]
//! children get a data-segment limit (`RLIMIT_DATA`, the heap) of `memory_bytes`; CPU limits are
//! Windows-only. On macOS the timeout, output cap and a kernel CPU-time limit apply; there is
//! no enforced memory limit and no parent-death signal (see `macos.rs`, ADR-0030).

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[cfg(windows)]
mod appcontainer;
pub mod hardware;
#[cfg(windows)]
mod job;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod pdeath;
pub mod sandbox;

/// Limits for one child process.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Hard memory limit (Windows Job Object). The child is terminated if it commits more.
    pub memory_bytes: usize,
    /// User-mode CPU time limit (Windows Job Object).
    pub cpu_time: Duration,
    /// Wall-clock limit (all platforms).
    pub wall_time: Duration,
    /// Largest stdout accepted (all platforms). The child is killed if it writes more.
    pub max_output_bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory_bytes: 512 * 1024 * 1024,
            cpu_time: Duration::from_secs(60),
            wall_time: Duration::from_secs(120),
            max_output_bytes: 64 * 1024 * 1024,
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RunError {
    #[error("could not start the helper process: {0}")]
    Spawn(String),
    #[error("the helper process took longer than {0:?} and was stopped")]
    TimedOut(Duration),
    #[error("the helper process produced more than {0} bytes and was stopped")]
    OutputTooLarge(usize),
    /// Non-zero exit: a crash, a refusal, or a resource limit (Windows reports memory/CPU limit
    /// terminations as a non-zero exit). `stderr` is the last part of its error output.
    #[error("the helper process stopped with exit code {code:?}")]
    Failed { code: Option<i32>, stderr: String },
    #[error("could not apply resource limits: {0}")]
    Limits(String),
}

/// Run `program args…` with `input` on stdin; return its stdout.
pub fn run_limited(
    program: &PathBuf,
    args: &[String],
    input: &[u8],
    limits: &Limits,
) -> Result<Vec<u8>, RunError> {
    run_with(program, args, Input::Bytes(input), limits)
}

/// Run `program args…` with an already opened `file` as its stdin (read where it is, never
/// copied: a multi-gigabyte encyclopedia file stays on disk). The child cannot open the file's
/// path itself; it only reads (and seeks) the handle it was given. Same limits as
/// [`run_limited`].
pub fn run_limited_file(
    program: &PathBuf,
    args: &[String],
    file: std::fs::File,
    limits: &Limits,
) -> Result<Vec<u8>, RunError> {
    run_with(program, args, Input::File(file), limits)
}

enum Input<'a> {
    Bytes(&'a [u8]),
    File(std::fs::File),
}

fn run_with(
    program: &PathBuf,
    args: &[String],
    input: Input<'_>,
    limits: &Limits,
) -> Result<Vec<u8>, RunError> {
    let mut cmd = Command::new(program);
    let (stdin, bytes) = match input {
        Input::Bytes(b) => (Stdio::piped(), Some(b)),
        Input::File(f) => (Stdio::from(f), None),
    };
    cmd.args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    pdeath::die_with_parent(&mut cmd, Some(limits.memory_bytes));
    #[cfg(target_os = "macos")]
    macos::limit(&mut cmd, Some(limits.cpu_time));
    let mut child = cmd.spawn().map_err(|e| RunError::Spawn(e.to_string()))?;

    // Windows: put the child in a Job Object before it does any real work. (A child could run a
    // few instructions before assignment; it is blocked reading stdin until we write.)
    #[cfg(windows)]
    let _job = match job::Job::limit(&child, limits) {
        Ok(j) => j,
        Err(e) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(RunError::Limits(e));
        }
    };

    let stdin = child.stdin.take();
    let input = bytes.map(<[u8]>::to_vec).unwrap_or_default();
    let writer = std::thread::spawn(move || {
        if let Some(mut s) = stdin {
            let _ = s.write_all(&input); // a child that exits early closes the pipe; that is fine
        }
    });
    let max = limits.max_output_bytes;
    let out_reader = child.stdout.take().map(|s| spawn_reader(s, max));
    let err_reader = child.stderr.take().map(|s| spawn_reader(s, 64 * 1024));

    let deadline = Instant::now() + limits.wall_time;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(e) => return Err(RunError::Spawn(e.to_string())),
        }
        if out_reader.as_ref().is_some_and(|r| r.overflowed()) {
            kill(&mut child);
            return Err(RunError::OutputTooLarge(max));
        }
        if Instant::now() >= deadline {
            kill(&mut child);
            return Err(RunError::TimedOut(limits.wall_time));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let _ = writer.join();
    let out = out_reader.map(|r| r.finish()).unwrap_or_default();
    let err = err_reader.map(|r| r.finish()).unwrap_or_default();
    if out.overflowed {
        return Err(RunError::OutputTooLarge(max));
    }
    if !status.success() {
        let tail = String::from_utf8_lossy(&err.bytes[err.bytes.len().saturating_sub(2000)..]).into_owned();
        return Err(RunError::Failed {
            code: status.code(),
            stderr: tail,
        });
    }
    Ok(out.bytes)
}

fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(Default)]
struct Captured {
    bytes: Vec<u8>,
    overflowed: bool,
}

struct Reader {
    handle: JoinHandle<Captured>,
    overflow: Arc<AtomicBool>,
}

impl Reader {
    fn overflowed(&self) -> bool {
        self.overflow.load(Ordering::SeqCst)
    }
    fn finish(self) -> Captured {
        self.handle.join().unwrap_or(Captured {
            bytes: Vec::new(),
            overflowed: false,
        })
    }
}

/// Read a pipe on its own thread, keeping at most `max` bytes.
fn spawn_reader(mut src: impl Read + Send + 'static, max: usize) -> Reader {
    let overflow = Arc::new(AtomicBool::new(false));
    let flag = overflow.clone();
    let handle = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        loop {
            match src.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if bytes.len() + n > max {
                        flag.store(true, Ordering::SeqCst);
                        return Captured {
                            bytes,
                            overflowed: true,
                        };
                    }
                    bytes.extend_from_slice(&buf[..n]);
                }
            }
        }
        Captured {
            bytes,
            overflowed: false,
        }
    });
    Reader { handle, overflow }
}

// ---------------------------------------------------------------------------------------------
// Supervisor

/// How a supervised child is restarted.
#[derive(Debug, Clone)]
pub struct RestartPolicy {
    pub initial_backoff: Duration,
    pub max_backoff: Duration,
    /// Give up after this many consecutive failed starts (a run shorter than `healthy_after`).
    pub max_consecutive_failures: u32,
    /// A run at least this long resets the failure count and the backoff.
    pub healthy_after: Duration,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            initial_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
            max_consecutive_failures: 5,
            healthy_after: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupervisorState {
    Running,
    Backoff,
    /// Stopped by [`Supervisor::stop`].
    Stopped,
    /// Gave up after repeated failures; needs the user to act.
    GaveUp,
    /// The launch was refused before starting anything (e.g. the program's files failed their
    /// integrity check). Never retried: retrying cannot fix it. See [`Supervisor::last_error`].
    Refused,
}

/// Keeps one child process running.
pub struct Supervisor {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<SupervisorState>>,
    starts: Arc<AtomicU32>,
    child: Arc<Mutex<Option<Child>>>,
    last_error: Arc<Mutex<Option<String>>>,
    thread: Option<JoinHandle<()>>,
}

/// Prepares one launch: the command to run, or why it must not run.
pub type Launch = dyn Fn() -> Result<Command, String> + Send;

/// Called with each child right after it starts (e.g. to take its output pipe for a reader).
pub type OnSpawn = dyn Fn(&mut Child) + Send;

impl Supervisor {
    /// Start `make()` now and keep it running per `policy`.
    pub fn start(make: impl Fn() -> Command + Send + 'static, policy: RestartPolicy) -> Self {
        Self::start_with(Box::new(move || Ok(make())), policy, None)
    }

    /// Like [`Supervisor::start`], but each launch may be refused (`Err`), which stops supervision
    /// in [`SupervisorState::Refused`]. With `limits`, each child runs in a Windows Job Object with
    /// that memory limit (and CPU time limit unless it is `Duration::MAX`) and is killed if
    /// Folio exits. `wall_time` and `max_output_bytes` do not apply to a long-lived child.
    pub fn start_with(make: Box<Launch>, policy: RestartPolicy, limits: Option<Limits>) -> Self {
        Self::start_with_hook(make, policy, limits, Box::new(|_| {}))
    }

    /// [`Supervisor::start_with`], calling `on_spawn` with every child as soon as it starts.
    pub fn start_with_hook(
        make: Box<Launch>,
        policy: RestartPolicy,
        limits: Option<Limits>,
        on_spawn: Box<OnSpawn>,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(SupervisorState::Running));
        let starts = Arc::new(AtomicU32::new(0));
        let child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let last_error = Arc::new(Mutex::new(None));
        let shared = Shared {
            stop: stop.clone(),
            state: state.clone(),
            starts: starts.clone(),
            slot: child.clone(),
            last_error: last_error.clone(),
        };
        let thread =
            std::thread::spawn(move || supervise(&*make, &*on_spawn, &policy, limits.as_ref(), &shared));
        Self {
            stop,
            state,
            starts,
            child,
            last_error,
            thread: Some(thread),
        }
    }
    pub fn state(&self) -> SupervisorState {
        self.state.lock().map(|s| *s).unwrap_or(SupervisorState::GaveUp)
    }
    /// How many times the child has been started.
    pub fn starts(&self) -> u32 {
        self.starts.load(Ordering::SeqCst)
    }
    /// The running child's process ID, if any.
    pub fn pid(&self) -> Option<u32> {
        self.child.lock().ok().and_then(|c| c.as_ref().map(Child::id))
    }
    /// Why the last launch was refused or could not start, if it was.
    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|e| e.clone())
    }
    /// Kill the child now (e.g. a cancelled inference that cannot be aborted); it restarts.
    pub fn kill_current(&self) {
        if let Ok(mut c) = self.child.lock() {
            if let Some(ch) = c.as_mut() {
                let _ = ch.kill();
            }
        }
    }
    pub fn stop(mut self) {
        self.shutdown();
    }
    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.kill_current();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Ok(mut c) = self.child.lock() {
            if let Some(mut ch) = c.take() {
                let _ = ch.wait(); // reap it
            }
        }
        if let Ok(mut s) = self.state.lock() {
            if !matches!(*s, SupervisorState::GaveUp | SupervisorState::Refused) {
                *s = SupervisorState::Stopped;
            }
        }
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct Shared {
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<SupervisorState>>,
    starts: Arc<AtomicU32>,
    slot: Arc<Mutex<Option<Child>>>,
    last_error: Arc<Mutex<Option<String>>>,
}

fn supervise(
    make: &Launch,
    on_spawn: &OnSpawn,
    policy: &RestartPolicy,
    limits: Option<&Limits>,
    sh: &Shared,
) {
    let set = |s| {
        if let Ok(mut g) = sh.state.lock() {
            *g = s;
        }
    };
    let note = |e: Option<String>| {
        if let Ok(mut g) = sh.last_error.lock() {
            *g = e;
        }
    };
    let (stop, slot) = (&*sh.stop, &*sh.slot);
    let _ = limits; // only used on Windows
    let mut failures = 0u32;
    let mut backoff = policy.initial_backoff;
    while !stop.load(Ordering::SeqCst) {
        let mut cmd = match make() {
            Ok(c) => c,
            Err(e) => {
                tracing::error!(error = %e, "launch refused");
                note(Some(e));
                set(SupervisorState::Refused);
                return;
            }
        };
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(target_os = "linux")]
        pdeath::die_with_parent(&mut cmd, None);
        // A long-lived server legitimately uses a lot of CPU time: no CPU limit here.
        #[cfg(target_os = "macos")]
        macos::limit(&mut cmd, None);
        let started = Instant::now();
        sh.starts.fetch_add(1, Ordering::SeqCst);
        match cmd.spawn() {
            Ok(mut ch) => {
                on_spawn(&mut ch);
                // Windows: the job lives for this run; dropping it (next loop or return) kills the child.
                #[cfg(windows)]
                let _job = match limits.map(|l| job::Job::limit(&ch, l)).transpose() {
                    Ok(j) => j,
                    Err(e) => {
                        let _ = ch.kill();
                        let _ = ch.wait();
                        note(Some(format!("could not apply resource limits: {e}")));
                        set(SupervisorState::Refused);
                        return;
                    }
                };
                note(None);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(ch);
                }
                set(SupervisorState::Running);
                // Wait for exit without holding the lock (so kill_current can reach it).
                loop {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let exited = slot
                        .lock()
                        .ok()
                        .and_then(|mut s| s.as_mut().map(|c| c.try_wait()))
                        .is_none_or(|r| !matches!(r, Ok(None)));
                    if exited {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                if let Ok(mut s) = slot.lock() {
                    *s = None;
                }
                tracing::warn!("supervised process exited");
            }
            Err(e) => {
                tracing::error!(error = %e, "could not start supervised process");
                note(Some(format!("could not start: {e}")));
            }
        }
        if started.elapsed() >= policy.healthy_after {
            failures = 0;
            backoff = policy.initial_backoff;
        } else {
            failures += 1;
        }
        if failures >= policy.max_consecutive_failures {
            set(SupervisorState::GaveUp);
            return;
        }
        set(SupervisorState::Backoff);
        let until = Instant::now() + backoff;
        while Instant::now() < until {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        backoff = (backoff * 2).min(policy.max_backoff);
    }
}

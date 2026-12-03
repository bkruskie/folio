//! The sandbox that runs the student's code (Linux): no network, limits, killable, clean
//! environment. Fake interpreters are shell scripts; Python is used where it is installed.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use runtime::sandbox::{run_sandboxed, Ended, Isolation, Network, SandboxLimits, SandboxSpec};

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).expect("write");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    p
}

fn spec(program: PathBuf, args: &[&str], cwd: &Path) -> SandboxSpec {
    SandboxSpec {
        program,
        args: args.iter().map(|s| s.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: vec![("PATH".into(), "/usr/local/bin:/usr/bin:/bin".into())],
        stdin: Vec::new(),
        limits: SandboxLimits {
            wall_time: Duration::from_secs(20),
            ..SandboxLimits::default()
        },
        network: Network::BestEffort,
        own_folder: true,
    }
}

fn run(s: &SandboxSpec) -> runtime::sandbox::SandboxOutcome {
    // A fake interpreter written moments ago can be briefly "busy" (ETXTBSY):
    // another test thread forking at that moment inherits the write handle.
    let mut tries = 0;
    loop {
        match run_sandboxed(s, &AtomicBool::new(false)) {
            Err(e) if tries < 50 && format!("{e:?}").contains("Text file busy") => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(20));
            }
            r => return r.expect("runs"),
        }
    }
}

fn alive(pid: i32) -> bool {
    // A zombie or a missing /proc entry is not alive.
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|s| !s.split_whitespace().nth(2).is_some_and(|st| st == "Z"))
        .unwrap_or(false)
}

#[test]
fn output_working_directory_and_a_clean_environment() {
    let d = tempfile::tempdir().expect("tmp");
    std::env::set_var("HTTPS_PROXY", "http://proxy.example:3128");
    let p = script(
        d.path(),
        "fake-python",
        "cat; echo; pwd; env | sort; echo oops >&2; exit 3",
    );
    let mut s = spec(p, &[], d.path());
    s.stdin = b"print('hi')".to_vec();
    s.env.push(("HOME".into(), d.path().display().to_string()));
    let o = run(&s);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.starts_with("print('hi')\n"), "{out}");
    assert!(out.contains(&d.path().display().to_string()));
    assert!(
        !out.to_ascii_lowercase().contains("proxy"),
        "no proxy variable reaches the run: {out}"
    );
    assert_eq!(String::from_utf8_lossy(&o.stderr), "oops\n");
    assert_eq!(o.ended, Ended::Exited(3));
}

fn python() -> Option<PathBuf> {
    ["/usr/local/bin/python3", "/usr/bin/python3"]
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
}

#[test]
fn the_network_is_not_there() {
    if runtime::sandbox::isolation_method() != Some(Isolation::NetworkNamespace) {
        // Some systems (Ubuntu 24.04's AppArmor policy, GitHub's runners) refuse network
        // namespaces; a required-isolation run then gets the system-call filter instead (tested
        // below), never runs unisolated.
        let d = tempfile::tempdir().expect("tmp");
        let mut s = spec(script(d.path(), "fake", "echo ran"), &[], d.path());
        s.network = Network::Required;
        let o = run(&s);
        assert_eq!(o.isolation, Isolation::SyscallFilter);
        assert_eq!(String::from_utf8_lossy(&o.stdout), "ran\n");
        return;
    }
    let d = tempfile::tempdir().expect("tmp");
    // Only a loopback device exists in the run's namespace, and it is down.
    let p = script(
        d.path(),
        "fake",
        "cat /proc/net/dev; cat /sys/class/net/lo/operstate",
    );
    let mut s = spec(p, &[], d.path());
    s.network = Network::Required;
    let o = run(&s);
    assert_eq!(o.isolation, Isolation::NetworkNamespace);
    let out = String::from_utf8_lossy(&o.stdout);
    let devices: Vec<&str> = out
        .lines()
        .skip(2)
        .filter_map(|l| l.split(':').next())
        .map(str::trim)
        .filter(|n| !n.is_empty() && !n.starts_with("down") && !n.starts_with("unknown"))
        .collect();
    assert_eq!(devices, ["lo"], "{out}");
    // A real attempt to connect fails, where Python is installed.
    if let Some(py) = python() {
        let mut s = spec(
            py,
            &[
                "-c",
                "import socket\ns=socket.socket()\ns.settimeout(3)\ntry:\n s.connect(('1.1.1.1',80)); print('CONNECTED')\nexcept OSError as e:\n print('REFUSED', e.errno)",
            ],
            d.path(),
        );
        s.network = Network::Required;
        let o = run(&s);
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(
            out.starts_with("REFUSED"),
            "{out} {}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}

/// What the filter blocks, shown with real Python. Run with namespaces turned off on this thread,
/// so the filter is what is tested even where namespaces work.
const PROBE: &str = r#"
import socket, errno, ctypes, os
def attempt(name, f):
    try:
        f(); print(name, 'OK')
    except OSError as e:
        print(name, 'ERR', errno.errorcode.get(e.errno, e.errno))
def tcp(host):
    def go():
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        s.settimeout(3)
        s.connect((host, 80))
    return go
def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.sendto(b'x', ('127.0.0.1', 9))
def v6():
    socket.socket(socket.AF_INET6, socket.SOCK_STREAM).connect(('::1', 80))
def netlink():
    socket.socket(socket.AF_NETLINK, socket.SOCK_RAW, 0)
def unix_pair():
    a, b = socket.socketpair()
    a.sendall(b'ping')
    assert b.recv(4) == b'ping'
def unix_path():
    p = os.path.join(os.getcwd(), 's.sock')
    srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    srv.bind(p); srv.listen(1)
    c = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    c.connect(p)
    conn, _ = srv.accept()
    c.sendall(b'pong')
    assert conn.recv(4) == b'pong'
def uring():
    libc = ctypes.CDLL(None, use_errno=True)
    params = ctypes.create_string_buffer(120)
    if libc.syscall(425, 4, params) < 0:
        raise OSError(ctypes.get_errno(), 'io_uring_setup')
attempt('remote', tcp('1.1.1.1'))
attempt('local', tcp('127.0.0.1'))
attempt('udp', udp)
attempt('v6', v6)
attempt('netlink', netlink)
attempt('unix_pair', unix_pair)
attempt('unix_path', unix_path)
attempt('io_uring', uring)
"#;

#[test]
fn the_syscall_filter_blocks_every_network_socket_but_keeps_unix_sockets() {
    use runtime::sandbox::testing::with_methods;
    let d = tempfile::tempdir().expect("tmp");
    // A plain run under the filter alone is recorded as such.
    let mut s = spec(script(d.path(), "fake", "echo ran"), &[], d.path());
    s.network = Network::Required;
    let o = with_methods(false, true, || run(&s));
    assert_eq!(o.isolation, Isolation::SyscallFilter);
    assert_eq!(o.ended, Ended::Exited(0));
    assert!(with_methods(false, true, runtime::sandbox::isolation_supported));
    assert_eq!(
        with_methods(false, true, runtime::sandbox::isolation_method),
        Some(Isolation::SyscallFilter)
    );
    let Some(py) = python() else {
        eprintln!("python3 not installed: the real connection attempts are skipped");
        return;
    };
    let mut s = spec(py, &["-c", PROBE], d.path());
    s.network = Network::Required;
    let o = with_methods(false, true, || run(&s));
    let out = String::from_utf8_lossy(&o.stdout);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.isolation, Isolation::SyscallFilter);
    assert_eq!(o.ended, Ended::Exited(0), "{out} {err}");
    for line in [
        "remote ERR EACCES",
        "local ERR EACCES",
        "udp ERR EACCES",
        "v6 ERR EACCES",
        "netlink ERR EACCES",
        "unix_pair OK",
        "unix_path OK",
        "io_uring ERR ENOSYS",
    ] {
        assert!(out.lines().any(|l| l == line), "{line} missing in:\n{out}{err}");
    }
    // A system call through another ABI (here x32's numbering, the same path a 32-bit
    // `socketcall` would take as a foreign arch) kills the run outright.
    #[cfg(target_arch = "x86_64")]
    {
        let x32 = "import ctypes\nctypes.CDLL(None).syscall(0x40000000 | 41, 2, 1, 0)\nprint('SURVIVED')";
        let mut s = spec(python().expect("py"), &["-c", x32], d.path());
        s.network = Network::Required;
        let o = with_methods(false, true, || run(&s));
        assert_eq!(o.ended, Ended::Signalled(31), "SIGSYS: {:?}", o);
        assert!(o.stdout.is_empty());
    }
    // A child of the run inherits the filter.
    let p = script(
        d.path(),
        "nested",
        &format!("{} -c \"$1\"", python().expect("py").display()),
    );
    let code = "import socket\ntry:\n socket.socket()\n print('OPEN')\nexcept OSError as e:\n print('DENIED', e.errno)";
    let mut s = spec(p, &[code], d.path());
    s.network = Network::Required;
    let o = with_methods(false, true, || run(&s));
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "DENIED 13");
}

#[test]
fn with_neither_method_a_required_run_is_refused_and_a_best_effort_run_says_so() {
    use runtime::sandbox::testing::with_methods;
    let d = tempfile::tempdir().expect("tmp");
    let mut s = spec(script(d.path(), "fake", "echo ran"), &[], d.path());
    s.network = Network::Required;
    let e = with_methods(false, false, || run_sandboxed(&s, &AtomicBool::new(false))).expect_err("refused");
    assert!(matches!(e, runtime::sandbox::SandboxError::NoIsolation(_)), "{e}");
    assert!(!with_methods(false, false, runtime::sandbox::isolation_supported));
    s.network = Network::BestEffort;
    let o = with_methods(false, false, || run(&s));
    assert_eq!(o.isolation, Isolation::None);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "ran\n");
    // The switch is per thread and restored afterwards.
    assert!(runtime::sandbox::isolation_supported());
}

#[test]
fn a_run_that_takes_too_long_is_stopped_with_everything_it_started() {
    let d = tempfile::tempdir().expect("tmp");
    let p = script(d.path(), "fake", "sleep 100 & echo $!; sleep 100");
    let mut s = spec(p, &[], d.path());
    s.limits.wall_time = Duration::from_millis(500);
    let t = std::time::Instant::now();
    let o = run(&s);
    assert_eq!(o.ended, Ended::TimedOut);
    assert!(t.elapsed() < Duration::from_secs(5));
    let pid: i32 = String::from_utf8_lossy(&o.stdout).trim().parse().expect("pid");
    std::thread::sleep(Duration::from_millis(100));
    assert!(!alive(pid), "the background process was killed with the run");
}

#[test]
fn stop_kills_a_run_at_once() {
    let d = tempfile::tempdir().expect("tmp");
    let p = script(d.path(), "fake", "echo started; sleep 100");
    let s = spec(p, &[], d.path());
    let cancel = Arc::new(AtomicBool::new(false));
    let c2 = cancel.clone();
    let h = std::thread::spawn(move || run_sandboxed(&s, &c2).expect("runs"));
    std::thread::sleep(Duration::from_millis(300));
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    let o = h.join().expect("joined");
    assert_eq!(o.ended, Ended::Cancelled);
    assert_eq!(String::from_utf8_lossy(&o.stdout), "started\n");
}

#[test]
fn floods_of_output_cpu_and_file_limits_stop_the_run() {
    let d = tempfile::tempdir().expect("tmp");
    let p = script(d.path(), "flood", "echo first; yes");
    let mut s = spec(p, &[], d.path());
    s.limits.max_output_bytes = 10_000;
    let o = run(&s);
    assert_eq!(o.ended, Ended::OutputLimit);
    assert_eq!(o.stdout.len(), 10_000);
    assert!(o.stdout.starts_with(b"first\n"));

    let p = script(d.path(), "spin", "while :; do :; done");
    let mut s = spec(p, &[], d.path());
    s.limits.cpu_time = Duration::from_secs(1);
    let o = run(&s);
    assert_eq!(o.ended, Ended::Signalled(24), "SIGXCPU");

    let p = script(d.path(), "big", "head -c 2000000 /dev/zero > big.bin");
    let mut s = spec(p, &[], d.path());
    s.limits.max_file_bytes = 100_000;
    let o = run(&s);
    assert!(
        matches!(o.ended, Ended::Signalled(25) | Ended::Exited(_)),
        "{:?}",
        o.ended
    );
    assert!(
        std::fs::metadata(d.path().join("big.bin"))
            .map(|m| m.len())
            .unwrap_or(0)
            <= 100_000
    );
}

#[test]
fn memory_is_limited_where_python_is_installed() {
    let py = Path::new("/usr/local/bin/python3");
    if !py.exists() {
        eprintln!("python3 not installed: skipped");
        return;
    }
    let d = tempfile::tempdir().expect("tmp");
    let mut s = spec(
        py.to_path_buf(),
        &["-c", "x = bytearray(1500 * 1024 * 1024); print('allocated')"],
        d.path(),
    );
    s.limits.memory_bytes = 512 * 1024 * 1024;
    let o = run(&s);
    assert_ne!(o.ended, Ended::Exited(0));
    assert!(String::from_utf8_lossy(&o.stderr).contains("MemoryError"));
}

#[test]
fn a_missing_interpreter_is_reported() {
    let d = tempfile::tempdir().expect("tmp");
    let s = spec(d.path().join("no-such-python"), &[], d.path());
    let e = run_sandboxed(&s, &AtomicBool::new(false)).expect_err("missing");
    assert!(e.to_string().contains("no-such-python"));
}

/// Audit 2026-12: blocking the network is not enough if the code can write anywhere: a line
/// added to a shell start-up file or an autostart entry would run later, outside the sandbox,
/// with the network. Writes are confined to the run's own folder; reading is not.
#[test]
fn a_run_writes_only_inside_its_own_folder() {
    let scratch = tempfile::tempdir().expect("scratch");
    let elsewhere = tempfile::tempdir().expect("elsewhere");
    let outside = elsewhere.path().join("bashrc");
    std::fs::write(&outside, "kept\n").expect("outside file");
    let p = script(
        scratch.path(),
        "fake-python",
        &format!(
            "mkdir -p outputs && echo inside > outputs/ok.txt; \
             echo planted >> '{o}' 2>/dev/null && echo APPENDED; \
             echo new > '{d}/new.txt' 2>/dev/null && echo CREATED; \
             mv outputs/ok.txt '{d}/moved.txt' 2>/dev/null && echo MOVED; \
             cat '{o}'; echo quiet > /dev/null && echo DEVNULL",
            o = outside.display(),
            d = elsewhere.path().display()
        ),
    );
    let o = run(&spec(p, &[], scratch.path()));
    let out = String::from_utf8_lossy(&o.stdout);
    assert_eq!(
        o.ended,
        Ended::Exited(0),
        "{out} {}",
        String::from_utf8_lossy(&o.stderr)
    );
    if !runtime::sandbox::files_confinement_supported() {
        assert!(!o.files_confined, "never claimed where it is not in place");
        eprintln!("Landlock is not available in this kernel: confinement not tested here");
        return;
    }
    assert!(o.files_confined, "the outcome says writes were confined");
    assert!(out.contains("kept"), "reading outside still works: {out}");
    assert!(out.contains("DEVNULL"), "{out}");
    for refused in ["APPENDED", "CREATED", "MOVED"] {
        assert!(
            !out.contains(refused),
            "{refused} outside the run's folder: {out}"
        );
    }
    assert_eq!(std::fs::read_to_string(&outside).expect("read"), "kept\n");
    assert!(!elsewhere.path().join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(scratch.path().join("outputs/ok.txt")).expect("inside"),
        "inside\n"
    );
}

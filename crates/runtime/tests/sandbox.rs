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
    }
}

fn run(s: &SandboxSpec) -> runtime::sandbox::SandboxOutcome {
    run_sandboxed(s, &AtomicBool::new(false)).expect("runs")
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

#[test]
fn the_network_is_not_there() {
    if !runtime::sandbox::isolation_supported() {
        // Some systems (Ubuntu 24.04's AppArmor policy, GitHub's runners) refuse network
        // namespaces; then a required-isolation run must be refused, never run unisolated.
        let d = tempfile::tempdir().expect("tmp");
        let mut s = spec(script(d.path(), "fake", "echo ran"), &[], d.path());
        s.network = Network::Required;
        assert!(matches!(
            run_sandboxed(&s, &AtomicBool::new(false)),
            Err(runtime::sandbox::SandboxError::NoIsolation(_))
        ));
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
    let py = Path::new("/usr/local/bin/python3");
    let py = if py.exists() {
        py.to_path_buf()
    } else {
        PathBuf::from("/usr/bin/python3")
    };
    if py.exists() {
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

//! Acceptance tests for T3.4. Linux: timeout, output cap, failure reporting, supervision.
//! Windows (CI): additionally the Job Object's memory limit and no-child-processes rule.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use runtime::{run_limited, Limits, RestartPolicy, RunError, Supervisor, SupervisorState};

fn helper() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_bp-test-child"))
}

fn run(args: &[&str], input: &[u8], limits: &Limits) -> Result<Vec<u8>, RunError> {
    run_limited(
        &helper(),
        &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        input,
        limits,
    )
}

#[test]
fn input_goes_in_and_output_comes_back() {
    let input = vec![42u8; 3 * 1024 * 1024];
    assert_eq!(run(&["echo"], &input, &Limits::default()).expect("echo"), input);
}

#[test]
fn a_file_handle_can_be_the_input_without_copying_it() {
    let dir = std::env::temp_dir().join(format!("folio-limits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("input.bin");
    std::fs::write(&path, b"read where it is").expect("write");
    let f = std::fs::File::open(&path).expect("open");
    let out =
        runtime::run_limited_file(&helper(), &["echo".to_string()], f, &Limits::default()).expect("echo");
    assert_eq!(out, b"read where it is");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_child_that_runs_too_long_is_stopped() {
    let limits = Limits {
        wall_time: Duration::from_millis(300),
        ..Limits::default()
    };
    let t = Instant::now();
    assert_eq!(
        run(&["sleep", "30000"], b"", &limits),
        Err(RunError::TimedOut(limits.wall_time))
    );
    assert!(t.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_child_that_floods_output_is_stopped() {
    let limits = Limits {
        max_output_bytes: 1024 * 1024,
        ..Limits::default()
    };
    assert_eq!(
        run(&["spam", "500000000"], b"", &limits),
        Err(RunError::OutputTooLarge(1024 * 1024))
    );
}

#[test]
fn a_failing_child_reports_its_exit_code_and_error_output() {
    match run(&["fail", "bad input"], b"", &Limits::default()) {
        Err(RunError::Failed { code, stderr }) => {
            assert_eq!(code, Some(3));
            assert!(stderr.contains("helper refused: bad input"));
        }
        other => panic!("expected failure, got {other:?}"),
    }
}

#[test]
fn a_missing_program_is_reported_not_panicked() {
    let r = run_limited(&PathBuf::from("/no/such/helper"), &[], b"", &Limits::default());
    assert!(matches!(r, Err(RunError::Spawn(_))));
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn a_child_over_its_memory_limit_is_stopped() {
    let limits = Limits {
        memory_bytes: 64 * 1024 * 1024,
        ..Limits::default()
    };
    // Within the limit: fine.
    assert!(run(&["alloc", "16"], b"", &limits).is_ok());
    // Over it: the allocation fails inside the child and it is stopped.
    assert!(matches!(
        run(&["alloc", "256"], b"", &limits),
        Err(RunError::Failed { .. })
    ));
}

#[cfg(windows)]
#[test]
fn windows_job_object_forbids_child_processes() {
    match run(&["spawn"], b"", &Limits::default()) {
        Err(RunError::Failed { code, .. }) => assert_eq!(code, Some(4)),
        other => panic!("the helper must not be able to start a process: {other:?}"),
    }
}

fn quick() -> RestartPolicy {
    RestartPolicy {
        initial_backoff: Duration::from_millis(20),
        max_backoff: Duration::from_millis(80),
        max_consecutive_failures: 4,
        healthy_after: Duration::from_secs(10),
    }
}

#[test]
fn a_crashing_child_is_restarted_with_backoff_then_given_up_on() {
    let start = Instant::now();
    let s = Supervisor::start(
        || {
            let mut c = Command::new(helper());
            c.arg("fail").arg("x");
            c
        },
        quick(),
    );
    while s.state() != SupervisorState::GaveUp && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(s.state(), SupervisorState::GaveUp);
    assert_eq!(s.starts(), 4);
    // Backoff 20 + 40 + 80 ms between the four starts: at least 140 ms in total.
    assert!(
        start.elapsed() >= Duration::from_millis(140),
        "{:?}",
        start.elapsed()
    );
}

#[test]
fn a_killed_child_is_restarted_and_stop_ends_it() {
    let s = Supervisor::start(
        || {
            let mut c = Command::new(helper());
            c.arg("sleep").arg("60000");
            c
        },
        quick(),
    );
    let wait_pid = |s: &Supervisor| {
        let t = Instant::now();
        while s.pid().is_none() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        s.pid()
    };
    let first = wait_pid(&s).expect("running");
    s.kill_current();
    // A loaded machine (Windows CI) can take seconds to reap the killed child and start the
    // next one: wait for the replacement itself, and say what the supervisor saw if it never came.
    // Read the pid once per look: reading it twice can see the old one, then none (killed), and
    // stop waiting too early.
    let t = Instant::now();
    let now = loop {
        let p = s.pid();
        if (p.is_some() && p != Some(first)) || t.elapsed() >= Duration::from_secs(30) {
            break p;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(
        now.is_some() && now != Some(first),
        "a new process replaced the killed one: pid {now:?} (was {first}), state {:?}, starts {}, after {:?}",
        s.state(),
        s.starts(),
        t.elapsed()
    );
    assert_eq!(s.starts(), 2);
    let t = Instant::now();
    s.stop();
    assert!(
        t.elapsed() < Duration::from_secs(2),
        "stop is prompt even with a long-running child"
    );
}

#[test]
fn a_refused_launch_starts_nothing_and_is_not_retried() {
    let s = Supervisor::start_with(
        Box::new(|| Err("files changed since install".to_string())),
        quick(),
        None,
    );
    let t = Instant::now();
    while s.state() != SupervisorState::Refused && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.state(), SupervisorState::Refused);
    assert_eq!(s.starts(), 0, "nothing was started");
    assert_eq!(s.last_error().as_deref(), Some("files changed since install"));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.starts(), 0, "and it is not retried");
}

/// A supervised child dies with its parent, even when the parent is killed outright (Linux:
/// parent-death signal; Windows: the Job Object, covered by its own tests).
#[cfg(target_os = "linux")]
#[test]
fn a_supervised_child_dies_when_folio_is_killed() {
    use std::io::BufRead;
    let mut parent = std::process::Command::new(env!("CARGO_BIN_EXE_bp-test-child"))
        .arg("supervise")
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    let mut line = String::new();
    std::io::BufReader::new(parent.stdout.take().expect("stdout"))
        .read_line(&mut line)
        .expect("pid");
    let child: u32 = line.trim().parse().expect("pid number");
    let alive = |pid: u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .map(|s| !s.split_whitespace().nth(2).is_some_and(|st| st == "Z"))
            .unwrap_or(false)
    };
    assert!(alive(child));
    parent.kill().expect("kill -9 the parent");
    let _ = parent.wait();
    let t = Instant::now();
    while alive(child) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!alive(child), "the child outlived its killed parent");
}

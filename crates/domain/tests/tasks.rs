//! Acceptance tests for T3.1 (tasks core + scheduler).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use csm::{Actor, CommandEnvelope, ErrorCode, ResourceClass, Revision, Target, TaskState};
use domain::migrations::APP;
use domain::scheduler::{Job, Scheduler, SchedulerConfig};
use domain::tasks::{self, NewTask};
use domain::{audit, Core, Policy, Session};
use serde_json::json;
use storage::Database;

const APP_VERSION: u32 = domain::migrations::APP_DB_VERSION;

fn app_db(dir: &Path) -> PathBuf {
    let path = dir.join("app.sqlite");
    drop(Database::open(&path, APP, &dir.join("backups")).expect("app db"));
    path
}

fn scheduler(dir: &Path) -> Scheduler {
    Scheduler::start(SchedulerConfig {
        app_db: dir.join("app.sqlite"),
        app_db_version: APP_VERSION,
        data_root: dir.to_path_buf(),
        limits: SchedulerConfig::default_limits(),
        notify: Arc::new(|| {}),
    })
}

fn enqueue(path: &Path, kind: &str, class: ResourceClass, n: usize) -> Vec<csm::TaskSummary> {
    let conn = storage::connect(path, APP_VERSION).expect("conn");
    // tasks::enqueue runs inside the caller's transaction (as the pipeline does), so the
    // scheduler never sees a task before its `task.queued` is recorded.
    (0..n)
        .map(|i| {
            let tx = conn.unchecked_transaction().expect("tx");
            let t = tasks::enqueue(
                &tx,
                &Actor::user(),
                "test",
                NewTask {
                    project_id: None,
                    kind,
                    class,
                    label: &format!("{kind} {i}"),
                    input: json!({ "i": i }),
                },
            )
            .expect("enqueue");
            tx.commit().expect("commit");
            t
        })
        .collect()
}

fn state_of(path: &Path, t: &csm::TaskSummary) -> TaskState {
    let conn = storage::connect(path, APP_VERSION).expect("conn");
    tasks::get(&conn, t.id).expect("get").expect("exists").state
}

/// A job that sleeps while counting how many of its kind run at once.
fn counting_job(current: Arc<AtomicUsize>, peak: Arc<AtomicUsize>) -> Job {
    Arc::new(move |_ctx, _input| {
        let now = current.fetch_add(1, Ordering::SeqCst) + 1;
        peak.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(60));
        current.fetch_sub(1, Ordering::SeqCst);
        Ok(json!("done"))
    })
}

#[test]
fn concurrency_limits_hold_per_resource_class() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let s = scheduler(dir.path());
    let (io_now, io_peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (ex_now, ex_peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let io = enqueue(&path, "test.io", ResourceClass::Io, 6);
    let ex = enqueue(&path, "test.extract", ResourceClass::Extract, 3);
    s.register("test.io", counting_job(io_now, io_peak.clone()));
    s.register("test.extract", counting_job(ex_now, ex_peak.clone()));
    assert!(s.wait_idle(Duration::from_secs(10)), "all work finishes");
    assert_eq!(io_peak.load(Ordering::SeqCst), 2, "I/O never exceeds 2 at once");
    assert_eq!(
        ex_peak.load(Ordering::SeqCst),
        1,
        "extraction never exceeds 1 at once"
    );
    for t in io.iter().chain(&ex) {
        assert_eq!(state_of(&path, t), TaskState::Succeeded);
    }
}

#[test]
fn every_illegal_transition_is_refused_and_changes_nothing() {
    use TaskState::*;
    let all = [Queued, Running, Succeeded, Failed, Cancelled, Interrupted];
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let conn = storage::connect(&path, APP_VERSION).expect("conn");
    for from in all {
        for to in all {
            let t = enqueue(&path, "test.none", ResourceClass::Io, 1).remove(0);
            // Walk the task to `from` along legal steps.
            let path_to: &[TaskState] = match from {
                Queued => &[],
                Running => &[Running],
                Succeeded => &[Running, Succeeded],
                Failed => &[Running, Failed],
                Cancelled => &[Cancelled],
                Interrupted => &[Interrupted],
            };
            for step in path_to {
                tasks::transition(&conn, &Actor::System, "t", t.id, *step, None, None).expect("legal step");
            }
            let before = tasks::get(&conn, t.id).expect("get").expect("t");
            let r = tasks::transition(&conn, &Actor::System, "t", t.id, to, None, None);
            if from.can_become(to) {
                assert!(r.is_ok(), "{from:?} -> {to:?} should be allowed");
            } else {
                assert!(r.is_err(), "{from:?} -> {to:?} must be refused");
                assert_eq!(
                    tasks::get(&conn, t.id).expect("get").expect("t"),
                    before,
                    "nothing changed"
                );
            }
        }
    }
    // Terminal states never move again.
    for t in [Succeeded, Cancelled] {
        assert!(all.iter().all(|to| !t.can_become(*to)));
    }
}

#[test]
fn work_without_a_registered_worker_stays_queued_never_running() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let s = scheduler(dir.path());
    let t = enqueue(&path, "unknown.kind", ResourceClass::Io, 1).remove(0);
    s.poke();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(state_of(&path, &t), TaskState::Queued);
}

#[test]
fn cancel_stops_queued_tasks_at_once_and_running_ones_at_their_next_check() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let mut policy = Policy::new();
    tasks::grant(&mut policy);
    let mut core = Core::new(
        Database::open(&path, APP, &dir.path().join("b")).expect("db"),
        policy,
    );
    tasks::register(&mut core);
    let cancel = |core: &mut Core, t: &csm::TaskSummary| {
        let mut c = CommandEnvelope::new(tasks::CANCEL, None, json!({}));
        c.target = Some(Target {
            record_id: t.id.to_string(),
            expected_revision: Some(Revision(0)),
        });
        core.execute(&Session::new(Actor::user()), &c)
    };

    let queued = enqueue(&path, "test.slow", ResourceClass::Io, 1).remove(0);
    cancel(&mut core, &queued).expect("cancel queued");
    assert_eq!(state_of(&path, &queued), TaskState::Cancelled);

    let s = scheduler(dir.path());
    s.register(
        "test.slow",
        Arc::new(|ctx, _| {
            for i in 0..500u64 {
                ctx.progress(i, Some(500))?;
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(json!("finished"))
        }),
    );
    let running = enqueue(&path, "test.slow", ResourceClass::Io, 1).remove(0);
    s.poke();
    while state_of(&path, &running) != TaskState::Running {
        std::thread::sleep(Duration::from_millis(10));
    }
    cancel(&mut core, &running).expect("cancel running");
    assert!(s.wait_idle(Duration::from_secs(5)));
    assert_eq!(state_of(&path, &running), TaskState::Cancelled);
    // A finished task cannot be cancelled.
    assert_eq!(
        cancel(&mut core, &running).expect_err("done").code,
        ErrorCode::ValidationPayload
    );
    // The assistant cannot cancel anyone's work.
    let agent = Session::new(Actor::Assistant {
        session_id: csm::Id::new(),
    });
    let mut c = CommandEnvelope::new(tasks::CANCEL, None, json!({}));
    c.target = Some(Target {
        record_id: running.id.to_string(),
        expected_revision: None,
    });
    assert_eq!(
        core.execute(&agent, &c).expect_err("denied").code,
        ErrorCode::AuthDenied
    );
}

#[test]
fn a_panicking_job_fails_its_task_and_the_scheduler_keeps_going() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let s = scheduler(dir.path());
    s.register("test.panic", Arc::new(|_, _| panic!("boom")));
    s.register("test.ok", Arc::new(|_, _| Ok(json!(1))));
    let bad = enqueue(&path, "test.panic", ResourceClass::Io, 1).remove(0);
    let good = enqueue(&path, "test.ok", ResourceClass::Io, 1).remove(0);
    assert!(s.wait_idle(Duration::from_secs(5)));
    assert_eq!(state_of(&path, &bad), TaskState::Failed);
    assert_eq!(state_of(&path, &good), TaskState::Succeeded);
}

#[test]
fn progress_is_counted_and_evented_but_only_state_changes_are_audited() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let s = scheduler(dir.path());
    s.register(
        "test.count",
        Arc::new(|ctx, _| {
            for i in 0..=4u64 {
                ctx.progress(i * 25, Some(100))?;
                std::thread::sleep(Duration::from_millis(300));
            }
            Ok(json!("ok"))
        }),
    );
    let t = enqueue(&path, "test.count", ResourceClass::Io, 1).remove(0);
    assert!(s.wait_idle(Duration::from_secs(5)));
    let conn = storage::connect(&path, APP_VERSION).expect("conn");
    let done = tasks::get(&conn, t.id).expect("get").expect("t");
    assert_eq!((done.progress_done, done.progress_total), (Some(100), Some(100)));
    let outbox: Vec<String> = conn
        .prepare("SELECT envelope FROM outbox ORDER BY sequence")
        .expect("prep")
        .query_map([], |r| r.get(0))
        .expect("q")
        .collect::<Result<_, _>>()
        .expect("rows");
    let progress_events = outbox.iter().filter(|e| e.contains("\"task.progress\"")).count();
    assert!(
        progress_events >= 4,
        "real progress reached the UI ({progress_events})"
    );
    let audited: Vec<String> = audit::since(&conn, 0, 100)
        .expect("a")
        .into_iter()
        .map(|e| e.event_type)
        .collect();
    assert_eq!(audited, vec!["task.queued", "task.running", "task.succeeded"]);
}

#[test]
fn a_killed_process_leaves_tasks_interrupted_never_silently_running() {
    // Run the helper below in a child process; it aborts while its task is running.
    let dir = tempfile::tempdir().expect("tmp");
    let path = app_db(dir.path());
    let status = std::process::Command::new(std::env::current_exe().expect("exe"))
        .args([
            "--exact",
            "crash_helper_child",
            "--nocapture",
            "--include-ignored",
        ])
        .env("BP_CRASH_DIR", dir.path())
        .status()
        .expect("spawn child");
    assert!(!status.success(), "the child was killed mid-task");
    let mut conn = storage::connect(&path, APP_VERSION).expect("conn");
    let before = tasks::list(&conn, None, 10).expect("list");
    assert_eq!(before.len(), 2);
    assert!(
        before.iter().any(|t| t.state == TaskState::Running),
        "the database still says running"
    );

    // Next start-up:
    assert_eq!(tasks::recover(&mut conn).expect("recover"), 2);
    for t in tasks::list(&conn, None, 10).expect("list") {
        assert_eq!(t.state, TaskState::Interrupted);
        assert!(t.error.as_deref().is_some_and(|e| e.contains("Retry")));
    }

    // Retrying puts it back in the queue and it runs to completion.
    let t = tasks::list(&conn, None, 10).expect("list").remove(0);
    tasks::transition(
        &conn,
        &Actor::user(),
        "retry",
        t.id,
        TaskState::Queued,
        None,
        None,
    )
    .expect("retry");
    let s = scheduler(dir.path());
    s.register("test.crash", Arc::new(|_, _| Ok(json!("second time lucky"))));
    assert!(s.wait_idle(Duration::from_secs(5)));
    assert_eq!(state_of(&path, &t), TaskState::Succeeded);
}

/// Child half of the crash test. Ignored unless the parent test runs it.
#[test]
#[ignore]
fn crash_helper_child() {
    let Some(dir) = std::env::var_os("BP_CRASH_DIR") else {
        return;
    };
    let dir = PathBuf::from(dir);
    let path = dir.join("app.sqlite");
    let mut limits = HashMap::new();
    limits.insert(ResourceClass::Io, 1);
    let s = Scheduler::start(SchedulerConfig {
        app_db: path.clone(),
        app_db_version: APP_VERSION,
        data_root: dir.clone(),
        limits,
        notify: Arc::new(|| {}),
    });
    enqueue(&path, "test.crash", ResourceClass::Io, 2); // one runs, one waits
    s.register(
        "test.crash",
        Arc::new(|_, _| {
            std::thread::sleep(Duration::from_secs(60));
            Ok(json!("never"))
        }),
    );
    let conn = storage::connect(&path, APP_VERSION).expect("conn");
    loop {
        let running: i64 = conn
            .query_row("SELECT COUNT(*) FROM tasks WHERE state = 'running'", [], |r| {
                r.get(0)
            })
            .expect("count");
        if running == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::process::abort(); // no clean-up, no destructors: like a crash or a killed process
}

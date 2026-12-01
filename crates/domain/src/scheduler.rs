//! The one scheduler (T3.1): runs queued tasks on worker threads, never more at once per resource
//! class than its limit (I/O 2, extraction 1, inference 1 by default).
//!
//! Workers use their own database connections (WAL lets them write while the UI reads).
//! After every committed state change the scheduler calls `notify`, which the desktop shell uses
//! to deliver outbox events to the window.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::Value;

use csm::{kinds, Actor, Id, ResourceClass, TaskState, TaskSummary};

use crate::tasks;

/// Why a job did not succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobFailure {
    /// A user-facing reason.
    Failed(String),
    /// The job noticed a cancel request and stopped.
    Cancelled,
}

/// What a running job may do: report counted progress, check for cancellation, read its input.
pub struct JobCtx<'a> {
    pub task: &'a TaskSummary,
    conn: &'a Connection,
    root: &'a Path,
    inner: &'a Inner,
    last_progress: std::cell::Cell<Option<Instant>>,
    last_cancel_check: std::cell::Cell<Option<Instant>>,
    cancelled: std::cell::Cell<bool>,
}

impl JobCtx<'_> {
    /// Folio's data folder.
    pub fn data_root(&self) -> &Path {
        self.root
    }
    /// The app database (the registry of projects), for looking things up.
    pub fn app(&self) -> &Connection {
        self.conn
    }
    /// Queue follow-up work (e.g. extraction after an import). Audited like any task.
    pub fn enqueue(&self, t: tasks::NewTask<'_>) -> rusqlite::Result<TaskSummary> {
        let task = tasks::enqueue(self.conn, &Actor::System, &self.task.id.to_string(), t)?;
        poke(self.inner);
        Ok(task)
    }
    /// Tell the shell that this job committed a change (so events reach the window now).
    pub fn changed(&self) {
        (self.inner.cfg.notify)();
    }
    /// Report counted progress. Throttled to about four updates a second (the final value is
    /// always written). Returns `Err(Cancelled)` if the user asked the task to stop.
    pub fn progress(&self, done: u64, total: Option<u64>) -> Result<(), JobFailure> {
        let now = Instant::now();
        let finished = total.is_some_and(|t| done >= t);
        if finished
            || self
                .last_progress
                .get()
                .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(250))
        {
            self.last_progress.set(Some(now));
            if let Err(e) = tasks::progress(self.conn, self.task.id, done, total) {
                tracing::warn!(error = %e, "could not record task progress");
            }
        }
        if self.cancel_requested() {
            Err(JobFailure::Cancelled)
        } else {
            Ok(())
        }
    }
    /// Has the user asked this task to stop? Checked at most every 100 ms.
    pub fn cancel_requested(&self) -> bool {
        if self.cancelled.get() {
            return true;
        }
        let now = Instant::now();
        if self
            .last_cancel_check
            .get()
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(100))
        {
            self.last_cancel_check.set(Some(now));
            if tasks::cancel_requested(self.conn, self.task.id).unwrap_or(false) {
                self.cancelled.set(true);
            }
        }
        self.cancelled.get()
    }
}

pub type Job = Arc<dyn Fn(&JobCtx<'_>, &Value) -> Result<Value, JobFailure> + Send + Sync>;

pub struct SchedulerConfig {
    pub app_db: PathBuf,
    pub app_db_version: u32,
    pub data_root: PathBuf,
    pub limits: HashMap<ResourceClass, usize>,
    /// Called after every committed change made by the scheduler or a job.
    pub notify: Arc<dyn Fn() + Send + Sync>,
}

impl SchedulerConfig {
    pub fn default_limits() -> HashMap<ResourceClass, usize> {
        HashMap::from([
            (ResourceClass::Io, 2),
            (ResourceClass::Extract, 1),
            (ResourceClass::Inference, 1),
        ])
    }
}

struct Inner {
    cfg: SchedulerConfig,
    jobs: Mutex<HashMap<String, Job>>,
    running: Mutex<HashMap<ResourceClass, usize>>,
    wake: Condvar,
    wake_lock: Mutex<bool>,
    stop: AtomicBool,
}

pub struct Scheduler {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

impl Scheduler {
    pub fn start(cfg: SchedulerConfig) -> Self {
        let inner = Arc::new(Inner {
            cfg,
            jobs: Mutex::new(HashMap::new()),
            running: Mutex::new(HashMap::new()),
            wake: Condvar::new(),
            wake_lock: Mutex::new(false),
            stop: AtomicBool::new(false),
        });
        let loop_inner = inner.clone();
        let thread = std::thread::Builder::new()
            .name("scheduler".into())
            .spawn(move || run_loop(&loop_inner))
            .ok();
        Self { inner, thread }
    }

    /// Register the job that runs tasks of `kind`.
    pub fn register(&self, kind: &str, job: Job) {
        if let Ok(mut jobs) = self.inner.jobs.lock() {
            jobs.insert(kind.to_string(), job);
        }
        self.poke();
    }

    /// Look at the queue now (call after enqueueing or cancelling).
    pub fn poke(&self) {
        poke(&self.inner);
    }

    /// Tasks currently running per class (for tests and the status bar).
    pub fn running(&self) -> HashMap<ResourceClass, usize> {
        self.inner.running.lock().map(|r| r.clone()).unwrap_or_default()
    }

    /// Wait until nothing is running or queued, up to `timeout`. Returns true if idle.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            // The database is the truth: a task is "running" there before a worker starts and until
            // its outcome is written. (Reading the in-memory slot count first and the queue second
            // could miss a task moving from one to the other.)
            let pending = storage::connect(&self.inner.cfg.app_db, self.inner.cfg.app_db_version)
                .ok()
                .and_then(|c| {
                    c.query_row(
                        "SELECT COUNT(*) FROM tasks WHERE state IN ('queued', 'running')",
                        [],
                        |r| r.get::<_, i64>(0),
                    )
                    .ok()
                })
                .unwrap_or(1);
            if pending == 0 && self.running().values().all(|n| *n == 0) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }
}

impl Drop for Scheduler {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        poke(&self.inner);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn poke(inner: &Inner) {
    if let Ok(mut flag) = inner.wake_lock.lock() {
        *flag = true;
        inner.wake.notify_all();
    }
}

fn run_loop(inner: &Arc<Inner>) {
    let conn = match storage::connect(&inner.cfg.app_db, inner.cfg.app_db_version) {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "scheduler could not open the app database; background work is off");
            return;
        }
    };
    while !inner.stop.load(Ordering::SeqCst) {
        start_ready(inner, &conn);
        let Ok(mut flag) = inner.wake_lock.lock() else {
            return;
        };
        if !*flag {
            flag = match inner.wake.wait_timeout(flag, Duration::from_millis(500)) {
                Ok((f, _)) => f,
                Err(_) => return,
            };
        }
        *flag = false;
    }
}

/// Start every queued task whose job is registered and whose class has room, oldest first.
fn start_ready(inner: &Arc<Inner>, conn: &Connection) {
    let queued = match queued(conn) {
        Ok(q) => q,
        Err(e) => {
            tracing::warn!(error = %e, "could not read the task queue");
            return;
        }
    };
    for (id, kind, class) in queued {
        if inner.stop.load(Ordering::SeqCst) {
            return;
        }
        let Some(job) = inner.jobs.lock().ok().and_then(|j| j.get(&kind).cloned()) else {
            continue; // no worker for this kind yet: it stays queued
        };
        let limit = inner.cfg.limits.get(&class).copied().unwrap_or(1);
        {
            let Ok(mut running) = inner.running.lock() else {
                return;
            };
            let n = running.entry(class).or_insert(0);
            if *n >= limit {
                continue;
            }
            *n += 1;
        }
        match tasks::transition(
            conn,
            &Actor::System,
            "scheduler",
            id,
            TaskState::Running,
            None,
            None,
        ) {
            Ok(task) => {
                (inner.cfg.notify)();
                let worker = inner.clone();
                let spawned = std::thread::Builder::new()
                    .name(format!("task-{}", class.as_str()))
                    .spawn(move || run_job(&worker, task, job, class));
                if spawned.is_err() {
                    release(inner, class);
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not start a task");
                release(inner, class);
            }
        }
    }
}

fn queued(conn: &Connection) -> rusqlite::Result<Vec<(Id<kinds::Task>, String, ResourceClass)>> {
    let mut st = conn.prepare(
        "SELECT id, kind, resource_class FROM tasks WHERE state = 'queued' ORDER BY created_at, id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, kind, class) = row?;
        if let (Ok(id), Some(class)) = (id.parse(), ResourceClass::parse(&class)) {
            out.push((id, kind, class));
        }
    }
    Ok(out)
}

fn release(inner: &Inner, class: ResourceClass) {
    if let Ok(mut running) = inner.running.lock() {
        if let Some(n) = running.get_mut(&class) {
            *n = n.saturating_sub(1);
        }
    }
    poke(inner);
}

fn run_job(inner: &Arc<Inner>, task: TaskSummary, job: Job, class: ResourceClass) {
    let outcome = match storage::connect(&inner.cfg.app_db, inner.cfg.app_db_version) {
        Ok(conn) => {
            let input = tasks::input(&conn, task.id).unwrap_or(Value::Null);
            let ctx = JobCtx {
                task: &task,
                conn: &conn,
                root: &inner.cfg.data_root,
                inner,
                last_progress: Default::default(),
                last_cancel_check: Default::default(),
                cancelled: Default::default(),
            };
            // A panicking job must not take the scheduler down or leave the task "running".
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&ctx, &input)))
                .unwrap_or_else(|_| Err(JobFailure::Failed("The task stopped unexpectedly.".into())));
            let (to, value, error) = match &result {
                Ok(v) => (TaskState::Succeeded, Some(v), None),
                Err(JobFailure::Cancelled) => (TaskState::Cancelled, None, Some("Cancelled.")),
                Err(JobFailure::Failed(reason)) => (TaskState::Failed, None, Some(reason.as_str())),
            };
            tasks::transition(&conn, &Actor::System, "scheduler", task.id, to, value, error).map(|_| ())
        }
        Err(e) => {
            tracing::error!(error = %e, "worker could not open the app database");
            Ok(())
        }
    };
    if let Err(e) = outcome {
        tracing::error!(error = %e, "could not record a task's outcome");
    }
    release(inner, class);
    (inner.cfg.notify)();
}

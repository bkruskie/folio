//! `tasks` domain module (T3.1): the only writer of tasks.
//!
//! * One task store (app database) for every kind of background work.
//! * State changes follow [`TaskState::can_become`]; anything else is refused.
//! * State changes are events and are audited. Progress updates are events (so the UI can show
//!   real progress) but are not audited (they are not decisions, and would flood the log).
//! * [`recover`] runs at start-up: anything queued or running when Folio stopped becomes
//!   `interrupted`. Nothing is ever shown as running unless a worker is actually running it.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, Actor, ErrorCode, ErrorEnvelope, EventEnvelope, Id, ResourceClass, Revision, TaskState,
    TaskSummary,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const CANCEL: &str = "task.cancel";
pub const RETRY: &str = "task.retry";

/// App-database migration: tasks and their event log.
pub const TASKS_V1: Migration = Migration {
    version: 5,
    name: "tasks",
    sql: "
        CREATE TABLE tasks (
            id               TEXT PRIMARY KEY,
            project_id       TEXT,
            kind             TEXT NOT NULL,
            resource_class   TEXT NOT NULL CHECK (resource_class IN ('io', 'extract', 'inference')),
            label            TEXT NOT NULL,
            state            TEXT NOT NULL CHECK (state IN
                               ('queued', 'running', 'succeeded', 'failed', 'cancelled', 'interrupted')),
            input            TEXT NOT NULL,
            result           TEXT,
            error            TEXT,
            progress_done    INTEGER,
            progress_total   INTEGER,
            cancel_requested INTEGER NOT NULL DEFAULT 0,
            revision         INTEGER NOT NULL,
            created_at       INTEGER NOT NULL,
            started_at       INTEGER,
            finished_at      INTEGER,
            updated_at       INTEGER NOT NULL
        );
        CREATE INDEX tasks_queue ON tasks (state, created_at);
        CREATE TABLE task_events (
            seq     INTEGER PRIMARY KEY AUTOINCREMENT,
            task_id TEXT NOT NULL,
            at      INTEGER NOT NULL,
            kind    TEXT NOT NULL,
            detail  TEXT NOT NULL
        );
        CREATE TRIGGER task_events_no_update BEFORE UPDATE ON task_events
            BEGIN SELECT RAISE(ABORT, 'task events are append-only'); END;
        CREATE TRIGGER task_events_no_delete BEFORE DELETE ON task_events
            BEGIN SELECT RAISE(ABORT, 'task events are append-only'); END;
    ",
};

/// Users may cancel or retry their tasks. Agents may not touch other work.
pub fn grant(policy: &mut Policy) {
    policy.grant(CANCEL, &[ActorClass::User]);
    policy.grant(RETRY, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: CANCEL,
        scope: Scope::App,
        handler: cancel_handler,
    })
    .register(CommandSpec {
        command_type: RETRY,
        scope: Scope::App,
        handler: retry_handler,
    });
}

/// Something new for a worker to do.
pub struct NewTask<'a> {
    pub project_id: Option<Id<kinds::Project>>,
    pub kind: &'a str,
    pub class: ResourceClass,
    pub label: &'a str,
    pub input: Value,
}

/// Queue a task (inside the caller's transaction). Emits and audits `task.queued`.
pub fn enqueue(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    t: NewTask<'_>,
) -> rusqlite::Result<TaskSummary> {
    let id: Id<kinds::Task> = Id::new();
    let now = csm::now_ms();
    conn.execute(
        "INSERT INTO tasks (id, project_id, kind, resource_class, label, state, input, revision, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, 1, ?7, ?7)",
        params![
            id.to_string(),
            t.project_id.map(|p| p.to_string()),
            t.kind,
            t.class.as_str(),
            t.label,
            t.input.to_string(),
            now
        ],
    )?;
    log(conn, id, "queued", &json!({}))?;
    let task = get(conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
    emit(conn, actor, correlation, "task.queued", &task, true)?;
    Ok(task)
}

/// Change a task's state, refusing anything [`TaskState::can_become`] does not allow.
/// `detail` is recorded in the task's event log; `error` is the user-facing reason.
pub fn transition(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    id: Id<kinds::Task>,
    to: TaskState,
    result: Option<&Value>,
    error: Option<&str>,
) -> Result<TaskSummary, TransitionError> {
    let current = get(conn, id)?.ok_or(TransitionError::NotFound)?;
    if !current.state.can_become(to) {
        return Err(TransitionError::Illegal {
            from: current.state,
            to,
        });
    }
    let now = csm::now_ms();
    let (started, finished) = match to {
        TaskState::Running => (Some(now), None),
        TaskState::Queued => (None, None),
        _ => (None, Some(now)),
    };
    let changed = conn.execute(
        "UPDATE tasks SET state = ?1, result = COALESCE(?2, result), error = ?3,
             started_at = COALESCE(?4, started_at), finished_at = ?5,
             cancel_requested = CASE WHEN ?1 = 'queued' THEN 0 ELSE cancel_requested END,
             progress_done = CASE WHEN ?1 = 'queued' THEN NULL ELSE progress_done END,
             progress_total = CASE WHEN ?1 = 'queued' THEN NULL ELSE progress_total END,
             revision = revision + 1, updated_at = ?6
         WHERE id = ?7 AND state = ?8",
        params![
            to.as_str(),
            result.map(Value::to_string),
            error,
            started,
            finished,
            now,
            id.to_string(),
            current.state.as_str()
        ],
    )?;
    if changed != 1 {
        // Someone else changed it between our read and write (another worker or a command).
        return Err(TransitionError::Raced);
    }
    log(
        conn,
        id,
        to.as_str(),
        &json!({ "from": current.state.as_str(), "error": error }),
    )?;
    let task = get(conn, id)?.ok_or(TransitionError::NotFound)?;
    emit(
        conn,
        actor,
        correlation,
        &format!("task.{}", to.as_str()),
        &task,
        true,
    )?;
    Ok(task)
}

#[derive(Debug, thiserror::Error)]
pub enum TransitionError {
    #[error("task not found")]
    NotFound,
    #[error("a task cannot go from {from:?} to {to:?}")]
    Illegal { from: TaskState, to: TaskState },
    #[error("the task changed concurrently")]
    Raced,
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
}

/// Record counted progress. Emits `task.progress` (not audited). Refuses non-running tasks.
pub fn progress(
    conn: &Connection,
    id: Id<kinds::Task>,
    done: u64,
    total: Option<u64>,
) -> rusqlite::Result<bool> {
    let changed = conn.execute(
        "UPDATE tasks SET progress_done = ?1, progress_total = ?2, updated_at = ?3
         WHERE id = ?4 AND state = 'running'",
        params![
            done as i64,
            total.map(|t| t as i64),
            csm::now_ms(),
            id.to_string()
        ],
    )?;
    if changed == 1 {
        if let Some(task) = get(conn, id)? {
            emit(conn, &Actor::System, "progress", "task.progress", &task, false)?;
        }
    }
    Ok(changed == 1)
}

pub fn cancel_requested(conn: &Connection, id: Id<kinds::Task>) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT cancel_requested FROM tasks WHERE id = ?1",
        [id.to_string()],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .map(|v| v.unwrap_or(1) != 0)
}

/// Start-up recovery: every queued or running task becomes `interrupted`. Returns how many.
pub fn recover(conn: &mut Connection) -> rusqlite::Result<usize> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let ids: Vec<String> = {
        let mut st =
            tx.prepare("SELECT id FROM tasks WHERE state IN ('queued', 'running') ORDER BY created_at")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut n = 0;
    for id in ids {
        let Ok(id) = id.parse() else { continue };
        match transition(
            &tx,
            &Actor::System,
            "startup",
            id,
            TaskState::Interrupted,
            None,
            Some("Folio stopped before this finished. Retry it to run it again."),
        ) {
            Ok(_) => n += 1,
            Err(TransitionError::Db(e)) => return Err(e),
            Err(e) => tracing::warn!(error = %e, "could not mark a task interrupted"),
        }
    }
    tx.commit()?;
    Ok(n)
}

pub fn get(conn: &Connection, id: Id<kinds::Task>) -> rusqlite::Result<Option<TaskSummary>> {
    conn.query_row(&format!("{SELECT} WHERE id = ?1"), [id.to_string()], row)
        .optional()
}

/// What a finished task returned (its job's result), when it has one.
pub fn result(conn: &Connection, id: Id<kinds::Task>) -> rusqlite::Result<Option<Value>> {
    let r: Option<Option<String>> = conn
        .query_row("SELECT result FROM tasks WHERE id = ?1", [id.to_string()], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(r.flatten().and_then(|s| serde_json::from_str(&s).ok()))
}

/// Recent tasks, newest first; optionally only one project's.
pub fn list(
    conn: &Connection,
    project: Option<Id<kinds::Project>>,
    limit: u32,
) -> rusqlite::Result<Vec<TaskSummary>> {
    let mut st = conn.prepare(&format!(
        "{SELECT} WHERE (?1 IS NULL OR project_id = ?1) ORDER BY created_at DESC, id DESC LIMIT ?2"
    ))?;
    let rows = st.query_map(params![project.map(|p| p.to_string()), limit], row)?;
    rows.collect()
}

/// Every task waiting or running, in any project or none (the status bar's queue).
pub fn active(conn: &Connection) -> rusqlite::Result<Vec<TaskSummary>> {
    let mut st = conn.prepare(&format!(
        "{SELECT} WHERE state IN ('queued', 'running') ORDER BY created_at, id LIMIT 500"
    ))?;
    let rows = st.query_map([], row)?;
    rows.collect()
}

/// The input a worker needs (trusted code only; may contain file paths).
pub fn input(conn: &Connection, id: Id<kinds::Task>) -> rusqlite::Result<Value> {
    let s: String = conn.query_row("SELECT input FROM tasks WHERE id = ?1", [id.to_string()], |r| {
        r.get(0)
    })?;
    Ok(serde_json::from_str(&s).unwrap_or(Value::Null))
}

/// The task's own event log, oldest first.
pub fn events(conn: &Connection, id: Id<kinds::Task>) -> rusqlite::Result<Vec<(String, Value)>> {
    let mut st = conn.prepare("SELECT kind, detail FROM task_events WHERE task_id = ?1 ORDER BY seq")?;
    let rows = st.query_map([id.to_string()], |r| {
        let d: String = r.get(1)?;
        Ok((r.get(0)?, serde_json::from_str(&d).unwrap_or(Value::Null)))
    })?;
    rows.collect()
}

const SELECT: &str =
    "SELECT id, project_id, kind, label, state, resource_class, progress_done, progress_total,
    error, cancel_requested, revision, created_at, finished_at FROM tasks";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskSummary> {
    let bad = |i: usize| rusqlite::Error::InvalidColumnType(i, "value".into(), rusqlite::types::Type::Text);
    let id: String = r.get(0)?;
    let project: Option<String> = r.get(1)?;
    let state: String = r.get(4)?;
    let class: String = r.get(5)?;
    Ok(TaskSummary {
        id: id.parse().map_err(|_| bad(0))?,
        project_id: project.map(|p| p.parse()).transpose().map_err(|_| bad(1))?,
        kind: r.get(2)?,
        label: r.get(3)?,
        state: TaskState::parse(&state).ok_or_else(|| bad(4))?,
        resource_class: ResourceClass::parse(&class).ok_or_else(|| bad(5))?,
        progress_done: r.get::<_, Option<i64>>(6)?.map(|v| v as u64),
        progress_total: r.get::<_, Option<i64>>(7)?.map(|v| v as u64),
        error: r.get(8)?,
        cancel_requested: r.get::<_, i64>(9)? != 0,
        revision: Revision(r.get::<_, i64>(10)? as u64),
        created_at: r.get(11)?,
        finished_at: r.get(12)?,
    })
}

fn log(conn: &Connection, id: Id<kinds::Task>, kind: &str, detail: &Value) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO task_events (task_id, at, kind, detail) VALUES (?1, ?2, ?3, ?4)",
        params![id.to_string(), csm::now_ms(), kind, detail.to_string()],
    )?;
    Ok(())
}

fn emit(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    event_type: &str,
    task: &TaskSummary,
    audited: bool,
) -> rusqlite::Result<()> {
    let ev = EventEnvelope {
        event_id: Id::new(),
        event_type: event_type.to_string(),
        schema_version: 1,
        occurred_at: csm::now_ms(),
        project_id: task.project_id,
        record_id: Some(task.id.to_string()),
        revision: Some(task.revision),
        actor: actor.clone(),
        correlation_id: correlation.to_string(),
        causation_id: None,
        payload: serde_json::to_value(task).unwrap_or(Value::Null),
    };
    crate::outbox::write(conn, &ev)?;
    if audited {
        crate::audit::append(conn, "scheduler", &ev)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Commands

fn target(ctx: &HandlerCtx<'_>) -> Result<TaskSummary, ErrorEnvelope> {
    let id: Id<kinds::Task> = ctx
        .target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which task this is for."))?;
    get(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the task."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That task does not exist."))
}

/// Stop a task on behalf of another record's cancel (a request's run): a queued task is
/// cancelled at once, a running one is asked to stop. Finished tasks are left alone.
pub fn ask_to_stop(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    id: Id<kinds::Task>,
) -> rusqlite::Result<()> {
    let Some(t) = get(conn, id)? else { return Ok(()) };
    match t.state {
        TaskState::Queued => {
            if let Err(TransitionError::Db(e)) =
                transition(conn, actor, correlation, id, TaskState::Cancelled, None, None)
            {
                return Err(e);
            }
        }
        TaskState::Running => {
            conn.execute(
                "UPDATE tasks SET cancel_requested = 1, updated_at = ?1 WHERE id = ?2",
                params![csm::now_ms(), id.to_string()],
            )?;
            log(conn, id, "cancel_requested", &json!({}))?;
            if let Some(task) = get(conn, id)? {
                emit(conn, actor, correlation, "task.cancel_requested", &task, false)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Cancel: a queued task is cancelled at once; a running one is asked to stop at its next check.
fn cancel_handler(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let t = target(ctx)?;
    match t.state {
        TaskState::Queued => {
            let actor = ctx.actor().clone();
            let task = transition(ctx.tx(), &actor, "cancel", t.id, TaskState::Cancelled, None, None)
                .map_err(|_| {
                    ctx.error(
                        ErrorCode::ConflictStaleRevision,
                        "The task changed. Nothing was changed.",
                    )
                })?;
            Ok(json!(task))
        }
        TaskState::Running => {
            ctx.tx()
                .execute(
                    "UPDATE tasks SET cancel_requested = 1, updated_at = ?1 WHERE id = ?2",
                    params![csm::now_ms(), t.id.to_string()],
                )
                .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not ask the task to stop."))?;
            let _ = log(ctx.tx(), t.id, "cancel_requested", &json!({}));
            let task = get(ctx.tx(), t.id).ok().flatten().unwrap_or(t);
            ctx.emit(
                "task.cancel_requested",
                Some(task.id.to_string()),
                Some(task.revision),
                json!(task),
            );
            Ok(json!(task))
        }
        _ => Err(ctx.error(ErrorCode::ValidationPayload, "This task has already finished.")),
    }
}

/// Retry an interrupted or failed task: back to the queue with the same input.
fn retry_handler(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let t = target(ctx)?;
    if !t.state.can_become(TaskState::Queued) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Only failed or interrupted tasks can be retried.",
        ));
    }
    let actor = ctx.actor().clone();
    let task = transition(ctx.tx(), &actor, "retry", t.id, TaskState::Queued, None, None).map_err(|_| {
        ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The task changed. Nothing was changed.",
        )
    })?;
    Ok(json!(task))
}

//! `provenance` domain module: how the work was done.
//!
//! * **Work process.** The window reports the *kind* of activity it sees (writing, reading,
//!   research, AI, citations), never text or keys. Folio folds those heartbeats into work sessions:
//!   time between two reports counts as active only when the gap is no longer than the idle
//!   threshold, so a window left open is never counted as work. Time is a record of activity, not a
//!   measure of effort.
//! * **Recording pauses.** The student may pause tracking. A pause is always disclosed with its
//!   length; while it lasts, no activity and no research activity is recorded (the paper's own
//!   records, such as a saved source, are still audited, because they are the work itself).
//! * **Milestones.** Marked by the student (declared) or found in the record (observed).
//! * **Research activity.** Sources opened, pages viewed, passages highlighted (where, not what),
//!   sources set aside with a reason, sources compared.
//! * **Timeline and trace.** The hash-chained record, grouped by strand, and a walk from any
//!   record to everything it is connected to. Tables written by other modules (the editor's
//!   segment history, the assistant's sessions) are read when present and named as not available
//!   otherwise.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, ActivityEntry, ActivityKind, Basis, ErrorCode, ErrorEnvelope, Heartbeat, Id, KindTime,
    MarkMilestone, MilestoneKind, MilestoneView, PauseRecording, PauseView, ResearchActivity,
    SetIdleThreshold, SourceUse, Strand, Timeline, TimelineEntry, TimestampMs, Trace, TraceEdge, TraceNode,
    WorkSessionView, WorkSummary,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const HEARTBEAT: &str = "activity.heartbeat";
pub const PAUSE: &str = "recording.pause";
pub const RESUME: &str = "recording.resume";
pub const SET_IDLE: &str = "work.settings.set";
pub const MARK_MILESTONE: &str = "milestone.mark";
pub const RESEARCH: &str = "research.activity";

/// Default idle threshold: a gap longer than this between activity reports is not work.
pub const DEFAULT_IDLE_MS: i64 = 2 * 60 * 1000;
pub const MIN_IDLE_MS: i64 = 30 * 1000;
pub const MAX_IDLE_MS: i64 = 30 * 60 * 1000;
const MAX_REASON: usize = 500;

/// Project-database migration: work sessions, pauses, milestones and research activity.
pub const PROVENANCE_V1: Migration = Migration {
    version: 9,
    name: "provenance",
    sql: "
        CREATE TABLE provenance_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE work_sessions (
            id         TEXT PRIMARY KEY,
            started_at INTEGER NOT NULL,
            last_at    INTEGER NOT NULL,
            ended_at   INTEGER,
            active_ms  INTEGER NOT NULL DEFAULT 0 CHECK (active_ms >= 0),
            last_kind  TEXT NOT NULL
        );
        CREATE TABLE work_activity (
            session_id TEXT NOT NULL REFERENCES work_sessions (id),
            kind       TEXT NOT NULL,
            active_ms  INTEGER NOT NULL CHECK (active_ms >= 0),
            PRIMARY KEY (session_id, kind)
        );
        CREATE TABLE recording_pauses (
            seq        INTEGER PRIMARY KEY AUTOINCREMENT,
            started_at INTEGER NOT NULL,
            ended_at   INTEGER,
            reason     TEXT
        );
        CREATE TABLE milestones (
            id   TEXT PRIMARY KEY,
            kind TEXT NOT NULL,
            note TEXT,
            at   INTEGER NOT NULL
        );
        CREATE TABLE research_activity (
            seq        INTEGER PRIMARY KEY AUTOINCREMENT,
            at         INTEGER NOT NULL,
            type       TEXT NOT NULL,
            asset_id   TEXT NOT NULL,
            page       INTEGER,
            char_start INTEGER,
            char_end   INTEGER,
            reason     TEXT,
            compared   TEXT
        );
        CREATE INDEX research_activity_asset ON research_activity (asset_id);
        CREATE TABLE source_status (
            asset_id TEXT PRIMARY KEY,
            reason   TEXT NOT NULL,
            at       INTEGER NOT NULL
        );
        CREATE TRIGGER milestones_never_deleted BEFORE DELETE ON milestones
            BEGIN SELECT RAISE(ABORT, 'milestones are kept'); END;
        CREATE TRIGGER pauses_never_deleted BEFORE DELETE ON recording_pauses
            BEGIN SELECT RAISE(ABORT, 'pauses are always disclosed'); END;
        CREATE TRIGGER research_activity_never_deleted BEFORE DELETE ON research_activity
            BEGIN SELECT RAISE(ABORT, 'research activity is kept'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [HEARTBEAT, PAUSE, RESUME, SET_IDLE, MARK_MILESTONE, RESEARCH] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 6] = [
        (HEARTBEAT, heartbeat),
        (PAUSE, pause),
        (RESUME, resume),
        (SET_IDLE, set_idle),
        (MARK_MILESTONE, mark_milestone),
        (RESEARCH, research_activity),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Work process

/// The idle threshold in force for this project.
pub fn idle_threshold(conn: &Connection) -> rusqlite::Result<i64> {
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM provenance_settings WHERE key = 'idle_threshold_ms'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_IDLE_MS))
}

/// The pause in force, if any: (started_at, reason).
pub fn current_pause(conn: &Connection) -> rusqlite::Result<Option<(i64, Option<String>)>> {
    conn.query_row(
        "SELECT started_at, reason FROM recording_pauses WHERE ended_at IS NULL ORDER BY seq DESC LIMIT 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

/// What a heartbeat did to the sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Accounted {
    /// Recording is paused: nothing was recorded.
    Paused,
    /// Added to the open session.
    Continued { added_ms: i64 },
    /// A new session started; `ended` is the session the gap closed, with its active time.
    Started {
        session: Id<kinds::Session>,
        ended: Option<(String, i64)>,
    },
}

/// Fold one activity report at time `now` into the work sessions. Time since the previous report
/// counts as active (to this report's kind) only if the gap is within the idle threshold;
/// otherwise the previous session ends at its last activity and a new one starts now.
pub fn account(conn: &Connection, kind: ActivityKind, now: TimestampMs) -> rusqlite::Result<Accounted> {
    if current_pause(conn)?.is_some() {
        return Ok(Accounted::Paused);
    }
    let threshold = idle_threshold(conn)?;
    let open: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT id, last_at, active_ms FROM work_sessions WHERE ended_at IS NULL ORDER BY started_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    if let Some((id, last, _)) = &open {
        let gap = now - last;
        if (0..=threshold).contains(&gap) {
            conn.execute(
                "UPDATE work_sessions SET last_at = ?2, active_ms = active_ms + ?3, last_kind = ?4 WHERE id = ?1",
                params![id, now, gap, kind.as_str()],
            )?;
            conn.execute(
                "INSERT INTO work_activity (session_id, kind, active_ms) VALUES (?1, ?2, ?3)
                 ON CONFLICT (session_id, kind) DO UPDATE SET active_ms = active_ms + excluded.active_ms",
                params![id, kind.as_str(), gap],
            )?;
            return Ok(Accounted::Continued { added_ms: gap });
        }
    }
    let ended = match open {
        Some((id, last, active)) => {
            conn.execute(
                "UPDATE work_sessions SET ended_at = ?2 WHERE id = ?1",
                params![id, last],
            )?;
            Some((id, active))
        }
        None => None,
    };
    let session: Id<kinds::Session> = Id::new();
    conn.execute(
        "INSERT INTO work_sessions (id, started_at, last_at, active_ms, last_kind) VALUES (?1, ?2, ?2, 0, ?3)",
        params![session.to_string(), now, kind.as_str()],
    )?;
    Ok(Accounted::Started { session, ended })
}

/// Close the open session at its last activity (a pause, or a long gap seen at read time).
fn close_open(conn: &Connection) -> rusqlite::Result<Option<(String, i64)>> {
    let open: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT id, last_at, active_ms FROM work_sessions WHERE ended_at IS NULL LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match open {
        Some((id, last, active)) => {
            conn.execute(
                "UPDATE work_sessions SET ended_at = ?2 WHERE id = ?1",
                params![id, last],
            )?;
            Ok(Some((id, active)))
        }
        None => Ok(None),
    }
}

fn by_kind(rows: impl Iterator<Item = (String, i64)>) -> Vec<KindTime> {
    let mut m: BTreeMap<usize, i64> = BTreeMap::new();
    for (k, ms) in rows {
        if let Some(i) = ActivityKind::parse(&k).and_then(|k| ActivityKind::ALL.iter().position(|x| *x == k))
        {
            *m.entry(i).or_default() += ms;
        }
    }
    m.into_iter()
        .filter(|(_, ms)| *ms > 0)
        .map(|(i, active_ms)| KindTime {
            kind: ActivityKind::ALL[i],
            active_ms,
        })
        .collect()
}

/// Work sessions, active time by kind, and every pause, as of `now`. A session whose last
/// activity is older than the idle threshold is shown as ended at that activity.
pub fn work_summary(conn: &Connection, now: TimestampMs) -> rusqlite::Result<WorkSummary> {
    let threshold = idle_threshold(conn)?;
    let mut st = conn.prepare(
        "SELECT id, started_at, last_at, ended_at, active_ms FROM work_sessions ORDER BY started_at, id",
    )?;
    let rows: Vec<(String, i64, i64, Option<i64>, i64)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut sessions = Vec::new();
    let mut all_kinds = Vec::new();
    for (id, started, last, ended, active) in rows {
        let mut kst = conn.prepare("SELECT kind, active_ms FROM work_activity WHERE session_id = ?1")?;
        let kinds: Vec<(String, i64)> = kst
            .query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
        all_kinds.extend(kinds.iter().cloned());
        let ended = ended.or((now - last > threshold).then_some(last));
        sessions.push(WorkSessionView {
            id: id
                .parse()
                .map_err(|e: csm::IdError| rusqlite::Error::InvalidColumnName(e.to_string()))?,
            started_at: started,
            last_at: last,
            ended_at: ended,
            active_ms: active,
            elapsed_ms: last - started,
            by_kind: by_kind(kinds.into_iter()),
        });
    }
    let mut pst = conn.prepare("SELECT started_at, ended_at, reason FROM recording_pauses ORDER BY seq")?;
    let pauses: Vec<PauseView> = pst
        .query_map([], |r| {
            Ok(PauseView {
                started_at: r.get(0)?,
                ended_at: r.get(1)?,
                reason: r.get(2)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    let paused_ms = pauses
        .iter()
        .map(|p| p.ended_at.unwrap_or(now) - p.started_at)
        .sum();
    Ok(WorkSummary {
        idle_threshold_ms: threshold,
        recording_paused: pauses.iter().any(|p| p.ended_at.is_none()),
        active_ms: sessions.iter().map(|s| s.active_ms).sum(),
        by_kind: by_kind(all_kinds.into_iter()),
        first_activity_at: sessions.first().map(|s| s.started_at),
        last_activity_at: sessions.iter().map(|s| s.last_at).max(),
        sessions,
        pauses,
        paused_ms,
    })
}

// ---------------------------------------------------------------------------------------------
// Milestones

/// Observed milestones: the first time each kind of thing happened in the record.
const OBSERVED: &[(MilestoneKind, &str)] = &[
    (MilestoneKind::FirstSourceImported, "'asset.imported'"),
    (
        MilestoneKind::FirstEvidenceSaved,
        "'evidence.captured','evidence.accepted'",
    ),
    (MilestoneKind::FirstClaim, "'claim.created'"),
    (
        MilestoneKind::FirstWriting,
        "'document.created','document.saved','segment.created'",
    ),
    (MilestoneKind::FirstAiSession, "'ai.session.started'"),
    (MilestoneKind::FirstExport, "'document.exported','export.written'"),
];

pub fn milestones(conn: &Connection) -> rusqlite::Result<Vec<MilestoneView>> {
    let mut out = Vec::new();
    let mut st = conn.prepare("SELECT kind, note, at FROM milestones ORDER BY at, id")?;
    let declared: Vec<(String, Option<String>, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (k, note, at) in declared {
        if let Some(kind) = MilestoneKind::parse(&k) {
            out.push(MilestoneView {
                kind,
                basis: Basis::Declared,
                at,
                note,
            });
        }
    }
    for (kind, types) in OBSERVED {
        let at: Option<i64> = conn.query_row(
            &format!("SELECT MIN(at) FROM audit WHERE event_type IN ({types})"),
            [],
            |r| r.get(0),
        )?;
        if let Some(at) = at {
            out.push(MilestoneView {
                kind: *kind,
                basis: Basis::Observed,
                at,
                note: None,
            });
        }
    }
    out.sort_by_key(|m| m.at);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Research activity

/// How each imported file was used while researching.
pub fn source_use(conn: &Connection) -> rusqlite::Result<Vec<SourceUse>> {
    let mut st = conn.prepare("SELECT id, name FROM assets ORDER BY created_at, id")?;
    let assets: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let count = |sql: &str, id: &str| -> rusqlite::Result<u32> { conn.query_row(sql, [id], |r| r.get(0)) };
    let mut out = Vec::new();
    for (id, name) in assets {
        let Ok(asset_id) = id.parse() else { continue };
        out.push(SourceUse {
            asset_id,
            name,
            opened: count(
                "SELECT COUNT(*) FROM research_activity WHERE asset_id = ?1 AND type = 'source_opened'",
                &id,
            )?,
            pages_viewed: count(
                "SELECT COUNT(DISTINCT page) FROM research_activity WHERE asset_id = ?1 AND type = 'page_viewed'",
                &id,
            )?,
            highlights: count(
                "SELECT COUNT(*) FROM research_activity WHERE asset_id = ?1 AND type = 'passage_highlighted'",
                &id,
            )?,
            evidence: count(
                "SELECT COUNT(*) FROM evidence WHERE asset_id = ?1 AND state = 'accepted'",
                &id,
            )?,
            claims: count(
                "SELECT COUNT(DISTINCT l.claim_id) FROM claim_links l JOIN evidence e ON e.id = l.target_id
                 WHERE l.target_type = 'evidence' AND l.state = 'accepted' AND l.withdrawn_at IS NULL AND e.asset_id = ?1",
                &id,
            )?,
            set_aside: conn
                .query_row("SELECT reason FROM source_status WHERE asset_id = ?1", [&id], |r| r.get(0))
                .optional()?,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Handlers

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "provenance write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not record this. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn short_text(ctx: &HandlerCtx<'_>, s: &Option<String>, what: &str) -> Result<Option<String>, ErrorEnvelope> {
    match s.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(t) if t.chars().count() <= MAX_REASON && !t.chars().any(char::is_control) => {
            Ok(Some(t.to_string()))
        }
        Some(_) => Err(invalid(ctx, &format!("The {what} is too long."))),
    }
}
fn paused_refusal(ctx: &HandlerCtx<'_>) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        "Recording is paused, so this was not recorded. Resume recording to track research activity.",
    )
}

fn heartbeat(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: Heartbeat = decode(ctx, payload)?;
    // Heartbeats only write when a session starts or ends; they are not audited one by one.
    match account(ctx.tx(), p.kind, csm::now_ms()).map_err(|e| storage(ctx, e))? {
        Accounted::Paused => Ok(json!({ "recorded": false, "reason": "paused" })),
        Accounted::Continued { added_ms } => Ok(json!({ "recorded": true, "added_ms": added_ms })),
        Accounted::Started { session, ended } => {
            if let Some((id, active)) = ended {
                ctx.emit(
                    "work.session_ended",
                    Some(id),
                    None,
                    json!({ "active_ms": active }),
                );
            }
            ctx.emit(
                "work.session_started",
                Some(session.to_string()),
                None,
                json!({ "kind": p.kind }),
            );
            Ok(json!({ "recorded": true, "session": session }))
        }
    }
}

fn pause(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: PauseRecording = decode(ctx, payload)?;
    let reason = short_text(ctx, &p.reason, "reason")?;
    if current_pause(ctx.tx()).map_err(|e| storage(ctx, e))?.is_some() {
        return Err(invalid(ctx, "Recording is already paused."));
    }
    let now = csm::now_ms();
    if let Some((id, active)) = close_open(ctx.tx()).map_err(|e| storage(ctx, e))? {
        ctx.emit(
            "work.session_ended",
            Some(id),
            None,
            json!({ "active_ms": active }),
        );
    }
    ctx.tx()
        .execute(
            "INSERT INTO recording_pauses (started_at, reason) VALUES (?1, ?2)",
            params![now, reason],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "paused_at": now, "reason": reason });
    ctx.emit("recording.paused", None, None, body.clone());
    Ok(body)
}

fn resume(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let Some((started, _)) = current_pause(ctx.tx()).map_err(|e| storage(ctx, e))? else {
        return Err(invalid(ctx, "Recording is not paused."));
    };
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE recording_pauses SET ended_at = ?1 WHERE ended_at IS NULL",
            [now],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "paused_at": started, "resumed_at": now, "paused_ms": now - started });
    ctx.emit("recording.resumed", None, None, body.clone());
    Ok(body)
}

fn set_idle(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetIdleThreshold = decode(ctx, payload)?;
    if !(MIN_IDLE_MS..=MAX_IDLE_MS).contains(&p.idle_threshold_ms) {
        return Err(invalid(
            ctx,
            "Choose an idle threshold between 30 seconds and 30 minutes.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO provenance_settings (key, value) VALUES ('idle_threshold_ms', ?1)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [p.idle_threshold_ms.to_string()],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "idle_threshold_ms": p.idle_threshold_ms });
    ctx.emit("work.settings_changed", None, None, body.clone());
    Ok(body)
}

fn mark_milestone(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: MarkMilestone = decode(ctx, payload)?;
    if !p.kind.markable() {
        return Err(invalid(
            ctx,
            "That milestone is found in the record; it cannot be marked by hand.",
        ));
    }
    let note = short_text(ctx, &p.note, "note")?;
    let id: Id<kinds::Milestone> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO milestones (id, kind, note, at) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), p.kind.as_str(), note, now],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "id": id, "kind": p.kind, "note": note, "at": now });
    ctx.emit("milestone.marked", Some(id.to_string()), None, body.clone());
    Ok(body)
}

fn research_activity(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ResearchActivity = decode(ctx, payload)?;
    if current_pause(ctx.tx()).map_err(|e| storage(ctx, e))?.is_some() {
        return Err(paused_refusal(ctx));
    }
    let exists = |ctx: &HandlerCtx<'_>, a: &Id<kinds::SourceAsset>| -> Result<(), ErrorEnvelope> {
        crate::assets::get(ctx.tx(), *a)
            .map_err(|e| storage(ctx, e))?
            .map(|_| ())
            .ok_or_else(|| {
                ctx.error(
                    ErrorCode::NotFoundRecord,
                    "That file is not in this project. Nothing was changed.",
                )
            })
    };
    let now = csm::now_ms();
    let insert = |ctx: &HandlerCtx<'_>,
                  ty: &str,
                  asset: &Id<kinds::SourceAsset>,
                  page: Option<u32>,
                  span: Option<(u32, u32)>,
                  reason: Option<&str>,
                  compared: Option<String>|
     -> Result<(), ErrorEnvelope> {
        ctx.tx()
            .execute(
                "INSERT INTO research_activity (at, type, asset_id, page, char_start, char_end, reason, compared)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    now,
                    ty,
                    asset.to_string(),
                    page,
                    span.map(|s| s.0),
                    span.map(|s| s.1),
                    reason,
                    compared
                ],
            )
            .map(|_| ())
            .map_err(|e| storage(ctx, e))
    };
    let (event, record) = match &p {
        ResearchActivity::SourceOpened { asset_id } => {
            exists(ctx, asset_id)?;
            insert(ctx, "source_opened", asset_id, None, None, None, None)?;
            ("research.source_opened", asset_id.to_string())
        }
        ResearchActivity::PageViewed { asset_id, page } => {
            exists(ctx, asset_id)?;
            if *page == 0 {
                return Err(invalid(ctx, "Pages start at 1."));
            }
            insert(ctx, "page_viewed", asset_id, Some(*page), None, None, None)?;
            ("research.page_viewed", asset_id.to_string())
        }
        ResearchActivity::PassageHighlighted {
            asset_id,
            char_start,
            char_end,
        } => {
            exists(ctx, asset_id)?;
            if char_end <= char_start {
                return Err(invalid(ctx, "Highlight some text first."));
            }
            insert(
                ctx,
                "passage_highlighted",
                asset_id,
                None,
                Some((*char_start, *char_end)),
                None,
                None,
            )?;
            ("research.passage_highlighted", asset_id.to_string())
        }
        ResearchActivity::SourceSetAside { asset_id, reason } => {
            exists(ctx, asset_id)?;
            let reason = short_text(ctx, &Some(reason.clone()), "reason")?
                .ok_or_else(|| invalid(ctx, "Say why the source is set aside."))?;
            insert(ctx, "source_set_aside", asset_id, None, None, Some(&reason), None)?;
            ctx.tx()
                .execute(
                    "INSERT INTO source_status (asset_id, reason, at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (asset_id) DO UPDATE SET reason = excluded.reason, at = excluded.at",
                    params![asset_id.to_string(), reason, now],
                )
                .map_err(|e| storage(ctx, e))?;
            ("research.source_set_aside", asset_id.to_string())
        }
        ResearchActivity::SourceRestored { asset_id } => {
            exists(ctx, asset_id)?;
            let n = ctx
                .tx()
                .execute(
                    "DELETE FROM source_status WHERE asset_id = ?1",
                    [asset_id.to_string()],
                )
                .map_err(|e| storage(ctx, e))?;
            if n == 0 {
                return Err(invalid(ctx, "That source is not set aside."));
            }
            insert(ctx, "source_restored", asset_id, None, None, None, None)?;
            ("research.source_restored", asset_id.to_string())
        }
        ResearchActivity::SourcesCompared { asset_ids, note } => {
            let distinct: HashSet<_> = asset_ids.iter().collect();
            if distinct.len() < 2 || distinct.len() != asset_ids.len() || asset_ids.len() > 20 {
                return Err(invalid(ctx, "Compare between 2 and 20 different sources."));
            }
            for a in asset_ids {
                exists(ctx, a)?;
            }
            let note = short_text(ctx, note, "note")?;
            let others = serde_json::to_string(&asset_ids[1..]).unwrap_or_default();
            insert(
                ctx,
                "sources_compared",
                &asset_ids[0],
                None,
                None,
                note.as_deref(),
                Some(others),
            )?;
            ("research.sources_compared", asset_ids[0].to_string())
        }
    };
    let body = serde_json::to_value(&p).unwrap_or(Value::Null);
    ctx.emit(event, Some(record), None, body.clone());
    Ok(body)
}

// ---------------------------------------------------------------------------------------------
// Timeline

/// Which strand an event belongs to.
pub fn strand_of(e: &ActivityEntry) -> Strand {
    if matches!(e.actor, csm::Actor::Assistant { .. }) {
        return Strand::Ai;
    }
    let t = e.event_type.as_str();
    let prefix = t.split('.').next().unwrap_or("");
    match prefix {
        "asset" | "source" | "evidence" | "research" => Strand::Research,
        "document" | "segment" | "export" | "citation" => Strand::Writing,
        "ai" => Strand::Ai,
        "claim" => Strand::Claims,
        "learning" => Strand::Learning,
        "work" | "recording" | "milestone" | "activity" => Strand::Work,
        _ => Strand::Project,
    }
}

/// The project's record, oldest first, after audit position `after` (exclusive), each event
/// tagged with its strand. It is the hash-chained audit log itself, so its order is the record's.
pub fn timeline(conn: &Connection, after: i64, limit: u32) -> Result<Timeline, ErrorEnvelope> {
    let limit = limit.clamp(1, 5_000);
    let mut entries = crate::audit::after_seq(conn, after, limit + 1)?;
    let truncated = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    Ok(Timeline {
        entries: entries
            .into_iter()
            .map(|entry| TimelineEntry {
                strand: strand_of(&entry),
                entry,
            })
            .collect(),
        truncated,
    })
}

// ---------------------------------------------------------------------------------------------
// Trace

fn has_table(conn: &Connection, t: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [t],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

fn has_column(conn: &Connection, table: &str, column: &str) -> bool {
    let Ok(mut st) = conn.prepare(&format!("PRAGMA table_info(\"{table}\")")) else {
        return false;
    };
    st.query_map([], |r| r.get::<_, String>(1))
        .map(|rows| rows.flatten().any(|c| c == column))
        .unwrap_or(false)
}

fn clip(s: &str) -> String {
    let t: String = s.chars().take(90).collect();
    if s.chars().count() > 90 {
        format!("{t}…")
    } else {
        t
    }
}

struct Walk<'c> {
    conn: &'c Connection,
    nodes: Vec<TraceNode>,
    seen: HashSet<String>,
    edges: Vec<TraceEdge>,
    not_available: Vec<String>,
}

impl<'c> Walk<'c> {
    fn node(&mut self, kind: &str, id: &str, label: String) -> bool {
        if self.seen.insert(id.to_string()) {
            self.nodes.push(TraceNode {
                kind: kind.into(),
                id: id.into(),
                label,
            });
            true
        } else {
            false
        }
    }
    fn edge(&mut self, from: &str, to: &str, relation: &str, basis: Basis) {
        if !self
            .edges
            .iter()
            .any(|e| e.from == from && e.to == to && e.relation == relation)
        {
            self.edges.push(TraceEdge {
                from: from.into(),
                to: to.into(),
                relation: relation.into(),
                basis,
            });
        }
    }

    fn file(&mut self, asset: &str) -> rusqlite::Result<()> {
        let name: Option<String> = self
            .conn
            .query_row("SELECT name FROM assets WHERE id = ?1", [asset], |r| r.get(0))
            .optional()?;
        if let Some(name) = name {
            if self.node("file", asset, name) {
                let src: Vec<(String, String)> = {
                    let mut st = self
                        .conn
                        .prepare("SELECT id, fields FROM sources WHERE asset_id = ?1")?;
                    let rows = st.query_map([asset], |r| Ok((r.get(0)?, r.get(1)?)))?;
                    rows.collect::<Result<_, _>>()?
                };
                for (sid, fields) in src {
                    let title = serde_json::from_str::<Value>(&fields)
                        .ok()
                        .and_then(|v| v["title"].as_str().map(String::from))
                        .unwrap_or_else(|| "Untitled source".into());
                    self.node("source", &sid, title);
                    self.edge(asset, &sid, "registered_as", Basis::Declared);
                }
            }
        }
        Ok(())
    }

    fn evidence(&mut self, id: &str, depth: u8) -> rusqlite::Result<()> {
        let row: Option<(String, String, Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT kind, text, asset_id, quote_check FROM evidence WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((kind, text, asset, check)) = row else {
            return Ok(());
        };
        if !self.node("evidence", id, format!("{kind}: {}", clip(&text))) && depth > 0 {
            return Ok(());
        }
        if let Some(a) = asset {
            self.file(&a)?;
            // Words found in the stored original were observed; anything else was declared.
            let basis = if check.as_deref() == Some("found") {
                Basis::Observed
            } else {
                Basis::Declared
            };
            self.edge(id, &a, "from_file", basis);
        }
        if depth < 2 {
            let claims: Vec<(String, String)> = {
                let mut st = self.conn.prepare(
                    "SELECT claim_id, relation FROM claim_links WHERE target_type = 'evidence' AND target_id = ?1 AND state = 'accepted' AND withdrawn_at IS NULL",
                )?;
                let rows = st.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<Result<_, _>>()?
            };
            for (c, rel) in claims {
                self.claim(&c, depth + 1)?;
                self.edge(id, &c, &rel, Basis::Declared);
            }
        }
        Ok(())
    }

    fn claim(&mut self, id: &str, depth: u8) -> rusqlite::Result<()> {
        let row: Option<(String, String)> = self
            .conn
            .query_row("SELECT kind, text FROM claims WHERE id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((kind, text)) = row else { return Ok(()) };
        if !self.node("claim", id, format!("{kind}: {}", clip(&text))) {
            return Ok(());
        }
        let links: Vec<(String, String, String, String, Option<String>)> = {
            let mut st = self.conn.prepare(
                "SELECT relation, target_type, target_id, basis, suggested_by FROM claim_links WHERE claim_id = ?1 AND state = 'accepted' AND withdrawn_at IS NULL",
            )?;
            let rows = st.query_map([id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
            rows.collect::<Result<_, _>>()?
        };
        for (rel, ty, target, _basis, by) in links {
            if ty == "evidence" {
                self.evidence(&target, depth + 1)?;
            } else if depth < 3 {
                self.claim(&target, depth + 1)?;
            }
            self.edge(&target, id, &rel, Basis::Declared);
            if let Some(session) = by {
                self.node("ai_session", &session, "Assistant session".into());
                self.edge(&session, id, "suggested_link", Basis::Observed);
            }
        }
        Ok(())
    }

    /// The editor's segment history and the citations a segment carries, when the editor's
    /// tables are in this project.
    fn segment(&mut self, id: &str) -> rusqlite::Result<()> {
        self.node("segment", id, "Passage of the paper".into());
        if has_table(self.conn, "segment_history") {
            let text_col = ["text", "new_text", "content"]
                .into_iter()
                .find(|c| has_column(self.conn, "segment_history", c));
            let at_col = ["at", "created_at", "recorded_at"]
                .into_iter()
                .find(|c| has_column(self.conn, "segment_history", c));
            if let (Some(tc), Some(ac)) = (text_col, at_col) {
                let mut st = self.conn.prepare(&format!(
                    "SELECT {tc}, {ac} FROM segment_history WHERE segment_id = ?1 ORDER BY {ac}"
                ))?;
                let versions: Vec<(Option<String>, i64)> = st
                    .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<Result<_, _>>()?;
                if versions.is_empty() {
                    self.not_available
                        .push("This passage has no recorded history in this project.".into());
                }
                let mut prev = id.to_string();
                for (i, (text, _)) in versions.iter().enumerate() {
                    let vid = format!("{id}#v{}", i + 1);
                    self.node("segment_version", &vid, clip(text.as_deref().unwrap_or("")));
                    self.edge(&vid, &prev, "revision_of", Basis::Observed);
                    prev = vid;
                }
            }
        } else {
            self.not_available.push(
                "The paper's passage history (the editor has not recorded any in this project).".into(),
            );
        }
        // Citations inside the current body that sits in the editor's documents table.
        if has_table(self.conn, "documents") && has_column(self.conn, "documents", "body") {
            let bodies: Vec<String> = {
                let mut st = self
                    .conn
                    .prepare("SELECT body FROM documents WHERE body LIKE ?1")?;
                let rows = st.query_map([format!("%{id}%")], |r| r.get(0))?;
                rows.collect::<Result<_, _>>()?
            };
            for b in bodies {
                if let Ok(v) = serde_json::from_str::<Value>(&b) {
                    let mut cites = Vec::new();
                    find_segment_citations(&v, id, false, &mut cites);
                    for c in cites {
                        if let Some(claim) = c["claimId"].as_str() {
                            self.claim(claim, 1)?;
                            self.edge(claim, id, "cited_in", Basis::Declared);
                        }
                        for e in c["evidenceIds"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                        {
                            self.evidence(e, 1)?;
                            self.edge(e, id, "cited_in", Basis::Declared);
                        }
                    }
                }
            }
        }
        if has_table(self.conn, "ai_suggestions") && has_column(self.conn, "ai_suggestions", "segment_id") {
            let sid_col = if has_column(self.conn, "ai_suggestions", "session_id") {
                "session_id"
            } else {
                "NULL"
            };
            let mut st = self.conn.prepare(&format!(
                "SELECT id, {sid_col} FROM ai_suggestions WHERE segment_id = ?1"
            ))?;
            let rows: Vec<(String, Option<String>)> = st
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<Result<_, _>>()?;
            for (sug, session) in rows {
                self.node("ai_suggestion", &sug, "Assistant suggestion".into());
                self.edge(&sug, id, "incorporated_in", Basis::Observed);
                if let Some(s) = session {
                    self.node("ai_session", &s, "Assistant session".into());
                    self.edge(&s, &sug, "suggested_by", Basis::Observed);
                }
            }
        } else {
            self.not_available.push(
                "Assistant suggestions incorporated into the paper (none recorded in this project).".into(),
            );
        }
        Ok(())
    }
}

/// Citation atoms inside the block whose `segmentId` is `id`.
fn find_segment_citations(v: &Value, id: &str, inside: bool, out: &mut Vec<Value>) {
    let here = inside || v["attrs"]["segmentId"].as_str() == Some(id);
    if here && v["type"] == "citation" {
        out.push(v["attrs"].clone());
    }
    for c in v["content"].as_array().into_iter().flatten() {
        find_segment_citations(c, id, here, out);
    }
}

/// Everything a record connects to, with the events that touched those records. The root is
/// a segment (`seg_…`), claim, evidence, source or imported file id.
pub fn trace(conn: &Connection, root: &str) -> Result<Trace, ErrorEnvelope> {
    let err = |_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read the record.", "trace");
    let mut w = Walk {
        conn,
        nodes: Vec::new(),
        seen: HashSet::new(),
        edges: Vec::new(),
        not_available: Vec::new(),
    };
    let prefix = root.split('_').next().unwrap_or("");
    match prefix {
        "evd" => w.evidence(root, 0).map_err(err)?,
        "clm" => w.claim(root, 0).map_err(err)?,
        "seg" => w.segment(root).map_err(err)?,
        "ast" => {
            w.file(root).map_err(err)?;
            let ev: Vec<String> = {
                let mut st = conn
                    .prepare("SELECT id FROM evidence WHERE asset_id = ?1")
                    .map_err(err)?;
                let rows = st.query_map([root], |r| r.get(0)).map_err(err)?;
                rows.collect::<Result<_, _>>().map_err(err)?
            };
            for e in ev {
                w.evidence(&e, 1).map_err(err)?;
            }
        }
        "src" => {
            let asset: Option<Option<String>> = conn
                .query_row("SELECT asset_id FROM sources WHERE id = ?1", [root], |r| r.get(0))
                .optional()
                .map_err(err)?;
            match asset {
                Some(Some(a)) => {
                    return trace(conn, &a).map(|mut t| {
                        t.root = root.to_string();
                        t
                    })
                }
                Some(None) => {
                    w.node("source", root, "Source without a file".into());
                }
                None => {}
            }
        }
        _ => {
            return Err(ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "Trace a passage, claim, evidence, source or file.",
                "trace",
            ))
        }
    }
    if w.nodes.is_empty() {
        return Err(ErrorEnvelope::new(
            ErrorCode::NotFoundRecord,
            "That record is not in this project.",
            "trace",
        ));
    }
    // Every event in the record that touched any node of the trace, in record order.
    let ids: Vec<String> = w
        .nodes
        .iter()
        .map(|n| n.id.clone())
        .filter(|i| !i.contains('#'))
        .collect();
    let mut events = Vec::new();
    let mut by_seq: HashMap<i64, ActivityEntry> = HashMap::new();
    for chunk in ids.chunks(200) {
        let marks = vec!["?"; chunk.len()].join(",");
        let mut st = conn
            .prepare(&format!(
                "SELECT seq FROM audit WHERE record_id IN ({marks}) ORDER BY seq"
            ))
            .map_err(err)?;
        let seqs: Vec<i64> = st
            .query_map(rusqlite::params_from_iter(chunk.iter()), |r| r.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)?;
        for s in seqs {
            if let Some(e) = crate::audit::after_seq(conn, s - 1, 1)?.into_iter().next() {
                by_seq.insert(s, e);
            }
        }
    }
    let mut seqs: Vec<i64> = by_seq.keys().copied().collect();
    seqs.sort_unstable();
    for s in seqs {
        if let Some(e) = by_seq.remove(&s) {
            events.push(e);
        }
    }
    Ok(Trace {
        root: root.to_string(),
        nodes: w.nodes,
        edges: w.edges,
        events,
        not_available: w.not_available,
    })
}

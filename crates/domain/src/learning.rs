//! `learning` domain module: how the student's understanding developed, in their own records.
//!
//! Positions ("what I think now"), reflections, misconceptions corrected, concepts in the
//! student's own words, open questions, and optional self-checks. Everything here is written by
//! the student; entries are never edited (a new entry records a change of mind). The assistant
//! may only *suggest* that a position seems to have changed; the student says whether that is
//! right and what it means. Nothing here is a grade or a claim of mastery.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, ConceptInput, ConceptView, ErrorCode, ErrorEnvelope, Id, LearningEntryView, LearningKind,
    LearningView, PositionSuggestionView, QuestionStatus, QuestionView, RecordLearning, Revision,
    SetQuestionStatus,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const RECORD: &str = "learning.record";
pub const CONCEPT_ADD: &str = "learning.concept.add";
pub const CONCEPT_UPDATE: &str = "learning.concept.update";
pub const QUESTION_ADD: &str = "learning.question.add";
pub const QUESTION_STATUS: &str = "learning.question.set_status";
pub const SUGGEST_CHANGE: &str = "learning.position_change.suggest";
pub const DECIDE_CHANGE: &str = "learning.position_change.decide";

const MAX_TEXT: usize = 8_000;
const MAX_TERM: usize = 200;

/// Project-database migration: learning records.
pub const LEARNING_V1: Migration = Migration {
    version: 10,
    name: "learning",
    sql: "
        CREATE TABLE learning_entries (
            id         TEXT PRIMARY KEY,
            kind       TEXT NOT NULL CHECK (kind IN ('position','reflection','misconception','self_check')),
            text       TEXT NOT NULL,
            before     TEXT,
            concept_id TEXT,
            created_at INTEGER NOT NULL
        );
        CREATE TABLE concepts (
            id         TEXT PRIMARY KEY,
            term       TEXT NOT NULL,
            definition TEXT NOT NULL,
            source_ids TEXT NOT NULL,
            revision   INTEGER NOT NULL CHECK (revision > 0),
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE concept_history (
            concept_id TEXT NOT NULL REFERENCES concepts (id),
            definition TEXT NOT NULL,
            at         INTEGER NOT NULL
        );
        CREATE TABLE questions (
            id         TEXT PRIMARY KEY,
            text       TEXT NOT NULL,
            status     TEXT NOT NULL CHECK (status IN ('open','answered','dropped')),
            note       TEXT,
            revision   INTEGER NOT NULL CHECK (revision > 0),
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE position_suggestions (
            id           TEXT PRIMARY KEY,
            note         TEXT NOT NULL,
            session_id   TEXT NOT NULL,
            decided      INTEGER CHECK (decided IN (0,1)),
            student_note TEXT,
            created_at   INTEGER NOT NULL,
            decided_at   INTEGER
        );
        CREATE TRIGGER learning_entries_fixed BEFORE UPDATE ON learning_entries
            BEGIN SELECT RAISE(ABORT, 'learning entries are never edited; add a new one'); END;
        CREATE TRIGGER learning_entries_kept BEFORE DELETE ON learning_entries
            BEGIN SELECT RAISE(ABORT, 'learning entries are kept'); END;
        CREATE TRIGGER concept_history_kept BEFORE DELETE ON concept_history
            BEGIN SELECT RAISE(ABORT, 'concept history is kept'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [
        RECORD,
        CONCEPT_ADD,
        CONCEPT_UPDATE,
        QUESTION_ADD,
        QUESTION_STATUS,
        DECIDE_CHANGE,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
    policy.grant(SUGGEST_CHANGE, &[ActorClass::Assistant]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 7] = [
        (RECORD, record),
        (CONCEPT_ADD, concept_add),
        (CONCEPT_UPDATE, concept_update),
        (QUESTION_ADD, question_add),
        (QUESTION_STATUS, question_status),
        (SUGGEST_CHANGE, suggest_change),
        (DECIDE_CHANGE, decide_change),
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
// Reading

fn bad(i: usize, e: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into())
}

pub fn view(conn: &Connection) -> rusqlite::Result<LearningView> {
    let mut st = conn.prepare(
        "SELECT id, kind, text, before, concept_id, created_at FROM learning_entries ORDER BY created_at, id",
    )?;
    let entries = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let kind: String = r.get(1)?;
            let concept: Option<String> = r.get(4)?;
            Ok(LearningEntryView {
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                kind: LearningKind::parse(&kind).ok_or_else(|| bad(1, kind.clone()))?,
                text: r.get(2)?,
                before: r.get(3)?,
                concept_id: concept
                    .map(|c| c.parse().map_err(|e: csm::IdError| bad(4, e.to_string())))
                    .transpose()?,
                created_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut st = conn.prepare(
        "SELECT id, term, definition, source_ids, revision, created_at FROM concepts ORDER BY created_at, id",
    )?;
    let raw: Vec<(String, String, String, String, u64, i64)> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut concepts = Vec::new();
    for (id, term, definition, sources, revision, created_at) in raw {
        let mut hs =
            conn.prepare("SELECT definition FROM concept_history WHERE concept_id = ?1 ORDER BY at, rowid")?;
        let earlier: Vec<String> = hs.query_map([&id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        concepts.push(ConceptView {
            id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
            term,
            definition,
            source_ids: serde_json::from_str(&sources).map_err(|e| bad(3, e.to_string()))?,
            earlier,
            revision: Revision(revision),
            created_at,
        });
    }

    let mut st = conn.prepare(
        "SELECT id, text, status, note, revision, created_at FROM questions ORDER BY created_at, id",
    )?;
    let questions = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let status: String = r.get(2)?;
            Ok(QuestionView {
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                text: r.get(1)?,
                status: QuestionStatus::parse(&status).ok_or_else(|| bad(2, status.clone()))?,
                note: r.get(3)?,
                revision: Revision(r.get(4)?),
                created_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut st = conn.prepare(
        "SELECT id, note, session_id, decided, student_note, created_at FROM position_suggestions ORDER BY created_at, id",
    )?;
    let suggestions = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let session: String = r.get(2)?;
            let decided: Option<i64> = r.get(3)?;
            Ok(PositionSuggestionView {
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                note: r.get(1)?,
                session_id: session.parse().map_err(|e: csm::IdError| bad(2, e.to_string()))?,
                decided: decided.map(|d| d == 1),
                student_note: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(LearningView {
        entries,
        concepts,
        questions,
        suggestions,
    })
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
    tracing::error!(error = %e, "learning write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn text(ctx: &HandlerCtx<'_>, s: &str, max: usize, what: &str) -> Result<String, ErrorEnvelope> {
    let t = s.trim();
    if t.is_empty() || t.chars().count() > max {
        return Err(invalid(
            ctx,
            &format!("Write the {what} (at most {max} characters)."),
        ));
    }
    Ok(t.to_string())
}
fn opt_text(ctx: &HandlerCtx<'_>, s: &Option<String>, what: &str) -> Result<Option<String>, ErrorEnvelope> {
    match s.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(t) => text(ctx, t, MAX_TEXT, what).map(Some),
    }
}
fn concept_exists(ctx: &HandlerCtx<'_>, id: &Id<kinds::Concept>) -> Result<(), ErrorEnvelope> {
    let ok: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM concepts WHERE id = ?1)",
            [id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    ok.then_some(())
        .ok_or_else(|| invalid(ctx, "That concept is not in this project."))
}
fn sources_exist(ctx: &HandlerCtx<'_>, ids: &[Id<kinds::Source>]) -> Result<(), ErrorEnvelope> {
    if ids.len() > 50 {
        return Err(invalid(ctx, "Link at most 50 sources."));
    }
    for s in ids {
        let ok: bool = ctx
            .tx()
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM sources WHERE id = ?1)",
                [s.to_string()],
                |r| r.get(0),
            )
            .map_err(|e| storage(ctx, e))?;
        if !ok {
            return Err(invalid(ctx, "A linked source is not in this project."));
        }
    }
    Ok(())
}

fn record(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RecordLearning = decode(ctx, payload)?;
    let what = match p.kind {
        LearningKind::Position => "position",
        LearningKind::Reflection => "reflection",
        LearningKind::Misconception => "corrected understanding",
        LearningKind::SelfCheck => "explanation",
    };
    let body = text(ctx, &p.text, MAX_TEXT, what)?;
    let before = opt_text(ctx, &p.before, "earlier understanding")?;
    if p.kind == LearningKind::Misconception && before.is_none() {
        return Err(invalid(
            ctx,
            "Say what you used to think, and what you think now.",
        ));
    }
    if let Some(c) = &p.concept_id {
        concept_exists(ctx, c)?;
    }
    let id: Id<kinds::Reflection> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO learning_entries (id, kind, text, before, concept_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id.to_string(), p.kind.as_str(), body, before, p.concept_id.map(|c| c.to_string()), now],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "kind": p.kind, "text": body, "before": before, "concept_id": p.concept_id, "created_at": now });
    ctx.emit(
        &format!("learning.{}_recorded", p.kind.as_str()),
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

fn concept_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ConceptInput = decode(ctx, payload)?;
    let term = text(ctx, &p.term, MAX_TERM, "term")?;
    let definition = text(ctx, &p.definition, MAX_TEXT, "definition in your own words")?;
    sources_exist(ctx, &p.source_ids)?;
    let id: Id<kinds::Concept> = Id::new();
    let now = csm::now_ms();
    let sources = serde_json::to_string(&p.source_ids).unwrap_or_else(|_| "[]".into());
    ctx.tx()
        .execute(
            "INSERT INTO concepts (id, term, definition, source_ids, revision, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)",
            params![id.to_string(), term, definition, sources, now],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "term": term, "definition": definition, "source_ids": p.source_ids });
    ctx.emit(
        "learning.concept_added",
        Some(id.to_string()),
        Some(Revision(1)),
        out.clone(),
    );
    Ok(out)
}

fn concept_update(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ConceptInput = decode(ctx, payload)?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which concept and the revision you saw."))?;
    let id: Id<kinds::Concept> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a concept."))?;
    let seen = t
        .expected_revision
        .ok_or_else(|| invalid(ctx, "Say the revision you saw."))?;
    let term = text(ctx, &p.term, MAX_TERM, "term")?;
    let definition = text(ctx, &p.definition, MAX_TEXT, "definition in your own words")?;
    sources_exist(ctx, &p.source_ids)?;
    let old: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT definition FROM concepts WHERE id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let old = old.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That concept does not exist. Nothing was changed.",
        )
    })?;
    let now = csm::now_ms();
    let sources = serde_json::to_string(&p.source_ids).unwrap_or_else(|_| "[]".into());
    let n = ctx
        .tx()
        .execute(
            "UPDATE concepts SET term = ?2, definition = ?3, source_ids = ?4, revision = revision + 1, updated_at = ?5
             WHERE id = ?1 AND revision = ?6",
            params![id.to_string(), term, definition, sources, now, seen.0],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This concept changed since you opened it. Nothing was changed.",
        ));
    }
    if old != definition {
        // The earlier definition is kept: understanding that changed is part of the record.
        ctx.tx()
            .execute(
                "INSERT INTO concept_history (concept_id, definition, at) VALUES (?1, ?2, ?3)",
                params![id.to_string(), old, now],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    let out = json!({ "id": id, "term": term, "definition": definition, "source_ids": p.source_ids });
    ctx.emit(
        "learning.concept_updated",
        Some(id.to_string()),
        Some(Revision(seen.0 + 1)),
        out.clone(),
    );
    Ok(out)
}

fn question_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let t = text(ctx, payload["text"].as_str().unwrap_or(""), MAX_TEXT, "question")?;
    let id: Id<kinds::Question> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO questions (id, text, status, revision, created_at, updated_at) VALUES (?1, ?2, 'open', 1, ?3, ?3)",
            params![id.to_string(), t, now],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "text": t, "status": "open" });
    ctx.emit(
        "learning.question_added",
        Some(id.to_string()),
        Some(Revision(1)),
        out.clone(),
    );
    Ok(out)
}

fn question_status(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetQuestionStatus = decode(ctx, payload)?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which question and the revision you saw."))?;
    let id: Id<kinds::Question> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a question."))?;
    let seen = t
        .expected_revision
        .ok_or_else(|| invalid(ctx, "Say the revision you saw."))?;
    let note = opt_text(ctx, &p.note, "note")?;
    let n = ctx
        .tx()
        .execute(
            "UPDATE questions SET status = ?2, note = ?3, revision = revision + 1, updated_at = ?4 WHERE id = ?1 AND revision = ?5",
            params![id.to_string(), p.status.as_str(), note, csm::now_ms(), seen.0],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This question changed or does not exist. Nothing was changed.",
        ));
    }
    let out = json!({ "id": id, "status": p.status, "note": note });
    ctx.emit(
        "learning.question_status_set",
        Some(id.to_string()),
        Some(Revision(seen.0 + 1)),
        out.clone(),
    );
    Ok(out)
}

fn suggest_change(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(ErrorCode::AuthDenied, "Only the assistant suggests this."));
    };
    let note = text(ctx, payload["note"].as_str().unwrap_or(""), 2_000, "suggestion")?;
    let id: Id<kinds::Reflection> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO position_suggestions (id, note, session_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), note, session_id.to_string(), now],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "note": note, "session_id": session_id, "basis": "suggested" });
    ctx.emit(
        "learning.position_change_suggested",
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

fn decide_change(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let accept = payload["accept"]
        .as_bool()
        .ok_or_else(|| invalid(ctx, "Say whether the suggestion is right."))?;
    let note = opt_text(ctx, &payload["note"].as_str().map(String::from), "note")?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which suggestion this is for."))?;
    let id: Id<kinds::Reflection> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a suggestion."))?;
    let n = ctx
        .tx()
        .execute(
            "UPDATE position_suggestions SET decided = ?2, student_note = ?3, decided_at = ?4 WHERE id = ?1 AND decided IS NULL",
            params![id.to_string(), accept as i64, note, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(invalid(
            ctx,
            "That suggestion does not exist or was already answered.",
        ));
    }
    let out = json!({ "id": id, "accepted": accept, "note": note });
    ctx.emit(
        "learning.position_change_decided",
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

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
    kinds, AddLearningLink, ConceptInput, ConceptOrigin, ConceptView, ConnectionSuggestionView, ErrorCode,
    ErrorEnvelope, Id, InquiryKind, LearningEntryView, LearningKind, LearningLinkRole, LearningLinkView,
    LearningTargetKind, LearningView, PositionSuggestionView, QuestionStatus, QuestionView, RecordLearning,
    Revision, SetQuestionStatus,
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
pub const LINK_ADD: &str = "learning.link.add";
pub const LINK_REMOVE: &str = "learning.link.remove";
pub const PROPOSE_CONNECTION: &str = "learning.connection.propose";
pub const DECIDE_CONNECTION: &str = "learning.connection.decide";
pub const SHARE_REVIEW: &str = "learning.review.share";
pub const LINK_RELABEL: &str = "learning.link.relabel";
pub const PROPOSE_LINKS: &str = "learning.link.propose";
pub const DECIDE_LINK: &str = "learning.link.decide";
/// Most concept links one statement of an answer can suggest.
const MAX_SUGGESTED_LINKS: usize = 6;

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

/// Project-database migration: where concepts were marked, their Reference entry, links from
/// concepts and questions, uncertainties, the assistant's suggested connections, and whether
/// the learning review goes into the reports.
pub const LEARNING_V2: Migration = Migration {
    version: 31,
    name: "learning_knowledge",
    sql: "
        ALTER TABLE concepts ADD COLUMN origin TEXT;
        ALTER TABLE concepts ADD COLUMN reference TEXT;
        ALTER TABLE questions ADD COLUMN kind TEXT NOT NULL DEFAULT 'question'
            CHECK (kind IN ('question','uncertainty'));
        CREATE TABLE learning_links (
            id             TEXT PRIMARY KEY,
            from_id        TEXT NOT NULL,
            target_kind    TEXT NOT NULL CHECK (target_kind IN ('evidence','claim','source','concept','question')),
            target_id      TEXT NOT NULL,
            role           TEXT NOT NULL CHECK (role IN ('defines','about','related')),
            note           TEXT,
            created_at     INTEGER NOT NULL,
            removed_at     INTEGER,
            removed_reason TEXT
        );
        CREATE INDEX learning_links_from ON learning_links (from_id);
        CREATE TRIGGER learning_links_kept BEFORE DELETE ON learning_links
            BEGIN SELECT RAISE(ABORT, 'learning links are kept; remove one with a reason'); END;
        CREATE TRIGGER learning_links_fixed BEFORE UPDATE ON learning_links
            WHEN OLD.removed_at IS NOT NULL OR NEW.id IS NOT OLD.id OR NEW.from_id IS NOT OLD.from_id
              OR NEW.target_kind IS NOT OLD.target_kind OR NEW.target_id IS NOT OLD.target_id
              OR NEW.role IS NOT OLD.role OR NEW.created_at IS NOT OLD.created_at
            BEGIN SELECT RAISE(ABORT, 'a learning link is only ever removed, once'); END;
        CREATE TABLE connection_suggestions (
            id           TEXT PRIMARY KEY,
            session_id   TEXT NOT NULL,
            message_id   TEXT NOT NULL,
            statement    INTEGER NOT NULL,
            text         TEXT NOT NULL,
            label        TEXT NOT NULL,
            asset_ids    TEXT NOT NULL,
            concept_id   TEXT,
            decided      INTEGER CHECK (decided IN (0,1)),
            student_note TEXT,
            created_at   INTEGER NOT NULL,
            decided_at   INTEGER,
            UNIQUE (message_id, statement)
        );
        CREATE TRIGGER connection_suggestions_kept BEFORE DELETE ON connection_suggestions
            BEGIN SELECT RAISE(ABORT, 'suggested connections are kept'); END;
        CREATE TABLE learning_settings (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );
    ",
};

/// Project-database migration: typed links between concepts, links the assistant suggested
/// (waiting until the student decides), and relabelled links (the old one kept, removed with a
/// reason, and named by its replacement) — ADR-0062.
pub const LEARNING_V3: Migration = Migration {
    version: 34,
    name: "learning_map_links",
    sql: "
        ALTER TABLE learning_links ADD COLUMN relation TEXT
            CHECK (relation IS NULL OR relation IN ('related_to','kind_of','part_of','example_of','causes','depends_on','contrasts_with'));
        ALTER TABLE learning_links ADD COLUMN state TEXT NOT NULL DEFAULT 'accepted'
            CHECK (state IN ('proposed','accepted','rejected'));
        ALTER TABLE learning_links ADD COLUMN suggested_by TEXT;
        ALTER TABLE learning_links ADD COLUMN message_id TEXT;
        ALTER TABLE learning_links ADD COLUMN replaces TEXT;
        ALTER TABLE learning_links ADD COLUMN decided_at INTEGER;
        ALTER TABLE learning_links ADD COLUMN decided_note TEXT;
        CREATE TRIGGER learning_links_typed BEFORE UPDATE ON learning_links
            WHEN NEW.relation IS NOT OLD.relation OR NEW.suggested_by IS NOT OLD.suggested_by
              OR NEW.message_id IS NOT OLD.message_id OR NEW.replaces IS NOT OLD.replaces
              OR (NEW.state IS NOT OLD.state AND OLD.state <> 'proposed')
              OR (NEW.decided_at IS NOT OLD.decided_at AND OLD.decided_at IS NOT NULL)
            BEGIN SELECT RAISE(ABORT, 'a learning link keeps its relation and author; a suggestion is decided once'); END;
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
        LINK_ADD,
        LINK_REMOVE,
        DECIDE_CONNECTION,
        SHARE_REVIEW,
        LINK_RELABEL,
        DECIDE_LINK,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
    policy.grant(SUGGEST_CHANGE, &[ActorClass::Assistant]);
    policy.grant(PROPOSE_CONNECTION, &[ActorClass::Assistant]);
    policy.grant(PROPOSE_LINKS, &[ActorClass::Assistant]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 15] = [
        (RECORD, record),
        (CONCEPT_ADD, concept_add),
        (CONCEPT_UPDATE, concept_update),
        (QUESTION_ADD, question_add),
        (QUESTION_STATUS, question_status),
        (SUGGEST_CHANGE, suggest_change),
        (DECIDE_CHANGE, decide_change),
        (LINK_ADD, link_add),
        (LINK_REMOVE, link_remove),
        (PROPOSE_CONNECTION, propose_connection),
        (DECIDE_CONNECTION, decide_connection),
        (SHARE_REVIEW, share_review),
        (LINK_RELABEL, link_relabel),
        (PROPOSE_LINKS, propose_links),
        (DECIDE_LINK, decide_link),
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

    let links = links(conn)?;
    let links_of =
        |id: &str| -> Vec<LearningLinkView> { links.iter().filter(|l| l.from_id == id).cloned().collect() };
    let mut st = conn.prepare(
        "SELECT id, term, definition, source_ids, revision, created_at, origin, reference FROM concepts ORDER BY created_at, id",
    )?;
    type ConceptRow = (
        String,
        String,
        String,
        String,
        u64,
        i64,
        Option<String>,
        Option<String>,
    );
    let raw: Vec<ConceptRow> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut concepts = Vec::new();
    for (id, term, definition, sources, revision, created_at, origin, reference) in raw {
        let mut hs =
            conn.prepare("SELECT definition FROM concept_history WHERE concept_id = ?1 ORDER BY at, rowid")?;
        let earlier: Vec<String> = hs.query_map([&id], |r| r.get(0))?.collect::<Result<_, _>>()?;
        let origin: Option<ConceptOrigin> = origin
            .map(|o| serde_json::from_str(&o).map_err(|e| bad(6, e.to_string())))
            .transpose()?;
        let (origin_words, origin_excerpt) = match &origin {
            Some(o) => origin_words(conn, o, &term)?,
            None => (None, None),
        };
        concepts.push(ConceptView {
            origin_basis: origin.as_ref().map(ConceptOrigin::basis),
            origin_words,
            origin_excerpt,
            links: links_of(&id),
            id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
            term,
            definition,
            source_ids: serde_json::from_str(&sources).map_err(|e| bad(3, e.to_string()))?,
            earlier,
            origin,
            reference: reference
                .map(|o| serde_json::from_str(&o).map_err(|e| bad(7, e.to_string())))
                .transpose()?,
            revision: Revision(revision),
            created_at,
        });
    }

    let mut st = conn.prepare(
        "SELECT id, text, status, note, revision, created_at, kind FROM questions ORDER BY created_at, id",
    )?;
    let questions = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let status: String = r.get(2)?;
            let kind: String = r.get(6)?;
            Ok(QuestionView {
                links: links_of(&id),
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                text: r.get(1)?,
                status: QuestionStatus::parse(&status).ok_or_else(|| bad(2, status.clone()))?,
                note: r.get(3)?,
                kind: InquiryKind::parse(&kind).ok_or_else(|| bad(6, kind.clone()))?,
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
        connections: connection_suggestions(conn)?,
        review_shared: review_shared(conn)?,
    })
}

fn clip_words(s: &str, n: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= n {
        return s;
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

/// The sentence around character `at` of `text` (at most 240 characters).
fn sentence_at(text: &str, at: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let at = at.min(chars.len());
    let stop = |c: char| matches!(c, '.' | '!' | '?' | '\n');
    let start = chars[..at].iter().rposition(|c| stop(*c)).map_or(0, |i| i + 1);
    let end = chars[at..]
        .iter()
        .position(|c| stop(*c))
        .map_or(chars.len(), |i| at + i + 1);
    clip_words(&chars[start..end].iter().collect::<String>(), 240)
}

/// Where a concept was met, in words, and the words Folio has from there (read from the record:
/// the source's text, the saved paper, the recorded answer; the student's own note otherwise).
fn origin_words(
    conn: &Connection,
    o: &ConceptOrigin,
    term: &str,
) -> rusqlite::Result<(Option<String>, Option<String>)> {
    Ok(match o {
        ConceptOrigin::Source {
            asset_id,
            char_start,
            char_end,
            page,
        } => {
            let name = crate::assets::get(conn, *asset_id)?
                .map(|a| a.name)
                .unwrap_or_else(|| "a source no longer in the project".into());
            let words = match page {
                Some(p) => format!("page {p} of {name}"),
                None => name,
            };
            let text: Option<String> = conn
                .query_row(
                    "SELECT text FROM assets WHERE id = ?1",
                    [asset_id.to_string()],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            let excerpt = text.map(|t| {
                t.chars()
                    .skip(*char_start as usize)
                    .take(char_end.saturating_sub(*char_start) as usize)
                    .collect::<String>()
            });
            (Some(words), excerpt.map(|e| clip_words(&e, 200)))
        }
        ConceptOrigin::Paper {
            document_id,
            segment_id,
        } => match crate::documents::get(conn, *document_id)? {
            Some(d) => {
                let seg = crate::documents::text_segments(&d.body)
                    .into_iter()
                    .find(|(s, _)| s == segment_id)
                    .map(|(_, t)| t);
                let excerpt = seg.map(|t| match crate::knowledge::occurrences(&t, term).1 {
                    Some(at) => sentence_at(&t, at as usize),
                    None => clip_words(&t, 200),
                });
                (Some(format!("your paper “{}”", d.summary.name)), excerpt)
            }
            None => (Some("a paper no longer in the project".into()), None),
        },
        ConceptOrigin::Assistant {
            session_id,
            message_id,
        } => {
            let row: Option<(Option<String>, String, i64)> = conn
                .query_row(
                    "SELECT m.content, s.model_name, m.created_at FROM ai_messages m JOIN ai_sessions s ON s.id = m.session_id
                     WHERE m.id = ?1 AND m.session_id = ?2",
                    params![message_id, session_id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            match row {
                Some((content, model, _)) => {
                    let excerpt = content.and_then(|c| {
                        crate::knowledge::occurrences(&c, term)
                            .1
                            .map(|at| sentence_at(&c, at as usize))
                    });
                    (
                        Some(format!("an explanation from the assistant ({model})")),
                        excerpt,
                    )
                }
                None => (
                    Some("an explanation from the assistant (that session was deleted)".into()),
                    None,
                ),
            }
        }
        ConceptOrigin::Lecture { note } => (Some(format!("a lecture: {note}")), None),
        ConceptOrigin::OwnIdea { note } => (
            Some(match note {
                Some(n) => format!("your own idea: {n}"),
                None => "your own idea".into(),
            }),
            None,
        ),
    })
}

/// Every learning link (removed ones too, with their reasons), oldest first.
pub fn links(conn: &Connection) -> rusqlite::Result<Vec<LearningLinkView>> {
    let mut st = conn.prepare(
        "SELECT id, from_id, target_kind, target_id, role, note, created_at, removed_at, removed_reason,
                relation, state, suggested_by, replaces
         FROM learning_links ORDER BY created_at, id",
    )?;
    let out = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let tk: String = r.get(2)?;
            let role: String = r.get(4)?;
            Ok(LearningLinkView {
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                from_id: r.get(1)?,
                target_kind: LearningTargetKind::parse(&tk).ok_or_else(|| bad(2, tk.clone()))?,
                target_id: r.get(3)?,
                role: LearningLinkRole::parse(&role).ok_or_else(|| bad(4, role.clone()))?,
                note: r.get(5)?,
                created_at: r.get(6)?,
                removed_at: r.get(7)?,
                removed_reason: r.get(8)?,
                relation: r
                    .get::<_, Option<String>>(9)?
                    .map(|x| csm::ConceptRelation::parse(&x).ok_or_else(|| bad(9, x)))
                    .transpose()?,
                state: {
                    let st: String = r.get(10)?;
                    match st.as_str() {
                        "proposed" => csm::EvidenceState::Proposed,
                        "rejected" => csm::EvidenceState::Rejected,
                        "accepted" => csm::EvidenceState::Accepted,
                        _ => return Err(bad(10, st)),
                    }
                },
                suggested_by: r
                    .get::<_, Option<String>>(11)?
                    .map(|x| x.parse().map_err(|e: csm::IdError| bad(11, e.to_string())))
                    .transpose()?,
                replaces: r
                    .get::<_, Option<String>>(12)?
                    .map(|x| x.parse().map_err(|e: csm::IdError| bad(12, e.to_string())))
                    .transpose()?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

/// The assistant's suggested connections, oldest first.
pub fn connection_suggestions(conn: &Connection) -> rusqlite::Result<Vec<ConnectionSuggestionView>> {
    let mut st = conn.prepare(
        "SELECT id, session_id, message_id, statement, text, label, asset_ids, concept_id, decided, student_note, created_at
         FROM connection_suggestions ORDER BY created_at, id",
    )?;
    let out = st
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let session: String = r.get(1)?;
            let label: String = r.get(5)?;
            let assets: String = r.get(6)?;
            let concept: Option<String> = r.get(7)?;
            let decided: Option<i64> = r.get(8)?;
            Ok(ConnectionSuggestionView {
                id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
                session_id: session.parse().map_err(|e: csm::IdError| bad(1, e.to_string()))?,
                message_id: r.get(2)?,
                statement: r.get(3)?,
                text: r.get(4)?,
                label: serde_json::from_value(Value::String(label)).map_err(|e| bad(5, e.to_string()))?,
                asset_ids: serde_json::from_str(&assets).map_err(|e| bad(6, e.to_string()))?,
                concept_id: concept
                    .map(|c| c.parse().map_err(|e: csm::IdError| bad(7, e.to_string())))
                    .transpose()?,
                decided: decided.map(|d| d == 1),
                student_note: r.get(9)?,
                created_at: r.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(out)
}

/// Whether the student chose to put the learning review in the reports (off unless chosen).
pub fn review_shared(conn: &Connection) -> rusqlite::Result<bool> {
    let v: Option<String> = conn
        .query_row(
            "SELECT value FROM learning_settings WHERE key = 'review_in_reports'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.as_deref() == Some("true"))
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
/// The student's definition: their own words, or empty (to write later).
fn definition_text(ctx: &HandlerCtx<'_>, s: &str) -> Result<String, ErrorEnvelope> {
    let t = s.trim();
    if t.chars().count() > MAX_TEXT {
        return Err(invalid(
            ctx,
            &format!("Write the definition in at most {MAX_TEXT} characters."),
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

/// Check where a term was marked and return the origin as stored (page from the file itself).
fn checked_origin(
    ctx: &HandlerCtx<'_>,
    o: &ConceptOrigin,
    term: Option<&str>,
) -> Result<ConceptOrigin, ErrorEnvelope> {
    match o {
        ConceptOrigin::Source {
            asset_id,
            char_start,
            char_end,
            ..
        } => {
            let t = crate::assets::text(ctx.tx(), *asset_id)
                .map_err(|e| storage(ctx, e))?
                .ok_or_else(|| invalid(ctx, "That file is not in this project."))?;
            if char_end <= char_start {
                return Err(invalid(ctx, "Select the term in the source first."));
            }
            let seg = t
                .segments
                .iter()
                .find(|s| s.locator.char_start <= *char_start && *char_end <= s.locator.char_end)
                .ok_or_else(|| invalid(ctx, "The term must sit within one page of its source."))?;
            let words: String = t
                .text
                .chars()
                .skip(*char_start as usize)
                .take((char_end - char_start) as usize)
                .collect();
            if words.trim().is_empty() || words.chars().count() > MAX_TERM {
                return Err(invalid(
                    ctx,
                    "Select a term (at most 200 characters) in the source.",
                ));
            }
            Ok(ConceptOrigin::Source {
                asset_id: *asset_id,
                char_start: *char_start,
                char_end: *char_end,
                page: seg.locator.page,
            })
        }
        ConceptOrigin::Paper {
            document_id,
            segment_id,
        } => {
            let d = crate::documents::get(ctx.tx(), *document_id)
                .map_err(|e| storage(ctx, e))?
                .ok_or_else(|| invalid(ctx, "That paper is not in this project."))?;
            let found = crate::documents::text_segments(&d.body)
                .iter()
                .any(|(s, _)| s == segment_id);
            if !found {
                return Err(invalid(
                    ctx,
                    "That passage is not in the paper as it was last saved.",
                ));
            }
            Ok(o.clone())
        }
        ConceptOrigin::Assistant {
            session_id,
            message_id,
        } => {
            let row: Option<(String, Option<String>)> = ctx
                .tx()
                .query_row(
                    "SELECT session_id, content FROM ai_messages WHERE id = ?1 AND role = 'assistant'",
                    [message_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| storage(ctx, e))?;
            let Some((owner, content)) = row else {
                return Err(invalid(ctx, "That answer of the assistant is not on record."));
            };
            if owner != session_id.to_string() {
                return Err(invalid(ctx, "That answer belongs to another session."));
            }
            let term = term.unwrap_or("");
            if crate::knowledge::occurrences(content.as_deref().unwrap_or(""), term).0 == 0 {
                return Err(invalid(
                    ctx,
                    "The term is not in that answer: mark it where the assistant used it.",
                ));
            }
            Ok(o.clone())
        }
        ConceptOrigin::Lecture { note } => {
            let note = text(ctx, note, 500, "lecture or class it came from")?;
            Ok(ConceptOrigin::Lecture { note })
        }
        ConceptOrigin::OwnIdea { note } => Ok(ConceptOrigin::OwnIdea {
            note: match note.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                None => None,
                Some(n) => Some(text(ctx, n, 500, "note")?),
            },
        }),
    }
}

fn checked_reference(
    ctx: &HandlerCtx<'_>,
    r: &Option<csm::CiteEntry>,
) -> Result<Option<String>, ErrorEnvelope> {
    let Some(r) = r else { return Ok(None) };
    let parts: Vec<&str> = match r {
        csm::CiteEntry::Dictionary { word } => vec![word],
        csm::CiteEntry::PackEntry { pack_id, word } => vec![pack_id, word],
        csm::CiteEntry::Article { pack_id, path } => vec![pack_id, path],
    };
    if parts
        .iter()
        .any(|p| p.trim().is_empty() || p.chars().count() > 500)
    {
        return Err(invalid(ctx, "That Reference entry was not understood."));
    }
    Ok(Some(serde_json::to_string(r).unwrap_or_default()))
}

fn concept_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ConceptInput = decode(ctx, payload)?;
    let term = text(ctx, &p.term, MAX_TERM, "term")?;
    // Marking a term in one step leaves the definition to write later (an empty one is shown
    // as "not defined in your own words yet", never counted as explained).
    let definition = definition_text(ctx, &p.definition)?;
    sources_exist(ctx, &p.source_ids)?;
    if p.corrects_misconception.is_some() || p.why_changed.is_some() {
        return Err(invalid(
            ctx,
            "A new concept has no earlier definition to correct.",
        ));
    }
    let origin = p
        .origin
        .as_ref()
        .map(|o| checked_origin(ctx, o, Some(&term)))
        .transpose()?;
    let reference = checked_reference(ctx, &p.reference)?;
    let id: Id<kinds::Concept> = Id::new();
    let now = csm::now_ms();
    let sources = serde_json::to_string(&p.source_ids).unwrap_or_else(|_| "[]".into());
    let origin_json = origin
        .as_ref()
        .map(|o| serde_json::to_string(o).unwrap_or_default());
    ctx.tx()
        .execute(
            "INSERT INTO concepts (id, term, definition, source_ids, revision, created_at, updated_at, origin, reference)
             VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5, ?6, ?7)",
            params![id.to_string(), term, definition, sources, now, origin_json, reference],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "term": term, "definition": definition, "source_ids": p.source_ids,
        "origin": origin, "reference": p.reference });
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
    let definition = definition_text(ctx, &p.definition)?;
    sources_exist(ctx, &p.source_ids)?;
    if p.origin.is_some() {
        return Err(invalid(ctx, "Where a term was first marked is kept as it was."));
    }
    let reference = checked_reference(ctx, &p.reference)?;
    let why = opt_text(ctx, &p.why_changed, "note on what changed")?;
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
    let corrects = p.corrects_misconception == Some(true);
    if corrects && (old.is_empty() || definition.is_empty()) {
        return Err(invalid(
            ctx,
            "A corrected misunderstanding needs an earlier definition and a new one.",
        ));
    }
    if corrects && old == definition {
        return Err(invalid(
            ctx,
            "Write your new understanding: the definition is the same as before.",
        ));
    }
    let now = csm::now_ms();
    let sources = serde_json::to_string(&p.source_ids).unwrap_or_else(|_| "[]".into());
    let n = ctx
        .tx()
        .execute(
            "UPDATE concepts SET term = ?2, definition = ?3, source_ids = ?4, reference = ?7, revision = revision + 1, updated_at = ?5
             WHERE id = ?1 AND revision = ?6",
            params![id.to_string(), term, definition, sources, now, seen.0, reference],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This concept changed since you opened it. Nothing was changed.",
        ));
    }
    if old != definition && !old.is_empty() {
        // The earlier definition is kept: understanding that changed is part of the record.
        ctx.tx()
            .execute(
                "INSERT INTO concept_history (concept_id, definition, at) VALUES (?1, ?2, ?3)",
                params![id.to_string(), old, now],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    let out = json!({ "id": id, "term": term, "definition": definition, "source_ids": p.source_ids,
        "reference": p.reference, "corrects_misconception": corrects });
    ctx.emit(
        "learning.concept_updated",
        Some(id.to_string()),
        Some(Revision(seen.0 + 1)),
        out.clone(),
    );
    if corrects {
        // A corrected misconception: what the student used to think (the earlier definition)
        // and what they think now, linked to the concept.
        let entry: Id<kinds::Reflection> = Id::new();
        let now_text = match &why {
            Some(w) => format!("{definition}\n\nWhat changed: {w}"),
            None => definition.clone(),
        };
        ctx.tx()
            .execute(
                "INSERT INTO learning_entries (id, kind, text, before, concept_id, created_at) VALUES (?1, 'misconception', ?2, ?3, ?4, ?5)",
                params![entry.to_string(), now_text, old, id.to_string(), now],
            )
            .map_err(|e| storage(ctx, e))?;
        ctx.emit(
            "learning.misconception_recorded",
            Some(entry.to_string()),
            None,
            json!({ "id": entry, "kind": "misconception", "text": now_text, "before": old, "concept_id": id, "created_at": now }),
        );
    }
    Ok(out)
}

fn question_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let kind = match payload.get("kind").and_then(Value::as_str) {
        None => InquiryKind::Question,
        Some(k) => InquiryKind::parse(k).ok_or_else(|| invalid(ctx, "A question or an uncertainty?"))?,
    };
    let what = match kind {
        InquiryKind::Question => "question",
        InquiryKind::Uncertainty => "uncertainty",
    };
    let t = text(ctx, payload["text"].as_str().unwrap_or(""), MAX_TEXT, what)?;
    let id: Id<kinds::Question> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO questions (id, text, status, revision, created_at, updated_at, kind) VALUES (?1, ?2, 'open', 1, ?3, ?3, ?4)",
            params![id.to_string(), t, now, kind.as_str()],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "text": t, "status": "open", "kind": kind });
    ctx.emit(
        if kind == InquiryKind::Question {
            "learning.question_added"
        } else {
            "learning.uncertainty_added"
        },
        Some(id.to_string()),
        Some(Revision(1)),
        out.clone(),
    );
    Ok(out)
}

/// Does a record of this kind with this id exist in the project?
fn target_exists(ctx: &HandlerCtx<'_>, kind: LearningTargetKind, id: &str) -> Result<bool, ErrorEnvelope> {
    let (table, prefix) = match kind {
        LearningTargetKind::Evidence => ("evidence", "evd_"),
        LearningTargetKind::Claim => ("claims", "clm_"),
        LearningTargetKind::Source => ("sources", "src_"),
        LearningTargetKind::Concept => ("concepts", "cpt_"),
        LearningTargetKind::Question => ("questions", "qst_"),
    };
    if !id.starts_with(prefix) {
        return Ok(false);
    }
    ctx.tx()
        .query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
            [id],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))
}

fn link_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: AddLearningLink = decode(ctx, payload)?;
    let from_kind = if p.from_id.starts_with("cpt_") {
        LearningTargetKind::Concept
    } else if p.from_id.starts_with("qst_") {
        LearningTargetKind::Question
    } else {
        return Err(invalid(ctx, "Links start from a concept or a question."));
    };
    if !target_exists(ctx, from_kind, &p.from_id)? {
        return Err(invalid(ctx, "That concept or question is not in this project."));
    }
    if !target_exists(ctx, p.target_kind, &p.target_id)? {
        return Err(invalid(ctx, "What you are linking to is not in this project."));
    }
    if p.from_id == p.target_id {
        return Err(invalid(ctx, "A record cannot be linked to itself."));
    }
    match (from_kind, p.role, p.target_kind) {
        (LearningTargetKind::Concept, LearningLinkRole::Defines, LearningTargetKind::Evidence) => {
            // A definition from a source must be a passage of a file, accepted by the student.
            let ok: bool = ctx
                .tx()
                .query_row(
                    "SELECT EXISTS (SELECT 1 FROM evidence WHERE id = ?1 AND state = 'accepted' AND asset_id IS NOT NULL)",
                    [&p.target_id],
                    |r| r.get(0),
                )
                .map_err(|e| storage(ctx, e))?;
            if !ok {
                return Err(invalid(
                    ctx,
                    "A definition from a source is a passage you saved from a file (accepted evidence).",
                ));
            }
        }
        (_, LearningLinkRole::Defines, _) => {
            return Err(invalid(ctx, "Only a source passage can define a concept."));
        }
        (LearningTargetKind::Concept, LearningLinkRole::About, _) => {
            return Err(invalid(
                ctx,
                "A concept is related to things; a question is about them.",
            ));
        }
        _ => {}
    }
    let concept_pair = from_kind == LearningTargetKind::Concept
        && p.target_kind == LearningTargetKind::Concept
        && p.role == LearningLinkRole::Related;
    if p.relation.is_some() && !concept_pair {
        return Err(invalid(
            ctx,
            "Only a link between two concepts has a relation such as “is a kind of”.",
        ));
    }
    let note = opt_text(ctx, &p.note, "note")?;
    if live_link_between(ctx, &p.from_id, &p.target_id, p.role, concept_pair)? {
        return Err(invalid(ctx, "These are already linked."));
    }
    let id: Id<kinds::Relationship> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO learning_links (id, from_id, target_kind, target_id, role, note, created_at, relation) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id.to_string(), p.from_id, p.target_kind.as_str(), p.target_id, p.role.as_str(), note, now,
                p.relation.map(csm::ConceptRelation::as_str)],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "from_id": p.from_id, "target_kind": p.target_kind, "target_id": p.target_id,
        "role": p.role, "note": note, "relation": p.relation, "drawn_by": "student" });
    ctx.emit("learning.link_added", Some(id.to_string()), None, out.clone());
    Ok(out)
}

/// Is there already a live link (the student's or a waiting suggestion) between these? Between
/// two concepts either direction counts: "A causes B" and "B is related to A" are one pair.
fn live_link_between(
    ctx: &HandlerCtx<'_>,
    from: &str,
    to: &str,
    role: LearningLinkRole,
    either_way: bool,
) -> Result<bool, ErrorEnvelope> {
    ctx.tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM learning_links WHERE role = ?3 AND removed_at IS NULL AND state <> 'rejected'
               AND ((from_id = ?1 AND target_id = ?2) OR (?4 AND from_id = ?2 AND target_id = ?1)))",
            params![from, to, role.as_str(), either_way],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))
}

/// A link as stored, for the handlers that change one.
struct StoredLink {
    from_id: String,
    target_kind: String,
    target_id: String,
    role: String,
    note: Option<String>,
    relation: Option<String>,
    state: String,
    suggested_by: Option<String>,
    removed: bool,
}

fn stored_link(ctx: &HandlerCtx<'_>, id: &Id<kinds::Relationship>) -> Result<StoredLink, ErrorEnvelope> {
    ctx.tx()
        .query_row(
            "SELECT from_id, target_kind, target_id, role, note, relation, state, suggested_by, removed_at IS NOT NULL
             FROM learning_links WHERE id = ?1",
            [id.to_string()],
            |r| {
                Ok(StoredLink {
                    from_id: r.get(0)?,
                    target_kind: r.get(1)?,
                    target_id: r.get(2)?,
                    role: r.get(3)?,
                    note: r.get(4)?,
                    relation: r.get(5)?,
                    state: r.get(6)?,
                    suggested_by: r.get(7)?,
                    removed: r.get(8)?,
                })
            },
        )
        .optional()
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That link does not exist. Nothing was changed.",
            )
        })
}

fn target_link(ctx: &HandlerCtx<'_>) -> Result<Id<kinds::Relationship>, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which link this is for."))?;
    t.record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a link."))
}

/// `learning.link.relabel`: a concept-to-concept link gets another relation. Links are never
/// edited: the old one is removed with a reason ("relabelled as …") and a new one, naming the
/// old one, takes its place in the same step. Who drew it first is kept on the new one.
fn link_relabel(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::RelabelLearningLink = decode(ctx, payload)?;
    let old_id = target_link(ctx)?;
    let old = stored_link(ctx, &old_id)?;
    if old.removed {
        return Err(invalid(ctx, "That link was removed."));
    }
    if old.state != "accepted" {
        return Err(invalid(
            ctx,
            "Accept or reject the assistant's suggestion first; then you can relabel it.",
        ));
    }
    if !(old.from_id.starts_with("cpt_") && old.target_kind == "concept" && old.role == "related") {
        return Err(invalid(
            ctx,
            "Only a link between two concepts has a relation to change.",
        ));
    }
    let was = old
        .relation
        .as_deref()
        .and_then(csm::ConceptRelation::parse)
        .unwrap_or(csm::ConceptRelation::RelatedTo);
    if was == p.relation {
        return Err(invalid(ctx, "The link already says that."));
    }
    let why = opt_text(ctx, &p.reason, "reason")?;
    let reason = match &why {
        Some(w) => format!("Relabelled: {} → {}. {w}", was.words(), p.relation.words()),
        None => format!("Relabelled: {} → {}", was.words(), p.relation.words()),
    };
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE learning_links SET removed_at = ?2, removed_reason = ?3 WHERE id = ?1 AND removed_at IS NULL",
            params![old_id.to_string(), now, reason],
        )
        .map_err(|e| storage(ctx, e))?;
    let id: Id<kinds::Relationship> = Id::new();
    ctx.tx()
        .execute(
            "INSERT INTO learning_links (id, from_id, target_kind, target_id, role, note, created_at, relation, state, suggested_by, replaces)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'accepted', ?9, ?10)",
            params![
                id.to_string(),
                old.from_id,
                old.target_kind,
                old.target_id,
                old.role,
                old.note,
                now,
                p.relation.as_str(),
                old.suggested_by,
                old_id.to_string()
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "replaces": old_id, "from_id": old.from_id, "target_id": old.target_id,
        "relation": p.relation, "was": was, "reason": reason });
    ctx.emit(
        "learning.link_relabelled",
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

/// `learning.link.propose` (the assistant, inside its session): one statement of an answer it
/// gave names two or more of the student's concepts; Folio reads the statement from the record,
/// finds the concepts whose terms it uses (whole words, ignoring case) and suggests an untyped
/// link between each pair not yet linked. The assistant supplies only which statement. The links
/// are `proposed`: drawn dashed, counted for nothing until the student accepts them.
fn propose_links(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(ErrorCode::AuthDenied, "Only the assistant suggests links."));
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Propose {
        message_id: String,
        statement: u32,
    }
    let p: Propose = decode(ctx, payload)?;
    let row: Option<(String, Option<String>)> = ctx
        .tx()
        .query_row(
            "SELECT session_id, answer FROM ai_messages WHERE id = ?1 AND role = 'assistant'",
            [&p.message_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let Some((owner, answer)) = row else {
        return Err(invalid(ctx, "That answer is not on record."));
    };
    if owner != session_id.to_string() {
        return Err(invalid(ctx, "That answer belongs to another session."));
    }
    let answer: csm::CheckedAnswer = answer
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok())
        .ok_or_else(|| invalid(ctx, "That answer has no checked statements."))?;
    let st = answer
        .statements
        .get(p.statement as usize)
        .ok_or_else(|| invalid(ctx, "That statement is not in the answer."))?;
    let concepts: Vec<(String, String)> = {
        let mut q = ctx
            .tx()
            .prepare("SELECT id, term FROM concepts ORDER BY created_at, id")
            .map_err(|e| storage(ctx, e))?;
        let rows = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .and_then(|r| r.collect::<Result<Vec<_>, _>>())
            .map_err(|e| storage(ctx, e))?;
        rows
    };
    let named: Vec<&(String, String)> = concepts
        .iter()
        .filter(|(_, term)| crate::knowledge::occurrences(&st.text, term).0 > 0)
        .collect();
    if named.len() < 2 {
        return Err(invalid(
            ctx,
            "This statement names fewer than two of your concepts, so there is no link to suggest.",
        ));
    }
    let statement = clip_words(&st.text, 1_000);
    let now = csm::now_ms();
    let mut made = Vec::new();
    for (i, a) in named.iter().enumerate() {
        for b in &named[i + 1..] {
            if made.len() >= MAX_SUGGESTED_LINKS {
                break;
            }
            if live_link_between(ctx, &a.0, &b.0, LearningLinkRole::Related, true)? {
                continue;
            }
            let id: Id<kinds::Relationship> = Id::new();
            ctx.tx()
                .execute(
                    "INSERT INTO learning_links (id, from_id, target_kind, target_id, role, note, created_at, state, suggested_by, message_id)
                     VALUES (?1, ?2, 'concept', ?3, 'related', ?4, ?5, 'proposed', ?6, ?7)",
                    params![id.to_string(), a.0, b.0, statement, now, session_id.to_string(), p.message_id],
                )
                .map_err(|e| storage(ctx, e))?;
            let out = json!({ "id": id, "from_id": a.0, "target_id": b.0, "session_id": session_id,
                "message_id": p.message_id, "statement": p.statement, "basis": "suggested" });
            ctx.emit("learning.link_suggested", Some(id.to_string()), None, out.clone());
            made.push(out);
        }
    }
    if made.is_empty() {
        return Err(invalid(ctx, "Those concepts are already linked."));
    }
    Ok(json!({ "suggested": made }))
}

/// `learning.link.decide` (student): accept or reject a link the assistant suggested. Accepting
/// makes it count (who suggested it is kept); a rejected one is kept and no longer drawn.
fn decide_link(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::DecideLearningLink = decode(ctx, payload)?;
    let id = target_link(ctx)?;
    let l = stored_link(ctx, &id)?;
    if l.state != "proposed" || l.removed {
        return Err(invalid(ctx, "That link is not waiting for your answer."));
    }
    let note = opt_text(ctx, &p.note, "note")?;
    ctx.tx()
        .execute(
            "UPDATE learning_links SET state = ?2, decided_at = ?3, decided_note = ?4 WHERE id = ?1 AND state = 'proposed'",
            params![id.to_string(), if p.accept { "accepted" } else { "rejected" }, csm::now_ms(), note],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "id": id, "accepted": p.accept, "note": note, "from_id": l.from_id, "target_id": l.target_id });
    ctx.emit("learning.link_decided", Some(id.to_string()), None, out.clone());
    Ok(out)
}

fn link_remove(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let reason = text(ctx, payload["reason"].as_str().unwrap_or(""), 2_000, "reason")?;
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which link to remove."))?;
    let id: Id<kinds::Relationship> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a link."))?;
    if stored_link(ctx, &id)?.state == "proposed" {
        return Err(invalid(
            ctx,
            "This is the assistant's suggestion: accept or reject it instead.",
        ));
    }
    let n = ctx
        .tx()
        .execute(
            "UPDATE learning_links SET removed_at = ?2, removed_reason = ?3 WHERE id = ?1 AND removed_at IS NULL",
            params![id.to_string(), csm::now_ms(), reason],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(invalid(ctx, "That link does not exist or was already removed."));
    }
    let out = json!({ "id": id, "reason": reason });
    ctx.emit("learning.link_removed", Some(id.to_string()), None, out.clone());
    Ok(out)
}

/// The assistant suggests a connection from one statement of an answer it gave in this session.
/// Folio reads the statement, its label and the files of the passages it cites from the record;
/// the assistant supplies nothing but which statement. It needs at least one cited passage.
fn propose_connection(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(ErrorCode::AuthDenied, "Only the assistant suggests connections."));
    };
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Propose {
        message_id: String,
        statement: u32,
        #[serde(default)]
        concept_id: Option<Id<kinds::Concept>>,
    }
    let p: Propose = decode(ctx, payload)?;
    if let Some(c) = &p.concept_id {
        concept_exists(ctx, c)?;
    }
    let row: Option<(String, Option<String>, Option<String>)> = ctx
        .tx()
        .query_row(
            "SELECT session_id, answer, context FROM ai_messages WHERE id = ?1 AND role = 'assistant'",
            [&p.message_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let Some((owner, answer, context)) = row else {
        return Err(invalid(ctx, "That answer is not on record."));
    };
    if owner != session_id.to_string() {
        return Err(invalid(ctx, "That answer belongs to another session."));
    }
    let answer: csm::CheckedAnswer = answer
        .as_deref()
        .and_then(|a| serde_json::from_str(a).ok())
        .ok_or_else(|| invalid(ctx, "That answer has no checked statements."))?;
    let passages: Vec<csm::Passage> = context
        .as_deref()
        .and_then(|c| serde_json::from_str(c).ok())
        .unwrap_or_default();
    let st = answer
        .statements
        .get(p.statement as usize)
        .ok_or_else(|| invalid(ctx, "That statement is not in the answer."))?;
    let mut assets: Vec<String> = Vec::new();
    for n in &st.passages {
        if let Some(ps) = passages.iter().find(|x| x.n == *n) {
            let a = ps.asset_id.to_string();
            if !assets.contains(&a) {
                assets.push(a);
            }
        }
    }
    if assets.is_empty() {
        return Err(invalid(
            ctx,
            "This statement cites none of your sources, so there is nothing to connect.",
        ));
    }
    let label = serde_json::to_value(st.label)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default();
    let id: Id<kinds::Reflection> = Id::new();
    let now = csm::now_ms();
    let n = ctx
        .tx()
        .execute(
            "INSERT OR IGNORE INTO connection_suggestions (id, session_id, message_id, statement, text, label, asset_ids, concept_id, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                id.to_string(),
                session_id.to_string(),
                p.message_id,
                p.statement,
                st.text,
                label,
                serde_json::to_string(&assets).unwrap_or_default(),
                p.concept_id.map(|c| c.to_string()),
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(invalid(
            ctx,
            "That statement was already suggested as a connection.",
        ));
    }
    let out = json!({ "id": id, "session_id": session_id, "message_id": p.message_id, "statement": p.statement,
        "text": st.text, "asset_ids": assets, "concept_id": p.concept_id, "basis": "suggested" });
    ctx.emit(
        "learning.connection_suggested",
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

fn decide_connection(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let accept = payload["accept"]
        .as_bool()
        .ok_or_else(|| invalid(ctx, "Say whether you accept the connection."))?;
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
            "UPDATE connection_suggestions SET decided = ?2, student_note = ?3, decided_at = ?4 WHERE id = ?1 AND decided IS NULL",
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
        "learning.connection_decided",
        Some(id.to_string()),
        None,
        out.clone(),
    );
    Ok(out)
}

fn share_review(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let include = payload["include"]
        .as_bool()
        .ok_or_else(|| invalid(ctx, "Say whether to include the learning review in the reports."))?;
    ctx.tx()
        .execute(
            "INSERT INTO learning_settings (key, value, updated_at) VALUES ('review_in_reports', ?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
            params![if include { "true" } else { "false" }, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = json!({ "include": include });
    ctx.emit("learning.review_sharing_set", None, None, out.clone());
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

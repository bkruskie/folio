//! `feedback`: the instructor feedback layer (ADR-0070).
//!
//! * **The student's work is never touched.** An instructor reads a submission in review mode
//!   (ADR-0053/0055). Their comments, highlights, rubric and chosen questions live in the
//!   instructor's own app database, per submission — the project id and the record's fingerprint
//!   when it was reviewed — so they can close and come back. Nothing here writes to a project
//!   database or a project's record; every change is an app-scope command, audited in the
//!   instructor's own app record (`feedback.*` events).
//! * **The instructor decides; Folio never scores.** Rubric levels are chosen by the instructor;
//!   Folio adds up the points chosen. Questions drawn from the record are suggestions the
//!   instructor keeps, edits or discards ([`questions`]).
//! * **Feedback travels as a signed file** ([`file`]): the instructor's Ed25519 key signs it, and
//!   it names the submission it is for. The student's Folio verifies it before anything is added
//!   and records the import ([`import`]).
//!
//! Commands (app scope, the instructor): `feedback.submission.open` (host-only: the host reads
//! the reviewed project's id and fingerprint itself), `feedback.comment.add`,
//! `feedback.highlight.add`, `feedback.item.edit`, `feedback.item.remove`,
//! `feedback.meanings.set`, `feedback.rubric.set`, `feedback.template.save`,
//! `feedback.template.remove`, `feedback.question.keep`, `feedback.question.discard`,
//! `feedback.file_written` (host-only). Project scope (the student): `feedback.import`
//! (host-only: the host reads the file the student picked).

pub mod file;
pub mod import;
pub mod questions;
pub mod rubric;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::{kinds, ErrorCode, ErrorEnvelope, Id, Revision};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};
use file::{Content, FileComment, FileHighlight, FileQuestion, Instructor, Meaning};
use rubric::Rubric;

pub const SUBMISSION_OPEN: &str = "feedback.submission.open";
pub const COMMENT_ADD: &str = "feedback.comment.add";
pub const HIGHLIGHT_ADD: &str = "feedback.highlight.add";
pub const ITEM_EDIT: &str = "feedback.item.edit";
pub const ITEM_REMOVE: &str = "feedback.item.remove";
pub const MEANINGS_SET: &str = "feedback.meanings.set";
pub const RUBRIC_SET: &str = "feedback.rubric.set";
pub const TEMPLATE_SAVE: &str = "feedback.template.save";
pub const TEMPLATE_REMOVE: &str = "feedback.template.remove";
pub const QUESTION_KEEP: &str = "feedback.question.keep";
pub const QUESTION_DISCARD: &str = "feedback.question.discard";
pub const FILE_WRITTEN: &str = "feedback.file_written";
pub const IMPORT: &str = import::IMPORT;

/// Commands an instructor may run while a project is open for review (they write only to the
/// instructor's app database).
pub const REVIEW_COMMANDS: &[&str] = &[
    COMMENT_ADD,
    HIGHLIGHT_ADD,
    ITEM_EDIT,
    ITEM_REMOVE,
    MEANINGS_SET,
    RUBRIC_SET,
    TEMPLATE_SAVE,
    TEMPLATE_REMOVE,
    QUESTION_KEEP,
    QUESTION_DISCARD,
];

/// Longest comment, note or question.
pub const MAX_TEXT: usize = 4_000;
/// Most comments, highlights and questions in one submission's feedback.
pub const MAX_ITEMS: usize = 500;
/// Most highlight meanings.
pub const MAX_MEANINGS: usize = 12;
/// The kinds a comment (and a meaning's tone) can be, as margin comments (ADR-0066).
pub const KINDS: [&str; 4] = ["praise", "suggestion", "question", "must_fix"];

/// App-database migration (ADR-0073): the earlier words of an edited feedback item, kept.
pub const FEEDBACK_APP_V2: Migration = Migration {
    version: 19,
    name: "instructor_feedback_item_edits",
    sql: "
        CREATE TABLE feedback_item_edits (
            item_id     TEXT NOT NULL REFERENCES feedback_items (id),
            seq         INTEGER NOT NULL,
            text_before TEXT NOT NULL,
            at          INTEGER NOT NULL,
            PRIMARY KEY (item_id, seq)
        );
        CREATE TRIGGER feedback_item_edits_fixed BEFORE UPDATE ON feedback_item_edits
            BEGIN SELECT RAISE(ABORT, 'earlier words are kept as they were'); END;
        CREATE TRIGGER feedback_item_edits_kept BEFORE DELETE ON feedback_item_edits
            BEGIN SELECT RAISE(ABORT, 'earlier words are kept'); END;
    ",
};

/// App-database migration: the instructor's feedback, per submission, and their templates.
pub const FEEDBACK_APP_V1: Migration = Migration {
    version: 17,
    name: "instructor_feedback",
    sql: "
        CREATE TABLE feedback_submissions (
            id          TEXT PRIMARY KEY,
            project_id  TEXT NOT NULL,
            fingerprint TEXT NOT NULL,
            events      INTEGER NOT NULL,
            title       TEXT NOT NULL,
            created_at  INTEGER NOT NULL,
            updated_at  INTEGER NOT NULL,
            UNIQUE (project_id, fingerprint)
        );
        CREATE TABLE feedback_items (
            id            TEXT PRIMARY KEY,
            submission_id TEXT NOT NULL REFERENCES feedback_submissions (id),
            kind          TEXT NOT NULL CHECK (kind IN ('comment','highlight','question')),
            document_id   TEXT,
            segment_id    TEXT,
            char_start    INTEGER,
            char_end      INTEGER,
            quote         TEXT NOT NULL DEFAULT '',
            text          TEXT NOT NULL DEFAULT '',
            comment_kind  TEXT CHECK (comment_kind IS NULL OR comment_kind IN ('praise','suggestion','question','must_fix')),
            meaning       TEXT,
            question_key  TEXT,
            revision      INTEGER NOT NULL CHECK (revision > 0),
            created_at    INTEGER NOT NULL,
            updated_at    INTEGER NOT NULL,
            removed_at    INTEGER,
            CHECK ((kind = 'question') = (segment_id IS NULL))
        );
        CREATE INDEX feedback_items_submission ON feedback_items (submission_id);
        CREATE TABLE feedback_rubrics (
            submission_id TEXT PRIMARY KEY REFERENCES feedback_submissions (id),
            rubric        TEXT NOT NULL,
            revision      INTEGER NOT NULL CHECK (revision > 0),
            updated_at    INTEGER NOT NULL
        );
        CREATE TABLE feedback_discarded (
            submission_id TEXT NOT NULL REFERENCES feedback_submissions (id),
            question_key  TEXT NOT NULL,
            at            INTEGER NOT NULL,
            PRIMARY KEY (submission_id, question_key)
        );
        CREATE TABLE feedback_templates (
            id         TEXT PRIMARY KEY,
            name       TEXT NOT NULL,
            rubric     TEXT NOT NULL,
            revision   INTEGER NOT NULL CHECK (revision > 0),
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL,
            removed_at INTEGER
        );
        CREATE TABLE feedback_meanings (
            id       TEXT PRIMARY KEY CHECK (id = 'meanings'),
            list     TEXT NOT NULL,
            revision INTEGER NOT NULL CHECK (revision > 0)
        );
        CREATE TABLE feedback_files (
            submission_id TEXT NOT NULL REFERENCES feedback_submissions (id),
            sha256        TEXT NOT NULL,
            sealed        INTEGER NOT NULL,
            at            INTEGER NOT NULL,
            PRIMARY KEY (submission_id, sha256)
        );
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [
        SUBMISSION_OPEN,
        COMMENT_ADD,
        HIGHLIGHT_ADD,
        ITEM_EDIT,
        ITEM_REMOVE,
        MEANINGS_SET,
        RUBRIC_SET,
        TEMPLATE_SAVE,
        TEMPLATE_REMOVE,
        QUESTION_KEEP,
        QUESTION_DISCARD,
        FILE_WRITTEN,
        IMPORT,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let app: [(&'static str, crate::Handler); 12] = [
        (SUBMISSION_OPEN, submission_open),
        (COMMENT_ADD, comment_add),
        (HIGHLIGHT_ADD, highlight_add),
        (ITEM_EDIT, item_edit),
        (ITEM_REMOVE, item_remove),
        (MEANINGS_SET, meanings_set),
        (RUBRIC_SET, rubric_set),
        (TEMPLATE_SAVE, template_save),
        (TEMPLATE_REMOVE, template_remove),
        (QUESTION_KEEP, question_keep),
        (QUESTION_DISCARD, question_discard),
        (FILE_WRITTEN, file_written),
    ];
    for (command_type, handler) in app {
        core.register(CommandSpec {
            command_type,
            scope: Scope::App,
            handler,
        });
    }
    core.register(CommandSpec {
        command_type: IMPORT,
        scope: Scope::Project,
        handler: import::handle,
    });
}

// ---------------------------------------------------------------------------------------------
// Views

/// One comment, highlight or question in the instructor's feedback.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemView {
    pub id: String,
    /// `comment`, `highlight` or `question`.
    pub kind: String,
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
    pub start: Option<u32>,
    pub end: Option<u32>,
    pub quote: String,
    /// The comment's words, the highlight's note, or the question.
    pub text: String,
    pub comment_kind: Option<String>,
    /// The highlight's meaning id.
    pub meaning: Option<String>,
    /// The suggestion a kept question came from (none: the instructor's own).
    pub question_key: Option<String>,
    pub revision: u64,
    pub created_at: i64,
    pub updated_at: i64,
    /// When its words were last changed after it was written (ADR-0073); none: never edited.
    #[serde(default)]
    pub edited_at: Option<i64>,
    /// Its earlier words, oldest first (kept in the instructor's store; never lost).
    #[serde(default)]
    pub earlier: Vec<String>,
}

/// An item with its kept earlier words.
fn with_edits(conn: &Connection, mut v: ItemView) -> rusqlite::Result<ItemView> {
    let mut st =
        conn.prepare("SELECT text_before, at FROM feedback_item_edits WHERE item_id = ?1 ORDER BY seq")?;
    let rows: Vec<(String, i64)> = st
        .query_map([&v.id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    v.edited_at = rows.last().map(|(_, at)| *at);
    v.earlier = rows.into_iter().map(|(t, _)| t).collect();
    Ok(v)
}

/// The feedback on one submission, as the instructor has it now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubmissionView {
    pub id: String,
    pub project_id: String,
    pub fingerprint: String,
    pub events: u64,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub comments: Vec<ItemView>,
    pub highlights: Vec<ItemView>,
    pub questions: Vec<ItemView>,
    /// Suggestion keys the instructor discarded.
    pub discarded: Vec<String>,
    pub rubric: Option<Rubric>,
    pub rubric_revision: u64,
    pub total: Option<rubric::Total>,
    /// Feedback files written for this submission (SHA-256 and when).
    pub files: Vec<WrittenFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrittenFile {
    pub sha256: String,
    pub sealed: bool,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TemplateView {
    pub id: String,
    pub name: String,
    pub rubric: Rubric,
    pub revision: u64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MeaningsView {
    pub meanings: Vec<Meaning>,
    /// 0 while the defaults have never been changed.
    pub revision: u64,
}

/// The four meanings an instructor's highlight starts with (each editable).
pub fn default_meanings() -> Vec<Meaning> {
    [
        ("strong", "Strong", "praise"),
        ("unclear", "Unclear", "question"),
        ("needs_source", "Needs a source", "must_fix"),
        ("check_this", "Check this", "suggestion"),
    ]
    .into_iter()
    .map(|(id, label, tone)| Meaning {
        id: id.into(),
        label: label.into(),
        tone: tone.into(),
    })
    .collect()
}

pub fn meanings(conn: &Connection) -> rusqlite::Result<MeaningsView> {
    let row: Option<(String, i64)> = conn
        .query_row(
            "SELECT list, revision FROM feedback_meanings WHERE id = 'meanings'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        Some((list, rev)) => MeaningsView {
            meanings: serde_json::from_str(&list).unwrap_or_else(|_| default_meanings()),
            revision: rev as u64,
        },
        None => MeaningsView {
            meanings: default_meanings(),
            revision: 0,
        },
    })
}

const ITEM_COLS: &str = "id, kind, document_id, segment_id, char_start, char_end, quote, text, comment_kind,
    meaning, question_key, revision, created_at, updated_at";

fn item_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ItemView> {
    Ok(ItemView {
        id: r.get(0)?,
        kind: r.get(1)?,
        document_id: r.get(2)?,
        segment_id: r.get(3)?,
        start: r.get(4)?,
        end: r.get(5)?,
        quote: r.get(6)?,
        text: r.get(7)?,
        comment_kind: r.get(8)?,
        meaning: r.get(9)?,
        question_key: r.get(10)?,
        revision: r.get::<_, i64>(11)? as u64,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
        edited_at: None,
        earlier: Vec::new(),
    })
}

fn item(conn: &Connection, id: &str) -> rusqlite::Result<Option<(String, ItemView, Option<i64>)>> {
    let got = conn
        .query_row(
            &format!("SELECT {ITEM_COLS}, submission_id, removed_at FROM feedback_items WHERE id = ?1"),
            [id],
            |r| Ok((r.get(14)?, item_row(r)?, r.get(15)?)),
        )
        .optional()?;
    got.map(|(s, v, removed)| Ok((s, with_edits(conn, v)?, removed)))
        .transpose()
}

/// The submission for a project at a fingerprint, if the instructor has feedback on it.
pub fn find_submission(
    conn: &Connection,
    project_id: &str,
    fingerprint: &str,
) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT id FROM feedback_submissions WHERE project_id = ?1 AND fingerprint = ?2",
        params![project_id, fingerprint],
        |r| r.get(0),
    )
    .optional()
}

/// Every submission the instructor has feedback on, newest first: (id, project, title, updated).
pub fn submissions(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String, i64)>> {
    let mut st = conn.prepare(
        "SELECT id, project_id, title, updated_at FROM feedback_submissions ORDER BY updated_at DESC",
    )?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?;
    rows.collect()
}

pub fn submission(conn: &Connection, id: &str) -> rusqlite::Result<Option<SubmissionView>> {
    let head: Option<(String, String, i64, String, i64, i64)> = conn
        .query_row(
            "SELECT project_id, fingerprint, events, title, created_at, updated_at FROM feedback_submissions WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((project_id, fingerprint, events, title, created_at, updated_at)) = head else {
        return Ok(None);
    };
    let mut st = conn.prepare(&format!(
        "SELECT {ITEM_COLS} FROM feedback_items WHERE submission_id = ?1 AND removed_at IS NULL ORDER BY created_at, id"
    ))?;
    let items: Vec<ItemView> = st.query_map([id], item_row)?.collect::<rusqlite::Result<_>>()?;
    let (mut comments, mut highlights, mut questions) = (Vec::new(), Vec::new(), Vec::new());
    for i in items {
        let i = with_edits(conn, i)?;
        match i.kind.as_str() {
            "comment" => comments.push(i),
            "highlight" => highlights.push(i),
            _ => questions.push(i),
        }
    }
    let mut st =
        conn.prepare("SELECT question_key FROM feedback_discarded WHERE submission_id = ?1 ORDER BY at")?;
    let discarded: Vec<String> = st
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let rub: Option<(String, i64)> = conn
        .query_row(
            "SELECT rubric, revision FROM feedback_rubrics WHERE submission_id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let (rubric, rubric_revision) = match rub {
        Some((r, rev)) => (serde_json::from_str::<Rubric>(&r).ok(), rev as u64),
        None => (None, 0),
    };
    let mut st =
        conn.prepare("SELECT sha256, sealed, at FROM feedback_files WHERE submission_id = ?1 ORDER BY at")?;
    let files = st
        .query_map([id], |r| {
            Ok(WrittenFile {
                sha256: r.get(0)?,
                sealed: r.get::<_, i64>(1)? != 0,
                at: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(SubmissionView {
        id: id.to_string(),
        project_id,
        fingerprint,
        events: events as u64,
        title,
        created_at,
        updated_at,
        comments,
        highlights,
        questions,
        discarded,
        total: rubric.as_ref().map(Rubric::total),
        rubric,
        rubric_revision,
        files,
    }))
}

pub fn templates(conn: &Connection) -> rusqlite::Result<Vec<TemplateView>> {
    let mut st = conn.prepare(
        "SELECT id, name, rubric, revision, created_at, updated_at FROM feedback_templates
         WHERE removed_at IS NULL ORDER BY name COLLATE NOCASE, created_at",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, rubric, revision, created_at, updated_at) = row?;
        if let Ok(rubric) = serde_json::from_str(&rubric) {
            out.push(TemplateView {
                id,
                name,
                rubric,
                revision: revision as u64,
                created_at,
                updated_at,
            });
        }
    }
    Ok(out)
}

/// What a feedback file for this submission holds, unsigned. The host signs `content` with the
/// instructor's key ([`crate::people::sign`] over [`file::message`]).
pub fn content(
    conn: &Connection,
    submission_id: &str,
    instructor: Instructor,
    now: i64,
) -> rusqlite::Result<Option<Content>> {
    let Some(s) = submission(conn, submission_id)? else {
        return Ok(None);
    };
    let m = meanings(conn)?.meanings;
    let meaning = |id: &Option<String>| -> Meaning {
        id.as_ref()
            .and_then(|id| m.iter().find(|x| &x.id == id).cloned())
            .unwrap_or_else(|| Meaning {
                id: id.clone().unwrap_or_default(),
                label: id.clone().unwrap_or_default(),
                tone: "suggestion".into(),
            })
    };
    Ok(Some(Content {
        format: file::FORMAT.into(),
        project_id: s.project_id,
        fingerprint: s.fingerprint,
        events: s.events,
        title: s.title,
        instructor,
        made_at: now,
        comments: s
            .comments
            .iter()
            .map(|c| FileComment {
                id: c.id.clone(),
                document_id: c.document_id.clone().unwrap_or_default(),
                segment_id: c.segment_id.clone().unwrap_or_default(),
                start: c.start.unwrap_or(0),
                end: c.end.unwrap_or(0),
                quote: c.quote.clone(),
                text: c.text.clone(),
                kind: c.comment_kind.clone(),
                edited_at: c.edited_at,
            })
            .collect(),
        highlights: s
            .highlights
            .iter()
            .map(|h| FileHighlight {
                id: h.id.clone(),
                document_id: h.document_id.clone().unwrap_or_default(),
                segment_id: h.segment_id.clone().unwrap_or_default(),
                start: h.start.unwrap_or(0),
                end: h.end.unwrap_or(0),
                quote: h.quote.clone(),
                meaning: meaning(&h.meaning),
                note: h.text.clone(),
                edited_at: h.edited_at,
            })
            .collect(),
        rubric: s.rubric,
        questions: s
            .questions
            .iter()
            .map(|q| FileQuestion {
                id: q.id.clone(),
                text: q.text.clone(),
            })
            .collect(),
    }))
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
    tracing::error!(error = %e, "feedback write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save the feedback. Nothing was changed.",
    )
}

fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}

fn encode<T: Serialize>(ctx: &HandlerCtx<'_>, v: &T) -> Result<Value, ErrorEnvelope> {
    serde_json::to_value(v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect::<String>()
        .trim()
        .to_string()
}

fn text(ctx: &HandlerCtx<'_>, s: &str, required: bool) -> Result<String, ErrorEnvelope> {
    let t = clean(s);
    if required && t.is_empty() {
        return Err(invalid(ctx, "Write something first."));
    }
    if t.chars().count() > MAX_TEXT {
        return Err(invalid(ctx, "Feedback can be up to 4,000 characters."));
    }
    Ok(t)
}

fn kind_ok(ctx: &HandlerCtx<'_>, k: &Option<String>) -> Result<(), ErrorEnvelope> {
    match k {
        Some(k) if !KINDS.contains(&k.as_str()) => Err(invalid(ctx, "That is not a kind of comment.")),
        _ => Ok(()),
    }
}

fn target_id(ctx: &HandlerCtx<'_>) -> Result<(String, Option<u64>), ErrorEnvelope> {
    let t = ctx.target().ok_or_else(|| invalid(ctx, "Say which item."))?;
    Ok((t.record_id.clone(), t.expected_revision.map(|r| r.0)))
}

fn live_submission(ctx: &HandlerCtx<'_>, id: &str) -> Result<(), ErrorEnvelope> {
    let n: i64 = ctx
        .tx()
        .query_row(
            "SELECT COUNT(*) FROM feedback_submissions WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if n == 0 {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That submission has no feedback here. Nothing was changed.",
        ));
    }
    Ok(())
}

fn touch(ctx: &HandlerCtx<'_>, id: &str, now: i64) -> Result<(), ErrorEnvelope> {
    ctx.tx()
        .execute(
            "UPDATE feedback_submissions SET updated_at = ?2 WHERE id = ?1",
            params![id, now],
        )
        .map(|_| ())
        .map_err(|e| storage(ctx, e))
}

fn count_items(ctx: &HandlerCtx<'_>, submission: &str) -> Result<usize, ErrorEnvelope> {
    ctx.tx()
        .query_row(
            "SELECT COUNT(*) FROM feedback_items WHERE submission_id = ?1 AND removed_at IS NULL",
            [submission],
            |r| r.get::<_, i64>(0),
        )
        .map(|n| n as usize)
        .map_err(|e| storage(ctx, e))
}

fn submission_value(ctx: &HandlerCtx<'_>, id: &str) -> Result<Value, ErrorEnvelope> {
    let s = submission(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "submission vanished"))?;
    encode(ctx, &s)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenSubmission {
    project_id: String,
    fingerprint: String,
    events: u64,
    #[serde(default)]
    title: String,
}

/// The host opens the feedback for the submission under review (made the first time).
fn submission_open(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: OpenSubmission = decode(ctx, payload)?;
    if p.project_id.parse::<Id<kinds::Project>>().is_err() {
        return Err(invalid(ctx, "That is not a project."));
    }
    if p.fingerprint.len() != 64 || !p.fingerprint.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(ctx, "A record fingerprint is 64 hexadecimal characters."));
    }
    if let Some(id) = find_submission(ctx.tx(), &p.project_id, &p.fingerprint).map_err(|e| storage(ctx, e))? {
        return submission_value(ctx, &id);
    }
    let id: Id<kinds::FeedbackSubmission> = Id::new();
    let now = csm::now_ms();
    let title: String = clean(&p.title).chars().take(200).collect();
    ctx.tx()
        .execute(
            "INSERT INTO feedback_submissions (id, project_id, fingerprint, events, title, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![id.to_string(), p.project_id, p.fingerprint, p.events as i64, title, now],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "feedback.submission.opened",
        Some(id.to_string()),
        Some(Revision(1)),
        json!({ "project_id": p.project_id, "fingerprint": p.fingerprint, "events": p.events, "title": title }),
    );
    submission_value(ctx, &id.to_string())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    submission_id: String,
    document_id: String,
    segment_id: String,
    start: u32,
    end: u32,
    /// Filled in by the host from the reviewed paper (never the window's say-so).
    quote: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    meaning: Option<String>,
}

fn add_placed(ctx: &mut HandlerCtx<'_>, payload: &Value, highlight: bool) -> Result<Value, ErrorEnvelope> {
    let p: Place = decode(ctx, payload)?;
    live_submission(ctx, &p.submission_id)?;
    if p.document_id.parse::<Id<kinds::Document>>().is_err()
        || !p.segment_id.starts_with("seg_")
        || p.segment_id.len() > 64
    {
        return Err(invalid(ctx, "Say which words of the paper."));
    }
    if p.end <= p.start || p.quote.trim().is_empty() {
        return Err(invalid(ctx, "Select some words of the paper first."));
    }
    if count_items(ctx, &p.submission_id)? >= MAX_ITEMS {
        return Err(invalid(ctx, "This feedback already has 500 items."));
    }
    let quote: String = p.quote.chars().take(2_000).collect();
    let body = text(ctx, &p.text, !highlight)?;
    let (kind, comment_kind, meaning) = if highlight {
        let m = p
            .meaning
            .clone()
            .ok_or_else(|| invalid(ctx, "Say what the highlight means."))?;
        let known = meanings(ctx.tx()).map_err(|e| storage(ctx, e))?;
        if !known.meanings.iter().any(|x| x.id == m) {
            return Err(invalid(ctx, "That meaning is not one of yours."));
        }
        ("highlight", None, Some(m))
    } else {
        kind_ok(ctx, &p.kind)?;
        ("comment", p.kind.clone(), None)
    };
    let id: Id<kinds::FeedbackItem> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO feedback_items (id, submission_id, kind, document_id, segment_id, char_start, char_end,
                quote, text, comment_kind, meaning, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 1, ?12, ?12)",
            params![
                id.to_string(),
                p.submission_id,
                kind,
                p.document_id,
                p.segment_id,
                p.start,
                p.end,
                quote,
                body,
                comment_kind,
                meaning,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &p.submission_id, now)?;
    ctx.emit(
        if highlight { "feedback.highlight.added" } else { "feedback.comment.added" },
        Some(id.to_string()),
        Some(Revision(1)),
        json!({
            "submission_id": p.submission_id, "document_id": p.document_id, "segment_id": p.segment_id,
            "start": p.start, "end": p.end, "quote": quote, "text": body, "kind": comment_kind, "meaning": meaning,
        }),
    );
    let (_, v, _) = item(ctx.tx(), &id.to_string())
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "item vanished"))?;
    encode(ctx, &v)
}

fn comment_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    add_placed(ctx, payload, false)
}

fn highlight_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    add_placed(ctx, payload, true)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    #[serde(default)]
    text: Option<String>,
    /// A comment's kind; `""` clears it.
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    meaning: Option<String>,
}

fn current_item(ctx: &HandlerCtx<'_>) -> Result<(String, ItemView), ErrorEnvelope> {
    let (id, expected) = target_id(ctx)?;
    let (sub, v, removed) = item(ctx.tx(), &id).map_err(|e| storage(ctx, e))?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That feedback item is not here. Nothing was changed.",
        )
    })?;
    if removed.is_some() {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That feedback item was removed. Nothing was changed.",
        ));
    }
    if expected.is_some_and(|e| e != v.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "That item changed since you saw it. Nothing was changed.",
        ));
    }
    Ok((sub, v))
}

fn item_edit(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: Edit = decode(ctx, payload)?;
    let (sub, v) = current_item(ctx)?;
    let new_text = match &p.text {
        Some(t) => text(ctx, t, v.kind != "highlight")?,
        None => v.text.clone(),
    };
    let new_kind = match (&p.kind, v.kind.as_str()) {
        (Some(k), "comment") if k.is_empty() => None,
        (Some(k), "comment") => {
            let k = Some(k.clone());
            kind_ok(ctx, &k)?;
            k
        }
        (Some(_), _) => return Err(invalid(ctx, "Only a comment has a kind.")),
        (None, _) => v.comment_kind.clone(),
    };
    let new_meaning = match (&p.meaning, v.kind.as_str()) {
        (Some(m), "highlight") => {
            let known = meanings(ctx.tx()).map_err(|e| storage(ctx, e))?;
            if !known.meanings.iter().any(|x| &x.id == m) {
                return Err(invalid(ctx, "That meaning is not one of yours."));
            }
            Some(m.clone())
        }
        (Some(_), _) => return Err(invalid(ctx, "Only a highlight has a meaning.")),
        (None, _) => v.meaning.clone(),
    };
    let now = csm::now_ms();
    let rev = v.revision + 1;
    if new_text != v.text {
        // The earlier words stay (ADR-0073): the next file says the item was edited.
        ctx.tx()
            .execute(
                "INSERT INTO feedback_item_edits (item_id, seq, text_before, at)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM feedback_item_edits WHERE item_id = ?1), ?2, ?3)",
                params![v.id, v.text, now],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    ctx.tx()
        .execute(
            "UPDATE feedback_items SET text = ?2, comment_kind = ?3, meaning = ?4, revision = ?5, updated_at = ?6 WHERE id = ?1",
            params![v.id, new_text, new_kind, new_meaning, rev as i64, now],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &sub, now)?;
    ctx.emit(
        "feedback.item.edited",
        Some(v.id.clone()),
        Some(Revision(rev)),
        json!({ "submission_id": sub, "kind": v.kind, "before": v.text, "after": new_text, "comment_kind": new_kind, "meaning": new_meaning }),
    );
    let (_, v, _) = item(ctx.tx(), &v.id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "item vanished"))?;
    encode(ctx, &v)
}

fn item_remove(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let (sub, v) = current_item(ctx)?;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE feedback_items SET removed_at = ?2, revision = revision + 1, updated_at = ?2 WHERE id = ?1",
            params![v.id, now],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &sub, now)?;
    ctx.emit(
        "feedback.item.removed",
        Some(v.id.clone()),
        Some(Revision(v.revision + 1)),
        json!({ "submission_id": sub, "kind": v.kind, "text": v.text }),
    );
    submission_value(ctx, &sub)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetMeanings {
    meanings: Vec<Meaning>,
    #[serde(default)]
    expected_revision: Option<u64>,
}

fn meanings_set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetMeanings = decode(ctx, payload)?;
    if p.meanings.is_empty() || p.meanings.len() > MAX_MEANINGS {
        return Err(invalid(ctx, "Keep between 1 and 12 meanings."));
    }
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for m in p.meanings {
        let label = clean(&m.label);
        let id_ok = !m.id.is_empty()
            && m.id.len() <= 40
            && m.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !id_ok || !seen.insert(m.id.clone()) {
            return Err(invalid(ctx, "Every meaning needs its own id."));
        }
        if label.is_empty() || label.chars().count() > 40 {
            return Err(invalid(ctx, "A meaning's name needs 1 to 40 characters."));
        }
        if !KINDS.contains(&m.tone.as_str()) {
            return Err(invalid(
                ctx,
                "A meaning is shown as praise, a suggestion, a question or a must-fix.",
            ));
        }
        list.push(Meaning {
            id: m.id,
            label,
            tone: m.tone,
        });
    }
    let cur = meanings(ctx.tx()).map_err(|e| storage(ctx, e))?;
    if p.expected_revision.is_some_and(|e| e != cur.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "Your meanings changed since you saw them. Nothing was changed.",
        ));
    }
    // A meaning still used by a highlight cannot go.
    let mut st = ctx
        .tx()
        .prepare(
            "SELECT DISTINCT meaning FROM feedback_items WHERE kind = 'highlight' AND removed_at IS NULL",
        )
        .map_err(|e| storage(ctx, e))?;
    let used: Vec<String> = st
        .query_map([], |r| r.get(0))
        .and_then(|r| r.collect())
        .map_err(|e| storage(ctx, e))?;
    drop(st);
    if let Some(u) = used.iter().find(|u| !list.iter().any(|m| &m.id == *u)) {
        let name = cur
            .meanings
            .iter()
            .find(|m| &m.id == u)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| u.clone());
        return Err(invalid(
            ctx,
            &format!("“{name}” is still used by a highlight; change those highlights first."),
        ));
    }
    let rev = cur.revision + 1;
    let json_list =
        serde_json::to_string(&list).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "INSERT INTO feedback_meanings (id, list, revision) VALUES ('meanings', ?1, ?2)
             ON CONFLICT (id) DO UPDATE SET list = excluded.list, revision = excluded.revision",
            params![json_list, rev as i64],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "feedback.meanings.set",
        Some("meanings".into()),
        Some(Revision(rev)),
        json!({ "meanings": list }),
    );
    encode(
        ctx,
        &MeaningsView {
            meanings: list,
            revision: rev,
        },
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetRubric {
    submission_id: String,
    rubric: Option<Rubric>,
    #[serde(default)]
    expected_revision: Option<u64>,
}

fn rubric_set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetRubric = decode(ctx, payload)?;
    live_submission(ctx, &p.submission_id)?;
    let cur: Option<i64> = ctx
        .tx()
        .query_row(
            "SELECT revision FROM feedback_rubrics WHERE submission_id = ?1",
            [&p.submission_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let cur = cur.unwrap_or(0) as u64;
    if p.expected_revision.is_some_and(|e| e != cur) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The rubric changed since you saw it. Nothing was changed.",
        ));
    }
    let now = csm::now_ms();
    let rev = cur + 1;
    let rubric = match p.rubric {
        Some(r) => Some(r.checked().map_err(|why| invalid(ctx, &why))?),
        None => None,
    };
    let stored =
        serde_json::to_string(&rubric).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "INSERT INTO feedback_rubrics (submission_id, rubric, revision, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (submission_id) DO UPDATE SET rubric = excluded.rubric, revision = excluded.revision,
                updated_at = excluded.updated_at",
            params![p.submission_id, stored, rev as i64, now],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &p.submission_id, now)?;
    ctx.emit(
        "feedback.rubric.set",
        Some(p.submission_id.clone()),
        Some(Revision(rev)),
        json!({ "rubric": rubric, "total": rubric.as_ref().map(Rubric::total) }),
    );
    submission_value(ctx, &p.submission_id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SaveTemplate {
    #[serde(default)]
    template_id: Option<String>,
    name: String,
    rubric: Rubric,
}

fn template_save(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SaveTemplate = decode(ctx, payload)?;
    let name = clean(&p.name);
    if name.is_empty() || name.chars().count() > 120 {
        return Err(invalid(ctx, "A template's name needs 1 to 120 characters."));
    }
    let rubric = p.rubric.checked().map_err(|why| invalid(ctx, &why))?.blank();
    let stored =
        serde_json::to_string(&rubric).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let now = csm::now_ms();
    let (id, rev) = match p.template_id {
        Some(id) => {
            let cur: Option<(i64, Option<i64>)> = ctx
                .tx()
                .query_row(
                    "SELECT revision, removed_at FROM feedback_templates WHERE id = ?1",
                    [&id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(|e| storage(ctx, e))?;
            let Some((rev, None)) = cur else {
                return Err(ctx.error(
                    ErrorCode::NotFoundRecord,
                    "That template is not here. Nothing was changed.",
                ));
            };
            let rev = rev as u64 + 1;
            ctx.tx()
                .execute(
                    "UPDATE feedback_templates SET name = ?2, rubric = ?3, revision = ?4, updated_at = ?5 WHERE id = ?1",
                    params![id, name, stored, rev as i64, now],
                )
                .map_err(|e| storage(ctx, e))?;
            (id, rev)
        }
        None => {
            let id = Id::<kinds::FeedbackTemplate>::new().to_string();
            ctx.tx()
                .execute(
                    "INSERT INTO feedback_templates (id, name, rubric, revision, created_at, updated_at)
                     VALUES (?1, ?2, ?3, 1, ?4, ?4)",
                    params![id, name, stored, now],
                )
                .map_err(|e| storage(ctx, e))?;
            (id, 1)
        }
    };
    ctx.emit(
        "feedback.template.saved",
        Some(id.clone()),
        Some(Revision(rev)),
        json!({ "name": name, "rubric": rubric }),
    );
    encode(
        ctx,
        &TemplateView {
            id,
            name,
            rubric,
            revision: rev,
            created_at: now,
            updated_at: now,
        },
    )
}

fn template_remove(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let (id, _) = target_id(ctx)?;
    let now = csm::now_ms();
    let n = ctx
        .tx()
        .execute(
            "UPDATE feedback_templates SET removed_at = ?2, revision = revision + 1, updated_at = ?2 WHERE id = ?1 AND removed_at IS NULL",
            params![id, now],
        )
        .map_err(|e| storage(ctx, e))?;
    if n == 0 {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That template is not here. Nothing was changed.",
        ));
    }
    ctx.emit("feedback.template.removed", Some(id.clone()), None, json!({}));
    Ok(json!({ "removed": id }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeepQuestion {
    submission_id: String,
    /// The suggestion it comes from (none: the instructor's own question).
    #[serde(default)]
    key: Option<String>,
    text: String,
}

fn question_keep(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: KeepQuestion = decode(ctx, payload)?;
    live_submission(ctx, &p.submission_id)?;
    let body = text(ctx, &p.text, true)?;
    if p.key.as_ref().is_some_and(|k| k.is_empty() || k.len() > 200) {
        return Err(invalid(ctx, "That suggestion is not known."));
    }
    if count_items(ctx, &p.submission_id)? >= MAX_ITEMS {
        return Err(invalid(ctx, "This feedback already has 500 items."));
    }
    if let Some(k) = &p.key {
        let kept: i64 = ctx
            .tx()
            .query_row(
                "SELECT COUNT(*) FROM feedback_items WHERE submission_id = ?1 AND question_key = ?2 AND removed_at IS NULL",
                params![p.submission_id, k],
                |r| r.get(0),
            )
            .map_err(|e| storage(ctx, e))?;
        if kept > 0 {
            return Err(invalid(ctx, "You already kept this question."));
        }
        ctx.tx()
            .execute(
                "DELETE FROM feedback_discarded WHERE submission_id = ?1 AND question_key = ?2",
                params![p.submission_id, k],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    let id: Id<kinds::FeedbackItem> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO feedback_items (id, submission_id, kind, text, question_key, revision, created_at, updated_at)
             VALUES (?1, ?2, 'question', ?3, ?4, 1, ?5, ?5)",
            params![id.to_string(), p.submission_id, body, p.key, now],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &p.submission_id, now)?;
    ctx.emit(
        "feedback.question.kept",
        Some(id.to_string()),
        Some(Revision(1)),
        json!({ "submission_id": p.submission_id, "key": p.key, "text": body }),
    );
    submission_value(ctx, &p.submission_id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DiscardQuestion {
    submission_id: String,
    key: String,
}

fn question_discard(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DiscardQuestion = decode(ctx, payload)?;
    live_submission(ctx, &p.submission_id)?;
    if p.key.is_empty() || p.key.len() > 200 {
        return Err(invalid(ctx, "That suggestion is not known."));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT OR IGNORE INTO feedback_discarded (submission_id, question_key, at) VALUES (?1, ?2, ?3)",
            params![p.submission_id, p.key, now],
        )
        .map_err(|e| storage(ctx, e))?;
    touch(ctx, &p.submission_id, now)?;
    ctx.emit(
        "feedback.question.discarded",
        Some(p.submission_id.clone()),
        None,
        json!({ "key": p.key }),
    );
    submission_value(ctx, &p.submission_id)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    submission_id: String,
    sha256: String,
    sealed: bool,
    instructor_fingerprint: String,
}

/// The host wrote a signed feedback file for a submission (recorded in the instructor's record).
fn file_written(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: Written = decode(ctx, payload)?;
    live_submission(ctx, &p.submission_id)?;
    if p.sha256.len() != 64 || !p.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid(ctx, "That is not a file's SHA-256."));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT OR IGNORE INTO feedback_files (submission_id, sha256, sealed, at) VALUES (?1, ?2, ?3, ?4)",
            params![p.submission_id, p.sha256, p.sealed as i64, now],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "feedback.exported",
        Some(p.submission_id.clone()),
        None,
        json!({ "sha256": p.sha256, "sealed": p.sealed, "instructor_fingerprint": p.instructor_fingerprint }),
    );
    submission_value(ctx, &p.submission_id)
}

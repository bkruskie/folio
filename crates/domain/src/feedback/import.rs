//! The student's side (ADR-0070): opening a `.folio-feedback` file into the project.
//!
//! The handler checks everything again inside the project's transaction, whatever the host
//! already read: the signature over the content with the key the content names; that the file is
//! for this project; that this file was not opened before; that an instructor whose feedback is
//! already here signs with the same key. Then it finds the submission's fingerprint in today's
//! record (the feedback was written on that record; the record may have continued since, which
//! is said plainly) and places each comment and highlight on the paper as it is now: the same
//! words at the same place, the same words elsewhere in the same passage, or the same words once
//! anywhere else in the paper — otherwise "couldn't place", listed and never guessed.
//!
//! Placed feedback becomes margin comments with `source = 'instructor_feedback'`, written by the
//! instructor's person (ADR-0066's seam): the student replies and resolves them with the usual
//! comment commands, all recorded. The paper's text and its history are never touched.
//! `feedback.imported` names the instructor's key fingerprint.
//!
//! **A later file from the same instructor (ADR-0072).** An item already placed by an earlier
//! file of theirs is not placed twice: when its words changed, the new words are kept as an edit
//! of that margin comment written by the instructor (the earlier words stay, the comment shows
//! "edited"); unchanged ones are left as they are. Only the instructor's signed file can change
//! their words; the student cannot.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::{kinds, ErrorCode, ErrorEnvelope, Id, Revision};
use storage::Migration;

use super::file::{self, Content, Signed};
use super::rubric::{Rubric, Total};
use crate::pipeline::HandlerCtx;

pub const IMPORT: &str = "feedback.import";

/// Project-database migration: imported feedback (kept for good) and the margin comments it
/// placed, which name their import.
pub const FEEDBACK_PROJECT_V1: Migration = Migration {
    version: 40,
    name: "instructor_feedback_imports",
    sql: "
        CREATE TABLE feedback_imports (
            id                     TEXT PRIMARY KEY,
            file_sha256            TEXT NOT NULL UNIQUE,
            instructor_person      TEXT NOT NULL,
            instructor_name        TEXT NOT NULL,
            instructor_key         TEXT NOT NULL,
            instructor_fingerprint TEXT NOT NULL,
            submission_fingerprint TEXT NOT NULL,
            submission_events      INTEGER NOT NULL,
            found_at               INTEGER,
            events_at_import       INTEGER NOT NULL,
            made_at                INTEGER NOT NULL,
            imported_at            INTEGER NOT NULL,
            content                TEXT NOT NULL,
            signature              TEXT NOT NULL,
            placement              TEXT NOT NULL
        );
        CREATE TRIGGER feedback_imports_fixed BEFORE UPDATE ON feedback_imports
            BEGIN SELECT RAISE(ABORT, 'imported feedback is never changed'); END;
        CREATE TRIGGER feedback_imports_kept BEFORE DELETE ON feedback_imports
            BEGIN SELECT RAISE(ABORT, 'imported feedback is never deleted'); END;
        ALTER TABLE paper_comments ADD COLUMN feedback_import TEXT;
        CREATE TRIGGER paper_comments_feedback_fixed BEFORE UPDATE OF feedback_import ON paper_comments
            BEGIN SELECT RAISE(ABORT, 'where a comment came from is never changed'); END;
    ",
};

/// Where one comment or highlight of the file went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// The item's id in the file.
    pub item: String,
    /// `comment` or `highlight`.
    pub kind: String,
    /// `exact` (same words, same place), `moved` (same words elsewhere in the passage),
    /// `elsewhere` (the same words once in another passage), `unplaced`; for an item an earlier
    /// file of the same instructor placed: `updated` (new words kept as the instructor's edit) or
    /// `unchanged` (ADR-0072).
    pub how: String,
    /// The margin comment made for it (none when unplaced).
    pub comment_id: Option<String>,
    pub quote: String,
    pub text: String,
}

/// One imported feedback file, as the student sees it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportView {
    pub id: String,
    pub instructor_person: String,
    pub instructor_name: String,
    pub instructor_fingerprint: String,
    pub submission_fingerprint: String,
    pub submission_events: u64,
    /// Where the submission's fingerprint is in today's record (1-based), if it is.
    pub found_at: Option<u64>,
    pub events_at_import: u64,
    /// `same` (nothing recorded since the submission), `continued` (the record went on since),
    /// `not_found` (the submission's fingerprint is not in this record).
    pub record: String,
    pub title: String,
    pub made_at: i64,
    pub imported_at: i64,
    pub placement: Vec<Placed>,
    pub rubric: Option<Rubric>,
    pub total: Option<Total>,
    pub questions: Vec<file::FileQuestion>,
    /// Passages changed after the feedback was opened (fixes after feedback).
    pub changed_since: Vec<ChangedSince>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedSince {
    pub document_id: String,
    pub segment_id: String,
    pub changes: u32,
    pub last_at: i64,
    /// The passage's words now (empty when deleted).
    pub text: String,
}

fn record_word(found_at: Option<u64>, events: u64) -> &'static str {
    match found_at {
        Some(n) if n == events => "same",
        Some(_) => "continued",
        None => "not_found",
    }
}

fn changed_since(conn: &Connection, since: i64) -> rusqlite::Result<Vec<ChangedSince>> {
    let mut st = conn.prepare(
        "SELECT document_id, segment_id, COUNT(*), MAX(at) FROM segment_history
         WHERE at > ?1 GROUP BY document_id, segment_id ORDER BY MAX(at)",
    )?;
    let rows: Vec<(String, String, i64, i64)> = st
        .query_map([since], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut texts: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut out = Vec::new();
    for (doc, seg, n, at) in rows {
        if !texts.contains_key(&doc) {
            let map = doc
                .parse::<Id<kinds::Document>>()
                .ok()
                .and_then(|d| crate::documents::get(conn, d).ok().flatten())
                .map(|d| crate::documents::text_segments(&d.body).into_iter().collect())
                .unwrap_or_default();
            texts.insert(doc.clone(), map);
        }
        let text = texts
            .get(&doc)
            .and_then(|m| m.get(&seg))
            .cloned()
            .unwrap_or_default();
        out.push(ChangedSince {
            document_id: doc,
            segment_id: seg,
            changes: n as u32,
            last_at: at,
            text: text.chars().take(300).collect(),
        });
    }
    Ok(out)
}

/// Every feedback file opened into this project, oldest first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ImportView>> {
    let mut st = conn.prepare(
        "SELECT id, instructor_person, instructor_name, instructor_fingerprint, submission_fingerprint,
                submission_events, found_at, events_at_import, made_at, imported_at, content, placement
         FROM feedback_imports ORDER BY imported_at, id",
    )?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        String,
        String,
        String,
        String,
        i64,
        Option<i64>,
        i64,
        i64,
        i64,
        String,
        String,
    )> = st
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
                r.get(8)?,
                r.get(9)?,
                r.get(10)?,
                r.get(11)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, person, name, fp, sub_fp, sub_events, found, events, made, imported, content, placement) in rows
    {
        let c: Option<Content> = serde_json::from_str(&content).ok();
        let found_at = found.map(|n| n as u64);
        out.push(ImportView {
            id,
            instructor_person: person,
            instructor_name: name,
            instructor_fingerprint: fp,
            submission_fingerprint: sub_fp,
            submission_events: sub_events as u64,
            found_at,
            events_at_import: events as u64,
            record: record_word(found_at, events as u64).into(),
            title: c.as_ref().map(|c| c.title.clone()).unwrap_or_default(),
            made_at: made,
            imported_at: imported,
            placement: serde_json::from_str(&placement).unwrap_or_default(),
            total: c.as_ref().and_then(|c| c.rubric.as_ref().map(Rubric::total)),
            rubric: c.as_ref().and_then(|c| c.rubric.clone()),
            questions: c.map(|c| c.questions).unwrap_or_default(),
            changed_since: changed_since(conn, imported)?,
        });
    }
    Ok(out)
}

/// Instructors whose feedback is in this project: person id → name (for naming their comments).
pub fn instructor_names(conn: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let has: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'feedback_imports'",
        [],
        |r| r.get(0),
    )?;
    if has == 0 {
        return Ok(HashMap::new());
    }
    let mut st =
        conn.prepare("SELECT instructor_person, instructor_name FROM feedback_imports ORDER BY imported_at")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    rows.collect()
}

fn chars(s: &str, start: usize, end: usize) -> String {
    s.chars().skip(start).take(end.saturating_sub(start)).collect()
}

/// Char offsets of every occurrence of `needle` in `hay`.
fn occurrences(hay: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    hay.match_indices(needle)
        .map(|(b, _)| hay[..b].chars().count())
        .collect()
}

/// Where words anchored at (segment, start, end, quote) in the submission are in the paper now.
/// Returns (how, segment, start, end) or none.
pub fn relocate(
    order: &[(String, String)],
    segment: &str,
    start: u32,
    end: u32,
    quote: &str,
) -> Option<(&'static str, String, u32, u32)> {
    let len = quote.chars().count() as u32;
    if len == 0 {
        return None;
    }
    if let Some((_, text)) = order.iter().find(|(s, _)| s == segment) {
        if chars(text, start as usize, end as usize) == quote {
            return Some(("exact", segment.to_string(), start, end));
        }
        let near = occurrences(text, quote)
            .into_iter()
            .min_by_key(|c| c.abs_diff(start as usize));
        if let Some(at) = near {
            return Some(("moved", segment.to_string(), at as u32, at as u32 + len));
        }
    }
    // The same words once anywhere else in the paper (never a guess between two places).
    let mut found: Vec<(String, usize)> = Vec::new();
    for (s, text) in order {
        for at in occurrences(text, quote) {
            found.push((s.clone(), at));
        }
        if found.len() > 1 {
            return None;
        }
    }
    found
        .pop()
        .map(|(s, at)| ("elsewhere", s, at as u32, at as u32 + len))
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(ErrorCode::ValidationPayload, why)
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "feedback import failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not add the feedback. Nothing was changed.",
    )
}

/// A paper as it is now: its revision and its passages in order (none: not in this project).
type Paper = Option<(u64, Vec<(String, String)>)>;

/// One comment or highlight of the file, to place.
struct Item {
    id: String,
    kind: &'static str,
    doc: String,
    seg: String,
    start: u32,
    end: u32,
    quote: String,
    text: String,
    tone: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImportPayload {
    file_sha256: String,
    signed: Signed,
}

pub fn handle(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ImportPayload = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "That request was not understood. Nothing was changed."))?;
    let content = file::verify(&p.signed).map_err(|e| invalid(ctx, &e.summary()))?;
    let project = ctx
        .project_id()
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundProject, "Open a project first."))?;
    if content.project_id != project.to_string() {
        return Err(invalid(
            ctx,
            "This feedback is for another project, not this one. Open the project it was written for. Nothing was changed.",
        ));
    }
    if content.instructor.person_id.parse::<Id<kinds::Person>>().is_err() {
        return Err(invalid(
            ctx,
            "This feedback file does not name its instructor properly. Nothing was changed.",
        ));
    }
    let tx = ctx.tx();
    let seen: Option<String> = tx
        .query_row(
            "SELECT id FROM feedback_imports WHERE file_sha256 = ?1",
            [&p.file_sha256],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    if seen.is_some() {
        return Err(invalid(
            ctx,
            "This feedback file is already in this project. Nothing was changed.",
        ));
    }
    let earlier_key: Option<String> = tx
        .query_row(
            "SELECT instructor_key FROM feedback_imports WHERE instructor_person = ?1 ORDER BY imported_at DESC LIMIT 1",
            [&content.instructor.person_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    if earlier_key.is_some_and(|k| k != content.instructor.public_key) {
        return Err(invalid(
            ctx,
            "This file is signed with a different key from the earlier feedback by the same instructor. Ask your instructor to confirm their key fingerprint. Nothing was changed.",
        ));
    }
    // An instructor already in this project's group (ADR-0069, added with their key card) is the
    // same person when the keys match; a member named by the file with another key is refused.
    let member: Option<(String, String, String)> = tx
        .query_row(
            "SELECT person_id, public_key, role FROM members WHERE person_id = ?1
             UNION ALL SELECT person_id, public_key, role FROM members WHERE public_key = ?2 AND role = 'instructor'
             LIMIT 1",
            params![content.instructor.person_id, content.instructor.public_key],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    if let Some((_, key, _)) = &member {
        if key != &content.instructor.public_key {
            return Err(invalid(
                ctx,
                "This file is signed with a different key from the one this project's group records for that person. Ask your instructor to confirm their key fingerprint. Nothing was changed.",
            ));
        }
    }
    let writer = member
        .as_ref()
        .map(|(p, _, _)| p.clone())
        .unwrap_or_else(|| content.instructor.person_id.clone());
    let in_group = member.as_ref().map(|(_, _, role)| role.clone());
    let anchor = crate::audit::find_anchor(tx, &content.fingerprint).map_err(|e| storage(ctx, e))?;
    let record = record_word(anchor.found_at, anchor.events);
    let instructor_fp = crate::people::fingerprint(&content.instructor.public_key);
    let import_id = Id::<kinds::FeedbackImport>::new().to_string();
    let now = csm::now_ms();

    // Items an earlier file of this instructor placed: item → its margin comment (latest).
    let mut earlier: HashMap<String, String> = HashMap::new();
    {
        let mut st = ctx
            .tx()
            .prepare("SELECT placement FROM feedback_imports WHERE instructor_person = ?1 ORDER BY imported_at, id")
            .map_err(|e| storage(ctx, e))?;
        let rows: Vec<String> = st
            .query_map([&writer], |r| r.get(0))
            .and_then(|r| r.collect())
            .map_err(|e| storage(ctx, e))?;
        for json_text in rows {
            for p in serde_json::from_str::<Vec<Placed>>(&json_text).unwrap_or_default() {
                if let Some(c) = p.comment_id {
                    earlier.insert(p.item, c);
                }
            }
        }
    }
    let mut updated = 0usize;
    // Place each comment and highlight on the paper as it is now.
    let mut docs: HashMap<String, Paper> = HashMap::new();
    let mut placement = Vec::new();
    let items: Vec<Item> = content
        .comments
        .iter()
        .map(|c| Item {
            id: c.id.clone(),
            kind: "comment",
            doc: c.document_id.clone(),
            seg: c.segment_id.clone(),
            start: c.start,
            end: c.end,
            quote: c.quote.clone(),
            text: c.text.clone(),
            tone: c.kind.clone(),
        })
        .chain(content.highlights.iter().map(|h| Item {
            id: h.id.clone(),
            kind: "highlight",
            doc: h.document_id.clone(),
            seg: h.segment_id.clone(),
            start: h.start,
            end: h.end,
            quote: h.quote.clone(),
            text: if h.note.trim().is_empty() {
                h.meaning.label.clone()
            } else {
                format!("{} — {}", h.meaning.label, h.note.trim())
            },
            tone: Some(h.meaning.tone.clone()),
        }))
        .collect();
    if items.len() > super::MAX_ITEMS * 2 {
        return Err(invalid(
            ctx,
            "This feedback file has too many comments to open. Nothing was changed.",
        ));
    }
    for Item {
        id: item,
        kind,
        doc,
        seg,
        start,
        end,
        quote,
        text,
        tone: ckind,
    } in items
    {
        let text: String = text.trim().chars().take(super::MAX_TEXT).collect();
        let ckind = ckind.filter(|k| super::KINDS.contains(&k.as_str()));
        // Placed before by this instructor: the new words, if any, become their edit of it.
        let before = earlier
            .get(&item)
            .and_then(|cid| crate::comments::get(ctx.tx(), cid).ok().flatten())
            .filter(|c| c.withdrawn_at.is_none() && c.source == "instructor_feedback");
        if let Some(c) = before {
            let quote: String = quote.chars().take(2_000).collect();
            if text.is_empty() || text == c.text {
                placement.push(Placed {
                    item,
                    kind: kind.into(),
                    how: "unchanged".into(),
                    comment_id: Some(c.id),
                    quote,
                    text: c.text,
                });
                continue;
            }
            let next = c.edits.iter().map(|e| e.seq).max().unwrap_or(0) + 1;
            ctx.tx()
                .execute(
                    "INSERT INTO paper_comment_edits (comment_id, seq, text, at, person_id) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![c.id, next, text, now, writer],
                )
                .map_err(|e| storage(ctx, e))?;
            ctx.tx()
                .execute(
                    "UPDATE paper_comments SET revision = revision + 1, updated_at = ?1 WHERE id = ?2",
                    params![now, c.id],
                )
                .map_err(|e| storage(ctx, e))?;
            updated += 1;
            placement.push(Placed {
                item,
                kind: kind.into(),
                how: "updated".into(),
                comment_id: Some(c.id),
                quote,
                text,
            });
            continue;
        }
        if !docs.contains_key(&doc) {
            let got = doc
                .parse::<Id<kinds::Document>>()
                .ok()
                .and_then(|d| crate::documents::get(ctx.tx(), d).ok().flatten())
                .map(|d| (d.summary.revision.0, crate::documents::text_segments(&d.body)));
            docs.insert(doc.clone(), got);
        }
        let place = docs
            .get(&doc)
            .and_then(|d| d.as_ref())
            .and_then(|(rev, order)| relocate(order, &seg, start, end, &quote).map(|p| (*rev, p)));
        let quote: String = quote.chars().take(2_000).collect();
        match place {
            Some((rev, (how, seg_now, s, e))) if !text.is_empty() => {
                let cid = Id::<kinds::Comment>::new().to_string();
                ctx.tx()
                    .execute(
                        "INSERT INTO paper_comments (id, document_id, segment_id, char_start, char_end, quote,
                            anchored_revision, text, author, ai_session_id, status, revision, created_at, updated_at,
                            person_id, kind, source, mentions, feedback_import)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'student', NULL, 'open', 1, ?9, ?9, ?10, ?11,
                            'instructor_feedback', '[]', ?12)",
                        params![cid, doc, seg_now, s, e, quote, rev as i64, text, now, writer, ckind, import_id],
                    )
                    .map_err(|e| storage(ctx, e))?;
                placement.push(Placed {
                    item,
                    kind: kind.into(),
                    how: how.into(),
                    comment_id: Some(cid),
                    quote,
                    text,
                });
            }
            _ => placement.push(Placed {
                item,
                kind: kind.into(),
                how: "unplaced".into(),
                comment_id: None,
                quote,
                text,
            }),
        }
    }
    let placed = placement
        .iter()
        .filter(|p| p.comment_id.is_some() && p.how != "unchanged" && p.how != "updated")
        .count();
    let unplaced = placement.iter().filter(|p| p.comment_id.is_none()).count();
    let placement_json =
        serde_json::to_string(&placement).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "INSERT INTO feedback_imports (id, file_sha256, instructor_person, instructor_name, instructor_key,
                instructor_fingerprint, submission_fingerprint, submission_events, found_at, events_at_import,
                made_at, imported_at, content, signature, placement)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                import_id,
                p.file_sha256,
                writer,
                content.instructor.name.chars().take(60).collect::<String>(),
                content.instructor.public_key,
                instructor_fp,
                content.fingerprint,
                content.events as i64,
                anchor.found_at.map(|n| n as i64),
                anchor.events as i64,
                content.made_at,
                now,
                p.signed.content,
                p.signed.signature,
                placement_json,
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "feedback.imported",
        Some(import_id.clone()),
        Some(Revision(1)),
        json!({
            "file_sha256": p.file_sha256,
            "instructor_person": writer,
            "instructor_in_group": in_group,
            "instructor_name": content.instructor.name,
            "instructor_fingerprint": instructor_fp,
            "submission_fingerprint": content.fingerprint,
            "submission_events": content.events,
            "record": record,
            "found_at": anchor.found_at,
            "events_at_import": anchor.events,
            "comments": content.comments.len(),
            "highlights": content.highlights.len(),
            "questions": content.questions.len(),
            "rubric": content.rubric.is_some(),
            "placed": placed,
            "unplaced": unplaced,
            "updated": updated,
        }),
    );
    let view = list(ctx.tx())
        .map_err(|e| storage(ctx, e))?
        .into_iter()
        .find(|v| v.id == import_id)
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "import vanished"))?;
    serde_json::to_value(view).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Vec<(String, String)> {
        vec![
            ("seg_a".into(), "Renewable energy matters a great deal.".into()),
            ("seg_b".into(), "Solar power is cheap. Wind is too.".into()),
        ]
    }

    #[test]
    fn words_are_placed_exactly_moved_elsewhere_or_not_at_all() {
        let o = order();
        assert_eq!(
            relocate(&o, "seg_a", 0, 9, "Renewable"),
            Some(("exact", "seg_a".into(), 0, 9))
        );
        assert_eq!(
            relocate(&o, "seg_a", 3, 12, "Renewable"),
            Some(("moved", "seg_a".into(), 0, 9))
        );
        assert_eq!(
            relocate(&o, "seg_gone", 0, 11, "Solar power"),
            Some(("elsewhere", "seg_b".into(), 0, 11))
        );
        // Two places: never a guess.
        assert_eq!(relocate(&o, "seg_gone", 0, 2, "is"), None);
        assert_eq!(relocate(&o, "seg_a", 0, 5, "Nuclear"), None);
        assert_eq!(relocate(&o, "seg_a", 0, 0, ""), None);
    }
}

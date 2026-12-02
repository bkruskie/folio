//! `annotations` domain module: highlights and notes in a source, and which PDF pages were read
//! by OCR.
//!
//! * **Highlights** mark a passage by its exact place (characters, lines and page in the stored
//!   text), cut by the core exactly as evidence is, so a highlight always points at the original.
//!   A highlight is **not** evidence. The student can turn one into evidence in one step
//!   (`highlight.make_evidence`), which saves the same place through the evidence pipeline and
//!   links the two.
//! * **Notes** belong to a highlight, a page, or the whole source.
//! * **Nothing is deleted.** Removing a highlight or a note hides it (`removed_at`) and records
//!   that it happened; triggers refuse deletion and changes to a highlight's place and words.
//! * **The process record** gets kind and ids only: the highlight event carries where (asset,
//!   page, characters) and the colour, never the source's words. Notes are the student's own
//!   words and are recorded as written.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, AddHighlight, AddSourceNote, EditSourceNote, ErrorCode, ErrorEnvelope, HighlightColour,
    HighlightToEvidence, HighlightView, Id, NoteEarlier, RecolourHighlight, RemoveAnnotation, Revision,
    SourceAnnotations, SourceNoteView, TextLocator,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const HIGHLIGHT_ADD: &str = "highlight.add";
pub const HIGHLIGHT_RECOLOUR: &str = "highlight.recolour";
pub const HIGHLIGHT_REMOVE: &str = "highlight.remove";
pub const HIGHLIGHT_TO_EVIDENCE: &str = "highlight.make_evidence";
pub const NOTE_ADD: &str = "source_note.add";
pub const NOTE_REMOVE: &str = "source_note.remove";
pub const NOTE_EDIT: &str = "source_note.edit";

/// Longest highlight, in characters (the same limit as evidence).
const MAX_HIGHLIGHT: usize = 20_000;
/// Longest note, in characters.
pub const MAX_NOTE: usize = 4_000;

/// Project-database migration: highlights, source notes, and the pages of a PDF read by OCR.
pub const SOURCE_VIEWER_V1: Migration = Migration {
    version: 16,
    name: "source_viewer",
    sql: "
        -- Pages of a PDF whose words came from OCR (JSON array of page numbers).
        ALTER TABLE asset_visual ADD COLUMN ocr_pages TEXT;

        CREATE TABLE highlights (
            id          TEXT PRIMARY KEY,
            asset_id    TEXT NOT NULL REFERENCES assets (id),
            page        INTEGER CHECK (page IS NULL OR page > 0),
            line_start  INTEGER NOT NULL,
            line_end    INTEGER NOT NULL,
            char_start  INTEGER NOT NULL CHECK (char_start >= 0),
            char_end    INTEGER NOT NULL CHECK (char_end > char_start),
            text        TEXT NOT NULL,
            colour      TEXT NOT NULL CHECK (colour IN ('gold', 'sage', 'sky', 'rose')),
            evidence_id TEXT REFERENCES evidence (id),
            removed_at  INTEGER,
            revision    INTEGER NOT NULL CHECK (revision > 0),
            created_at  INTEGER NOT NULL,
            updated_at  INTEGER NOT NULL
        );
        CREATE INDEX highlights_asset ON highlights (asset_id, char_start);
        CREATE TRIGGER highlights_place_fixed
            BEFORE UPDATE OF id, asset_id, page, line_start, line_end, char_start, char_end, text ON highlights
            BEGIN SELECT RAISE(ABORT, 'a highlight''s place and words never change'); END;
        CREATE TRIGGER highlights_never_deleted BEFORE DELETE ON highlights
            BEGIN SELECT RAISE(ABORT, 'highlights are kept; remove hides them'); END;
        CREATE TRIGGER highlights_removed_stays BEFORE UPDATE OF removed_at ON highlights
            WHEN OLD.removed_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a removed highlight stays removed'); END;
        CREATE TRIGGER highlights_evidence_once BEFORE UPDATE OF evidence_id ON highlights
            WHEN OLD.evidence_id IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a highlight becomes evidence once'); END;

        CREATE TABLE source_notes (
            id           TEXT PRIMARY KEY,
            asset_id     TEXT NOT NULL REFERENCES assets (id),
            highlight_id TEXT REFERENCES highlights (id),
            page         INTEGER CHECK (page IS NULL OR page > 0),
            text         TEXT NOT NULL CHECK (length(text) > 0),
            removed_at   INTEGER,
            revision     INTEGER NOT NULL CHECK (revision > 0),
            created_at   INTEGER NOT NULL,
            updated_at   INTEGER NOT NULL
        );
        CREATE INDEX source_notes_asset ON source_notes (asset_id);
        CREATE TRIGGER source_notes_fixed
            BEFORE UPDATE OF id, asset_id, highlight_id, page, text ON source_notes
            BEGIN SELECT RAISE(ABORT, 'a note is kept as written'); END;
        CREATE TRIGGER source_notes_never_deleted BEFORE DELETE ON source_notes
            BEGIN SELECT RAISE(ABORT, 'notes are kept; remove hides them'); END;
        CREATE TRIGGER source_notes_removed_stays BEFORE UPDATE OF removed_at ON source_notes
            WHEN OLD.removed_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a removed note stays removed'); END;
    ",
};

/// Project-database migration: a note's wording may change, rarely, and every earlier wording
/// is kept (`source_note_versions`, never changed or deleted). The database refuses a new
/// wording unless the one it replaces is already the latest kept version.
pub const NOTE_HISTORY_V1: Migration = Migration {
    version: 24,
    name: "source_note_history",
    sql: "
        CREATE TABLE source_note_versions (
            note_id     TEXT NOT NULL REFERENCES source_notes (id),
            seq         INTEGER NOT NULL CHECK (seq > 0),
            text        TEXT NOT NULL,
            replaced_at INTEGER NOT NULL,
            PRIMARY KEY (note_id, seq)
        );
        CREATE TRIGGER source_note_versions_fixed BEFORE UPDATE ON source_note_versions
            BEGIN SELECT RAISE(ABORT, 'an earlier wording is kept as it was'); END;
        CREATE TRIGGER source_note_versions_kept BEFORE DELETE ON source_note_versions
            BEGIN SELECT RAISE(ABORT, 'an earlier wording is never deleted'); END;
        DROP TRIGGER source_notes_fixed;
        CREATE TRIGGER source_notes_fixed
            BEFORE UPDATE OF id, asset_id, highlight_id, page ON source_notes
            BEGIN SELECT RAISE(ABORT, 'a note stays where it was written'); END;
        CREATE TRIGGER source_notes_removed_text BEFORE UPDATE OF text ON source_notes
            WHEN OLD.removed_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a removed note is kept as it was'); END;
        CREATE TRIGGER source_notes_text_kept BEFORE UPDATE OF text ON source_notes
            WHEN NEW.text <> OLD.text AND NOT EXISTS (
                SELECT 1 FROM source_note_versions v WHERE v.note_id = OLD.id AND v.text = OLD.text
                  AND v.seq = (SELECT MAX(seq) FROM source_note_versions WHERE note_id = OLD.id))
            BEGIN SELECT RAISE(ABORT, 'a note''s earlier wording is kept before it changes'); END;
    ",
};

/// Only the student marks and notes their sources.
pub fn grant(policy: &mut Policy) {
    for c in [
        HIGHLIGHT_ADD,
        HIGHLIGHT_RECOLOUR,
        HIGHLIGHT_REMOVE,
        HIGHLIGHT_TO_EVIDENCE,
        NOTE_ADD,
        NOTE_REMOVE,
        NOTE_EDIT,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 7] = [
        (NOTE_EDIT, note_edit),
        (HIGHLIGHT_ADD, highlight_add),
        (HIGHLIGHT_RECOLOUR, highlight_recolour),
        (HIGHLIGHT_REMOVE, highlight_remove),
        (HIGHLIGHT_TO_EVIDENCE, highlight_to_evidence),
        (NOTE_ADD, note_add),
        (NOTE_REMOVE, note_remove),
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
// OCR pages (mixed PDFs)

/// Record which PDF pages were read by OCR (inside the caller's transaction, after
/// `vision::store_visual`). An empty list clears it.
pub fn store_ocr_pages(conn: &Connection, id: Id<kinds::SourceAsset>, pages: &[u32]) -> rusqlite::Result<()> {
    let value = (!pages.is_empty()).then(|| serde_json::to_string(pages).unwrap_or_default());
    conn.execute(
        "UPDATE asset_visual SET ocr_pages = ?1 WHERE asset_id = ?2",
        params![value, id.to_string()],
    )?;
    Ok(())
}

/// The PDF pages of this asset whose words came from OCR, in order.
pub fn ocr_pages(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Vec<u32>> {
    let v: Option<Option<String>> = conn
        .query_row(
            "SELECT ocr_pages FROM asset_visual WHERE asset_id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    Ok(v.flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default())
}

// ---------------------------------------------------------------------------------------------
// Reads

fn parse_id<K: csm::RecordKind>(s: String) -> rusqlite::Result<Id<K>> {
    s.parse()
        .map_err(|e: csm::IdError| rusqlite::Error::InvalidColumnName(e.to_string()))
}

const HIGHLIGHT_COLUMNS: &str =
    "id, asset_id, page, line_start, line_end, char_start, char_end, text, colour,
     evidence_id, removed_at, revision, created_at";

fn highlight_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<HighlightView> {
    let colour: String = r.get(8)?;
    let evidence: Option<String> = r.get(9)?;
    Ok(HighlightView {
        id: parse_id(r.get(0)?)?,
        asset_id: parse_id(r.get(1)?)?,
        page: r.get(2)?,
        line_start: r.get(3)?,
        line_end: r.get(4)?,
        char_start: r.get(5)?,
        char_end: r.get(6)?,
        text: r.get(7)?,
        colour: HighlightColour::parse(&colour)
            .ok_or_else(|| rusqlite::Error::InvalidColumnName(format!("colour {colour}")))?,
        evidence_id: evidence.map(parse_id).transpose()?,
        removed: r.get::<_, Option<i64>>(10)?.is_some(),
        revision: Revision(r.get::<_, i64>(11)? as u64),
        created_at: r.get(12)?,
    })
}

fn note_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SourceNoteView> {
    let highlight: Option<String> = r.get(2)?;
    Ok(SourceNoteView {
        id: parse_id(r.get(0)?)?,
        asset_id: parse_id(r.get(1)?)?,
        highlight_id: highlight.map(parse_id).transpose()?,
        page: r.get(3)?,
        text: r.get(4)?,
        removed: r.get::<_, Option<i64>>(5)?.is_some(),
        revision: Revision(r.get::<_, i64>(6)? as u64),
        created_at: r.get(7)?,
        earlier: Vec::new(),
    })
}

/// A note's earlier wordings, oldest first.
fn earlier(conn: &Connection, id: &str) -> rusqlite::Result<Vec<NoteEarlier>> {
    let mut st =
        conn.prepare("SELECT text, replaced_at FROM source_note_versions WHERE note_id = ?1 ORDER BY seq")?;
    let rows = st.query_map([id], |r| {
        Ok(NoteEarlier {
            text: r.get(0)?,
            replaced_at: r.get(1)?,
        })
    })?;
    rows.collect()
}

pub fn highlight(conn: &Connection, id: Id<kinds::Highlight>) -> rusqlite::Result<Option<HighlightView>> {
    conn.query_row(
        &format!("SELECT {HIGHLIGHT_COLUMNS} FROM highlights WHERE id = ?1"),
        [id.to_string()],
        highlight_row,
    )
    .optional()
}

pub fn note(conn: &Connection, id: Id<kinds::Note>) -> rusqlite::Result<Option<SourceNoteView>> {
    conn.query_row(
        "SELECT id, asset_id, highlight_id, page, text, removed_at, revision, created_at FROM source_notes WHERE id = ?1",
        [id.to_string()],
        note_row,
    )
    .optional()?
    .map(|mut n| {
        n.earlier = earlier(conn, &id.to_string())?;
        Ok(n)
    })
    .transpose()
}

/// Every highlight and note in one source, in reading order (removed ones included, marked).
pub fn annotations(conn: &Connection, asset: Id<kinds::SourceAsset>) -> rusqlite::Result<SourceAnnotations> {
    let aid = asset.to_string();
    let mut st = conn.prepare(&format!(
        "SELECT {HIGHLIGHT_COLUMNS} FROM highlights WHERE asset_id = ?1 ORDER BY char_start, created_at, id"
    ))?;
    let highlights = st
        .query_map([&aid], highlight_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut st = conn.prepare(
        "SELECT id, asset_id, highlight_id, page, text, removed_at, revision, created_at FROM source_notes
         WHERE asset_id = ?1 ORDER BY created_at, id",
    )?;
    let mut notes = st
        .query_map([&aid], note_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for n in &mut notes {
        n.earlier = earlier(conn, &n.id.to_string())?;
    }
    Ok(SourceAnnotations {
        asset_id: asset,
        highlights,
        notes,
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
    tracing::error!(error = %e, "annotation write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn not_found(ctx: &HandlerCtx<'_>, what: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::NotFoundRecord,
        &format!("That {what} is not in this project. Nothing was changed."),
    )
}

/// The record named by the command's target, and the revision the caller saw (if given).
fn target<K: csm::RecordKind>(ctx: &HandlerCtx<'_>) -> Result<(Id<K>, Option<Revision>), ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which highlight or note this is for."))?;
    let id = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That record is not of the right kind."))?;
    Ok((id, t.expected_revision))
}

fn stale(ctx: &HandlerCtx<'_>) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ConflictStaleRevision,
        "This changed since you opened it. Nothing was changed; reload to see the latest.",
    )
}

fn current_highlight(ctx: &HandlerCtx<'_>) -> Result<HighlightView, ErrorEnvelope> {
    let (id, seen) = target::<kinds::Highlight>(ctx)?;
    let h = highlight(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| not_found(ctx, "highlight"))?;
    if seen.is_some_and(|s| s != h.revision) {
        return Err(stale(ctx));
    }
    if h.removed {
        return Err(invalid(ctx, "That highlight was removed."));
    }
    Ok(h)
}

/// Cut a passage from the stored text by position, exactly as evidence is: it must sit inside
/// one passage (so on one page) and is located by page, lines and characters.
fn cut(
    ctx: &HandlerCtx<'_>,
    asset: Id<kinds::SourceAsset>,
    start: u32,
    end: u32,
) -> Result<(String, TextLocator), ErrorEnvelope> {
    let t = crate::assets::text(ctx.tx(), asset)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| not_found(ctx, "file"))?;
    if t.segments.is_empty() {
        return Err(invalid(
            ctx,
            "This file's text has not been read yet, so nothing can be highlighted.",
        ));
    }
    if end <= start {
        return Err(invalid(ctx, "Select some text first."));
    }
    let seg = t
        .segments
        .iter()
        .find(|s| s.locator.char_start <= start && end <= s.locator.char_end)
        .ok_or_else(|| invalid(ctx, "A highlight must sit within one passage of its source."))?;
    let chars: Vec<char> = t.text.chars().collect();
    if end as usize > chars.len() {
        return Err(invalid(ctx, "That passage is outside the file's text."));
    }
    let words: String = chars[start as usize..end as usize].iter().collect();
    if words.trim().is_empty() || words.chars().count() > MAX_HIGHLIGHT {
        return Err(invalid(
            ctx,
            "Select a passage of text (at most 20,000 characters).",
        ));
    }
    let before: String = chars[seg.locator.char_start as usize..start as usize]
        .iter()
        .collect();
    let line_start = seg.locator.line_start + before.matches('\n').count() as u32;
    let locator = TextLocator {
        line_start,
        line_end: line_start + words.matches('\n').count() as u32,
        char_start: start,
        char_end: end,
        page: seg.locator.page,
    };
    Ok((words, locator))
}

fn highlight_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: AddHighlight = decode(ctx, payload)?;
    let (words, l) = cut(ctx, p.asset_id, p.char_start, p.char_end)?;
    let id: Id<kinds::Highlight> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO highlights (id, asset_id, page, line_start, line_end, char_start, char_end, text, colour,
                 revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?10)",
            params![
                id.to_string(),
                p.asset_id.to_string(),
                l.page,
                l.line_start,
                l.line_end,
                l.char_start,
                l.char_end,
                words,
                p.colour.as_str(),
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    // The research activity counts highlights per source, unless recording is paused (the
    // highlight itself is the student's work and is kept either way).
    let paused = crate::provenance::current_pause(ctx.tx())
        .map_err(|e| storage(ctx, e))?
        .is_some();
    if !paused {
        ctx.tx()
            .execute(
                "INSERT INTO research_activity (at, type, asset_id, page, char_start, char_end)
                 VALUES (?1, 'passage_highlighted', ?2, ?3, ?4, ?5)",
                params![now, p.asset_id.to_string(), l.page, l.char_start, l.char_end],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    let v = highlight(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "highlight vanished"))?;
    // Where and which colour; never the source's words.
    ctx.emit(
        "research.highlight_added",
        Some(id.to_string()),
        Some(v.revision),
        json!({
            "asset_id": p.asset_id,
            "page": l.page,
            "char_start": l.char_start,
            "char_end": l.char_end,
            "colour": p.colour,
        }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn bump_highlight(
    ctx: &HandlerCtx<'_>,
    h: &HighlightView,
    set: &str,
    value: &dyn rusqlite::ToSql,
) -> Result<HighlightView, ErrorEnvelope> {
    let now = csm::now_ms();
    let n = ctx
        .tx()
        .execute(
            &format!(
                "UPDATE highlights SET {set} = ?1, revision = revision + 1, updated_at = ?2 WHERE id = ?3 AND revision = ?4"
            ),
            params![value, now, h.id.to_string(), h.revision.0 as i64],
        )
        .map_err(|e| storage(ctx, e))?;
    if n == 0 {
        return Err(stale(ctx));
    }
    highlight(ctx.tx(), h.id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "highlight vanished"))
}

fn highlight_recolour(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RecolourHighlight = decode(ctx, payload)?;
    let h = current_highlight(ctx)?;
    if h.colour == p.colour {
        return serde_json::to_value(&h).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"));
    }
    let v = bump_highlight(ctx, &h, "colour", &p.colour.as_str())?;
    ctx.emit(
        "research.highlight_recoloured",
        Some(v.id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id, "colour": p.colour }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn highlight_remove(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let _: RemoveAnnotation = decode(ctx, payload)?;
    let h = current_highlight(ctx)?;
    let v = bump_highlight(ctx, &h, "removed_at", &csm::now_ms())?;
    ctx.emit(
        "research.highlight_removed",
        Some(v.id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn highlight_to_evidence(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: HighlightToEvidence = decode(ctx, payload)?;
    let h = current_highlight(ctx)?;
    if h.evidence_id.is_some() {
        return Err(invalid(ctx, "This highlight is already saved as evidence."));
    }
    // The evidence pipeline cuts the same place again and records `evidence.captured`.
    let mut capture = json!({
        "asset_id": h.asset_id,
        "char_start": h.char_start,
        "char_end": h.char_end,
        "kind": p.kind,
    });
    if let Some(n) = &p.note {
        capture["note"] = json!(n);
    }
    let evidence = crate::research::evidence_capture(ctx, &capture)?;
    let evidence_id: Id<kinds::Evidence> = evidence["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "evidence without id"))?;
    let v = bump_highlight(ctx, &h, "evidence_id", &evidence_id.to_string())?;
    ctx.emit(
        "research.highlight_made_evidence",
        Some(v.id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id, "evidence_id": evidence_id, "kind": p.kind }),
    );
    Ok(json!({ "highlight": v, "evidence": evidence }))
}

fn clean_note(ctx: &HandlerCtx<'_>, text: &str) -> Result<String, ErrorEnvelope> {
    let t = text.trim();
    if t.is_empty() {
        return Err(invalid(ctx, "Write the note first."));
    }
    if t.chars().count() > MAX_NOTE {
        return Err(invalid(ctx, "That note is too long (at most 4,000 characters)."));
    }
    if t.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(invalid(ctx, "That note contains characters Folio cannot keep."));
    }
    Ok(t.to_string())
}

fn note_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: AddSourceNote = decode(ctx, payload)?;
    let text = clean_note(ctx, &p.text)?;
    let t = crate::assets::text(ctx.tx(), p.asset_id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| not_found(ctx, "file"))?;
    let page = match p.highlight_id {
        Some(hid) => {
            let h = highlight(ctx.tx(), hid)
                .map_err(|e| storage(ctx, e))?
                .ok_or_else(|| not_found(ctx, "highlight"))?;
            if h.asset_id != p.asset_id {
                return Err(invalid(ctx, "That highlight is in another source."));
            }
            if h.removed {
                return Err(invalid(ctx, "That highlight was removed."));
            }
            h.page
        }
        None => match p.page {
            None => None,
            Some(page) => {
                if !t.segments.iter().any(|s| s.locator.page == Some(page)) {
                    return Err(invalid(ctx, "That page has no text in this source."));
                }
                Some(page)
            }
        },
    };
    let id: Id<kinds::Note> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO source_notes (id, asset_id, highlight_id, page, text, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)",
            params![
                id.to_string(),
                p.asset_id.to_string(),
                p.highlight_id.map(|h| h.to_string()),
                page,
                text,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let v = note(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "note vanished"))?;
    // The student's own words, recorded as written; no words of the source.
    ctx.emit(
        "research.note_added",
        Some(id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id, "highlight_id": v.highlight_id, "page": v.page, "text": v.text }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

/// `source_note.edit` (target: the note and the revision seen): new wording; the earlier one is
/// kept in the note's history first (the database refuses the change otherwise).
fn note_edit(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: EditSourceNote = decode(ctx, payload)?;
    let text = clean_note(ctx, &p.text)?;
    let (id, seen) = target::<kinds::Note>(ctx)?;
    let n = note(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| not_found(ctx, "note"))?;
    if seen.is_none_or(|s| s != n.revision) {
        return Err(stale(ctx));
    }
    if n.removed {
        return Err(invalid(ctx, "That note was removed; it is kept as it was."));
    }
    if n.text == text {
        return Err(invalid(ctx, "The note already says that."));
    }
    let now = csm::now_ms();
    let next: i64 = ctx
        .tx()
        .query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM source_note_versions WHERE note_id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.tx()
        .execute(
            "INSERT INTO source_note_versions (note_id, seq, text, replaced_at) VALUES (?1, ?2, ?3, ?4)",
            params![id.to_string(), next, n.text, now],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.tx()
        .execute(
            "UPDATE source_notes SET text = ?1, revision = revision + 1, updated_at = ?2 WHERE id = ?3 AND revision = ?4",
            params![text, now, id.to_string(), n.revision.0 as i64],
        )
        .map_err(|e| storage(ctx, e))?;
    let v = note(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "note vanished"))?;
    // The student's own words, before and after.
    ctx.emit(
        "research.note_edited",
        Some(id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id, "text": v.text, "earlier": n.text }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn note_remove(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let _: RemoveAnnotation = decode(ctx, payload)?;
    let (id, seen) = target::<kinds::Note>(ctx)?;
    let n = note(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| not_found(ctx, "note"))?;
    if seen.is_some_and(|s| s != n.revision) {
        return Err(stale(ctx));
    }
    if n.removed {
        return Err(invalid(ctx, "That note was removed."));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE source_notes SET removed_at = ?1, revision = revision + 1, updated_at = ?1 WHERE id = ?2",
            params![now, id.to_string()],
        )
        .map_err(|e| storage(ctx, e))?;
    let v = note(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "note vanished"))?;
    ctx.emit(
        "research.note_removed",
        Some(id.to_string()),
        Some(v.revision),
        json!({ "asset_id": v.asset_id }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

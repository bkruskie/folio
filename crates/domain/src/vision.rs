//! `vision` domain module (Glass Screen): pictures as sources and figures as evidence.
//!
//! The only writer of `asset_visual`, `pdf_figures`, `figures` and `figure_readings`.
//!
//! A figure keeps three layers apart (see `csm::vision`):
//! * **visible** — OCR text of the region, recorded by Folio itself (`figure.visible`, System);
//! * **model reads** — a vision model's reading, recorded only for the assistant inside a session
//!   (`figure.read`), append-only, and never used as fact;
//! * **your description** — declared by the student (`figure.describe`).
//!
//! A figure backs a statistic only through `figure.confirm_number`: the student confirms a number
//! that is visibly present in the OCR text. A number found only in a model's reading is refused.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, AssetVisual, CaptureFigure, ConfirmNumber, DescribeFigure, ErrorCode, ErrorEnvelope,
    EvidenceAuthor, FigureArea, FigureView, Id, ImageFacts, ModelReading, ReadFigure, Revision, TextOrigin,
    VisibleText,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const CAPTURE: &str = "figure.capture";
pub const VISIBLE: &str = "figure.visible";
pub const DESCRIBE: &str = "figure.describe";
pub const READ: &str = "figure.read";
pub const CONFIRM_NUMBER: &str = "figure.confirm_number";
/// Pair a registered model with its vision projector (trusted code only: the path comes from the
/// native file dialog, never the window).
pub const PROJECTOR_SET: &str = "model.projector.set";
pub const PROJECTOR_CLEAR: &str = "model.projector.clear";

/// Largest picture accepted for import (64 MiB); pictures are decoded only in the extractor child.
pub const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_TEXT: usize = 20_000;
const MAX_DESCRIPTION: usize = 4_000;
const MAX_MODEL: usize = 200;
const MAX_NUMBER: usize = 40;

/// What the refusal says when a number is not visibly in the figure.
pub const NOT_VISIBLE: &str = "A model's reading cannot become a statistic: that number is not in the text Folio read from the figure. Check the figure and type a number that is visibly there.";

/// Project-database migration: pictures, PDF figure regions, figures and model readings.
///
/// `assets` is rebuilt to admit picture types and to record where its text came from
/// (`text_origin`: a text layer, OCR, or none). Migrations run with foreign keys off, so the
/// rebuild keeps every reference to `assets (id)` intact.
pub const VISION_V1: Migration = Migration {
    version: 15,
    name: "vision_figures",
    sql: "
        CREATE TABLE assets_v2 (
            id               TEXT PRIMARY KEY,
            name             TEXT NOT NULL,
            media_type       TEXT NOT NULL CHECK (media_type IN ('text/plain', 'text/markdown', 'application/json', 'application/pdf', 'image/png', 'image/jpeg', 'image/webp')),
            size             INTEGER NOT NULL CHECK (size >= 0),
            sha256           TEXT NOT NULL UNIQUE,
            retention        TEXT NOT NULL CHECK (retention IN ('kept', 'missing')),
            extraction       TEXT NOT NULL CHECK (extraction IN ('pending', 'running', 'extracted', 'failed', 'unsupported')),
            extraction_error TEXT,
            text             TEXT,
            revision         INTEGER NOT NULL CHECK (revision > 0),
            created_at       INTEGER NOT NULL,
            updated_at       INTEGER NOT NULL,
            text_origin      TEXT NOT NULL DEFAULT 'text_layer' CHECK (text_origin IN ('text_layer', 'ocr', 'none'))
        );
        INSERT INTO assets_v2 (id, name, media_type, size, sha256, retention, extraction, extraction_error, text,
                               revision, created_at, updated_at)
            SELECT id, name, media_type, size, sha256, retention, extraction, extraction_error, text,
                   revision, created_at, updated_at FROM assets;
        DROP TABLE assets;
        ALTER TABLE assets_v2 RENAME TO assets;

        -- Facts read from the pixels by the extractor child (observed).
        CREATE TABLE asset_visual (
            asset_id  TEXT PRIMARY KEY REFERENCES assets (id),
            format    TEXT,
            width     INTEGER CHECK (width IS NULL OR width > 0),
            height    INTEGER CHECK (height IS NULL OR height > 0),
            thumbnail BLOB,
            pages     INTEGER CHECK (pages IS NULL OR pages > 0)
        );
        -- Pictures PDFium found on PDF pages (observed).
        CREATE TABLE pdf_figures (
            asset_id TEXT NOT NULL REFERENCES assets (id),
            seq      INTEGER NOT NULL,
            page     INTEGER NOT NULL CHECK (page > 0),
            x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL,
            PRIMARY KEY (asset_id, seq)
        );

        CREATE TABLE figures (
            evidence_id      TEXT PRIMARY KEY REFERENCES evidence (id),
            asset_id         TEXT NOT NULL REFERENCES assets (id),
            page             INTEGER CHECK (page IS NULL OR page > 0),
            x REAL NOT NULL, y REAL NOT NULL, w REAL NOT NULL, h REAL NOT NULL,
            visible_text     TEXT,
            visible_note     TEXT,
            your_description TEXT,
            confirmed_number TEXT,
            revision         INTEGER NOT NULL CHECK (revision > 0),
            created_at       INTEGER NOT NULL,
            updated_at       INTEGER NOT NULL,
            -- A confirmed number is always visibly present in the OCR text.
            CHECK (confirmed_number IS NULL OR (visible_text IS NOT NULL AND instr(visible_text, confirmed_number) > 0))
        );
        CREATE INDEX figures_asset ON figures (asset_id);
        CREATE TRIGGER figures_area_fixed BEFORE UPDATE OF evidence_id, asset_id, page, x, y, w, h ON figures
            BEGIN SELECT RAISE(ABORT, 'a figure''s place never changes'); END;
        CREATE TRIGGER figures_never_deleted BEFORE DELETE ON figures
            BEGIN SELECT RAISE(ABORT, 'figures are never deleted'); END;

        -- Model readings: suggestions, kept as a history, never edited.
        CREATE TABLE figure_readings (
            seq         INTEGER PRIMARY KEY AUTOINCREMENT,
            evidence_id TEXT NOT NULL REFERENCES figures (evidence_id),
            text        TEXT NOT NULL,
            model       TEXT NOT NULL,
            session_id  TEXT NOT NULL,
            at          INTEGER NOT NULL
        );
        CREATE INDEX figure_readings_figure ON figure_readings (evidence_id, seq);
        CREATE TRIGGER figure_readings_fixed BEFORE UPDATE ON figure_readings
            BEGIN SELECT RAISE(ABORT, 'model readings are never edited'); END;
        CREATE TRIGGER figure_readings_kept BEFORE DELETE ON figure_readings
            BEGIN SELECT RAISE(ABORT, 'model readings are never deleted'); END;
    ",
};

/// App-database migration: vision projectors paired with registered models.
pub const PROJECTORS_V1: Migration = Migration {
    version: 11,
    name: "vision projectors",
    sql: "
        CREATE TABLE model_projectors (
            model_id       TEXT PRIMARY KEY,
            path           TEXT NOT NULL,
            file_size      INTEGER NOT NULL CHECK (file_size > 0),
            file_mtime_ms  INTEGER NOT NULL,
            projector_type TEXT,
            revision       INTEGER NOT NULL CHECK (revision > 0),
            set_at         INTEGER NOT NULL
        );
    ",
};

/// `model.projector.set` payload: read from the projector file's header by trusted code.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetProjector {
    #[serde(rename = "model_id")]
    pub model: Id<kinds::ModelProfile>,
    pub path: String,
    pub file_size: u64,
    pub file_mtime_ms: i64,
    pub projector_type: Option<String>,
}

/// A model's projector as recorded.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Projector {
    pub model_id: Id<kinds::ModelProfile>,
    pub path: String,
    pub file_size: u64,
    pub file_mtime_ms: i64,
    pub projector_type: Option<String>,
}

pub fn projector(conn: &Connection, model: Id<kinds::ModelProfile>) -> rusqlite::Result<Option<Projector>> {
    conn.query_row(
        "SELECT p.path, p.file_size, p.file_mtime_ms, p.projector_type FROM model_projectors p
         JOIN models m ON m.id = p.model_id WHERE p.model_id = ?1",
        [model.to_string()],
        |r| {
            Ok(Projector {
                model_id: model,
                path: r.get(0)?,
                file_size: r.get(1)?,
                file_mtime_ms: r.get(2)?,
                projector_type: r.get(3)?,
            })
        },
    )
    .optional()
}

/// Every registered model that has a projector.
pub fn projectors(conn: &Connection) -> rusqlite::Result<Vec<Projector>> {
    let mut st = conn.prepare(
        "SELECT p.model_id, p.path, p.file_size, p.file_mtime_ms, p.projector_type FROM model_projectors p
         JOIN models m ON m.id = p.model_id ORDER BY p.set_at",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, u64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, path, file_size, file_mtime_ms, projector_type) = row?;
        if let Ok(model_id) = id.parse() {
            out.push(Projector {
                model_id,
                path,
                file_size,
                file_mtime_ms,
                projector_type,
            });
        }
    }
    Ok(out)
}

fn projector_set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetProjector = decode(ctx, payload, "The projector")?;
    if p.file_size == 0 || p.path.trim().is_empty() || p.path.chars().count() > 4096 {
        return Err(invalid(ctx, "That projector file cannot be used."));
    }
    let known: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM models WHERE id = ?1)",
            [p.model.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if !known {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That model is not registered. Nothing was changed.",
        ));
    }
    let ty = p
        .projector_type
        .as_deref()
        .map(|t| t.chars().take(64).collect::<String>());
    ctx.tx()
        .execute(
            "INSERT INTO model_projectors (model_id, path, file_size, file_mtime_ms, projector_type, revision, set_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)
             ON CONFLICT (model_id) DO UPDATE SET path = excluded.path, file_size = excluded.file_size,
                 file_mtime_ms = excluded.file_mtime_ms, projector_type = excluded.projector_type,
                 revision = revision + 1, set_at = excluded.set_at",
            params![p.model.to_string(), p.path, p.file_size, p.file_mtime_ms, ty, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "model_id": p.model, "path": p.path, "projector_type": ty });
    ctx.emit(
        "model.projector_set",
        Some(p.model.to_string()),
        None,
        body.clone(),
    );
    Ok(body)
}

fn projector_clear(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which model this is for."))?;
    let model: Id<kinds::ModelProfile> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a model."))?;
    let n = ctx
        .tx()
        .execute(
            "DELETE FROM model_projectors WHERE model_id = ?1",
            [model.to_string()],
        )
        .map_err(|e| storage(ctx, e))?;
    let body = json!({ "model_id": model, "removed": n > 0 });
    ctx.emit(
        "model.projector_cleared",
        Some(model.to_string()),
        None,
        body.clone(),
    );
    Ok(body)
}

pub fn grant(policy: &mut Policy) {
    // Trusted code reads the projector file; the host refuses this from the window.
    policy.grant(PROJECTOR_SET, &[ActorClass::User]);
    policy.grant(PROJECTOR_CLEAR, &[ActorClass::User]);
    for c in [CAPTURE, DESCRIBE, CONFIRM_NUMBER] {
        policy.grant(c, &[ActorClass::User]);
    }
    // What is visibly written in a figure is read by Folio itself, never typed by the window.
    policy.grant(VISIBLE, &[ActorClass::System]);
    // A model's reading is recorded only for the assistant, inside a session.
    policy.grant(READ, &[ActorClass::Assistant]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 5] = [
        (CAPTURE, capture),
        (VISIBLE, visible),
        (DESCRIBE, describe),
        (READ, read),
        (CONFIRM_NUMBER, confirm_number),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
    let app: [(&'static str, crate::Handler); 2] =
        [(PROJECTOR_SET, projector_set), (PROJECTOR_CLEAR, projector_clear)];
    for (command_type, handler) in app {
        core.register(CommandSpec {
            command_type,
            scope: Scope::App,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Pictures: facts stored at extraction

/// A picture's facts as the extractor child read them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ImageMeta {
    pub format: String,
    pub width: u32,
    pub height: u32,
    /// A small PNG made in the child.
    pub thumbnail_png: Vec<u8>,
}

/// Is this a picture type Folio imports?
pub fn is_image(media_type: &str) -> bool {
    matches!(media_type, "image/png" | "image/jpeg" | "image/webp")
}

/// Record what extraction observed about an asset's pictures (inside the caller's transaction).
pub fn store_visual(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    origin: TextOrigin,
    image: Option<&ImageMeta>,
    figures: &[FigureArea],
    pages: Option<u32>,
) -> rusqlite::Result<()> {
    let aid = id.to_string();
    conn.execute(
        "UPDATE assets SET text_origin = ?1 WHERE id = ?2",
        params![origin.as_str(), aid],
    )?;
    conn.execute("DELETE FROM asset_visual WHERE asset_id = ?1", [&aid])?;
    conn.execute("DELETE FROM pdf_figures WHERE asset_id = ?1", [&aid])?;
    if image.is_some() || pages.is_some() {
        conn.execute(
            "INSERT INTO asset_visual (asset_id, format, width, height, thumbnail, pages) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                aid,
                image.map(|i| i.format.clone()),
                image.map(|i| i.width),
                image.map(|i| i.height),
                image.map(|i| i.thumbnail_png.clone()),
                pages
            ],
        )?;
    }
    for (seq, f) in figures.iter().enumerate() {
        let Some(page) = f.page else { continue };
        if !f.valid() {
            continue;
        }
        conn.execute(
            "INSERT INTO pdf_figures (asset_id, seq, page, x, y, w, h) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![aid, seq as i64, page, f.x, f.y, f.w, f.h],
        )?;
    }
    Ok(())
}

/// A vision session's mode, model, deletion time, recorded answer and question.
type SessionFacts = (String, String, Option<i64>, Option<String>, Option<String>);

/// format, width, height, pages
type VisualRow = (Option<String>, Option<u32>, Option<u32>, Option<u32>);

/// What Folio knows about a source's pictures, or None when the asset does not exist.
pub fn visual(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<AssetVisual>> {
    let aid = id.to_string();
    let Some(origin) = conn
        .query_row("SELECT text_origin FROM assets WHERE id = ?1", [&aid], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
    else {
        return Ok(None);
    };
    let row: Option<VisualRow> = conn
        .query_row(
            "SELECT format, width, height, pages FROM asset_visual WHERE asset_id = ?1",
            [&aid],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let (image, pages) = match row {
        Some((Some(format), Some(width), Some(height), pages)) => (
            Some(ImageFacts {
                format,
                width,
                height,
            }),
            pages,
        ),
        Some((_, _, _, pages)) => (None, pages),
        None => (None, None),
    };
    let mut st =
        conn.prepare("SELECT page, x, y, w, h FROM pdf_figures WHERE asset_id = ?1 ORDER BY page, seq")?;
    let figures = st
        .query_map([&aid], |r| {
            Ok(FigureArea {
                page: Some(r.get(0)?),
                x: r.get(1)?,
                y: r.get(2)?,
                w: r.get(3)?,
                h: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(AssetVisual {
        asset_id: id,
        text_origin: TextOrigin::parse(&origin).unwrap_or(TextOrigin::None),
        image,
        figures,
        pages,
        ocr_pages: crate::annotations::ocr_pages(conn, id)?,
    }))
}

/// A picture's thumbnail (PNG), if extraction made one.
pub fn thumbnail(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<Vec<u8>>> {
    conn.query_row(
        "SELECT thumbnail FROM asset_visual WHERE asset_id = ?1",
        [id.to_string()],
        |r| r.get::<_, Option<Vec<u8>>>(0),
    )
    .optional()
    .map(Option::flatten)
}

// ---------------------------------------------------------------------------------------------
// Figures: reading

const FIGURE_COLS: &str =
    "evidence_id, asset_id, page, x, y, w, h, visible_text, visible_note, your_description,
    confirmed_number, revision, created_at";

fn figure_row(conn: &Connection, r: &rusqlite::Row<'_>) -> rusqlite::Result<FigureView> {
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let eid: String = r.get(0)?;
    let aid: String = r.get(1)?;
    let reading = latest_reading(conn, &eid)?;
    Ok(FigureView {
        evidence_id: eid.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
        asset_id: aid.parse().map_err(|e: csm::IdError| bad(1, e.to_string()))?,
        area: FigureArea {
            page: r.get(2)?,
            x: r.get(3)?,
            y: r.get(4)?,
            w: r.get(5)?,
            h: r.get(6)?,
        },
        visible_text: r.get(7)?,
        visible_note: r.get(8)?,
        model_reading: reading,
        your_description: r.get(9)?,
        confirmed_number: r.get(10)?,
        revision: Revision(r.get(11)?),
        created_at: r.get(12)?,
    })
}

fn latest_reading(conn: &Connection, evidence_id: &str) -> rusqlite::Result<Option<ModelReading>> {
    let row: Option<(String, String, String, i64)> = conn
        .query_row(
            "SELECT text, model, session_id, at FROM figure_readings WHERE evidence_id = ?1 ORDER BY seq DESC LIMIT 1",
            [evidence_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    Ok(row.and_then(|(text, model, session, at)| {
        Some(ModelReading {
            text,
            model,
            session_id: session.parse().ok()?,
            at,
        })
    }))
}

/// Every model reading of a figure, oldest first.
pub fn readings(conn: &Connection, id: Id<kinds::Evidence>) -> rusqlite::Result<Vec<ModelReading>> {
    let mut st = conn.prepare(
        "SELECT text, model, session_id, at FROM figure_readings WHERE evidence_id = ?1 ORDER BY seq",
    )?;
    let rows = st.query_map([id.to_string()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (text, model, session, at) = row?;
        if let Ok(session_id) = session.parse() {
            out.push(ModelReading {
                text,
                model,
                session_id,
                at,
            });
        }
    }
    Ok(out)
}

/// Figures, oldest first; `asset` narrows to one source file.
pub fn figures(
    conn: &Connection,
    asset: Option<Id<kinds::SourceAsset>>,
) -> rusqlite::Result<Vec<FigureView>> {
    let mut st = conn.prepare(&format!(
        "SELECT {FIGURE_COLS} FROM figures WHERE ?1 IS NULL OR asset_id = ?1 ORDER BY created_at, evidence_id"
    ))?;
    let rows = st.query_map([asset.map(|a| a.to_string())], |r| figure_row(conn, r))?;
    rows.collect()
}

pub fn figure(conn: &Connection, id: Id<kinds::Evidence>) -> rusqlite::Result<Option<FigureView>> {
    conn.query_row(
        &format!("SELECT {FIGURE_COLS} FROM figures WHERE evidence_id = ?1"),
        [id.to_string()],
        |r| figure_row(conn, r),
    )
    .optional()
}

/// May this evidence back a statistic claim whose words are `claim_text`?
///
/// Evidence that is not a saved figure is not this module's concern (`Ok`). A figure backs a
/// statistic only when the student confirmed a number that is visible in it, and the claim states
/// that number. A model's reading never counts.
pub fn statistic_check(
    conn: &Connection,
    evidence_id: Id<kinds::Evidence>,
    claim_text: &str,
) -> rusqlite::Result<Result<(), &'static str>> {
    let row: Option<(Option<String>, Option<String>)> = conn
        .query_row(
            "SELECT confirmed_number, visible_text FROM figures WHERE evidence_id = ?1",
            [evidence_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match row {
        None => Ok(()),
        Some((None, _)) => Err(
            "A figure backs a statistic only once you confirm a number that is visibly in it. A model's reading cannot become a statistic.",
        ),
        Some((Some(n), Some(v))) if contains(&v, &n) && contains(claim_text, &n) => Ok(()),
        Some((Some(_), Some(v))) if !v.is_empty() => {
            Err("The statistic must state the number you confirmed in the figure.")
        }
        Some(_) => Err(NOT_VISIBLE),
    })
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Is `number` in `text` as a whole token (so "5" is not found inside "1.5" or "150")?
fn contains(text: &str, number: &str) -> bool {
    let (t, n) = (squash(text), squash(number));
    if n.is_empty() {
        return false;
    }
    let is_num = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let mut from = 0;
    while let Some(i) = t[from..].find(&n) {
        let start = from + i;
        let end = start + n.len();
        let before = t[..start].chars().next_back();
        let after = t[end..].chars().next();
        let edge_ok = |c: Option<char>| match c {
            None => true,
            Some(c) => !c.is_ascii_digit() && !(is_num(c) && n.chars().all(is_num)),
        };
        // A trailing full stop or comma ends a sentence, not a number.
        let after_ok = edge_ok(after)
            || (matches!(after, Some('.' | ',')) && !t[end + 1..].starts_with(|c: char| c.is_ascii_digit()));
        if edge_ok(before) && after_ok {
            return true;
        }
        from = start + n.chars().next().map_or(1, char::len_utf8);
    }
    false
}

// ---------------------------------------------------------------------------------------------
// Handlers

fn decode<T: serde::de::DeserializeOwned>(
    ctx: &HandlerCtx<'_>,
    v: &Value,
    what: &str,
) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            &format!("{what} was not understood. Nothing was changed."),
        )
    })
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "figure store write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn clean(s: &str, max: usize) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && s.chars().count() <= max).then(|| s.to_string())
}

/// The figure named by the command's target; `need_revision` for the student's own edits.
fn current(ctx: &HandlerCtx<'_>, need_revision: bool) -> Result<FigureView, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which figure this is for."))?;
    let id: Id<kinds::Evidence> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That record is not a figure."))?;
    let f = figure(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That figure is not in this project. Nothing was changed.",
            )
        })?;
    match t.expected_revision {
        Some(r) if r != f.revision => Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This figure changed since you opened it. Nothing was changed; reload to see the latest.",
        )),
        None if need_revision => Err(invalid(ctx, "Say the revision you saw.")),
        _ => Ok(f),
    }
}

fn emit(ctx: &mut HandlerCtx<'_>, event: &str, id: Id<kinds::Evidence>) -> Result<Value, ErrorEnvelope> {
    let f = figure(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "figure vanished"))?;
    let body = serde_json::to_value(&f).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(event, Some(id.to_string()), Some(f.revision), body.clone());
    Ok(body)
}

/// Bump the figure's revision with one column change, guarded by the revision read.
fn bump(
    ctx: &HandlerCtx<'_>,
    f: &FigureView,
    set: &str,
    values: &[&dyn rusqlite::ToSql],
) -> Result<(), ErrorEnvelope> {
    let sql = format!(
        "UPDATE figures SET {set}, revision = revision + 1, updated_at = ?1 WHERE evidence_id = ?2 AND revision = ?3"
    );
    let now = csm::now_ms();
    let id = f.evidence_id.to_string();
    let mut all: Vec<&dyn rusqlite::ToSql> = vec![&now, &id, &f.revision.0];
    all.extend_from_slice(values);
    match ctx.tx().execute(&sql, all.as_slice()) {
        Ok(1) => Ok(()),
        Ok(_) => Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This figure changed since you opened it. Nothing was changed; reload to see the latest.",
        )),
        Err(e) => Err(storage(ctx, e)),
    }
}

fn capture(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CaptureFigure = decode(ctx, payload, "The figure to save")?;
    if !p.area.valid() {
        return Err(invalid(ctx, "Select a region of the picture or page first."));
    }
    let asset = crate::assets::get(ctx.tx(), p.asset_id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That file is not in this project. Nothing was changed.",
            )
        })?;
    let pdf = asset.media_type == "application/pdf";
    if !pdf && !is_image(&asset.media_type) {
        return Err(invalid(ctx, "Figures come from pictures and PDF pages."));
    }
    match (pdf, p.area.page) {
        (true, None) => return Err(invalid(ctx, "Say which page the figure is on.")),
        (false, Some(_)) => return Err(invalid(ctx, "A picture has no pages.")),
        _ => {}
    }
    if let (true, Some(page)) = (pdf, p.area.page) {
        let pages: Option<u32> = ctx
            .tx()
            .query_row(
                "SELECT pages FROM asset_visual WHERE asset_id = ?1",
                [p.asset_id.to_string()],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| storage(ctx, e))?
            .flatten();
        if pages.is_some_and(|n| page > n) {
            return Err(invalid(ctx, "That page is not in this PDF."));
        }
    }
    let description = match p.description.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(d) => {
            Some(clean(d, MAX_DESCRIPTION).ok_or_else(|| invalid(ctx, "That description is too long."))?)
        }
    };
    let id: Id<kinds::Evidence> = Id::new();
    let now = csm::now_ms();
    // The evidence's words are a plain label of where the figure is: never a reading of it.
    let label = match p.area.page {
        Some(page) => format!("Figure from {}, page {page}", asset.name),
        None => format!("Figure from {}", asset.name),
    };
    let source_id: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT id FROM sources WHERE asset_id = ?1 ORDER BY created_at LIMIT 1",
            [p.asset_id.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let author = serde_json::to_string(&EvidenceAuthor::Student)
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "INSERT INTO evidence (id, kind, text, asset_id, source_id, page, author, state, revision, created_at, updated_at)
             VALUES (?1, 'figure', ?2, ?3, ?4, ?5, ?6, 'accepted', 1, ?7, ?7)",
            params![id.to_string(), label, p.asset_id.to_string(), source_id, p.area.page, author, now],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.tx()
        .execute(
            "INSERT INTO figures (evidence_id, asset_id, page, x, y, w, h, your_description, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
            params![
                id.to_string(),
                p.asset_id.to_string(),
                p.area.page,
                p.area.x,
                p.area.y,
                p.area.w,
                p.area.h,
                description,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let ev = crate::research::evidence_item(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "evidence vanished"))?;
    let ev_body = serde_json::to_value(&ev).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(
        "evidence.captured",
        Some(id.to_string()),
        Some(ev.revision),
        ev_body,
    );
    emit(ctx, "figure.captured", id)
}

fn visible(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: VisibleText = decode(ctx, payload, "The figure's visible text")?;
    let f = current(ctx, false)?;
    let text = match p.text.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(t) => Some(clean(t, MAX_TEXT).ok_or_else(|| invalid(ctx, "That text is too long."))?),
    };
    let note = p.note.as_deref().and_then(|n| clean(n, 500));
    // A confirmed number stays only while it is still visibly there.
    let keep = f
        .confirmed_number
        .clone()
        .filter(|n| text.as_deref().is_some_and(|t| contains(t, n)));
    bump(
        ctx,
        &f,
        "visible_text = ?4, visible_note = ?5, confirmed_number = ?6",
        &[&text, &note, &keep],
    )?;
    emit(ctx, "figure.visible_read", f.evidence_id)
}

fn describe(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DescribeFigure = decode(ctx, payload, "Your description")?;
    let f = current(ctx, true)?;
    let d: Option<String> = match p.description.trim() {
        "" => None,
        d => Some(clean(d, MAX_DESCRIPTION).ok_or_else(|| invalid(ctx, "That description is too long."))?),
    };
    bump(ctx, &f, "your_description = ?4", &[&d])?;
    emit(ctx, "figure.described", f.evidence_id)
}

fn read(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ReadFigure = decode(ctx, payload, "The model's reading")?;
    let csm::Actor::Assistant { session_id } = ctx.actor().clone() else {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only Glass Screen records a model's reading.",
        ));
    };
    let f = current(ctx, false)?;
    let text = clean(&p.text, MAX_TEXT).ok_or_else(|| invalid(ctx, "The reading is empty or too long."))?;
    let model = clean(&p.model, MAX_MODEL).ok_or_else(|| invalid(ctx, "Name the model that read it."))?;
    // The reading belongs to a recorded Glass Screen session (ADR-0033): one that exists, was
    // opened for this figure, names this model, and whose recorded answer is these very words.
    // The session's record (model, tokens, prompt) stays in the assistant's tables; the reading
    // stays here, in its own layer.
    let row: Option<SessionFacts> = ctx
        .tx()
        .query_row(
            "SELECT s.mode, s.model_name, s.deleted_at,
                    (SELECT content FROM ai_messages m WHERE m.session_id = s.id AND m.role = 'assistant' ORDER BY seq DESC LIMIT 1),
                    (SELECT content FROM ai_messages m WHERE m.session_id = s.id AND m.role = 'student' ORDER BY seq LIMIT 1)
             FROM ai_sessions s WHERE s.id = ?1",
            [session_id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let Some((mode, session_model, deleted, answer, asked)) = row else {
        return Err(invalid(
            ctx,
            "A model's reading is recorded only inside a Glass Screen session.",
        ));
    };
    let for_this_figure = asked.is_some_and(|q| q.contains(&f.evidence_id.to_string()));
    if mode != "vision" || deleted.is_some() || !for_this_figure {
        return Err(invalid(ctx, "That session did not read this figure."));
    }
    if session_model != model {
        return Err(invalid(ctx, "The reading must name the model the session used."));
    }
    if answer.as_deref().map(str::trim) != Some(text.as_str()) {
        return Err(invalid(
            ctx,
            "The reading must be exactly what the session recorded.",
        ));
    }
    let used: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM figure_readings WHERE session_id = ?1)",
            [session_id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if used {
        return Err(invalid(ctx, "That session's reading is already recorded."));
    }
    ctx.tx()
        .execute(
            "INSERT INTO figure_readings (evidence_id, text, model, session_id, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![f.evidence_id.to_string(), text, model, session_id.to_string(), csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    // The reading lives only in its own table; the figure's other layers are untouched.
    bump(ctx, &f, "visible_text = visible_text", &[])?;
    emit(ctx, "figure.read_suggested", f.evidence_id)
}

fn confirm_number(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ConfirmNumber = decode(ctx, payload, "The number")?;
    let f = current(ctx, true)?;
    let n = squash(&p.number);
    if n.is_empty() {
        // Clearing the confirmation is always allowed.
        bump(ctx, &f, "confirmed_number = NULL", &[])?;
        return emit(ctx, "figure.number_cleared", f.evidence_id);
    }
    if n.chars().count() > MAX_NUMBER || !n.chars().any(|c| c.is_ascii_digit()) {
        return Err(invalid(ctx, "Type the number as it appears in the figure."));
    }
    let Some(visible) = f.visible_text.as_deref() else {
        return Err(invalid(
            ctx,
            "Folio has not read any text in this figure, so no number in it can be confirmed. A model's reading cannot become a statistic.",
        ));
    };
    if !contains(visible, &n) {
        return Err(invalid(ctx, NOT_VISIBLE));
    }
    // The number is stored exactly as it is written in the visible text (the CHECK holds it).
    if !visible.contains(&n) {
        return Err(invalid(ctx, NOT_VISIBLE));
    }
    bump(ctx, &f, "confirmed_number = ?4", &[&n])?;
    emit(ctx, "figure.number_confirmed", f.evidence_id)
}

/// Tell the window a figure exists for this evidence (for evidence lists).
pub fn is_figure(conn: &Connection, id: Id<kinds::Evidence>) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM figures WHERE evidence_id = ?1)",
        [id.to_string()],
        |r| r.get(0),
    )
}

/// The JSON a `figures.list` query returns.
pub fn list_json(conn: &Connection, asset: Option<Id<kinds::SourceAsset>>) -> rusqlite::Result<Value> {
    Ok(json!(figures(conn, asset)?))
}

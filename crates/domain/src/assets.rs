//! `assets` domain module (T3.2, T3.3): the only writer of source assets and their text.
//!
//! **Import** (`asset.import`, one task per file, I/O class):
//! validate the file (regular file, size limit, allowed type, content matches type), stream it
//! into the project's blob store with counted byte progress, hash it, and only then record the
//! asset. Identical content already in the project is linked to the existing asset, not copied
//! again. A crash or cancel mid-copy leaves no partial blob and no asset.
//!
//! **Extraction** (`asset.extract`, extraction class): runs the extractor (a sandboxed child
//! process in the app; see `runtime`) and stores text segments with locators. Failure leaves the
//! asset stored: "Saved · extraction failed".
//!
//! File paths only ever come from trusted code (the desktop shell's file dialog and drag-drop
//! handler), never from the window.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, Actor, AssetSummary, AssetText, ErrorCode, ErrorEnvelope, EventEnvelope, ExtractionState, Id,
    ResourceClass, Retention, Revision, TextLocator, TextSegment,
};
use storage::{BlobStore, Migration};

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};
use crate::scheduler::{Job, JobCtx, JobFailure};
use crate::tasks::NewTask;

pub const IMPORT: &str = "asset.import";
pub const EXTRACT: &str = "asset.extract";
pub const IMPORT_TASK: &str = "asset.import";
pub const EXTRACT_TASK: &str = "asset.extract";

/// Largest file accepted (256 MiB).
pub const MAX_IMPORT_BYTES: u64 = 256 * 1024 * 1024;
/// Most files in one import request.
pub const MAX_FILES_PER_IMPORT: usize = 200;
pub use crate::migrations::PROJECT_DB_VERSION;

/// Project-database migration: assets and extracted text.
pub const ASSETS_V1: Migration = Migration {
    version: 3,
    name: "assets",
    sql: "
        CREATE TABLE assets (
            id               TEXT PRIMARY KEY,
            name             TEXT NOT NULL,
            media_type       TEXT NOT NULL CHECK (media_type IN ('text/plain', 'text/markdown', 'application/json', 'application/pdf')),
            size             INTEGER NOT NULL CHECK (size >= 0),
            sha256           TEXT NOT NULL UNIQUE,
            retention        TEXT NOT NULL CHECK (retention IN ('kept', 'missing')),
            extraction       TEXT NOT NULL CHECK (extraction IN ('pending', 'running', 'extracted', 'failed', 'unsupported')),
            extraction_error TEXT,
            text             TEXT,
            revision         INTEGER NOT NULL CHECK (revision > 0),
            created_at       INTEGER NOT NULL,
            updated_at       INTEGER NOT NULL
        );
        CREATE TABLE asset_segments (
            asset_id   TEXT NOT NULL REFERENCES assets (id),
            seq        INTEGER NOT NULL,
            text       TEXT NOT NULL,
            line_start INTEGER NOT NULL,
            line_end   INTEGER NOT NULL,
            char_start INTEGER NOT NULL,
            char_end   INTEGER NOT NULL,
            PRIMARY KEY (asset_id, seq)
        );
    ",
};

/// Project-database migration: the file types imported since the last widening of `assets`
/// (OpenDocument text and Rich Text, ADR-0055, and Word 97-2003 `.doc`, ADR-0062). The table is
/// rebuilt the same way as in `SOURCE_DETAILS_V2` (migrations run with foreign keys off).
pub const ASSETS_V4_TYPES: Migration = Migration {
    version: 35,
    name: "assets_more_types",
    sql: "
        CREATE TABLE assets_v4 (
            id               TEXT PRIMARY KEY,
            name             TEXT NOT NULL,
            media_type       TEXT NOT NULL CHECK (media_type IN ('text/plain', 'text/markdown', 'application/json', 'application/pdf', 'image/png', 'image/jpeg', 'image/webp',
                'text/html', 'application/x-bibtex', 'application/x-research-info-systems', 'application/epub+zip',
                'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
                'application/vnd.openxmlformats-officedocument.presentationml.presentation',
                'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
                'application/vnd.oasis.opendocument.text', 'application/rtf', 'application/msword')),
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
        INSERT INTO assets_v4 SELECT id, name, media_type, size, sha256, retention, extraction, extraction_error,
            text, revision, created_at, updated_at, text_origin FROM assets;
        DROP TABLE assets;
        ALTER TABLE assets_v4 RENAME TO assets;
    ",
};

/// Project-database migration: PDF page numbers on segments (ADR-0019).
pub const ASSETS_V2_PAGES: Migration = Migration {
    version: 5,
    name: "segment_pages",
    sql: "ALTER TABLE asset_segments ADD COLUMN page INTEGER CHECK (page IS NULL OR page > 0);",
};

/// What extraction produced, before it is stored.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Extracted {
    /// The whole extracted text.
    pub text: String,
    pub segments: Vec<(String, TextLocator)>,
    /// Where the text came from: the file's own text, or OCR (less certain), or none.
    #[serde(default)]
    pub text_origin: csm::TextOrigin,
    /// For a picture: its facts and thumbnail, read in the extractor child.
    #[serde(default)]
    pub image: Option<crate::vision::ImageMeta>,
    /// Pictures found on PDF pages.
    #[serde(default)]
    pub figures: Vec<csm::FigureArea>,
    /// A PDF's page count.
    #[serde(default)]
    pub pages: Option<u32>,
    /// PDF pages whose words came from OCR (no text layer on that page).
    #[serde(default)]
    pub ocr_pages: Vec<u32>,
    /// Where each OCR word sits on its picture or page (Tesseract's boxes), by page.
    #[serde(default)]
    pub ocr_words: Vec<crate::ocrwords::PageWords>,
    /// A PDF's document properties (title, author) as the file states them.
    #[serde(default)]
    pub doc_meta: Option<crate::sourcedetails::DocMeta>,
    /// Source details read from the file (with clues from its first page), when the extractor
    /// detects them. `None` leaves the file to be looked at later.
    #[serde(default)]
    pub details: Option<crate::sourcedetails::FileDetails>,
}

/// How text is extracted from a stored blob. The app runs a sandboxed child process; tests may
/// pass an in-process function.
pub type Extractor = Arc<dyn Fn(&Path, &str) -> Result<Extracted, String> + Send + Sync>;

/// `asset.import` is for trusted code only: the desktop shell refuses it from the window.
pub fn grant(policy: &mut Policy) {
    policy.grant(IMPORT, &[ActorClass::User]);
    policy.grant(EXTRACT, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    // Import writes tasks (app database) for the project the core has open: App scope, with the
    // project taken from the session, never from the request.
    core.register(CommandSpec {
        command_type: IMPORT,
        scope: Scope::App,
        handler: import_handler,
    })
    .register(CommandSpec {
        command_type: EXTRACT,
        scope: Scope::Project,
        handler: extract_handler,
    });
}

/// The jobs the scheduler runs for this module.
pub fn jobs(extractor: Extractor) -> Vec<(&'static str, Job)> {
    let ex = extractor.clone();
    vec![
        (IMPORT_TASK, Arc::new(import_job) as Job),
        (
            EXTRACT_TASK,
            Arc::new(move |ctx: &JobCtx<'_>, input: &Value| extract_job(ctx, input, &ex)) as Job,
        ),
    ]
}

// ---------------------------------------------------------------------------------------------
// Queries

const SELECT: &str = "SELECT a.id, a.name, a.media_type, a.size, a.sha256, a.retention, a.extraction,
    a.extraction_error, (SELECT COUNT(*) FROM asset_segments s WHERE s.asset_id = a.id), a.revision, a.created_at
    FROM assets a";

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<AssetSummary>> {
    let mut st = conn.prepare(&format!("{SELECT} ORDER BY a.created_at DESC, a.id DESC"))?;
    let rows = st.query_map([], row)?;
    rows.collect()
}

pub fn get(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<AssetSummary>> {
    conn.query_row(&format!("{SELECT} WHERE a.id = ?1"), [id.to_string()], row)
        .optional()
}

/// An asset with its extracted text and segments (for the viewer).
pub fn text(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<AssetText>> {
    let Some(asset) = get(conn, id)? else {
        return Ok(None);
    };
    let text: Option<String> =
        conn.query_row("SELECT text FROM assets WHERE id = ?1", [id.to_string()], |r| {
            r.get(0)
        })?;
    let mut st = conn.prepare(
        "SELECT seq, text, line_start, line_end, char_start, char_end, page FROM asset_segments WHERE asset_id = ?1 ORDER BY seq",
    )?;
    let segments = st
        .query_map([id.to_string()], |r| {
            Ok(TextSegment {
                seq: r.get(0)?,
                text: r.get(1)?,
                locator: TextLocator {
                    line_start: r.get(2)?,
                    line_end: r.get(3)?,
                    char_start: r.get(4)?,
                    char_end: r.get(5)?,
                    page: r.get(6)?,
                },
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Some(AssetText {
        asset,
        text: text.unwrap_or_default(),
        segments,
    }))
}

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<AssetSummary> {
    let bad = |i| rusqlite::Error::InvalidColumnType(i, "value".into(), rusqlite::types::Type::Text);
    let id: String = r.get(0)?;
    let retention: String = r.get(5)?;
    let extraction: String = r.get(6)?;
    Ok(AssetSummary {
        id: id.parse().map_err(|_| bad(0))?,
        name: r.get(1)?,
        media_type: r.get(2)?,
        size: r.get::<_, i64>(3)? as u64,
        sha256: r.get(4)?,
        retention: match retention.as_str() {
            "kept" => Retention::Kept,
            "missing" => Retention::Missing,
            _ => return Err(bad(5)),
        },
        extraction: ExtractionState::parse(&extraction).ok_or_else(|| bad(6))?,
        extraction_error: r.get(7)?,
        segments: r.get(8)?,
        revision: Revision(r.get::<_, i64>(9)? as u64),
        created_at: r.get(10)?,
    })
}

// ---------------------------------------------------------------------------------------------
// Extraction state machine

#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[error("asset not found")]
    NotFound,
    #[error("extraction cannot go from {from:?} to {to:?}")]
    Illegal {
        from: ExtractionState,
        to: ExtractionState,
    },
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
}

/// Change an asset's extraction state, refusing anything [`ExtractionState::can_become`] forbids.
/// The change, its event and its audit row are one transaction (opened here when the caller has
/// none, as the extraction job does).
pub fn set_extraction(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    id: Id<kinds::SourceAsset>,
    to: ExtractionState,
    error: Option<&str>,
) -> Result<AssetSummary, AssetError> {
    if !conn.is_autocommit() {
        return change_extraction(conn, actor, correlation, id, to, error);
    }
    conn.execute_batch("BEGIN IMMEDIATE")?;
    match change_extraction(conn, actor, correlation, id, to, error) {
        Ok(a) => {
            conn.execute_batch("COMMIT")?;
            Ok(a)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn change_extraction(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    id: Id<kinds::SourceAsset>,
    to: ExtractionState,
    error: Option<&str>,
) -> Result<AssetSummary, AssetError> {
    let current = get(conn, id)?.ok_or(AssetError::NotFound)?;
    if !current.extraction.can_become(to) {
        return Err(AssetError::Illegal {
            from: current.extraction,
            to,
        });
    }
    conn.execute(
        "UPDATE assets SET extraction = ?1, extraction_error = ?2, revision = revision + 1, updated_at = ?3
         WHERE id = ?4 AND extraction = ?5",
        params![
            to.as_str(),
            error,
            csm::now_ms(),
            id.to_string(),
            current.extraction.as_str()
        ],
    )?;
    let a = get(conn, id)?.ok_or(AssetError::NotFound)?;
    emit(
        conn,
        actor,
        correlation,
        &format!("asset.extraction_{}", to.as_str()),
        &a,
    )?;
    Ok(a)
}

// ---------------------------------------------------------------------------------------------
// Commands

/// Queue one import task per file. Paths are checked again, fully, by the job.
fn import_handler(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let paths: Vec<String> = payload["paths"]
        .as_array()
        .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
        .unwrap_or_default();
    if paths.is_empty() || paths.len() > MAX_FILES_PER_IMPORT {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Choose between 1 and 200 files to import. Nothing was imported.",
        ));
    }
    // Files belong to the open project, taken from the session, never from the request.
    let project = ctx.open_project().ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundProject,
            "Open a project before importing files.",
        )
    })?;
    let actor = ctx.actor().clone();
    let mut queued = Vec::new();
    for p in paths {
        let path = PathBuf::from(&p);
        if !path.is_absolute() {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "Files must be given with their full location.",
            ));
        }
        let name = display_name(&path);
        let task = crate::tasks::enqueue(
            ctx.tx(),
            &actor,
            "import",
            NewTask {
                project_id: Some(project),
                kind: IMPORT_TASK,
                class: ResourceClass::Io,
                label: &format!("Import {name}"),
                input: json!({ "path": p, "project_id": project, "name": name }),
            },
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not queue the import. Nothing was imported.",
            )
        })?;
        queued.push(task);
    }
    Ok(json!({ "tasks": queued }))
}

/// Re-run extraction for an asset (after a failure, or when its format becomes supported).
/// This marks it pending in the project; the shell then calls [`resume`] to queue the work.
fn extract_handler(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let id: Id<kinds::SourceAsset> = ctx
        .target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which source this is for."))?;
    let project = ctx
        .project_id()
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundProject, "No project is open."))?;
    let a = get(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the source."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That source does not exist."))?;
    if !matches!(a.extraction, ExtractionState::Failed | ExtractionState::Extracted) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Text extraction can be re-run only after it has finished or failed.",
        ));
    }
    let actor = ctx.actor().clone();
    let a =
        set_extraction(ctx.tx(), &actor, "extract", id, ExtractionState::Pending, None).map_err(|_| {
            ctx.error(
                ErrorCode::ConflictStaleRevision,
                "The source changed. Nothing was changed.",
            )
        })?;
    Ok(json!({ "asset": a, "project_id": project }))
}

// ---------------------------------------------------------------------------------------------
// Import job

fn import_job(ctx: &JobCtx<'_>, input: &Value) -> Result<Value, JobFailure> {
    let fail = |m: &str| JobFailure::Failed(m.to_string());
    let path = PathBuf::from(
        input["path"]
            .as_str()
            .ok_or_else(|| fail("The import request was incomplete."))?,
    );
    let project: Id<kinds::Project> = input["project_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("The import request was incomplete."))?;
    let name = display_name(&path);

    // 1. Validate the file itself. A link (symlink, or on Windows a reparse point such as a
    // junction) is refused rather than followed: what you chose is what gets copied, never a file
    // somewhere else that the link points to.
    let link =
        std::fs::symlink_metadata(&path).map_err(|_| fail("The file could not be found or opened."))?;
    if link.file_type().is_symlink() || is_reparse_point(&link) {
        return Err(fail(
            "This is a shortcut or link to another file. Import the file itself.",
        ));
    }
    let meta = std::fs::metadata(&path).map_err(|_| fail("The file could not be found or opened."))?;
    if !meta.is_file() {
        return Err(fail("Only files can be imported, not folders."));
    }
    if meta.len() > MAX_IMPORT_BYTES {
        return Err(fail("This file is larger than 256 MB, the import limit."));
    }
    let media_type = media_type_for(&path).ok_or_else(|| fail(&unknown_type_message()))?;
    if crate::vision::is_image(media_type) && meta.len() > crate::vision::MAX_IMAGE_BYTES {
        return Err(fail("This picture is larger than 64 MB, the limit for pictures."));
    }

    // 2. Stream into the project's blob store with counted byte progress.
    let dir = crate::project::project_dir(ctx.data_root(), project);
    if !dir.join(crate::project::DB_FILE).is_file() {
        return Err(fail("The project no longer exists."));
    }
    let blobs = BlobStore::open(&dir.join("blobs"))
        .map_err(|_| fail("The project's storage could not be opened."))?;
    let file = File::open(&path).map_err(|_| fail("The file could not be opened."))?;
    let total = meta.len();
    ctx.progress(0, Some(total))?;
    // 3. The content is checked while it streams (never trust an extension alone): a file that
    //    is not what it claims stops the copy, and nothing is stored.
    let checked = Validating::new(file, Check::for_type(media_type));
    let mut cancelled = false;
    let stored = blobs.put_reader_with_progress(checked, |n| {
        let ok = ctx.progress(n.min(total), Some(total)).is_ok();
        cancelled = !ok;
        ok
    });
    let blob = match stored {
        Ok(b) => b,
        Err(_) if cancelled => return Err(JobFailure::Cancelled),
        Err(storage::StorageError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidData => {
            return Err(JobFailure::Failed(e.to_string()));
        }
        Err(e) => {
            tracing::error!(error = %e, "import copy failed");
            return Err(fail("The file could not be copied into the project."));
        }
    };

    // 4. Record it (or link to the identical asset already in the project).
    let mut pconn = storage::connect(
        &dir.join(crate::project::DB_FILE),
        crate::migrations::PROJECT_DB_VERSION,
    )
    .map_err(|_| fail("The project could not be opened."))?;
    let tx = pconn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|_| fail("The project could not be updated."))?;
    if let Some(existing) = tx
        .query_row("SELECT id FROM assets WHERE sha256 = ?1", [&blob.sha256], |r| {
            r.get::<_, String>(0)
        })
        .optional()
        .map_err(|_| fail("The project could not be read."))?
    {
        return Ok(json!({ "asset_id": existing, "duplicate": true, "name": name }));
    }
    let id: Id<kinds::SourceAsset> = Id::new();
    let now = csm::now_ms();
    // Every supported format has an extractor (PDF through PDFium, ADR-0019).
    let extraction = ExtractionState::Pending;
    let note: Option<&str> = None;
    tx.execute(
        "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, extraction_error, revision, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'kept', ?6, ?7, 1, ?8, ?8)",
        params![id.to_string(), name, media_type, blob.size as i64, blob.sha256, extraction.as_str(), note, now],
    )
    .map_err(|_| fail("The project could not be updated."))?;
    let asset = get(&tx, id)
        .ok()
        .flatten()
        .ok_or_else(|| fail("The project could not be updated."))?;
    emit(
        &tx,
        &Actor::System,
        &ctx.task.id.to_string(),
        "asset.imported",
        &asset,
    )
    .map_err(|_| fail("The project could not be updated."))?;
    tx.commit()
        .map_err(|_| fail("The project could not be updated."))?;
    ctx.changed();

    // 5. Queue extraction. If Folio stops before this, `resume` queues it at next open.
    if extraction == ExtractionState::Pending {
        queue_extraction(ctx, project, &asset)?;
    }
    Ok(json!({ "asset_id": id, "duplicate": false, "name": name }))
}

fn queue_extraction(
    ctx: &JobCtx<'_>,
    project: Id<kinds::Project>,
    asset: &AssetSummary,
) -> Result<(), JobFailure> {
    ctx.enqueue(NewTask {
        project_id: Some(project),
        kind: EXTRACT_TASK,
        class: ResourceClass::Extract,
        label: &format!("Extract text from {}", asset.name),
        input: json!({ "project_id": project, "asset_id": asset.id }),
    })
    .map(|_| ())
    .map_err(|_| {
        JobFailure::Failed("The file was saved, but its text extraction could not be queued.".into())
    })
}

// ---------------------------------------------------------------------------------------------
// Extraction job

fn extract_job(ctx: &JobCtx<'_>, input: &Value, extractor: &Extractor) -> Result<Value, JobFailure> {
    let fail = |m: &str| JobFailure::Failed(m.to_string());
    let project: Id<kinds::Project> = input["project_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("Incomplete request."))?;
    let id: Id<kinds::SourceAsset> = input["asset_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("Incomplete request."))?;
    let dir = crate::project::project_dir(ctx.data_root(), project);
    let conn = storage::connect(
        &dir.join(crate::project::DB_FILE),
        crate::migrations::PROJECT_DB_VERSION,
    )
    .map_err(|_| fail("The project could not be opened."))?;
    let corr = ctx.task.id.to_string();
    let asset = get(&conn, id)
        .map_err(|_| fail("Could not read the source."))?
        .ok_or_else(|| fail("The source no longer exists."))?;
    set_extraction(&conn, &Actor::System, &corr, id, ExtractionState::Running, None)
        .map_err(|_| fail("This source is not waiting for extraction."))?;
    ctx.changed();

    let blobs = BlobStore::open(&dir.join("blobs"))
        .map_err(|_| fail("The project's storage could not be opened."))?;
    let outcome = match blobs.read(&asset.sha256) {
        // Reading verifies the hash, so a changed or missing file is caught here.
        Err(_) => {
            let _ = conn.execute(
                "UPDATE assets SET retention = 'missing', revision = revision + 1, updated_at = ?1 WHERE id = ?2",
                params![csm::now_ms(), id.to_string()],
            );
            Err("The stored copy of this file is missing or was changed outside Folio.".to_string())
        }
        Ok(_) => {
            let path = blobs
                .path_for(&asset.sha256)
                .map_err(|_| fail("Bad stored file."))?;
            if ctx.cancel_requested() {
                return finish_cancelled(ctx, &conn, &corr, id);
            }
            extractor(&path, &asset.media_type)
        }
    };
    match outcome {
        Ok(extracted) => {
            store_text(&conn, &corr, id, &extracted)
                .map_err(|_| fail("The extracted text could not be saved."))?;
            ctx.changed();
            Ok(json!({ "asset_id": id, "segments": extracted.segments.len() }))
        }
        Err(reason) => {
            let _ = set_extraction(
                &conn,
                &Actor::System,
                &corr,
                id,
                ExtractionState::Failed,
                Some(&reason),
            );
            ctx.changed();
            Err(JobFailure::Failed(reason))
        }
    }
}

fn finish_cancelled(
    ctx: &JobCtx<'_>,
    conn: &Connection,
    corr: &str,
    id: Id<kinds::SourceAsset>,
) -> Result<Value, JobFailure> {
    let _ = set_extraction(
        conn,
        &Actor::System,
        corr,
        id,
        ExtractionState::Failed,
        Some("Extraction was cancelled."),
    );
    ctx.changed();
    Err(JobFailure::Cancelled)
}

/// Store segments and the whole text, then mark the asset extracted (one transaction).
fn store_text(
    conn: &Connection,
    corr: &str,
    id: Id<kinds::SourceAsset>,
    x: &Extracted,
) -> Result<(), AssetError> {
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| {
        conn.execute("DELETE FROM asset_segments WHERE asset_id = ?1", [id.to_string()])?;
        for (seq, (text, l)) in x.segments.iter().enumerate() {
            conn.execute(
                "INSERT INTO asset_segments (asset_id, seq, text, line_start, line_end, char_start, char_end, page)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id.to_string(), seq as i64, text, l.line_start, l.line_end, l.char_start, l.char_end, l.page],
            )?;
        }
        conn.execute(
            "UPDATE assets SET text = ?1 WHERE id = ?2",
            params![x.text, id.to_string()],
        )?;
        crate::vision::store_visual(conn, id, x.text_origin, x.image.as_ref(), &x.figures, x.pages)?;
        crate::annotations::store_ocr_pages(conn, id, &x.ocr_pages)?;
        // A capture's snapshot keeps the word positions recorded with the capture (the
        // browser's layout, ADR-0029): reading its text layer again gives the same text.
        if !x.ocr_words.is_empty() || !crate::capture::is_snapshot(conn, id)? {
            crate::ocrwords::store(conn, id, &x.ocr_words)?;
        }
        crate::sourcedetails::store_doc_meta(conn, id, x.doc_meta.as_ref())?;
        match (&x.details, &x.doc_meta) {
            (Some(d), _) => crate::sourcedetails::store_details(conn, id, d)?,
            (None, Some(m)) => {
                crate::sourcedetails::store_values(conn, id, &crate::sourcedetails::details_from_doc_meta(m))?
            }
            (None, None) => {}
        }
        set_extraction(conn, &Actor::System, corr, id, ExtractionState::Extracted, None)?;
        Ok::<_, AssetError>(())
    })();
    match result {
        Ok(()) => {
            conn.execute_batch("COMMIT")?;
            Ok(())
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

#[cfg(windows)]
fn is_reparse_point(m: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}
#[cfg(not(windows))]
fn is_reparse_point(_m: &std::fs::Metadata) -> bool {
    false
}

/// When a project opens: extraction that was interrupted goes back to pending, and anything pending
/// without a live task is queued again. Returns how many were queued.
pub fn resume(
    project_conn: &Connection,
    app_conn: &Connection,
    project: Id<kinds::Project>,
) -> rusqlite::Result<usize> {
    for a in list(project_conn)? {
        // PDFs imported before PDF extraction existed (ADR-0019) are queued now.
        let waiting_pdf = a.extraction == ExtractionState::Unsupported && a.media_type == "application/pdf";
        if a.extraction == ExtractionState::Running || waiting_pdf {
            let _ = set_extraction(
                project_conn,
                &Actor::System,
                "resume",
                a.id,
                ExtractionState::Pending,
                None,
            );
        }
    }
    let live: std::collections::HashSet<String> = {
        let mut st = app_conn.prepare(
            "SELECT json_extract(input, '$.asset_id') FROM tasks
             WHERE kind = ?1 AND state IN ('queued', 'running') AND json_extract(input, '$.project_id') = ?2",
        )?;
        let rows = st.query_map(params![EXTRACT_TASK, project.to_string()], |r| {
            r.get::<_, Option<String>>(0)
        })?;
        rows.filter_map(|r| r.ok().flatten()).collect()
    };
    let mut n = 0;
    for a in list(project_conn)? {
        if a.extraction == ExtractionState::Pending && !live.contains(&a.id.to_string()) {
            crate::tasks::enqueue(
                app_conn,
                &Actor::System,
                "resume",
                NewTask {
                    project_id: Some(project),
                    kind: EXTRACT_TASK,
                    class: ResourceClass::Extract,
                    label: &format!("Extract text from {}", a.name),
                    input: json!({ "project_id": project, "asset_id": a.id }),
                },
            )?;
            n += 1;
        }
    }
    Ok(n)
}

// ---------------------------------------------------------------------------------------------
// Helpers

fn display_name(path: &Path) -> String {
    let n = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    n.chars().filter(|c| !c.is_control()).take(200).collect()
}

/// One kind of file Folio imports: what a student calls it, its extensions and its media type.
/// The one list every other list is made from: the import dialog's filter, the refusal message,
/// and the window's "what can I import" lists (`import.types`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct ImportType {
    pub label: &'static str,
    pub extensions: &'static [&'static str],
    pub media_type: &'static str,
}

/// Every importable type, in the order they are shown. Data tables (CSV, TSV) and LaTeX are read
/// as plain text: every row or line keeps its exact place, and the file keeps its own name and
/// bytes.
pub const IMPORTABLE: &[ImportType] = &[
    ImportType {
        label: "PDF",
        extensions: &["pdf"],
        media_type: "application/pdf",
    },
    ImportType {
        label: "Word",
        extensions: &["docx"],
        media_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    },
    ImportType {
        label: "Word 97-2003",
        extensions: &["doc"],
        media_type: "application/msword",
    },
    ImportType {
        label: "OpenDocument text",
        extensions: &["odt"],
        media_type: "application/vnd.oasis.opendocument.text",
    },
    ImportType {
        label: "Rich Text",
        extensions: &["rtf"],
        media_type: "application/rtf",
    },
    ImportType {
        label: "PowerPoint",
        extensions: &["pptx"],
        media_type: "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    },
    ImportType {
        label: "Excel",
        extensions: &["xlsx"],
        media_type: "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    },
    ImportType {
        label: "EPUB",
        extensions: &["epub"],
        media_type: "application/epub+zip",
    },
    ImportType {
        label: "Web page",
        extensions: &["html", "htm", "xhtml"],
        media_type: "text/html",
    },
    ImportType {
        label: "Text",
        extensions: &["txt", "text"],
        media_type: "text/plain",
    },
    ImportType {
        label: "Markdown",
        extensions: &["md", "markdown"],
        media_type: "text/markdown",
    },
    ImportType {
        label: "Data table",
        extensions: &["csv", "tsv"],
        media_type: "text/plain",
    },
    ImportType {
        label: "LaTeX",
        extensions: &["tex"],
        media_type: "text/plain",
    },
    ImportType {
        label: "JSON",
        extensions: &["json"],
        media_type: "application/json",
    },
    ImportType {
        label: "PNG picture",
        extensions: &["png"],
        media_type: "image/png",
    },
    ImportType {
        label: "JPEG picture",
        extensions: &["jpg", "jpeg"],
        media_type: "image/jpeg",
    },
    ImportType {
        label: "WebP picture",
        extensions: &["webp"],
        media_type: "image/webp",
    },
    ImportType {
        label: "BibTeX",
        extensions: &["bib", "bibtex"],
        media_type: "application/x-bibtex",
    },
    ImportType {
        label: "RIS",
        extensions: &["ris"],
        media_type: "application/x-research-info-systems",
    },
];

/// Every importable extension (for the import dialog's filter).
pub fn importable_extensions() -> Vec<&'static str> {
    IMPORTABLE
        .iter()
        .flat_map(|t| t.extensions.iter().copied())
        .collect()
}

/// What the refusal of an unknown type says: every importable extension, from [`IMPORTABLE`].
pub fn unknown_type_message() -> String {
    let exts: Vec<String> = IMPORTABLE
        .iter()
        .map(|t| format!(".{}", t.extensions[0]))
        .collect();
    let (last, head) = exts.split_last().expect("types");
    format!(
        "Folio cannot read this kind of file yet. It imports {} and {last} files.",
        head.join(", ")
    )
}

/// The media type for an allowed extension, or None.
pub fn media_type_for(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    IMPORTABLE
        .iter()
        .find(|t| t.extensions.contains(&ext.as_str()))
        .map(|t| t.media_type)
}

/// What a file's content must look like for its type.
#[derive(Clone, Copy)]
enum Check {
    /// UTF-8 text.
    Utf8,
    /// A signature at the start of the file (PDF, pictures): `ok` judges the first `len` bytes.
    Magic {
        len: usize,
        ok: fn(&[u8]) -> bool,
        msg: &'static str,
    },
}

impl Check {
    fn for_type(media_type: &str) -> Self {
        match media_type {
            "application/pdf" => Check::Magic {
                len: 5,
                ok: |h| h == b"%PDF-",
                msg: "This file is named .pdf but is not a PDF.",
            },
            "image/png" => Check::Magic {
                len: 8,
                ok: |h| h == b"\x89PNG\r\n\x1a\n",
                msg: "This file is named .png but is not a PNG picture.",
            },
            "image/jpeg" => Check::Magic {
                len: 3,
                ok: |h| h == [0xFF, 0xD8, 0xFF],
                msg: "This file is named .jpg but is not a JPEG picture.",
            },
            "image/webp" => Check::Magic {
                len: 12,
                ok: |h| &h[..4] == b"RIFF" && &h[8..12] == b"WEBP",
                msg: "This file is named .webp but is not a WebP picture.",
            },
            // Word, PowerPoint, Excel and EPUB are ZIP containers; their parts are read only in
            // the limited extractor child.
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            | "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            | "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            | "application/epub+zip"
            | "application/vnd.oasis.opendocument.text" => Check::Magic {
                len: 4,
                ok: |h| h == b"PK\x03\x04",
                msg: "This file's name says it is a Word, PowerPoint, Excel, OpenDocument or EPUB file, but it is not one.",
            },
            // Word 97-2003 is an OLE compound file; its streams are read only in the child.
            "application/msword" => Check::Magic {
                len: 8,
                ok: |h| h == [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1],
                msg: "This file is named .doc but is not a Word 97-2003 document.",
            },
            // Rich Text is 7-bit text that starts with "{\rtf"; its own decoding happens in the
            // child.
            "application/rtf" => Check::Magic {
                len: 5,
                ok: |h| h == b"{\\rtf",
                msg: "This file is named .rtf but is not a Rich Text file.",
            },
            _ => Check::Utf8,
        }
    }
}

/// A reader that checks content as it passes: PDFs and pictures must start with their
/// signature; text must be valid UTF-8 (checked across chunk boundaries). Invalid content fails
/// the read with `InvalidData` and a user-facing reason. Pictures are never decoded here: that
/// happens only in the limited extractor child.
struct Validating<R> {
    inner: R,
    check: Check,
    head: Vec<u8>,
    carry: Vec<u8>,
}

impl<R: Read> Validating<R> {
    fn new(inner: R, check: Check) -> Self {
        Self {
            inner,
            check,
            head: Vec::new(),
            carry: Vec::new(),
        }
    }
    fn invalid(msg: &str) -> std::io::Error {
        std::io::Error::new(std::io::ErrorKind::InvalidData, msg)
    }
}

impl<R: Read> Read for Validating<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        if let Check::Magic { len, ok, msg } = self.check {
            if self.head.len() < len {
                let take = (len - self.head.len()).min(n);
                self.head.extend_from_slice(&buf[..take]);
                if self.head.len() == len && !ok(&self.head) || (n == 0 && self.head.len() < len) {
                    return Err(Self::invalid(msg));
                }
            }
            return Ok(n);
        }
        if n == 0 {
            return if self.carry.is_empty() {
                Ok(0)
            } else {
                Err(Self::invalid(
                    "This file is not UTF-8 text. Save it as UTF-8 and import it again.",
                ))
            };
        }
        self.carry.extend_from_slice(&buf[..n]);
        match std::str::from_utf8(&self.carry) {
            Ok(_) => self.carry.clear(),
            Err(e) if e.error_len().is_none() => {
                // An incomplete character at the end of this chunk: keep it for the next one.
                self.carry = self.carry.split_off(e.valid_up_to());
            }
            Err(_) => {
                return Err(Self::invalid(
                    "This file is not UTF-8 text. Save it as UTF-8 and import it again.",
                ))
            }
        }
        Ok(n)
    }
}

fn emit(
    conn: &Connection,
    actor: &Actor,
    correlation: &str,
    event_type: &str,
    a: &AssetSummary,
) -> rusqlite::Result<()> {
    let ev = EventEnvelope {
        event_id: Id::new(),
        event_type: event_type.to_string(),
        schema_version: 1,
        occurred_at: csm::now_ms(),
        project_id: None,
        record_id: Some(a.id.to_string()),
        revision: Some(a.revision),
        actor: actor.clone(),
        correlation_id: correlation.to_string(),
        causation_id: None,
        payload: serde_json::to_value(a).unwrap_or(Value::Null),
    };
    crate::outbox::write(conn, &ev)?;
    crate::audit::append(conn, "assets", &ev)
}

#[cfg(test)]
mod import_types {
    use super::*;

    #[test]
    fn one_list_makes_the_dialog_filter_the_refusal_and_the_lookup() {
        let exts = importable_extensions();
        let msg = unknown_type_message();
        for t in IMPORTABLE {
            assert!(msg.contains(&format!(".{}", t.extensions[0])), "{msg}");
            for e in t.extensions {
                assert!(exts.contains(e));
                assert_eq!(media_type_for(Path::new(&format!("a.{e}"))), Some(t.media_type));
                assert_eq!(
                    media_type_for(Path::new(&format!("A.{}", e.to_uppercase()))),
                    Some(t.media_type)
                );
            }
        }
        assert_eq!(media_type_for(Path::new("a.exe")), None);
        assert!(msg.ends_with(" and .ris files."));
    }
}

//! `models` domain module (T4.3): the sole owner of model records.
//!
//! A model record names a GGUF file the user chose and what its header says. The file stays where
//! the user keeps it (models are many gigabytes; copying would double the space). Its size and
//! modification time are recorded, so a moved or replaced file is caught before it is loaded.
//!
//! * `model.register` is host-only: the path comes from the native file dialog, and the host reads
//!   the header (`inference::gguf`) before calling it. Registering the same path again refreshes
//!   the record (e.g. after the file was updated).
//! * `model.remove` forgets the record (the file is never touched); the user only.
//! * Which model runs, and at what context, is a session choice made in the host with an admission
//!   check against measured free memory (`admission`); it is not a record.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use std::sync::Arc;

use csm::{
    kinds, Admission, BenchmarkResult, ErrorCode, ErrorEnvelope, Id, MemoryEstimate, ModelFileState,
    ModelSummary, RegisterModel, ResourceClass, Revision,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};
use crate::scheduler::{Job, JobCtx};
use crate::tasks::NewTask;

pub const REGISTER: &str = "model.register";
/// Queue a benchmark of the loaded model (user only).
pub const BENCHMARK: &str = "model.benchmark";
pub const BENCHMARK_TASK: &str = "model.benchmark";
pub const BENCHMARKED: &str = "model.benchmarked";
pub const REMOVE: &str = "model.remove";
pub const REGISTERED: &str = "model.registered";
pub const UPDATED: &str = "model.updated";
pub const REMOVED: &str = "model.removed";

/// Memory always left for the operating system and other programs (Stage 1: 16 GB machine).
pub const RESERVE_BYTES: u64 = 1536 * 1024 * 1024;
/// Context size used for the admission shown in the model list.
pub const DEFAULT_CONTEXT: u64 = 4096;
pub const MIN_CONTEXT: u64 = 256;
pub const MAX_CONTEXT: u64 = 131_072;

pub const MODELS_V1: Migration = Migration {
    version: 6,
    name: "models",
    sql: "
        CREATE TABLE models (
            id                TEXT PRIMARY KEY,
            path              TEXT NOT NULL,
            name              TEXT NOT NULL,
            file_size         INTEGER NOT NULL CHECK (file_size > 0),
            file_mtime_ms     INTEGER NOT NULL,
            architecture      TEXT NOT NULL,
            quantization      TEXT,
            parameters        INTEGER NOT NULL,
            trained_context   INTEGER,
            layers            INTEGER NOT NULL,
            embedding         INTEGER NOT NULL,
            heads             INTEGER NOT NULL,
            heads_kv          INTEGER NOT NULL,
            key_length        INTEGER NOT NULL,
            value_length      INTEGER NOT NULL,
            has_chat_template INTEGER NOT NULL,
            revision          INTEGER NOT NULL CHECK (revision > 0),
            registered_at     INTEGER NOT NULL
        );
        CREATE UNIQUE INDEX models_path ON models (path);
    ",
};

pub const BENCHMARKS_V1: Migration = Migration {
    version: 7,
    name: "model benchmarks",
    sql: "
        CREATE TABLE model_benchmarks (
            task_id         TEXT PRIMARY KEY,
            model_id        TEXT NOT NULL,
            model_revision  INTEGER NOT NULL,
            context         INTEGER NOT NULL,
            threads         INTEGER NOT NULL,
            llama_commit    TEXT NOT NULL,
            runs            INTEGER NOT NULL CHECK (runs > 0),
            prompt_tokens   INTEGER NOT NULL,
            prompt_tps      REAL NOT NULL,
            generated_tokens INTEGER NOT NULL,
            generation_tps  REAL NOT NULL,
            peak_memory     INTEGER,
            measured_at     INTEGER NOT NULL
        );
        CREATE INDEX model_benchmarks_model ON model_benchmarks (model_id, measured_at);
    ",
};

/// A short name for the cartridge label (13 Nov, owner): the model name stays as it is.
pub const NICKNAME_V1: Migration = Migration {
    version: 9,
    name: "model nickname",
    sql: "ALTER TABLE model_appearance ADD COLUMN nickname TEXT;",
};

pub const APPEARANCE_V1: Migration = Migration {
    version: 8,
    name: "model makers and appearance",
    sql: "
        ALTER TABLE models ADD COLUMN organization TEXT;
        ALTER TABLE models ADD COLUMN size_label TEXT;
        CREATE TABLE model_appearance (
            model_id      TEXT PRIMARY KEY REFERENCES models(id),
            display_name  TEXT,
            note          TEXT NOT NULL,
            tags          TEXT NOT NULL,
            color         TEXT NOT NULL,
            default_color TEXT NOT NULL,
            favorite      INTEGER NOT NULL,
            image_sha256  TEXT,
            image_type    TEXT,
            revision      INTEGER NOT NULL CHECK (revision > 0),
            updated_at    INTEGER NOT NULL
        );
        INSERT INTO model_appearance (model_id, note, tags, color, default_color, favorite, revision, updated_at)
            SELECT id, '', '[]', '#22d3ee', '#22d3ee', 0, 1, registered_at FROM models;
    ",
};

/// The standard cartridge colours (name, value). A new model gets one at random.
pub const PALETTE: [(&str, &str); 7] = [
    ("Cyan", "#22d3ee"),
    ("Violet", "#8b5cf6"),
    ("Orange", "#f97316"),
    ("Green", "#22c55e"),
    ("Blue", "#3b82f6"),
    ("Pink", "#f472b6"),
    ("Grey", "#6b7280"),
];

/// A random index from an ID's random bits (UUIDv7 carries 74 of them).
fn pick(id: Id<kinds::ModelProfile>, n: usize) -> usize {
    let s = id.to_string();
    let tail = &s[s.len().saturating_sub(8)..];
    usize::from_str_radix(tail, 16).unwrap_or(0) % n.max(1)
}

pub const SET_APPEARANCE: &str = "model.appearance.set";
pub const RESET_APPEARANCE: &str = "model.appearance.reset";
/// Host-only: the label picture, after the host checked the file the user chose.
pub const SET_IMAGE: &str = "model.appearance.image";
pub const APPEARANCE_CHANGED: &str = "model.appearance_changed";

pub const MAX_NOTE: usize = 500;
pub const MAX_TAGS: usize = 12;
pub const MAX_TAG: usize = 24;
pub const MAX_DISPLAY_NAME: usize = 80;
/// Longest cartridge nickname (it is printed large on the label).
pub const MAX_NICKNAME: usize = 24;

pub fn appearance(
    conn: &Connection,
    id: Id<kinds::ModelProfile>,
) -> rusqlite::Result<Option<csm::ModelAppearance>> {
    conn.query_row(
        "SELECT display_name, note, tags, color, default_color, favorite, image_sha256, revision, nickname
         FROM model_appearance WHERE model_id = ?1",
        [id.to_string()],
        |r| {
            let tags: String = r.get(2)?;
            Ok(csm::ModelAppearance {
                display_name: r.get(0)?,
                note: r.get(1)?,
                tags: serde_json::from_str(&tags).unwrap_or_default(),
                color: r.get(3)?,
                default_color: r.get(4)?,
                favorite: r.get::<_, i64>(5)? != 0,
                image_sha256: r.get(6)?,
                revision: Revision(r.get(7)?),
                nickname: r.get(8)?,
            })
        },
    )
    .optional()
}

/// The label picture's stored hash and media type.
pub fn image_of(
    conn: &Connection,
    id: Id<kinds::ModelProfile>,
) -> rusqlite::Result<Option<(String, String)>> {
    conn.query_row(
        "SELECT image_sha256, image_type FROM model_appearance WHERE model_id = ?1 AND image_sha256 IS NOT NULL",
        [id.to_string()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

fn is_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Validate and normalise an edit (trimmed; tags de-duplicated, case-insensitively).
pub fn check_appearance(a: &csm::SetModelAppearance) -> Result<csm::SetModelAppearance, String> {
    let display_name = a
        .display_name
        .as_ref()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    if display_name
        .as_ref()
        .is_some_and(|n| n.chars().count() > MAX_DISPLAY_NAME)
    {
        return Err(format!("Keep the name under {MAX_DISPLAY_NAME} characters."));
    }
    let nickname = a
        .nickname
        .as_ref()
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    if nickname
        .as_ref()
        .is_some_and(|n| n.chars().count() > MAX_NICKNAME)
    {
        return Err(format!(
            "Keep the nickname under {MAX_NICKNAME} characters (it has to fit the cartridge)."
        ));
    }
    let note = a.note.trim().to_string();
    if note.chars().count() > MAX_NOTE {
        return Err(format!("Keep the summary under {MAX_NOTE} characters."));
    }
    let mut tags: Vec<String> = Vec::new();
    for t in &a.tags {
        let t = t.trim();
        if t.is_empty() {
            continue;
        }
        if t.chars().count() > MAX_TAG {
            return Err(format!("Keep each tag under {MAX_TAG} characters."));
        }
        if !tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
            tags.push(t.to_string());
        }
    }
    if tags.len() > MAX_TAGS {
        return Err(format!("Use at most {MAX_TAGS} tags."));
    }
    let color = a.color.trim().to_ascii_lowercase();
    if !is_color(&color) {
        return Err("Choose a color like #22d3ee.".into());
    }
    Ok(csm::SetModelAppearance {
        display_name,
        nickname,
        note,
        tags,
        color,
        favorite: a.favorite,
        remove_image: a.remove_image,
    })
}

fn appearance_target(
    ctx: &HandlerCtx<'_>,
) -> Result<(Id<kinds::ModelProfile>, csm::ModelAppearance), ErrorEnvelope> {
    let t = ctx
        .target()
        .cloned()
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which model."))?;
    let id: Id<kinds::ModelProfile> = Id::parse(&t.record_id)
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "That is not a model."))?;
    let a = appearance(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the model."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That model is not registered."))?;
    if let Some(rev) = t.expected_revision {
        if rev != a.revision {
            return Err(ctx.error(
                ErrorCode::ConflictStaleRevision,
                "This model's details changed since you opened them. Nothing was saved; reopen to see the latest.",
            ));
        }
    }
    Ok((id, a))
}

fn appearance_saved(ctx: &mut HandlerCtx<'_>, id: Id<kinds::ModelProfile>) -> Result<Value, ErrorEnvelope> {
    let a = appearance(ctx.tx(), id)
        .ok()
        .flatten()
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "The change was not saved."))?;
    let body = json!({ "model_id": id, "appearance": a });
    ctx.emit(
        APPEARANCE_CHANGED,
        Some(id.to_string()),
        Some(a.revision),
        body.clone(),
    );
    Ok(body)
}

fn set_appearance(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::SetModelAppearance = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The details were incomplete. Nothing was saved.",
        )
    })?;
    let p = check_appearance(&p)
        .map_err(|m| ctx.error(ErrorCode::ValidationPayload, &format!("{m} Nothing was saved.")))?;
    let (id, _) = appearance_target(ctx)?;
    let tags =
        serde_json::to_string(&p.tags).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "UPDATE model_appearance SET display_name = ?1, note = ?2, tags = ?3, color = ?4, favorite = ?5,
                image_sha256 = CASE WHEN ?6 THEN NULL ELSE image_sha256 END,
                image_type = CASE WHEN ?6 THEN NULL ELSE image_type END,
                revision = revision + 1, updated_at = ?7, nickname = ?9
             WHERE model_id = ?8",
            params![
                p.display_name,
                p.note,
                tags,
                p.color,
                i64::from(p.favorite),
                p.remove_image,
                csm::now_ms(),
                id.to_string(),
                p.nickname
            ],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not save the details. Nothing was saved.",
            )
        })?;
    appearance_saved(ctx, id)
}

/// Back to what the file says and the first colour (the favourite star is kept).
fn reset_appearance(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let (id, _) = appearance_target(ctx)?;
    ctx.tx()
        .execute(
            "UPDATE model_appearance SET display_name = NULL, nickname = NULL, note = '', tags = '[]', color = default_color,
                image_sha256 = NULL, image_type = NULL, revision = revision + 1, updated_at = ?1
             WHERE model_id = ?2",
            params![csm::now_ms(), id.to_string()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not reset the details. Nothing was changed.",
            )
        })?;
    appearance_saved(ctx, id)
}

/// Host-only: record the picture the host stored (`{sha256, media_type}`).
fn set_image(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let sha = payload["sha256"].as_str().unwrap_or("");
    let ty = payload["media_type"].as_str().unwrap_or("");
    if sha.len() != 64
        || !sha.bytes().all(|b| b.is_ascii_hexdigit())
        || !["image/png", "image/jpeg", "image/webp"].contains(&ty)
    {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That picture could not be used."));
    }
    let (id, _) = appearance_target(ctx)?;
    ctx.tx()
        .execute(
            "UPDATE model_appearance SET image_sha256 = ?1, image_type = ?2, revision = revision + 1, updated_at = ?3 WHERE model_id = ?4",
            params![sha, ty, csm::now_ms(), id.to_string()],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save the picture."))?;
    appearance_saved(ctx, id)
}

pub fn grant(policy: &mut Policy) {
    policy.grant(SET_APPEARANCE, &[ActorClass::User]);
    policy.grant(RESET_APPEARANCE, &[ActorClass::User]);
    policy.grant(SET_IMAGE, &[ActorClass::User]);
    policy.grant(BENCHMARK, &[ActorClass::User]);
    policy.grant(REGISTER, &[ActorClass::User]);
    policy.grant(REMOVE, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: REGISTER,
        scope: Scope::App,
        handler: register_model,
    });
    core.register(CommandSpec {
        command_type: REMOVE,
        scope: Scope::App,
        handler: remove_model,
    });
    for (command_type, handler) in [
        (SET_APPEARANCE, set_appearance as crate::pipeline::Handler),
        (RESET_APPEARANCE, reset_appearance),
        (SET_IMAGE, set_image),
    ] {
        core.register(CommandSpec {
            command_type,
            scope: Scope::App,
            handler,
        });
    }
    core.register(CommandSpec {
        command_type: BENCHMARK,
        scope: Scope::App,
        handler: benchmark_model,
    });
}

/// What the runtime needs to size and start a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRecord {
    pub summary: ModelSummary,
    pub file_mtime_ms: i64,
    pub layers: u64,
    pub heads_kv: u64,
    pub key_length: u64,
    pub value_length: u64,
}

const COLUMNS: &str = "id, path, name, file_size, file_mtime_ms, architecture, quantization, parameters,
    trained_context, layers, heads_kv, key_length, value_length, has_chat_template, revision, registered_at,
    organization, size_label";

fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ModelRecord> {
    let id: String = r.get(0)?;
    let path: String = r.get(1)?;
    let id = Id::parse(&id).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })?;
    let file_name = std::path::Path::new(&path)
        .file_name()
        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let file_size: u64 = r.get(3)?;
    let file_mtime_ms: i64 = r.get(4)?;
    let file_state = file_state(&path, file_size, file_mtime_ms);
    Ok(ModelRecord {
        summary: ModelSummary {
            id,
            name: r.get(2)?,
            file_name,
            path,
            organization: r.get(16)?,
            size_label: r.get(17)?,
            file_size,
            architecture: r.get(5)?,
            quantization: r.get(6)?,
            parameters: r.get(7)?,
            trained_context: r.get(8)?,
            has_chat_template: r.get::<_, i64>(13)? != 0,
            revision: Revision(r.get(14)?),
            registered_at: r.get(15)?,
            file_state,
        },
        file_mtime_ms,
        layers: r.get(9)?,
        heads_kv: r.get(10)?,
        key_length: r.get(11)?,
        value_length: r.get(12)?,
    })
}

/// Modification time in milliseconds, as recorded at registration.
pub fn mtime_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub fn file_state(path: &str, size: u64, mtime: i64) -> ModelFileState {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() && m.len() == size && mtime_ms(&m) == mtime => ModelFileState::Present,
        Ok(m) if m.is_file() => ModelFileState::Changed,
        _ => ModelFileState::Missing,
    }
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<ModelRecord>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM models ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows = st.query_map([], row)?;
    rows.collect()
}

pub fn get(conn: &Connection, id: Id<kinds::ModelProfile>) -> rusqlite::Result<Option<ModelRecord>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM models WHERE id = ?1"),
        [id.to_string()],
        row,
    )
    .optional()
}

/// Memory needed at `context` tokens (same formula as `inference::gguf::estimate`, from the
/// recorded header values).
pub fn estimate(m: &ModelRecord, context: u64) -> MemoryEstimate {
    let kv_width = m
        .heads_kv
        .saturating_mul(m.key_length.saturating_add(m.value_length));
    let kv = m
        .layers
        .saturating_mul(context)
        .saturating_mul(kv_width)
        .saturating_mul(2);
    let overhead = (256u64 * 1024 * 1024).saturating_add(m.summary.file_size / 20);
    MemoryEstimate {
        context,
        weights_bytes: m.summary.file_size,
        kv_cache_bytes: kv,
        overhead_bytes: overhead,
        total_bytes: m.summary.file_size.saturating_add(kv).saturating_add(overhead),
    }
}

/// Does the model fit in memory free right now, leaving the reserve?
pub fn admission(m: &ModelRecord, context: u64, available_bytes: u64) -> Admission {
    let estimate = estimate(m, context);
    Admission {
        estimate,
        available_bytes,
        reserve_bytes: RESERVE_BYTES,
        fits: estimate.total_bytes.saturating_add(RESERVE_BYTES) <= available_bytes,
    }
}

fn register_model(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RegisterModel = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The model details were incomplete. Nothing was registered.",
        )
    })?;
    if p.path.is_empty() || p.file_size == 0 || p.layers == 0 || p.embedding == 0 {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That model file is incomplete. Nothing was registered.",
        ));
    }
    let name = p.name.trim();
    let name: String = if name.is_empty() {
        "Unnamed model".into()
    } else {
        name.chars().take(200).collect()
    };
    let existing: Option<(String, u64)> = ctx
        .tx()
        .query_row(
            "SELECT id, revision FROM models WHERE path = ?1",
            [&p.path],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not read the model list. Nothing was registered.",
            )
        })?;
    let (id, revision, event) = match existing {
        Some((id, rev)) => (id, rev + 1, UPDATED),
        None => (Id::<kinds::ModelProfile>::new().to_string(), 1, REGISTERED),
    };
    ctx.tx()
        .execute(
            "INSERT INTO models (id, path, name, file_size, file_mtime_ms, architecture, quantization, parameters,
                trained_context, layers, embedding, heads, heads_kv, key_length, value_length, has_chat_template,
                revision, registered_at, organization, size_label)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
             ON CONFLICT (id) DO UPDATE SET name = excluded.name, file_size = excluded.file_size,
                file_mtime_ms = excluded.file_mtime_ms, architecture = excluded.architecture,
                quantization = excluded.quantization, parameters = excluded.parameters,
                trained_context = excluded.trained_context, layers = excluded.layers,
                embedding = excluded.embedding, heads = excluded.heads, heads_kv = excluded.heads_kv,
                key_length = excluded.key_length, value_length = excluded.value_length,
                has_chat_template = excluded.has_chat_template, revision = excluded.revision,
                organization = excluded.organization, size_label = excluded.size_label",
            params![
                id,
                p.path,
                name,
                p.file_size,
                p.file_mtime_ms,
                p.architecture,
                p.quantization,
                p.parameters,
                p.trained_context,
                p.layers,
                p.embedding,
                p.heads,
                p.heads_kv,
                p.key_length,
                p.value_length,
                i64::from(p.has_chat_template),
                revision,
                csm::now_ms(),
                p.organization,
                p.size_label
            ],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save the model. Nothing was registered."))?;
    let id = Id::parse(&id).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Bad model id."))?;
    if event == REGISTERED {
        let color = PALETTE[pick(id, PALETTE.len())].1;
        ctx.tx()
            .execute(
                "INSERT OR IGNORE INTO model_appearance (model_id, note, tags, color, default_color, favorite, revision, updated_at)
                 VALUES (?1, '', '[]', ?2, ?2, 0, 1, ?3)",
                params![id.to_string(), color, csm::now_ms()],
            )
            .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save the model. Nothing was registered."))?;
    }
    let m = get(ctx.tx(), id)
        .ok()
        .flatten()
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "The model was not saved."))?;
    let body =
        serde_json::to_value(&m.summary).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(
        event,
        Some(id.to_string()),
        Some(m.summary.revision),
        body.clone(),
    );
    Ok(body)
}

fn remove_model(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let Some(t) = ctx.target().cloned() else {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Say which model to remove. Nothing was changed.",
        ));
    };
    let id: Id<kinds::ModelProfile> = Id::parse(&t.record_id).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "That is not a model. Nothing was changed.",
        )
    })?;
    let m = get(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the model list."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That model is not registered."))?;
    match t.expected_revision {
        Some(r) if r == m.summary.revision => {}
        Some(_) => return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This model was changed since you last saw it. Nothing was changed; reload to see the latest.",
        )),
        None => {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "Removing a model needs the revision you last saw. Nothing was changed.",
            ))
        }
    }
    ctx.tx()
        .execute(
            "DELETE FROM model_appearance WHERE model_id = ?1",
            [id.to_string()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not remove the model. Nothing was changed.",
            )
        })?;
    ctx.tx()
        .execute(
            "DELETE FROM model_benchmarks WHERE model_id = ?1",
            [id.to_string()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not remove the model. Nothing was changed.",
            )
        })?;
    ctx.tx()
        .execute("DELETE FROM models WHERE id = ?1", [id.to_string()])
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not remove the model. Nothing was changed.",
            )
        })?;
    ctx.emit(
        REMOVED,
        Some(id.to_string()),
        Some(m.summary.revision),
        json!({"id": id, "name": m.summary.name}),
    );
    Ok(json!({"id": id}))
}

// ---------------------------------------------------------------------------------------------
// Benchmarks (T4.5)

/// What a benchmark measured. Supplied by the shell, which owns the model server.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub context: u64,
    pub threads: u32,
    pub llama_commit: String,
    pub runs: u32,
    pub prompt_tokens: u64,
    pub prompt_tps: f64,
    pub generated_tokens: u64,
    pub generation_tps: f64,
    pub peak_memory_bytes: Option<u64>,
}

/// Runs a benchmark of `model` on the loaded server, reporting progress through the context.
pub type Benchmarker =
    Arc<dyn Fn(&JobCtx<'_>, &ModelRecord) -> Result<Measured, crate::scheduler::JobFailure> + Send + Sync>;

pub fn latest_benchmark(conn: &Connection, m: &ModelSummary) -> rusqlite::Result<Option<BenchmarkResult>> {
    conn.query_row(
        "SELECT model_id, model_revision, context, threads, llama_commit, runs, prompt_tokens, prompt_tps,
                generated_tokens, generation_tps, peak_memory, measured_at
         FROM model_benchmarks WHERE model_id = ?1 AND model_revision = ?2
         ORDER BY measured_at DESC, task_id DESC LIMIT 1",
        params![m.id.to_string(), m.revision.0],
        |r| {
            Ok(BenchmarkResult {
                model_id: m.id,
                model_revision: Revision(r.get(1)?),
                context: r.get(2)?,
                threads: r.get(3)?,
                llama_commit: r.get(4)?,
                runs: r.get(5)?,
                prompt_tokens: r.get(6)?,
                prompt_tokens_per_second: r.get(7)?,
                generated_tokens: r.get(8)?,
                generation_tokens_per_second: r.get(9)?,
                peak_memory_bytes: r.get(10)?,
                measured_at: r.get(11)?,
            })
        },
    )
    .optional()
}

fn benchmark_model(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let Some(t) = ctx.target().cloned() else {
        return Err(ctx.error(ErrorCode::ValidationPayload, "Say which model to benchmark."));
    };
    let id: Id<kinds::ModelProfile> = Id::parse(&t.record_id)
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "That is not a model."))?;
    let m = get(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the model list."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That model is not registered."))?;
    let actor = ctx.actor().clone();
    let task = crate::tasks::enqueue(
        ctx.tx(),
        &actor,
        "benchmark",
        NewTask {
            project_id: None,
            kind: BENCHMARK_TASK,
            class: ResourceClass::Inference,
            label: &format!("Benchmark {}", m.summary.name),
            input: json!({ "model_id": id, "model_revision": m.summary.revision }),
        },
    )
    .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not queue the benchmark."))?;
    Ok(json!({ "task": task }))
}

fn benchmark_job(
    ctx: &JobCtx<'_>,
    input: &Value,
    bench: &Benchmarker,
) -> Result<Value, crate::scheduler::JobFailure> {
    use crate::scheduler::JobFailure;
    let fail = |m: &str| JobFailure::Failed(m.to_string());
    let id: Id<kinds::ModelProfile> = input["model_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("Incomplete request."))?;
    let conn = storage::connect(
        &ctx.data_root().join("app.sqlite"),
        crate::migrations::APP_DB_VERSION,
    )
    .map_err(|_| fail("Folio's database could not be opened."))?;
    let m = get(&conn, id)
        .map_err(|_| fail("Could not read the model list."))?
        .ok_or_else(|| fail("The model is no longer registered."))?;
    if input["model_revision"].as_u64() != Some(m.summary.revision.0) {
        return Err(fail(
            "The model was registered again since this benchmark was queued; queue it again.",
        ));
    }
    let r = bench(ctx, &m)?;
    let now = csm::now_ms();
    conn.execute(
        "INSERT INTO model_benchmarks (task_id, model_id, model_revision, context, threads, llama_commit, runs,
            prompt_tokens, prompt_tps, generated_tokens, generation_tps, peak_memory, measured_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            ctx.task.id.to_string(),
            id.to_string(),
            m.summary.revision.0,
            r.context,
            r.threads,
            r.llama_commit,
            r.runs,
            r.prompt_tokens,
            r.prompt_tps,
            r.generated_tokens,
            r.generation_tps,
            r.peak_memory_bytes,
            now
        ],
    )
    .map_err(|_| fail("Could not save the benchmark."))?;
    let result = latest_benchmark(&conn, &m.summary)
        .ok()
        .flatten()
        .ok_or_else(|| fail("The benchmark was not saved."))?;
    let payload = serde_json::to_value(&result).unwrap_or(Value::Null);
    let ev = csm::EventEnvelope {
        event_id: Id::new(),
        event_type: BENCHMARKED.to_string(),
        schema_version: 1,
        occurred_at: now,
        project_id: None,
        record_id: Some(id.to_string()),
        revision: Some(m.summary.revision),
        actor: csm::Actor::System,
        correlation_id: ctx.task.id.to_string(),
        causation_id: None,
        payload: payload.clone(),
    };
    crate::outbox::write(&conn, &ev).map_err(|_| fail("Could not record the benchmark event."))?;
    crate::audit::append(&conn, "models", &ev).map_err(|_| fail("Could not audit the benchmark."))?;
    ctx.changed();
    Ok(payload)
}

/// The benchmark job, with the shell's way of measuring.
pub fn jobs(bench: Benchmarker) -> Vec<(&'static str, Job)> {
    vec![(
        BENCHMARK_TASK,
        Arc::new(move |ctx: &JobCtx<'_>, input: &Value| benchmark_job(ctx, input, &bench)) as Job,
    )]
}

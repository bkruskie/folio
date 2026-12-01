//! `settings` domain module (T1.12): the sole owner of app settings.
//!
//! Lives in the app database. Writes go only through the command pipeline
//! (`settings.appearance.set`, granted to the user only); reads go through [`appearance`].
//! Every save increments the revision and emits `settings.appearance.changed`.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    AppearanceSettings, BackupSettings, ErrorCode, ErrorEnvelope, ModelRoles, ModelRolesView, Revision,
    SetAppearance, SetBackupSettings, SetNetwork,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const SET_APPEARANCE: &str = "settings.appearance.set";
pub const SET_BACKUPS: &str = "settings.backups.set";
pub const SET_NETWORK: &str = "settings.network.set";
const KEY_BACKUPS: &str = "backups";
const KEY_NETWORK: &str = "network";
pub const APPEARANCE_CHANGED: &str = "settings.appearance.changed";
const KEY_APPEARANCE: &str = "appearance";
pub const SET_MODEL_ROLES: &str = "settings.model_roles.set";
pub const MODEL_ROLES_CHANGED: &str = "settings.model_roles.changed";
const KEY_MODEL_ROLES: &str = "model_roles";

/// App-database migration, appended after the core migrations.
pub const SETTINGS_V1: Migration = Migration {
    version: 2,
    name: "settings",
    sql: "
        CREATE TABLE settings (
            key        TEXT PRIMARY KEY,
            value      TEXT NOT NULL,
            revision   INTEGER NOT NULL CHECK (revision > 0),
            updated_at INTEGER NOT NULL
        );
    ",
};

/// Grant settings commands. Only the user may change settings: never agents or capabilities.
pub fn grant(policy: &mut Policy) {
    policy.grant(SET_APPEARANCE, &[ActorClass::User]);
    policy.grant(SET_BACKUPS, &[ActorClass::User]);
    policy.grant(SET_NETWORK, &[ActorClass::User]);
    policy.grant(SET_MODEL_ROLES, &[ActorClass::User]);
}

/// Register the settings commands with the core.
pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: SET_APPEARANCE,
        scope: Scope::App,
        handler: set_appearance,
    })
    .register(CommandSpec {
        command_type: SET_BACKUPS,
        scope: Scope::App,
        handler: set_backups,
    })
    .register(CommandSpec {
        command_type: SET_NETWORK,
        scope: Scope::App,
        handler: set_network,
    });
    core.register(CommandSpec {
        command_type: SET_MODEL_ROLES,
        scope: Scope::App,
        handler: set_model_roles,
    });
}

/// Which local model does which job (writing/research, reasoning, vision, embeddings).
/// Unassigned roles stay empty; revision 0 if never saved.
pub fn model_roles(conn: &Connection) -> Result<ModelRolesView, ErrorEnvelope> {
    let row: Option<(String, u64)> = conn
        .query_row(
            "SELECT value, revision FROM settings WHERE key = ?1",
            [KEY_MODEL_ROLES],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read settings.", "settings"))?;
    match row {
        None => Ok(ModelRolesView {
            roles: ModelRoles::default(),
            revision: Revision(0),
        }),
        Some((value, revision)) => Ok(ModelRolesView {
            roles: serde_json::from_str(&value).map_err(|_| {
                ErrorEnvelope::new(
                    ErrorCode::StorageCorrupt,
                    "Saved model roles could not be read.",
                    "settings",
                )
            })?,
            revision: Revision(revision),
        }),
    }
}

fn set_model_roles(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let wanted: ModelRoles = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The model roles were not understood. Nothing was changed.",
        )
    })?;
    for r in [
        &wanted.writing,
        &wanted.reasoning,
        &wanted.vision,
        &wanted.embeddings,
    ]
    .into_iter()
    .flatten()
    {
        if (r.backend != csm::BackendKind::BuiltIn && r.model.trim().is_empty())
            || r.model.chars().count() > 300
            || r.port == Some(0)
        {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "Each assigned role needs a model name and, if given, a port. Nothing was changed.",
            ));
        }
    }
    let expected = match ctx.target() {
        Some(t) if t.record_id == KEY_MODEL_ROLES => t.expected_revision,
        _ => None,
    };
    let current = model_roles(ctx.tx())?;
    if expected != Some(current.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "Model roles were changed elsewhere since you opened them. Nothing was changed.",
        ));
    }
    let next = Revision(current.revision.0 + 1);
    let value = serde_json::to_string(&wanted)
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not encode settings."))?;
    ctx.tx()
        .execute(
            "INSERT INTO settings (key, value, revision, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, revision = excluded.revision,
                                             updated_at = excluded.updated_at",
            params![KEY_MODEL_ROLES, value, next.0, csm::now_ms()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not save settings. Nothing was changed.",
            )
        })?;
    let body = serde_json::to_value(ModelRolesView {
        roles: wanted,
        revision: next,
    })
    .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not encode settings."))?;
    ctx.emit(
        MODEL_ROLES_CHANGED,
        Some(KEY_MODEL_ROLES.to_string()),
        Some(next),
        body.clone(),
    );
    Ok(body)
}

/// Current appearance settings; the defaults (revision 0) if never saved.
/// A stored value that no longer parses is reported as corrupt rather than silently reset.
pub fn appearance(conn: &Connection) -> Result<AppearanceSettings, ErrorEnvelope> {
    let row: Option<(String, u64)> = conn
        .query_row(
            "SELECT value, revision FROM settings WHERE key = ?1",
            [KEY_APPEARANCE],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read settings.", "settings"))?;
    match row {
        None => Ok(AppearanceSettings {
            theme: Default::default(),
            motion: Default::default(),
            revision: Revision(0),
        }),
        Some((value, revision)) => {
            let saved: SetAppearance = serde_json::from_str(&value).map_err(|_| {
                ErrorEnvelope::new(
                    ErrorCode::StorageCorrupt,
                    "Saved appearance settings could not be read.",
                    "settings",
                )
            })?;
            Ok(AppearanceSettings {
                theme: saved.theme,
                motion: saved.motion,
                revision: Revision(revision),
            })
        }
    }
}

fn set_appearance(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let wanted: SetAppearance = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Appearance needs a theme (system, dark, light) and a motion level (system, full, reduced, off). Nothing was changed.",
        )
    })?;
    let expected = match ctx.target() {
        Some(t) if t.record_id == KEY_APPEARANCE => t.expected_revision,
        _ => None,
    };
    let Some(expected) = expected else {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Saving settings needs the target \"appearance\" and the revision you last saw. Nothing was changed.",
        ));
    };
    let current = appearance(ctx.tx())?;
    if current.revision != expected {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "Settings were changed elsewhere since you opened them. Nothing was changed; reload to see the latest.",
        ));
    }
    let next = Revision(current.revision.0 + 1);
    let value = serde_json::to_string(&wanted)
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not encode settings."))?;
    ctx.tx()
        .execute(
            "INSERT INTO settings (key, value, revision, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, revision = excluded.revision,
                                             updated_at = excluded.updated_at",
            params![KEY_APPEARANCE, value, next.0, csm::now_ms()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not save settings. Nothing was changed.",
            )
        })?;
    let saved = AppearanceSettings {
        theme: wanted.theme,
        motion: wanted.motion,
        revision: next,
    };
    let body = serde_json::to_value(saved)
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not encode settings."))?;
    ctx.emit(
        APPEARANCE_CHANGED,
        Some(KEY_APPEARANCE.to_string()),
        Some(next),
        body.clone(),
    );
    Ok(json!(body))
}

// ---------------------------------------------------------------------------------------------
// Backups and network isolation: same pattern (one JSON value per key, a revision, stale writes
// refused).

fn stored<T: serde::de::DeserializeOwned>(
    conn: &Connection,
    key: &str,
) -> Result<Option<(T, u64)>, ErrorEnvelope> {
    let row: Option<(String, u64)> = conn
        .query_row(
            "SELECT value, revision FROM settings WHERE key = ?1",
            [key],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read settings.", "settings"))?;
    match row {
        None => Ok(None),
        Some((v, rev)) => serde_json::from_str(&v).map(|t| Some((t, rev))).map_err(|_| {
            ErrorEnvelope::new(
                ErrorCode::StorageCorrupt,
                "Saved settings could not be read.",
                "settings",
            )
        }),
    }
}

/// Backup settings; the defaults (on, daily, keep 7) at revision 0 if never saved.
pub fn backups(conn: &Connection) -> Result<BackupSettings, ErrorEnvelope> {
    Ok(match stored::<SetBackupSettings>(conn, KEY_BACKUPS)? {
        None => BackupSettings {
            enabled: true,
            interval_hours: 24,
            keep: 7,
            revision: Revision(0),
        },
        Some((s, rev)) => BackupSettings {
            enabled: s.enabled,
            interval_hours: s.interval_hours,
            keep: s.keep,
            revision: Revision(rev),
        },
    })
}

/// Strict network isolation (on unless the student turned it off) and its revision.
pub fn network(conn: &Connection) -> Result<(bool, Revision), ErrorEnvelope> {
    Ok(match stored::<SetNetwork>(conn, KEY_NETWORK)? {
        None => (true, Revision(0)),
        Some((s, rev)) => (s.strict_isolation, Revision(rev)),
    })
}

fn save(
    ctx: &mut HandlerCtx<'_>,
    key: &str,
    current: Revision,
    value: &impl serde::Serialize,
    event: &str,
) -> Result<Revision, ErrorEnvelope> {
    let expected = match ctx.target() {
        Some(t) if t.record_id == key => t.expected_revision,
        _ => None,
    };
    if expected != Some(current) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "Settings were changed elsewhere since you opened them. Nothing was changed; reload to see the latest.",
        ));
    }
    let next = Revision(current.0 + 1);
    let v = serde_json::to_string(value).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.tx()
        .execute(
            "INSERT INTO settings (key, value, revision, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value, revision = excluded.revision,
                                             updated_at = excluded.updated_at",
            params![key, v, next.0, csm::now_ms()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not save settings. Nothing was changed.",
            )
        })?;
    let body = serde_json::to_value(value).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(event, Some(key.to_string()), Some(next), body);
    Ok(next)
}

fn set_backups(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetBackupSettings = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Backups need on/off, an interval in hours and how many to keep. Nothing was changed.",
        )
    })?;
    if !(1..=720).contains(&p.interval_hours) || !(1..=100).contains(&p.keep) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Back up every 1 to 720 hours and keep 1 to 100 backups. Nothing was changed.",
        ));
    }
    let cur = backups(ctx.tx())?;
    let rev = save(ctx, KEY_BACKUPS, cur.revision, &p, "settings.backups.changed")?;
    Ok(json!(BackupSettings {
        enabled: p.enabled,
        interval_hours: p.interval_hours,
        keep: p.keep,
        revision: rev
    }))
}

fn set_network(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetNetwork = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Say whether strict isolation is on. Nothing was changed.",
        )
    })?;
    let (_, cur) = network(ctx.tx())?;
    let rev = save(ctx, KEY_NETWORK, cur, &p, "settings.network.changed")?;
    Ok(json!({ "strict_isolation": p.strict_isolation, "revision": rev }))
}

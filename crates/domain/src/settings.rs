//! `settings` domain module (T1.12): the sole owner of app settings.
//!
//! Lives in the app database. Writes go only through the command pipeline
//! (`settings.appearance.set`, granted to the user only); reads go through [`appearance`].
//! Every save increments the revision and emits `settings.appearance.changed`.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{AppearanceSettings, ErrorCode, ErrorEnvelope, Revision, SetAppearance};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const SET_APPEARANCE: &str = "settings.appearance.set";
pub const APPEARANCE_CHANGED: &str = "settings.appearance.changed";
const KEY_APPEARANCE: &str = "appearance";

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
}

/// Register the settings commands with the core.
pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: SET_APPEARANCE,
        scope: Scope::App,
        handler: set_appearance,
    });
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

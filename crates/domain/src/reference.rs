//! `reference`: the Reference panel's records (ADR-0051). The only writer of `reference_packs`
//! (app database) and `reference_spelling` (project database).
//!
//! * **Packs** are installed by the host after it has verified them (`reference.pack.install`,
//!   host-only: the file comes from the native file dialog, never the window) and removed by the
//!   student (`reference.pack.remove`). The record names the pack, its licence and fingerprint,
//!   and the file's name only (never a folder).
//! * **Online look-ups** (`reference.online.open`) are the student's request to open a word in an
//!   online service, or a pack's download page, in their own browser. Folio itself connects to
//!   nothing; strict network isolation refuses the request, and every request is recorded.
//! * **Spelling** (`reference.pack.spelling`): per paper, the student may let an installed
//!   dictionary pack's words count as known to the spelling check (so recent words and slang a
//!   paper studies are not flagged). Off unless turned on.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, ErrorCode, ErrorEnvelope, Id, OpenOnline, PackKind, PackView, SetPackSpelling, WritingCategory,
    WritingReport,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Host-only: record a pack the host has verified and placed. Payload: `{ view, file }`.
pub const PACK_INSTALL: &str = "reference.pack.install";
/// Student: remove an installed pack (target: the pack id).
pub const PACK_REMOVE: &str = "reference.pack.remove";
/// Student: open a word (or a pack's download page) in an online service, in the browser.
pub const ONLINE_OPEN: &str = "reference.online.open";
/// Student: use a dictionary pack's words in this paper's spelling check (target: document).
pub const SPELLING_SET: &str = "reference.pack.spelling";

/// App-database migration (12 on this branch): installed packs.
pub const PACKS_APP_V1: Migration = Migration {
    version: 12,
    name: "reference_packs",
    sql: "
        CREATE TABLE reference_packs (
            id           TEXT PRIMARY KEY,
            kind         TEXT NOT NULL CHECK (kind IN ('dictionary','encyclopedia')),
            view         TEXT NOT NULL,
            file         TEXT NOT NULL,
            fingerprint  TEXT NOT NULL,
            installed_at INTEGER NOT NULL,
            removed_at   INTEGER
        );
    ",
};

/// Project-database migration (28 on this branch): packs used by a paper's spelling check.
pub const SPELLING_V1: Migration = Migration {
    version: 28,
    name: "reference_spelling",
    sql: "
        CREATE TABLE reference_spelling (
            document_id TEXT NOT NULL REFERENCES documents (id),
            pack_id     TEXT NOT NULL,
            used        INTEGER NOT NULL CHECK (used IN (0, 1)),
            at          INTEGER NOT NULL,
            PRIMARY KEY (document_id, pack_id)
        );
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [PACK_INSTALL, PACK_REMOVE, ONLINE_OPEN, SPELLING_SET] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    for (command_type, scope, handler) in [
        (PACK_INSTALL, Scope::App, install as crate::pipeline::Handler),
        (PACK_REMOVE, Scope::App, remove),
        (ONLINE_OPEN, Scope::App, online),
        (SPELLING_SET, Scope::Project, spelling),
    ] {
        core.register(CommandSpec {
            command_type,
            scope,
            handler,
        });
    }
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "reference record write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save that. Nothing was changed.",
    )
}

fn valid_pack_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
}

fn kind_str(k: PackKind) -> &'static str {
    match k {
        PackKind::Dictionary => "dictionary",
        PackKind::Encyclopedia => "encyclopedia",
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    view: PackView,
    file: String,
}

fn install(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: Install =
        serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "That pack was not understood."))?;
    let v = &p.view;
    if !valid_pack_id(&v.id)
        || v.licence.trim().is_empty()
        || v.attribution.trim().is_empty()
        || p.file.is_empty()
    {
        return Err(invalid(ctx, "A pack needs an id, a licence and an attribution."));
    }
    let replaced: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT view FROM reference_packs WHERE id = ?1 AND removed_at IS NULL",
            [&v.id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let replaced_version = replaced
        .and_then(|s| serde_json::from_str::<PackView>(&s).ok())
        .map(|old| old.version);
    let stored = PackView {
        spelling: false,
        problem: None,
        ..v.clone()
    };
    ctx.tx()
        .execute(
            "INSERT INTO reference_packs (id, kind, view, file, fingerprint, installed_at, removed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)
             ON CONFLICT (id) DO UPDATE SET kind = excluded.kind, view = excluded.view, file = excluded.file,
                 fingerprint = excluded.fingerprint, installed_at = excluded.installed_at, removed_at = NULL",
            params![
                v.id,
                kind_str(v.kind),
                serde_json::to_string(&stored).unwrap_or_default(),
                p.file,
                v.fingerprint,
                v.installed_at
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "reference.pack.installed",
        Some(v.id.clone()),
        None,
        json!({ "id": v.id, "kind": kind_str(v.kind), "name": v.name, "version": v.version,
            "licence": v.licence, "fingerprint": v.fingerprint, "file_name": v.file_name,
            "entries": v.entries, "replaced_version": replaced_version }),
    );
    Ok(json!({ "id": v.id, "replaced_version": replaced_version }))
}

fn remove(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let id = ctx
        .target()
        .map(|t| t.record_id.clone())
        .filter(|id| valid_pack_id(id))
        .ok_or_else(|| invalid(ctx, "Which pack?"))?;
    let row: Option<(String, String)> = ctx
        .tx()
        .query_row(
            "SELECT file, view FROM reference_packs WHERE id = ?1 AND removed_at IS NULL",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let Some((file, view)) = row else {
        return Err(ctx.error(ErrorCode::NotFoundRecord, "That pack is not installed."));
    };
    ctx.tx()
        .execute(
            "UPDATE reference_packs SET removed_at = ?2 WHERE id = ?1",
            params![id, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let name = serde_json::from_str::<PackView>(&view)
        .map(|v| v.name)
        .unwrap_or_default();
    ctx.emit(
        "reference.pack.removed",
        Some(id.clone()),
        None,
        json!({ "id": id, "name": name }),
    );
    Ok(json!({ "id": id, "file": file }))
}

fn online(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: OpenOnline = serde_json::from_value(payload.clone())
        .map_err(|_| invalid(ctx, "Say which service and what to look up."))?;
    let (strict, _) = crate::settings::network(ctx.tx())?;
    if strict {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Strict network isolation is on, so Folio opens nothing online. Turn it off in the Offline menu to open this in your browser; Folio itself still connects to nothing.",
        ));
    }
    let url = reference::online::address(&p.service, &p.term).map_err(|why| invalid(ctx, &why))?;
    let term = if reference::online::pack_sources()
        .iter()
        .any(|s| s.id == p.service)
    {
        String::new()
    } else {
        reference::online::clean_term(&p.term).map_err(|why| invalid(ctx, &why))?
    };
    ctx.emit(
        "reference.online.requested",
        Some(p.service.clone()),
        None,
        json!({ "service": p.service, "term": term, "url": url }),
    );
    Ok(json!({ "url": url }))
}

fn spelling(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetPackSpelling =
        serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "Say which pack, on or off."))?;
    if !valid_pack_id(&p.pack_id) {
        return Err(invalid(ctx, "That is not a pack."));
    }
    let doc: Id<kinds::Document> = ctx
        .target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| invalid(ctx, "Which paper?"))?;
    let exists: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM documents WHERE id = ?1)",
            [doc.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if !exists {
        return Err(ctx.error(ErrorCode::NotFoundRecord, "That paper does not exist."));
    }
    ctx.tx()
        .execute(
            "INSERT INTO reference_spelling (document_id, pack_id, used, at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (document_id, pack_id) DO UPDATE SET used = excluded.used, at = excluded.at",
            params![doc.to_string(), p.pack_id, p.on, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        if p.on {
            "reference.pack.spelling_on"
        } else {
            "reference.pack.spelling_off"
        },
        Some(doc.to_string()),
        None,
        json!({ "document_id": doc.to_string(), "pack_id": p.pack_id }),
    );
    Ok(json!({ "pack_id": p.pack_id, "on": p.on }))
}

/// Installed packs (not removed) and where each is read from.
pub fn installed(conn: &Connection) -> rusqlite::Result<Vec<(PackView, String)>> {
    let mut st = conn.prepare(
        "SELECT view, file FROM reference_packs WHERE removed_at IS NULL ORDER BY installed_at, id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    Ok(rows
        .flatten()
        .filter_map(|(v, f)| serde_json::from_str::<PackView>(&v).ok().map(|v| (v, f)))
        .collect())
}

/// The dictionary packs a paper's spelling check uses.
pub fn spelling_packs(conn: &Connection, doc: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(
        "SELECT pack_id FROM reference_spelling WHERE document_id = ?1 AND used = 1 ORDER BY pack_id",
    )?;
    let rows = st.query_map([doc], |r| r.get(0))?;
    rows.collect()
}

/// Drop spelling issues for words an installed dictionary pack the paper uses knows. (Folio's
/// checker works from its own word list; a pack the student turned on for this paper adds its
/// words, as the project's dictionary does.)
pub fn accept_pack_words(conn: &Connection, doc: &str, report: &mut WritingReport) {
    let Ok(ids) = spelling_packs(conn, doc) else {
        return;
    };
    let packs: Vec<_> = ids
        .iter()
        .filter_map(|id| reference::pack::open_pack(id))
        .collect();
    if packs.is_empty() {
        return;
    }
    report
        .issues
        .retain(|i| i.category != WritingCategory::Spelling || !packs.iter().any(|p| p.has(&i.flagged)));
}

//! `project` domain module (T2.1–T2.3): the only writer of projects.
//!
//! * The registry lives in the app database; each project has its own folder
//!   `<data>/projects/<id>/` holding `project.sqlite`, `blobs/` and `backups/`.
//! * **Atomic create**: the folder is built under `projects/.staging/` and moved into place inside
//!   the command's transaction; if the command does not commit, the folder is removed. Leftovers
//!   from a crash are tidied by [`reconcile`] at start-up and never become a half-made project.
//! * **Delete** needs the exact name typed, refuses the open project, takes a backup first
//!   (database snapshot + files) and is audited like every command. [`RESTORE`] brings it back.
//! * Opening and closing attach and detach the project database in the core ([`open`], [`close`]).

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, CommandEnvelope, CreateProject, DeleteProject, DeletedProjectBackup, ErrorCode, ErrorEnvelope, Id,
    ProjectActivity, ProjectStatus, ProjectSummary, RenameProject, RestoreProject, Revision,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::migrations::PROJECT;
use crate::pipeline::{CommandOutcome, CommandSpec, Core, HandlerCtx, Scope, Session};

pub const CREATE: &str = "project.create";
pub const RENAME: &str = "project.rename";
pub const ARCHIVE: &str = "project.archive";
pub const UNARCHIVE: &str = "project.unarchive";
pub const OPEN: &str = "project.open";
pub const DELETE: &str = "project.delete";
pub const RESTORE: &str = "project.restore";
/// Copy a project (database snapshot and files) as a new project.
pub const DUPLICATE: &str = "project.duplicate";
/// Register a project unpacked and checked by trusted code (`archive::unpack`) from a `.folio`
/// package or a backup. Host-only: the window never names folders.
pub const IMPORT_UNPACKED: &str = "project.import_unpacked";
/// Record that a package of a project was written (an export or an automatic backup). Host-only.
pub const PACKAGE_WRITTEN: &str = "project.package_written";

const PROJECTS_DIR: &str = "projects";
const STAGING: &str = ".staging";
const TRASH: &str = ".trash";
const ORPHANED: &str = ".orphaned";
const DELETED_BACKUPS: &str = "backups/deleted-projects";
pub const DB_FILE: &str = "project.sqlite";
/// Marks a project folder unpacked from a `.folio` file only to be reviewed (ADR-0055): never
/// registered, removed when the review ends or on the next start.
pub const REVIEW_MARKER: &str = ".review-only";
const NAME_MAX: usize = 80;

/// App-database migration: the project registry.
pub const REGISTRY_V1: Migration = Migration {
    version: 4,
    name: "project_registry",
    sql: "
        CREATE TABLE projects (
            id                 TEXT PRIMARY KEY,
            name               TEXT NOT NULL,
            name_key           TEXT NOT NULL UNIQUE,
            status             TEXT NOT NULL CHECK (status IN ('active', 'archived')),
            revision           INTEGER NOT NULL CHECK (revision > 0),
            created_at         INTEGER NOT NULL,
            updated_at         INTEGER NOT NULL,
            last_opened_at     INTEGER,
            previous_opened_at INTEGER
        );
    ",
};

/// Only the user manages projects. Agents and capabilities never create, delete or restore them.
pub fn grant(policy: &mut Policy) {
    for c in [
        CREATE,
        RENAME,
        ARCHIVE,
        UNARCHIVE,
        OPEN,
        DELETE,
        RESTORE,
        DUPLICATE,
        IMPORT_UNPACKED,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
    // Automatic backups are Folio's own act; exports are the student's.
    policy.grant(PACKAGE_WRITTEN, &[ActorClass::User, ActorClass::System]);
}

pub fn register(core: &mut Core) {
    let app = |command_type, handler| CommandSpec {
        command_type,
        scope: Scope::App,
        handler,
    };
    core.register(app(CREATE, create))
        .register(app(RENAME, rename))
        .register(app(ARCHIVE, archive))
        .register(app(UNARCHIVE, unarchive))
        .register(app(OPEN, mark_opened))
        .register(app(DELETE, delete))
        .register(app(RESTORE, restore))
        .register(app(DUPLICATE, duplicate))
        .register(app(IMPORT_UNPACKED, import_unpacked))
        .register(app(PACKAGE_WRITTEN, package_written));
}

// ---------------------------------------------------------------------------------------------
// Paths

pub fn projects_dir(root: &Path) -> PathBuf {
    root.join(PROJECTS_DIR)
}
pub fn project_dir(root: &Path, id: Id<kinds::Project>) -> PathBuf {
    projects_dir(root).join(id.to_string())
}
fn deleted_dir(root: &Path) -> PathBuf {
    root.join(DELETED_BACKUPS)
}

// ---------------------------------------------------------------------------------------------
// Queries

pub fn list(conn: &Connection, root: Option<&Path>) -> Result<Vec<ProjectSummary>, ErrorEnvelope> {
    let mut st = conn
        .prepare(
            "SELECT id, name, status, revision, created_at, updated_at, last_opened_at
             FROM projects ORDER BY COALESCE(last_opened_at, created_at) DESC, name",
        )
        .map_err(read_err)?;
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, u64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, Option<i64>>(6)?,
            ))
        })
        .map_err(read_err)?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, status, revision, created_at, updated_at, last_opened_at) = row.map_err(read_err)?;
        let id: Id<kinds::Project> = id.parse().map_err(|_| corrupt())?;
        out.push(ProjectSummary {
            id,
            name,
            status: parse_status(&status)?,
            revision: Revision(revision),
            created_at,
            updated_at,
            last_opened_at,
            folder_present: root.is_none_or(|r| project_dir(r, id).join(DB_FILE).is_file()),
        });
    }
    Ok(out)
}

pub fn get(conn: &Connection, id: Id<kinds::Project>) -> Result<Option<ProjectSummary>, ErrorEnvelope> {
    Ok(list(conn, None)?.into_iter().find(|p| p.id == id))
}

/// Backups of deleted projects, newest first.
pub fn deleted_backups(root: &Path) -> Result<Vec<DeletedProjectBackup>, ErrorEnvelope> {
    let dir = deleted_dir(root);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let backup_id = e.file_name().to_string_lossy().into_owned();
        if !valid_backup_id(&backup_id) {
            continue;
        }
        if let Ok(text) = fs::read_to_string(e.path().join("backup.json")) {
            if let Ok(b) = serde_json::from_str::<DeletedProjectBackup>(&text) {
                out.push(b);
            }
        }
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.deleted_at));
    Ok(out)
}

/// Project-database migration: one row per visit, with the audit position at that moment, so
/// "since you last opened" compares log positions (exact) rather than clock times (which can tie
/// within a millisecond or jump when the system clock changes).
pub const VISITS_V1: Migration = Migration {
    version: 6,
    name: "visits",
    sql: "
        CREATE TABLE visits (
            seq        INTEGER PRIMARY KEY AUTOINCREMENT,
            opened_at  INTEGER NOT NULL,
            audit_seq  INTEGER NOT NULL
        );
    ",
};

/// What changed in the open project since the previous visit (T2.4 "since last opened"):
/// audit entries after the log position recorded when that visit began.
pub fn activity(core: &Core, limit: u32) -> Result<ProjectActivity, ErrorEnvelope> {
    let db = core
        .project_db()
        .ok_or_else(|| ErrorEnvelope::new(ErrorCode::NotFoundProject, "No project is open.", "activity"))?;
    let previous: Option<(i64, i64)> = db
        .conn()
        .query_row(
            "SELECT opened_at, audit_seq FROM visits ORDER BY seq DESC LIMIT 1 OFFSET 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(read_err)?;
    let Some((since, after_seq)) = previous else {
        return Ok(ProjectActivity {
            since: None,
            entries: Vec::new(),
            truncated: false,
        });
    };
    let mut entries = crate::audit::after_seq(db.conn(), after_seq, limit + 1)?;
    let truncated = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    Ok(ProjectActivity {
        since: Some(since),
        entries,
        truncated,
    })
}

/// Record a visit (called when the project database is attached).
fn record_visit(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO visits (opened_at, audit_seq) VALUES (?1, (SELECT COALESCE(MAX(seq), 0) FROM audit))",
        [csm::now_ms()],
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Open / close (trusted code: they change which database the core uses)

/// Open a project: record it in the registry (a normal command, audited), then attach its
/// database. Any previously open project is closed first.
pub fn open(
    core: &mut Core,
    session: &Session,
    cmd: &CommandEnvelope,
) -> Result<CommandOutcome, ErrorEnvelope> {
    if cmd.command_type != OPEN {
        return Err(ErrorEnvelope::new(
            ErrorCode::ValidationUnknownCommand,
            "Not an open request.",
            &cmd.correlation_id,
        ));
    }
    let root = core
        .data_root()
        .ok_or_else(|| {
            ErrorEnvelope::new(
                ErrorCode::InternalInvariant,
                "No data folder.",
                &cmd.correlation_id,
            )
        })?
        .to_path_buf();
    let outcome = core.execute(session, cmd)?;
    let id: Id<kinds::Project> = outcome.result["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| {
            ErrorEnvelope::new(ErrorCode::InternalInvariant, "open result", &cmd.correlation_id)
        })?;
    core.detach_project();
    let dir = project_dir(&root, id);
    core.attach_project(id, &dir.join(DB_FILE), PROJECT, &dir.join("backups"))
        .map_err(|e| {
            tracing::error!(error = %e, "could not open a project database");
            ErrorEnvelope::new(
                ErrorCode::StorageCorrupt,
                "This project's database could not be opened. Nothing in it was changed.",
                &cmd.correlation_id,
            )
        })?;
    if let Some(db) = core.project_db() {
        if let Err(e) = record_visit(db.conn()) {
            tracing::warn!(error = %e, "could not record the visit; activity may repeat");
        }
    }
    Ok(outcome)
}

/// Open a project to review it (an instructor reading a student's project): as [`open`], but
/// nothing is written to the project's database, not even the visit. The host then refuses every
/// change while it stays open this way (ADR-0053).
pub fn open_for_review(
    core: &mut Core,
    session: &Session,
    cmd: &CommandEnvelope,
) -> Result<CommandOutcome, ErrorEnvelope> {
    let mut open_cmd = cmd.clone();
    open_cmd.command_type = OPEN.to_string();
    let root = core
        .data_root()
        .ok_or_else(|| {
            ErrorEnvelope::new(
                ErrorCode::InternalInvariant,
                "No data folder.",
                &cmd.correlation_id,
            )
        })?
        .to_path_buf();
    let outcome = core.execute(session, &open_cmd)?;
    let id: Id<kinds::Project> = outcome.result["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| {
            ErrorEnvelope::new(ErrorCode::InternalInvariant, "open result", &cmd.correlation_id)
        })?;
    core.detach_project();
    let dir = project_dir(&root, id);
    core.attach_project(id, &dir.join(DB_FILE), PROJECT, &dir.join("backups"))
        .map_err(|e| {
            tracing::error!(error = %e, "could not open a project database");
            ErrorEnvelope::new(
                ErrorCode::StorageCorrupt,
                "This project's database could not be opened. Nothing in it was changed.",
                &cmd.correlation_id,
            )
        })?;
    Ok(outcome)
}

/// Open a project unpacked from a `.folio` file (in `staging`, already verified by
/// [`crate::archive::unpack`]) for review only (ADR-0055): it is moved into the projects folder
/// under its own id with a [`REVIEW_MARKER`], attached read-only in spirit (the host refuses
/// every change), and **never registered**: it is not in the student's library and leaves no
/// trace there once [`end_package_review`] removes it. A project already in the library under
/// the same id is not touched: the review is refused.
pub fn open_package_for_review(
    core: &mut Core,
    staging: &Path,
    info: &csm::PackageInfo,
) -> Result<ProjectSummary, ErrorEnvelope> {
    let refuse = |why: &str| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "review");
    let root = core
        .data_root()
        .ok_or_else(|| ErrorEnvelope::new(ErrorCode::InternalInvariant, "No data folder.", "review"))?
        .to_path_buf();
    let id = info.project_id;
    let dir = project_dir(&root, id);
    let registered = list(core.app_db().conn(), None)?.iter().any(|p| p.id == id);
    if registered || dir.exists() {
        return Err(refuse(
            "This project is already in your library (perhaps an earlier copy). Open it for review from its menu, or remove that copy first. Nothing was changed.",
        ));
    }
    fs::rename(staging, &dir)
        .map_err(|_| refuse("Folio could not open that file for review. Nothing was changed."))?;
    let _ = fs::write(
        dir.join(REVIEW_MARKER),
        b"Unpacked for review only; removed when the review ends.\n",
    );
    core.detach_project();
    if let Err(e) = core.attach_project(id, &dir.join(DB_FILE), PROJECT, &dir.join("backups")) {
        tracing::error!(error = %e, "could not open a project database for review");
        let _ = remove_tree(&dir);
        return Err(ErrorEnvelope::new(
            ErrorCode::StorageCorrupt,
            "This project's database could not be opened. Nothing was changed.",
            "review",
        ));
    }
    Ok(ProjectSummary {
        id,
        name: info.name.clone(),
        status: ProjectStatus::Active,
        revision: csm::Revision(1),
        created_at: info.exported_at,
        updated_at: info.exported_at,
        last_opened_at: None,
        folder_present: true,
    })
}

/// End a review of an unpacked `.folio` file: detach it and remove its folder (only a folder
/// that carries the [`REVIEW_MARKER`] and is not registered).
pub fn end_package_review(core: &mut Core, id: Id<kinds::Project>) {
    if core.open_project_id() == Some(id) {
        core.detach_project();
    }
    let Some(root) = core.data_root().map(Path::to_path_buf) else {
        return;
    };
    let dir = project_dir(&root, id);
    let registered = list(core.app_db().conn(), None)
        .map(|l| l.iter().any(|p| p.id == id))
        .unwrap_or(true);
    if !registered && dir.join(REVIEW_MARKER).is_file() {
        // Windows refuses to delete a file while a background connection (a check or a
        // projection finishing) still has it open: try again for a moment. Anything left is
        // removed at the next start.
        for attempt in 0..40 {
            if remove_tree(&dir).is_ok() || !dir.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50 * (1 + attempt / 10)));
        }
    }
}

/// A separate connection to a project's database, for background jobs and projections. The
/// project must be fully migrated.
pub fn connect(root: &Path, id: Id<kinds::Project>) -> Result<Connection, String> {
    storage::connect(
        &project_dir(root, id).join(DB_FILE),
        crate::migrations::PROJECT_DB_VERSION,
    )
    .map_err(|e| e.to_string())
}

pub fn close(core: &mut Core) {
    core.detach_project();
}

// ---------------------------------------------------------------------------------------------
// Start-up reconciliation

/// What [`reconcile`] tidied. Nothing registered is ever touched.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reconciled {
    pub staging_removed: usize,
    pub trash_removed: usize,
    /// Folders with no registry entry (e.g. a crash between moving a new project into place and
    /// committing it). Moved aside to `projects/.orphaned/`, not deleted.
    pub orphans_moved: Vec<String>,
}

pub fn reconcile(conn: &Connection, root: &Path) -> Result<Reconciled, ErrorEnvelope> {
    let mut out = Reconciled::default();
    let dir = projects_dir(root);
    fs::create_dir_all(&dir).map_err(io_err)?;
    for (sub, counter) in [
        (STAGING, &mut out.staging_removed),
        (TRASH, &mut out.trash_removed),
    ] {
        if let Ok(entries) = fs::read_dir(dir.join(sub)) {
            for e in entries.flatten() {
                if remove_tree(&e.path()).is_ok() {
                    *counter += 1;
                }
            }
        }
    }
    let registered: std::collections::HashSet<String> =
        list(conn, None)?.into_iter().map(|p| p.id.to_string()).collect();
    for e in fs::read_dir(&dir).map_err(io_err)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !e.path().is_dir() || registered.contains(&name) {
            continue;
        }
        // A copy unpacked only to be reviewed (Folio stopped before the review ended): it was
        // never the student's, so it goes.
        if e.path().join(REVIEW_MARKER).is_file() {
            if remove_tree(&e.path()).is_ok() {
                out.staging_removed += 1;
            }
            continue;
        }
        let dest = dir.join(ORPHANED).join(format!("{name}-{}", csm::now_ms()));
        fs::create_dir_all(dir.join(ORPHANED)).map_err(io_err)?;
        if fs::rename(e.path(), &dest).is_ok() {
            tracing::warn!("moved an unregistered project folder aside");
            out.orphans_moved.push(name);
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Handlers

fn create(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CreateProject = decode(ctx, payload)?;
    let name = valid_name(ctx, &p.name)?;
    ensure_name_free(ctx, &name, None)?;
    let root = root(ctx)?;
    let id: Id<kinds::Project> = Id::new();
    let staging = projects_dir(&root).join(STAGING).join(id.to_string());
    let fin = project_dir(&root, id);
    build_project_folder(&staging).map_err(|e| {
        let _ = remove_tree(&staging);
        tracing::error!(error = %e, "could not prepare a new project folder");
        ctx.error(
            ErrorCode::StorageIo,
            "Could not create the project's folder. Nothing was created.",
        )
    })?;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO projects (id, name, name_key, status, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'active', 1, ?4, ?4)",
            params![id.to_string(), name, name_key(&name), now],
        )
        .map_err(|e| {
            let _ = remove_tree(&staging);
            write_err(ctx, e)
        })?;
    fs::rename(&staging, &fin).map_err(|e| {
        let _ = remove_tree(&staging);
        tracing::error!(error = %e, "could not move a new project into place");
        ctx.error(
            ErrorCode::StorageIo,
            "Could not create the project's folder. Nothing was created.",
        )
    })?;
    let undo = fin.clone();
    ctx.on_abort(move || {
        let _ = remove_tree(&undo);
    });
    let summary = summary_of(ctx, id)?;
    emit(ctx, "project.created", &summary)?;
    to_value(ctx, &summary)
}

fn rename(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RenameProject = decode(ctx, payload)?;
    let name = valid_name(ctx, &p.name)?;
    let current = target_project(ctx)?;
    ensure_name_free(ctx, &name, Some(current.id))?;
    update(
        ctx,
        &current,
        "name = ?1, name_key = ?2",
        params![name, name_key(&name)],
    )?;
    let summary = summary_of(ctx, current.id)?;
    emit(ctx, "project.renamed", &summary)?;
    to_value(ctx, &summary)
}

fn archive(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(ctx, ProjectStatus::Archived)
}
fn unarchive(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    set_status(ctx, ProjectStatus::Active)
}

fn set_status(ctx: &mut HandlerCtx<'_>, to: ProjectStatus) -> Result<Value, ErrorEnvelope> {
    let current = target_project(ctx)?;
    if to == ProjectStatus::Archived && ctx.open_project() == Some(current.id) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Close this project before archiving it. Nothing was changed.",
        ));
    }
    if current.status == to {
        return to_value(ctx, &current);
    }
    let status = if to == ProjectStatus::Archived {
        "archived"
    } else {
        "active"
    };
    update(ctx, &current, "status = ?1", params![status])?;
    let summary = summary_of(ctx, current.id)?;
    let event = if to == ProjectStatus::Archived {
        "project.archived"
    } else {
        "project.unarchived"
    };
    emit(ctx, event, &summary)?;
    to_value(ctx, &summary)
}

/// Registry half of opening. Not a content change, so the revision stays; the timestamps let the
/// project show "since you last opened".
fn mark_opened(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    if !payload.is_null() && payload != &json!({}) {
        return Err(ctx.error(ErrorCode::ValidationPayload, "Opening takes no options."));
    }
    let id = target_id(ctx)?;
    let p = summary_of(ctx, id)?;
    if p.status == ProjectStatus::Archived {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "This project is archived. Restore it from the archive to open it.",
        ));
    }
    if !project_dir(&root(ctx)?, id).join(DB_FILE).is_file() {
        return Err(ctx.error(
            ErrorCode::NotFoundProject,
            "This project's folder is missing. It may have been moved or deleted outside Folio.",
        ));
    }
    ctx.tx()
        .execute(
            "UPDATE projects SET previous_opened_at = last_opened_at, last_opened_at = ?1 WHERE id = ?2",
            params![csm::now_ms(), id.to_string()],
        )
        .map_err(|e| write_err(ctx, e))?;
    let summary = summary_of(ctx, id)?;
    emit(ctx, "project.opened", &summary)?;
    to_value(ctx, &summary)
}

fn delete(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DeleteProject = decode(ctx, payload)?;
    let current = target_project(ctx)?;
    if p.confirm_name != current.name {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "The name you typed does not match this project. Nothing was deleted.",
        ));
    }
    if ctx.open_project() == Some(current.id) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Close this project before deleting it. Nothing was deleted.",
        ));
    }
    let root = root(ctx)?;
    let dir = project_dir(&root, current.id);
    let deleted_at = csm::now_ms();
    let backup_id = format!("{}-{deleted_at}", current.id);
    let backup = deleted_dir(&root).join(&backup_id);

    // 1. Backup first. If it fails, nothing is deleted.
    let meta = DeletedProjectBackup {
        backup_id: backup_id.clone(),
        project_id: current.id,
        name: current.name.clone(),
        deleted_at,
    };
    if let Err(e) = take_backup(&dir, &backup, &meta) {
        let _ = remove_tree(&backup);
        tracing::error!(error = %e, "project backup failed; delete refused");
        return Err(ctx.error(
            ErrorCode::StorageIo,
            "Could not back up the project, so it was not deleted.",
        ));
    }
    let undo_backup = backup.clone();
    ctx.on_abort(move || {
        let _ = remove_tree(&undo_backup);
    });

    // 2. Remove from the registry (rolled back if anything later fails).
    update(ctx, &current, "revision = revision", params![])?; // revision check only
    ctx.tx()
        .execute("DELETE FROM projects WHERE id = ?1", [current.id.to_string()])
        .map_err(|e| write_err(ctx, e))?;

    // 3. Move the folder out of the way now; really remove it only after commit.
    if dir.exists() {
        let trash = projects_dir(&root).join(TRASH).join(&backup_id);
        fs::create_dir_all(projects_dir(&root).join(TRASH)).map_err(|e| io_ctx(ctx, e))?;
        fs::rename(&dir, &trash).map_err(|e| {
            tracing::error!(error = %e, "could not move a deleted project's folder");
            ctx.error(
                ErrorCode::StorageIo,
                "The project's files are in use or locked, so it was not deleted.",
            )
        })?;
        let (back_from, back_to) = (trash.clone(), dir.clone());
        ctx.on_abort(move || {
            let _ = fs::rename(&back_from, &back_to);
        });
        ctx.after_commit(move || {
            let _ = remove_tree(&trash); // anything left is purged at next start-up
        });
    }
    let body = json!({ "id": current.id, "name": current.name, "backup_id": backup_id });
    ctx.emit(
        "project.deleted",
        Some(current.id.to_string()),
        None,
        body.clone(),
    );
    Ok(body)
}

fn restore(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RestoreProject = decode(ctx, payload)?;
    if !valid_backup_id(&p.backup_id) {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That is not a project backup."));
    }
    let root = root(ctx)?;
    let backup = deleted_dir(&root).join(&p.backup_id);
    let meta: DeletedProjectBackup = fs::read_to_string(backup.join("backup.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That backup no longer exists."))?;
    if summary_of(ctx, meta.project_id).is_ok() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "This project already exists. Nothing was restored.",
        ));
    }
    let mut name = meta.name.clone();
    if ensure_name_free(ctx, &name, None).is_err() {
        name = format!("{} (restored)", meta.name);
        ensure_name_free(ctx, &name, None)?;
    }
    let staging = projects_dir(&root)
        .join(STAGING)
        .join(meta.project_id.to_string());
    let fin = project_dir(&root, meta.project_id);
    copy_tree(&backup.join("project"), &staging).map_err(|e| {
        let _ = remove_tree(&staging);
        tracing::error!(error = %e, "could not copy a project backup");
        ctx.error(
            ErrorCode::StorageIo,
            "Could not restore the project's files. Nothing was restored.",
        )
    })?;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO projects (id, name, name_key, status, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'active', 1, ?4, ?4)",
            params![meta.project_id.to_string(), name, name_key(&name), now],
        )
        .map_err(|e| {
            let _ = remove_tree(&staging);
            write_err(ctx, e)
        })?;
    fs::rename(&staging, &fin).map_err(|e| {
        let _ = remove_tree(&staging);
        tracing::error!(error = %e, "could not move a restored project into place");
        ctx.error(
            ErrorCode::StorageIo,
            "Could not restore the project's files. Nothing was restored.",
        )
    })?;
    let undo = fin.clone();
    ctx.on_abort(move || {
        let _ = remove_tree(&undo);
    });
    let summary = summary_of(ctx, meta.project_id)?;
    emit(ctx, "project.restored", &summary)?;
    to_value(ctx, &summary)
}

/// A new, unused staging folder for trusted code to unpack a package into. Leftovers are tidied
/// by [`reconcile`] at start-up.
pub fn new_staging(root: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    projects_dir(root).join(STAGING).join(format!("unpacked-{stamp}"))
}

fn valid_staging(s: &str) -> bool {
    s.strip_prefix("unpacked-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A name not used by any project: `name`, else `name (suffix)`, `name (suffix 2)`…
fn free_name(ctx: &HandlerCtx<'_>, name: &str, suffix: &str) -> Result<String, ErrorEnvelope> {
    if ensure_name_free(ctx, name, None).is_ok() {
        return Ok(name.to_string());
    }
    for n in 1..1000 {
        let base: String = name.chars().take(NAME_MAX - suffix.len() - 8).collect();
        let candidate = if n == 1 {
            format!("{base} ({suffix})")
        } else {
            format!("{base} ({suffix} {n})")
        };
        if ensure_name_free(ctx, &candidate, None).is_ok() {
            return Ok(candidate);
        }
    }
    Err(ctx.error(
        ErrorCode::ValidationPayload,
        "Choose a different name. Nothing was changed.",
    ))
}

/// Register a checked folder as a new project inside the command's transaction and move it into
/// place; undone if the command does not commit. Never overwrites an existing project.
fn adopt_folder(
    ctx: &mut HandlerCtx<'_>,
    staging: &Path,
    id: Id<kinds::Project>,
    name: &str,
) -> Result<ProjectSummary, ErrorEnvelope> {
    let root = root(ctx)?;
    let fin = project_dir(&root, id);
    if fin.exists() {
        return Err(ctx.error(
            ErrorCode::StorageIo,
            "A project folder with this identity already exists. Nothing was changed.",
        ));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO projects (id, name, name_key, status, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'active', 1, ?4, ?4)",
            params![id.to_string(), name, name_key(name), now],
        )
        .map_err(|e| write_err(ctx, e))?;
    fs::rename(staging, &fin).map_err(|e| {
        tracing::error!(error = %e, "could not move a project into place");
        ctx.error(
            ErrorCode::StorageIo,
            "Could not place the project's files. Nothing was changed.",
        )
    })?;
    let undo = fin.clone();
    ctx.on_abort(move || {
        let _ = remove_tree(&undo);
    });
    summary_of(ctx, id)
}

fn duplicate(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let from = target_project(ctx)?;
    let root = root(ctx)?;
    let id: Id<kinds::Project> = Id::new();
    let staging = projects_dir(&root).join(STAGING).join(id.to_string());
    let src = project_dir(&root, from.id);
    let copied = (|| -> std::io::Result<()> {
        fs::create_dir_all(staging.join("backups"))?;
        // A consistent snapshot of the database, even while the project is open.
        let s = Connection::open(src.join(DB_FILE)).map_err(std::io::Error::other)?;
        let mut d = Connection::open(staging.join(DB_FILE)).map_err(std::io::Error::other)?;
        rusqlite::backup::Backup::new(&s, &mut d)
            .and_then(|b| b.run_to_completion(256, std::time::Duration::ZERO, None))
            .map_err(std::io::Error::other)?;
        drop(d);
        if src.join("blobs").is_dir() {
            copy_tree(&src.join("blobs"), &staging.join("blobs"))?;
        } else {
            fs::create_dir_all(staging.join("blobs"))?;
        }
        Ok(())
    })();
    if let Err(e) = copied {
        let _ = remove_tree(&staging);
        tracing::error!(error = %e, "could not copy a project");
        return Err(ctx.error(
            ErrorCode::StorageIo,
            "Could not copy the project's files. Nothing was created.",
        ));
    }
    let name = free_name(ctx, &from.name, "copy").inspect_err(|_| {
        let _ = remove_tree(&staging);
    })?;
    let summary = adopt_folder(ctx, &staging, id, &name).inspect_err(|_| {
        let _ = remove_tree(&staging);
    })?;
    let body = json!({ "project": summary, "from": from.id });
    ctx.emit(
        "project.duplicated",
        Some(id.to_string()),
        Some(summary.revision),
        body.clone(),
    );
    Ok(body)
}

fn import_unpacked(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let bad = |ctx: &HandlerCtx<'_>| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The import request was incomplete. Nothing was imported.",
        )
    };
    let staging_name = payload["staging"]
        .as_str()
        .filter(|s| valid_staging(s))
        .ok_or_else(|| bad(ctx))?;
    let wanted_id: Id<kinds::Project> = payload["project_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| bad(ctx))?;
    let name = valid_name(ctx, payload["name"].as_str().unwrap_or(""))?;
    // `handoff`: continuing from a group member's hand-off (ADR-0059; keeps the project's id
    // when it is free); `copy`: a hand-off opened as a separate copy (always a new id).
    let from = match payload["from"].as_str() {
        Some(f @ ("package" | "backup" | "handoff" | "copy")) => f.to_string(),
        _ => return Err(bad(ctx)),
    };
    let fingerprint = payload["fingerprint"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(64)
        .collect::<String>();
    let root = root(ctx)?;
    let staging = projects_dir(&root).join(STAGING).join(staging_name);
    if !staging.join(DB_FILE).is_file() {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "The unpacked project is gone. Nothing was imported.",
        ));
    }
    // Never overwrite: a project with this identity already here is imported as a new one.
    let id = if from == "copy" || summary_of(ctx, wanted_id).is_ok() || project_dir(&root, wanted_id).exists()
    {
        Id::new()
    } else {
        wanted_id
    };
    let suffix = match from.as_str() {
        "backup" => "restored",
        "copy" => "separate copy",
        "handoff" => "received",
        _ => "imported",
    };
    let name = free_name(ctx, &name, suffix)?;
    let summary = adopt_folder(ctx, &staging, id, &name)?;
    let body =
        json!({ "project": summary, "from": from, "original_id": wanted_id, "fingerprint": fingerprint });
    ctx.emit(
        "project.imported",
        Some(id.to_string()),
        Some(summary.revision),
        body.clone(),
    );
    Ok(body)
}

fn package_written(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::PackageInfo = decode(ctx, &payload["package"])?;
    let kind = match payload["kind"].as_str() {
        Some(k @ ("export" | "backup")) => k,
        _ => {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "Say whether this was an export or a backup.",
            ))
        }
    };
    let file_name: String = payload["file_name"]
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    summary_of(ctx, p.project_id)?;
    // The file's name only, never its folder; the password never reaches a command.
    let body = json!({
        "project_id": p.project_id, "file_name": file_name, "bytes": p.bytes, "encrypted": p.encrypted,
        "events": p.events, "fingerprint": p.fingerprint, "record_intact": p.record_intact,
    });
    let event = if kind == "export" {
        "project.exported"
    } else {
        "project.backed_up"
    };
    ctx.emit(event, Some(p.project_id.to_string()), None, body.clone());
    Ok(body)
}

// ---------------------------------------------------------------------------------------------
// Helpers

fn build_project_folder(dir: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dir.join("blobs"))?;
    fs::create_dir_all(dir.join("backups"))?;
    let db = storage::Database::open(&dir.join(DB_FILE), PROJECT, &dir.join("backups"))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    drop(db); // closed before the folder is moved (Windows cannot move open files)
    Ok(())
}

fn take_backup(project: &Path, backup: &Path, meta: &DeletedProjectBackup) -> std::io::Result<()> {
    let into = backup.join("project");
    fs::create_dir_all(&into)?;
    // Consistent database snapshot through SQLite's backup API (safe even if a WAL is present).
    if project.join(DB_FILE).is_file() {
        let src = Connection::open(project.join(DB_FILE)).map_err(std::io::Error::other)?;
        let mut dst = Connection::open(into.join(DB_FILE)).map_err(std::io::Error::other)?;
        rusqlite::backup::Backup::new(&src, &mut dst)
            .and_then(|b| b.run_to_completion(256, std::time::Duration::ZERO, None))
            .map_err(std::io::Error::other)?;
    }
    for sub in ["blobs", "backups"] {
        if project.join(sub).is_dir() {
            copy_tree(&project.join(sub), &into.join(sub))?;
        }
    }
    fs::write(
        backup.join("backup.json"),
        serde_json::to_vec_pretty(meta).map_err(std::io::Error::other)?,
    )
}

/// Recursive copy that keeps file contents and read-only flags.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type()?.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

/// Recursive delete that first clears read-only flags (blobs are read-only, and Windows refuses
/// to delete read-only files).
pub fn remove_tree(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Ok(());
    }
    fn writable(p: &Path) -> std::io::Result<()> {
        let meta = fs::symlink_metadata(p)?;
        if meta.is_dir() {
            for e in fs::read_dir(p)? {
                writable(&e?.path())?;
            }
        }
        let mut perms = meta.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(p, perms)?;
        }
        Ok(())
    }
    writable(path)?;
    fs::remove_dir_all(path)
}

fn valid_backup_id(s: &str) -> bool {
    match s.rsplit_once('-') {
        Some((id, ts)) => {
            id.parse::<Id<kinds::Project>>().is_ok()
                && !ts.is_empty()
                && ts.bytes().all(|b| b.is_ascii_digit())
        }
        None => false,
    }
}

fn valid_name(ctx: &HandlerCtx<'_>, raw: &str) -> Result<String, ErrorEnvelope> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > NAME_MAX || name.chars().any(char::is_control) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Project names need 1 to 80 characters, without line breaks or control characters.",
        ));
    }
    Ok(name.to_string())
}

fn name_key(name: &str) -> String {
    name.to_lowercase()
}

fn ensure_name_free(
    ctx: &HandlerCtx<'_>,
    name: &str,
    except: Option<Id<kinds::Project>>,
) -> Result<(), ErrorEnvelope> {
    let other: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT id FROM projects WHERE name_key = ?1",
            [name_key(name)],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| write_err(ctx, e))?;
    match other {
        Some(id) if Some(id.as_str()) != except.map(|e| e.to_string()).as_deref() => Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Another project already has this name. Nothing was changed.",
        )),
        _ => Ok(()),
    }
}

fn target_id(ctx: &HandlerCtx<'_>) -> Result<Id<kinds::Project>, ErrorEnvelope> {
    ctx.target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which project this is for."))
}

/// The targeted project, with the caller's expected revision checked.
fn target_project(ctx: &HandlerCtx<'_>) -> Result<ProjectSummary, ErrorEnvelope> {
    let id = target_id(ctx)?;
    let current = summary_of(ctx, id)?;
    match ctx.target().and_then(|t| t.expected_revision) {
        Some(r) if r == current.revision => Ok(current),
        Some(_) => Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This project was changed since you last saw it. Nothing was changed; reload to see the latest.",
        )),
        None => Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Changing a project needs the revision you last saw. Nothing was changed.",
        )),
    }
}

fn summary_of(ctx: &HandlerCtx<'_>, id: Id<kinds::Project>) -> Result<ProjectSummary, ErrorEnvelope> {
    let mut p = get(ctx.tx(), id)?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That project does not exist."))?;
    if let Some(root) = ctx.data_root() {
        p.folder_present = project_dir(root, id).join(DB_FILE).is_file();
    }
    Ok(p)
}

/// Apply a registry change and bump the revision.
fn update(
    ctx: &HandlerCtx<'_>,
    current: &ProjectSummary,
    set: &str,
    args: &[&dyn rusqlite::ToSql],
) -> Result<(), ErrorEnvelope> {
    let n = args.len();
    let sql = format!(
        "UPDATE projects SET {set}, revision = revision + 1, updated_at = ?{} WHERE id = ?{} AND revision = ?{}",
        n + 1,
        n + 2,
        n + 3
    );
    let now = csm::now_ms();
    let id = current.id.to_string();
    let rev = current.revision.0 as i64;
    let mut all: Vec<&dyn rusqlite::ToSql> = args.to_vec();
    all.extend([&now as &dyn rusqlite::ToSql, &id, &rev]);
    let changed = ctx
        .tx()
        .execute(&sql, all.as_slice())
        .map_err(|e| write_err(ctx, e))?;
    if changed != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This project was changed since you last saw it. Nothing was changed.",
        ));
    }
    Ok(())
}

fn emit(ctx: &mut HandlerCtx<'_>, event: &str, p: &ProjectSummary) -> Result<(), ErrorEnvelope> {
    let body = serde_json::to_value(p).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(event, Some(p.id.to_string()), Some(p.revision), body);
    Ok(())
}

fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, payload: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The request was not understood. Nothing was changed.",
        )
    })
}

fn to_value<T: serde::Serialize>(ctx: &HandlerCtx<'_>, v: &T) -> Result<Value, ErrorEnvelope> {
    serde_json::to_value(v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn root(ctx: &HandlerCtx<'_>) -> Result<PathBuf, ErrorEnvelope> {
    ctx.data_root()
        .map(Path::to_path_buf)
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "Folio's data folder is not set."))
}

fn parse_status(s: &str) -> Result<ProjectStatus, ErrorEnvelope> {
    match s {
        "active" => Ok(ProjectStatus::Active),
        "archived" => Ok(ProjectStatus::Archived),
        _ => Err(corrupt()),
    }
}

fn write_err(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "project registry write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this change. Nothing was changed.",
    )
}
fn io_ctx(ctx: &HandlerCtx<'_>, e: std::io::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "project folder operation failed");
    ctx.error(
        ErrorCode::StorageIo,
        "A project folder could not be changed. Nothing was changed.",
    )
}
fn io_err(e: std::io::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "project folder operation failed");
    ErrorEnvelope::new(
        ErrorCode::StorageIo,
        "A project folder could not be read.",
        "project",
    )
}
fn read_err(e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "project registry read failed");
    ErrorEnvelope::new(
        ErrorCode::StorageIo,
        "Could not read the project list.",
        "project",
    )
}
fn corrupt() -> ErrorEnvelope {
    ErrorEnvelope::new(
        ErrorCode::StorageCorrupt,
        "The project list contains an unreadable entry.",
        "project",
    )
}

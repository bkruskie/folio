//! Acceptance tests for M2: T2.1 project module, T2.2 isolation, T2.3 delete + backup + restore,
//! T2.4 audit. Every refusal is checked for "nothing changed": registry, folders, audit.

use std::path::{Path, PathBuf};

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, Id, ProjectStatus, Revision, Target};
use domain::migrations::APP;
use domain::{audit, project, settings, CommandSpec, Core, HandlerCtx, Policy, Scope, Session};
use serde_json::{json, Value};
use storage::{BlobStore, Database};

fn note(ctx: &mut HandlerCtx<'_>, p: &Value) -> Result<Value, csm::ErrorEnvelope> {
    ctx.emit("note.added", None, None, p.clone());
    Ok(json!("ok"))
}

/// Writes a folder, then fails: its on_abort hook must remove the folder.
fn make_then_fail(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, csm::ErrorEnvelope> {
    let dir = ctx.data_root().expect("root").join("half-made");
    std::fs::create_dir_all(&dir).expect("mkdir");
    let undo = dir.clone();
    ctx.on_abort(move || {
        let _ = std::fs::remove_dir_all(&undo);
    });
    ctx.after_commit(|| panic!("must not run: the command did not commit"));
    Err(ctx.error(
        ErrorCode::ValidationPayload,
        "deliberate failure after a file-system step",
    ))
}

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let core = Self::core_at(dir.path());
        Self { dir, core }
    }
    fn core_at(root: &Path) -> Core {
        let db = Database::open(&root.join("app.sqlite"), APP, &root.join("backups")).expect("app db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        settings::grant(&mut policy);
        policy.grant("note.add", &[domain::ActorClass::User]);
        policy.grant("test.half_made", &[domain::ActorClass::User]);
        let mut core = Core::new(db, policy).with_data_root(root);
        project::register(&mut core);
        core.register(CommandSpec {
            command_type: "note.add",
            scope: Scope::Project,
            handler: note,
        });
        core.register(CommandSpec {
            command_type: "test.half_made",
            scope: Scope::App,
            handler: make_then_fail,
        });
        core
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn run(&mut self, cmd: CommandEnvelope) -> Result<Value, csm::ErrorEnvelope> {
        self.core.execute(&user(), &cmd).map(|o| o.result)
    }
    fn create(&mut self, name: &str) -> (Id<kinds::Project>, u64) {
        let r = self
            .run(cmd(project::CREATE, json!({ "name": name }), None))
            .expect("create");
        (
            r["id"].as_str().expect("id").parse().expect("id"),
            r["revision"].as_u64().expect("rev"),
        )
    }
    fn open(&mut self, id: Id<kinds::Project>) -> Result<Value, csm::ErrorEnvelope> {
        let c = cmd(project::OPEN, json!({}), Some((id, None)));
        project::open(&mut self.core, &user(), &c).map(|o| o.result)
    }
    fn projects(&self) -> Vec<csm::ProjectSummary> {
        project::list(self.core.app_db().conn(), Some(self.root())).expect("list")
    }
    fn app_audit(&self) -> Vec<String> {
        audit::since(self.core.app_db().conn(), 0, 1000)
            .expect("audit")
            .into_iter()
            .map(|e| e.event_type)
            .collect()
    }
    fn folder(&self, id: Id<kinds::Project>) -> PathBuf {
        project::project_dir(self.root(), id)
    }
}

fn user() -> Session {
    Session::new(Actor::user())
}

fn cmd(t: &str, payload: Value, target: Option<(Id<kinds::Project>, Option<u64>)>) -> CommandEnvelope {
    let mut c = CommandEnvelope::new(t, None, payload);
    c.target = target.map(|(id, rev)| Target {
        record_id: id.to_string(),
        expected_revision: rev.map(Revision),
    });
    c
}

// ------------------------------------------------------------------------------------- T2.1

#[test]
fn create_makes_a_registered_project_with_its_own_database() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("  Field notes  ");
    assert_eq!(rev, 1);
    let p = &fx.projects()[0];
    assert_eq!(
        (p.name.as_str(), p.status, p.folder_present),
        ("Field notes", ProjectStatus::Active, true)
    );
    assert!(fx.folder(id).join("project.sqlite").is_file());
    assert!(fx.folder(id).join("blobs").is_dir());
    assert!(!fx
        .root()
        .join("projects/.staging")
        .read_dir()
        .expect("staging")
        .any(|_| true));
    assert_eq!(fx.app_audit(), vec!["project.created"]);
}

#[test]
fn invalid_or_duplicate_names_create_nothing() {
    let mut fx = Fx::new();
    fx.create("Atlas");
    for bad in ["", "   ", "line\nbreak", &"x".repeat(81), "atlas", "ATLAS "] {
        let e = fx
            .run(cmd(project::CREATE, json!({ "name": bad }), None))
            .expect_err(bad);
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{bad:?}");
    }
    let e = fx
        .run(cmd(project::CREATE, json!({ "name": "B", "path": "C:/" }), None))
        .expect_err("extra field");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert_eq!(fx.projects().len(), 1);
    assert_eq!(
        std::fs::read_dir(fx.root().join("projects"))
            .expect("dir")
            .count(),
        2
    ); // Atlas + .staging
    assert_eq!(fx.app_audit(), vec!["project.created"]);
}

#[test]
fn a_command_that_fails_after_touching_files_leaves_nothing_behind() {
    let mut fx = Fx::new();
    let e = fx.run(cmd("test.half_made", json!({}), None)).expect_err("fails");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert!(!fx.root().join("half-made").exists());
    assert!(fx.app_audit().is_empty());
}

#[test]
fn start_up_tidies_crash_leftovers_without_touching_real_projects() {
    let mut fx = Fx::new();
    let (keep, _) = fx.create("Keep me");
    let projects = fx.root().join("projects");
    std::fs::create_dir_all(projects.join(".staging/prj_half")).expect("staging");
    std::fs::create_dir_all(projects.join(".trash/old")).expect("trash");
    let stray = Id::<kinds::Project>::new().to_string();
    std::fs::create_dir_all(projects.join(&stray)).expect("stray");
    let r = project::reconcile(fx.core.app_db().conn(), fx.root()).expect("reconcile");
    assert_eq!((r.staging_removed, r.trash_removed), (1, 1));
    assert_eq!(r.orphans_moved, vec![stray.clone()]);
    assert!(!projects.join(&stray).exists());
    assert!(
        projects.join(".orphaned").read_dir().expect("orphaned").count() == 1,
        "moved aside, not deleted"
    );
    assert!(fx.folder(keep).join("project.sqlite").is_file());
}

#[test]
fn rename_checks_the_revision_and_reopen_keeps_state() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Draft");
    let stale = fx
        .run(cmd(
            project::RENAME,
            json!({ "name": "X" }),
            Some((id, Some(rev + 5))),
        ))
        .expect_err("stale");
    assert_eq!(stale.code, ErrorCode::ConflictStaleRevision);
    let r = fx
        .run(cmd(
            project::RENAME,
            json!({ "name": "Final" }),
            Some((id, Some(rev))),
        ))
        .expect("rename");
    assert_eq!(r["revision"], json!(2));
    drop(fx.core);
    let core = Fx::core_at(fx.dir.path());
    let again = project::list(core.app_db().conn(), Some(fx.dir.path())).expect("list");
    assert_eq!(
        (again[0].name.as_str(), again[0].revision),
        ("Final", Revision(2))
    );
}

#[test]
fn archived_projects_cannot_be_opened_and_the_open_one_cannot_be_archived() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Old");
    fx.open(id).expect("open");
    let e = fx
        .run(cmd(project::ARCHIVE, json!({}), Some((id, Some(rev)))))
        .expect_err("open");
    assert!(e.summary.contains("Close"));
    project::close(&mut fx.core);
    fx.run(cmd(project::ARCHIVE, json!({}), Some((id, Some(rev)))))
        .expect("archive");
    assert_eq!(
        fx.open(id).expect_err("archived").code,
        ErrorCode::ValidationPayload
    );
    fx.run(cmd(project::UNARCHIVE, json!({}), Some((id, Some(rev + 1)))))
        .expect("unarchive");
    fx.open(id).expect("open again");
}

// ------------------------------------------------------------------------------------- T2.2

#[test]
fn a_tampered_project_id_is_refused_with_no_side_effect() {
    let mut fx = Fx::new();
    let (a, _) = fx.create("A");
    let (b, _) = fx.create("B");
    fx.open(a).expect("open A");
    let mut forged = CommandEnvelope::new("note.add", Some(b), json!({ "text": "for B" }));
    forged.correlation_id = "forged".into();
    let e = fx.core.execute(&user(), &forged).expect_err("refused");
    assert_eq!(e.code, ErrorCode::AuthScopeMismatch);
    let a_db = fx.core.project_db().expect("A open").conn();
    assert!(audit::since(a_db, 0, 10).expect("audit").is_empty());
    // and the honest request goes to A only
    fx.core
        .execute(&user(), &CommandEnvelope::new("note.add", Some(a), json!({})))
        .expect("ok");
    assert_eq!(
        audit::since(fx.core.project_db().expect("A").conn(), 0, 10)
            .expect("a")
            .len(),
        1
    );
}

// ------------------------------------------------------------------------------------- T2.3

fn add_blob(fx: &Fx, id: Id<kinds::Project>, bytes: &[u8]) -> String {
    BlobStore::open(&fx.folder(id).join("blobs"))
        .expect("blobs")
        .put_bytes(bytes)
        .expect("put")
        .sha256
}

#[test]
fn delete_needs_the_exact_name_and_refuses_the_open_project() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Precious");
    for typed in ["precious", "Precious ", ""] {
        let e = fx
            .run(cmd(
                project::DELETE,
                json!({ "confirm_name": typed }),
                Some((id, Some(rev))),
            ))
            .expect_err("wrong name");
        assert_eq!(e.code, ErrorCode::ValidationPayload);
    }
    fx.open(id).expect("open");
    let e = fx
        .run(cmd(
            project::DELETE,
            json!({ "confirm_name": "Precious" }),
            Some((id, Some(rev))),
        ))
        .expect_err("open");
    assert!(e.summary.contains("Close"));
    assert_eq!(fx.projects().len(), 1);
    assert!(fx.folder(id).is_dir());
    assert!(project::deleted_backups(fx.root()).expect("b").is_empty());
}

#[test]
fn delete_backs_up_first_records_it_and_the_backup_restores() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Research");
    let sha = add_blob(&fx, id, b"source bytes");
    fx.open(id).expect("open");
    let pid = id;
    fx.core
        .execute(
            &user(),
            &CommandEnvelope::new("note.add", Some(pid), json!({ "n": 1 })),
        )
        .expect("note");
    project::close(&mut fx.core);

    let r = fx
        .run(cmd(
            project::DELETE,
            json!({ "confirm_name": "Research" }),
            Some((id, Some(rev))),
        ))
        .expect("delete");
    assert!(!fx.folder(id).exists());
    assert!(fx.projects().is_empty());
    assert_eq!(fx.app_audit().last().map(String::as_str), Some("project.deleted"));
    let backups = project::deleted_backups(fx.root()).expect("backups");
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].backup_id, r["backup_id"].as_str().expect("id"));

    // Someone took the name meanwhile: the restored project gets a suffix instead of clashing.
    fx.create("Research");
    let restored = fx
        .run(cmd(
            project::RESTORE,
            json!({ "backup_id": backups[0].backup_id }),
            None,
        ))
        .expect("restore");
    assert_eq!(restored["name"], json!("Research (restored)"));
    assert_eq!(restored["id"], json!(id.to_string()));
    let blob = BlobStore::open(&fx.folder(id).join("blobs"))
        .expect("blobs")
        .read(&sha)
        .expect("blob");
    assert_eq!(blob, b"source bytes");
    fx.open(id).expect("restored project opens");
    let notes = audit::since(fx.core.project_db().expect("open").conn(), 0, 10).expect("audit");
    assert_eq!(notes.len(), 1, "its own history came back with it");
    // Restoring twice is refused.
    project::close(&mut fx.core);
    let e = fx
        .run(cmd(
            project::RESTORE,
            json!({ "backup_id": backups[0].backup_id }),
            None,
        ))
        .expect_err("exists");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
}

#[test]
fn a_delete_that_cannot_finish_changes_nothing_and_leaves_no_backup() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Stuck");
    // Make the folder move impossible: a file where the trash folder should be.
    std::fs::write(fx.root().join("projects/.trash"), b"in the way").expect("block");
    let e = fx
        .run(cmd(
            project::DELETE,
            json!({ "confirm_name": "Stuck" }),
            Some((id, Some(rev))),
        ))
        .expect_err("cannot move");
    assert_eq!(e.code, ErrorCode::StorageIo);
    assert_eq!(fx.projects().len(), 1);
    assert!(fx.folder(id).join("project.sqlite").is_file());
    assert!(project::deleted_backups(fx.root()).expect("b").is_empty());
    assert_eq!(fx.app_audit(), vec!["project.created"]);
}

#[test]
fn restore_refuses_anything_that_is_not_a_backup_id() {
    let mut fx = Fx::new();
    for bad in [
        "../../etc",
        "prj_x-1",
        "",
        "prj_01a1cdcbf7cb7a478afc86e0dc7f7ca1-../x",
    ] {
        let e = fx
            .run(cmd(project::RESTORE, json!({ "backup_id": bad }), None))
            .expect_err(bad);
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{bad}");
    }
}

#[test]
fn the_assistant_cannot_manage_projects() {
    let mut fx = Fx::new();
    let (id, rev) = fx.create("Mine");
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    for c in [
        cmd(project::CREATE, json!({ "name": "Theirs" }), None),
        cmd(
            project::DELETE,
            json!({ "confirm_name": "Mine" }),
            Some((id, Some(rev))),
        ),
        cmd(project::RENAME, json!({ "name": "Ours" }), Some((id, Some(rev)))),
    ] {
        assert_eq!(
            fx.core.execute(&agent, &c).expect_err("denied").code,
            ErrorCode::AuthDenied
        );
    }
    assert_eq!(fx.projects().len(), 1);
}

// ------------------------------------------------------------------------------------- T2.4

#[test]
fn audit_rows_cannot_be_changed_or_removed() {
    let mut fx = Fx::new();
    let (id, _) = fx.create("Audited");
    fx.open(id).expect("open");
    fx.core
        .execute(&user(), &CommandEnvelope::new("note.add", Some(id), json!({})))
        .expect("note");
    let conns = [fx.core.app_db().conn(), fx.core.project_db().expect("p").conn()];
    for conn in conns {
        let before = audit::since(conn, 0, 100).expect("a").len();
        assert!(before > 0);
        assert!(conn
            .execute("UPDATE audit SET event_type = 'forged'", [])
            .is_err());
        assert!(conn.execute("DELETE FROM audit", []).is_err());
        assert_eq!(audit::since(conn, 0, 100).expect("a").len(), before);
    }
}

#[test]
fn since_last_opened_shows_only_what_happened_after_the_previous_visit() {
    let mut fx = Fx::new();
    let (id, _) = fx.create("Diary");
    fx.open(id).expect("first open");
    let first = project::activity(&fx.core, 50).expect("activity");
    assert_eq!(first.since, None, "never opened before");
    fx.core
        .execute(
            &user(),
            &CommandEnvelope::new("note.add", Some(id), json!({ "n": "before" })),
        )
        .expect("note");
    project::close(&mut fx.core);
    // No pause: visits are compared by audit-log position, not by clock time.
    fx.open(id).expect("second open");
    let a = project::activity(&fx.core, 50).expect("activity");
    assert!(a.since.is_some());
    assert_eq!(a.entries.len(), 1);
    assert_eq!(a.entries[0].payload, json!({ "n": "before" }));
    assert!(a.entries[0].actor.is_user());
    project::close(&mut fx.core);
    // No pause: visits are compared by audit-log position, not by clock time.
    fx.open(id).expect("third open");
    assert!(
        project::activity(&fx.core, 50)
            .expect("activity")
            .entries
            .is_empty(),
        "nothing new since"
    );
}

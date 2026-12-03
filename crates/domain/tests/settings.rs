//! Acceptance tests for T1.12 (settings module): saved across restarts, user-only,
//! stale writes rejected, invalid input rejected, and every refusal leaves nothing behind.

use csm::{
    kinds, Actor, AppearanceSettings, CommandEnvelope, ErrorCode, Id, MotionPreference, Revision, Target,
    ThemePreference,
};
use domain::migrations::{APP, CORE};
use domain::{settings, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

struct Fx {
    dir: tempfile::TempDir,
}

impl Fx {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("tempdir"),
        }
    }
    fn core(&self) -> Core {
        let db = Database::open(
            &self.dir.path().join("app.sqlite"),
            APP,
            &self.dir.path().join("backups"),
        )
        .expect("app db");
        let mut policy = Policy::new();
        settings::grant(&mut policy);
        let mut core = Core::new(db, policy);
        settings::register(&mut core);
        core
    }
}

fn user() -> Session {
    Session::new(Actor::user())
}

fn set(theme: &str, motion: &str, expected: Option<u64>) -> CommandEnvelope {
    let mut c = CommandEnvelope::new(
        settings::SET_APPEARANCE,
        None,
        json!({"theme": theme, "motion": motion}),
    );
    c.target = Some(Target {
        record_id: "appearance".into(),
        expected_revision: expected.map(Revision),
    });
    c
}

fn current(core: &Core) -> AppearanceSettings {
    settings::appearance(core.app_db().conn()).expect("read")
}

fn outbox(core: &Core) -> i64 {
    core.app_db()
        .conn()
        .query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get(0))
        .expect("count")
}

#[test]
fn defaults_before_anything_is_saved() {
    let fx = Fx::new();
    let core = fx.core();
    let s = current(&core);
    assert_eq!(s.theme, ThemePreference::Light);
    assert_eq!(s.motion, MotionPreference::System);
    assert_eq!(s.revision, Revision(0));
}

#[test]
fn saved_settings_survive_a_restart_and_emit_one_event() {
    let fx = Fx::new();
    {
        let mut core = fx.core();
        let out = core
            .execute(&user(), &set("dark", "reduced", Some(0)))
            .expect("save");
        assert_eq!(out.result["revision"], json!(1));
        assert_eq!(outbox(&core), 1);
        let ev: String = core
            .app_db()
            .conn()
            .query_row("SELECT envelope FROM outbox", [], |r| r.get(0))
            .expect("event");
        let ev: Value = serde_json::from_str(&ev).expect("json");
        assert_eq!(ev["event_type"], json!(settings::APPEARANCE_CHANGED));
        assert_eq!(ev["revision"], json!(1));
        assert_eq!(ev["payload"]["theme"], json!("dark"));
    } // core and database closed here
    let core = fx.core();
    let s = current(&core);
    assert_eq!(
        (s.theme, s.motion, s.revision),
        (ThemePreference::Dark, MotionPreference::Reduced, Revision(1))
    );
}

#[test]
fn a_stale_save_is_rejected_and_changes_nothing() {
    let fx = Fx::new();
    let mut core = fx.core();
    core.execute(&user(), &set("dark", "full", Some(0)))
        .expect("first");
    // A second window still thinks revision 0 is current.
    let e = core
        .execute(&user(), &set("light", "off", Some(0)))
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    let s = current(&core);
    assert_eq!((s.theme, s.revision), (ThemePreference::Dark, Revision(1)));
    assert_eq!(outbox(&core), 1);
}

#[test]
fn the_assistant_and_the_system_cannot_change_settings() {
    let fx = Fx::new();
    let mut core = fx.core();
    let assistant = Session::new(Actor::Assistant {
        session_id: Id::<kinds::AiSession>::new(),
    });
    for who in [assistant, Session::new(Actor::System)] {
        let e = core
            .execute(&who, &set("light", "off", Some(0)))
            .expect_err("denied");
        assert_eq!(e.code, ErrorCode::AuthDenied);
    }
    assert_eq!(current(&core).revision, Revision(0));
    assert_eq!(outbox(&core), 0);
}

#[test]
fn invalid_requests_are_rejected_and_change_nothing() {
    let fx = Fx::new();
    let mut core = fx.core();
    let mut cases = vec![
        set("purple", "full", Some(0)),    // unknown theme
        set("dark", "sometimes", Some(0)), // unknown motion level
        set("dark", "full", None),         // no expected revision
    ];
    let mut extra = set("dark", "full", Some(0));
    extra.payload["network"] = json!("allow"); // unknown field smuggled in
    cases.push(extra);
    let mut no_target = set("dark", "full", Some(0));
    no_target.target = None;
    cases.push(no_target);
    let mut wrong_target = set("dark", "full", Some(0));
    wrong_target.target = Some(Target {
        record_id: "permissions".into(),
        expected_revision: Some(Revision(0)),
    });
    cases.push(wrong_target);
    let mut in_project = set("dark", "full", Some(0));
    in_project.project_id = Some(Id::new());
    cases.push(in_project);

    for c in &cases {
        let e = core.execute(&user(), c).expect_err("rejected");
        assert!(
            matches!(
                e.code,
                ErrorCode::ValidationPayload | ErrorCode::AuthScopeMismatch
            ),
            "{:?}",
            e.code
        );
    }
    assert_eq!(current(&core).revision, Revision(0));
    assert_eq!(outbox(&core), 0);
}

#[test]
fn an_existing_app_database_upgrades_with_a_backup_first() {
    let fx = Fx::new();
    let path = fx.dir.path().join("app.sqlite");
    drop(Database::open(&path, CORE, &fx.dir.path().join("backups")).expect("v1"));
    let core = fx.core(); // opens with APP (v2)
    assert_eq!(current(&core).revision, Revision(0));
    let backups = std::fs::read_dir(fx.dir.path().join("backups"))
        .expect("backups")
        .count();
    assert_eq!(backups, 1);
}

#[test]
fn unreadable_saved_settings_are_reported_not_silently_reset() {
    let fx = Fx::new();
    let mut core = fx.core();
    core.execute(&user(), &set("dark", "full", Some(0)))
        .expect("save");
    core.app_db()
        .conn()
        .execute("UPDATE settings SET value = '{\"theme\":\"neon\"}'", [])
        .expect("corrupt");
    let e = settings::appearance(core.app_db().conn()).expect_err("corrupt");
    assert_eq!(e.code, ErrorCode::StorageCorrupt);
}

#[test]
fn model_roles_are_the_students_choice_and_survive_a_restart() {
    let fx = Fx::new();
    let roles = json!({
        "writing": { "backend": "ollama", "model": "qwen2.5:7b", "port": 11434 },
        "reasoning": null, "vision": null,
        "embeddings": { "backend": "lm_studio", "model": "nomic-embed", "port": null }
    });
    let mut c = CommandEnvelope::new(settings::SET_MODEL_ROLES, None, roles.clone());
    c.target = Some(Target {
        record_id: "model_roles".into(),
        expected_revision: Some(Revision(0)),
    });
    {
        let mut core = fx.core();
        assert_eq!(
            settings::model_roles(core.app_db().conn()).expect("r").revision,
            Revision(0)
        );
        let bot = Session::new(Actor::Assistant {
            session_id: Id::<kinds::AiSession>::new(),
        });
        assert_eq!(
            core.execute(&bot, &c).expect_err("assistant").code,
            ErrorCode::AuthDenied
        );
        core.execute(&user(), &c).expect("saved");
        assert_eq!(
            core.execute(&user(), &c).expect_err("stale").code,
            ErrorCode::ConflictStaleRevision
        );
    }
    let core = fx.core();
    let v = settings::model_roles(core.app_db().conn()).expect("read");
    assert_eq!(v.revision, Revision(1));
    assert_eq!(
        v.roles.writing.as_ref().map(|r| r.model.as_str()),
        Some("qwen2.5:7b")
    );
    assert!(v.roles.vision.is_none());
    let _: Value = roles;
}

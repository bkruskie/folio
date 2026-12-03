//! Acceptance tests for T4.3 (models module): registered models survive restart; an oversize model
//! is refused with its numbers; a changed or moved file is noticed; only the user may register or
//! remove; stale removes are refused.

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, Id, ModelFileState, Revision, Target};
use domain::migrations::APP;
use domain::{models, Core, Policy, Session};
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
        .expect("db");
        let mut policy = Policy::new();
        models::grant(&mut policy);
        let mut core = Core::new(db, policy);
        models::register(&mut core);
        core
    }
    /// A stand-in model file of `size` bytes.
    fn file(&self, name: &str, size: usize) -> std::path::PathBuf {
        let p = self.dir.path().join(name);
        std::fs::write(&p, vec![7u8; size]).expect("write");
        p
    }
}

fn user() -> Session {
    Session::new(Actor::user())
}

/// What the host sends after reading a header: a 7B-like model at Q4 (the size is the real file's).
fn register_cmd(path: &std::path::Path) -> CommandEnvelope {
    let meta = std::fs::metadata(path).expect("meta");
    CommandEnvelope::new(
        models::REGISTER,
        None,
        json!({
            "path": path.display().to_string(), "name": "Test 7B", "file_size": meta.len(),
            "file_mtime_ms": models::mtime_ms(&meta), "architecture": "llama", "quantization": "Q4_K_M",
            "parameters": 7_000_000_000u64, "trained_context": 8192, "layers": 32, "embedding": 4096,
            "heads": 32, "heads_kv": 8, "key_length": 128, "value_length": 128, "has_chat_template": true
        }),
    )
}

fn remove_cmd(id: &str, rev: Option<u64>) -> CommandEnvelope {
    let mut c = CommandEnvelope::new(models::REMOVE, None, json!({}));
    c.target = Some(Target {
        record_id: id.into(),
        expected_revision: rev.map(Revision),
    });
    c
}

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("id").to_string()
}

#[test]
fn a_registered_model_survives_restart() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let id = {
        let mut core = fx.core();
        let out = core.execute(&user(), &register_cmd(&f)).expect("register");
        id_of(&out.result)
    };
    let core = fx.core(); // "restart": a fresh core on the same database
    let list = models::list(core.app_db().conn()).expect("list");
    assert_eq!(list.len(), 1);
    let m = &list[0].summary;
    assert_eq!(m.id.to_string(), id);
    assert_eq!((m.name.as_str(), m.file_name.as_str()), ("Test 7B", "model.gguf"));
    assert_eq!(m.quantization.as_deref(), Some("Q4_K_M"));
    assert_eq!(m.file_state, ModelFileState::Present);
    assert_eq!(m.revision, Revision(1));
}

#[test]
fn registering_the_same_file_again_refreshes_it() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let a = core.execute(&user(), &register_cmd(&f)).expect("one");
    std::fs::write(&f, vec![1u8; 2000]).expect("rewrite");
    let list = models::list(core.app_db().conn()).expect("list");
    assert_eq!(
        list[0].summary.file_state,
        ModelFileState::Changed,
        "a changed file is noticed"
    );
    let b = core.execute(&user(), &register_cmd(&f)).expect("again");
    assert_eq!(id_of(&a.result), id_of(&b.result), "same record");
    let list = models::list(core.app_db().conn()).expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].summary.revision, Revision(2));
    assert_eq!(list[0].summary.file_size, 2000);
    assert_eq!(list[0].summary.file_state, ModelFileState::Present);
}

#[test]
fn a_moved_file_shows_as_missing() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    core.execute(&user(), &register_cmd(&f)).expect("register");
    std::fs::rename(&f, fx.dir.path().join("elsewhere.gguf")).expect("move");
    let list = models::list(core.app_db().conn()).expect("list");
    assert_eq!(list[0].summary.file_state, ModelFileState::Missing);
}

#[test]
fn an_oversize_model_is_refused_with_its_numbers() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id: Id<kinds::ModelProfile> = Id::parse(&id_of(
        &core.execute(&user(), &register_cmd(&f)).expect("r").result,
    ))
    .expect("id");
    let m = models::get(core.app_db().conn(), id).expect("get").expect("some");
    let a = models::admission(&m, 8192, 8 * 1024 * 1024 * 1024);
    // 32 layers × 8192 × (8 × 256) × 2 bytes = 1 GiB of attention cache
    assert_eq!(a.estimate.kv_cache_bytes, 1 << 30);
    assert_eq!(
        a.estimate.total_bytes,
        a.estimate.weights_bytes + a.estimate.kv_cache_bytes + a.estimate.overhead_bytes
    );
    assert!(a.fits, "{a:?}");
    // Not enough free memory once the reserve is kept back:
    let tight = a.estimate.total_bytes + models::RESERVE_BYTES - 1;
    let refused = models::admission(&m, 8192, tight);
    assert!(!refused.fits);
    assert_eq!(refused.available_bytes, tight);
    assert_eq!(refused.reserve_bytes, models::RESERVE_BYTES);
    // A shorter context fits the same memory.
    assert!(models::admission(&m, 2048, tight).fits);
}

#[test]
fn only_the_user_may_register_or_remove() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    let e = core.execute(&agent, &register_cmd(&f)).expect_err("agent");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("user").result);
    let e = core
        .execute(&agent, &remove_cmd(&id, Some(1)))
        .expect_err("agent");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    assert_eq!(models::list(core.app_db().conn()).expect("list").len(), 1);
}

#[test]
fn remove_needs_the_current_revision_and_never_touches_the_file() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("r").result);
    core.execute(&user(), &register_cmd(&f))
        .expect("refresh -> revision 2");
    let e = core
        .execute(&user(), &remove_cmd(&id, Some(1)))
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    let e = core
        .execute(&user(), &remove_cmd(&id, None))
        .expect_err("no revision");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    core.execute(&user(), &remove_cmd(&id, Some(2))).expect("remove");
    assert!(models::list(core.app_db().conn()).expect("list").is_empty());
    assert!(f.is_file(), "the model file is the user's and stays");
}

#[test]
fn incomplete_details_register_nothing() {
    let fx = Fx::new();
    let mut core = fx.core();
    let e = core
        .execute(
            &user(),
            &CommandEnvelope::new(models::REGISTER, None, json!({"path": "x"})),
        )
        .expect_err("bad");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert!(models::list(core.app_db().conn()).expect("list").is_empty());
}

fn insert_benchmark(core: &Core, id: &str, rev: u64, tps: f64) {
    core.app_db()
        .conn()
        .execute(
            "INSERT INTO model_benchmarks (task_id, model_id, model_revision, context, threads, llama_commit, runs,
                prompt_tokens, prompt_tps, generated_tokens, generation_tps, peak_memory, measured_at)
             VALUES (?1, ?2, ?3, 4096, 8, 'x', 3, 400, 50.0, 128, ?4, NULL, ?5)",
            rusqlite::params![format!("tsk_{rev}_{tps}"), id, rev, tps, csm::now_ms()],
        )
        .expect("insert");
}

#[test]
fn benchmarks_belong_to_the_model_revision_and_go_with_the_model() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("r").result);
    insert_benchmark(&core, &id, 1, 9.5);
    let m = models::list(core.app_db().conn())
        .expect("list")
        .remove(0)
        .summary;
    let b = models::latest_benchmark(core.app_db().conn(), &m)
        .expect("q")
        .expect("some");
    assert!((b.generation_tokens_per_second - 9.5).abs() < f64::EPSILON);
    // Registered again (the file may have changed): the old numbers no longer describe it.
    core.execute(&user(), &register_cmd(&f)).expect("again");
    let m = models::list(core.app_db().conn())
        .expect("list")
        .remove(0)
        .summary;
    assert!(models::latest_benchmark(core.app_db().conn(), &m)
        .expect("q")
        .is_none());
    core.execute(&user(), &remove_cmd(&id, Some(2))).expect("remove");
    let n: i64 = core
        .app_db()
        .conn()
        .query_row("SELECT COUNT(*) FROM model_benchmarks", [], |r| r.get(0))
        .expect("count");
    assert_eq!(n, 0, "results go with the model");
}

#[test]
fn only_the_user_may_queue_a_benchmark_and_it_waits_as_an_inference_task() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("r").result);
    let mut bench = CommandEnvelope::new(models::BENCHMARK, None, json!({}));
    bench.target = Some(Target {
        record_id: id.clone(),
        expected_revision: None,
    });
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert_eq!(
        core.execute(&agent, &bench).expect_err("agent").code,
        ErrorCode::AuthDenied
    );
    let out = core.execute(&user(), &bench).expect("user");
    assert_eq!(out.result["task"]["resource_class"], json!("inference"));
    assert_eq!(out.result["task"]["state"], json!("queued"));
    assert_eq!(out.result["task"]["kind"], json!(models::BENCHMARK_TASK));
}

fn appearance_cmd(kind: &str, id: &str, rev: Option<u64>, payload: serde_json::Value) -> CommandEnvelope {
    let mut c = CommandEnvelope::new(kind, None, payload);
    c.target = Some(Target {
        record_id: id.into(),
        expected_revision: rev.map(Revision),
    });
    c
}

#[test]
fn a_new_model_gets_a_standard_colour_and_restyling_never_touches_its_revision() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("r").result);
    let mid: Id<kinds::ModelProfile> = id.parse().expect("id");
    let a = models::appearance(core.app_db().conn(), mid)
        .expect("q")
        .expect("some");
    assert!(models::PALETTE.iter().any(|(_, c)| *c == a.color), "{}", a.color);
    assert_eq!(a.default_color, a.color);
    assert_eq!((a.note.as_str(), a.tags.len(), a.favorite), ("", 0, false));
    let set = json!({ "display_name": "  Phi-4  ", "note": " Great for coding. ", "tags": ["coding", "Coding", " fast "],
                      "color": "#FF00AA", "favorite": true, "remove_image": false });
    core.execute(
        &user(),
        &appearance_cmd(models::SET_APPEARANCE, &id, Some(1), set),
    )
    .expect("set");
    let a = models::appearance(core.app_db().conn(), mid)
        .expect("q")
        .expect("some");
    assert_eq!(a.display_name.as_deref(), Some("Phi-4"));
    assert_eq!(a.note, "Great for coding.");
    assert_eq!(
        a.tags,
        vec!["coding".to_string(), "fast".to_string()],
        "trimmed, case-insensitive de-dup"
    );
    assert_eq!(
        (a.color.as_str(), a.favorite, a.revision),
        ("#ff00aa", true, Revision(2))
    );
    let m = models::get(core.app_db().conn(), mid)
        .expect("get")
        .expect("some");
    assert_eq!(
        m.summary.revision,
        Revision(1),
        "approvals and benchmarks bind the model revision; styling must not move it"
    );
    // Stale edit refused; reset restores the first colour and keeps the star.
    let again = json!({ "display_name": null, "note": "", "tags": [], "color": "#000000", "favorite": false, "remove_image": false });
    let e = core
        .execute(
            &user(),
            &appearance_cmd(models::SET_APPEARANCE, &id, Some(1), again),
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    core.execute(
        &user(),
        &appearance_cmd(models::RESET_APPEARANCE, &id, Some(2), json!({})),
    )
    .expect("reset");
    let a = models::appearance(core.app_db().conn(), mid)
        .expect("q")
        .expect("some");
    assert_eq!(
        (
            a.display_name,
            a.note.as_str(),
            a.color == a.default_color,
            a.favorite
        ),
        (None, "", true, true)
    );
}

#[test]
fn appearance_edits_are_validated_and_only_the_user_may_make_them() {
    let fx = Fx::new();
    let f = fx.file("model.gguf", 1000);
    let mut core = fx.core();
    let id = id_of(&core.execute(&user(), &register_cmd(&f)).expect("r").result);
    let base = || json!({ "display_name": null, "note": "", "tags": [], "color": "#22d3ee", "favorite": false, "remove_image": false });
    let mut cases = Vec::new();
    for (k, v) in [
        ("color", json!("red")),
        ("color", json!("#12345")),
        ("color", json!("url(javascript:x)")),
        ("note", json!("x".repeat(501))),
        (
            "tags",
            json!(vec!["t"; 13]
                .iter()
                .enumerate()
                .map(|(i, _)| format!("t{i}"))
                .collect::<Vec<_>>()),
        ),
        ("tags", json!(["x".repeat(25)])),
        ("display_name", json!("n".repeat(81))),
    ] {
        let mut p = base();
        p[k] = v;
        cases.push(p);
    }
    for p in cases {
        let e = core
            .execute(
                &user(),
                &appearance_cmd(models::SET_APPEARANCE, &id, None, p.clone()),
            )
            .expect_err("invalid");
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{p}");
    }
    let agent = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    let e = core
        .execute(&agent, &appearance_cmd(models::SET_APPEARANCE, &id, None, base()))
        .expect_err("agent");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    // Removing the model removes its appearance.
    core.execute(&user(), &remove_cmd(&id, Some(1))).expect("remove");
    assert!(models::appearance(core.app_db().conn(), id.parse().expect("id"))
        .expect("q")
        .is_none());
}

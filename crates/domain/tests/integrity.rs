//! Security audit (2026-12): the project's data must agree with its hash-chained record. The
//! chain alone only proves the audit rows were not edited; these tests edit the tables the
//! instructor's reports are built from — as a student with an SQLite tool would, even putting
//! Folio's own triggers back afterwards — and show each edit is named, while the chain still
//! says "intact". They also show what an anchor (an earlier fingerprint kept elsewhere) proves.

use csm::{kinds, Actor, BackendKind, CommandEnvelope, Id, ModelUsed, Revision, Target, Usage};
use domain::migrations::{APP, PROJECT};
use domain::{assistant, documents, integrity, project, research, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

struct Fx {
    _dir: tempfile::TempDir,
    core: Core,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        research::grant(&mut policy);
        assistant::grant(&mut policy);
        documents::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        research::register(&mut core);
        assistant::register(&mut core);
        documents::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Essay" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        Self {
            _dir: dir,
            core,
            project: id,
        }
    }

    fn run(&mut self, who: Actor, ty: &str, payload: Value, target: Option<(String, u64)>) -> Value {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(&Session::new(who), &c).expect(ty).result
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }

    /// A small project: two observations, an AI session with one answer, a paper saved twice.
    fn with_work() -> (Self, String, Id<kinds::AiSession>) {
        let mut fx = Self::new();
        for t in ["Attribution took eleven days.", "Nobody reviewed the response."] {
            fx.run(
                Actor::user(),
                research::EVIDENCE_OBSERVE,
                json!({ "text": t }),
                None,
            );
        }
        let model = ModelUsed {
            backend: BackendKind::Ollama,
            model: "fake-7b".into(),
            version: None,
            temperature: 0.2,
            max_tokens: 800,
            context_window: Some(8192),
        };
        let s = fx.run(
            Actor::user(),
            assistant::SESSION_START,
            json!({ "mode": "writing", "model": model }),
            None,
        );
        let sid: Id<kinds::AiSession> = s["id"].as_str().expect("id").parse().expect("id");
        let usage = Usage {
            prompt_tokens: Some(412),
            completion_tokens: Some(30),
            elapsed_ms: 900,
        };
        let raw =
            json!({ "statements": [], "not_found": true, "suggestion": "Thresholds fix responsibility." });
        fx.run(
            Actor::System,
            assistant::EXCHANGE_RECORD,
            json!({ "session_id": sid, "question": "Suggest a sentence", "passages": [], "raw": raw.to_string(), "usage": usage }),
            None,
        );
        let d = fx.run(Actor::user(), documents::CREATE, json!({ "name": "Paper" }), None);
        let doc = d["summary"]["id"].as_str().expect("id").to_string();
        let seg = Id::<kinds::Segment>::new().to_string();
        for (rev, text) in [
            (1, "Speed removes the human."),
            (2, "Speed removes the human from the loop."),
        ] {
            fx.run(
                Actor::user(),
                documents::SAVE,
                json!({
                    "body": { "type": "doc", "content": [
                        { "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": text }] }
                    ]},
                    "origins": [{ "segment_id": seg, "origin": { "type": "typed" } }]
                }),
                Some((doc.clone(), rev)),
            );
        }
        (fx, doc, sid)
    }
}

/// Edit the database as a careful outsider would: Folio's triggers on `table` are dropped, the
/// edit is made, and the triggers are put back exactly as they were (so the structure check
/// alone would not see it).
fn force(conn: &rusqlite::Connection, table: &str, sql: &str) {
    let triggers: Vec<String> = {
        let mut st = conn
            .prepare("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?1")
            .expect("triggers");
        st.query_map([table], |r| r.get(0))
            .expect("q")
            .collect::<Result<_, _>>()
            .expect("rows")
    };
    let names: Vec<String> = {
        let mut st = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ?1")
            .expect("names");
        st.query_map([table], |r| r.get(0))
            .expect("q")
            .collect::<Result<_, _>>()
            .expect("rows")
    };
    conn.execute_batch("PRAGMA foreign_keys = OFF;").expect("fk off");
    for n in &names {
        conn.execute_batch(&format!("DROP TRIGGER \"{n}\";"))
            .expect("drop");
    }
    conn.execute_batch(sql).expect("edit");
    for t in &triggers {
        conn.execute_batch(t).expect("restore trigger");
    }
    conn.execute_batch("PRAGMA foreign_keys = ON;").expect("fk on");
}

fn areas(c: &integrity::Consistency) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = c.problems.iter().map(|p| p.area).collect();
    v.dedup();
    v
}

fn chain_intact(fx: &Fx) -> bool {
    domain::audit::verify_chain(fx.conn())
        .expect("chain")
        .broken_at
        .is_none()
}

#[test]
fn an_untouched_project_agrees_with_its_record() {
    let (fx, _, _) = Fx::with_work();
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert!(c.agrees(), "{:?}", c.problems);
    assert!(
        c.compared > 100,
        "structure, sessions, answers, passages, paper, evidence: {}",
        c.compared
    );
    assert_eq!(c.papers_not_covered, 0, "every save now records the text's hash");
    let parts = domain::provreport::ai_statement_parts(fx.conn(), "Essay", csm::now_ms()).expect("statement");
    assert!(parts.record_intact);
}

#[test]
fn a_removed_ai_session_is_named_though_the_chain_is_intact() {
    let (fx, _, sid) = Fx::with_work();
    force(
        fx.conn(),
        "ai_messages",
        &format!("DELETE FROM ai_messages WHERE session_id = '{sid}';"),
    );
    force(
        fx.conn(),
        "ai_suggestions",
        &format!("DELETE FROM ai_suggestions WHERE session_id = '{sid}';"),
    );
    force(
        fx.conn(),
        "ai_sessions",
        &format!("DELETE FROM ai_sessions WHERE id = '{sid}';"),
    );
    assert!(chain_intact(&fx), "the chain alone cannot see this");
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert!(areas(&c).contains(&"ai_sessions"), "{:?}", c.problems);
    assert!(areas(&c).contains(&"ai_answers"), "{:?}", c.problems);
    assert!(
        !areas(&c).contains(&"structure"),
        "the triggers were put back: {:?}",
        c.problems
    );
    // The instructor's statement no longer calls the record intact, and says why.
    let parts = domain::provreport::ai_statement_parts(fx.conn(), "Essay", csm::now_ms()).expect("statement");
    assert!(!parts.record_intact);
    let md = domain::provreport::markdown(&parts.blocks);
    assert!(md.contains("does not agree with its record"), "{md}");
}

#[test]
fn changed_token_counts_or_model_are_named() {
    let (fx, _, sid) = Fx::with_work();
    force(
        fx.conn(),
        "ai_messages",
        &format!(
            "UPDATE ai_messages SET prompt_tokens = 1 WHERE session_id = '{sid}' AND role = 'assistant';"
        ),
    );
    force(
        fx.conn(),
        "ai_sessions",
        &format!("UPDATE ai_sessions SET model_name = 'my-own-brain' WHERE id = '{sid}';"),
    );
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert_eq!(c.problem_count, 2, "{:?}", c.problems);
}

#[test]
fn a_passage_relabelled_or_reworded_in_its_history_is_named() {
    let (fx, _, _) = Fx::with_work();
    force(
        fx.conn(),
        "segment_history",
        r#"UPDATE segment_history SET origins = '[{"type":"pasted_external"}]' WHERE rowid = (SELECT MIN(rowid) FROM segment_history);"#,
    );
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert_eq!(areas(&c), vec!["passages"], "{:?}", c.problems);
    let (fx, _, _) = Fx::with_work();
    force(
        fx.conn(),
        "segment_history",
        "UPDATE segment_history SET text = 'Something else entirely.' WHERE rowid = (SELECT MAX(rowid) FROM segment_history);",
    );
    assert_eq!(
        areas(&integrity::check(fx.conn(), PROJECT).expect("check")),
        vec!["passages"]
    );
    let (fx, _, _) = Fx::with_work();
    force(
        fx.conn(),
        "segment_history",
        "DELETE FROM segment_history WHERE rowid = (SELECT MAX(rowid) FROM segment_history);",
    );
    assert_eq!(
        areas(&integrity::check(fx.conn(), PROJECT).expect("check")),
        vec!["passages"]
    );
}

#[test]
fn a_paper_whose_text_was_swapped_is_named() {
    let (fx, doc, _) = Fx::with_work();
    force(
        fx.conn(),
        "documents",
        &format!("UPDATE documents SET body = replace(body, 'from the loop', 'from every loop') WHERE id = '{doc}';"),
    );
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert_eq!(areas(&c), vec!["paper"], "{:?}", c.problems);
    assert!(c.problems[0]
        .detail
        .contains("not the text its last recorded save had"));
}

#[test]
fn a_dropped_or_added_trigger_is_a_change_of_structure() {
    let (fx, _, _) = Fx::with_work();
    fx.conn()
        .execute_batch("DROP TRIGGER audit_no_update;")
        .expect("drop");
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert_eq!(areas(&c), vec!["structure"], "{:?}", c.problems);
    assert!(c.problems[0].detail.contains("audit_no_update"));
    let (fx, _, _) = Fx::with_work();
    fx.conn()
        .execute_batch("CREATE TRIGGER quiet AFTER INSERT ON audit BEGIN SELECT 1; END;")
        .expect("add");
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert!(
        c.problems.iter().any(|p| p.detail.contains("quiet")),
        "{:?}",
        c.problems
    );
}

#[test]
fn evidence_and_events_without_each_other_are_named() {
    let (fx, _, _) = Fx::with_work();
    force(
        fx.conn(),
        "evidence",
        "CREATE TEMP TABLE t AS SELECT * FROM evidence LIMIT 1;
         UPDATE t SET id = 'evd_00000000000000000000000000000001';
         INSERT INTO evidence SELECT * FROM t;
         DROP TABLE t;",
    );
    let c = integrity::check(fx.conn(), PROJECT).expect("check");
    assert!(
        c.problems.iter().any(|p| p.area == "evidence"
            && p.record_id.as_deref() == Some("evd_00000000000000000000000000000001")),
        "{:?}",
        c.problems
    );
}

#[test]
fn an_earlier_fingerprint_anchors_everything_before_it() {
    let (mut fx, _, _) = Fx::with_work();
    let earlier = domain::audit::verify_chain(fx.conn()).expect("chain");
    // More work after the checkpoint: the earlier fingerprint is still found, at its place.
    fx.run(
        Actor::user(),
        research::EVIDENCE_OBSERVE,
        json!({ "text": "A later note." }),
        None,
    );
    let a = domain::audit::find_anchor(fx.conn(), &earlier.head.to_uppercase()).expect("anchor");
    assert_eq!(a.found_at, Some(earlier.rows));
    assert_eq!(a.events, earlier.rows + 1);
    // The same work done again from scratch (as a rebuilt record would be) has another history:
    // the checkpoint's fingerprint is not in it.
    let (again, _, _) = Fx::with_work();
    let b = domain::audit::find_anchor(again.conn(), &earlier.head).expect("anchor");
    assert_eq!(b.found_at, None);
    // A change before the anchor breaks the chain there, and the anchor is not found.
    force(
        fx.conn(),
        "audit",
        "UPDATE audit SET payload = replace(payload, 'eleven', 'twelve') WHERE seq = 1;",
    );
    let c = domain::audit::find_anchor(fx.conn(), &earlier.head).expect("anchor");
    assert_eq!((c.found_at, c.broken_at), (None, Some(1)));
    // Nonsense is simply not found.
    assert_eq!(
        domain::audit::find_anchor(fx.conn(), "not a hash")
            .expect("a")
            .found_at,
        None
    );
}

//! The writing checker's records: rules turned off per paper, issues ignored once, the project's
//! dictionary, recorded checks of the saved paper, suggestions applied with origin
//! `writing_check{rule}` (not AI), and the writing summary built from all of it.

#![allow(clippy::unwrap_used)]

use csm::{
    kinds, Actor, ChangeOrigin, CommandEnvelope, DocumentView, ErrorCode, Id, Target, WritingCategory,
    WritingOrigin,
};
use domain::migrations::APP;
use domain::{documents, maps, project, writing, Core, Policy, Session};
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

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn para(id: &str, text: &str) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": text }] })
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        documents::grant(&mut policy);
        writing::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        documents::register(&mut core);
        writing::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        Fx {
            _dir: dir,
            core,
            project: id,
        }
    }
    fn run(
        &mut self,
        who: &Session,
        ty: &str,
        payload: Value,
        target: Option<(String, Option<u64>)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: r.map(csm::Revision),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }
    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }
    fn on_doc(&mut self, d: &DocumentView, ty: &str, payload: Value) -> Result<Value, csm::ErrorEnvelope> {
        self.run(&user(), ty, payload, Some((d.summary.id.to_string(), None)))
    }
    fn save(&mut self, d: &DocumentView, body: Value, origins: Value) -> DocumentView {
        let v = self
            .run(
                &user(),
                documents::SAVE,
                json!({ "body": body, "origins": origins }),
                Some((d.summary.id.to_string(), Some(d.summary.revision.0))),
            )
            .expect("save");
        serde_json::from_value(v).expect("view")
    }
    fn events(&self, ty: &str) -> i64 {
        self.conn()
            .query_row("SELECT COUNT(*) FROM audit WHERE event_type = ?1", [ty], |r| {
                r.get(0)
            })
            .expect("audit")
    }
}

#[test]
fn choices_checks_and_summary() {
    let mut fx = Fx::new();
    let d: DocumentView = serde_json::from_value(
        fx.run(&user(), documents::CREATE, json!({ "name": "Essay" }), None)
            .expect("create"),
    )
    .expect("view");
    let (a, b, q) = (seg(), seg(), seg());
    let body = json!({ "type": "doc", "content": [
        para(&a, "The resluts were clear and the Ngata reforms didn't help."),
        { "type": "blockquote", "attrs": { "segmentId": q }, "content": [para(&b, "Its a misteak, they was wrong.")] },
    ]});
    let d = fx.save(&d, body, json!([]));

    // The saved body is read as the editor sends it.
    let segs = writing::segments_of(
        &documents::get(fx.conn(), d.summary.id)
            .expect("read")
            .expect("doc")
            .body,
    );
    assert_eq!(segs.len(), 2);
    assert_eq!(segs[1].kind, csm::WritingBlockKind::Blockquote);

    // First recorded check.
    let r = fx.on_doc(&d, writing::RECORD, json!({})).expect("record");
    assert_eq!(r["recorded"], true);
    // Recording the same revision again changes nothing.
    assert_eq!(
        fx.on_doc(&d, writing::RECORD, json!({})).expect("again")["recorded"],
        false
    );
    let (report, _, _) = writing::check_saved(fx.conn(), d.summary.id).unwrap().unwrap();
    let rules: Vec<&str> = report.issues.iter().map(|i| i.rule.as_str()).collect();
    assert!(
        rules.contains(&"spelling")
            && rules.contains(&"contraction")
            && rules.contains(&"blockquote_uncited"),
        "{rules:?}"
    );
    // Nothing inside the block quotation is corrected.
    assert!(report
        .issues
        .iter()
        .filter(|i| i.segment_id == b)
        .all(|i| i.rule == "blockquote_uncited"));

    // The student's choices.
    fx.on_doc(
        &d,
        writing::RULE_SET,
        json!({ "rule": "contraction", "on": false }),
    )
    .expect("rule off");
    fx.run(&user(), writing::WORD_ADD, json!({ "word": "Ngata" }), None)
        .expect("word");
    fx.on_doc(&d, writing::IGNORE, json!({ "segment_id": b, "rule": "blockquote_uncited", "flagged": "Its a misteak, they was wrong.", "category": "evidence" })).expect("ignore");
    fx.on_doc(&d, writing::DIALECT_SET, json!({ "dialect": "uk" }))
        .expect("dialect");
    let s = writing::settings(fx.conn(), d.summary.id).unwrap();
    assert_eq!(s.rules_off, vec!["contraction"]);
    assert_eq!(s.words, vec!["ngata"]);
    assert_eq!(s.dialect, csm::WritingDialect::Uk);
    let (report, _, _) = writing::check_saved(fx.conn(), d.summary.id).unwrap().unwrap();
    let flagged: Vec<&str> = report.issues.iter().map(|i| i.flagged.as_str()).collect();
    assert_eq!(flagged, vec!["resluts"], "{:?}", report.issues);
    assert!(report.hidden >= 2);

    // Refusals: a malformed rule, a word with digits, removing a word never added, the assistant.
    let e = fx
        .on_doc(&d, writing::RULE_SET, json!({ "rule": "Bad Rule!", "on": false }))
        .unwrap_err();
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert!(fx
        .run(&user(), writing::WORD_ADD, json!({ "word": "abc123" }), None)
        .is_err());
    assert_eq!(
        fx.run(&user(), writing::WORD_REMOVE, json!({ "word": "never" }), None)
            .unwrap_err()
            .code,
        ErrorCode::NotFoundRecord
    );
    let ai = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert!(fx
        .run(&ai, writing::WORD_ADD, json!({ "word": "model" }), None)
        .is_err());

    // The student applies the spelling suggestion: recorded as a writing check, not AI.
    let body = json!({ "type": "doc", "content": [
        para(&a, "The results were clear and the Ngata reforms didn't help."),
        { "type": "blockquote", "attrs": { "segmentId": q }, "content": [para(&b, "Its a misteak, they was wrong.")] },
    ]});
    let d = fx.save(
        &d,
        body,
        json!([{ "segment_id": a, "origin": { "type": "writing_check", "rule": "spelling" } }]),
    );
    let h = documents::segment_history(fx.conn(), d.summary.id, &a).unwrap();
    assert_eq!(
        h.versions.last().unwrap().origins,
        vec![ChangeOrigin::WritingCheck {
            rule: "spelling".into(),
            flagged: None,
            fix: None,
            at: None,
        }]
    );
    // A malformed rule in an origin is refused.
    let bad = fx.run(&user(), documents::SAVE, json!({ "body": { "type": "doc", "content": [para(&a, "x")] }, "origins": [{ "segment_id": a, "origin": { "type": "writing_check", "rule": "No!" } }] }), Some((d.summary.id.to_string(), Some(d.summary.revision.0))));
    assert!(bad.is_err());
    // The contribution timeline names it as a writing check.
    let tl = maps::timeline(fx.conn(), csm::now_ms(), 100).unwrap();
    assert!(
        serde_json::to_string(&tl).unwrap().contains("writing_check"),
        "{tl:?}"
    );
    let _ = WritingOrigin::WritingCheck;

    fx.on_doc(&d, writing::RECORD, json!({})).expect("record 2");
    let sum = writing::summary(fx.conn()).unwrap();
    assert_eq!(sum.points.len(), 2);
    let spelling = |v: &[csm::WritingCategoryCount]| {
        v.iter()
            .find(|c| c.category == WritingCategory::Spelling)
            .map(|c| c.count)
            .unwrap_or(0)
    };
    // "resluts" (the unknown name "Ngata" is not flagged since ADR-0050 §7: no near match).
    assert!(spelling(&sum.points[0].open) >= 1);
    assert_eq!(spelling(&sum.points[1].open), 0);
    assert!(spelling(&sum.points[1].no_longer_flagged) >= 1);
    assert_eq!(spelling(&sum.applied), 1);
    assert_eq!(sum.applied_rules[0].rule, "spelling");
    assert_eq!(sum.ignored, 1);
    assert_eq!(sum.words_added, 1);
    assert_eq!(sum.rules_off.len(), 1);

    // Every choice is audited.
    for ev in [
        "writing.rule.turned_off",
        "writing.word.added",
        "writing.issue.ignored",
        "writing.dialect.changed",
        "writing.check.recorded",
    ] {
        assert!(fx.events(ev) >= 1, "{ev}");
    }
    // Recorded checks are kept as recorded.
    assert!(fx.conn().execute("DELETE FROM writing_checks", []).is_err());
}

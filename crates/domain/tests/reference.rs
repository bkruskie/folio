//! The Reference panel's records: online look-ups only on request and never under strict
//! isolation (recorded), packs installed and removed (recorded, file name only), a paper's
//! spelling check accepting an installed pack's words only when the student turns it on, and
//! thesaurus changes recorded with origin `thesaurus`.

#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use csm::{
    kinds, Actor, ChangeOrigin, CommandEnvelope, DocumentView, ErrorCode, Id, PackKind, PackView, Target,
    WritingCategory, WritingOrigin,
};
use domain::migrations::APP;
use domain::{documents, maps, project, reference, settings, writing, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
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
        settings::grant(&mut policy);
        reference::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        documents::register(&mut core);
        writing::register(&mut core);
        settings::register(&mut core);
        reference::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Language paper" })),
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
            dir,
            core,
            project: id,
        }
    }
    fn app(
        &mut self,
        ty: &str,
        payload: Value,
        target: Option<(&str, Option<u64>)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, None, payload);
        c.target = target.map(|(r, rev)| Target {
            record_id: r.into(),
            expected_revision: rev.map(csm::Revision),
        });
        self.core.execute(&user(), &c).map(|o| o.result)
    }
    fn proj(
        &mut self,
        ty: &str,
        payload: Value,
        target: Option<(String, Option<u64>)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: r.map(csm::Revision),
        });
        self.core.execute(&user(), &c).map(|o| o.result)
    }
    fn app_events(&self, ty: &str) -> Vec<Value> {
        let mut st = self
            .core
            .app_db()
            .conn()
            .prepare("SELECT payload FROM audit WHERE event_type = ?1 ORDER BY seq")
            .expect("audit");
        st.query_map([ty], |r| r.get::<_, String>(0))
            .expect("rows")
            .map(|p| serde_json::from_str(&p.expect("row")).expect("json"))
            .collect()
    }
}

#[test]
fn online_look_ups_are_refused_under_strict_isolation_and_recorded_when_allowed() {
    let mut fx = Fx::new();
    let e = fx
        .app(
            reference::ONLINE_OPEN,
            json!({ "service": "urban_dictionary", "term": "rizz" }),
            None,
        )
        .expect_err("strict isolation is on by default");
    assert!(
        e.summary.contains("Strict network isolation is on"),
        "{}",
        e.summary
    );
    assert!(fx.app_events("reference.online.requested").is_empty());
    fx.app(
        settings::SET_NETWORK,
        json!({ "strict_isolation": false }),
        Some(("network", Some(0))),
    )
    .expect("off");
    let r = fx
        .app(
            reference::ONLINE_OPEN,
            json!({ "service": "urban_dictionary", "term": "rizz" }),
            None,
        )
        .expect("allowed");
    assert_eq!(r["url"], "https://www.urbandictionary.com/define.php?term=rizz");
    let ev = fx.app_events("reference.online.requested");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0]["service"], "urban_dictionary");
    assert_eq!(ev[0]["term"], "rizz");
    // A pack's download page, and nonsense refused.
    let r = fx
        .app(
            reference::ONLINE_OPEN,
            json!({ "service": "kiwix", "term": "" }),
            None,
        )
        .expect("page");
    assert_eq!(r["url"], "https://library.kiwix.org/");
    let e = fx
        .app(
            reference::ONLINE_OPEN,
            json!({ "service": "http://evil.example", "term": "x" }),
            None,
        )
        .expect_err("unknown service");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    // Strict isolation back on: refused again.
    fx.app(
        settings::SET_NETWORK,
        json!({ "strict_isolation": true }),
        Some(("network", Some(1))),
    )
    .expect("on");
    assert!(fx
        .app(
            reference::ONLINE_OPEN,
            json!({ "service": "wiktionary", "term": "rizz" }),
            None
        )
        .is_err());
    assert_eq!(fx.app_events("reference.online.requested").len(), 2);
}

fn view(id: &str, fingerprint: &str) -> PackView {
    PackView {
        id: id.into(),
        kind: PackKind::Dictionary,
        name: "Test slang".into(),
        version: "1".into(),
        language: Some("en".into()),
        licence: "CC BY-SA 4.0".into(),
        licence_url: None,
        attribution: "Test contributors".into(),
        publisher: None,
        source_url: None,
        data_date: Some("2026-11-20".into()),
        entries: 1,
        fingerprint: fingerprint.into(),
        file_name: "slang.folio-dict".into(),
        size_bytes: 10,
        installed_at: 1,
        spelling: false,
        problem: None,
    }
}

#[test]
fn packs_are_recorded_by_name_and_fingerprint_and_removed_by_the_student() {
    let mut fx = Fx::new();
    let file = fx.dir.path().join("reference/packs/test-slang.folio-dict");
    fx.app(
        reference::PACK_INSTALL,
        json!({ "view": view("test-slang", "abc"), "file": file.to_string_lossy() }),
        None,
    )
    .expect("installed");
    let list = reference::installed(fx.core.app_db().conn()).expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].0.licence, "CC BY-SA 4.0");
    let ev = fx.app_events("reference.pack.installed");
    assert_eq!(ev[0]["fingerprint"], "abc");
    assert_eq!(ev[0]["file_name"], "slang.folio-dict");
    assert!(
        !ev[0].to_string().contains("reference/packs"),
        "no folder in the record"
    );
    // A new version replaces the old one and says so.
    let mut v2 = view("test-slang", "def");
    v2.version = "2".into();
    let r = fx
        .app(reference::PACK_INSTALL, json!({ "view": v2, "file": "x" }), None)
        .expect("v2");
    assert_eq!(r["replaced_version"], "1");
    let r = fx
        .app(reference::PACK_REMOVE, json!({}), Some(("test-slang", None)))
        .expect("removed");
    assert_eq!(r["file"], "x");
    assert!(reference::installed(fx.core.app_db().conn())
        .expect("list")
        .is_empty());
    assert_eq!(fx.app_events("reference.pack.removed").len(), 1);
    assert!(fx
        .app(reference::PACK_REMOVE, json!({}), Some(("test-slang", None)))
        .is_err());
}

#[test]
fn a_pack_counts_for_spelling_only_in_papers_that_turn_it_on() {
    let mut fx = Fx::new();
    // A pack with the word "rizz", open in this process.
    let path = fx.dir.path().join("slang.folio-dict");
    let mut w = ::reference::pack::PackWriter::create(
        &path,
        &[
            ("id", "test-slang"),
            ("name", "Test slang"),
            ("version", "1"),
            ("licence", "CC BY-SA 4.0"),
            ("attribution", "Test contributors"),
        ],
    )
    .expect("pack");
    w.add(&csm::PackEntry {
        word: "rizz".into(),
        pos: Some("noun".into()),
        etymology: None,
        senses: vec![::reference::pack::sense("Charm (test).", &["slang"], &[])],
        forms: vec![],
        pronunciations: vec![],
    })
    .expect("add");
    let fp = w.finish().expect("finish");
    let pack = ::reference::pack::DictPack::open(&path, &fp).expect("open");
    ::reference::pack::registry()
        .write()
        .expect("lock")
        .insert("test-slang".into(), Arc::new(pack));

    let d: DocumentView = serde_json::from_value(
        fx.proj(documents::CREATE, json!({ "name": "Essay" }), None)
            .expect("create"),
    )
    .expect("view");
    let a = Id::<kinds::Segment>::new().to_string();
    let saved = fx
        .proj(
            documents::SAVE,
            json!({ "body": { "type": "doc", "content": [para(&a, "Her rizz was the topic of the survey.")] }, "origins": [] }),
            Some((d.summary.id.to_string(), Some(d.summary.revision.0))),
        )
        .expect("save");
    let d: DocumentView = serde_json::from_value(saved).expect("view");
    let flagged = |fx: &Fx| {
        let (r, _, _) = writing::check_saved(fx.core.project_db().expect("db").conn(), d.summary.id)
            .expect("check")
            .expect("paper");
        r.issues
            .iter()
            .any(|i| i.category == WritingCategory::Spelling && i.flagged == "rizz")
    };
    assert!(flagged(&fx), "flagged until the student chooses");
    fx.proj(
        reference::SPELLING_SET,
        json!({ "pack_id": "test-slang", "on": true }),
        Some((d.summary.id.to_string(), None)),
    )
    .expect("on");
    assert!(!flagged(&fx), "the pack's words count once turned on");
    assert_eq!(
        reference::spelling_packs(
            fx.core.project_db().expect("db").conn(),
            &d.summary.id.to_string()
        )
        .expect("list"),
        vec!["test-slang"]
    );
    fx.proj(
        reference::SPELLING_SET,
        json!({ "pack_id": "test-slang", "on": false }),
        Some((d.summary.id.to_string(), None)),
    )
    .expect("off");
    assert!(flagged(&fx));
    let n: i64 = fx
        .core
        .project_db()
        .expect("db")
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type LIKE 'reference.pack.spelling_%'",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    assert_eq!(n, 2);
}

#[test]
fn a_thesaurus_change_is_recorded_with_its_origin_and_counted_apart_from_ai() {
    let mut fx = Fx::new();
    let d: DocumentView = serde_json::from_value(
        fx.proj(documents::CREATE, json!({ "name": "Essay" }), None)
            .expect("create"),
    )
    .expect("view");
    let a = Id::<kinds::Segment>::new().to_string();
    let save = |fx: &mut Fx,
                d: &DocumentView,
                text: &str,
                origins: Value|
     -> Result<DocumentView, csm::ErrorEnvelope> {
        fx.proj(
            documents::SAVE,
            json!({ "body": { "type": "doc", "content": [para(&a, text)] }, "origins": origins }),
            Some((d.summary.id.to_string(), Some(d.summary.revision.0))),
        )
        .map(|v| serde_json::from_value(v).expect("view"))
    };
    let d = save(
        &mut fx,
        &d,
        "The researchers ran a survey.",
        json!([{ "segment_id": a, "origin": { "type": "typed" } }]),
    )
    .expect("typed");
    let origin = ChangeOrigin::Thesaurus {
        word: "ran".into(),
        replacement: "conducted".into(),
        sense: "wn31:91234".into(),
    };
    let d = save(
        &mut fx,
        &d,
        "The researchers conducted a survey.",
        json!([{ "segment_id": a, "origin": origin }]),
    )
    .expect("thesaurus");
    let h = documents::segment_history(fx.core.project_db().expect("db").conn(), d.summary.id, &a)
        .expect("history");
    assert!(
        h.versions.iter().any(|c| c.origins.contains(&origin)),
        "{:?}",
        h.versions
    );
    // Malformed thesaurus reports are refused.
    let bad = ChangeOrigin::Thesaurus {
        word: "ran".into(),
        replacement: "<script>".into(),
        sense: "wn31:1".into(),
    };
    assert!(save(
        &mut fx,
        &d,
        "The researchers conducted a survey!",
        json!([{ "segment_id": a, "origin": bad }])
    )
    .is_err());
    // The contribution timeline names it as a thesaurus change, not AI.
    let t = maps::timeline(fx.core.project_db().expect("db").conn(), csm::now_ms(), 500).expect("timeline");
    let counted = t
        .writing
        .iter()
        .any(|o| o.origin == WritingOrigin::Thesaurus && o.changes >= 1);
    assert!(counted, "{:?}", t.writing);
}

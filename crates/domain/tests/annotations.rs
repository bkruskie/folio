//! Source viewer: highlights and notes are kept at their exact place, never deleted (removing
//! hides them, with an event), never evidence until the student says so (one step, same place);
//! the process record gets where and which colour, never the source's words; the research
//! activity counts highlights per source; and PDF pages read by OCR are reported as such.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, Id, Revision, Target, TextLocator, TextOrigin};
use domain::annotations::{self as ann};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::provenance as prov;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{claims, learning, project, research, tasks, vision, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

fn line_extractor() -> Extractor {
    Arc::new(|path: &Path, _media: &str| {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut segments = Vec::new();
        let mut offset = 0u32;
        for (i, line) in text.split('\n').enumerate() {
            let len = line.chars().count() as u32;
            if !line.trim().is_empty() {
                segments.push((
                    line.to_string(),
                    TextLocator {
                        line_start: i as u32 + 1,
                        line_end: i as u32 + 1,
                        char_start: offset,
                        char_end: offset + len,
                        page: Some(i as u32 + 1),
                    },
                ));
            }
            offset += len + 1;
        }
        // A "mixed PDF" stand-in: its second page was read by OCR.
        let mixed = text.contains("read by OCR");
        Ok(Extracted {
            pages: mixed.then_some(2),
            ocr_pages: if mixed { vec![2] } else { Vec::new() },
            text,
            segments,
            ..Default::default()
        })
    })
}

const ARTICLE: &str = "Debates over autonomous systems inherited the vocabulary of kinetic weapons.\n\
The engineer who sets the threshold has made the decision.\n";

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}
fn assistant() -> Session {
    Session::new(Actor::Assistant {
        session_id: Id::new(),
    })
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        assets::grant(&mut policy);
        tasks::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        prov::grant(&mut policy);
        learning::grant(&mut policy);
        ann::grant(&mut policy);
        vision::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        prov::register(&mut core);
        learning::register(&mut core);
        ann::register(&mut core);
        vision::register(&mut core);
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
        let sched = Scheduler::start(SchedulerConfig {
            app_db: dir.path().join("app.sqlite"),
            app_db_version: domain::migrations::APP_DB_VERSION,
            data_root: dir.path().to_path_buf(),
            limits: SchedulerConfig::default_limits(),
            notify: Arc::new(|| {}),
        });
        for (kind, job) in assets::jobs(line_extractor()) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
        }
    }

    fn import(&mut self, name: &str, body: &str) -> Id<kinds::SourceAsset> {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, body).expect("write");
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
        self.core.execute(&user(), &c).expect("queued");
        self.sched.poke();
        assert!(self.sched.wait_idle(Duration::from_secs(15)), "import finished");
        assets::list(self.conn())
            .expect("list")
            .into_iter()
            .find(|a| a.name == name)
            .expect("imported")
            .id
    }

    fn run(
        &mut self,
        who: &Session,
        ty: &str,
        payload: Value,
        target: Option<(String, u64)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }
}

fn ok(r: Result<Value, csm::ErrorEnvelope>) -> Value {
    r.unwrap_or_else(|e| panic!("refused: {}", e.summary))
}

fn events(fx: &Fx, ty: &str) -> Vec<Value> {
    let mut st = fx
        .conn()
        .prepare("SELECT payload FROM audit WHERE event_type = ?1 ORDER BY seq")
        .expect("prep");
    st.query_map([ty], |r| r.get::<_, String>(0))
        .expect("q")
        .map(|s| serde_json::from_str(&s.expect("row")).expect("json"))
        .collect()
}

/// Character position of `words` in ARTICLE.
fn at(words: &str) -> (u32, u32) {
    let byte = ARTICLE.find(words).expect("in article");
    let start = ARTICLE[..byte].chars().count() as u32;
    (start, start + words.chars().count() as u32)
}

#[test]
fn a_highlight_keeps_its_exact_place_and_is_not_evidence() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (s, e) = at("sets the threshold");
    let h = ok(fx.run(
        &user(),
        ann::HIGHLIGHT_ADD,
        json!({ "asset_id": asset, "char_start": s, "char_end": e, "colour": "sage" }),
        None,
    ));
    assert_eq!(
        h["text"], "sets the threshold",
        "words cut by Folio from the stored text"
    );
    assert_eq!(h["page"], 2);
    assert_eq!(h["line_start"], 2);
    assert_eq!(h["colour"], "sage");
    assert_eq!(h["evidence_id"], Value::Null);
    // A highlight is not evidence.
    assert!(research::evidence(fx.conn(), None).expect("ev").is_empty());

    // The record: where and which colour, never the source's words.
    let added = events(&fx, "research.highlight_added");
    assert_eq!(added.len(), 1);
    assert_eq!(added[0]["char_start"], s);
    assert_eq!(added[0]["page"], 2);
    assert!(
        !added[0].to_string().contains("threshold"),
        "no source words in the record: {}",
        added[0]
    );
    // Counted per source in the research activity.
    let u = prov::source_use(fx.conn()).expect("use");
    assert_eq!(u.iter().find(|u| u.asset_id == asset).expect("row").highlights, 1);

    // Refusals: across passages, empty, outside, unknown file, and nothing typed is accepted.
    let (a, _) = at("Debates");
    let (_, b) = at("threshold");
    for bad in [
        json!({ "asset_id": asset, "char_start": a, "char_end": b, "colour": "gold" }),
        json!({ "asset_id": asset, "char_start": 5, "char_end": 5, "colour": "gold" }),
        json!({ "asset_id": asset, "char_start": 0, "char_end": 7, "colour": "orange" }),
        json!({ "asset_id": asset, "char_start": 0, "char_end": 7, "colour": "gold", "text": "invented" }),
        json!({ "asset_id": Id::<kinds::SourceAsset>::new(), "char_start": 0, "char_end": 7, "colour": "gold" }),
    ] {
        assert!(
            fx.run(&user(), ann::HIGHLIGHT_ADD, bad.clone(), None).is_err(),
            "{bad}"
        );
    }
    // Only the student highlights.
    let e = fx
        .run(
            &assistant(),
            ann::HIGHLIGHT_ADD,
            json!({ "asset_id": asset, "char_start": 0, "char_end": 7, "colour": "gold" }),
            None,
        )
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
}

#[test]
fn one_step_turns_a_highlight_into_evidence_at_the_same_place() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (s, e) = at("has made the decision");
    let h = ok(fx.run(
        &user(),
        ann::HIGHLIGHT_ADD,
        json!({ "asset_id": asset, "char_start": s, "char_end": e, "colour": "gold" }),
        None,
    ));
    let hid = h["id"].as_str().expect("id").to_string();
    let r = ok(fx.run(
        &user(),
        ann::HIGHLIGHT_TO_EVIDENCE,
        json!({ "kind": "quote" }),
        Some((hid.clone(), 1)),
    ));
    let ev = research::evidence(fx.conn(), None).expect("ev");
    assert_eq!(ev.len(), 1);
    let l = ev[0].locator.expect("place");
    assert_eq!((l.char_start, l.char_end, l.page), (s, e, Some(2)));
    assert_eq!(ev[0].text, "has made the decision");
    assert_eq!(r["highlight"]["evidence_id"], json!(ev[0].id));
    assert_eq!(events(&fx, "evidence.captured").len(), 1);
    assert_eq!(events(&fx, "research.highlight_made_evidence").len(), 1);
    // Once only; and a stale revision is refused.
    assert!(fx
        .run(
            &user(),
            ann::HIGHLIGHT_TO_EVIDENCE,
            json!({ "kind": "quote" }),
            Some((hid.clone(), 2))
        )
        .is_err());
    let e = fx
        .run(
            &user(),
            ann::HIGHLIGHT_RECOLOUR,
            json!({ "colour": "rose" }),
            Some((hid.clone(), 1)),
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
    let v = ok(fx.run(
        &user(),
        ann::HIGHLIGHT_RECOLOUR,
        json!({ "colour": "rose" }),
        Some((hid, 2)),
    ));
    assert_eq!(v["colour"], "rose");
    assert_eq!(v["revision"], 3);
}

#[test]
fn notes_belong_to_a_highlight_or_a_page_and_removal_only_hides() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (s, e) = at("kinetic weapons");
    let h = ok(fx.run(
        &user(),
        ann::HIGHLIGHT_ADD,
        json!({ "asset_id": asset, "char_start": s, "char_end": e, "colour": "sky" }),
        None,
    ));
    let hid = h["id"].as_str().expect("id").to_string();
    let n1 = ok(fx.run(
        &user(),
        ann::NOTE_ADD,
        json!({ "asset_id": asset, "highlight_id": hid, "text": "Compare with Arkin." }),
        None,
    ));
    assert_eq!(n1["page"], 1, "a highlight's note takes its page");
    let n2 = ok(fx.run(
        &user(),
        ann::NOTE_ADD,
        json!({ "asset_id": asset, "page": 2, "text": "The key page." }),
        None,
    ));
    assert_eq!(n2["highlight_id"], Value::Null);
    // A page that has no text, an empty note, and a note on another source's highlight: refused.
    assert!(fx
        .run(
            &user(),
            ann::NOTE_ADD,
            json!({ "asset_id": asset, "page": 9, "text": "x" }),
            None
        )
        .is_err());
    assert!(fx
        .run(
            &user(),
            ann::NOTE_ADD,
            json!({ "asset_id": asset, "text": "   " }),
            None
        )
        .is_err());
    let other = fx.import("other.txt", "Another source entirely.\n");
    assert!(fx
        .run(
            &user(),
            ann::NOTE_ADD,
            json!({ "asset_id": other, "highlight_id": hid, "text": "x" }),
            None
        )
        .is_err());

    // Remove: hidden, with an event; kept in the database; cannot be removed twice.
    ok(fx.run(&user(), ann::HIGHLIGHT_REMOVE, json!({}), Some((hid.clone(), 1))));
    let nid = n2["id"].as_str().expect("id").to_string();
    ok(fx.run(&user(), ann::NOTE_REMOVE, json!({}), Some((nid.clone(), 1))));
    assert!(fx
        .run(&user(), ann::HIGHLIGHT_REMOVE, json!({}), Some((hid.clone(), 2)))
        .is_err());
    assert!(fx
        .run(&user(), ann::NOTE_REMOVE, json!({}), Some((nid, 2)))
        .is_err());
    assert_eq!(events(&fx, "research.highlight_removed").len(), 1);
    assert_eq!(events(&fx, "research.note_removed").len(), 1);
    let a = ann::annotations(fx.conn(), asset).expect("list");
    assert_eq!(a.highlights.len(), 1);
    assert!(a.highlights[0].removed);
    assert_eq!(a.notes.len(), 2);
    assert_eq!(a.notes.iter().filter(|n| n.removed).count(), 1);
    // A removed highlight takes no new notes and cannot become evidence.
    assert!(fx
        .run(
            &user(),
            ann::NOTE_ADD,
            json!({ "asset_id": asset, "highlight_id": hid, "text": "late" }),
            None
        )
        .is_err());
    // The database itself refuses deletion and changes to the place or the words.
    let c = fx.conn();
    assert!(c.execute("DELETE FROM highlights", []).is_err());
    assert!(c.execute("DELETE FROM source_notes", []).is_err());
    assert!(c.execute("UPDATE highlights SET text = 'changed'", []).is_err());
    assert!(c.execute("UPDATE highlights SET char_start = 0", []).is_err());
    assert!(c.execute("UPDATE source_notes SET text = 'changed'", []).is_err());
    assert!(c.execute("UPDATE highlights SET removed_at = NULL", []).is_err());
    // The record chain is intact.
    assert!(domain::audit::verify_chain(c)
        .expect("verify")
        .broken_at
        .is_none());
}

#[test]
fn highlights_made_while_recording_is_paused_are_kept_but_not_counted_as_activity() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    ok(fx.run(&user(), prov::PAUSE, json!({}), None));
    let (s, e) = at("threshold");
    ok(fx.run(
        &user(),
        ann::HIGHLIGHT_ADD,
        json!({ "asset_id": asset, "char_start": s, "char_end": e, "colour": "gold" }),
        None,
    ));
    assert_eq!(ann::annotations(fx.conn(), asset).expect("a").highlights.len(), 1);
    let u = prov::source_use(fx.conn()).expect("use");
    assert_eq!(u.iter().find(|u| u.asset_id == asset).expect("row").highlights, 0);
}

#[test]
fn pages_read_by_ocr_are_reported_page_by_page() {
    let mut fx = Fx::new();
    let mixed = fx.import("mixed.txt", "A text page.\nA scanned page read by OCR.\n");
    let plain = fx.import("plain.txt", ARTICLE);
    let v = vision::visual(fx.conn(), mixed).expect("v").expect("visual");
    assert_eq!(v.ocr_pages, vec![2]);
    assert_eq!(
        v.text_origin,
        TextOrigin::TextLayer,
        "the text layer stays the main origin"
    );
    assert_eq!(v.pages, Some(2));
    let v = vision::visual(fx.conn(), plain).expect("v").expect("visual");
    assert!(v.ocr_pages.is_empty());
}

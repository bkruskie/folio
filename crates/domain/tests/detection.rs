//! Source details detected from files (ADR-0048): every value keeps its place and reliability;
//! disagreeing places are all shown; reference-file entries become sources only when the
//! student adds them; older files are looked at again in the background without touching what
//! the student typed or verified; and the rare updates (withdrawing a claim link, editing a
//! note, changing a verified field) are always recorded.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use csm::{
    kinds, Actor, ClaimView, CommandEnvelope, DetectConfidence, ErrorCode, FieldOrigin, Id, Revision,
    SourceKind, SourceView, Target, TextLocator,
};
use domain::annotations as ann;
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::sourcedetails::{self as sd, Detail, Detector, FileDetails, RefEntry};
use domain::{claims, project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

/// One segment per line, page = line number. A first line holding JSON is what the extractor
/// child detected in the file (`FileDetails`); it is not part of the text.
fn extractor() -> Extractor {
    Arc::new(|path: &Path, _media: &str| {
        let raw = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let (details, text) = match raw.split_once('\n') {
            Some((first, rest)) if first.starts_with('{') => (
                Some(serde_json::from_str::<FileDetails>(first).map_err(|e| e.to_string())?),
                rest.to_string(),
            ),
            _ => (None, raw),
        };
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
        Ok(Extracted {
            text,
            segments,
            details,
            ..Default::default()
        })
    })
}

fn detail(field: &str, value: &str, found_in: &str, confidence: DetectConfidence) -> Detail {
    Detail {
        field: field.into(),
        value: value.into(),
        raw: None,
        found_in: found_in.into(),
        page: None,
        confidence,
    }
}

/// A first page's text and page, as handed to the detector.
type FirstPage = (String, Option<u32>);

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
    /// What the background detector answers, and the first-page text it was given.
    answer: Arc<Mutex<FileDetails>>,
    seen: Arc<Mutex<Vec<FirstPage>>>,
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
        ann::grant(&mut policy);
        sd::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        ann::register(&mut core);
        sd::register(&mut core);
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
        for (kind, job) in assets::jobs(extractor()) {
            sched.register(kind, job);
        }
        let answer = Arc::new(Mutex::new(FileDetails::default()));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (a, s) = (answer.clone(), seen.clone());
        let detector: Detector = Arc::new(
            move |_path: &Path, _media: &str, first: Option<(&str, Option<u32>)>| {
                if let Some((t, p)) = first {
                    s.lock().expect("lock").push((t.to_string(), p));
                }
                Ok(a.lock().expect("lock").clone())
            },
        );
        for (kind, job) in sd::jobs(detector) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
            answer,
            seen,
        }
    }

    fn import(&mut self, name: &str, body: &str) -> Id<kinds::SourceAsset> {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, body).expect("write");
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
        self.core.execute(&user(), &c).expect("queued");
        self.settle();
        let a = assets::list(self.conn())
            .expect("list")
            .into_iter()
            .find(|a| a.name == name)
            .expect("imported");
        assert_eq!(
            a.extraction,
            csm::ExtractionState::Extracted,
            "{:?}",
            a.extraction_error
        );
        a.id
    }

    fn settle(&self) {
        self.sched.poke();
        assert!(
            self.sched.wait_idle(Duration::from_secs(15)),
            "background work finished"
        );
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
            expected_revision: r.map(Revision),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }

    fn resume_detection(&self) -> usize {
        sd::resume(self.conn(), self.core.app_db().conn(), self.project).expect("resume")
    }
}

fn source_of(v: &Value) -> SourceView {
    serde_json::from_value(v.clone()).expect("source view")
}

#[test]
fn detected_values_keep_their_place_and_disagreements_are_all_shown() {
    let mut fx = Fx::new();
    let found = FileDetails {
        details: vec![
            detail(
                "title",
                "Microsoft Word - draft7.docx",
                "the PDF's document properties (Title)",
                DetectConfidence::Medium,
            ),
            detail(
                "title",
                "Designing responsibility",
                "the PDF's XMP metadata (dc:title)",
                DetectConfidence::Medium,
            ),
            detail(
                "doi",
                "10.1080/01402390.2024.1234567",
                "the PDF's XMP metadata (prism:doi)",
                DetectConfidence::High,
            ),
            detail(
                "issn",
                "0140-2390",
                "the PDF's XMP metadata (prism:issn)",
                DetectConfidence::High,
            ),
            Detail {
                raw: Some("Received 12 March 2023".into()),
                page: Some(1),
                ..detail(
                    "received",
                    "2023-03-12",
                    "page 1 of the file's text",
                    DetectConfidence::Low,
                )
            },
            detail(
                "issued",
                "last spring",
                "the front matter (date)",
                DetectConfidence::Medium,
            ),
        ],
        ..Default::default()
    };
    let body = format!(
        "{}\nDesigning responsibility\nBody.\n",
        serde_json::to_string(&found).expect("json")
    );
    let a = fx.import("article.txt", &body);
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert!(d.detected_at.is_some());
    assert_eq!(d.values.len(), 6, "every value kept");
    let titles: Vec<&str> = d
        .values
        .iter()
        .filter(|v| v.field == "title")
        .map(|v| v.value.as_str())
        .collect();
    assert_eq!(
        titles,
        vec!["Microsoft Word - draft7.docx", "Designing responsibility"]
    );
    let c = d
        .conflicts
        .iter()
        .find(|c| c.field == "title")
        .expect("titles disagree");
    assert_eq!(c.values.len(), 2, "both shown, none picked");
    let issn = d.values.iter().find(|v| v.field == "issn").expect("issn");
    assert!(!issn.usable, "Folio has no ISSN field: shown for information");
    let rec = d.values.iter().find(|v| v.field == "received").expect("received");
    assert_eq!(
        (rec.page, rec.raw.as_deref()),
        (Some(1), Some("Received 12 March 2023"))
    );
    let bad = d.values.iter().find(|v| v.field == "issued").expect("issued");
    assert!(
        !bad.usable,
        "a value that would be refused as typed is shown but cannot be used"
    );
    assert!(
        research::sources(fx.conn()).expect("list").is_empty(),
        "detecting writes nothing"
    );

    // Either detected title can be used as from the file; anything else cannot.
    for t in ["Designing responsibility", "Microsoft Word - draft7.docx"] {
        let v = fx
            .run(
                &user(),
                research::SOURCE_CREATE,
                json!({ "kind": "journal_article", "asset_id": a, "from_file": ["title", "doi"],
                        "fields": { "title": t, "doi": "10.1080/01402390.2024.1234567" } }),
                None,
            )
            .expect("created");
        let s = source_of(&v);
        assert!(s
            .field_states
            .iter()
            .all(|f| f.origin == FieldOrigin::File && !f.verified));
    }
    let e = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "asset_id": a, "from_file": ["title"], "fields": { "title": "Something else" } }),
            None,
        )
        .expect_err("not detected");
    assert!(e.summary.contains("not what Folio found"), "{}", e.summary);
}

#[test]
fn reference_file_entries_become_sources_only_when_added() {
    let mut fx = Fx::new();
    let entry = |title: &str, isbn: Option<&str>| RefEntry {
        kind: SourceKind::Book,
        fields: csm::SourceFields {
            title: Some(title.into()),
            authors: vec![csm::Author {
                family: "Hale".into(),
                given: Some("Morgan".into()),
            }],
            issued: Some("2019".into()),
            isbn: isbn.map(str::to_string),
            ..Default::default()
        },
        label: "@book{hale".into(),
        found_in: "entry 1, line 1".into(),
        skipped: Vec::new(),
    };
    let found = FileDetails {
        references: vec![
            entry("Rivers of Europe", Some("9780306406157")),
            entry("Second book", Some("9780306406158")),
        ],
        ..Default::default()
    };
    let body = format!(
        "{}\n@book{{hale, title={{Rivers of Europe}}}}\n",
        serde_json::to_string(&found).expect("json")
    );
    let a = fx.import("refs.bib", &body);
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert_eq!(d.references.len(), 2);
    assert!(
        d.references[1].fields.isbn.is_none(),
        "a value that would be refused is left out"
    );
    assert!(
        d.references[1].skipped.iter().any(|s| s.contains("ISBN")),
        "{:?}",
        d.references[1].skipped
    );
    assert!(research::sources(fx.conn()).expect("list").is_empty());

    // Added with the title changed: the changed title is typed, the rest from the file.
    let v = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "from_reference": { "asset_id": a, "index": 1 }, "fields": {
                "title": "Rivers of Europe (2nd ed.)", "authors": [{ "family": "Hale", "given": "Morgan" }],
                "issued": "2019", "isbn": "9780306406157" } }),
            None,
        )
        .expect("added");
    let s = source_of(&v);
    let origin = |n: &str| {
        s.field_states
            .iter()
            .find(|f| f.field == n)
            .map(|f| (f.origin, f.verified))
    };
    assert_eq!(origin("title"), Some((FieldOrigin::Typed, false)));
    assert_eq!(origin("authors"), Some((FieldOrigin::File, false)));
    assert_eq!(origin("isbn"), Some((FieldOrigin::File, false)));
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert_eq!(
        d.references[0].already,
        Some(s.id),
        "the entry says it is in the project now"
    );
    let e = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "from_reference": { "asset_id": a, "index": 9 }, "fields": { "title": "X" } }),
            None,
        )
        .expect_err("no such entry");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
}

#[test]
fn older_files_are_looked_at_again_and_nothing_typed_or_verified_changes() {
    let mut fx = Fx::new();
    // Imported "before detection existed": the extractor reported no details.
    let body = "Designing responsibility\nSee https://doi.org/10.1080/01402390.2024.1234567 for the version of record.\n";
    let a = fx.import("old.txt", body);
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert!(d.detected_at.is_none());
    assert!(d.notes.iter().any(|n| n.contains("Look again")), "{:?}", d.notes);
    assert!(
        d.values.iter().any(|v| v.field == "doi" && v.page == Some(2)),
        "the text's DOI is still offered"
    );

    // The student types and verifies a title.
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "asset_id": a, "fields": { "title": "My title" } }),
            None,
        )
        .expect("created"),
    );
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_VERIFY,
            json!({ "fields": ["title"], "verified": true }),
            Some((s.id.to_string(), Some(1))),
        )
        .expect("verified"),
    );

    // Opening the project queues a look at the stored original; it runs in the background.
    *fx.answer.lock().expect("lock") = FileDetails {
        details: vec![detail(
            "title",
            "Designing responsibility",
            "the file's properties",
            DetectConfidence::Medium,
        )],
        ..Default::default()
    };
    assert_eq!(fx.resume_detection(), 1);
    assert_eq!(fx.resume_detection(), 0, "not queued twice");
    assert!(sd::looking(fx.core.app_db().conn(), a).expect("looking"));
    fx.settle();
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert!(d.detected_at.is_some());
    assert_eq!(d.values.iter().filter(|v| v.field == "title").count(), 1);
    assert_eq!(
        fx.seen.lock().expect("lock")[0],
        ("Designing responsibility".to_string(), Some(1)),
        "first page handed over"
    );
    let after = research::source(fx.conn(), s.id).expect("read").expect("source");
    assert_eq!(
        after, s,
        "the source is untouched: typed and verified stay as they were"
    );
    assert_eq!(fx.resume_detection(), 0, "looked at by the current detection");

    // "Look again" asks for a fresh look; only the student can ask.
    let e = fx
        .run(
            &assistant(),
            sd::LOOK_AGAIN,
            json!({}),
            Some((a.to_string(), None)),
        )
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    fx.run(&user(), sd::LOOK_AGAIN, json!({}), Some((a.to_string(), None)))
        .expect("asked");
    fx.answer.lock().expect("lock").details.push(detail(
        "issued",
        "2024",
        "the file's properties",
        DetectConfidence::Medium,
    ));
    assert_eq!(fx.resume_detection(), 1);
    fx.settle();
    let d = sd::detect(fx.conn(), a).expect("read").expect("file");
    assert!(d.values.iter().any(|v| v.field == "issued"));
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'source.details_detected'",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    assert_eq!(n, 2, "each look is in the record");
    assert_eq!(
        research::source(fx.conn(), s.id).expect("read").expect("source"),
        s
    );
}

fn claim(fx: &mut Fx, text: &str, kind: &str, evidence: &[&str]) -> ClaimView {
    serde_json::from_value(
        fx.run(
            &user(),
            claims::CREATE,
            json!({ "text": text, "kind": kind, "evidence": evidence }),
            None,
        )
        .expect("claim"),
    )
    .expect("view")
}

#[test]
fn a_claim_link_is_withdrawn_with_a_reason_and_kept_in_its_history() {
    let mut fx = Fx::new();
    let body = "Responsibility is fixed when thresholds are set.\nNobody reviewed the response.\n";
    let a = fx.import("a.txt", body);
    let words = "Responsibility is fixed when thresholds are set.";
    let ev = fx
        .run(
            &user(),
            domain::research::EVIDENCE_CAPTURE,
            json!({ "asset_id": a, "char_start": 0, "char_end": words.chars().count(), "kind": "paraphrase" }),
            None,
        )
        .expect("evidence");
    let ev = ev["id"].as_str().expect("id").to_string();
    let main = claim(&mut fx, "Thresholds fix responsibility.", "paraphrase", &[&ev]);
    let other = claim(&mut fx, "Responsibility is diffuse.", "argument", &[]);
    let linked: ClaimView = serde_json::from_value(
        fx.run(
            &user(),
            claims::LINK,
            json!({ "relation": "challenges", "to": { "type": "claim", "id": other.id } }),
            Some((main.id.to_string(), Some(main.revision.0))),
        )
        .expect("linked"),
    )
    .expect("view");
    assert!(linked.standing.contested);
    let link = linked
        .links
        .iter()
        .find(|l| l.relation == csm::ClaimRelation::Challenges)
        .expect("link")
        .id;

    let e = fx
        .run(
            &user(),
            claims::WITHDRAW_LINK,
            json!({ "reason": "  " }),
            Some((link.to_string(), None)),
        )
        .expect_err("reason needed");
    assert!(e.summary.contains("why"), "{}", e.summary);
    let e = fx
        .run(
            &assistant(),
            claims::WITHDRAW_LINK,
            json!({ "reason": "x" }),
            Some((link.to_string(), None)),
        )
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let v: ClaimView = serde_json::from_value(
        fx.run(
            &user(),
            claims::WITHDRAW_LINK,
            json!({ "reason": "I misread the other claim; it does not disagree." }),
            Some((link.to_string(), None)),
        )
        .expect("withdrawn"),
    )
    .expect("view");
    assert!(!v.standing.contested, "a withdrawn challenge no longer counts");
    assert!(v.links.iter().all(|l| l.id != link));
    assert_eq!(v.withdrawn_links.len(), 1);
    assert_eq!(v.withdrawn_links[0].link.id, link);
    assert!(v.withdrawn_links[0].withdraw_reason.contains("misread"));
    assert!(fx
        .run(
            &user(),
            claims::WITHDRAW_LINK,
            json!({ "reason": "again" }),
            Some((link.to_string(), None))
        )
        .is_err());
    // The database itself keeps a withdrawn link as it was.
    assert!(fx
        .conn()
        .execute(
            "UPDATE claim_links SET reason = 'x' WHERE id = ?1",
            [link.to_string()]
        )
        .is_err());
    assert!(fx
        .conn()
        .execute("DELETE FROM claim_links WHERE id = ?1", [link.to_string()])
        .is_err());

    // Changing how evidence bears = withdraw + a new link, both kept.
    let sup = v
        .links
        .iter()
        .find(|l| l.relation == csm::ClaimRelation::Supports)
        .expect("supports")
        .id;
    let v: ClaimView = serde_json::from_value(
        fx.run(
            &user(),
            claims::WITHDRAW_LINK,
            json!({ "reason": "It only holds for set thresholds.", "replace_with": "qualifies" }),
            Some((sup.to_string(), None)),
        )
        .expect("changed"),
    )
    .expect("view");
    let new = v
        .links
        .iter()
        .find(|l| l.relation == csm::ClaimRelation::Qualifies)
        .expect("new link");
    let old = v
        .withdrawn_links
        .iter()
        .find(|w| w.link.id == sup)
        .expect("old kept");
    assert_eq!(old.replaced_by, Some(new.id));
    assert_eq!(v.standing.evidence, 0, "it no longer supports");
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'claim.link_withdrawn'",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    assert_eq!(n, 2);
    // The same link can be made again later; the withdrawn one stays in history.
    fx.run(
        &user(),
        claims::LINK,
        json!({ "relation": "challenges", "to": { "type": "claim", "id": other.id } }),
        Some((v.id.to_string(), Some(v.revision.0))),
    )
    .expect("relinked");
}

#[test]
fn a_note_is_edited_rarely_and_every_earlier_wording_is_kept() {
    let mut fx = Fx::new();
    let a = fx.import("n.txt", "Line one.\nLine two.\n");
    let n: csm::SourceNoteView = serde_json::from_value(
        fx.run(
            &user(),
            ann::NOTE_ADD,
            json!({ "asset_id": a, "page": 2, "text": "Check the date." }),
            None,
        )
        .expect("note"),
    )
    .expect("view");
    let edit = |fx: &mut Fx, text: &str, rev: u64| {
        fx.run(
            &user(),
            ann::NOTE_EDIT,
            json!({ "text": text }),
            Some((n.id.to_string(), Some(rev))),
        )
    };
    let v: csm::SourceNoteView =
        serde_json::from_value(edit(&mut fx, "Check the date: it is 2019.", 1).expect("edited"))
            .expect("view");
    assert_eq!(v.text, "Check the date: it is 2019.");
    assert_eq!(v.earlier.len(), 1);
    assert_eq!(v.earlier[0].text, "Check the date.");
    assert_eq!(
        edit(&mut fx, "stale", 1).expect_err("stale").code,
        ErrorCode::ConflictStaleRevision
    );
    assert!(
        edit(&mut fx, "Check the date: it is 2019.", 2).is_err(),
        "unchanged"
    );
    let v: csm::SourceNoteView =
        serde_json::from_value(edit(&mut fx, "Date confirmed: 2019.", 2).expect("edited")).expect("view");
    assert_eq!(
        v.earlier.iter().map(|e| e.text.as_str()).collect::<Vec<_>>(),
        vec!["Check the date.", "Check the date: it is 2019."]
    );
    let listed = ann::annotations(fx.conn(), a).expect("list");
    assert_eq!(listed.notes[0].earlier.len(), 2);
    // The database refuses a new wording whose predecessor was not kept, and keeps versions fixed.
    assert!(fx
        .conn()
        .execute(
            "UPDATE source_notes SET text = 'sneaky' WHERE id = ?1",
            [n.id.to_string()]
        )
        .is_err());
    assert!(fx
        .conn()
        .execute("UPDATE source_note_versions SET text = 'x'", [])
        .is_err());
    assert!(fx.conn().execute("DELETE FROM source_note_versions", []).is_err());
    // A removed note stays as it was.
    fx.run(
        &user(),
        ann::NOTE_REMOVE,
        json!({}),
        Some((n.id.to_string(), Some(3))),
    )
    .expect("removed");
    assert!(edit(&mut fx, "after removal", 4).is_err());
}

#[test]
fn a_project_from_before_detection_keeps_its_files_and_its_pdf_properties() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("p.sqlite");
    let all = domain::migrations::PROJECT;
    let upto = all.iter().position(|m| m.name == "asset_doc_meta").expect("v21") + 1;
    {
        let db = Database::open(&path, &all[..upto], &dir.path().join("b")).expect("old db");
        db.conn()
            .execute_batch(
                "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, text, revision, created_at, updated_at, text_origin)
                 VALUES ('ast_x', 'a.pdf', 'application/pdf', 3, 'abc', 'kept', 'extracted', 'abc', 1, 1, 1, 'ocr');
                 INSERT INTO asset_doc_meta (asset_id, title, author) VALUES ('ast_x', 'Old title', 'A. Writer');",
            )
            .expect("seed");
    }
    let db = Database::open(&path, all, &dir.path().join("b")).expect("migrated");
    let origin: String = db
        .conn()
        .query_row("SELECT text_origin FROM assets WHERE id = 'ast_x'", [], |r| {
            r.get(0)
        })
        .expect("kept");
    assert_eq!(origin, "ocr");
    let rows: Vec<(String, String)> = db
        .conn()
        .prepare("SELECT field, value FROM asset_details WHERE asset_id = 'ast_x' ORDER BY seq")
        .expect("prep")
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("read");
    assert_eq!(
        rows,
        vec![
            ("title".into(), "Old title".into()),
            ("authors".into(), "A. Writer".into())
        ]
    );
    let looked: i64 = db
        .conn()
        .query_row("SELECT COUNT(*) FROM asset_detection", [], |r| r.get(0))
        .expect("count");
    assert_eq!(looked, 0, "still to be looked at with the current detection");
    // The new file types are accepted.
    db.conn()
        .execute(
            "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, revision, created_at, updated_at)
             VALUES ('ast_y', 'a.docx', 'application/vnd.openxmlformats-officedocument.wordprocessingml.document', 3, 'def', 'kept', 'pending', 1, 1, 1)",
            [],
        )
        .expect("docx accepted");
    let fk: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))
        .expect("check");
    assert_eq!(fk, 0);
}

#[test]
fn word_epub_and_reference_files_are_imported_by_their_content() {
    let mut fx = Fx::new();
    let inbox = fx.dir.path().join("inbox2");
    std::fs::create_dir_all(&inbox).expect("mkdir");
    let fake = inbox.join("not-really.docx");
    std::fs::write(&fake, "just text").expect("write");
    // An .odt that is not a ZIP and an .rtf that is not Rich Text are refused by content too.
    let fake_odt = inbox.join("not-really.odt");
    std::fs::write(&fake_odt, "just text").expect("write");
    let fake_rtf = inbox.join("not-really.rtf");
    std::fs::write(&fake_rtf, "just text").expect("write");
    let c = CommandEnvelope::new(
        assets::IMPORT,
        None,
        json!({ "paths": [fake.to_string_lossy(), fake_odt.to_string_lossy(), fake_rtf.to_string_lossy()] }),
    );
    fx.core.execute(&user(), &c).expect("queued");
    fx.settle();
    assert!(
        assets::list(fx.conn())
            .expect("list")
            .iter()
            .all(|a| !a.name.starts_with("not-really")),
        "refused by content"
    );
    for (name, media) in [
        ("x.bib", "application/x-bibtex"),
        ("x.ris", "application/x-research-info-systems"),
        ("x.html", "text/html"),
        // Data tables and LaTeX are read as text (use cases: the lab report's data).
        ("pendulum.csv", "text/plain"),
        ("pendulum.TSV", "text/plain"),
        ("thesis.tex", "text/plain"),
        ("x.epub", "application/epub+zip"),
        ("essay.odt", "application/vnd.oasis.opendocument.text"),
        ("letter.RTF", "application/rtf"),
        (
            "x.pptx",
            "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        ),
        (
            "x.xlsx",
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        ),
    ] {
        assert_eq!(assets::media_type_for(Path::new(name)), Some(media));
    }
}

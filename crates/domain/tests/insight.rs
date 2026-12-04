//! Insight (ADR-0071): statistics per person from a real record, the overview, and the class
//! review over several `.folio` packages (an altered and a sealed one among them), including a
//! hundred small packages in reasonable time.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use csm::{kinds, Actor, CommandEnvelope, DocumentView, Id, Revision, Target};
use domain::insight::{self, class, Origin};
use domain::migrations::APP;
use domain::{archive, claims, documents, project, research, Core, Policy, Session};
use rusqlite::{params, Connection};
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

fn person(id: Id<kinds::Person>) -> Session {
    Session::new(Actor::User { person: Some(id) })
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn para(id: &str, text: &str) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": text }] })
}

fn doc(blocks: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": blocks })
}

impl Fx {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        documents::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        documents::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": name })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut fx = Fx {
            dir,
            core,
            project: id,
        };
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut fx.core, &user(), &open).expect("open");
        fx
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn conn(&self) -> &Connection {
        self.core.project_db().expect("open").conn()
    }
    fn run(&mut self, who: &Session, ty: &str, payload: Value, target: Option<(String, u64)>) -> Value {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(who, &c).expect(ty).result
    }
    fn create(&mut self, who: &Session, name: &str) -> DocumentView {
        serde_json::from_value(self.run(who, documents::CREATE, json!({ "name": name }), None)).expect("view")
    }
    fn save(&mut self, who: &Session, d: &DocumentView, body: Value, origins: Value) -> DocumentView {
        let v = self.run(
            who,
            documents::SAVE,
            json!({ "body": body, "origins": origins }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        );
        serde_json::from_value(v).expect("view")
    }
    fn package(&self, name: &str) -> PathBuf {
        let p = self.root().join(name);
        archive::export(self.root(), self.project, name, &p, None).expect("export");
        p
    }
}

fn chars(stats: &insight::Statistics, key: &str, o: Origin) -> u64 {
    stats
        .people
        .iter()
        .find(|p| p.key == key)
        .map(|p| p.origins.iter().filter(|s| s.origin == o).map(|s| s.chars).sum())
        .unwrap_or(0)
}

#[test]
fn statistics_per_person_come_from_the_record_with_the_entries_behind_them() {
    let mut fx = Fx::new("Group paper");
    let ana: Id<kinds::Person> = Id::new();
    let ben: Id<kinds::Person> = Id::new();
    let (s1, s2) = (seg(), seg());
    let d = fx.create(&person(ana), "Essay");
    // Ana types the first paragraph.
    let d = fx.save(
        &person(ana),
        &d,
        doc(vec![para(&s1, "Ana wrote this.")]),
        json!([{ "segment_id": s1, "origin": { "type": "typed" } }]),
    );
    // Ben pastes a second paragraph from the web and extends Ana's, typing.
    let d = fx.save(
        &person(ben),
        &d,
        doc(vec![
            para(&s1, "Ana wrote this. Ben added."),
            para(&s2, "Pasted from a page."),
        ]),
        json!([
            { "segment_id": s1, "origin": { "type": "typed" } },
            { "segment_id": s2, "origin": { "type": "pasted_external", "url": "https://example.org/a" } }
        ]),
    );
    // A change with no origin reported: unclassified, never guessed.
    let _ = fx.save(
        &person(ana),
        &d,
        doc(vec![
            para(&s1, "Ana wrote this. Ben added."),
            para(&s2, "Pasted from a page!!"),
        ]),
        json!([]),
    );
    let st = insight::statistics(fx.conn()).expect("stats");
    assert!(st.group, "two people in the record");
    let (a, b) = (ana.to_string(), ben.to_string());
    assert_eq!(chars(&st, &a, Origin::Typed), "Ana wrote this.".len() as u64);
    assert_eq!(chars(&st, &b, Origin::Typed), " Ben added.".len() as u64);
    assert_eq!(chars(&st, &b, Origin::Pasted), "Pasted from a page".len() as u64);
    assert_eq!(chars(&st, &a, Origin::Unclassified), 2);
    assert_eq!(
        st.total_chars,
        "Ana wrote this. Ben added.Pasted from a page!!".len() as u64
    );
    // Every chart has its entries: the paste is listed and leads to its passage.
    let bp = st.people.iter().find(|p| p.key == b).expect("ben");
    let paste = bp.pastes.iter().find(|p| p.kind == "pasted").expect("paste");
    assert_eq!(paste.segment_id.as_deref(), Some(s2.as_str()));
    assert_eq!(paste.label.as_deref(), Some("https://example.org/a"));
    let pasted = bp
        .origins
        .iter()
        .find(|s| s.origin == Origin::Pasted)
        .expect("slice");
    assert_eq!(pasted.entries[0].segment_id, s2);
    // Activity is counted per day in recorded actions, and each cell lists its events.
    let writing: u32 = bp
        .activity
        .iter()
        .filter(|x| x.kind == insight::ActivityKind::Writing)
        .map(|x| x.events)
        .sum();
    assert!(writing >= 2, "{writing}");
    let (entries, more) =
        insight::activity_entries(fx.conn(), &b, insight::ActivityKind::Writing, None).expect("entries");
    assert_eq!(entries.len() as u32, writing);
    assert_eq!(more, 0);
    assert!(entries
        .iter()
        .any(|e| e.segment_id.as_deref() == Some(s2.as_str())));
    // An instructor is never counted: were Ben the project's instructor, he would not be listed.
    fx.conn()
        .execute(
            "INSERT INTO members (person_id, display_name, public_key, role, joined_at) VALUES (?1, 'Ben', ?2, 'instructor', 0)",
            params![b, "a".repeat(64)],
        )
        .expect("instructor");
    let without = insight::statistics(fx.conn()).expect("stats");
    assert!(
        without.people.iter().all(|p| p.key != b),
        "an instructor is not counted"
    );
    assert!(!without.group);
    // No single percentage anywhere: the figures are counts by origin.
    let text = serde_json::to_string(&st).expect("json");
    assert!(!text.contains("percent") && !text.contains("score"));
}

#[test]
fn the_overview_reads_the_record_checks_and_ai_use() {
    let mut fx = Fx::new("Solo paper");
    let s1 = seg();
    let d = fx.create(&user(), "Essay");
    let _ = fx.save(
        &user(),
        &d,
        doc(vec![
            json!({ "type": "heading", "attrs": { "segmentId": seg(), "level": 2 }, "content": [{ "type": "text", "text": "Start" }] }),
            para(&s1, "Words of mine."),
        ]),
        json!([{ "segment_id": s1, "origin": { "type": "typed" } }]),
    );
    let ov = insight::overview::overview(fx.conn(), &fx.project.to_string()).expect("overview");
    assert!(ov.record.intact && ov.record.data_agrees);
    assert_eq!(ov.record.fingerprint.len(), 64);
    assert_eq!(ov.papers.len(), 1);
    let checks: Vec<&str> = ov.checks.iter().map(|c| c.check.as_str()).collect();
    assert_eq!(
        checks,
        vec!["citations", "writing", "originality", "accessibility"]
    );
    let orig = &ov.checks[2];
    assert!(
        !orig.ran,
        "the originality check was never run and is not run here"
    );
    let access = &ov.checks[3];
    assert!(access.findings.iter().any(|f| f.kind == "heading_skips_level"));
    assert_eq!(ov.ai.sessions, 0);
    assert!(!ov.handoffs.group);
}

fn flip(src: &Path, dest: &Path) {
    std::fs::copy(src, dest).expect("copy");
    let c = Connection::open(dest).expect("open");
    let (k, mut d): (String, Vec<u8>) = c
        .query_row(
            "SELECT key, data FROM entries WHERE key <> 'index' ORDER BY length(data) DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("entry");
    let mid = d.len() / 2;
    d[mid] ^= 1;
    c.execute("UPDATE entries SET data = ?2 WHERE key = ?1", params![k, d])
        .expect("flip");
}

#[test]
fn the_class_list_reads_every_package_read_only_and_says_which_were_refused() {
    let mut fx = Fx::new("Class");
    let s1 = seg();
    let d = fx.create(&user(), "Essay");
    let d = fx.save(
        &user(),
        &d,
        doc(vec![para(&s1, "A paper about bridges.")]),
        json!([{ "segment_id": s1, "origin": { "type": "typed" } }]),
    );
    let sha = "b".repeat(64);
    fx.run(
        &user(),
        documents::EXPORT_WRITTEN,
        json!({ "document_id": d.summary.id, "format": "pdf", "file_name": "Essay.pdf", "bytes": 10, "sha256": sha }),
        None,
    );
    let folder = fx.root().join("submissions");
    std::fs::create_dir_all(&folder).expect("dir");
    let good = fx.package("a-good.folio");
    std::fs::copy(&good, folder.join("a-good.folio")).expect("copy");
    flip(&good, &folder.join("b-altered.folio"));
    let sealed = fx.root().join("c-sealed.folio");
    archive::export(fx.root(), fx.project, "Class", &sealed, Some("pw-sealed-1")).expect("sealed");
    std::fs::copy(&sealed, folder.join("c-sealed.folio")).expect("copy");
    std::fs::write(folder.join("notes.txt"), "not a package").expect("txt");
    let before: Vec<u8> = std::fs::read(folder.join("a-good.folio")).expect("read");
    let projects_before = std::fs::read_dir(project::projects_dir(fx.root()))
        .expect("dir")
        .count();

    let paths = class::packages_in(&folder).expect("list");
    assert_eq!(paths.len(), 3, "only .folio files");
    let root = fx.root().to_path_buf();
    let mut seen = 0;
    let mut rows = class::scan(
        &paths,
        &|| project::new_staging(&root),
        &AtomicBool::new(false),
        &mut |n, _| {
            seen = n;
        },
    );
    assert_eq!(seen, 3);
    let status: Vec<&str> = rows.iter().map(|r| r.status.as_str()).collect();
    assert_eq!(status, vec!["intact", "altered", "sealed"]);
    let r = &rows[0];
    assert_eq!(r.paper_title, "Essay");
    assert_eq!(r.words, 4);
    assert_eq!(r.style, "apa7");
    assert_eq!(r.exports, 1);
    assert!(r.citations_open.is_some() && r.writing_open.is_some());
    assert!(r.originality_open.is_none());
    assert!(rows[1]
        .status_detail
        .as_deref()
        .is_some_and(|s| s.contains("altered")));
    // Submitted files matched by their bytes' hash to recorded exports.
    class::match_submitted(
        &mut rows,
        &[
            ("essay.pdf".into(), sha.clone()),
            ("other.pdf".into(), "c".repeat(64)),
        ],
    );
    assert_eq!(rows[0].submitted, vec!["essay.pdf".to_string()]);
    assert!(rows[1].submitted.is_empty());
    // An instructor's earlier fingerprint: found in the record, or not.
    let first = rows[0].hashes[0].clone();
    assert_eq!(class::anchor(&rows[0], &first), Some(1));
    assert_eq!(class::anchor(&rows[0], &"d".repeat(64)), None);
    // Nothing written back, nothing left behind, nothing added to the library.
    assert_eq!(std::fs::read(folder.join("a-good.folio")).expect("read"), before);
    let projects_after = std::fs::read_dir(project::projects_dir(fx.root()))
        .expect("dir")
        .count();
    assert_eq!(projects_after, projects_before);
    let staging = project::projects_dir(fx.root()).join(".staging");
    let left = std::fs::read_dir(&staging).map(|d| d.count()).unwrap_or(0);
    assert_eq!(left, 0, "every temporary copy removed");
    // A cancelled scan stops before the next package.
    let cancel = AtomicBool::new(true);
    assert!(class::scan(&paths, &|| project::new_staging(&root), &cancel, &mut |_, _| {}).is_empty());
}

#[test]
fn a_hundred_small_packages_are_read_in_reasonable_time() {
    let mut fx = Fx::new("Hundred");
    let s1 = seg();
    let d = fx.create(&user(), "Essay");
    let _ = fx.save(
        &user(),
        &d,
        doc(vec![para(&s1, "Short paper text for the class list.")]),
        json!([{ "segment_id": s1, "origin": { "type": "typed" } }]),
    );
    let one = fx.package("one.folio");
    let folder = fx.root().join("hundred");
    std::fs::create_dir_all(&folder).expect("dir");
    for i in 0..100 {
        std::fs::copy(&one, folder.join(format!("student-{i:03}.folio"))).expect("copy");
    }
    let paths = class::packages_in(&folder).expect("list");
    let root = fx.root().to_path_buf();
    let t = Instant::now();
    let rows = class::scan(
        &paths,
        &|| project::new_staging(&root),
        &AtomicBool::new(false),
        &mut |_, _| {},
    );
    let took = t.elapsed();
    assert_eq!(rows.len(), 100);
    assert!(
        rows.iter().all(|r| r.status == "intact"),
        "{:?}",
        rows.iter().map(|r| &r.status).collect::<Vec<_>>()
    );
    // A debug build on a shared machine: generous, but it must not take minutes.
    assert!(took.as_secs() < 120, "100 packages took {took:?}");
    eprintln!("100 packages read in {took:?}");
}

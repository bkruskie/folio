//! Insight through the shell's host (ADR-0071): the class review reads a folder of submissions
//! in the background without writing anything, a row opens for review, and the overview,
//! statistics and drill-down queries read the reviewed project without recording anything.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use csm::{kinds, Id};
use folio_app::host::{CoreHost, DataDirs};
use serde_json::{json, Value};

fn cmd(t: &str, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    cmd_in(None, t, payload, target)
}

fn cmd_in(project: Option<&str>, t: &str, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "insight",
        "payload": payload
    })
}

fn audit_text(root: &Path) -> String {
    let mut out = String::new();
    for db in [root.join("app.sqlite")].into_iter().filter(|p| p.is_file()) {
        let c = rusqlite::Connection::open(db).expect("db");
        let mut st = c
            .prepare("SELECT event_type || ' ' || payload FROM audit")
            .expect("q");
        for row in st.query_map([], |r| r.get::<_, String>(0)).expect("rows") {
            out.push_str(&row.expect("row"));
            out.push('\n');
        }
    }
    out
}

#[test]
fn a_class_is_read_in_the_background_and_a_submission_reviewed_without_a_trace() {
    let dir = tempfile::tempdir().expect("tmp");
    // A student's computer: one paper, typed and pasted.
    let student = CoreHost::open(&DataDirs::under(&dir.path().join("student"))).expect("open");
    let (r, _) = student
        .execute(cmd("project.create", json!({ "name": "Bridges" }), None))
        .expect("create");
    let pid = r["id"].as_str().expect("id").to_string();
    student
        .execute(cmd("project.open", json!({}), Some((&pid, None))))
        .expect("open");
    let (d, _) = student
        .execute(cmd_in(
            Some(&pid),
            "document.create",
            json!({ "name": "Essay" }),
            None,
        ))
        .expect("doc");
    let doc_id = d["summary"]["id"].as_str().expect("id").to_string();
    let seg = Id::<kinds::Segment>::new().to_string();
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": "Bridges carry loads. Quoted words." }] }
    ]});
    student
        .execute(cmd_in(
            Some(&pid),
            "document.save",
            json!({ "body": body, "origins": [
                { "segment_id": seg, "origin": { "type": "typed" } },
                { "segment_id": seg, "origin": { "type": "pasted_external", "url": null } }
            ] }),
            Some((&doc_id, Some(1))),
        ))
        .expect("save");
    let class = dir.path().join("class");
    std::fs::create_dir_all(&class).expect("dir");
    let id: Id<kinds::Project> = pid.parse().expect("id");
    for n in ["amy.folio", "bo.folio"] {
        student.export_package(id, &class.join(n), None).expect("export");
    }
    drop(student);
    let bytes_before = std::fs::read(class.join("amy.folio")).expect("read");

    // The instructor's computer.
    let root = dir.path().join("instructor");
    let teacher = CoreHost::open(&DataDirs::under(&root)).expect("open");
    let before = audit_text(&root);
    let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
    let h2 = heard.clone();
    let started = teacher
        .class_review_start(&class, Arc::new(move |v| h2.lock().expect("lock").push(v)))
        .expect("start");
    assert_eq!(started["total"], 2);
    let deadline = Instant::now() + Duration::from_secs(60);
    let list = loop {
        let l = teacher.query("class.list", &json!({})).expect("list");
        if l["running"] == false || Instant::now() > deadline {
            break l;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(list["running"], false);
    let rows = list["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["file_name"], "amy.folio");
    assert_eq!(rows[0]["status"], "intact");
    assert_eq!(rows[0]["words"], 5);
    assert!(
        rows[0].get("hashes").is_none(),
        "the record's hashes stay in the host"
    );
    assert!(heard.lock().expect("lock").iter().any(|v| v["done"] == 2));
    // The fingerprint the student kept: found in the record.
    let fp = rows[0]["fingerprint"].as_str().expect("fp").to_string();
    let a = teacher
        .query("class.anchor", &json!({ "index": 0, "fingerprint": fp }))
        .expect("anchor");
    assert_eq!(a["found_at"], rows[0]["events"]);

    // Open one: review mode, and the overview, statistics and entries read it.
    let path = teacher.class_review_path(1).expect("path");
    teacher.review_package(&path, None).expect("review");
    let ov = teacher.query("insight.overview", &json!({})).expect("overview");
    assert_eq!(ov["record"]["intact"], true);
    assert_eq!(ov["papers"][0]["name"], "Essay");
    let st = teacher.query("insight.statistics", &json!({})).expect("stats");
    let mixed: u64 = st["people"]
        .as_array()
        .expect("people")
        .iter()
        .flat_map(|p| p["origins"].as_array().cloned().unwrap_or_default())
        .filter(|o| o["origin"] == "mixed")
        .map(|o| o["chars"].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(
        mixed,
        "Bridges carry loads. Quoted words.".len() as u64,
        "typed and pasted in one save: not apportioned"
    );
    let key = st["people"][0]["key"].as_str().expect("key").to_string();
    let e = teacher
        .query("insight.entries", &json!({ "person": key, "kind": "writing" }))
        .expect("entries");
    assert!(!e["entries"].as_array().expect("entries").is_empty());
    assert!(teacher
        .query("insight.entries", &json!({ "person": key, "kind": "nap" }))
        .is_err());
    // The reviewed record gained nothing; nothing recorded on the instructor's computer; the
    // file untouched; nothing in the library.
    let v = teacher.query("record.verify", &json!({})).expect("verify");
    assert_eq!(v["events"], rows[1]["events"]);
    assert_eq!(audit_text(&root), before);
    assert_eq!(
        std::fs::read(class.join("amy.folio")).expect("read"),
        bytes_before
    );
    let projects = teacher.query("projects.list", &json!({})).expect("projects");
    assert_eq!(projects.as_array().map(Vec::len), Some(0));
}

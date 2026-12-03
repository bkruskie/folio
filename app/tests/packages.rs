//! `.folio` packages, backups and the network indicator, through the shell's host (ADR-0030):
//! what the window may and may not do, what the record keeps, and that a project comes back
//! from a package or a backup exactly as it was seen.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{kinds, Actor, ErrorCode, Id};
use domain::{assets, Session};
use folio_app::host::{CoreHost, DataDirs};
use serde_json::{json, Value};

fn cmd(t: &str, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": null,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "packages",
        "payload": payload
    })
}

fn text_extractor() -> assets::Extractor {
    Arc::new(|path: &Path, _m: &str| {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let segments = vec![(
            text.clone(),
            csm::TextLocator {
                line_start: 1,
                line_end: 1,
                char_start: 0,
                char_end: text.chars().count() as u32,
                page: None,
            },
        )];
        Ok(assets::Extracted {
            text,
            segments,
            ..Default::default()
        })
    })
}

fn settle(h: &CoreHost) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let t = h.query("tasks.list", &Value::Null).expect("tasks");
        if !t.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    h.drain();
}

/// A host with one open project holding an imported file.
fn setup(root: &Path) -> (CoreHost, String) {
    let h = CoreHost::open(&DataDirs::under(root)).expect("open");
    h.start_background(Arc::new(|| {}), text_extractor()).expect("bg");
    let (r, _) = h
        .execute(cmd("project.create", json!({ "name": "River Study" }), None))
        .expect("create");
    let id = r["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), Some((&id, None))))
        .expect("open");
    let f = root.join("inbox/notes.txt");
    std::fs::create_dir_all(f.parent().expect("p")).expect("mkdir");
    std::fs::write(&f, "Samples were taken at dawn.").expect("w");
    h.import_paths(vec![f]).expect("import");
    settle(&h);
    (h, id)
}

fn projects(h: &CoreHost) -> Vec<Value> {
    h.query("projects.list", &Value::Null)
        .expect("list")
        .as_array()
        .expect("a")
        .clone()
}

fn all_audit_text(root: &Path) -> String {
    let mut out = String::new();
    let mut dbs = vec![root.join("app.sqlite")];
    for e in std::fs::read_dir(root.join("projects"))
        .expect("projects")
        .flatten()
    {
        dbs.push(e.path().join("project.sqlite"));
    }
    for db in dbs.into_iter().filter(|p| p.is_file()) {
        let c = rusqlite::Connection::open(db).expect("db");
        let mut st = c
            .prepare("SELECT event_type || ' ' || COALESCE(payload, '') FROM audit")
            .expect("q");
        for row in st.query_map([], |r| r.get::<_, String>(0)).expect("rows") {
            out.push_str(&row.expect("row"));
            out.push('\n');
        }
    }
    out
}

#[test]
fn the_window_cannot_register_unpacked_projects_or_forge_package_records() {
    let dir = tempfile::tempdir().expect("tmp");
    let (h, id) = setup(dir.path());
    for t in ["project.import_unpacked", "project.package_written"] {
        let e = h.execute(cmd(t, json!({}), Some((&id, None)))).expect_err(t);
        assert_eq!(e.code, ErrorCode::AuthDenied, "{t}");
    }
}

#[test]
fn export_then_import_brings_the_project_back_beside_the_original() {
    let dir = tempfile::tempdir().expect("tmp");
    let (h, id) = setup(dir.path());
    let pid: Id<kinds::Project> = id.parse().expect("id");
    let before_assets = h.query("assets.list", &Value::Null).expect("assets");
    let file = dir.path().join("out/River Study.folio");
    std::fs::create_dir_all(file.parent().expect("p")).expect("mkdir");
    let password = "kingfisher-at-dawn";
    let (info, events) = h.export_package(pid, &file, Some(password)).expect("export");
    assert!(info.encrypted && info.record_intact);
    assert!(events.iter().any(|e| e.event.event_type == "project.exported"));

    // Sealed: no password, then a wrong one; nothing is added either time.
    let n = projects(&h).len();
    let e = h.import_package(&file, None).expect_err("needs");
    assert_eq!(
        (e.code, e.field_errors[0].message.as_str()),
        (ErrorCode::AuthDenied, "needed")
    );
    let e = h.import_package(&file, Some("heron")).expect_err("wrong");
    assert_eq!(e.field_errors[0].message, "wrong");
    assert_eq!(projects(&h).len(), n);
    let staging = dir.path().join("projects/.staging");
    assert!(
        !staging.exists() || std::fs::read_dir(&staging).expect("s").next().is_none(),
        "nothing left unpacked"
    );

    let (r, _) = h.import_package(&file, Some(password)).expect("import");
    let new = r["project"]["id"].as_str().expect("id").to_string();
    assert_ne!(new, id, "never replaces the project already here");
    assert_eq!(r["project"]["name"], json!("River Study (imported)"));
    assert_eq!(projects(&h).len(), n + 1);
    h.execute(cmd("project.open", json!({}), Some((&new, None))))
        .expect("open copy");
    assert_eq!(
        h.query("assets.list", &Value::Null).expect("assets"),
        before_assets
    );
    assert_eq!(
        h.query("record.verify", &Value::Null).expect("verify")["broken_at"],
        Value::Null
    );

    // The record names the file, never its folder, and never the password.
    let audit = all_audit_text(dir.path());
    assert!(audit.contains("River Study.folio"));
    assert!(!audit.contains(password), "the password reached the record");
    assert!(
        !audit.contains(&dir.path().join("out").to_string_lossy().into_owned()),
        "a folder reached the record"
    );
}

#[test]
fn backups_are_listed_verified_restored_and_made_on_schedule() {
    let dir = tempfile::tempdir().expect("tmp");
    let (h, id) = setup(dir.path());
    let pid: Id<kinds::Project> = id.parse().expect("id");
    // Never backed up, so the schedule makes one; straight after, nothing is due.
    let events = h.run_due_backups();
    assert!(
        events.iter().any(|e| e.event.event_type == "project.backed_up"),
        "{events:?}"
    );
    assert!(h.run_due_backups().is_empty());
    let (entry, _) = h.back_up_now(&Session::new(Actor::user()), pid).expect("now");
    let list = h
        .query("backups.list", &json!({ "project_id": id }))
        .expect("list");
    assert_eq!(list.as_array().expect("a").len(), 2);
    assert_eq!(list[0]["file"], json!(entry.file), "newest first");
    let v = h
        .query("backups.verify", &json!({ "project_id": id, "file": entry.file }))
        .expect("verify");
    assert_eq!(
        (v["ok"].clone(), v["package"]["record_intact"].clone()),
        (json!(true), json!(true))
    );
    let e = h
        .query(
            "backups.verify",
            &json!({ "project_id": id, "file": "../app.sqlite" }),
        )
        .expect_err("outside");
    assert_eq!(e.code, ErrorCode::NotFoundRecord);
    let (r, _) = h.restore_backup(pid, &entry.file).expect("restore");
    assert_eq!(r["project"]["name"], json!("River Study (restored)"));
    let s = h.query("backups.settings", &Value::Null).expect("settings");
    assert_eq!(
        (
            s["enabled"].clone(),
            s["interval_hours"].clone(),
            s["keep"].clone()
        ),
        (json!(true), json!(24), json!(7))
    );
}

#[test]
fn the_offline_indicator_reads_the_strict_isolation_setting() {
    let dir = tempfile::tempdir().expect("tmp");
    let (h, _) = setup(dir.path());
    let s = h.query("network.status", &Value::Null).expect("status");
    assert_eq!(
        (s["strict_isolation"].clone(), s["outbound_requests"].clone()),
        (json!(true), json!(0))
    );
    assert_eq!(s["loopback_services"], json!([]), "no model is loaded");
    assert_eq!(
        (s["capture_listening"].clone(), s["capture_port"].clone()),
        (json!(false), json!(null)),
        "Folio Capture's receiver is off by default"
    );
    // The shell reports the receiver listening: the indicator names it and its port.
    h.set_capture_listening(Some(47615));
    let s = h.query("network.status", &Value::Null).expect("status");
    assert_eq!(
        (s["capture_listening"].clone(), s["capture_port"].clone()),
        (json!(true), json!(47615))
    );
    assert_eq!(
        s["loopback_services"],
        json!(["Folio Capture receiver on 127.0.0.1:47615"])
    );
    assert!(s["summary"]
        .as_str()
        .expect("summary")
        .contains("this computer only"));
    h.set_capture_listening(None);
    let s = h.query("network.status", &Value::Null).expect("status");
    assert_eq!(s["capture_listening"], json!(false));
    assert_eq!(s["loopback_services"], json!([]));
    h.execute(cmd(
        "settings.network.set",
        json!({ "strict_isolation": false }),
        Some(("network", Some(0))),
    ))
    .expect("off");
    let s = h.query("network.status", &Value::Null).expect("status");
    assert_eq!(
        (s["strict_isolation"].clone(), s["revision"].clone()),
        (json!(false), json!(1))
    );
}

/// A `.folio` file opened for review only (ADR-0055): verified, read-only, never added to the
/// library, nothing recorded, and its unpacked copy removed when the review ends or, after a
/// crash, on the next start.
#[test]
fn a_package_is_reviewed_without_being_brought_in() {
    let dir = tempfile::tempdir().expect("tmp");
    let (h, id) = setup(&dir.path().join("student"));
    let pid: Id<kinds::Project> = id.parse().expect("id");
    let file = dir.path().join("River Study.folio");
    let (info, _) = h.export_package(pid, &file, Some("kingfisher")).expect("export");
    let fingerprint = info.fingerprint.clone();
    // The same computer already has this project: reviewing the file is refused, nothing changes.
    let e = h
        .review_package(&file, Some("kingfisher"))
        .expect_err("in the library");
    assert!(e.summary.contains("already in your library"), "{}", e.summary);
    assert_eq!(projects(&h).len(), 1);
    drop(h);

    // The instructor's computer.
    let root = dir.path().join("instructor");
    let teacher = CoreHost::open(&DataDirs::under(&root)).expect("open");
    let before = all_audit_text(&root);
    let e = teacher
        .review_package(&file, Some("heron"))
        .expect_err("wrong password");
    assert_eq!(e.field_errors[0].message, "wrong");
    let (r, _) = teacher.review_package(&file, Some("kingfisher")).expect("review");
    assert_eq!(r["review"], true);
    assert_eq!(r["project"]["name"], "River Study");
    assert!(projects(&teacher).is_empty(), "not added to the library");
    let s = teacher.query("session.review", &Value::Null).expect("state");
    assert_eq!(s["review"], true);
    assert_eq!(s["project_id"], json!(id));
    assert_eq!(s["package"]["name"], "River Study");
    let v = teacher.query("record.verify", &Value::Null).expect("verify");
    assert_eq!(v["broken_at"], Value::Null);
    assert_eq!(v["fingerprint"].as_str(), Some(fingerprint.as_str()), "{v}");
    // The reviewer can also check the data against the record, and an earlier fingerprint.
    let c = teacher.query("record.check", &Value::Null).expect("check");
    assert_eq!(c["agrees"], true, "{c}");
    let a = teacher
        .query("record.anchor", &json!({ "fingerprint": fingerprint }))
        .expect("anchor");
    assert_eq!(a["found_at"], v["events"], "{a}");
    assert_eq!(
        teacher
            .query("assets.list", &Value::Null)
            .expect("assets")
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    // Read-only: a change is refused.
    let e = teacher
        .execute(cmd("evidence.observe", json!({ "text": "x" }), None))
        .expect_err("read-only");
    assert!(e.summary.contains("open for review"), "{}", e.summary);
    let copy = root.join("projects").join(&id);
    assert!(copy.join(domain::project::REVIEW_MARKER).is_file());
    // Closing ends the review and removes Folio's copy; nothing was recorded on this computer.
    teacher
        .execute(cmd("session.close_project", json!({}), None))
        .expect("close");
    assert!(!copy.exists(), "the reviewed copy is removed");
    assert_eq!(
        teacher.query("session.review", &Value::Null).expect("s")["review"],
        false
    );
    assert_eq!(all_audit_text(&root), before, "nothing recorded");

    // Folio stops during a review: the copy is removed on the next start.
    teacher.review_package(&file, Some("kingfisher")).expect("again");
    assert!(copy.is_dir());
    drop(teacher);
    let again = CoreHost::open(&DataDirs::under(&root)).expect("reopen");
    assert!(!copy.exists(), "removed on the next start");
    assert!(projects(&again).is_empty());
}

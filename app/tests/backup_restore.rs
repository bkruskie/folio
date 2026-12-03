//! Backup and restore rehearsal. Builds a project with real content (imported files with their
//! stored copies and text, a source with typed and verified details, captured evidence and an
//! observation, a changed setting), then restores it two ways and checks that everything comes
//! back identical, byte for byte where bytes are kept, and that the record's hash chain still
//! verifies:
//!
//! 1. A whole-folder backup: copy Folio's data folder while the app is closed, start from the
//!    copy somewhere else (a new computer, a restored disk).
//! 2. Delete the project (typed confirmation; a backup is taken first), then restore it.
//!
//! "Identical" is checked on what a person can see (every query the window makes) and on what is
//! stored: every row of every table that holds canonical records, and every stored file's bytes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{kinds, Id};
use domain::assets;
use folio_app::host::{CoreHost, DataDirs};
use rusqlite::Connection;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn cmd(t: &str, payload: Value, target: Option<(&str, Option<u64>)>, project: Option<&str>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "rehearsal",
        "payload": payload
    })
}

fn inproc_extractor() -> assets::Extractor {
    let pdfium = folio_app::extract::locate_pdfium(None).ok();
    Arc::new(move |path: &Path, media: &str| {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (text, segs) = extractor::extract_with(media, &bytes, pdfium.as_deref())?;
        Ok(assets::Extracted {
            text,
            segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
            ..Default::default()
        })
    })
}

fn settle(h: &CoreHost) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let busy = tasks.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        });
        if !busy || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    h.drain();
}

fn start(root: &Path) -> CoreHost {
    let h = CoreHost::open(&DataDirs::under(root)).expect("open");
    h.start_background(Arc::new(|| {}), inproc_extractor())
        .expect("background");
    h
}

/// Everything the window shows for the open project.
fn seen(h: &CoreHost) -> BTreeMap<String, Value> {
    let mut m = BTreeMap::new();
    for (q, a) in [
        ("assets.list", Value::Null),
        ("sources.list", Value::Null),
        ("evidence.list", Value::Null),
        ("search.query", json!({"text": "sediment"})),
        ("search.query", json!({"text": "permit"})),
        ("settings.appearance", Value::Null),
        ("project.current", Value::Null),
    ] {
        let mut v = h.query(q, &a).expect(q);
        without_build_times(&mut v);
        m.insert(format!("{q} {a}"), v);
    }
    for a in m["assets.list null"].as_array().expect("assets").clone() {
        let text = h
            .query("asset.text", &json!({"asset_id": a["id"]}))
            .expect("text");
        m.insert(format!("asset.text {}", a["id"]), text);
    }
    m
}

/// Projections (graph, search) are rebuilt from the records when a project opens; when they were
/// built is the one thing that may differ.
fn without_build_times(v: &mut Value) {
    match v {
        Value::Object(m) => {
            m.remove("built_at");
            m.values_mut().for_each(without_build_times);
        }
        Value::Array(a) => a.iter_mut().for_each(without_build_times),
        _ => {}
    }
}

/// Equal maps, or a panic naming the keys that differ and how.
fn same(after: &BTreeMap<String, Value>, before: &BTreeMap<String, Value>, what: &str) {
    let mut diffs = Vec::new();
    for k in before.keys().chain(after.keys()) {
        if before.get(k) != after.get(k) && !diffs.iter().any(|(d, _, _): &(String, _, _)| d == k) {
            diffs.push((k.clone(), before.get(k).cloned(), after.get(k).cloned()));
        }
    }
    assert!(diffs.is_empty(), "{what}: {diffs:#?}");
}

/// Every row of every table in a SQLite file (projection and bookkeeping tables listed in
/// `skip` aside), as text, keyed by table. Read-only.
fn rows(file: &Path, skip: &[&str]) -> BTreeMap<String, Vec<String>> {
    let c = Connection::open_with_flags(file, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).expect("open");
    let tables: Vec<String> = c
        .prepare(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .expect("q")
        .query_map([], |r| r.get(0))
        .expect("tables")
        .collect::<Result<_, _>>()
        .expect("names");
    let mut out = BTreeMap::new();
    for t in tables {
        if skip
            .iter()
            .any(|s| t == *s || (s.ends_with('*') && t.starts_with(&s[..s.len() - 1])))
        {
            continue;
        }
        let mut st = c.prepare(&format!("SELECT * FROM \"{t}\"")).expect("select");
        let n = st.column_count();
        let mut all: Vec<String> = st
            .query_map([], |r| {
                Ok((0..n)
                    .map(|i| {
                        format!("{:?}", r.get_ref(i).map(|v| v.data_type()).ok())
                            + &format!("{:?}", r.get::<_, rusqlite::types::Value>(i).ok())
                    })
                    .collect::<Vec<_>>()
                    .join("|"))
            })
            .expect("rows")
            .collect::<Result<_, _>>()
            .expect("row");
        all.sort();
        out.insert(t, all);
    }
    out
}

/// SHA-256 of every file under `dir` whose path contains `blobs`, keyed by its path below `dir`.
fn blobs(dir: &Path) -> BTreeMap<String, String> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
        for e in std::fs::read_dir(d).expect("dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else if p.components().any(|c| c.as_os_str() == "blobs") {
                let rel = p
                    .strip_prefix(base)
                    .expect("rel")
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, hex::encode(Sha256::digest(std::fs::read(&p).expect("read"))));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

fn files_named(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).expect("dir").flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|f| f == "backups") {
                continue; // backup copies are not the live data
            }
            out.extend(files_named(&p, name));
        } else if p.file_name().is_some_and(|f| f == name) {
            out.push(p);
        }
    }
    out.sort();
    out
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("mkdir");
    for e in std::fs::read_dir(from).expect("dir").flatten() {
        let p = e.path();
        let dest = to.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &dest);
        } else {
            std::fs::copy(&p, &dest).expect("copy");
        }
    }
}

/// Tables that are rebuilt (search index) or drained (outbox), and so legitimately differ.
const PROJECTION_SKIP: &[&str] = &["search_*", "outbox", "fts*", "asset_fts*", "find_*"];

#[test]
fn a_backup_restores_everything_exactly_both_ways() {
    let home = tempfile::tempdir().expect("tmp");
    let a = home.path().join("a");
    let h = start(&a);

    // ------------------------------------------------------------------ a project worth keeping
    let (created, _) = h
        .execute(cmd("project.create", json!({"name": "Rehearsal"}), None, None))
        .expect("create");
    let project = created["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), Some((&project, None)), None))
        .expect("open");
    let md = home.path().join("survey.md");
    std::fs::write(
        &md,
        "# Survey\n\nThe river sediment showed layered deposits, ünïcode ✓.\n\nSamples were taken in May.\n",
    )
    .expect("md");
    let pdf = home.path().join("permit.pdf");
    std::fs::write(
        &pdf,
        extractor::sample_pdf(&[
            &["Sampling permit, page one."],
            &["The permit allows coring at three stations."],
        ]),
    )
    .expect("pdf");
    h.import_paths(vec![md, pdf]).expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    assert!(
        assets
            .as_array()
            .expect("a")
            .iter()
            .all(|a| a["extraction"] == "extracted"),
        "{assets}"
    );
    let survey = assets
        .as_array()
        .expect("a")
        .iter()
        .find(|a| a["name"] == "survey.md")
        .expect("survey")["id"]
        .clone();

    // A source for the survey: typed details, one of them verified by you.
    let (src, _) = h
        .execute(cmd(
            "source.create",
            json!({ "kind": "report", "asset_id": survey, "fields": {
                "title": "River survey", "authors": [{ "family": "Okafor", "given": "N." }],
                "issued": "2023", "publisher": "Field Office"
            }}),
            None,
            Some(&project),
        ))
        .expect("source");
    let src_id = src["id"].as_str().expect("id").to_string();
    h.execute(cmd(
        "source.verify",
        json!({ "fields": ["issued"], "verified": true }),
        Some((&src_id, Some(1))),
        Some(&project),
    ))
    .expect("verify");
    // Evidence captured from the survey's text by position, and an observation of your own.
    let text = h.query("asset.text", &json!({"asset_id": survey})).expect("text");
    let whole = text["text"].as_str().expect("t");
    let words = "The river sediment showed layered deposits, ünïcode ✓.";
    let at = whole[..whole.find(words).expect("words")].chars().count() as u64;
    h.execute(cmd(
        "evidence.capture",
        json!({ "asset_id": survey, "char_start": at, "char_end": at + words.chars().count() as u64, "kind": "quote" }),
        None,
        Some(&project),
    ))
    .expect("capture");
    h.execute(cmd(
        "evidence.observe",
        json!({ "text": "The north station was not sampled." }),
        None,
        Some(&project),
    ))
    .expect("observe");
    // Your own choices: a setting and a topic name.
    let s = h.query("settings.appearance", &Value::Null).expect("settings");
    h.execute(cmd(
        "settings.appearance.set",
        json!({"theme": "light", "motion": "reduced"}),
        Some(("appearance", s["revision"].as_u64())),
        None,
    ))
    .expect("settings");
    settle(&h);
    let before = seen(&h);
    assert_eq!(
        before["evidence.list null"].as_array().map(Vec::len),
        Some(2),
        "{:?}",
        before["evidence.list null"]
    );
    let record_before = h.query("record.verify", &json!({})).expect("verify");
    assert_eq!(record_before["broken_at"], Value::Null);
    h.execute(cmd("session.close_project", json!({}), None, None))
        .expect("close");
    h.stop_background();
    drop(h);

    let project_files_a = files_named(&a, "project.sqlite");
    assert_eq!(project_files_a.len(), 1);
    let blobs_a = blobs(&a);
    assert!(blobs_a.len() >= 2, "the stored copies: {blobs_a:?}");

    // ------------------------------------------------- 1. the whole folder, restored elsewhere
    let b = home.path().join("restored-elsewhere");
    copy_dir(&a, &b);
    let h = start(&b);
    h.execute(cmd("project.open", json!({}), Some((&project, None)), None))
        .expect("open the copy");
    h.execute(cmd("search.rebuild", json!({}), None, None))
        .expect("rebuild search");
    settle(&h);
    let after_copy = seen(&h);
    same(
        &after_copy,
        &before,
        "the restored folder shows exactly what was there",
    );
    let record_copy = h.query("record.verify", &json!({})).expect("verify");
    assert_eq!(
        record_copy["broken_at"],
        Value::Null,
        "the record's chain survives the copy"
    );
    h.execute(cmd("session.close_project", json!({}), None, None))
        .expect("close");

    // ----------------------------------------------------- 2. delete the project, then restore it
    let list = h.query("projects.list", &Value::Null).expect("list");
    let p = list
        .as_array()
        .expect("l")
        .iter()
        .find(|p| p["id"] == project.as_str())
        .expect("listed")
        .clone();
    let (gone, _) = h
        .execute(cmd(
            "project.delete",
            json!({"confirm_name": "Rehearsal"}),
            Some((&project, p["revision"].as_u64())),
            None,
        ))
        .expect("delete");
    assert!(!h
        .query("projects.list", &Value::Null)
        .expect("list")
        .as_array()
        .expect("l")
        .iter()
        .any(|p| p["id"] == project.as_str()));
    h.execute(cmd(
        "project.restore",
        json!({"backup_id": gone["backup_id"]}),
        None,
        None,
    ))
    .expect("restore");
    h.execute(cmd("project.open", json!({}), Some((&project, None)), None))
        .expect("open restored");
    h.execute(cmd("search.rebuild", json!({}), None, None))
        .expect("rebuild search");
    settle(&h);
    let after_restore = seen(&h);
    same(
        &after_restore,
        &before,
        "the restored project shows exactly what was there",
    );
    h.execute(cmd("session.close_project", json!({}), None, None))
        .expect("close");
    h.stop_background();
    drop(h);

    // ------------------------------------------------------------- stored bytes and stored rows
    // The live project's stored files (the deletion backup made in step 2 holds copies too).
    let live = |m: BTreeMap<String, String>| -> BTreeMap<String, String> {
        m.into_iter()
            .filter(|(k, _)| k.starts_with("projects/"))
            .collect()
    };
    assert_eq!(
        live(blobs(&b)),
        live(blobs_a),
        "every stored file is byte-identical"
    );
    let project_files_b = files_named(&b, "project.sqlite");
    assert_eq!(project_files_a.len(), project_files_b.len());
    // Every record row is identical; visits and the audit log grow with every open, so they are
    // compared as "nothing lost": the old rows are all still there.
    for (fa, fb) in project_files_a.iter().zip(&project_files_b) {
        let ra = rows(fa, PROJECTION_SKIP);
        let rb = rows(fb, PROJECTION_SKIP);
        for (t, rows_a) in &ra {
            let rows_b = rb
                .get(t)
                .unwrap_or_else(|| panic!("table {t} is missing after restore"));
            if t == "visits" || t == "audit" {
                assert!(
                    rows_a.iter().all(|r| rows_b.contains(r)),
                    "{t}: an old row was lost"
                );
            } else {
                assert_eq!(rows_a, rows_b, "{t} changed");
            }
        }
    }
}

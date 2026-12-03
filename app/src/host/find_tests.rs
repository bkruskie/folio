//! ADR-0063 on the host: one search across a project, kept current by its events, and the
//! library's search across the projects the student included (read-only).

use super::{CoreHost, DataDirs, CLOSE_PROJECT};
use serde_json::{json, Value};

fn command(
    t: &str,
    payload: Value,
    target: Option<(&str, Option<u64>)>,
    project: Option<&str>,
    n: u8,
) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": format!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7f{n:02x}"),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": format!("f{n}"),
        "payload": payload
    })
}

fn kinds(r: &Value) -> Vec<String> {
    r["groups"]
        .as_array()
        .map(|g| {
            g.iter()
                .map(|x| x["kind"].as_str().unwrap_or("").to_string())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn everything_written_through_commands_is_found_and_the_library_searches_only_included_projects() {
    let d = tempfile::tempdir().expect("tempdir");
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
    let make = |name: &str, n: u8| {
        let (p, _) = h
            .execute(command("project.create", json!({ "name": name }), None, None, n))
            .expect("create");
        p["id"].as_str().expect("id").to_string()
    };
    let glaciers = make("Glacier retreat", 1);
    let other = make("Medieval trade", 2);

    h.execute(command(
        "project.open",
        json!({}),
        Some((&glaciers, None)),
        None,
        3,
    ))
    .expect("open");
    let (doc, _) = h
        .execute(command(
            "document.create",
            json!({"name": "Draft"}),
            None,
            Some(&glaciers),
            4,
        ))
        .expect("doc");
    let did = doc["summary"]["id"].as_str().expect("id").to_string();
    let seg = "seg_01a1cdcbf7cb7a478afc86e0dc7f7cb1";
    h.execute(command(
        "document.save",
        json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": seg },
            "content": [{ "type": "text", "text": "Alpine glaciers are retreating faster than models predicted." }] }] }, "origins": [] }),
        Some((&did, Some(1))),
        Some(&glaciers),
        5,
    ))
    .expect("save");
    h.execute(command(
        "claim.create",
        json!({ "text": "Glacier mass loss doubled since 2000", "kind": "hypothesis" }),
        None,
        Some(&glaciers),
        6,
    ))
    .expect("claim");

    // Found at once: the dispatcher kept the index current.
    let r = h
        .query("search.everything", &json!({ "query": { "text": "glacier" } }))
        .expect("search");
    assert_eq!(kinds(&r), vec!["paper", "claim"], "{r}");
    let hit = &r["groups"][0]["hits"][0];
    assert_eq!(hit["place"]["document_id"], json!(did));
    assert_eq!(hit["place"]["segment_id"], json!(seg));
    assert!(hit["snippet"].as_str().expect("s").contains('\u{E000}'));
    // Accents and phrases.
    let r = h
        .query(
            "search.everything",
            &json!({ "query": { "text": "\"faster than models\"" } }),
        )
        .expect("phrase");
    assert_eq!(kinds(&r), vec!["paper"]);
    // A changed paper: the old words are gone, unless earlier versions are asked for.
    h.execute(command(
        "document.save",
        json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": seg },
            "content": [{ "type": "text", "text": "Alpine ice is thinning everywhere." }] }] }, "origins": [] }),
        Some((&did, Some(2))),
        Some(&glaciers),
        7,
    ))
    .expect("save again");
    let r = h
        .query("search.everything", &json!({ "query": { "text": "predicted" } }))
        .expect("search");
    assert_eq!(kinds(&r), Vec::<String>::new());
    let r = h
        .query(
            "search.everything",
            &json!({ "query": { "text": "predicted", "versions": true } }),
        )
        .expect("search");
    assert_eq!(kinds(&r), vec!["paper_version"]);
    assert_eq!(r["groups"][0]["hits"][0]["place"]["revision"], json!(2));
    // A rebuild gives the same answers.
    let before = h
        .query("search.everything", &json!({ "query": { "text": "alpine" } }))
        .expect("search");
    h.execute(command(
        super::REBUILD_SEARCH,
        json!({}),
        None,
        Some(&glaciers),
        8,
    ))
    .expect("rebuild");
    let mut after = h
        .query("search.everything", &json!({ "query": { "text": "alpine" } }))
        .expect("search");
    after["elapsed_ms"] = before["elapsed_ms"].clone();
    assert_eq!(before, after);

    // Across projects: nothing until a project is included; then only it, read-only.
    h.execute(command(CLOSE_PROJECT, json!({}), None, None, 9))
        .expect("close");
    let none = h
        .query("library.search", &json!({ "text": "glacier" }))
        .expect("lib");
    assert_eq!(none["projects"], json!([]));
    assert_eq!(none["not_shared"], json!(2));
    let (shared, events) = h
        .execute(command(
            "project.search.share",
            json!({ "shared": true }),
            Some((&glaciers, None)),
            None,
            10,
        ))
        .expect("share");
    assert_eq!(shared["shared"], json!(true));
    assert!(events
        .iter()
        .any(|e| e.event.event_type == "project.search_shared"));
    let db = d.path().join("projects").join(&glaciers).join("project.sqlite");
    let untouched = std::fs::read(&db).expect("db");
    let found = h
        .query("library.search", &json!({ "text": "alpine" }))
        .expect("lib");
    assert_eq!(found["not_shared"], json!(1));
    let p = &found["projects"][0];
    assert_eq!(p["project_id"], json!(glaciers));
    assert_eq!(p["name_matched"], json!(false));
    assert_eq!(p["hits"][0]["kind"], json!("paper"), "{found}");
    assert_eq!(p["hits"][0]["place"]["segment_id"], json!(seg));
    // The project's name matches too (accents and case ignored).
    let by_name = h
        .query("library.search", &json!({ "text": "GLACIER" }))
        .expect("lib");
    assert_eq!(by_name["projects"][0]["name_matched"], json!(true), "{by_name}");
    assert_eq!(
        std::fs::read(&db).expect("db"),
        untouched,
        "read in place, never written"
    );
    assert_eq!(
        h.query("library.search.shared", &Value::Null).expect("shared"),
        json!([glaciers])
    );
    // Taken out again: no longer searched.
    h.execute(command(
        "project.search.share",
        json!({ "shared": false }),
        Some((&glaciers, None)),
        None,
        11,
    ))
    .expect("unshare");
    let gone = h
        .query("library.search", &json!({ "text": "alpine" }))
        .expect("lib");
    assert_eq!(gone["projects"], json!([]));
    // A project that does not exist, or a payload that is not a choice, is refused.
    assert!(h
        .execute(command(
            "project.search.share",
            json!({ "shared": true }),
            Some(("prj_01a1cdcbf7cb7a478afc86e0dc7f7ca1", None)),
            None,
            12
        ))
        .is_err());
    assert!(h
        .execute(command(
            "project.search.share",
            json!({ "everything": true }),
            Some((&other, None)),
            None,
            13
        ))
        .is_err());
}

fn settle(h: &CoreHost) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let busy = tasks.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        });
        if !busy || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.drain();
}

/// Word 97-2003 and Rich Text files are imported, read (by the extractor's own code, as in the
/// child) and found by the project search; before ADR-0063 the store refused their types.
#[test]
fn word_97_2003_and_rich_text_files_are_imported_and_searchable() {
    let d = tempfile::tempdir().expect("tempdir");
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
    h.start_background(
        std::sync::Arc::new(|| {}),
        std::sync::Arc::new(|path: &std::path::Path, media: &str| {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let x = extractor::extract_full(media, &bytes, None).map_err(|r| r.reason)?;
            Ok(domain::assets::Extracted {
                text: x.text,
                segments: x.segments.into_iter().map(|s| (s.text, s.locator)).collect(),
                ..Default::default()
            })
        }),
    )
    .expect("background");
    let (p, _) = h
        .execute(command(
            "project.create",
            json!({ "name": "Old files" }),
            None,
            None,
            20,
        ))
        .expect("create");
    let pid = p["id"].as_str().expect("id").to_string();
    h.execute(command("project.open", json!({}), Some((&pid, None)), None, 21))
        .expect("open");
    let doc = d.path().join("minutes.doc");
    std::fs::write(
        &doc,
        extractor::worddoc::sample(
            &[(
                "Minutes of the harbour committee\rThe breakwater needs repair.\r",
                false,
            )],
            Some("Harbour minutes"),
            Some("J. Smith"),
        ),
    )
    .expect("write");
    let rtf = d.path().join("letter.rtf");
    std::fs::write(
        &rtf,
        "{\\rtf1\\ansi Dear committee, the breakwater is failing.\\par}",
    )
    .expect("write");
    h.import_paths(vec![doc, rtf]).expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let list = assets.as_array().expect("list");
    assert_eq!(list.len(), 2, "{assets}");
    for a in list {
        assert_eq!(a["extraction"], json!("extracted"), "{a}");
    }
    let r = h
        .query("search.everything", &json!({ "query": { "text": "breakwater" } }))
        .expect("search");
    assert_eq!(r["groups"][0]["kind"], json!("source_text"));
    assert_eq!(r["groups"][0]["total"], json!(2), "{r}");
    h.stop_background();
}

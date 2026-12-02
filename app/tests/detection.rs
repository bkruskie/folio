//! Source details through the host with the real extractor child (ADR-0048): a Word file, a web
//! page and a BibTeX file are imported and their details read in the child; a file imported
//! without detection is looked at again in the background when the project opens and on
//! "Look again"; the history of a source is read from the record.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{kinds, Id};
use folio_app::extract::{detector_with, extractor_with, locate_pdfium, Child, EXTRACT_ARG};
use folio_app::host::{CoreHost, DataDirs};
use serde_json::{json, Value};

fn child() -> Result<Child, String> {
    Ok(Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![EXTRACT_ARG.to_string()],
    })
}

fn cmd(project: &str, t: &str, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": if project.is_empty() { Value::Null } else { json!(project) },
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "detect",
        "payload": payload
    })
}

fn settle(h: &CoreHost) {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let busy = tasks.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        });
        if !busy || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    h.drain();
}

const PAGE: &str = r#"<html><head><title>Designing responsibility | JSS</title>
<meta name="citation_title" content="Designing responsibility">
<meta name="citation_author" content="Lindqvist, Anna">
<meta name="citation_doi" content="10.1080/01402390.2024.1234567">
<meta property="og:title" content="Designing Responsibility (preprint)">
</head><body><p>Received: 12 March 2023</p><p>Body.</p></body></html>"#;

#[test]
fn every_kind_of_file_is_asked_what_it_says_in_the_child() {
    assert_eq!(
        extractor::details::DETECTOR_VERSION,
        domain::sourcedetails::DETECTOR_VERSION
    );
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    h.start_background_with(
        Arc::new(|| {}),
        extractor_with(child, locate_pdfium(None), || Err("no OCR".into())),
        Some(detector_with(child, locate_pdfium(None))),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("", "project.create", json!({ "name": "Paper" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("", "project.open", json!({}), Some((&project, None))))
        .expect("open");

    let inbox = dir.path().join("inbox");
    std::fs::create_dir_all(&inbox).expect("mkdir");
    let core = r#"<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Field notes</dc:title><dc:creator>Hale, Morgan</dc:creator></cp:coreProperties>"#;
    let body = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Notes. ISSN 0140-2390</w:t></w:r></w:p></w:body></w:document>"#;
    let docx = extractor::zip::write_zip(&[
        ("docProps/core.xml", core.as_bytes(), true),
        ("word/document.xml", body.as_bytes(), true),
    ]);
    std::fs::write(inbox.join("notes.docx"), docx).expect("docx");
    std::fs::write(inbox.join("page.html"), PAGE).expect("html");
    std::fs::write(
        inbox.join("refs.bib"),
        "@article{a, title={Designing responsibility}, author={Lindqvist, Anna}, year={2024}, journal={JSS}, volume={47}}\n@book{b, title={Rivers}, year={2019}}\n",
    )
    .expect("bib");
    h.import_paths(vec![
        inbox.join("notes.docx"),
        inbox.join("page.html"),
        inbox.join("refs.bib"),
    ])
    .expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let id_of = |name: &str| {
        let a = assets
            .as_array()
            .expect("list")
            .iter()
            .find(|a| a["name"] == name)
            .expect("asset")
            .clone();
        assert_eq!(a["extraction"], "extracted", "{a}");
        a["id"].as_str().expect("id").to_string()
    };
    let detect = |id: &str| {
        h.query("source.detect", &json!({ "asset_id": id }))
            .expect("detect")
    };

    let d = detect(&id_of("notes.docx"));
    let vals = d["values"].as_array().expect("values");
    assert!(vals
        .iter()
        .any(|v| v["field"] == "title" && v["value"] == "Field notes"));
    assert!(
        vals.iter()
            .any(|v| v["field"] == "issn" && v["found_in"] == "line 1 of the file's text"),
        "{vals:?}"
    );

    let d = detect(&id_of("page.html"));
    let vals = d["values"].as_array().expect("values");
    assert!(vals
        .iter()
        .any(|v| v["field"] == "doi" && v["confidence"] == "high"));
    assert!(vals
        .iter()
        .any(|v| v["field"] == "received" && v["value"] == "2023-03-12"));
    assert!(d["conflicts"]
        .as_array()
        .expect("c")
        .iter()
        .any(|c| c["field"] == "title"));

    let bib = id_of("refs.bib");
    let d = detect(&bib);
    assert_eq!(d["references"].as_array().expect("refs").len(), 2);
    assert!(
        d["values"]
            .as_array()
            .expect("v")
            .iter()
            .all(|v| v["field"] != "doi"),
        "no clues from reference files"
    );

    // Add the first entry as a source; its history is read from the record.
    let (s, _) = h
        .execute(cmd(
            &project,
            "source.create",
            json!({ "kind": "journal_article", "from_reference": { "asset_id": bib, "index": 1 }, "fields": {
                "title": "Designing responsibility", "authors": [{ "family": "Lindqvist", "given": "Anna" }],
                "issued": "2024", "container_title": "JSS", "volume": "47" } }),
            None,
        ))
        .expect("added");
    assert!(s["field_states"]
        .as_array()
        .expect("states")
        .iter()
        .all(|f| f["origin"] == "file"));
    let sid = s["id"].as_str().expect("id");
    let hist = h
        .query("source.history", &json!({ "source_id": sid }))
        .expect("history");
    assert_eq!(hist[0]["event"], "source.created");

    // "Look again" queues a fresh look in the background.
    let page = id_of("page.html");
    let before = detect(&page)["detected_at"].as_i64().expect("at");
    std::thread::sleep(Duration::from_millis(5));
    h.execute(cmd(&project, "source.look_again", json!({}), Some((&page, None))))
        .expect("asked");
    settle(&h);
    let after = detect(&page);
    assert!(after["detected_at"].as_i64().expect("at") > before);
    assert_eq!(after["looking"], false);
}

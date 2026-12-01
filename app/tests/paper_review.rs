//! Reviewing a paper through the host, as the window does it: a Glass Screen figure placed in
//! the paper with its caption and credit (the figure's region drawn in the child), exported to
//! DOCX and PDF with the picture and the credit; comments listed with their anchors; two
//! versions compared.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{kinds, Id};
use folio_app::extract::{extractor_with, locate_pdfium, Child, EXTRACT_ARG};
use folio_app::host::{CoreHost, DataDirs};
use serde_json::{json, Value};

fn child() -> Result<Child, String> {
    Ok(Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![EXTRACT_ARG.to_string()],
    })
}

thread_local! {
    static PROJECT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn cmd(t: &str, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    let project = PROJECT.with(|p| p.borrow().clone());
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "review",
        "payload": payload
    })
}

fn settle(h: &CoreHost) {
    let deadline = Instant::now() + Duration::from_secs(60);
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

fn picture(dir: &Path) -> PathBuf {
    let pdf = extractor::sample_pdf_with_image(&["Blame by year"], (500.0, 50.0, 10.0, 10.0));
    let png = child()
        .expect("child")
        .page_png(&pdf, &locate_pdfium(None).expect("pdfium"), 1, 800)
        .expect("drawn");
    let p = dir.join("chart.png");
    std::fs::write(&p, png).expect("write");
    p
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

#[test]
fn a_figure_goes_into_the_paper_and_out_to_docx_and_pdf_with_its_credit() {
    folio_app::host::set_child(child().expect("child"));
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    h.start_background(
        Arc::new(|| {}),
        extractor_with(child, locate_pdfium(None), folio_app::ocr::locate),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("project.create", json!({ "name": "Paper" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), Some((&project, None))))
        .expect("open");
    PROJECT.with(|p| *p.borrow_mut() = Some(project.clone()));

    h.import_paths(vec![picture(dir.path())]).expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let asset = assets[0]["id"].as_str().expect("id").to_string();
    let (src, _) = h
        .execute(cmd(
            "source.create",
            json!({ "kind": "book", "asset_id": asset, "fields": {
                "title": "Machines and blame", "authors": [{ "family": "Abbott", "given": "Bea" }],
                "issued": "2019", "publisher": "Harbor Press" } }),
            None,
        ))
        .expect("source");
    let (f, _) = h
        .execute(cmd(
            "figure.capture",
            json!({ "asset_id": asset, "area": { "page": null, "x": 0.0, "y": 0.0, "w": 1.0, "h": 0.4 } }),
            None,
        ))
        .expect("figure");
    let evd = f["evidence_id"].as_str().expect("id").to_string();
    let img = h
        .query("figure.image", &json!({ "evidence_id": evd }))
        .expect("drawn");
    assert!(img["data_url"]
        .as_str()
        .expect("url")
        .starts_with("data:image/png;base64,"));

    let placed = h
        .query(
            "figure.placement",
            &json!({ "evidence_id": evd, "style": "apa7", "number": 1, "title": "Blame by year", "page": "45" }),
        )
        .expect("placement");
    assert_eq!(placed["source_id"], src["id"]);
    assert_eq!(
        placed["credit"],
        "Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press."
    );

    // The paper: a paragraph, then the figure's nodes, saved through the core.
    let (d, _) = h
        .execute(cmd(
            "document.create",
            json!({ "name": "Paper", "settings": {
            "style": "apa7", "title": "Who Decides?", "author": "Mara Jensen", "course": "", "instructor": "",
            "date": "", "running_head": null } }),
            None,
        ))
        .expect("doc");
    let doc = d["summary"]["id"].as_str().expect("id").to_string();
    let a = seg();
    let mut blocks = vec![json!({ "type": "paragraph", "attrs": { "segmentId": a },
        "content": [{ "type": "text", "text": "Blame moves to design." }] })];
    blocks.extend(placed["nodes"].as_array().expect("nodes").iter().cloned());
    let (d, _) = h
        .execute(cmd(
            "document.save",
            json!({ "body": { "type": "doc", "content": blocks }, "origins": [] }),
            Some((&doc, Some(1))),
        ))
        .expect("saved");
    let rev = d["summary"]["revision"].as_u64().expect("rev");

    // DOCX: the figure's region as a picture, the alt text, the credit and the reference.
    let (_, bytes) = h.export_document(&doc, export::Format::Docx).expect("docx");
    let text = String::from_utf8_lossy(&bytes).to_string();
    assert!(
        text.contains("word/media/image1.png"),
        "the figure is placed as a picture"
    );
    assert!(text.contains(">Figure 1<") && text.contains(">Blame by year<"));
    assert!(text.contains(">. From <"), "credit text");
    assert!(
        text.contains("Abbott, B. (2019)."),
        "the credited source is in the references"
    );
    // PDF: one picture placed, and the credit and label as words.
    let (_, pdf) = h.export_document(&doc, export::Format::Pdf).expect("pdf");
    assert!(pdf.windows(13).any(|w| w == b"/Subtype /Ima"), "an image object");
    let (_, txt) = h.export_document(&doc, export::Format::Text).expect("text");
    let txt = String::from_utf8(txt).expect("utf8");
    assert!(txt.contains("Figure 1"), "{txt}");
    assert!(
        txt.contains("Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press."),
        "{txt}"
    );

    // The style changes after placing: the credit is written in the new style (and the paper
    // window is told the same through `figure.caption`).
    let (d, _) = h
        .execute(cmd(
            "document.settings.set",
            json!({ "settings": { "style": "mla9", "title": "Who Decides?", "author": "Mara Jensen",
                "course": "", "instructor": "", "date": "", "running_head": null } }),
            Some((&doc, Some(rev))),
        ))
        .expect("style changed");
    let rev = d["summary"]["revision"].as_u64().expect("rev");
    let (_, txt) = h.export_document(&doc, export::Format::Text).expect("text");
    let txt = String::from_utf8(txt).expect("utf8");
    assert!(
        txt.contains("Fig. 1. Blame by year. Source: Abbott, Bea."),
        "{txt}"
    );
    let cap = h
        .query(
            "figure.caption",
            &json!({ "style": "mla9", "number": 2, "attrs": placed["nodes"][0]["attrs"] }),
        )
        .expect("caption");
    assert_eq!(cap["label"], "Fig. 2.");
    assert!(cap["credit"]
        .as_str()
        .is_some_and(|c| c.starts_with("Source: Abbott")));

    // A comment on the paragraph, listed with its anchor; then a version comparison.
    h.execute(cmd(
        "comment.add",
        json!({ "document_id": doc, "revision": rev, "segment_id": a, "start": 0, "end": 5, "text": "Whose blame?" }),
        None,
    ))
    .expect("comment");
    let list = h
        .query("comments.list", &json!({ "document_id": doc }))
        .expect("comments");
    assert_eq!(list[0]["quote"], "Blame");
    assert_eq!(list[0]["anchor"]["state"], "exact");
    let c = h
        .query(
            "document.compare",
            &json!({ "document_id": doc, "from": 1, "to": rev }),
        )
        .expect("compare");
    assert_eq!(c["passages"][0]["status"], "inserted");
    // The window cannot propose comments as the assistant.
    let e = h
        .execute(cmd(
            "comment.propose",
            json!({ "document_id": doc, "revision": rev, "segment_id": a, "start": 0, "end": 5, "text": "x" }),
            None,
        ))
        .expect_err("assistant only");
    assert_eq!(e.code, csm::ErrorCode::AuthDenied);
}

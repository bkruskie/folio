//! Mixed PDFs: a PDF with some text pages and some scanned pages is read page by page. Pages with
//! a text layer keep their own text; pages without one are drawn in the limited child and read by
//! Tesseract, and only those pages are marked as OCR. Without Tesseract the text pages are still
//! read and nothing is invented for the scanned ones.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use csm::TextOrigin;
use folio_app::extract::{extractor_with, locate_pdfium, Child};

fn child() -> Result<Child, String> {
    Ok(Child {
        exe: PathBuf::from(env!("CARGO_BIN_EXE_folio")),
        args: vec![folio_app::extract::EXTRACT_ARG.to_string()],
    })
}

fn pdfium() -> Result<PathBuf, String> {
    locate_pdfium(None)
}

fn no_ocr() -> Result<PathBuf, String> {
    Err(folio_app::ocr::UNAVAILABLE.into())
}

/// A stand-in Tesseract that reads the picture from stdin, counts its calls, and answers with
/// fixed words.
fn fake_tesseract(dir: &Path, words: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("tesseract");
    let calls = dir.join("calls");
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\ncat > /dev/null\necho x >> '{}'\nprintf '%s\\n\\f' '{words}'\n",
            calls.display()
        ),
    )
    .expect("write");
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    p
}

fn calls(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join("calls"))
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

fn slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take((end - start) as usize)
        .collect()
}

const PAGE1: &str = "Autonomous defence systems act faster than people.";
const PAGE3: &str = "Responsibility sits with whoever sets the threshold.";
const SCANNED: &str = "Incidents fell 37% between 2019 and 2021.";

#[test]
fn a_mixed_pdf_is_read_page_by_page_and_only_scanned_pages_are_ocr() {
    let dir = tempfile::tempdir().expect("tmp");
    let pdf = extractor::sample_mixed_pdf(&[&[PAGE1], &[], &[PAGE3]]);
    let path = dir.path().join("mixed.pdf");
    std::fs::write(&path, &pdf).expect("write");

    let tess = fake_tesseract(dir.path(), SCANNED);
    let ex = extractor_with(child, pdfium(), move || Ok(tess.clone()));
    let x = ex(&path, "application/pdf").expect("read");

    assert_eq!(x.pages, Some(3));
    assert_eq!(x.ocr_pages, vec![2], "only the scanned page is marked OCR");
    assert_eq!(
        x.text_origin,
        TextOrigin::TextLayer,
        "text pages keep their text layer"
    );
    assert_eq!(calls(dir.path()), 1, "OCR ran on the scanned page only");
    // Every page's words, in order, each segment on its true page and slicing back exactly.
    let by_page = |p: u32| -> String {
        x.segments
            .iter()
            .filter(|(_, l)| l.page == Some(p))
            .map(|(w, _)| w.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(by_page(1), PAGE1);
    assert_eq!(by_page(2), SCANNED);
    assert_eq!(by_page(3), PAGE3);
    for (words, l) in &x.segments {
        assert_eq!(&slice(&x.text, l.char_start, l.char_end), words);
    }
    // The figure regions PDFium found are kept (the scanned page is one picture).
    assert!(x.figures.iter().any(|f| f.page == Some(2)));

    // Without Tesseract: the text pages are still read; the scanned page stays empty, unmarked.
    let ex = extractor_with(child, pdfium(), no_ocr);
    let x = ex(&path, "application/pdf").expect("text pages still read");
    assert!(x.ocr_pages.is_empty());
    assert_eq!(x.text_origin, TextOrigin::TextLayer);
    assert!(x.segments.iter().all(|(_, l)| l.page != Some(2)));
    assert!(!x.text.contains("Incidents"), "nothing invented");
    assert!(x.segments.iter().any(|(_, l)| l.page == Some(3)));
}

#[test]
fn a_pdf_with_text_on_every_page_never_runs_ocr() {
    let dir = tempfile::tempdir().expect("tmp");
    let pdf = extractor::sample_mixed_pdf(&[&[PAGE1], &[PAGE3]]);
    let path = dir.path().join("text.pdf");
    std::fs::write(&path, &pdf).expect("write");
    let tess = fake_tesseract(dir.path(), SCANNED);
    let ex = extractor_with(child, pdfium(), move || Ok(tess.clone()));
    let x = ex(&path, "application/pdf").expect("read");
    assert_eq!(calls(dir.path()), 0);
    assert!(x.ocr_pages.is_empty());
    assert!(!x.text.contains("Incidents"));
}

#[test]
fn a_fully_scanned_pdf_marks_every_page_read_as_ocr() {
    let dir = tempfile::tempdir().expect("tmp");
    let pdf = extractor::sample_mixed_pdf(&[&[], &[]]);
    let path = dir.path().join("scan.pdf");
    std::fs::write(&path, &pdf).expect("write");
    let tess = fake_tesseract(dir.path(), SCANNED);
    let ex = extractor_with(child, pdfium(), move || Ok(tess.clone()));
    let x = ex(&path, "application/pdf").expect("read");
    assert_eq!(x.text_origin, TextOrigin::Ocr);
    assert_eq!(x.ocr_pages, vec![1, 2]);
}

fn cmd(
    project: &str,
    t: &str,
    payload: serde_json::Value,
    target: Option<(&str, Option<u64>)>,
) -> serde_json::Value {
    serde_json::json!({
        "contract_version": "1.0",
        "command_id": csm::Id::<csm::kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": (!project.is_empty()).then_some(project),
        "target": target.map(|(id, rev)| serde_json::json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "mixed",
        "payload": payload
    })
}

/// Through the host, as the window uses it: the mixed PDF is imported, `asset.visual` names the
/// OCR page, and a passage on that page is highlighted, noted and listed by `annotations.list`.
#[test]
fn the_host_reports_ocr_pages_and_keeps_highlights_on_them() {
    use folio_app::host::{CoreHost, DataDirs};
    use serde_json::{json, Value};
    use std::time::{Duration, Instant};

    folio_app::host::set_child(child().expect("child"));
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    let tess = fake_tesseract(dir.path(), SCANNED);
    h.start_background(
        std::sync::Arc::new(|| {}),
        extractor_with(child, pdfium(), move || Ok(tess.clone())),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("", "project.create", json!({ "name": "Paper" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("", "project.open", json!({}), Some((&project, None))))
        .expect("open");
    let path = dir.path().join("mixed.pdf");
    std::fs::write(&path, extractor::sample_mixed_pdf(&[&[PAGE1], &[], &[PAGE3]])).expect("write");
    h.import_paths(vec![path]).expect("import");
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
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let asset = assets[0]["id"].as_str().expect("id").to_string();
    assert_eq!(assets[0]["extraction"], "extracted", "{assets}");
    let v = h
        .query("asset.visual", &json!({ "asset_id": asset }))
        .expect("visual");
    assert_eq!(v["ocr_pages"], json!([2]), "{v}");
    assert_eq!(v["text_origin"], "text_layer");

    let t = h
        .query("asset.text", &json!({ "asset_id": asset }))
        .expect("text");
    let seg = t["segments"]
        .as_array()
        .expect("segs")
        .iter()
        .find(|s| s["locator"]["page"] == 2)
        .expect("page 2 read by OCR")
        .clone();
    let start = seg["locator"]["char_start"].as_u64().expect("start");
    let (hl, _) = h
        .execute(cmd(
            &project,
            "highlight.add",
            json!({ "asset_id": asset, "char_start": start, "char_end": start + 9, "colour": "gold" }),
            None,
        ))
        .expect("highlighted");
    assert_eq!(hl["text"], "Incidents");
    assert_eq!(hl["page"], 2);
    let hid = hl["id"].as_str().expect("id").to_string();
    h.execute(cmd(
        &project,
        "source_note.add",
        json!({ "asset_id": asset, "highlight_id": hid, "text": "Check the original scan." }),
        None,
    ))
    .expect("noted");
    let a = h
        .query("annotations.list", &json!({ "asset_id": asset }))
        .expect("list");
    assert_eq!(a["highlights"].as_array().expect("h").len(), 1);
    assert_eq!(a["notes"][0]["page"], 2);
}

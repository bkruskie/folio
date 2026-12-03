//! Glass Screen through the host, as the window uses it: a picture is imported (decoded only in
//! the child), its text is read by OCR and marked as such, a region is saved as a figure whose
//! visible text Folio reads itself, the window cannot write the visible or model layers, "Ask
//! Glass Screen" says why it is unavailable, and only a visible number backs a statistic.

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
        "correlation_id": "glass",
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

/// A picture of printed words: a text PDF page drawn as PNG by the child.
fn picture_of_words(dir: &Path, lines: &[&str]) -> PathBuf {
    let pdf = extractor::sample_pdf_with_image(lines, (500.0, 50.0, 10.0, 10.0));
    let png = child()
        .expect("child")
        .page_png(&pdf, &locate_pdfium(None).expect("pdfium"), 1, 2400)
        .expect("drawn");
    let p = dir.join("chart.png");
    std::fs::write(&p, png).expect("write");
    p
}

#[test]
fn a_picture_becomes_a_figure_with_layers_kept_apart_through_the_host() {
    let Ok(tess) = folio_app::ocr::locate() else {
        eprintln!("Tesseract not installed: skipped");
        return;
    };
    folio_app::host::set_child(child().expect("child"));
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    let t = tess.clone();
    h.start_background(
        Arc::new(|| {}),
        extractor_with(child, locate_pdfium(None), move || Ok(t.clone())),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("project.create", json!({ "name": "Paper" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), Some((&project, None))))
        .expect("open");
    PROJECT.with(|p| *p.borrow_mut() = Some(project.clone()));

    let pic = picture_of_words(dir.path(), &["Reported incidents fell 37 percent"]);
    h.import_paths(vec![pic]).expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let a = &assets.as_array().expect("list")[0];
    assert_eq!(a["media_type"], "image/png");
    assert_eq!(a["extraction"], "extracted", "{a}");
    let asset = a["id"].as_str().expect("id").to_string();
    let v = h
        .query("asset.visual", &json!({ "asset_id": asset }))
        .expect("visual");
    assert_eq!(v["text_origin"], "ocr", "OCR text is labelled as OCR");
    assert!(v["image"]["width"].as_u64().expect("width") > 0);
    let img = h
        .query("asset.image", &json!({ "asset_id": asset }))
        .expect("image");
    assert!(img["data_url"]
        .as_str()
        .expect("url")
        .starts_with("data:image/png;base64,"));

    // Save the whole picture as a figure: Folio reads its visible text itself.
    let (f, _) = h
        .execute(cmd(
            "figure.capture",
            json!({ "asset_id": asset, "area": { "page": null, "x": 0.0, "y": 0.0, "w": 1.0, "h": 0.3 } }),
            None,
        ))
        .expect("captured");
    let visible = f["visible_text"].as_str().unwrap_or_default().to_string();
    assert!(visible.contains("37"), "visible text read by OCR: {f}");
    assert!(f["model_reading"].is_null() && f["your_description"].is_null());
    let id = f["evidence_id"].as_str().expect("id").to_string();
    let rev = f["revision"].as_u64().expect("rev");

    // The window can never write the visible layer or a model reading.
    for (ty, payload) in [
        ("figure.visible", json!({ "text": "Incidents fell 90%" })),
        ("figure.read", json!({ "text": "90%", "model": "m" })),
    ] {
        let e = h
            .execute(cmd(ty, payload, Some((&id, None))))
            .expect_err("refused");
        assert_eq!(e.code, csm::ErrorCode::AuthDenied, "{ty}");
    }
    // Ask Glass Screen without a vision model: refused, with the reason the button shows.
    let status = h.query("vision.status", &Value::Null).expect("status");
    assert_eq!(status["vision"]["ready"], false);
    assert_eq!(status["ocr"]["available"], true);
    let why = status["vision"]["reason"].as_str().expect("reason");
    assert!(why.contains("No vision model"), "{why}");
    let e = h
        .execute(cmd("vision.read_figure", json!({}), Some((&id, None))))
        .expect_err("no model");
    assert!(e.summary.contains("No vision model"), "{}", e.summary);

    // A number that is not visible is refused; the visible one is confirmed and backs a statistic.
    let e = h
        .execute(cmd(
            "figure.confirm_number",
            json!({ "number": "90" }),
            Some((&id, Some(rev))),
        ))
        .expect_err("not visible");
    assert!(e.summary.contains("A model's reading cannot become a statistic"));
    let (f, _) = h
        .execute(cmd(
            "figure.confirm_number",
            json!({ "number": "37" }),
            Some((&id, Some(rev))),
        ))
        .expect("confirmed");
    assert_eq!(f["confirmed_number"], "37");
    h.execute(cmd(
        "claim.create",
        json!({ "text": "Reported incidents fell 37 percent.", "kind": "statistic", "evidence": [id] }),
        None,
    ))
    .expect("a visible, confirmed number backs the statistic");
    let figs = h
        .query("figures.list", &json!({ "asset_id": asset }))
        .expect("figures");
    assert_eq!(figs.as_array().expect("list").len(), 1);
    // The figure, its readings and the vision session agree with the record (audit 2026-12).
    let check = h.query("record.check", &Value::Null).expect("check");
    assert_eq!(check["agrees"], true, "{check}");
}

/// OCR word positions (ADR-0055): a quotation cut from a picture's OCR text has its exact line
/// cut out of the picture, and a region of the picture names the words of the text it covers.
#[test]
fn an_ocr_quotation_is_cut_out_of_its_picture_by_word_positions() {
    let Ok(tess) = folio_app::ocr::locate() else {
        eprintln!("Tesseract not installed: skipped");
        return;
    };
    folio_app::host::set_child(child().expect("child"));
    let dir = tempfile::tempdir().expect("tmp");
    let h = CoreHost::open(&DataDirs::under(&dir.path().join("data"))).expect("open");
    let t = tess.clone();
    h.start_background(
        Arc::new(|| {}),
        extractor_with(child, locate_pdfium(None), move || Ok(t.clone())),
    )
    .expect("background");
    let (p, _) = h
        .execute(cmd("project.create", json!({ "name": "Boxes" }), None))
        .expect("create");
    let project = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), Some((&project, None))))
        .expect("open");
    PROJECT.with(|p| *p.borrow_mut() = Some(project.clone()));
    let pic = picture_of_words(
        dir.path(),
        &[
            "The harbour wall was rebuilt in 1931",
            "after the great storm of that winter",
        ],
    );
    h.import_paths(vec![pic]).expect("import");
    settle(&h);
    let assets = h.query("assets.list", &Value::Null).expect("assets");
    let asset = assets[0]["id"].as_str().expect("id").to_string();
    let text = h
        .query("asset.text", &json!({ "asset_id": asset }))
        .expect("text");
    let whole = text["text"].as_str().expect("t").to_string();
    let word = "storm";
    let Some(byte) = whole.find(word) else {
        panic!("OCR did not read the word: {whole:?}")
    };
    let at = whole[..byte].chars().count() as u64;
    let (e, _) = h
        .execute(cmd(
            "evidence.capture",
            json!({ "asset_id": asset, "char_start": at, "char_end": at + 5, "kind": "quote" }),
            None,
        ))
        .expect("capture");
    let id = e["id"].as_str().expect("id").to_string();
    let c = h
        .query("evidence.ocr_crop", &json!({ "evidence_id": id }))
        .expect("crop");
    assert!(
        c["data_url"]
            .as_str()
            .expect("a crop")
            .starts_with("data:image/png;base64,"),
        "{c}"
    );
    let r: Vec<f64> = c["region"]
        .as_array()
        .expect("region")
        .iter()
        .filter_map(Value::as_f64)
        .collect();
    assert_eq!(r.len(), 4);
    // The second line, not the whole picture.
    assert!(
        r[1] > 0.0 && r[3] < 0.2 && r.iter().all(|v| (0.0..=1.0).contains(v)),
        "{r:?}"
    );
    // The whole picture's words, from the region.
    let w = h
        .query(
            "ocr.region_words",
            &json!({ "asset_id": asset, "region": [0.0, 0.0, 1.0, 1.0] }),
        )
        .expect("words");
    assert_eq!(w["kept"], true);
    assert!(w["text"].as_str().expect("text").contains("harbour"), "{w}");
    let none = h
        .query(
            "ocr.region_words",
            &json!({ "asset_id": asset, "region": [0.99, 0.99, 0.01, 0.01] }),
        )
        .expect("words");
    assert_eq!(none["words"], 0);
}

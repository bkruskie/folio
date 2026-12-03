//! Folio Capture: the sealed snapshot is a real PDF whose text layer is exactly the visible text,
//! page by page, so the existing extractor gives back exact passages with page locators; the
//! capture record is sealed; `source_for_url` finds the captured source.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, Id, Target};
use domain::assets::{self, Extracted, Extractor};
use domain::capture::{self, CapturePayload, DetectedMeta, SnapshotInfo, TextItem, WirePage};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

fn pdfium() -> PathBuf {
    let name = if cfg!(windows) {
        "pdfium.dll"
    } else if cfg!(target_os = "macos") {
        "libpdfium.dylib"
    } else {
        "libpdfium.so"
    };
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/resources/pdfium")
        .join(name);
    assert!(
        p.is_file(),
        "PDFium missing at {}: run tools/fetch_pdfium.py",
        p.display()
    );
    p
}

fn jpeg_b64() -> String {
    let bytes = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tiny.jpg"))
        .expect("jpg");
    // standard base64 (the extension sends canvas.toDataURL output)
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn item(t: &str, x: f64, y: f64, w: f64) -> TextItem {
    TextItem {
        t: t.into(),
        x,
        y,
        w,
        h: 20.0,
    }
}

fn payload(mode: &str, selection: Option<&str>) -> CapturePayload {
    CapturePayload {
        mode: mode.into(),
        url: "https://journal.example.org/articles/designing-responsibility#top".into(),
        title: Some("Designing Responsibility".into()),
        captured_at: 1_764_547_200_000,
        pages: vec![
            WirePage {
                width: 800.0,
                height: 1035.0,
                jpeg_base64: jpeg_b64(),
                text: vec![
                    item("Designing Responsibility", 40.0, 40.0, 300.0),
                    item(
                        "Debates over autonomous systems inherited a vocabulary.",
                        40.0,
                        100.0,
                        600.0,
                    ),
                    // Outside the page: was not visible on this page, so it is left out.
                    item("OFFSCREEN-SECRET", 40.0, 5000.0, 200.0),
                ],
                images: vec![],
            },
            WirePage {
                width: 800.0,
                height: 1035.0,
                jpeg_base64: jpeg_b64(),
                text: vec![
                    item("The engineer who sets the threshold", 40.0, 60.0, 420.0),
                    item("has made the decision ünïcode ✓.", 470.0, 60.0, 300.0),
                    item("Critics will object.", 40.0, 120.0, 220.0),
                ],
                images: vec![],
            },
        ],
        selection: selection.map(String::from),
        metadata: DetectedMeta {
            title: Some("Designing Responsibility".into()),
            authors: vec!["Lindqvist, Anna".into()],
            issued: Some("2024-03-07".into()),
            container_title: Some("Journal of Strategic Studies".into()),
            doi: Some("10.1080/01402390.2024.1234567".into()),
            found_in: vec!["citation".into()],
            ..Default::default()
        },
    }
}

fn snapshot(p: &CapturePayload) -> Vec<u8> {
    let pages = p.check().expect("checked");
    capture::snapshot_pdf(
        &pages,
        &SnapshotInfo {
            url: p.url.clone(),
            title: p.title.clone(),
            captured_at: p.captured_at,
        },
    )
    .expect("pdf")
}

#[test]
fn the_snapshot_round_trips_through_the_extractor_with_page_locators() {
    let pdf = snapshot(&payload("page", None));
    let (text, segs) = extractor::extract_with("application/pdf", &pdf, Some(&pdfium())).expect("extracted");
    let squash = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let page = |n: u32| {
        squash(
            &segs
                .iter()
                .filter(|s| s.locator.page == Some(n))
                .map(|s| s.text.clone())
                .collect::<Vec<_>>()
                .join(" "),
        )
    };
    assert!(page(1).contains("Designing Responsibility"), "{}", page(1));
    assert!(
        page(1).contains("Debates over autonomous systems inherited a vocabulary."),
        "{}",
        page(1)
    );
    assert!(
        page(2).contains("The engineer who sets the threshold has made the decision ünïcode ✓."),
        "every character comes back exactly: {}",
        page(2)
    );
    assert!(page(2).contains("Critics will object."));
    assert!(
        !text.contains("OFFSCREEN-SECRET"),
        "text that was not on the page is not part of the snapshot"
    );
    // Every locator slices back to its segment.
    for s in &segs {
        let slice: String = text
            .chars()
            .skip(s.locator.char_start as usize)
            .take((s.locator.char_end - s.locator.char_start) as usize)
            .collect();
        assert_eq!(slice, s.text);
    }
    // The original records where it came from.
    let raw = String::from_utf8_lossy(&pdf);
    assert!(raw.contains("/Producer (Folio Capture)"));
}

#[test]
fn pictures_the_student_saw_are_found_where_they_were_and_lines_get_their_boxes() {
    let mut p = payload("page", None);
    // A picture at (100, 300), 400 x 240 CSS px, on an 800 x 1035 page.
    p.pages[0].images.push(capture::WireImage {
        x: 100.0,
        y: 300.0,
        w: 400.0,
        h: 240.0,
        alt: Some("Bar chart".into()),
        jpeg_base64: jpeg_b64(),
    });
    let pages = p.check().expect("checked");
    let pdf = snapshot(&p);
    let x = extractor::extract_full("application/pdf", &pdf, Some(&pdfium())).expect("extracted");
    assert_eq!(x.pages, Some(2));
    let small: Vec<_> = x.figures.iter().filter(|f| f.w < 0.9).collect();
    assert_eq!(small.len(), 1, "{:?}", x.figures);
    let f = small[0];
    assert_eq!(f.page, 1);
    let near = |a: f32, b: f64| (f64::from(a) - b).abs() < 0.01;
    assert!(
        near(f.x, 100.0 / 800.0) && near(f.y, 300.0 / 1035.0) && near(f.w, 0.5) && near(f.h, 240.0 / 1035.0),
        "{f:?}"
    );

    // Every visible line is found in the extracted text and keeps its on-screen box.
    let segs: Vec<csm::TextSegment> = x
        .segments
        .iter()
        .enumerate()
        .map(|(i, s)| csm::TextSegment {
            seq: i as u32,
            text: s.text.clone(),
            locator: csm::TextLocator {
                line_start: s.locator.line_start,
                line_end: s.locator.line_end,
                char_start: s.locator.char_start,
                char_end: s.locator.char_end,
                page: s.locator.page,
            },
        })
        .collect();
    let words = capture::word_positions(&x.text, &segs, &pages);
    assert_eq!(words.len(), 2);
    let chars: Vec<char> = x.text.chars().collect();
    let on2 = &words[1];
    assert_eq!(on2.page, Some(2));
    let line = on2
        .words
        .iter()
        .find(|w| {
            chars[w.start as usize..w.end as usize].iter().collect::<String>() == "Critics will object."
        })
        .expect("line found");
    assert!(near(line.x, 40.0 / 800.0) && near(line.y, 120.0 / 1035.0) && near(line.w, 220.0 / 800.0));
    // A quote's region is the box of the lines it sits on.
    let at = research::quote_range(&chars, 0, chars.len(), "The engineer who sets").expect("found");
    let region = domain::ocrwords::bbox_of_range(&on2.words, at.0 as u32, at.1 as u32).expect("region");
    assert!(
        region[1] < 60.0 / 1035.0 && region[1] + region[3] > 80.0 / 1035.0,
        "{region:?}"
    );

    // A picture off the page, or one that is not a JPEG, is refused.
    let mut bad = payload("page", None);
    bad.pages[0].images.push(capture::WireImage {
        x: 700.0,
        y: 0.0,
        w: 400.0,
        h: 40.0,
        alt: None,
        jpeg_base64: jpeg_b64(),
    });
    assert!(bad.check().expect_err("refused").contains("not on the page"));
    bad.pages[0].images[0].x = 0.0;
    bad.pages[0].images[0].jpeg_base64 = "aGVsbG8=".into();
    assert!(bad.check().expect_err("refused").contains("JPEG"));
}

#[test]
fn a_quote_is_found_word_for_word_with_any_whitespace_between() {
    let chars: Vec<char> = "one two\n  three four two three".chars().collect();
    assert_eq!(
        research::quote_range(&chars, 0, chars.len(), "two three"),
        Some((4, 15))
    );
    assert_eq!(
        research::quote_range(&chars, 5, chars.len(), "two three"),
        Some((21, 30))
    );
    assert_eq!(research::quote_range(&chars, 0, chars.len(), "two  four"), None);
    assert_eq!(
        research::quote_range(&chars, 0, 10, "three four"),
        None,
        "stays inside the range"
    );
    assert_eq!(research::quote_range(&chars, 0, chars.len(), "   "), None);
}

#[test]
fn bad_captures_are_refused_with_a_reason() {
    let mut p = payload("page", None);
    p.url = "file:///etc/passwd".into();
    assert!(p.check().expect_err("refused").contains("web address"));
    let mut p = payload("page", None);
    p.pages[0].jpeg_base64 = "aGVsbG8=".into(); // "hello": not a JPEG
    assert!(p.check().expect_err("refused").contains("not a JPEG"));
    let mut p = payload("scrape", None);
    p.mode = "scrape".into();
    assert!(p.check().is_err());
    let mut p = payload("page", None);
    p.pages.clear();
    assert!(p.check().is_err());
}

// ---------------------------------------------------------------------------------------------
// Through the core: import, detected source, sealed record, proposed evidence, URL lookup.

fn pdf_extractor() -> Extractor {
    let lib = pdfium();
    Arc::new(move |path: &std::path::Path, media: &str| {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (text, segs) = extractor::extract_with(media, &bytes, Some(&lib))?;
        Ok(Extracted {
            text,
            segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
            ..Default::default()
        })
    })
}

fn user() -> Session {
    Session::new(Actor::user())
}
fn system() -> Session {
    Session::new(Actor::System)
}

#[test]
fn a_capture_becomes_a_sealed_source_with_detected_details_and_a_proposed_passage() {
    let dir = tempfile::tempdir().expect("tmp");
    let db = Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
    let mut policy = Policy::new();
    for g in [
        project::grant,
        assets::grant,
        tasks::grant,
        research::grant,
        capture::grant,
        domain::documents::grant,
    ] {
        g(&mut policy);
    }
    let mut core = Core::new(db, policy).with_data_root(dir.path());
    for r in [
        project::register,
        assets::register,
        tasks::register,
        research::register,
        capture::register,
        domain::documents::register,
    ] {
        r(&mut core);
    }
    let r = core
        .execute(
            &user(),
            &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
        )
        .expect("create");
    let pid: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
    let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
    open.target = Some(Target {
        record_id: pid.to_string(),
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
    for (k, j) in assets::jobs(pdf_extractor()) {
        sched.register(k, j);
    }

    let p = payload(
        "selection",
        Some("The engineer who sets the threshold has made the decision"),
    );
    let pdf = snapshot(&p);
    let file = dir.path().join("capture.pdf");
    std::fs::write(&file, &pdf).expect("write");
    core.execute(
        &user(),
        &CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [file.to_string_lossy()] })),
    )
    .expect("import");
    sched.poke();
    assert!(sched.wait_idle(Duration::from_secs(30)), "imported");
    fn conn(core: &Core) -> &rusqlite::Connection {
        core.project_db().expect("open").conn()
    }
    let asset = assets::list(conn(&core)).expect("list").remove(0);
    assert_eq!(
        asset.extraction,
        csm::ExtractionState::Extracted,
        "{:?}",
        asset.extraction_error
    );

    let run = |core: &mut Core, who: &Session, ty: &str, payload: Value, target: Option<(String, u64)>| {
        let mut c = CommandEnvelope::new(ty, Some(pid), payload);
        c.target = target.map(|(id, r)| Target {
            record_id: id,
            expected_revision: Some(csm::Revision(r)),
        });
        core.execute(who, &c).map(|o| o.result)
    };
    let src = run(
        &mut core,
        &user(),
        research::SOURCE_CREATE,
        json!({ "kind": "web_page", "asset_id": asset.id }),
        None,
    )
    .expect("source");
    let sid = src["id"].as_str().expect("id").to_string();
    let fields = capture::detected_fields(&p.metadata, &p.url, p.captured_at);
    let s = run(
        &mut core,
        &system(),
        research::SOURCE_DETECTED,
        json!({ "origin": "fetched", "fields": fields }),
        Some((sid.clone(), 1)),
    )
    .expect("detected");
    let s: csm::SourceView = serde_json::from_value(s).expect("view");
    assert_eq!(s.fields.retrieved.as_deref(), Some("2025-12-01"));
    assert_eq!(s.fields.doi.as_deref(), Some("10.1080/01402390.2024.1234567"));
    assert!(s
        .field_states
        .iter()
        .all(|f| f.origin == csm::FieldOrigin::Fetched && !f.verified));

    // The capture record must name the stored file's real fingerprint, and is sealed.
    let rec = json!({ "asset_id": asset.id, "source_id": sid, "url": p.url, "title": p.title, "mode": "selection",
        "captured_at": p.captured_at, "fingerprint": asset.sha256, "pages": 2 });
    let mut forged = rec.clone();
    forged["fingerprint"] = json!("0".repeat(64));
    assert!(run(&mut core, &system(), capture::RECORD, forged, None).is_err());
    assert_eq!(
        run(&mut core, &user(), capture::RECORD, rec.clone(), None)
            .expect_err("window")
            .code,
        ErrorCode::AuthDenied,
        "only Folio itself records a capture"
    );
    run(&mut core, &system(), capture::RECORD, rec, None).expect("recorded");
    assert!(
        conn(&core).execute("UPDATE captures SET url = 'x'", []).is_err(),
        "sealed"
    );
    assert!(conn(&core).execute("DELETE FROM captures", []).is_err(), "kept");

    // The selection is proposed, located in the snapshot, and waits for the student.
    let e = run(
        &mut core,
        &system(),
        research::EVIDENCE_PROPOSE,
        json!({ "asset_id": asset.id, "kind": "quote", "text": p.selection }),
        None,
    )
    .expect("proposed");
    let e: csm::EvidenceView = serde_json::from_value(e).expect("view");
    assert_eq!(
        (e.quote_check, e.state, e.author),
        (
            Some(csm::QuoteCheck::Found),
            csm::EvidenceState::Proposed,
            csm::EvidenceAuthor::Capture
        )
    );
    assert_eq!(e.locator.and_then(|l| l.page), Some(2));
    // The locator names the quoted words themselves, not their whole page.
    let l = e.locator.expect("located");
    let all = assets::text(conn(&core), asset.id).expect("t").expect("t").text;
    let quoted: String = all
        .chars()
        .skip(l.char_start as usize)
        .take((l.char_end - l.char_start) as usize)
        .collect();
    assert_eq!(
        quoted.split_whitespace().collect::<Vec<_>>().join(" "),
        "The engineer who sets the threshold has made the decision"
    );

    // Paste matching: the same page, written a little differently, finds the source.
    let found = capture::source_for_url(
        conn(&core),
        "HTTPS://journal.example.org/articles/designing-responsibility/",
    )
    .expect("q");
    assert_eq!(found.map(|f| f.to_string()), Some(sid.clone()));
    assert_eq!(
        capture::source_for_url(conn(&core), "https://elsewhere.example.org/").expect("q"),
        None
    );

    // Pasting into the paper: text whose clipboard names that page is recorded as pasted from
    // outside Folio, naming the matching source; another address names none; a source the window
    // names itself is not taken on its word.
    use domain::documents;
    let d = run(
        &mut core,
        &user(),
        documents::CREATE,
        json!({ "name": "Paper" }),
        None,
    )
    .expect("doc");
    let doc_id = d["summary"]["id"].as_str().expect("id").to_string();
    let (a, b) = (
        Id::<kinds::Segment>::new().to_string(),
        Id::<kinds::Segment>::new().to_string(),
    );
    let para = |id: &str, t: &str| json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": t }] });
    run(
        &mut core,
        &user(),
        documents::SAVE,
        json!({ "body": { "type": "doc", "content": [para(&a, "The engineer has made the decision."), para(&b, "Elsewhere.")] },
                "origins": [
                    { "segment_id": a, "origin": { "type": "pasted_external",
                        "url": "https://Journal.example.org/articles/designing-responsibility#s2" } },
                    { "segment_id": b, "origin": { "type": "pasted_external",
                        "url": "https://elsewhere.example.org/", "source_id": sid } },
                ] }),
        Some((doc_id.clone(), 1)),
    )
    .expect("saved");
    let origin = |seg: &str| {
        documents::segment_history(conn(&core), doc_id.parse().expect("id"), seg)
            .expect("history")
            .versions[0]
            .origins
            .clone()
    };
    assert_eq!(
        origin(&a),
        vec![csm::ChangeOrigin::PastedExternal {
            url: Some("https://Journal.example.org/articles/designing-responsibility#s2".into()),
            source_id: Some(sid.clone()),
        }]
    );
    assert_eq!(
        origin(&b),
        vec![csm::ChangeOrigin::PastedExternal {
            url: Some("https://elsewhere.example.org/".into()),
            source_id: None,
        }],
        "only Folio's match names a source"
    );
    drop(sched);
}

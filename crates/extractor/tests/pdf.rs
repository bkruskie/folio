//! PDF extraction through PDFium (ADR-0019): page locators that round-trip, honest refusals, and
//! damaged PDFs that never crash the parent. Needs the pinned PDFium: `python3 tools/fetch_pdfium.py`.

use std::path::PathBuf;

use extractor::{extract_with, parse_response, request_bytes_with, verify, Response};
use runtime::{run_limited, Limits, RunError};

fn pdfium() -> PathBuf {
    if let Some(p) = std::env::var_os("FOLIO_PDFIUM") {
        return PathBuf::from(p);
    }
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
        "PDFium missing at {}: run `python3 tools/fetch_pdfium.py`",
        p.display()
    );
    p
}

use extractor::sample_pdf as make_pdf;

fn slice(text: &str, a: u32, b: u32) -> String {
    text.chars().skip(a as usize).take((b - a) as usize).collect()
}

#[test]
fn pdf_text_comes_out_with_exact_locators_and_the_right_page() {
    let doc = make_pdf(&[
        &["River survey, page one.", "Samples were collected at dawn."],
        &[],
        &[
            "Page three mentions sediment cores.",
            "Second line on page three.",
        ],
    ]);
    let (text, segs) = extract_with("application/pdf", &doc, Some(&pdfium())).expect("extract");
    assert!(text.contains("Samples were collected at dawn."));
    verify(&text, &segs).expect("locators verified");
    for s in &segs {
        assert_eq!(slice(&text, s.locator.char_start, s.locator.char_end), s.text);
        assert!(!s.text.contains("\n\n"), "a segment never spans pages");
    }
    let page_of = |needle: &str| {
        segs.iter()
            .find(|s| s.text.contains(needle))
            .and_then(|s| s.locator.page)
    };
    assert_eq!(page_of("page one"), Some(1));
    assert_eq!(
        page_of("sediment cores"),
        Some(3),
        "the empty page 2 still counts"
    );
}

#[test]
fn a_pdf_without_a_text_layer_is_refused_honestly() {
    let blank = make_pdf(&[&[], &[]]);
    let e = extract_with("application/pdf", &blank, Some(&pdfium())).expect_err("no text");
    assert!(e.contains("no text layer"), "{e}");
}

#[test]
fn missing_pdf_support_is_reported_not_guessed() {
    let doc = make_pdf(&[&["hello"]]);
    let e = extract_with("application/pdf", &doc, None).expect_err("no library");
    assert!(e.contains("missing"));
    // (A wrong library path is tested across the process boundary below, where each run is fresh.)
}

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_folio-extractor"))
}

#[test]
fn a_wrong_library_path_is_reported() {
    let doc = make_pdf(&[&["hello"]]);
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes_with(
            "application/pdf",
            &doc,
            Some(std::path::Path::new("/nope/libpdfium.so")),
        ),
        &Limits::default(),
    )
    .expect("run");
    assert!(
        matches!(parse_response(&out).expect("parse"), Response::Refused { reason, .. } if reason.contains("could not be loaded"))
    );
}

#[test]
fn across_the_process_boundary() {
    let doc = make_pdf(&[&["Across the boundary."]]);
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes_with("application/pdf", &doc, Some(&pdfium())),
        &Limits::default(),
    )
    .expect("run");
    match parse_response(&out).expect("parse") {
        Response::Extracted { text, segments, .. } => {
            assert!(text.contains("Across the boundary."));
            assert_eq!(segments[0].locator.page, Some(1));
        }
        r => panic!("{r:?}"),
    }
}

#[test]
fn damaged_pdfs_never_crash_the_parent() {
    let good = make_pdf(&[
        &["Damage test page one.", "More text here."],
        &["Page two has words too."],
    ]);
    let lib = pdfium();
    let limits = Limits {
        wall_time: std::time::Duration::from_secs(20),
        ..Limits::default()
    };
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let (mut extracted, mut refused, mut stopped) = (0, 0, 0);
    for case in 0..150 {
        let mut bytes = good.clone();
        match case % 3 {
            0 => {
                // flip random bytes
                for _ in 0..(1 + next() % 40) {
                    let i = (next() as usize) % bytes.len();
                    bytes[i] ^= (next() & 0xff) as u8;
                }
            }
            1 => bytes.truncate(1 + (next() as usize) % bytes.len()), // truncate
            _ => {
                // overwrite a random run with garbage
                let start = (next() as usize) % bytes.len();
                let len = (next() as usize % 200).min(bytes.len() - start);
                for b in &mut bytes[start..start + len] {
                    *b = (next() & 0xff) as u8;
                }
            }
        }
        match run_limited(
            &exe(),
            &[],
            &request_bytes_with("application/pdf", &bytes, Some(&lib)),
            &limits,
        ) {
            Ok(out) => match parse_response(&out) {
                Ok(Response::Extracted { text, segments, .. }) => {
                    verify(&text, &segments).expect("whatever is accepted has exact locators");
                    extracted += 1;
                }
                Ok(
                    Response::Refused { .. }
                    | Response::Rendered { .. }
                    | Response::Detected { .. }
                    | Response::Picture { .. },
                ) => refused += 1,
                Err(_) => stopped += 1,
            },
            // A crash or limit inside the child is contained and reported.
            Err(RunError::Failed { .. } | RunError::TimedOut(_) | RunError::OutputTooLarge(_)) => {
                stopped += 1
            }
            Err(e) => panic!("unexpected: {e}"),
        }
    }
    eprintln!("damaged PDFs: {extracted} extracted, {refused} refused, {stopped} stopped");
    assert_eq!(extracted + refused + stopped, 150);
}

/// A PDF's document properties (title, author) are read as the file states them; a PDF without
/// them has none (nothing is made up from its text).
#[test]
fn pdf_document_properties_are_read_as_written() {
    let base = make_pdf(&[&["Designing Responsibility", "A. Lindqvist (illustrative sample)"]]);
    let x = extractor::extract_full("application/pdf", &base, Some(&pdfium())).expect("extract");
    assert_eq!(x.doc_meta, None, "no properties, none invented");
    // An incremental update adds an /Info dictionary, as word processors write it.
    let s = String::from_utf8_lossy(&base).to_string();
    let size: usize = s
        .split("/Size ")
        .nth(1)
        .and_then(|r| r.split_whitespace().next())
        .and_then(|n| n.parse().ok())
        .expect("size");
    let prev: usize = s
        .rsplit("startxref\n")
        .next()
        .and_then(|r| r.lines().next())
        .and_then(|n| n.trim().parse().ok())
        .expect("startxref");
    let mut pdf = base.clone();
    let at = pdf.len();
    pdf.extend_from_slice(
        format!("{size} 0 obj\n<< /Title (Designing Responsibility) /Author (A. Lindqvist) >>\nendobj\n")
            .as_bytes(),
    );
    let xref = pdf.len();
    pdf.extend_from_slice(
        format!(
            "xref\n{size} 1\n{at:010} 00000 n \ntrailer\n<< /Size {} /Root 1 0 R /Info {size} 0 R /Prev {prev} >>\nstartxref\n{xref}\n%%EOF\n",
            size + 1
        )
        .as_bytes(),
    );
    let x = extractor::extract_full("application/pdf", &pdf, Some(&pdfium())).expect("extract");
    assert_eq!(
        x.doc_meta,
        Some(extractor::DocMeta {
            title: Some("Designing Responsibility".into()),
            author: Some("A. Lindqvist".into()),
        })
    );
    // And it crosses the child's protocol.
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes_with("application/pdf", &pdf, Some(&pdfium())),
        &Limits::default(),
    )
    .expect("run");
    let r = parse_response(&out).expect("answer");
    match r {
        Response::Extracted { doc_meta, .. } => {
            assert_eq!(doc_meta.and_then(|m| m.author).as_deref(), Some("A. Lindqvist"))
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_locked_pdf_is_named_as_locked_and_a_damaged_one_as_damaged() {
    // A PDF that needs a password to open (made with pypdf, user password "student").
    let locked = include_bytes!("fixtures/locked.pdf");
    let e = extract_with("application/pdf", locked, Some(&pdfium())).expect_err("locked");
    assert!(e.contains("locked with a password"), "{e}");
    let good = make_pdf(&[&["A whole page."]]);
    let e = extract_with("application/pdf", &good[..good.len() / 3], Some(&pdfium())).expect_err("damaged");
    assert!(e.contains("damaged or incomplete"), "{e}");
}

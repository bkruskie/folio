//! Acceptance tests for T3.5: locators round-trip to exact text; hostile input never crashes.

use std::path::PathBuf;

use extractor::{extract, parse_response, request_bytes, verify, Response, MAX_SEGMENT_CHARS};
use runtime::{run_limited, Limits};

fn slice(text: &str, a: u32, b: u32) -> String {
    text.chars().skip(a as usize).take((b - a) as usize).collect()
}

#[test]
fn every_locator_slices_back_to_its_segment_and_names_the_right_lines() {
    let doc = "\u{feff}# Heading\r\nIntro line one\r\nline two with émoji 🧭\r\n\r\n\r\n- item\n- item 2\n\n## Next\nLast paragraph";
    let (text, segs) = extract("text/markdown", doc.as_bytes()).expect("extract");
    assert!(!text.starts_with('\u{feff}') && !text.contains('\r'));
    let got: Vec<(&str, u32, u32)> = segs
        .iter()
        .map(|s| (s.text.as_str(), s.locator.line_start, s.locator.line_end))
        .collect();
    assert_eq!(
        got,
        vec![
            ("# Heading", 1, 1),
            ("Intro line one\nline two with émoji 🧭", 2, 3),
            ("- item\n- item 2", 6, 7),
            ("## Next", 9, 9),
            ("Last paragraph", 10, 10),
        ]
    );
    for s in &segs {
        assert_eq!(slice(&text, s.locator.char_start, s.locator.char_end), s.text);
    }
    verify(&text, &segs).expect("verified");
}

#[test]
fn long_paragraphs_and_huge_lines_are_split_without_losing_a_character() {
    let long_para = (0..400)
        .map(|i| format!("line {i} of a long paragraph"))
        .collect::<Vec<_>>()
        .join("\n");
    let huge_line = "z".repeat(MAX_SEGMENT_CHARS * 3 + 17);
    let doc = format!("{long_para}\n\n{huge_line}\n");
    let (text, segs) = extract("text/plain", doc.as_bytes()).expect("extract");
    assert!(segs.iter().all(|s| s.text.chars().count() <= MAX_SEGMENT_CHARS));
    verify(&text, &segs).expect("verified");
    // Together the segments cover every non-blank character exactly once, in order.
    let covered: String = segs.iter().map(|s| s.text.replace('\n', "")).collect();
    assert_eq!(covered, doc.replace('\n', ""));
}

#[test]
fn a_lying_extractor_is_caught_before_anything_is_stored() {
    let (text, mut segs) = extract("text/plain", b"alpha\n\nbeta").expect("extract");
    segs[1].locator.char_start -= 1;
    assert!(verify(&text, &segs).is_err());
    segs[1].locator.char_start = 0;
    segs[1].locator.char_end = 9_999;
    assert!(verify(&text, &segs).is_err());
}

#[test]
fn random_bytes_never_panic_the_extractor() {
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for _ in 0..3000 {
        let len = (next() % 600) as usize;
        let bytes: Vec<u8> = (0..len).map(|_| (next() & 0xff) as u8).collect();
        for media in ["text/plain", "text/markdown", "image/png"] {
            if let Ok((text, segs)) = extract(media, &bytes) {
                verify(&text, &segs).expect("any accepted input yields exact locators");
            }
        }
    }
}

fn exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_folio-extractor"))
}

#[test]
fn across_the_process_boundary_with_limits() {
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes("text/plain", b"one\n\ntwo"),
        &Limits::default(),
    )
    .expect("run");
    match parse_response(&out).expect("parse") {
        Response::Extracted { text, segments, .. } => {
            assert_eq!(text, "one\n\ntwo");
            assert_eq!(segments.len(), 2);
        }
        r => panic!("{r:?}"),
    }
    // A PDF without the PDFium library is refused politely, not crashed.
    let out = run_limited(
        &exe(),
        &[],
        &request_bytes("application/pdf", b"%PDF-1.7"),
        &Limits::default(),
    )
    .expect("run");
    assert!(
        matches!(parse_response(&out).expect("parse"), Response::Refused { reason, .. } if reason.contains("PDF support files are missing"))
    );
    // Garbage instead of a request: the child exits non-zero; the parent gets an error, not a panic.
    let r = run_limited(
        &exe(),
        &[],
        b"\xff\xfe garbage with no newline",
        &Limits::default(),
    );
    assert!(matches!(r, Err(runtime::RunError::Failed { code: Some(2), .. })));
    // A forged answer is rejected by the parser.
    assert!(
        parse_response(b"{\"status\":\"extracted\",\"version\":99,\"text\":\"\",\"segments\":[]}").is_err()
    );
    assert!(parse_response(b"not json").is_err());
}

#[test]
fn json_is_checked_and_kept_exactly_as_written() {
    let src = "{\n  \"title\": \"Designing Responsibility\",\n  \"year\": 2024\n}\n";
    let (text, segs) = extractor::extract("application/json", src.as_bytes()).expect("valid json");
    assert_eq!(text, src, "the original text is kept, not re-formatted");
    for s in &segs {
        assert_eq!(slice(&text, s.locator.char_start, s.locator.char_end), s.text);
    }
    let err = extractor::extract("application/json", b"{\"title\": }").expect_err("invalid json");
    assert!(err.contains("not valid JSON"), "{err}");
}

//! Golden tests: DOCX unzipped and its XML checked; PDF read back with PDFium for words and
//! pages; HTML, Markdown and text checked for the same content.

use std::path::PathBuf;

use csm::{Author, SourceFields, SourceKind};
use serde_json::{json, Value};

use super::*;
use crate::zip::{crc32, read_stored};

fn source() -> Source {
    Source {
        key: "s1".into(),
        kind: SourceKind::JournalArticle,
        fields: SourceFields {
            title: Some("Designing responsibility".into()),
            authors: vec![Author {
                family: "Lindqvist".into(),
                given: Some("Anna".into()),
            }],
            issued: Some("2024".into()),
            container_title: Some("Journal of Strategic Studies".into()),
            volume: Some("47".into()),
            issue: Some("2".into()),
            pages: Some("112-138".into()),
            doi: Some("10.1080/01402390.2024.1234567".into()),
            ..Default::default()
        },
    }
}

fn book() -> Source {
    Source {
        key: "s2".into(),
        kind: SourceKind::Book,
        fields: SourceFields {
            title: Some("Machines and blame".into()),
            authors: vec![Author {
                family: "Abbott".into(),
                given: Some("Bea".into()),
            }],
            issued: Some("2019".into()),
            publisher: Some("Harbor Press".into()),
            ..Default::default()
        },
    }
}

fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}
fn cite(ids: &[&str], loc: Option<&str>) -> Value {
    json!({ "type": "citation", "attrs": { "citationId": "c", "claimId": null, "evidenceIds": [], "sourceIds": ids, "locator": loc } })
}

/// A 2×2 RGB PNG, written with a stored (uncompressed) zlib stream.
fn png() -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, ty: &[u8], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut c = ty.to_vec();
        c.extend_from_slice(data);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }
    let raw: Vec<u8> = vec![0, 200, 30, 30, 30, 30, 200, 0, 30, 200, 30, 240, 230, 210];
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    let mut z = vec![0x78, 0x01, 0x01];
    z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
    z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
    z.extend_from_slice(&raw);
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&2u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

fn body() -> Value {
    let long =
        "Responsibility for automated responses is fixed when thresholds are set, long before any incident. "
            .repeat(12);
    json!({ "type": "doc", "content": [
        { "type": "heading", "attrs": { "level": 1, "segmentId": "h" }, "content": [text("Introduction")] },
        { "type": "paragraph", "attrs": { "segmentId": "p1" }, "content": [
            text("Design decides blame "), cite(&["s1"], Some("115")), text(". "),
            text("Earlier work agreed "), cite(&["s2", "s1"], None), text("."),
            { "type": "footnote", "attrs": { "id": "f1", "text": "Interview notes are kept by the author." } }
        ]},
        { "type": "paragraph", "attrs": { "segmentId": "p2" }, "content": [text(&long)] },
        { "type": "heading", "attrs": { "level": 2, "segmentId": "h2" }, "content": [text("Evidence")] },
        { "type": "bulletList", "content": [
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [text("first point")] }] },
            { "type": "listItem", "content": [{ "type": "paragraph", "content": [
                { "type": "text", "text": "second point", "marks": [{ "type": "italic" }] }] }] }
        ]},
        { "type": "blockquote", "content": [{ "type": "paragraph", "content": [text("A quoted passage.")] }] },
        { "type": "table", "content": [
            { "type": "tableRow", "content": [
                { "type": "tableHeader", "content": [{ "type": "paragraph", "content": [text("Year")] }] },
                { "type": "tableHeader", "content": [{ "type": "paragraph", "content": [text("Incidents")] }] }]},
            { "type": "tableRow", "content": [
                { "type": "tableCell", "content": [{ "type": "paragraph", "content": [text("2023")] }] },
                { "type": "tableCell", "content": [{ "type": "paragraph", "content": [text("14")] }] }]}
        ]},
        { "type": "image", "attrs": { "assetId": "img1", "alt": "Incident chart" } },
        { "type": "caption", "content": [text("Figure 1. Incidents by year.")] }
    ]})
}

fn settings(style: &str) -> Settings {
    Settings::from_json(&json!({
        "style": style, "title": "Who Decides? Responsibility in Automated Defence",
        "author": "Mara Jensen", "course": "POLS 210: Security Studies", "instructor": "Dr. Okafor",
        "date": "December 1, 2026"
    }))
}

fn assets() -> Assets {
    let mut a = Assets::new();
    a.insert(
        "img1".into(),
        Asset {
            media_type: "image/png".into(),
            bytes: png(),
        },
    );
    a
}

fn out(fmt: Format, style: &str) -> Vec<u8> {
    render(&body(), &settings(style), &[source(), book()], &assets(), fmt).expect("render")
}

fn pdfium() -> PathBuf {
    if let Some(p) = std::env::var_os("FOLIO_PDFIUM") {
        return PathBuf::from(p);
    }
    let name = if cfg!(windows) {
        "pdfium.dll"
    } else {
        "libpdfium.so"
    };
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/resources/pdfium")
        .join(name)
}

#[test]
fn model_has_apa_title_page_text_and_references_on_their_own_page() {
    let d = layout(&body(), &settings("apa7"), &[source(), book()]).expect("layout");
    assert!(d.title_page);
    let texts: Vec<String> = d
        .blocks
        .iter()
        .filter_map(|b| if let Block::P(p) = b { Some(p.text()) } else { None })
        .collect();
    assert!(texts.contains(&"Mara Jensen".to_string()));
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Design decides blame (Lindqvist, 2024, p. 115).")),
        "{texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Earlier work agreed (Abbott, 2019; Lindqvist, 2024).")),
        "{texts:?}"
    );
    let refs: Vec<&String> = texts.iter().skip_while(|t| *t != "References").skip(1).collect();
    assert_eq!(refs.len(), 2);
    assert!(refs[0].starts_with("Abbott, B. (2019)."), "alphabetical");
    assert!(refs[1].starts_with("Lindqvist, A. (2024)."));
    // A page break comes right before the reference heading.
    let i = d
        .blocks
        .iter()
        .position(|b| matches!(b, Block::P(p) if p.kind == PKind::RefHeading))
        .expect("heading");
    assert_eq!(d.blocks[i - 1], Block::PageBreak);
    assert_eq!(d.notes.len(), 1);
}

#[test]
fn docx_unzips_to_valid_parts_with_apa_layout() {
    let bytes = out(Format::Docx, "apa7");
    let parts = read_stored(&bytes).expect("a valid zip with matching checksums");
    let get = |n: &str| {
        String::from_utf8(
            parts
                .iter()
                .find(|(k, _)| k == n)
                .unwrap_or_else(|| panic!("{n} missing"))
                .1
                .clone(),
        )
        .expect("utf8")
    };
    for n in [
        "[Content_Types].xml",
        "_rels/.rels",
        "word/document.xml",
        "word/styles.xml",
        "word/footnotes.xml",
        "word/header1.xml",
    ] {
        assert!(parts.iter().any(|(k, _)| k == n), "{n}");
    }
    assert!(
        parts
            .iter()
            .any(|(k, b)| k == "word/media/image1.png" && *b == png()),
        "the image bytes, unchanged"
    );
    let doc = get("word/document.xml");
    assert!(
        doc.contains("w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\""),
        "one-inch margins"
    );
    assert!(doc.contains("<w:pageBreakBefore/>"));
    assert!(doc.contains("Who Decides? Responsibility in Automated Defence"));
    assert!(doc.contains("(Lindqvist, 2024, p. 115)"));
    assert!(doc.contains("<w:pStyle w:val=\"Bibliography\"/>"));
    assert!(
        doc.contains("<w:i/></w:rPr><w:t xml:space=\"preserve\">Journal of Strategic Studies, 47</w:t>"),
        "italic journal and volume"
    );
    assert!(doc.contains("<w:footnoteReference w:id=\"1\"/>"));
    assert!(doc.contains("<w:pStyle w:val=\"Heading1\"/>"));
    assert!(doc.contains("<w:tbl>") && doc.contains("<w:tblHeader/>"));
    assert!(doc.contains("r:embed=\"rIdImg1\"") && doc.contains("descr=\"Incident chart\""));
    let styles = get("word/styles.xml");
    assert!(styles.contains("w:line=\"480\""), "double spacing");
    assert!(
        styles.contains("w:ind w:left=\"720\" w:hanging=\"720\""),
        "hanging indent"
    );
    assert!(styles.contains("Times New Roman") && styles.contains("<w:sz w:val=\"24\"/>"));
    assert!(get("word/footnotes.xml").contains("Interview notes are kept by the author."));
    assert!(get("word/header1.xml").contains(" PAGE "));
    assert!(get("word/_rels/document.xml.rels").contains("media/image1.png"));
    // Well-formed enough for a strict reader: every part parses as balanced XML.
    for (name, b) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_balanced(name, &String::from_utf8(b.clone()).expect("utf8"));
        }
    }
    // Reproducible: the same input gives the same bytes.
    assert_eq!(bytes, out(Format::Docx, "apa7"));
}

/// Tags open and close in order (a light well-formedness check without an XML crate).
fn assert_balanced(name: &str, xml: &str) {
    let mut stack: Vec<String> = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = rest.find('>').unwrap_or_else(|| panic!("{name}: unclosed tag"));
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with('?') || tag.starts_with('!') || tag.ends_with('/') {
            continue;
        }
        if let Some(close) = tag.strip_prefix('/') {
            let open = stack.pop().unwrap_or_else(|| panic!("{name}: stray </{close}>"));
            assert_eq!(open, close, "{name}");
        } else {
            stack.push(tag.split_whitespace().next().unwrap_or("").to_string());
        }
    }
    assert!(stack.is_empty(), "{name}: unclosed {stack:?}");
}

#[test]
fn pdf_reads_back_with_pdfium_words_and_page_numbers() {
    let lib = pdfium();
    assert!(lib.is_file(), "PDFium missing at {}", lib.display());
    let bytes = out(Format::Pdf, "apa7");
    assert!(bytes.starts_with(b"%PDF-1.4"));
    // FOLIO_EXPORT_SAMPLES=<dir> keeps the files for a look by eye.
    if let Some(dir) = std::env::var_os("FOLIO_EXPORT_SAMPLES") {
        let dir = PathBuf::from(dir);
        for f in [
            Format::Pdf,
            Format::Docx,
            Format::Html,
            Format::Markdown,
            Format::Text,
        ] {
            std::fs::write(dir.join(format!("sample.{}", f.extension())), out(f, "apa7"))
                .expect("write sample");
        }
    }
    let (text, segments) =
        extractor::extract_with("application/pdf", &bytes, Some(&lib)).expect("PDFium reads it");
    for words in [
        "Who Decides? Responsibility in Automated Defence",
        "Mara Jensen",
        "POLS 210: Security Studies",
        "(Lindqvist, 2024, p. 115)",
        "References",
        "Abbott, B. (2019). Machines and blame. Harbor Press.",
        "Interview notes are kept by the author.",
        "Incidents",
    ] {
        assert!(text.contains(words), "missing {words:?} in:\n{text}");
    }
    assert!(text.contains("\u{2013}138"), "en dash survives WinAnsi: {text}");
    let page_of = |w: &str| {
        segments
            .iter()
            .find(|s| s.text.contains(w))
            .and_then(|s| s.locator.page)
            .unwrap_or_else(|| panic!("{w}"))
    };
    let pages = segments
        .iter()
        .filter_map(|s| s.locator.page)
        .max()
        .expect("pages");
    assert_eq!(page_of("Mara Jensen"), 1, "title page");
    assert_eq!(page_of("Introduction"), 2, "text starts on page 2");
    assert!(
        page_of("References") > page_of("Incidents"),
        "references after the text"
    );
    assert!(page_of("Interview notes") >= page_of("References"));
    // Every page carries its number, first on the page (the header).
    for p in 1..=pages {
        assert!(
            segments.iter().any(|s| s.locator.page == Some(p)
                && s.text.lines().next().map(str::trim) == Some(p.to_string().as_str())),
            "page number {p} missing"
        );
    }
}

#[test]
fn pdf_places_png_images_and_labels_what_it_cannot() {
    let bytes = out(Format::Pdf, "apa7");
    let s = String::from_utf8_lossy(&bytes);
    assert!(
        s.contains("/Subtype /Image") && s.contains("/Predictor 15"),
        "PNG embedded as Flate with predictors"
    );
    let mut a = Assets::new();
    a.insert(
        "img1".into(),
        Asset {
            media_type: "image/webp".into(),
            bytes: vec![1, 2, 3],
        },
    );
    let bytes = render(&body(), &settings("apa7"), &[source()], &a, Format::Pdf).expect("render");
    let (text, _) = extractor::extract_with("application/pdf", &bytes, Some(&pdfium())).expect("read");
    assert!(text.contains("[Image: Incident chart"), "{text}");
}

#[test]
fn html_markdown_and_text_carry_the_same_paper() {
    let html = String::from_utf8(out(Format::Html, "apa7")).expect("utf8");
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(
        html.contains("<p class=\"ref\">Abbott, B. (2019). <em>Machines and blame</em>. Harbor Press.</p>"),
        "{html}"
    );
    assert!(html.contains("data:image/png;base64,"));
    assert!(html.contains("<th>Year</th>"));
    assert!(html.contains("<sup><a href=\"#note-1\""));
    assert!(html.contains("line-height:2"));

    let md = String::from_utf8(out(Format::Markdown, "apa7")).expect("utf8");
    assert!(
        md.starts_with("# Who Decides? Responsibility in Automated Defence"),
        "{md}"
    );
    assert!(md.contains("## Introduction"));
    assert!(
        md.contains("- first point\n\n- *second point*") || md.contains("- *second point*"),
        "{md}"
    );
    assert!(md.contains("> A quoted passage."));
    assert!(md.contains("| Year | Incidents |\n| --- | --- |\n| 2023 | 14 |"));
    assert!(md.contains("Abbott, B. (2019). *Machines and blame*. Harbor Press."));
    assert!(md.contains("[^1]: Interview notes"));

    let txt = String::from_utf8(out(Format::Text, "apa7")).expect("utf8");
    assert!(txt.contains("Design decides blame (Lindqvist, 2024, p. 115)."));
    assert!(txt.contains("[Image: Incident chart]"));
    assert!(txt.contains("1. Interview notes are kept by the author."));
}

#[test]
fn other_styles_change_front_matter_citations_and_list_name() {
    let mla = String::from_utf8(out(Format::Text, "mla9")).expect("utf8");
    assert!(
        mla.starts_with("Mara Jensen\n\nPOLS 210"),
        "MLA heading block: {mla}"
    );
    assert!(mla.contains("(Lindqvist 115)") && mla.contains("Works Cited"));
    let d = layout(&body(), &settings("mla9"), &[source()]).expect("layout");
    assert_eq!(
        d.header.as_deref(),
        Some("Jensen"),
        "MLA header: surname and page"
    );

    let ieee = String::from_utf8(out(Format::Text, "ieee")).expect("utf8");
    assert!(
        ieee.contains("Design decides blame [1, p. 115]") && ieee.contains("[2], [1]"),
        "{ieee}"
    );
    assert!(
        ieee.contains("[1] A. Lindqvist,"),
        "numbered by first citation: {ieee}"
    );

    let chi = layout(&body(), &settings("chicago17_notes"), &[source(), book()]).expect("layout");
    let notes: Vec<String> = chi
        .notes
        .iter()
        .map(|n| n.iter().map(|r| r.text.as_str()).collect())
        .collect();
    assert_eq!(notes[0], "Anna Lindqvist, \u{201C}Designing responsibility,\u{201D} Journal of Strategic Studies 47, no. 2 (2024): 115, https://doi.org/10.1080/01402390.2024.1234567.");
    assert!(notes[1].starts_with("Bea Abbott, Machines and blame (Harbor Press, 2019); Lindqvist, \u{201C}Designing responsibility.\u{201D}"), "{}", notes[1]);
    let txt = String::from_utf8(out(Format::Text, "chicago17_notes")).expect("utf8");
    assert!(txt.contains("Bibliography"));
}

#[test]
fn a_citation_of_an_unknown_source_is_shown_never_filled_in() {
    let b = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [text("Claim "), cite(&["nope"], None)] }] });
    let t = String::from_utf8(
        render(&b, &settings("apa7"), &[source()], &Assets::new(), Format::Text).expect("r"),
    )
    .expect("utf8");
    assert!(t.contains("Claim (missing source)"), "{t}");
    assert!(!t.contains("References"), "nothing cited, no list");
    assert_eq!(
        render(
            &json!({"type": "paragraph"}),
            &Settings::default(),
            &[],
            &Assets::new(),
            Format::Text
        ),
        Err(ExportError::NotADocument)
    );
}

#[test]
fn citation_report_lists_steps_findings_and_references() {
    use csm::{
        CheckFinding, CheckStep, CitationCheck, CitationStyle, CitationUnit, FindingSeverity, ReferenceEntry,
        StepStatus, TextRun,
    };
    let steps = |s: StepStatus| -> Vec<CheckStep> {
        (1..=6)
            .map(|n| CheckStep {
                step: n,
                name: format!("Step {n}"),
                status: s,
                yours: n == 5,
                detail: "d".into(),
            })
            .collect()
    };
    let check = CitationCheck {
        style: CitationStyle::Apa7,
        units: vec![CitationUnit {
            claim_id: None,
            claim_text: Some("Design decides blame.".into()),
            evidence_id: None,
            evidence_text: None,
            source_id: None,
            in_text: Some("(Lindqvist, 2024, p. 3)".into()),
            origin: "claim".into(),
            steps: steps(StepStatus::Done),
            relevance: None,
            relevance_suggested: None,
        }],
        findings: vec![CheckFinding {
            kind: "missing_page".into(),
            severity: FindingSeverity::Problem,
            message: "A quotation has no page.".into(),
            fix: "Add the page.".into(),
            record_id: None,
        }],
        fully_checked: 1,
        waiting_for_you: 0,
    };
    let refs = vec![ReferenceEntry {
        source_id: csm::Id::new(),
        number: None,
        runs: vec![
            TextRun {
                text: "Lindqvist, A. (2024). ".into(),
                italic: false,
            },
            TextRun {
                text: "Book".into(),
                italic: true,
            },
        ],
        text: "Lindqvist, A. (2024). Book".into(),
        in_text: "(Lindqvist, 2024)".into(),
        missing: vec!["publisher".into()],
        listed: true,
    }];
    let md = citation_report("Essay", &check, &refs, ReportFormat::Markdown);
    assert!(md.contains("# Citation check: Essay"));
    assert!(md.contains("1 citations checked in APA 7. 1 with all six steps done"));
    assert!(md.contains("**Problem:** A quotation has no page. *Fix:* Add the page."));
    assert!(md.contains("| Design decides blame. | (Lindqvist, 2024, p. 3) | \u{2713} | \u{2713} |"));
    assert!(md.contains("Lindqvist, A. (2024). *Book* *(missing: publisher)*"));
    let html = citation_report("Essay", &check, &refs, ReportFormat::Html);
    assert!(html.contains("<em>Book</em>") && html.contains("class=\"problem\""));
}

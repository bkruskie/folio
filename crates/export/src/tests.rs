//! Golden tests: DOCX unzipped and its XML checked; PDF read back with PDFium for words,
//! pages, positions, link annotations and pixels; HTML, Markdown and text checked for the same
//! content.

use std::path::PathBuf;

use pdfium_render::prelude::*;

use csm::{Author, SourceFields, SourceKind};
use serde_json::{json, Value};

use super::*;
use crate::zip::read_stored;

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

/// A 2×2 RGB picture, as the extractor child hands it over (RGBA samples).
fn pic() -> Picture {
    Picture::new(
        2,
        2,
        vec![
            200, 30, 30, 255, 30, 30, 200, 255, 30, 200, 30, 255, 240, 230, 210, 255,
        ],
    )
    .expect("picture")
}

/// The PNG the export writes for [`pic`].
fn png() -> Vec<u8> {
    pic().to_png()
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
    a.insert("img1".into(), Asset::Picture(pic()));
    a
}

fn out(fmt: Format, style: &str) -> Vec<u8> {
    render(&body(), &settings(style), &[source(), book()], &assets(), fmt).expect("render")
}

pub(crate) fn pdfium() -> PathBuf {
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
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/resources/pdfium")
        .join(name)
}

#[test]
fn a_figure_label_and_title_stay_with_the_picture() {
    // APA puts the label and title above the picture: both keep with what follows, so a page
    // break never separates them from the figure. A caption below (the note) is left free.
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "content": [text("Text before.")] },
        { "type": "caption", "content": [text("Figure 1")] },
        { "type": "caption", "content": [text("Days to Attribute an Incident")] },
        { "type": "image", "attrs": { "assetId": "img1", "alt": "Chart" } },
        { "type": "caption", "content": [text("Note. From the survey.")] },
        { "type": "paragraph", "content": [text("Text after.")] }
    ]});
    let d = layout(&body, &settings("apa7"), &[]).expect("layout");
    let keep: Vec<(String, Option<bool>)> = d
        .blocks
        .iter()
        .filter_map(|b| {
            if let Block::P(p) = b {
                (p.kind == PKind::Caption).then(|| (p.text(), p.fmt.keep_next))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        keep,
        vec![
            ("Figure 1".to_string(), Some(true)),
            ("Days to Attribute an Incident".to_string(), Some(true)),
            ("Note. From the survey.".to_string(), None),
        ]
    );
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
pub(crate) fn assert_balanced(name: &str, xml: &str) {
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

/// PDFium, bound once for the test process (pdfium-render allows one binding per process).
pub(crate) fn pdfium_lib() -> std::sync::MutexGuard<'static, Pdfium> {
    static P: std::sync::OnceLock<std::sync::Mutex<Pdfium>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let lib = pdfium();
        assert!(lib.is_file(), "PDFium missing at {}", lib.display());
        std::sync::Mutex::new(Pdfium::new(Pdfium::bind_to_library(&lib).expect("PDFium binds")))
    })
    .lock()
    .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A rectangle in PDF points: left, bottom, right, top.
pub(crate) type Rect = (f32, f32, f32, f32);

fn rect(r: &PdfRect) -> Rect {
    (r.left().value, r.bottom().value, r.right().value, r.top().value)
}

/// One page as PDFium reads it.
#[derive(Debug, Default)]
pub(crate) struct ReadPage {
    pub(crate) text: String,
    /// Text segments (runs of characters on one line) with their bounds.
    pub(crate) segments: Vec<(String, Rect)>,
    /// Link annotations: address and rectangle.
    pub(crate) links: Vec<(String, Rect)>,
    /// Image objects' bounds.
    pub(crate) images: Vec<Rect>,
}

pub(crate) fn read_pdf(bytes: &[u8]) -> Vec<ReadPage> {
    let p = pdfium_lib();
    let doc = p.load_pdf_from_byte_slice(bytes, None).expect("PDFium opens it");
    let mut out = Vec::new();
    for page in doc.pages().iter() {
        let t = page.text().expect("text");
        let mut r = ReadPage {
            text: t.all(),
            ..Default::default()
        };
        for s in t.segments().iter() {
            r.segments.push((s.text(), rect(&s.bounds())));
        }
        for l in page.links().iter() {
            let uri = match l.action() {
                Some(PdfAction::Uri(u)) => u.uri().expect("uri"),
                _ => continue,
            };
            r.links.push((uri, rect(&l.rect().expect("rect"))));
        }
        for o in page.objects().iter() {
            if o.as_image_object().is_some() {
                let q = o.bounds().expect("bounds");
                r.images
                    .push((q.left().value, q.bottom().value, q.right().value, q.top().value));
            }
        }
        out.push(r);
    }
    out
}

/// A page drawn at 1 pixel per point, white behind, as RGB rows.
fn render_page(bytes: &[u8], page: i32) -> (u32, u32, Vec<u8>) {
    let p = pdfium_lib();
    let doc = p.load_pdf_from_byte_slice(bytes, None).expect("open");
    let pg = doc.pages().get(page).expect("page");
    let cfg = PdfRenderConfig::new().set_target_width(612);
    let img = pg
        .render_with_config(&cfg)
        .expect("render")
        .as_image()
        .expect("image")
        .to_rgb8();
    (img.width(), img.height(), img.into_raw())
}

/// The 1-based page and the bounds of the first segment containing `w`.
pub(crate) fn find(pages: &[ReadPage], w: &str) -> (usize, Rect) {
    for (i, p) in pages.iter().enumerate() {
        if let Some((_, r)) = p.segments.iter().find(|(t, _)| t.contains(w)) {
            return (i + 1, *r);
        }
    }
    panic!(
        "{w:?} not found in {:?}",
        pages.iter().map(|p| &p.text).collect::<Vec<_>>()
    );
}

pub(crate) fn all_text(pages: &[ReadPage]) -> String {
    pages
        .iter()
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn pdf_reads_back_with_pdfium_words_and_page_numbers() {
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
        for style in ["apa7", "mla9", "chicago17_notes", "ieee"] {
            for f in [Format::Pdf, Format::Docx] {
                let b = render(
                    &rich_body(),
                    &settings(style),
                    &[source(), book(), web()],
                    &rich_assets(),
                    f,
                )
                .expect("render");
                std::fs::write(dir.join(format!("rich-{style}.{}", f.extension())), b).expect("write");
            }
        }
    }
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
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
    assert!(text.contains("\u{2013}138"), "en dash: {text}");
    let page_of = |w: &str| find(&pages, w).0;
    assert_eq!(page_of("Mara Jensen"), 1, "title page");
    assert_eq!(page_of("Introduction"), 2, "text starts on page 2");
    assert!(
        page_of("References") > page_of("Incidents"),
        "references after the text"
    );
    assert_eq!(
        page_of("Interview notes"),
        page_of("Design decides blame"),
        "the footnote is on the page that refers to it"
    );
    // APA 7 student paper: the page number alone, flush right, first on every page.
    for (i, p) in pages.iter().enumerate() {
        let first = p.text.lines().next().map(str::trim);
        assert_eq!(first, Some((i + 1).to_string().as_str()), "page {}", i + 1);
        let (_, r) = &p.segments[0];
        assert!(r.2 > 530.0 && r.1 > 720.0, "number top right: {r:?}");
    }
    // Fonts are embedded (subsetted TrueType with a Unicode map), never the standard 14.
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("/CIDFontType2") && raw.contains("/FontFile2") && raw.contains("/ToUnicode"));
    assert!(raw.contains("+LiberationSerif-Regular") && raw.contains("+LiberationSerif-Bold"));
    assert!(!raw.contains("/Times-Roman") && !raw.contains("/Type1"));
    assert_eq!(bytes, out(Format::Pdf, "apa7"), "reproducible");
}

#[test]
fn pdf_places_png_images_and_labels_what_it_cannot() {
    let bytes = out(Format::Pdf, "apa7");
    let pages = read_pdf(&bytes);
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 1);
    assert!(!all_text(&pages).contains("[Image"));
    // A picture the child could not decode: that picture alone becomes a labelled placeholder,
    // in every format, and the rest of the paper is written.
    let mut a = Assets::new();
    a.insert(
        "img1".into(),
        Asset::Unreadable("This picture could not be read. It may be damaged.".into()),
    );
    let bytes = render(&body(), &settings("apa7"), &[source()], &a, Format::Pdf).expect("render");
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    assert!(
        text.contains(
            "[Picture not shown: Incident chart. This picture could not be read. It may be damaged.]"
        ),
        "{text}"
    );
    assert!(text.contains("Introduction") && text.contains("References"));
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 0);
    for f in [Format::Docx, Format::Html] {
        let out = render(&body(), &settings("apa7"), &[source()], &a, f).expect("render");
        let s = if f == Format::Docx {
            docx_part(&read_stored(&out).expect("zip"), "word/document.xml")
        } else {
            String::from_utf8(out).expect("utf8")
        };
        assert!(s.contains("[Picture not shown: Incident chart."), "{f:?}");
    }
}

#[test]
fn html_markdown_and_text_carry_the_same_paper() {
    let html = String::from_utf8(out(Format::Html, "apa7")).expect("utf8");
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(
        html.contains(
            "<p class=\"s-references\">Abbott, B. (2019). <em>Machines and blame</em>. Harbor Press.</p>"
        ),
        "{html}"
    );
    assert!(html.contains("data:image/png;base64,"));
    assert!(html.contains("<th>Year</th>"));
    assert!(html.contains("<sup><a href=\"#note-1\""));
    assert!(
        html.contains("line-height:2.3"),
        "double spacing (Word's single is 1.15)"
    );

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
        marks: Vec::new(),
    }];
    let md = citation_report("Essay", &check, &refs, ReportFormat::Markdown);
    assert!(md.contains("# Citation check: Essay"));
    assert!(md.contains("1 citations checked in APA 7. 1 with all six steps done"));
    assert!(md.contains("**Problem:** A quotation has no page. *Fix:* Add the page."));
    assert!(md.contains("| Design decides blame. | (Lindqvist, 2024, p. 3) | \u{2713} | \u{2713} |"));
    assert!(md.contains("Lindqvist, A. (2024). *Book* *(missing: publisher)*"));
    let html = citation_report("Essay", &check, &refs, ReportFormat::Html);
    assert!(html.contains("<em>Book</em>") && html.contains("class=\"problem\""));
    assert!(html.contains("<html lang=\"en\">"));

    // In Spanish (ADR-0063): Folio's headings and phrases; the claim, the citation, the
    // reference and the check's own finding are values and stay as they are.
    let es = csm::ReportLang::Es;
    let md = citation_report_in("Essay", &check, &refs, ReportFormat::Markdown, es);
    for words in [
        "# Revisión de citas: Essay",
        "1 citas revisadas en APA 7. 1 con los seis pasos hechos",
        "## Qué corregir",
        "**Problema:** A quotation has no page. *Corrección:* Add the page.",
        "| Afirmación o cita | Citada como |",
        "| Design decides blame. | (Lindqvist, 2024, p. 3) |",
        "## Referencias",
        "Lindqvist, A. (2024). *Book* *(falta: publisher)*",
    ] {
        assert!(md.contains(words), "missing {words:?} in\n{md}");
    }
    let html = citation_report_in("Essay", &check, &refs, ReportFormat::Html, es);
    assert!(html.contains("<html lang=\"es\">") && html.contains("<h1>Revisión de citas: Essay</h1>"));
    let blocks = citation_report_blocks_in("Essay", &check, &refs, es);
    assert!(matches!(&blocks[0], ReportBlock::Heading { text, .. } if text == "Revisión de citas: Essay"));
}

// ---------------------------------------------------------------------------------------------
// Fonts, page-foot notes, links, Word lists, PNG transparency and running heads.

fn web() -> Source {
    Source {
        key: "s3".into(),
        kind: SourceKind::WebPage,
        fields: SourceFields {
            title: Some("Autonomy in weapons systems".into()),
            authors: vec![Author {
                family: "Nowak".into(),
                given: Some("Łucja".into()),
            }],
            issued: Some("2023".into()),
            container_title: Some("Defence Policy Review".into()),
            url: Some("https://example.org/policy/autonomy-2023".into()),
            ..Default::default()
        },
    }
}

/// 40×20 RGBA: left half fully transparent red, right half opaque blue.
fn alpha_pic() -> Picture {
    let mut d = Vec::new();
    for _y in 0..20 {
        for x in 0..40 {
            d.extend_from_slice(if x < 20 {
                &[255, 0, 0, 0]
            } else {
                &[0, 0, 255, 255]
            });
        }
    }
    Picture::new(40, 20, d).expect("picture")
}

/// 40×20 solid green (what the child makes of a 16-bit green PNG).
fn green_pic() -> Picture {
    Picture::new(40, 20, [0, 0xC0, 0, 255].repeat(40 * 20)).expect("picture")
}

fn rich_assets() -> Assets {
    let mut a = Assets::new();
    a.insert("alpha".into(), Asset::Picture(alpha_pic()));
    a.insert("deep".into(), Asset::Picture(green_pic()));
    a
}

fn fnote(id: &str, t: &str) -> Value {
    json!({ "type": "footnote", "attrs": { "id": id, "text": t } })
}
fn para(content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "content": content })
}
fn item(content: Vec<Value>) -> Value {
    json!({ "type": "listItem", "content": content })
}

const FILLER: &str = "Responsibility for automated responses is fixed when thresholds are set, long before any incident occurs. ";

fn rich_body() -> Value {
    let mut content = vec![
        json!({ "type": "heading", "attrs": { "level": 1 }, "content": [text("Introduction")] }),
        para(vec![
            text("Fieldwork in "),
            json!({ "type": "text", "text": "Łódź", "marks": [{ "type": "bold" }] }),
            text(" tested a "),
            json!({ "type": "text", "text": "naïve", "marks": [{ "type": "italic" }] }),
            text(" model of Ψ-coupling (Ωmega, Москва); interviews in 北京 were transcribed "),
            cite(&["s1"], Some("115")),
            text("."),
            fnote("n1", "First note: kept in Łódź, Poland."),
        ]),
        para(vec![
            text("The project site is "),
            json!({ "type": "text", "text": "Folio's page", "marks": [{ "type": "link", "attrs": { "href": "https://example.org/folio" } }] }),
            text(" and the data are at https://example.org/data/2024."),
        ]),
        json!({ "type": "bulletList", "content": [
            item(vec![para(vec![text("Outer bullet one")]),
                json!({ "type": "orderedList", "attrs": { "start": 3 }, "content": [
                    item(vec![para(vec![text("Inner number three")])]),
                    item(vec![para(vec![text("Inner number four")]),
                        json!({ "type": "bulletList", "content": [item(vec![para(vec![text("Deepest bullet")])])] })]),
                ]})]),
            item(vec![para(vec![text("Outer bullet two")])]),
        ]}),
        json!({ "type": "orderedList", "content": [
            item(vec![para(vec![text("Second list first")])]),
            item(vec![para(vec![text("Second list second")])]),
        ]}),
        json!({ "type": "image", "attrs": { "assetId": "alpha", "alt": "Half transparent" } }),
        json!({ "type": "caption", "content": [text("Figure 1. Transparency.")] }),
        json!({ "type": "image", "attrs": { "assetId": "deep", "alt": "Sixteen bit" } }),
        json!({ "type": "caption", "content": [text("Figure 2. Sixteen bits.")] }),
    ];
    // Enough text and notes to run over several pages, with notes on each.
    for k in 2..=9 {
        let long = k == 6;
        let note = if long {
            format!("Note {k} is long. {}", "A long note keeps going across lines and must continue on the next page if the page has no more room. ".repeat(60))
        } else {
            format!("Note {k}: archive box {k}, see https://doi.org/10.5555/box.{k}.")
        };
        content.push(para(vec![
            text(&FILLER.repeat(3)),
            text(&format!("Marker{k} ")),
            fnote(&format!("n{k}"), &note),
            cite(&["s3"], None),
            text(&FILLER.repeat(2)),
        ]));
    }
    json!({ "type": "doc", "content": content })
}

fn rich(style: &str, f: Format) -> Vec<u8> {
    render(
        &rich_body(),
        &settings(style),
        &[source(), book(), web()],
        &rich_assets(),
        f,
    )
    .expect("render")
}

#[test]
fn pdf_embeds_fonts_so_unicode_prints_and_extracts() {
    let bytes = rich("apa7", Format::Pdf);
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    for w in [
        "Łódź",
        "naïve",
        "Ψ-coupling",
        "Ωmega",
        "Москва",
        "北京",
        "Nowak, Ł.",
        "\u{2013}",
    ] {
        assert!(text.contains(w), "{w:?} not extracted:\n{text}");
    }
    assert!(!text.contains('\u{FFFD}'), "no replacement characters");
    // Bold and italic faces are embedded too, as subsets (far smaller than the four faces).
    let raw = String::from_utf8_lossy(&bytes);
    for f in ["Regular", "Bold", "Italic"] {
        assert!(raw.contains(&format!("+LiberationSerif-{f} ")), "{f}");
    }
    assert!(
        bytes.len() < 200_000,
        "subset fonts keep it small: {}",
        bytes.len()
    );
    // The glyphs are really drawn: the line with "Łódź" has dark pixels where the word is.
    let (pg, r) = find(&pages, "Łódź");
    let (w, h, px) = render_page(&bytes, (pg - 1) as i32);
    let dark = (0..h)
        .filter(|y| {
            let top = 792.0 - r.3;
            let bottom = 792.0 - r.1;
            (*y as f32) >= top && (*y as f32) <= bottom
        })
        .flat_map(|y| (r.0 as u32..r.2 as u32).map(move |x| (x, y)))
        .filter(|(x, y)| {
            let i = ((y * w + x) * 3) as usize;
            px[i] < 100 && px[i + 1] < 100 && px[i + 2] < 100
        })
        .count();
    assert!(dark > 20, "the text is drawn ({dark} dark pixels)");
}

#[test]
fn pdf_footnotes_sit_at_the_foot_of_the_page_that_refers_to_them() {
    for style in ["apa7", "chicago17_notes"] {
        let bytes = rich(style, Format::Pdf);
        let pages = read_pdf(&bytes);
        assert!(!all_text(&pages).contains("\nNotes\n"), "no endnotes page");
        let mut seen = 0;
        for k in 2..=9 {
            let (pm, rm) = find(&pages, &format!("Marker{k}"));
            let note = if k == 6 {
                format!("Note {k} is long.")
            } else {
                format!("Note {k}: archive box {k}")
            };
            let (pn, rn) = find(&pages, &note);
            assert_eq!(pn, pm, "{style}: note {k} on the page of its reference");
            assert!(rn.3 < rm.1, "{style}: note {k} below the text that refers to it");
            if k != 6 {
                assert!(
                    rn.1 > 60.0 && rn.3 < 250.0,
                    "{style}: note {k} at the foot: {rn:?}"
                );
            }
            seen += 1;
        }
        assert_eq!(seen, 8);
        // The long note continues at the foot of the next page, above nothing but notes.
        let (p6, _) = find(&pages, "Note 6 is long.");
        let next = &pages[p6];
        let cont = next
            .segments
            .iter()
            .filter(|(t, _)| t.contains("A long note keeps going"))
            .map(|(_, r)| *r)
            .collect::<Vec<_>>();
        assert!(
            !cont.is_empty(),
            "{style}: the long note continues on the next page"
        );
        // There it sits below the text of that page.
        let body_bottom = next
            .segments
            .iter()
            .filter(|(t, _)| t.contains("Responsibility") || t.contains("thresholds"))
            .map(|(_, r)| r.1)
            .fold(f32::MAX, f32::min);
        assert!(
            cont.iter().all(|r| r.3 < body_bottom),
            "{style}: continued below the text ({body_bottom})"
        );
        let (pf, _) = find(&pages, "First note: kept in");
        assert_eq!(pf, find(&pages, "Fieldwork in").0, "{style}: first note");
        if style == "chicago17_notes" {
            // Citations are notes too, at the foot of their page, with live DOI links.
            let (pc, rc) = find(&pages, "Anna Lindqvist,");
            assert_eq!(pc, pf);
            assert!(rc.3 < 300.0);
            assert!(pages[pc - 1]
                .links
                .iter()
                .any(|(u, _)| u == "https://doi.org/10.1080/01402390.2024.1234567"));
        }
    }
}

#[test]
fn pdf_links_are_annotations_over_their_text() {
    let bytes = rich("apa7", Format::Pdf);
    let pages = read_pdf(&bytes);
    let links: Vec<(usize, &String, Rect)> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.links.iter().map(move |(u, r)| (i + 1, u, *r)))
        .collect();
    let has = |u: &str| links.iter().any(|(_, l, _)| *l == u);
    assert!(has("https://example.org/folio"), "link mark: {links:?}");
    assert!(
        has("https://example.org/data/2024"),
        "bare address, without the full stop"
    );
    assert!(
        has("https://doi.org/10.1080/01402390.2024.1234567"),
        "DOI in the references"
    );
    assert!(
        has("https://example.org/policy/autonomy-2023"),
        "URL in the references"
    );
    assert!(has("https://doi.org/10.5555/box.2"), "DOI in a footnote");
    // The DOI link lies over the DOI text on the references page.
    let (pd, rd) = find(&pages, "https://doi.org/10.1080");
    let (_, _, rl) = links
        .iter()
        .find(|(p, u, _)| *p == pd && u.starts_with("https://doi.org/10.1080"))
        .expect("DOI link on the references page");
    let overlap = rl.0 < rd.2 && rd.0 < rl.2 && rl.1 < rd.3 && rd.1 < rl.3;
    assert!(overlap, "link {rl:?} over text {rd:?}");
    // The link mark covers its words, not the sentence.
    let (pp, rp) = find(&pages, "Folio's page");
    let (_, _, rm) = links
        .iter()
        .find(|(p, u, _)| *p == pp && *u == "https://example.org/folio")
        .expect("mark link");
    assert!(rm.2 - rm.0 < 100.0 && rm.0 >= rp.0 - 1.0, "{rm:?} vs {rp:?}");
}

#[test]
fn pdf_places_png_with_alpha_and_sixteen_bits() {
    let bytes = rich("apa7", Format::Pdf);
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    assert!(!text.contains("[Image"), "no placeholders: {text}");
    let imgs: Vec<(usize, Rect)> = pages
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.images.iter().map(move |r| (i, *r)))
        .collect();
    assert_eq!(imgs.len(), 2, "{imgs:?}");
    assert!(
        String::from_utf8_lossy(&bytes).contains("/SMask"),
        "alpha as a soft mask"
    );
    // Draw the pages: the transparent half shows the white page, the opaque half blue; the
    // 16-bit image is green.
    let pixel = |page: usize, x: f32, y: f32| {
        let (w, _, px) = render_page(&bytes, page as i32);
        let (x, y) = (x as u32, (792.0 - y) as u32);
        let i = ((y * w + x) * 3) as usize;
        [px[i], px[i + 1], px[i + 2]]
    };
    let (pa, ra) = imgs[0];
    let mid_y = (ra.1 + ra.3) / 2.0;
    let left = pixel(pa, ra.0 + (ra.2 - ra.0) * 0.25, mid_y);
    let right = pixel(pa, ra.0 + (ra.2 - ra.0) * 0.75, mid_y);
    assert!(left.iter().all(|&c| c > 240), "transparent shows white: {left:?}");
    assert!(right[2] > 200 && right[0] < 60, "opaque blue: {right:?}");
    let (pb, rb) = imgs[1];
    let g = pixel(pb, (rb.0 + rb.2) / 2.0, (rb.1 + rb.3) / 2.0);
    assert!(g[1] > 150 && g[0] < 60 && g[2] < 60, "16-bit green: {g:?}");
}

#[test]
fn running_heads_and_page_numbers_follow_the_style() {
    // MLA: "Surname N" flush right on every page, half an inch from the top.
    let pages = read_pdf(&rich("mla9", Format::Pdf));
    for (i, p) in pages.iter().enumerate() {
        let (t, r) = &p.segments[0];
        assert_eq!(t.trim(), format!("Jensen {}", i + 1), "MLA page {}", i + 1);
        assert!(r.2 > 530.0 && r.3 > 740.0 && r.3 < 760.0, "{r:?}");
    }
    // APA with a running head set: the head flush left and the number flush right.
    let mut s = settings("apa7");
    s.running_head = Some("Who decides".into());
    let b = render(&body(), &s, &[source(), book()], &assets(), Format::Pdf).expect("render");
    let pages = read_pdf(&b);
    assert!(pages[1].text.starts_with("WHO DECIDES"), "{}", pages[1].text);
    // Chicago: the title page is counted but not numbered; the text starts on page 2.
    let pages = read_pdf(&rich("chicago17_notes", Format::Pdf));
    assert!(
        !pages[0].text.lines().any(|l| l.trim() == "1"),
        "{}",
        pages[0].text
    );
    assert_eq!(pages[1].text.lines().next().map(str::trim), Some("2"));
    let docx = read_stored(&rich("chicago17_notes", Format::Docx)).expect("zip");
    let doc = docx_part(&docx, "word/document.xml");
    assert!(doc.contains("<w:titlePg/>") && doc.contains("w:type=\"first\""));
    assert!(docx_part(&docx, "word/header2.xml").contains("<w:p/>"));
    // APA numbers its title page.
    let apa = read_stored(&rich("apa7", Format::Docx)).expect("zip");
    assert!(!docx_part(&apa, "word/document.xml").contains("<w:titlePg/>"));
}

pub(crate) fn docx_part(parts: &[(String, Vec<u8>)], name: &str) -> String {
    String::from_utf8(
        parts
            .iter()
            .find(|(k, _)| k == name)
            .unwrap_or_else(|| panic!("{name} missing"))
            .1
            .clone(),
    )
    .expect("utf8")
}

#[test]
fn docx_lists_use_word_numbering_nested_and_restarting() {
    let parts = read_stored(&rich("apa7", Format::Docx)).expect("zip");
    let doc = docx_part(&parts, "word/document.xml");
    let num = docx_part(&parts, "word/numbering.xml");
    assert!(docx_part(&parts, "[Content_Types].xml").contains("/word/numbering.xml"));
    assert!(docx_part(&parts, "word/_rels/document.xml.rels").contains("Target=\"numbering.xml\""));
    // Bullets and numbers as abstract definitions with nested levels.
    assert!(num.contains("<w:numFmt w:val=\"bullet\"/><w:lvlText w:val=\"\u{2022}\"/>"));
    assert!(num.contains("<w:lvl w:ilvl=\"1\"><w:start w:val=\"1\"/><w:numFmt w:val=\"lowerLetter\"/><w:lvlText w:val=\"%2.\"/>"));
    // The paragraph for each item points into the numbering, at its depth.
    let p_with = |t: &str| {
        let i = doc.find(t).unwrap_or_else(|| panic!("{t}"));
        let s = doc[..i].rfind("<w:p>").expect("para");
        doc[s..i].to_string()
    };
    let outer = p_with("Outer bullet one");
    let inner = p_with("Inner number three");
    let deepest = p_with("Deepest bullet");
    let second = p_with("Second list first");
    assert!(
        outer.contains("<w:ilvl w:val=\"0\"/><w:numId w:val=\"1\"/>"),
        "{outer}"
    );
    assert!(
        inner.contains("<w:ilvl w:val=\"1\"/><w:numId w:val=\"2\"/>"),
        "{inner}"
    );
    assert!(
        deepest.contains("<w:ilvl w:val=\"2\"/><w:numId w:val=\"3\"/>"),
        "{deepest}"
    );
    assert!(
        second.contains("<w:ilvl w:val=\"0\"/><w:numId w:val=\"4\"/>"),
        "{second}"
    );
    assert!(p_with("Outer bullet two").contains("<w:numId w:val=\"1\"/>"));
    // No hand-typed markers.
    assert!(!doc.contains("<w:tab/></w:r><w:r><w:t xml:space=\"preserve\">Outer"));
    assert!(!doc.contains(">\u{2022}<"));
    // The nested numbered list starts at 3; the second numbered list starts again at 1.
    assert!(num.contains("<w:num w:numId=\"2\"><w:abstractNumId w:val=\"2\"/><w:lvlOverride w:ilvl=\"1\"><w:startOverride w:val=\"3\"/>"));
    assert!(num.contains("<w:num w:numId=\"4\"><w:abstractNumId w:val=\"4\"/><w:lvlOverride w:ilvl=\"0\"><w:startOverride w:val=\"1\"/>"));
    assert!(num.contains("<w:num w:numId=\"1\"><w:abstractNumId w:val=\"1\"/>"));
    for (name, b) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_balanced(name, &String::from_utf8(b.clone()).expect("utf8"));
        }
    }
}

#[test]
fn docx_links_are_hyperlinks_with_external_relationships() {
    let parts = read_stored(&rich("apa7", Format::Docx)).expect("zip");
    let doc = docx_part(&parts, "word/document.xml");
    let rels = docx_part(&parts, "word/_rels/document.xml.rels");
    let rel_id = |rels: &str, target: &str| {
        let i = rels
            .find(&format!("Target=\"{target}\" TargetMode=\"External\""))
            .unwrap_or_else(|| panic!("{target} in {rels}"));
        let s = rels[..i].rfind("Id=\"").expect("id") + 4;
        rels[s..s + rels[s..].find('"').expect("quote")].to_string()
    };
    assert!(rels.contains("relationships/hyperlink"));
    for (target, shown) in [
        ("https://example.org/folio", "Folio&apos;s page"),
        ("https://example.org/data/2024", "https://example.org/data/2024"),
        (
            "https://doi.org/10.1080/01402390.2024.1234567",
            "https://doi.org/10.1080/01402390.2024.1234567",
        ),
    ] {
        let id = rel_id(&rels, target);
        let h = format!("<w:hyperlink r:id=\"{id}\" w:history=\"1\">");
        let at = doc.find(&h).unwrap_or_else(|| panic!("{h}"));
        let shown = shown.replace("&apos;", "'");
        assert!(doc[at..at + 300].contains(&shown), "{target}");
    }
    // A DOI inside a footnote is linked through the footnotes part's own relationships.
    let frels = docx_part(&parts, "word/_rels/footnotes.xml.rels");
    let id = rel_id(&frels, "https://doi.org/10.5555/box.2");
    assert!(docx_part(&parts, "word/footnotes.xml").contains(&format!("<w:hyperlink r:id=\"{id}\"")));
    assert!(docx_part(&parts, "word/styles.xml").contains("w:styleId=\"Hyperlink\""));
}

#[test]
fn links_are_found_in_text_without_trailing_punctuation() {
    assert_eq!(
        find_links("See https://example.org/a_(b). And doi: 10.1234/x.y, then http://x.org/z"),
        vec![
            (4, 29, "https://example.org/a_(b)".to_string()),
            (40, 51, "https://doi.org/10.1234/x.y".to_string()),
            (58, 72, "http://x.org/z".to_string()),
        ]
    );
    assert!(find_links("no links here, nor xhttps://a.b").is_empty());
    let html = String::from_utf8(rich("apa7", Format::Html)).expect("utf8");
    assert!(html.contains("<a href=\"https://example.org/folio\">Folio's page</a>"));
    let md = String::from_utf8(rich("apa7", Format::Markdown)).expect("utf8");
    assert!(md.contains("[Folio's page](https://example.org/folio)"), "{md}");
    assert!(md.contains("<https://example.org/data/2024>."));
}

fn marked(t: &str, mark: &str) -> Value {
    json!({ "type": "text", "text": t, "marks": [{ "type": mark }] })
}

/// A figure reproduced from a source the text never cites: APA label and title above, the
/// picture (supplied under its evidence id), and the credit note below.
fn figure_body(style: &str) -> Value {
    let (above, below) = if style == "ieee" {
        (
            None,
            json!({ "type": "caption", "attrs": { "segmentId": "c2" }, "content": [
                text("Fig. 1. Blame by year. Reproduced from "), cite(&["s2"], Some("45")), text(".")] }),
        )
    } else {
        (
            Some(
                json!({ "type": "caption", "attrs": { "segmentId": "c1" }, "content": [
                marked("Figure 1", "bold"), { "type": "hardBreak" }, marked("Blame by year", "italic")] }),
            ),
            json!({ "type": "caption", "attrs": { "segmentId": "c2" }, "content": [
                marked("Note", "italic"), text(". From "), marked("Machines and blame", "italic"),
                text(" (p. 45), by B. Abbott, 2019, Harbor Press.")] }),
        )
    };
    let mut content = vec![
        json!({ "type": "paragraph", "attrs": { "segmentId": "p" }, "content": [text("Blame moves to design.")] }),
    ];
    content.extend(above);
    content.push(json!({ "type": "image", "attrs": {
        "segmentId": "i", "assetId": "ast_whole_pdf", "evidenceId": "evd_fig", "sourceId": "s2",
        "alt": "Bar chart of blame by year" } }));
    content.push(below);
    json!({ "type": "doc", "content": content })
}

fn figure_assets() -> Assets {
    let mut a = Assets::new();
    a.insert("evd_fig".into(), Asset::Picture(pic()));
    a
}

#[test]
fn figure_captions_and_credits_export_with_their_marks_and_the_source_is_listed() {
    let render_fig = |style: &str, f: Format| {
        render(
            &figure_body(style),
            &settings(style),
            &[source(), book()],
            &figure_assets(),
            f,
        )
        .expect("render")
    };
    // DOCX: the picture is there; "Figure 1" bold, the title and "Note" italic, the credit
    // upright (the Caption style no longer italicises everything); the source is a reference.
    let parts = read_stored(&render_fig("apa7", Format::Docx)).expect("zip");
    let get =
        |n: &str| String::from_utf8(parts.iter().find(|(k, _)| k == n).expect(n).1.clone()).expect("utf8");
    assert!(parts
        .iter()
        .any(|(k, b)| k == "word/media/image1.png" && *b == png()));
    let doc = get("word/document.xml");
    assert!(
        doc.contains("<w:rPr><w:b/></w:rPr><w:t xml:space=\"preserve\">Figure 1</w:t>"),
        "{doc}"
    );
    assert!(doc.contains("<w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">Blame by year</w:t>"));
    assert!(doc.contains("<w:rPr><w:i/></w:rPr><w:t xml:space=\"preserve\">Note</w:t>"));
    assert!(doc.contains("<w:r><w:t xml:space=\"preserve\">. From </w:t></w:r>"));
    assert!(
        doc.contains("descr=\"Bar chart of blame by year\""),
        "alt text as the picture's description"
    );
    let styles = get("word/styles.xml");
    let cap = styles
        .split("w:styleId=\"Caption\"")
        .nth(1)
        .expect("caption style");
    assert!(!cap.split("</w:style>").next().unwrap_or("").contains("<w:i/>"));
    assert!(
        doc.contains("Abbott, B. (2019)."),
        "a source credited only by a figure is in the references"
    );

    // PDF: words read back by PDFium, the picture placed once, the source in the references.
    let pages = read_pdf(&render_fig("apa7", Format::Pdf));
    let all = all_text(&pages).replace(['\r', '\n'], " ");
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 1);
    assert!(all.contains("Figure 1"), "{all}");
    assert!(all.contains("Blame by year"));
    assert!(
        all.contains("Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press."),
        "{all}"
    );
    assert!(all.contains("Abbott, B. (2019)."));

    // IEEE: the credit cites the source by its number, which only the whole paper knows.
    let ieee = String::from_utf8(render_fig("ieee", Format::Text)).expect("utf8");
    assert!(
        ieee.contains("Fig. 1. Blame by year. Reproduced from [1, p. 45]."),
        "{ieee}"
    );
    assert!(ieee.contains("[1] B. Abbott"), "{ieee}");
    let pages = read_pdf(&render_fig("ieee", Format::Pdf));
    let all = all_text(&pages).replace(['\r', '\n'], " ");
    assert!(all.contains("Reproduced from [1, p. 45]."), "{all}");
    // Markdown keeps the caption's own marks instead of italicising the whole line.
    let md = String::from_utf8(render_fig("apa7", Format::Markdown)).expect("utf8");
    assert!(md.contains("**Figure 1**"), "{md}");
    assert!(md.contains("*Note*. From *Machines and blame* (p. 45)"), "{md}");
}

#[test]
fn the_instructor_report_fills_contents_pages_and_leaves_a_last_two_column_section_behind() {
    let facts = ReportFacts {
        project: "P".into(),
        paper: "Paper".into(),
        made: "2026-12-02 10:00 UTC".into(),
        fingerprint: "ab".repeat(32),
        record_intact: true,
        record_notes: Vec::new(),
    };
    let para = |seg: &str, words: &str| json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [text(words)] });
    let body = json!({ "type": "doc", "content": [
        { "type": "tableOfContents", "attrs": { "segmentId": "toc", "kind": "contents", "levels": 2 } },
        { "type": "heading", "attrs": { "level": 1, "segmentId": "hA" }, "content": [text("Alpha Section")] },
        para("p1", "Body text."),
        { "type": "sectionBreak", "attrs": { "segmentId": "sb", "kind": "continuous", "setup": { "columns": 2 } } },
        { "type": "heading", "attrs": { "level": 1, "segmentId": "hB" }, "content": [text("Limits")] },
        para("p2", "Two columns here.")
    ]});
    let section = vec![
        ReportBlock::Heading {
            level: 1,
            text: "Citation check: Paper".into(),
        },
        ReportBlock::Paragraph {
            text: "Widthmarker ".repeat(60),
        },
    ];
    let bytes = instructor_pdf(&body, &settings("apa7"), &[], &assets(), &facts, &[section]).expect("report");
    let pages = read_pdf(&bytes);
    // The contents list shows the pages the headings are on in the report, never "?".
    let (toc, _) = find(&pages, "Alpha Section");
    let entries: Vec<&str> = pages[toc - 1]
        .text
        .lines()
        .filter(|l| l.contains(". . ."))
        .collect();
    assert!(
        entries.len() == 2
            && entries
                .iter()
                .all(|l| l.trim_end().ends_with(|c: char| c.is_ascii_digit())),
        "{entries:?}"
    );
    // The report's own section is set across the full width again, not in the paper's columns.
    let (c, _) = find(&pages, "Citation check: Paper");
    let widest = pages[c - 1]
        .segments
        .iter()
        .filter(|(t, _)| t.contains("Widthmarker"))
        .map(|(_, r)| r.2 - r.0)
        .fold(0.0f32, f32::max);
    assert!(widest > 300.0, "report text {widest} pt wide");
}

#[test]
fn the_instructor_report_is_one_pdf_with_the_record_fingerprint_on_every_page() {
    let fp = "9f2c4be07a1d5e3386c1f0a2b4d6e8f00112233445566778899aabbccddeeff0";
    let facts = ReportFacts {
        project: "Security Studies".into(),
        paper: "Who Decides?".into(),
        made: "2026-12-01 10:00 UTC".into(),
        fingerprint: fp.into(),
        record_intact: true,
        record_notes: vec!["Checkpoints the student made: 1. CHECKPOINTLINE".into()],
    };
    // Sections in the shape `domain::provreport::blocks_json` writes.
    let section = |v: Value| -> Vec<ReportBlock> { serde_json::from_value(v).expect("blocks") };
    let ai = section(json!([
        { "type": "heading", "level": 1, "text": "Statement of AI use — Security Studies" },
        { "type": "heading", "level": 2, "text": "Models" },
        { "type": "table", "header": ["Model", "Version", "Runtime", "Sessions"], "rows": [["folio-tiny-test", "F32", "llama.cpp", "2"]] },
        { "type": "bullets", "items": ["Sessions: 2", "Tokens in: not reported"] },
        { "type": "paragraph", "text": "No AI-suggested text was recorded as incorporated into the paper." }
    ]));
    let process = section(json!([
        { "type": "heading", "level": 1, "text": "How this project was made — Security Studies" },
        { "type": "paragraph", "text": &"Active writing time was recorded in sessions. ".repeat(80) }
    ]));
    let cites = vec![
        ReportBlock::Heading {
            level: 1,
            text: "Citation check: Who Decides?".into(),
        },
        ReportBlock::Paragraph {
            text: "2 citations checked in APA 7.".into(),
        },
    ];
    let bytes = instructor_pdf(
        &body(),
        &settings("apa7"),
        &[source(), book()],
        &assets(),
        &facts,
        &[cites, ai, process],
    )
    .expect("report");
    let pages = read_pdf(&bytes);
    assert!(
        pages.len() >= 6,
        "cover, paper pages, three sections: {}",
        pages.len()
    );
    for (i, p) in pages.iter().enumerate() {
        assert!(
            p.text.contains(&format!("Folio record fingerprint: {fp}")),
            "page {}: {}",
            i + 1,
            p.text
        );
        // Numbered throughout.
        assert!(p.text.contains(&(i + 1).to_string()));
    }
    let text = all_text(&pages);
    assert!(pages[0].text.contains("Instructor report") && pages[0].text.contains("Who Decides?"));
    // (Words as read, whatever the line breaks.)
    let cover = pages[0].text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        cover.contains("is not a verdict on who wrote the paper"),
        "{cover}"
    );
    assert!(cover.contains("checked out"));
    assert!(text.contains("CHECKPOINTLINE"), "the record notes are printed");
    // The paper as exported (its own title page, text, picture and references) …
    let (paper_page, _) = find(&pages, "Introduction");
    assert!(paper_page > 1);
    assert!(text.contains("Responsibility for automated responses"));
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 1);
    // … then each section on its own pages, in order.
    let (c, _) = find(&pages, "Citation check: Who Decides?");
    let (a, _) = find(&pages, "Statement of AI use — Security");
    let (h, _) = find(&pages, "How this project was made — Security");
    assert!(paper_page < c && c < a && a < h, "{paper_page} {c} {a} {h}");
    assert!(text.contains("folio-tiny-test") && text.contains("Tokens in: not reported"));
    // The fingerprint line sits below the text, at the foot of the page.
    let (_, r) = find(&pages[h - 1..], "Folio record fingerprint");
    assert!(r.3 < 50.0, "{r:?}");
    // A record that did not check out says so on the cover.
    let broken = ReportFacts {
        record_intact: false,
        ..facts
    };
    let bytes = instructor_pdf(&body(), &settings("apa7"), &[source()], &assets(), &broken, &[]).expect("r");
    let cover = read_pdf(&bytes)[0]
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    assert!(cover.contains("did NOT check out"), "{cover}");
}

mod insert;
mod mathcode;
mod pics2;

// --- Comments in exports (ADR-0066) -------------------------------------------------------------

/// A short paper whose words carry `folioComment` marks (as the core marks them), and its notes.
fn commented() -> (Value, Vec<CommentNote>) {
    let mark = |ids: &[u32]| json!([{ "type": "folioComment", "attrs": { "ids": ids } }]);
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": "seg_a" }, "content": [
            { "type": "text", "text": "Renewable energy", "marks": mark(&[1]) },
            text(" has become an essential part of the global conversation about sustainability."),
        ]},
        { "type": "paragraph", "attrs": { "segmentId": "seg_b" }, "content": [
            text("Despite the many advantages, "),
            { "type": "text", "text": "there are also challenges", "marks": mark(&[2, 3]) },
            text(" to consider."),
        ]},
    ]});
    let at = 1_796_300_000_000; // 2026-12-03
    let notes = vec![
        CommentNote {
            number: 1,
            author: "Ben Okafor".into(),
            initials: "BO".into(),
            at_ms: at,
            kind: Some("Praise".into()),
            text: "Good opening! Consider a hook & a statistic <here>.".into(),
            resolved: false,
            color: [0x2E, 0x7D, 0x32],
            replies: vec![CommentReplyNote {
                author: "Ana Lima".into(),
                initials: "AL".into(),
                at_ms: at + 60_000,
                text: "Added one from the IEA report.".into(),
            }],
        },
        CommentNote {
            number: 2,
            author: "Ben Okafor".into(),
            initials: "BO".into(),
            at_ms: at,
            kind: Some("Suggestion".into()),
            text: "Suggest possible solutions.".into(),
            resolved: false,
            color: [0x15, 0x65, 0xC0],
            replies: vec![],
        },
        CommentNote {
            number: 3,
            author: "Ana Lima".into(),
            initials: "AL".into(),
            at_ms: at,
            kind: None,
            text: "Done in the next paragraph.".into(),
            resolved: true,
            color: [0x6A, 0x1B, 0x9A],
            replies: vec![],
        },
    ];
    (body, notes)
}

#[test]
fn docx_with_comments_has_word_comments_anchored_with_replies_authors_and_dates() {
    let (body, notes) = commented();
    let bytes = render_with_comments(
        &body,
        &settings("apa7"),
        &[],
        &Assets::new(),
        Format::Docx,
        &notes,
    )
    .expect("docx");
    let parts = read_stored(&bytes).expect("zip");
    for (name, b) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_balanced(name, std::str::from_utf8(b).expect("utf8"));
        }
    }
    let comments = docx_part(&parts, "word/comments.xml");
    // Ids: comment 1 → 0, its reply → 1, comment 2 → 2, comment 3 → 3.
    assert!(
        comments.contains("<w:comment w:id=\"0\" w:author=\"Ben Okafor\" w:date=\"2026-12-03T"),
        "{comments}"
    );
    assert!(comments.contains("w:initials=\"BO\""));
    assert!(comments.contains("<w:t xml:space=\"preserve\">Praise: </w:t>"));
    assert!(
        comments.contains("Consider a hook &amp; a statistic &lt;here&gt;."),
        "escaped"
    );
    assert!(comments.contains("<w:comment w:id=\"1\" w:author=\"Ana Lima\""));
    assert!(comments.contains("Added one from the IEA report."));
    assert_eq!(comments.matches("<w:annotationRef/>").count(), 4);
    let ext = docx_part(&parts, "word/commentsExtended.xml");
    assert!(
        ext.contains("w15:paraId=\"10000001\" w15:paraIdParent=\"10000000\""),
        "the reply is threaded: {ext}"
    );
    assert!(
        ext.contains("w15:paraId=\"10000003\" w15:done=\"1\""),
        "resolved is done"
    );
    assert!(ext.contains("w15:paraId=\"10000000\" w15:done=\"0\""));
    let doc = docx_part(&parts, "word/document.xml");
    // The comment and its reply are anchored on "Renewable energy" exactly.
    let start = doc
        .find("<w:commentRangeStart w:id=\"0\"/><w:commentRangeStart w:id=\"1\"/>")
        .expect("start");
    let end = doc.find("<w:commentRangeEnd w:id=\"0\"/>").expect("end");
    let words = &doc[start..end];
    assert!(
        words.contains(">Renewable energy<") && !words.contains("essential"),
        "{words}"
    );
    assert!(
        doc.contains("<w:commentReference w:id=\"0\"/>") && doc.contains("<w:commentReference w:id=\"1\"/>")
    );
    // Two comments on the same words open and close together.
    let s2 = doc.find("<w:commentRangeStart w:id=\"2\"/>").expect("2");
    let s3 = doc.find("<w:commentRangeStart w:id=\"3\"/>").expect("3");
    let e2 = doc.find("<w:commentRangeEnd w:id=\"2\"/>").expect("e2");
    assert!(s2 < s3 && s3 < e2 && doc[s3..e2].contains("there are also challenges"));
    assert!(docx_part(&parts, "word/_rels/document.xml.rels").contains("Target=\"comments.xml\""));
    assert!(docx_part(&parts, "[Content_Types].xml").contains("/word/comments.xml"));
    assert!(docx_part(&parts, "[Content_Types].xml").contains("/word/commentsExtended.xml"));
    if let Some(dir) = std::env::var_os("FOLIO_EXPORT_SAMPLES") {
        std::fs::write(PathBuf::from(dir).join("commented.docx"), &bytes).expect("write");
    }
}

#[test]
fn exports_without_comments_stay_clean() {
    let (body, notes) = commented();
    for f in [
        Format::Docx,
        Format::Pdf,
        Format::Html,
        Format::Markdown,
        Format::Text,
    ] {
        let clean = render(&body, &settings("apa7"), &[], &Assets::new(), f).expect("clean");
        let none = render_with_comments(&body, &settings("apa7"), &[], &Assets::new(), f, &[]).expect("none");
        assert_eq!(clean, none, "{f:?}");
    }
    let docx = render(&body, &settings("apa7"), &[], &Assets::new(), Format::Docx).expect("docx");
    let parts = read_stored(&docx).expect("zip");
    assert!(!parts.iter().any(|(n, _)| n.contains("comments")));
    assert!(!docx_part(&parts, "word/document.xml").contains("commentRange"));
    let html =
        String::from_utf8(render(&body, &settings("apa7"), &[], &Assets::new(), Format::Html).expect("html"))
            .expect("utf8");
    assert!(!html.contains("fo-note") && !html.contains("<mark"));
    // Markdown and plain text never carry comments.
    for f in [Format::Markdown, Format::Text] {
        let a = render(&body, &settings("apa7"), &[], &Assets::new(), f).expect("a");
        let b = render_with_comments(&body, &settings("apa7"), &[], &Assets::new(), f, &notes).expect("b");
        assert_eq!(a, b, "{f:?}");
    }
}

#[test]
fn pdf_with_comments_draws_balloons_in_a_margin_beside_their_words() {
    let (body, notes) = commented();
    let clean = render(&body, &settings("mla9"), &[], &Assets::new(), Format::Pdf).expect("clean");
    let bytes = render_with_comments(&body, &settings("mla9"), &[], &Assets::new(), Format::Pdf, &notes)
        .expect("pdf");
    if let Some(dir) = std::env::var_os("FOLIO_EXPORT_SAMPLES") {
        std::fs::write(PathBuf::from(dir).join("commented.pdf"), &bytes).expect("write");
    }
    let p = pdfium_lib();
    let (w_clean, w) = {
        let a = p.load_pdf_from_byte_slice(&clean, None).expect("clean opens");
        let b = p.load_pdf_from_byte_slice(&bytes, None).expect("opens");
        let wa = a.pages().iter().next().expect("page").width().value;
        let wb = b.pages().iter().next().expect("page").width().value;
        (wa, wb)
    };
    drop(p);
    assert!(
        (w - w_clean - crate::pdf::PANE as f32).abs() < 0.5,
        "the margin widens the page: {w_clean} → {w}"
    );
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    assert!(text.contains("Comment [1] Ben Okafor"), "{text}");
    assert!(text.contains("Good opening!"));
    assert!(text.contains("Reply — Ana Lima:") && text.contains("Added one from the IEA report."));
    assert!(text.contains("Comment [2] Ben Okafor"));
    assert!(
        !text.contains("Done in the next paragraph."),
        "a resolved comment is left out of the margin"
    );
    // Each balloon sits in the margin, at or below its words' line, and they do not overlap.
    let (_, words1) = find(&pages, "Renewable energy");
    let (_, b1) = find(&pages, "Comment [1]");
    let (_, b2) = find(&pages, "Comment [2]");
    assert!(b1.0 > w_clean, "balloon 1 is right of the page: {b1:?}");
    assert!(
        (b1.1 - words1.1).abs() < 40.0,
        "balloon 1 beside its line: {b1:?} {words1:?}"
    );
    assert!(b2.1 < b1.1, "balloon 2 below balloon 1");
    // The paper's own text is where it was.
    let clean_pages = read_pdf(&clean);
    let (_, c1) = find(&clean_pages, "Renewable energy");
    assert!((c1.0 - words1.0).abs() < 0.5 && (c1.1 - words1.1).abs() < 0.5);
}

#[test]
fn html_with_comments_has_margin_notes_and_numbered_marks() {
    let (body, notes) = commented();
    let html = String::from_utf8(
        render_with_comments(
            &body,
            &settings("apa7"),
            &[],
            &Assets::new(),
            Format::Html,
            &notes,
        )
        .expect("html"),
    )
    .expect("utf8");
    assert!(html.contains("<body class=\"fo-commented\">"));
    assert!(html.contains(
        "<aside class=\"fo-note\" id=\"comment-1\" role=\"note\" aria-label=\"Comment 1 by Ben Okafor\""
    ));
    assert!(html.contains("Consider a hook &amp; a statistic &lt;here&gt;."));
    assert!(html.contains("Added one from the IEA report."));
    assert!(html.contains("<mark class=\"fo-c\" data-comments=\"1\">Renewable energy</mark><sup class=\"fo-cref\"><a href=\"#comment-1\""));
    assert!(
        !html.contains("id=\"comment-3\""),
        "resolved comments are not margin notes"
    );
}

#[test]
fn dates_are_written_in_utc() {
    assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso_utc(1_796_300_000_000), "2026-12-03T12:13:20Z");
    assert_eq!(date_label(1_796_300_000_000), "3 Dec 2026");
    assert_eq!(iso_utc(951_782_400_000), "2000-02-29T00:00:00Z");
}

/// A chart made from a table (ADR-0075) exports as a numbered figure: a picture drawn from the
/// table's numbers in Word, the PDF and the web page, its label and title, and a note naming the
/// table; a chart whose table is gone prints why instead.
#[test]
fn charts_from_tables_export_as_figures_with_their_data_origin() {
    let cell = |ty: &str, t: &str| json!({ "type": ty, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": t }] }] });
    let table = json!({ "type": "table", "attrs": { "segmentId": "seg_t", "tableTitle": "Season record" }, "content": [
        { "type": "tableRow", "content": [cell("tableHeader", "Year"), cell("tableHeader", "Wins")] },
        { "type": "tableRow", "content": [cell("tableCell", "2021"), cell("tableCell", "12")] },
        { "type": "tableRow", "content": [cell("tableCell", "2022"), cell("tableCell", "9")] }] });
    let chart = json!({ "type": "chart", "attrs": { "segmentId": "seg_c", "table": "seg_t", "kind": "bar", "figureTitle": "Wins by year" } });
    let body = json!({ "type": "doc", "content": [table, chart] });
    let none = Assets::new();
    let parts =
        read_stored(&render(&body, &settings("apa7"), &[], &none, Format::Docx).expect("docx")).expect("zip");
    let doc = String::from_utf8(
        parts
            .iter()
            .find(|(k, _)| k == "word/document.xml")
            .expect("doc")
            .1
            .clone(),
    )
    .expect("utf8");
    assert!(parts
        .iter()
        .any(|(k, b)| k == "word/media/image1.png" && b.starts_with(b"\x89PNG")));
    assert!(doc.contains("Figure 1"), "{doc}");
    assert!(doc.contains("Wins by year"));
    assert!(doc.contains(". Data from Table 1."), "{doc}");
    let html = String::from_utf8(render(&body, &settings("apa7"), &[], &none, Format::Html).expect("html"))
        .expect("utf8");
    assert!(html.contains("<img src=\"data:image/png;base64,"), "{html}");
    let pages = read_pdf(&render(&body, &settings("ieee"), &[], &none, Format::Pdf).expect("pdf"));
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 1);
    let all = all_text(&pages).replace(['\r', '\n'], " ");
    assert!(all.contains("Fig. 1. Wins by year. Data from TABLE I."), "{all}");
    // ADR-0077: a stacked or pie chart exports too; the student's alt text, and with a data
    // table the data in words, are the picture's description in Word and the web page.
    let mut alt_body = body.clone();
    alt_body["content"][1]["attrs"]["kind"] = json!("pie");
    alt_body["content"][1]["attrs"]["alt"] = json!("Wins fell from 2021 to 2022.");
    alt_body["content"][1]["attrs"]["dataTable"] = json!(true);
    let html =
        String::from_utf8(render(&alt_body, &settings("apa7"), &[], &none, Format::Html).expect("html"))
            .expect("utf8");
    assert!(
        html.contains("alt=\"Wins fell from 2021 to 2022. Year: Wins. 2021: 12. 2022: 9.\""),
        "{html}"
    );
    let parts = read_stored(&render(&alt_body, &settings("apa7"), &[], &none, Format::Docx).expect("docx"))
        .expect("zip");
    let doc = String::from_utf8(
        parts
            .iter()
            .find(|(k, _)| k == "word/document.xml")
            .expect("doc")
            .1
            .clone(),
    )
    .expect("utf8");
    assert!(
        doc.contains("descr=\"Wins fell from 2021 to 2022. Year: Wins. 2021: 12. 2022: 9.\""),
        "{doc}"
    );
    alt_body["content"][1]["attrs"]["kind"] = json!("stackedBar");
    alt_body["content"][1]["attrs"]["dataTable"] = json!(null);
    let pages = read_pdf(&render(&alt_body, &settings("apa7"), &[], &none, Format::Pdf).expect("pdf"));
    assert_eq!(pages.iter().map(|p| p.images.len()).sum::<usize>(), 1);
    // The table removed: the chart's place says why, nothing is guessed.
    let orphan = json!({ "type": "doc", "content": [body["content"][1].clone()] });
    let txt = String::from_utf8(render(&orphan, &settings("apa7"), &[], &none, Format::Html).expect("html"))
        .expect("utf8");
    assert!(txt.contains("no longer in the paper"), "{txt}");
}

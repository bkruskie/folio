//! Endnotes, the index and hyphenation in every format (ADR-0072): real Word endnotes, XE and
//! INDEX fields and Word's hyphenation setting in DOCX; endnotes under "Notes" before (or after)
//! the references and an index with the pages as laid out in PDF, HTML, Markdown and text.

use serde_json::{json, Value};

use super::*;
use crate::tests::{all_text, assert_balanced, docx_part, find, read_pdf};
use crate::zip::read_stored;

fn t(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}
fn note(id: &str, text: &str, kind: Option<&str>) -> Value {
    json!({ "type": "footnote", "attrs": { "id": id, "text": text, "kind": kind } })
}
fn entry(term: &str, sub: Option<&str>) -> Value {
    json!({ "type": "indexEntry", "attrs": { "term": term, "sub": sub } })
}
fn p(content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "content": content })
}

fn source() -> Source {
    Source {
        key: "s1".into(),
        kind: csm::SourceKind::Book,
        fields: csm::SourceFields {
            title: Some("Leaves and light".into()),
            authors: vec![csm::Author {
                family: "Ortega".into(),
                given: Some("Lucia".into()),
            }],
            issued: Some("2021".into()),
            publisher: Some("Harbor Press".into()),
            ..Default::default()
        },
    }
}

const FILL: &str =
    "Plants turn the energy of light into sugars that feed nearly every food chain on land and in the sea. ";

/// Two endnotes, a footnote, index entries on pages one and three (with a subentry and a term
/// marked twice on one page), an index at the end, and a citation so there is a reference list.
fn body() -> Value {
    let cite = json!({ "type": "citation", "attrs": { "citationId": "c1", "claimId": null, "evidenceIds": [], "sourceIds": ["s1"], "locator": null } });
    let mut content = vec![
        p(vec![
            t("Photosynthesis"),
            entry("Photosynthesis", None),
            t(" happens in leaves."),
            note(
                "e1",
                "First endnote: chlorophyll absorbs red and blue light.",
                Some("endnote"),
            ),
            t(" "),
            cite,
        ]),
        p(vec![
            t("A footnote here."),
            note("f1", "A footnote at the foot of the page.", None),
        ]),
        p(vec![
            t("Chlorophyll"),
            entry("Chlorophyll", None),
            entry("Photosynthesis", Some("pigments")),
            t(" is green."),
        ]),
    ];
    for _ in 0..30 {
        content.push(p(vec![t(&FILL.repeat(3))]));
    }
    content.push(p(vec![
        t("Stomata"),
        entry("Stomata", None),
        entry("photosynthesis", None),
        t(" open in daylight."),
        note("e2", "Second endnote: stomata close in drought.", Some("endnote")),
    ]));
    content
        .push(json!({ "type": "tableOfContents", "attrs": { "kind": "index", "levels": 3, "title": null } }));
    json!({ "type": "doc", "content": content })
}

fn settings(notes: Value, hyphenation: Option<&str>) -> Settings {
    Settings::from_json(&json!({
        "style": "chicago17_author_date", "title": "How Leaves Work", "author": "Sam Lee",
        "layout": { "page": {}, "styles": {}, "notes": notes, "hyphenation": hyphenation }
    }))
}

fn render_in(f: Format, notes: Value, hyphenation: Option<&str>) -> Vec<u8> {
    render(
        &body(),
        &settings(notes, hyphenation),
        &[source()],
        &Assets::new(),
        f,
    )
    .expect("render")
}

#[test]
fn the_model_numbers_endnotes_apart_and_builds_an_alphabetical_index() {
    let doc = layout(&body(), &settings(json!({}), None), &[source()]).expect("layout");
    assert_eq!(doc.notes.len(), 1, "one footnote");
    assert_eq!(doc.endnotes.len(), 2, "two endnotes, numbered apart");
    let marks: Vec<String> = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::P(p) => Some(
                p.runs
                    .iter()
                    .filter_map(|r| r.endnote.and(r.label.clone()))
                    .collect::<Vec<_>>(),
            ),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(marks, ["i", "ii"], "endnotes i, ii as Word");
    // The endnotes come before the reference list (Chicago's Notes), the index where it was put.
    let at = |f: &dyn Fn(&Block) -> bool| doc.blocks.iter().position(f).expect("block");
    let endnotes = at(&|b| matches!(b, Block::Endnotes));
    let refs = at(&|b| matches!(b, Block::P(p) if p.kind == PKind::RefHeading));
    let index = at(&|b| matches!(b, Block::Index(_)));
    assert!(index < endnotes && endnotes < refs, "{index} {endnotes} {refs}");
    let Block::Index(x) = &doc.blocks[index] else {
        unreachable!()
    };
    let lines: Vec<(String, Option<String>, usize)> = x
        .entries
        .iter()
        .map(|e| (e.term.clone(), e.sub.clone(), e.dests.len()))
        .collect();
    assert_eq!(
        lines,
        [
            ("Chlorophyll".to_string(), None, 1),
            ("Photosynthesis".to_string(), None, 2),
            ("Photosynthesis".to_string(), Some("pigments".to_string()), 1),
            ("Stomata".to_string(), None, 1),
        ],
        "case ignored when terms are merged; subentries under their term"
    );
    // After the references when asked; numbered 1, 2 and A, B when asked.
    let doc = layout(
        &body(),
        &settings(json!({ "endnote_place": "end_of_document", "endnote_format": "upper_letter", "footnote_format": "lower_roman" }), None),
        &[source()],
    )
    .expect("layout");
    assert!(matches!(doc.blocks.last(), Some(Block::Endnotes)));
    assert_eq!(doc.endnote_label(2), "B");
    assert_eq!(doc.footnote_label(1), "i");
}

#[test]
fn docx_has_real_endnotes_index_fields_and_word_hyphenation() {
    let bytes = render_in(Format::Docx, json!({}), Some("automatic"));
    let parts = read_stored(&bytes).expect("zip");
    for (name, b) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_balanced(name, &String::from_utf8(b.clone()).expect("utf8"));
        }
    }
    let doc = docx_part(&parts, "word/document.xml");
    assert!(
        doc.contains("<w:endnoteReference w:id=\"1\"/>") && doc.contains("<w:endnoteReference w:id=\"2\"/>")
    );
    assert!(
        doc.contains("<w:footnoteReference w:id=\"1\"/>"),
        "the footnote stays a footnote"
    );
    let en = docx_part(&parts, "word/endnotes.xml");
    assert!(en.contains("<w:endnote w:id=\"1\">") && en.contains("chlorophyll absorbs red and blue light"));
    assert!(en.contains("<w:endnoteRef/>") && en.contains("w:type=\"separator\""));
    assert!(!docx_part(&parts, "word/footnotes.xml").contains("chlorophyll absorbs"));
    assert!(docx_part(&parts, "word/_rels/document.xml.rels").contains("Target=\"endnotes.xml\""));
    assert!(docx_part(&parts, "[Content_Types].xml").contains("/word/endnotes.xml"));
    // Endnotes before the references: Word places them at the end of the body's section.
    let settings = docx_part(&parts, "word/settings.xml");
    assert!(settings.contains("<w:endnotePr><w:pos w:val=\"sectEnd\"/><w:numFmt w:val=\"lowerRoman\"/>"));
    assert!(settings.contains("<w:autoHyphenation/>"));
    assert_eq!(
        doc.matches("<w:sectPr>").count(),
        2,
        "the body's section ends before the references"
    );
    let refs_at = doc.find("Ortega, Lucia").expect("references");
    let break_at = doc.find("</w:sectPr></w:pPr></w:p>").expect("section break");
    assert!(break_at < refs_at);
    // Index entries are XE fields; the index is an INDEX field with its result.
    assert!(doc.contains("<w:instrText xml:space=\"preserve\"> XE \"Photosynthesis\" </w:instrText>"));
    assert!(doc.contains(" XE \"Photosynthesis:pigments\" "));
    assert!(
        doc.contains(" INDEX \\e &quot;, &quot; \\c &quot;1&quot; ")
            || doc.contains(" INDEX \\e \", \" \\c \"1\" ")
    );
    assert!(doc.contains("<w:pStyle w:val=\"Index2\"/>"));
    assert!(docx_part(&parts, "word/styles.xml").contains("w:styleId=\"Index1\""));

    // After the references (Word's end of document), no hyphenation, decimal endnotes.
    let parts = read_stored(&render_in(
        Format::Docx,
        json!({ "endnote_place": "end_of_document", "endnote_format": "decimal" }),
        None,
    ))
    .expect("zip");
    let settings = docx_part(&parts, "word/settings.xml");
    assert!(settings.contains("<w:pos w:val=\"docEnd\"/><w:numFmt w:val=\"decimal\"/>"));
    assert!(!settings.contains("autoHyphenation"));
    assert_eq!(
        docx_part(&parts, "word/document.xml")
            .matches("<w:sectPr>")
            .count(),
        1
    );
}

#[test]
fn a_paragraph_can_refuse_hyphenation_in_docx_and_html() {
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "noHyphen": true }, "content": [t("Kept whole.")] },
        p(vec![t("Hyphenated.")]),
    ] });
    let s = settings(json!({}), Some("automatic"));
    let docx =
        read_stored(&render(&body, &s, &[], &Assets::new(), Format::Docx).expect("docx")).expect("zip");
    let doc = docx_part(&docx, "word/document.xml");
    assert_eq!(doc.matches("<w:suppressAutoHyphens/>").count(), 1);
    let html =
        String::from_utf8(render(&body, &s, &[], &Assets::new(), Format::Html).expect("html")).expect("utf8");
    assert!(html.contains("body{hyphens:auto;-webkit-hyphens:auto}") && html.contains("<html lang=\"en\">"));
    assert!(html.contains("hyphens:manual"));
    let off = String::from_utf8(
        render(
            &body,
            &settings(json!({}), None),
            &[],
            &Assets::new(),
            Format::Html,
        )
        .expect("html"),
    )
    .expect("utf8");
    assert!(!off.contains("hyphens:auto"));
}

#[test]
fn pdf_prints_endnotes_before_the_references_and_the_index_with_its_pages() {
    let pages = read_pdf(&render_in(Format::Pdf, json!({}), None));
    let text = all_text(&pages);
    assert!(
        text.contains("Endnotes"),
        "named apart from the footnotes: {text}"
    );
    let (pn, _) = find(&pages, "i. First endnote");
    let (pr, _) = find(&pages, "Harbor Press");
    assert!(pn < pr, "notes before the references");
    let (pe, _) = find(&pages, "ii. Second endnote");
    assert_eq!(pe, pn);
    // The footnote is still at the foot of its own page.
    let (pf, _) = find(&pages, "A footnote at the foot of the page.");
    let (pm, _) = find(&pages, "A footnote here.");
    assert_eq!(pf, pm);
    // The index: the pages where the entries were marked, as printed (no page restarts here,
    // so the printed number is the page's place in the file).
    let (p_stomata, _) = find(&pages, "Stomata open in daylight.");
    let (p_chloro, _) = find(&pages, "Chlorophyll is green.");
    assert!(
        p_stomata > p_chloro,
        "the long paper spreads the entries over pages"
    );
    let printed = |n: usize| n.to_string();
    let photosynthesis_line = format!("Photosynthesis, {}, {}", printed(p_chloro), printed(p_stomata));
    assert!(
        text.contains(&photosynthesis_line),
        "{photosynthesis_line} in {}",
        &text[text.find("Index").unwrap_or(0)..]
    );
    assert!(text.contains(&format!("pigments, {}", printed(p_chloro))));
    assert!(text.contains(&format!("Stomata, {}", printed(p_stomata))));
    // After the references when asked.
    let pages = read_pdf(&render_in(
        Format::Pdf,
        json!({ "endnote_place": "end_of_document" }),
        None,
    ));
    let (pn, _) = find(&pages, "i. First endnote");
    let (pr, _) = find(&pages, "Harbor Press");
    assert!(pn > pr, "notes after the references");
}

#[test]
fn html_markdown_and_text_carry_endnotes_and_the_index() {
    let html = String::from_utf8(render_in(Format::Html, json!({}), None)).expect("utf8");
    assert!(html.contains("<a href=\"#endnote-1\" id=\"endref-1\" class=\"fo-endref\">i</a>"));
    assert!(html.contains("id=\"endnote-1\""), "the note is a target");
    assert!(
        html.contains("<h2>Notes</h2>"),
        "the footnote list still ends the page"
    );
    assert!(
        html.contains(">Endnotes<"),
        "endnotes named apart when there are footnotes too"
    );
    assert!(html.contains("<nav class=\"fo-index\""));
    assert!(html.contains("<a id=\"ix-1\"></a>"), "index places are anchors");
    assert!(html.contains("href=\"#ix-1\""), "index pages link to their place");

    let md = String::from_utf8(render_in(Format::Markdown, json!({}), None)).expect("utf8");
    assert!(md.contains("<sup>i</sup>") && md.contains("i. First endnote"));
    assert!(md.contains("[^1]"), "the footnote is a Markdown footnote");
    assert!(md.contains("**Index**") && md.contains("- Chlorophyll, ") && md.contains("  - pigments, "));
    let notes_at = md.find("i. First endnote").expect("notes");
    let refs_at = md.find("Harbor Press").expect("refs");
    assert!(notes_at < refs_at);

    let txt = String::from_utf8(render_in(Format::Text, json!({}), None)).expect("utf8");
    assert!(txt.contains("[i]") && txt.contains("[ii]") && txt.contains("[1]"));
    assert!(txt.contains("ii. Second endnote") && txt.contains("\nIndex\nChlorophyll, "));
}

//! PDF hyphenation with Liang patterns, index letter headings / two columns / "See" references /
//! page ranges, and endnotes at the end of each section (ADR-0076).

use serde_json::{json, Value};

use super::*;
use crate::tests::{all_text, docx_part, find, read_pdf};
use crate::zip::read_stored;

fn t(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}
fn p(content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "content": content })
}
fn doc(content: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": content })
}
fn settings(layout: Value) -> Settings {
    let mut l = json!({ "page": {}, "styles": {} });
    if let (Some(o), Some(extra)) = (l.as_object_mut(), layout.as_object()) {
        for (k, v) in extra {
            o.insert(k.clone(), v.clone());
        }
    }
    Settings::from_json(&json!({ "style": "apa7", "title": "Leaves", "author": "Sam Lee", "layout": l }))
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

const LONG: &str = "Interdisciplinary characterization of photosynthetic microorganisms demonstrates \
    extraordinary environmental responsiveness, considerable unpredictability and remarkable \
    adaptability under fluctuating illumination, temperature and nutrient availability. ";

fn lines_of(body: &Value, s: &Settings) -> Vec<String> {
    let d = model::build(body, s, &[source()]).expect("model");
    pdf::laid_out_lines(&d, &Assets::new())
}

fn hyphenated(lines: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for w in lines.windows(2) {
        let a = w[0].trim_end();
        if let Some(head) = a.strip_suffix('-') {
            let head = head.rsplit(' ').next().unwrap_or("").to_string();
            let tail = w[1].split(' ').next().unwrap_or("").to_string();
            out.push((head, tail));
        }
    }
    out
}

#[test]
fn pdf_hyphenates_body_text_at_the_languages_break_points() {
    let body = doc(vec![p(vec![t(&LONG.repeat(6))])]);
    let auto = lines_of(&body, &settings(json!({ "hyphenation": "automatic" })));
    let broken = hyphenated(&auto);
    if std::env::var_os("FOLIO_SHOW_LINES").is_some() {
        eprintln!("{}", auto.join("\n"));
    }
    // FOLIO_EXPORT_SAMPLES=<dir> keeps a justified, hyphenated PDF for a look by eye.
    if let Some(dir) = std::env::var_os("FOLIO_EXPORT_SAMPLES") {
        let mut s =
            settings(json!({ "hyphenation": "automatic", "styles": { "normal": { "align": "justify" } } }));
        s.style = Some("mla9".into());
        let pdf = render(&body, &s, &[], &Assets::new(), Format::Pdf).expect("pdf");
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(std::path::Path::new(&dir).join("hyphenated.pdf"), pdf);
        let idx = render(
            &index_body(2, true),
            &settings(json!({})),
            &[],
            &Assets::new(),
            Format::Pdf,
        )
        .expect("pdf");
        let _ = std::fs::write(std::path::Path::new(&dir).join("index-two-columns.pdf"), idx);
        let secs = settings(json!({ "notes": { "endnote_place": "end_of_section" } }));
        let en = render(&sections_body(), &secs, &[source()], &Assets::new(), Format::Pdf).expect("pdf");
        let _ = std::fs::write(std::path::Path::new(&dir).join("endnotes-per-section.pdf"), en);
    }
    assert!(broken.len() >= 3, "long words break at line ends: {auto:#?}");
    let us = hyphen::for_language(Some("en-US")).expect("en-US");
    for (head, tail) in &broken {
        let tail_letters: String = tail.chars().take_while(|c| c.is_alphabetic()).collect();
        let word = format!("{head}{tail_letters}");
        let at = head.chars().count();
        assert!(
            us.breaks(&word).contains(&at),
            "{head}-{tail}: {word} may not break at {at}"
        );
        assert!(at >= 2 && word.chars().count() - at >= 3);
    }
    // The broken lines are still within the column: no line is wider than the unhyphenated
    // layout allows, and the words read the same when the halves are joined.
    let joined = auto.join("\n").replace("-\n", "").replace('\n', "");
    let plain = lines_of(&body, &settings(json!({}))).join("");
    assert_eq!(
        joined.split_whitespace().collect::<Vec<_>>(),
        plain.split_whitespace().collect::<Vec<_>>()
    );
    // Without automatic hyphenation, no line ends in a hyphen.
    assert!(hyphenated(&lines_of(&body, &settings(json!({})))).is_empty());
    // Fewer lines with hyphenation (it fills each line further).
    assert!(auto.len() <= lines_of(&body, &settings(json!({}))).len());
}

#[test]
fn headings_citations_addresses_and_refusing_paragraphs_are_never_hyphenated() {
    let cite = json!({ "type": "citation", "attrs": { "citationId": "c1", "claimId": null, "evidenceIds": [], "sourceIds": ["s1"], "locator": null } });
    let mut cites = Vec::new();
    for _ in 0..40 {
        cites.push(t(" see"));
        cites.push(cite.clone());
    }
    let url = "https://example.org/characterization/environmental/responsiveness ".repeat(12);
    let body = doc(vec![
        json!({ "type": "heading", "attrs": { "level": 1 }, "content": [t(&LONG.repeat(2))] }),
        p(cites),
        p(vec![t(&url)]),
        json!({ "type": "paragraph", "attrs": { "noHyphen": true }, "content": [t(&LONG.repeat(4))] }),
    ]);
    let lines = lines_of(&body, &settings(json!({ "hyphenation": "automatic" })));
    assert!(lines.len() > 12, "everything wraps: {lines:#?}");
    let broken = hyphenated(&lines);
    assert!(broken.is_empty(), "nothing here may be hyphenated: {broken:?}");
    // The same words in an ordinary paragraph are hyphenated (the setting is on).
    let body = doc(vec![p(vec![t(&LONG.repeat(4))])]);
    assert!(!hyphenated(&lines_of(&body, &settings(json!({ "hyphenation": "automatic" })))).is_empty());
}

#[test]
fn spanish_papers_use_spanish_patterns_and_other_languages_are_not_hyphenated() {
    let es = "La caracterización interdisciplinaria de microorganismos fotosintéticos demuestra \
        extraordinaria sensibilidad ambiental, considerable imprevisibilidad y notable \
        adaptabilidad bajo iluminación fluctuante. "
        .repeat(6);
    let body = doc(vec![p(vec![t(&es)])]);
    let lines = lines_of(
        &body,
        &settings(json!({ "hyphenation": "automatic", "language": "es" })),
    );
    let broken = hyphenated(&lines);
    assert!(broken.len() >= 2, "{lines:#?}");
    let sp = hyphen::for_language(Some("es")).expect("es");
    for (head, tail) in &broken {
        let tail_letters: String = tail.chars().take_while(|c| c.is_alphabetic()).collect();
        let word = format!("{head}{tail_letters}");
        assert!(sp.breaks(&word).contains(&head.chars().count()), "{head}-{tail}");
    }
    // A language Folio has no patterns for: words wrap whole.
    let lines = lines_of(
        &body,
        &settings(json!({ "hyphenation": "automatic", "language": "fr" })),
    );
    assert!(hyphenated(&lines).is_empty());
    // The DOCX and HTML carry the language (Word and the browser hyphenate in it).
    let s = settings(json!({ "hyphenation": "automatic", "language": "es" }));
    let parts =
        read_stored(&render(&body, &s, &[], &Assets::new(), Format::Docx).expect("docx")).expect("zip");
    assert!(docx_part(&parts, "word/styles.xml").contains("<w:lang w:val=\"es\"/>"));
    let html =
        String::from_utf8(render(&body, &s, &[], &Assets::new(), Format::Html).expect("html")).expect("utf8");
    assert!(html.contains("<html lang=\"es\">"));
}

fn entry(term: &str, see: Option<&str>) -> Value {
    json!({ "type": "indexEntry", "attrs": { "term": term, "sub": null, "see": see } })
}

const FILL: &str =
    "Plants turn the energy of light into sugars that feed nearly every food chain on land and in the sea. ";

/// Entries on pages 1–3 in a row (a range), a term on one page, a "See" entry, and the index.
fn index_body(columns: u64, letters: bool) -> Value {
    let mut content = Vec::new();
    for i in 0..3 {
        content.push(p(vec![t("Light"), entry("Light", None), t(" matters.")]));
        if i < 2 {
            content.push(json!({ "type": "pageBreak" }));
        }
    }
    content.push(p(vec![
        t("Chlorophyll"),
        entry("Chlorophyll", None),
        t(" is green. "),
        t(FILL),
    ]));
    content.push(p(vec![t("Energy"), entry("Energy", Some("Light")), t(" again.")]));
    content.push(p(vec![t("Algae"), entry("Algae", None), t(" too.")]));
    content.push(json!({ "type": "tableOfContents", "attrs": { "kind": "index", "levels": 3, "title": null, "columns": columns, "letters": letters } }));
    doc(content)
}

#[test]
fn page_ranges_join_consecutive_pages_only() {
    let p = |v: &[&str]| {
        v.iter()
            .map(|x| (x.to_string(), format!("d{x}")))
            .collect::<Vec<_>>()
    };
    let got: Vec<String> = model::page_ranges(&p(&["1", "2", "3", "5", "7", "8", "iv"]))
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    assert_eq!(got, ["1\u{2013}3", "5", "7\u{2013}8", "iv"]);
    assert_eq!(model::index_letter("Ética"), "E");
    assert_eq!(model::index_letter("3D printing"), "#");
}

#[test]
fn the_index_has_letter_headings_ranges_see_references_and_two_columns() {
    let s = settings(json!({}));
    let d = model::build(&index_body(2, true), &s, &[]).expect("model");
    // Two columns: continuous breaks around the entries, the title across the page.
    let at = d
        .blocks
        .iter()
        .position(|b| matches!(b, Block::Index(_)))
        .expect("index");
    assert!(
        matches!(d.blocks[at - 1], Block::SectionBreak(n) if d.sections[n].columns == 2 && d.sections[n].start == Start::Continuous)
    );
    assert!(matches!(d.blocks[at + 1], Block::SectionBreak(n) if d.sections[n].columns == 1));
    assert!(matches!(&d.blocks[at - 2], Block::P(p) if p.text() == "Index"));

    let pdf = read_pdf(&render(&index_body(2, true), &s, &[], &Assets::new(), Format::Pdf).expect("pdf"));
    let text = all_text(&pdf);
    let idx = &text[text.rfind("Index").expect("index title")..];
    let (first, _) = find(&pdf, "Light matters.");
    let range = format!("Light, {first}\u{2013}{}", first + 2);
    assert!(
        idx.contains(&range),
        "consecutive pages as a range ({range}): {idx}"
    );
    assert!(idx.contains("Energy. See Light"), "a See reference: {idx}");
    for l in ["A", "C", "E", "L"] {
        assert!(idx.lines().any(|x| x.trim() == l), "letter heading {l}: {idx}");
    }
    // The two columns sit side by side: "Light" (column two) is level with or above "Algae"'s
    // heading in column one, to its right.
    let (pa, ra) = find(&pdf, "Algae, ");
    let (pl, rl) = find(&pdf, &range);
    assert_eq!(pa, pl);
    assert!(rl.0 > ra.0 + 100.0, "second column to the right: {ra:?} {rl:?}");

    // Word keeps the fields: INDEX \c "2" \h "A", XE … \t "See …", and the section's columns.
    let parts =
        read_stored(&render(&index_body(2, true), &s, &[], &Assets::new(), Format::Docx).expect("docx"))
            .expect("zip");
    let x = docx_part(&parts, "word/document.xml");
    assert!(
        x.contains("INDEX \\e \", \" \\c \"2\" \\h \"A\" "),
        "{}",
        &x[x.find("INDEX").unwrap_or(0)..][..200]
    );
    assert!(x.contains("XE \"Energy\" \\t \"See Light\" "));
    assert!(x.contains("<w:cols w:num=\"2\""));
    assert!(x.contains("w:val=\"IndexHeading\""));
    assert!(
        x.contains(&format!(">{first}\u{2013}{}<", first + 2)),
        "the cached result has the range"
    );

    // One column, no headings: as before, with ranges and See.
    let d = model::build(&index_body(1, false), &s, &[]).expect("model");
    assert!(!d.sections.iter().any(|s| s.around_index));
    let md = String::from_utf8(
        render(&index_body(1, false), &s, &[], &Assets::new(), Format::Markdown).expect("md"),
    )
    .expect("utf8");
    assert!(
        md.contains("- Energy. See Light") && !md.contains("\n- L\n"),
        "{md}"
    );
    let html =
        String::from_utf8(render(&index_body(1, true), &s, &[], &Assets::new(), Format::Html).expect("html"))
            .expect("utf8");
    assert!(
        html.contains("<em>See</em>") || html.contains("font-style:italic"),
        "See in italics"
    );
    // A Spanish paper says "Véase" (in the index and in Word's XE \t text).
    let es = settings(json!({ "language": "es" }));
    let md = String::from_utf8(
        render(&index_body(1, false), &es, &[], &Assets::new(), Format::Markdown).expect("md"),
    )
    .expect("utf8");
    assert!(md.contains("- Energy. V\u{e9}ase Light"), "{md}");
    let parts =
        read_stored(&render(&index_body(1, false), &es, &[], &Assets::new(), Format::Docx).expect("docx"))
            .expect("zip");
    assert!(docx_part(&parts, "word/document.xml").contains("\\t \"V\u{e9}ase Light\""));
}

fn note(id: &str, text: &str) -> Value {
    json!({ "type": "footnote", "attrs": { "id": id, "text": text, "kind": "endnote" } })
}

fn sections_body() -> Value {
    doc(vec![
        p(vec![t("Section one text."), note("e1", "Note of section one.")]),
        p(vec![t("More of one."), note("e2", "Second note of section one.")]),
        json!({ "type": "sectionBreak", "attrs": { "kind": "nextPage", "setup": null } }),
        p(vec![t("Section two text."), note("e3", "Note of section two.")]),
        json!({ "type": "sectionBreak", "attrs": { "kind": "continuous", "setup": null } }),
        p(vec![t("Section three has none.")]),
        p(vec![
            t("A citation"),
            json!({ "type": "citation", "attrs": { "citationId": "c1", "claimId": null, "evidenceIds": [], "sourceIds": ["s1"], "locator": null } }),
        ]),
    ])
}

#[test]
fn endnotes_can_end_each_section() {
    let s = settings(json!({ "notes": { "endnote_place": "end_of_section" } }));
    let d = model::build(&sections_body(), &s, &[source()]).expect("model");
    let kinds: Vec<String> = d
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::SectionEndnotes(r) => Some(format!("notes {}..{}", r.start, r.end)),
            Block::SectionBreak(_) => Some("break".into()),
            Block::Endnotes => Some("all".into()),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        ["notes 0..2", "break", "notes 2..3", "break"],
        "a section without endnotes has none"
    );

    let pdf = read_pdf(&render(&sections_body(), &s, &[source()], &Assets::new(), Format::Pdf).expect("pdf"));
    let (p1, _) = find(&pdf, "i. Note of section one.");
    let (p2t, _) = find(&pdf, "Section two text.");
    let (p2, _) = find(&pdf, "iii. Note of section two.");
    let (pr, _) = find(&pdf, "Harbor Press");
    assert!(p1 < p2t && p2t <= p2 && p2 < pr, "{p1} {p2t} {p2} {pr}");
    let (p3, r3) = find(&pdf, "Section three has none.");
    let (_, rn) = find(&pdf, "iii. Note of section two.");
    assert_eq!(p3, p2);
    assert!(
        rn.1 > r3.1,
        "section two's notes before section three's text (continuous)"
    );

    let html = String::from_utf8(
        render(&sections_body(), &s, &[source()], &Assets::new(), Format::Html).expect("html"),
    )
    .expect("utf8");
    let a = html.find("Note of section one.").expect("n1");
    let b = html.find("Section two text.").expect("s2");
    assert!(a < b);

    let parts =
        read_stored(&render(&sections_body(), &s, &[source()], &Assets::new(), Format::Docx).expect("docx"))
            .expect("zip");
    assert!(docx_part(&parts, "word/settings.xml").contains("<w:pos w:val=\"sectEnd\"/>"));
    let x = docx_part(&parts, "word/document.xml");
    assert!(!x.contains("<w:noEndnote/>"), "every section prints its own");
    assert_eq!(
        docx_part(&parts, "word/endnotes.xml")
            .matches("<w:endnoteRef/>")
            .count(),
        3
    );
    // The last section ends before the references, so its endnotes print there.
    let refs = x.find("Harbor Press").expect("refs");
    assert!(x[..refs].matches("<w:sectPr>").count() >= 3);
}

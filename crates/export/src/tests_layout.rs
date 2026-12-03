//! Layout tools carried into every export (ADR-0047): character and paragraph formatting,
//! named styles and presets, page setup and sections, headers and footers, lists, tables, rules,
//! bookmarks, cross-references and contents lists. PDFs are read back with PDFium (words,
//! positions, page sizes, pixels); DOCX parts are unzipped and their XML checked.

use pdfium_render::prelude::*;
use serde_json::{json, Value};

use super::*;
use crate::tests::{all_text, assert_balanced, docx_part, find, pdfium_lib, read_pdf, ReadPage};

fn t(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}
fn tm(s: &str, marks: Value) -> Value {
    json!({ "type": "text", "text": s, "marks": marks })
}
fn p(content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "content": content })
}
fn pa(attrs: Value, content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "attrs": attrs, "content": content })
}
fn h(level: u8, seg: &str, text: &str) -> Value {
    json!({ "type": "heading", "attrs": { "level": level, "segmentId": seg }, "content": [t(text)] })
}
fn doc(blocks: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": blocks })
}
fn br() -> Value {
    json!({ "type": "hardBreak" })
}
fn settings(style: &str, layout: Value) -> Settings {
    Settings::from_json(
        &json!({ "style": style, "title": "Layout", "author": "Mara Jensen", "layout": layout }),
    )
}
fn pdf(body: &Value, s: &Settings) -> Vec<u8> {
    render(body, s, &[], &Assets::new(), Format::Pdf).expect("pdf")
}
fn docx(body: &Value, s: &Settings) -> Vec<(String, Vec<u8>)> {
    let parts = read_stored(&render(body, s, &[], &Assets::new(), Format::Docx).expect("docx")).expect("zip");
    for (name, b) in &parts {
        if name.ends_with(".xml") || name.ends_with(".rels") {
            assert_balanced(name, &String::from_utf8(b.clone()).expect("utf8"));
        }
    }
    parts
}
fn html(body: &Value, s: &Settings) -> String {
    String::from_utf8(render(body, s, &[], &Assets::new(), Format::Html).expect("html")).expect("utf8")
}
fn words(prefix: &str, n: usize) -> String {
    (1..=n)
        .map(|i| format!("{prefix}{i:02}"))
        .collect::<Vec<_>>()
        .join(" ")
}
/// Page sizes in points.
fn sizes(bytes: &[u8]) -> Vec<(f32, f32)> {
    let p = pdfium_lib();
    let d = p.load_pdf_from_byte_slice(bytes, None).expect("open");
    d.pages()
        .iter()
        .map(|pg| (pg.width().value, pg.height().value))
        .collect()
}
/// RGB pixels of a page at one pixel per point (y from the top).
fn pixels(bytes: &[u8], page: i32) -> (u32, Vec<u8>) {
    let p = pdfium_lib();
    let d = p.load_pdf_from_byte_slice(bytes, None).expect("open");
    let pg = d.pages().get(page).expect("page");
    let w = pg.width().value as i32;
    let img = pg
        .render_with_config(&PdfRenderConfig::new().set_target_width(w))
        .expect("render")
        .as_image()
        .expect("image")
        .to_rgb8();
    (img.width(), img.into_raw())
}
fn any_pixel(
    bytes: &[u8],
    page: usize,
    r: (f32, f32, f32, f32),
    ph: f32,
    ok: impl Fn(&[u8]) -> bool,
) -> bool {
    let (w, px) = pixels(bytes, page as i32 - 1);
    let (x0, x1) = (r.0.floor() as u32, r.2.ceil() as u32);
    let (y0, y1) = ((ph - r.3).floor().max(0.0) as u32, (ph - r.1).ceil() as u32);
    (y0..y1).any(|y| {
        (x0..x1).any(|x| {
            let i = ((y * w + x) * 3) as usize;
            px.get(i..i + 3).is_some_and(&ok)
        })
    })
}
/// Every segment containing any of the words, as (page, rect).
type Seg<'a> = (usize, (f32, f32, f32, f32), &'a str);

fn segs<'a>(pages: &'a [ReadPage], prefix: &str) -> Vec<Seg<'a>> {
    let mut out = Vec::new();
    for (i, pg) in pages.iter().enumerate() {
        for (s, r) in &pg.segments {
            if s.contains(prefix) {
                out.push((i + 1, *r, s.as_str()));
            }
        }
    }
    out
}

#[test]
fn text_formatting_reaches_docx_html_and_pdf() {
    let body = doc(vec![p(vec![
        t("Plain "),
        tm(
            "Sans",
            json!([{ "type": "textStyle", "attrs": { "fontFamily": "arial", "fontSize": 14, "color": "#c00000" } }]),
        ),
        tm(
            " lit",
            json!([{ "type": "highlight", "attrs": { "color": "#f5df9e" } }]),
        ),
        t(" H"),
        tm("2", json!([{ "type": "subscript" }])),
        t("O x"),
        tm("2", json!([{ "type": "superscript" }])),
        tm(" struck", json!([{ "type": "strike" }])),
        tm(" small caps", json!([{ "type": "smallCaps" }])),
        tm(
            " mono",
            json!([{ "type": "textStyle", "attrs": { "fontFamily": "courier", "fontSize": null, "color": null } }]),
        ),
    ])]);
    let s = settings("ieee", Value::Null);
    let parts = docx(&body, &s);
    let d = docx_part(&parts, "word/document.xml");
    for want in [
        "<w:rFonts w:ascii=\"Arial\"",
        "<w:sz w:val=\"28\"/>",
        "<w:color w:val=\"C00000\"/>",
        "w:fill=\"F5DF9E\"",
        "<w:vertAlign w:val=\"subscript\"/>",
        "<w:vertAlign w:val=\"superscript\"/>",
        "<w:strike/>",
        "<w:smallCaps/>",
        "<w:rFonts w:ascii=\"Courier New\"",
    ] {
        assert!(d.contains(want), "{want}");
    }
    let hm = html(&body, &s);
    for want in [
        "font-family:Arial",
        "font-size:14pt",
        "color:#c00000",
        "background:#f5df9e",
        "<sub>2</sub>",
        "<sup>2</sup>",
        "<s> struck</s>",
        "font-variant:small-caps",
    ] {
        assert!(hm.contains(want), "{want}");
    }
    let bytes = pdf(&body, &s);
    let raw = String::from_utf8_lossy(&bytes);
    assert!(raw.contains("+LiberationSans-Regular") && raw.contains("+LiberationMono-Regular"));
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    assert!(
        text.contains("SMALL CAPS"),
        "small capitals are set as capitals: {text}"
    );
    let ph = sizes(&bytes)[0].1;
    let (pg, sans) = find(&pages, "Sans");
    let plain = find(&pages, "Plain").1;
    assert!(
        sans.3 - sans.1 > (plain.3 - plain.1) * 1.1,
        "14 pt text is taller than 12 pt: {sans:?} vs {plain:?}"
    );
    assert!(
        any_pixel(&bytes, pg, sans, ph, |c| c[0] > 150 && c[1] < 90 && c[2] < 90),
        "red text"
    );
    let (pg, lit) = find(&pages, " lit");
    assert!(
        any_pixel(&bytes, pg, lit, ph, |c| c[0] > 235
            && (200..235).contains(&c[1])
            && (130..185).contains(&c[2])),
        "highlight behind the words"
    );
    // Subscript sits below the baseline, superscript above.
    let base = find(&pages, "Plain").1;
    let segs: Vec<_> = pages[0]
        .segments
        .iter()
        .filter(|(t, _)| t.trim() == "2")
        .collect();
    assert_eq!(segs.len(), 2, "{:?}", pages[0].segments);
    assert!(
        segs[0].1 .1 < base.1,
        "subscript lower: {:?} vs {base:?}",
        segs[0].1
    );
    assert!(
        segs[1].1 .3 > base.3 - 1.0,
        "superscript higher: {:?} vs {base:?}",
        segs[1].1
    );
}

#[test]
fn paragraphs_align_space_and_indent_in_every_format() {
    let body = doc(vec![
        pa(
            json!({ "textAlign": "center", "indentFirst": 0 }),
            vec![t("Centred line")],
        ),
        pa(
            json!({ "textAlign": "right", "indentFirst": 0 }),
            vec![t("Right line")],
        ),
        pa(
            json!({ "textAlign": "justify", "indentFirst": 0 }),
            vec![t(&words("J", 70))],
        ),
        pa(
            json!({ "indentLeft": 72, "indentRight": 72, "indentFirst": 0 }),
            vec![t(&words("K", 40))],
        ),
        pa(
            json!({ "indentLeft": 36, "indentFirst": -36 }),
            vec![t(&words("H", 40))],
        ),
        pa(
            json!({ "lineHeight": 1, "indentFirst": 0 }),
            vec![t("S1"), br(), t("S2"), br(), t("S3")],
        ),
        pa(json!({ "spaceBefore": 36, "lineHeight": 1 }), vec![t("AFTER")]),
        pa(json!({ "tabs": [216], "indentFirst": 0 }), vec![t("Tab\tStop")]),
    ]);
    let s = settings("ieee", Value::Null);
    let bytes = pdf(&body, &s);
    let pages = read_pdf(&bytes);
    let (_, c) = find(&pages, "Centred line");
    assert!(((c.0 + c.2) / 2.0 - 306.0).abs() < 2.0, "centred: {c:?}");
    let (_, r) = find(&pages, "Right line");
    assert!((r.2 - 540.0).abs() < 2.0, "flush right: {r:?}");
    // Justified: every line but the last ends at the right margin.
    let mut lines: Vec<(f32, f32)> = Vec::new(); // (bottom, right)
    for (_, r, _) in segs(&pages, "J").into_iter().filter(|s| !s.2.contains("Jensen")) {
        match lines.iter_mut().find(|l| (l.0 - r.1).abs() < 2.0) {
            Some(l) => l.1 = l.1.max(r.2),
            None => lines.push((r.1, r.2)),
        }
    }
    assert!(lines.len() >= 3, "{lines:?}");
    for l in &lines[..lines.len() - 1] {
        // (PDFium's bounds include the line's trailing space, 3 pt in Times 12.)
        assert!(
            l.1 > 538.0 && l.1 < 544.0,
            "justified line ends at the margin: {lines:?}"
        );
    }
    assert!(
        lines.last().is_some_and(|l| l.1 < 530.0),
        "the last line is not stretched"
    );
    for (_, r, _) in segs(&pages, "K") {
        assert!(r.0 >= 143.0 && r.2 <= 469.0, "left and right indents: {r:?}");
    }
    let hs = segs(&pages, "H0");
    assert!(
        (hs[0].1 .0 - 72.0).abs() < 2.0 && hs.iter().skip(1).all(|(_, r, _)| (r.0 - 108.0).abs() < 2.0),
        "hanging: {hs:?}"
    );
    let (_, s1) = find(&pages, "S1");
    let (_, s2) = find(&pages, "S2");
    assert!(
        ((s1.1 - s2.1) - 13.8).abs() < 0.8,
        "single spacing is 1.15 × 12 pt: {}",
        s1.1 - s2.1
    );
    let (_, s3) = find(&pages, "S3");
    let (_, a) = find(&pages, "AFTER");
    assert!(
        ((s3.1 - a.1) - (13.8 + 36.0)).abs() < 1.0,
        "36 pt before: {}",
        s3.1 - a.1
    );
    let (_, stop) = find(&pages, "Stop");
    assert!(
        (stop.0 - (72.0 + 216.0)).abs() < 2.0,
        "tab stop at 3 in: {stop:?}"
    );

    let d = docx_part(&docx(&body, &s), "word/document.xml");
    for want in [
        "<w:jc w:val=\"center\"/>",
        "<w:jc w:val=\"right\"/>",
        "<w:jc w:val=\"both\"/>",
        "<w:ind w:left=\"1440\" w:right=\"1440\" w:firstLine=\"0\"/>",
        "<w:ind w:left=\"720\" w:hanging=\"720\"/>",
        "<w:spacing w:line=\"240\" w:lineRule=\"auto\"/>",
        "w:before=\"720\"",
        "<w:tab w:val=\"left\" w:pos=\"4320\"/>",
        "<w:tab/>",
    ] {
        assert!(d.contains(want), "{want}");
    }
    let hm = html(&body, &s);
    assert!(
        hm.contains("text-align:justify")
            && hm.contains("margin-left:72pt")
            && hm.contains("text-indent:-36pt")
    );
}

/// Pages of the given words in a paper of `fillers` one-line paragraphs, then `tail`.
fn pages_of(fillers: usize, tail: Vec<Value>, look: &[&str]) -> Vec<usize> {
    let mut blocks: Vec<Value> = (0..fillers).map(|i| p(vec![t(&format!("Filler {i}"))])).collect();
    blocks.extend(tail);
    let pages = read_pdf(&pdf(&doc(blocks), &settings("ieee", Value::Null)));
    look.iter().map(|w| find(&pages, w).0).collect()
}

#[test]
fn keep_with_next_widows_orphans_and_page_break_before_are_honoured() {
    let lines = |widow: bool| {
        vec![pa(
            json!({ "widowControl": widow }),
            vec![t("Lone1"), br(), t("Lone2"), br(), t("Lone3"), br(), t("Lone4")],
        )]
    };
    let mut split_without = false;
    for k in 18..30 {
        let w = pages_of(k, lines(true), &["Lone1", "Lone2", "Lone3", "Lone4"]);
        assert_eq!(w[0], w[1], "no orphan with {k} fillers: {w:?}");
        assert_eq!(w[2], w[3], "no widow with {k} fillers: {w:?}");
        let n = pages_of(k, lines(false), &["Lone1", "Lone2", "Lone3", "Lone4"]);
        split_without |= n[0] != n[1] || n[2] != n[3];
    }
    assert!(
        split_without,
        "without widow control a line is left alone somewhere"
    );

    let tail = |keep: bool| {
        vec![
            json!({ "type": "heading", "attrs": { "level": 2, "keepNext": keep }, "content": [t("Kept heading")] }),
            p(vec![t("NextLine")]),
        ]
    };
    let mut apart = false;
    for k in 18..30 {
        let w = pages_of(k, tail(true), &["Kept heading", "NextLine"]);
        assert_eq!(w[0], w[1], "heading stays with what follows ({k} fillers)");
        let n = pages_of(k, tail(false), &["Kept heading", "NextLine"]);
        apart |= n[0] != n[1];
    }
    assert!(apart, "keep-with-next switched off lets them part");

    // Keep lines together: a five-line paragraph is never split.
    let five = vec![pa(
        json!({ "keepLines": true, "widowControl": false }),
        vec![
            t("Five1"),
            br(),
            t("Five2"),
            br(),
            t("Five3"),
            br(),
            t("Five4"),
            br(),
            t("Five5"),
        ],
    )];
    for k in 20..28 {
        let w = pages_of(k, five.clone(), &["Five1", "Five5"]);
        assert_eq!(w[0], w[1], "kept together ({k} fillers)");
    }
    let w = pages_of(
        1,
        vec![pa(json!({ "pageBreakBefore": true }), vec![t("Fresh page")])],
        &["Filler 0", "Fresh page"],
    );
    assert_eq!(w[1], w[0] + 1, "page break before");
}

#[test]
fn named_styles_change_per_paper_and_presets_set_them() {
    let body = doc(vec![
        h(1, "h1", "Method"),
        pa(json!({ "styleId": "abstract" }), vec![t("Abstract words")]),
        p(vec![t("Body words")]),
    ]);
    let layout = json!({ "styles": {
        "normal": { "font": "arial", "size": 11, "line_spacing": 1.5 },
        "heading1": { "color": "#7a2418", "size": 16, "align": "left" },
        "abstract": { "italic": true }
    } });
    let s = settings("apa7", layout);
    let parts = docx(&body, &s);
    let st = docx_part(&parts, "word/styles.xml");
    let normal = &st[st.find("w:styleId=\"Normal\"").expect("normal")..];
    let normal = &normal[..normal.find("</w:style>").expect("end")];
    assert!(
        normal.contains("w:ascii=\"Arial\"")
            && normal.contains("<w:sz w:val=\"22\"/>")
            && normal.contains("w:line=\"360\""),
        "{normal}"
    );
    let h1 = &st[st.find("w:styleId=\"Heading1\"").expect("h1")..];
    let h1 = &h1[..h1.find("</w:style>").expect("end")];
    assert!(
        h1.contains("<w:color w:val=\"7A2418\"/>")
            && h1.contains("<w:sz w:val=\"32\"/>")
            && h1.contains("<w:jc w:val=\"left\"/>"),
        "{h1}"
    );
    assert!(docx_part(&parts, "word/document.xml").contains("<w:pStyle w:val=\"Abstract\"/>"));
    let bytes = pdf(&body, &s);
    let pages = read_pdf(&bytes);
    let (_, m) = find(&pages, "Method");
    assert!((m.0 - 72.0).abs() < 2.0, "heading 1 now flush left: {m:?}");
    assert!(
        String::from_utf8_lossy(&bytes).contains("+LiberationSans-Italic"),
        "abstract italic in Arial"
    );
    // Without the changes the same paper is APA's: Heading 1 centred, Times.
    let plain = read_pdf(&pdf(&body, &settings("apa7", Value::Null)));
    let (_, m) = find(&plain, "Method");
    assert!(((m.0 + m.2) / 2.0 - 306.0).abs() < 2.0, "{m:?}");

    // IEEE's conference preset: two columns of 10 pt text.
    let long: Vec<Value> = (0..30)
        .map(|i| p(vec![t(&format!("{} ", words(&format!("C{i}x"), 25)))]))
        .collect();
    let conf = settings(
        "ieee",
        serde_json::to_value(csm::layout::ieee_conference()).expect("json"),
    );
    let bytes = pdf(&doc(long.clone()), &conf);
    let pages = read_pdf(&bytes);
    let right_col = pages[0].segments.iter().filter(|(_, r)| r.0 > 310.0).count();
    let across = pages[0]
        .segments
        .iter()
        .filter(|(_, r)| r.0 < 290.0 && r.2 > 320.0)
        .count();
    assert!(
        right_col > 10 && across == 0,
        "two columns: {right_col} right, {across} across"
    );
    assert!(docx_part(&docx(&doc(long), &conf), "word/document.xml")
        .contains("<w:cols w:num=\"2\" w:space=\"360\"/>"));
}

#[test]
fn page_setup_sections_headers_footers_and_page_numbers() {
    let mut blocks: Vec<Value> = (0..3)
        .map(|i| p(vec![t(&words(&format!("P{i}w"), 160))]))
        .collect();
    blocks.push(
        json!({ "type": "sectionBreak", "attrs": { "segmentId": "sb1", "kind": "nextPage", "setup": {
        "orientation": "landscape", "page_number_format": "decimal", "page_number_start": 1, "columns": 2,
        "different_first_page": false, "different_odd_even": false, "mirror_margins": false,
        "header": { "left": "", "center": "", "right": "S2 {page}" }, "line_numbers": false } } }),
    );
    blocks.push(p(vec![t(&words("Q", 120))]));
    blocks.push(json!({ "type": "sectionBreak", "attrs": { "segmentId": "sb2", "kind": "continuous", "setup": { "columns": 1 } } }));
    blocks.push(p(vec![t("After continuous")]));
    let layout = json!({ "page": {
        "size": "a4", "margin_left": 90, "mirror_margins": true,
        "header": { "left": "{title}", "center": "", "right": "Page {page} of {pages}" },
        "footer": { "left": "", "center": "{author}", "right": "" },
        "even_footer": { "left": "", "center": "{author}", "right": "" },
        "different_first_page": true, "first_header": { "left": "", "center": "", "right": "First" },
        "different_odd_even": true, "even_header": { "left": "Even {page}", "center": "", "right": "" },
        "page_number_format": "lower_roman", "line_numbers": true
    } });
    let s = settings("ieee", layout);
    let bytes = pdf(&doc(blocks.clone()), &s);
    let pages = read_pdf(&bytes);
    let sz = sizes(&bytes);
    assert!(
        (sz[0].0 - 595.28).abs() < 0.5 && (sz[0].1 - 841.89).abs() < 0.5,
        "A4: {:?}",
        sz[0]
    );
    let first_s2 = (0..pages.len())
        .find(|&i| pages[i].text.contains("S2 1"))
        .expect("section 2");
    assert!(first_s2 >= 2, "section one runs over several pages");
    assert!(sz[first_s2].0 > sz[first_s2].1, "landscape: {:?}", sz[first_s2]);
    assert!(
        pages[0].text.contains("First") && !pages[0].text.contains("Page i of"),
        "first page header"
    );
    assert!(
        pages[1].text.contains("Even ii"),
        "even page header: {}",
        pages[1].text
    );
    let total = pages.len();
    if first_s2 > 2 {
        assert!(
            pages[2].text.contains("Layout") && pages[2].text.contains(&format!("Page iii of {total}")),
            "{}",
            pages[2].text
        );
    }
    // The footer on every page but the first (a different first page with no footer of its own).
    for (i, p) in pages.iter().enumerate().take(first_s2).skip(1) {
        assert!(
            p.text.contains("Mara Jensen"),
            "footer on page {}: {}",
            i + 1,
            p.text
        );
    }
    let fr = segs(&pages, "Mara Jensen")
        .into_iter()
        .find(|s| s.0 == 2)
        .expect("footer on page 2")
        .1;
    assert!(fr.1 < 50.0, "footer at the foot: {fr:?}");
    // Mirror margins: odd pages have the 90 pt inside margin on the left, even pages on the right.
    let left_of = |pg: usize, prefix: &str| {
        segs(&pages, prefix)
            .iter()
            .filter(|(p, _, _)| *p == pg)
            .map(|(_, r, _)| r.0)
            .fold(f32::MAX, f32::min)
    };
    assert!(
        (left_of(1, "P0w") - 90.0).abs() < 2.0,
        "odd page: {}",
        left_of(1, "P0w")
    );
    let p2 = if segs(&pages, "P0w").iter().any(|s| s.0 == 2) {
        "P0w"
    } else {
        "P1w"
    };
    assert!(
        (left_of(2, p2) - 72.0).abs() < 2.0,
        "even page: {}",
        left_of(2, p2)
    );
    // Line numbers in the margin of section one.
    assert!(
        pages[0]
            .segments
            .iter()
            .any(|(t, r)| t.trim() == "1" && r.2 < 85.0),
        "line numbers"
    );
    // Section two: two columns; the continuous section after it on the same page, below.
    let w2 = sz[first_s2].0;
    assert!(
        segs(&pages, "Q")
            .iter()
            .any(|(pg, r, _)| *pg == first_s2 + 1 && r.0 > w2 / 2.0),
        "second column used"
    );
    let (qp, _) = segs(&pages, "Q").last().map(|x| (x.0, x.1)).expect("q");
    let (ap, ar) = find(&pages, "After continuous");
    assert_eq!(ap, qp, "continuous section on the same page");
    let lowest_q = segs(&pages, "Q")
        .iter()
        .filter(|x| x.0 == qp)
        .map(|x| x.1 .1)
        .fold(f32::MAX, f32::min);
    assert!(ar.3 < lowest_q, "below the balanced columns");
    let ph = sz[ap - 1].1;
    assert!(
        lowest_q > ph / 3.0,
        "the columns were balanced, not one column filled: {lowest_q}"
    );

    let parts = docx(&doc(blocks), &s);
    let d = docx_part(&parts, "word/document.xml");
    assert_eq!(d.matches("<w:sectPr>").count(), 3);
    for want in [
        "<w:pgSz w:w=\"11906\" w:h=\"16838\"/>",
        "w:orient=\"landscape\"",
        "<w:pgNumType w:fmt=\"lowerRoman\"/>",
        "<w:pgNumType w:fmt=\"decimal\" w:start=\"1\"/>",
        "<w:type w:val=\"continuous\"/>",
        "<w:titlePg/>",
        "<w:lnNumType w:countBy=\"1\"",
        "<w:cols w:num=\"2\"",
        "w:left=\"1800\"",
        "<w:headerReference w:type=\"even\"",
    ] {
        assert!(d.contains(want), "{want}");
    }
    let settings_xml = docx_part(&parts, "word/settings.xml");
    assert!(settings_xml.contains("<w:mirrorMargins/>") && settings_xml.contains("<w:evenAndOddHeaders/>"));
    let h1 = docx_part(&parts, "word/header1.xml");
    assert!(
        h1.contains(" PAGE ") && h1.contains(" NUMPAGES ") && h1.contains("Layout"),
        "{h1}"
    );
    assert!(parts
        .iter()
        .any(|(n, b)| n.starts_with("word/footer") && String::from_utf8_lossy(b).contains("Mara Jensen")));
}

#[test]
fn lists_take_their_marker_style_and_continue_numbering() {
    let item = |s: &str| json!({ "type": "listItem", "content": [p(vec![t(s)])] });
    let body = doc(vec![
        json!({ "type": "orderedList", "attrs": { "listStyle": "upperRoman" }, "content": [item("RomanA"), item("RomanB"), item("RomanC")] }),
        json!({ "type": "orderedList", "attrs": { "listStyle": "lowerAlphaParen" }, "content": [item("AlphaA"), item("AlphaB")] }),
        p(vec![t("Between")]),
        json!({ "type": "orderedList", "attrs": { "listStyle": "lowerAlphaParen", "continueNumbering": true }, "content": [item("AlphaC")] }),
        json!({ "type": "bulletList", "attrs": { "listStyle": "square" }, "content": [item("Squared")] }),
        json!({ "type": "orderedList", "attrs": { "listStyle": "outline" }, "content": [
            json!({ "type": "listItem", "content": [p(vec![t("Outer")]),
                json!({ "type": "orderedList", "attrs": { "listStyle": "outline" }, "content": [item("Inner")] })] })] }),
    ]);
    let s = settings("ieee", Value::Null);
    let text = all_text(&read_pdf(&pdf(&body, &s)));
    for want in ["III.", "a)", "b)", "c)", "\u{25AA}", "1.1."] {
        assert!(text.contains(want), "{want:?} in {text}");
    }
    let parts = docx(&body, &s);
    let num = docx_part(&parts, "word/numbering.xml");
    assert!(num.contains("<w:numFmt w:val=\"upperRoman\"/><w:lvlText w:val=\"%1.\"/>"));
    assert!(num.contains("<w:numFmt w:val=\"lowerLetter\"/><w:lvlText w:val=\"%1)\"/>"));
    assert!(num.contains("<w:lvlText w:val=\"%1.%2.\"/>"), "outline numbering");
    let d = docx_part(&parts, "word/document.xml");
    let id_of = |w: &str| {
        let i = d.find(w).expect(w);
        let s = &d[d[..i].rfind("<w:numId").expect("numId")..i];
        s[s.find('"').expect("q") + 1..]
            .split('"')
            .next()
            .expect("id")
            .to_string()
    };
    assert_eq!(
        id_of("AlphaC"),
        id_of("AlphaA"),
        "the continued list shares its numbering"
    );
    assert_ne!(id_of("RomanA"), id_of("AlphaA"));
}

#[test]
fn tables_have_widths_spans_shading_borders_captions_and_repeated_headers() {
    let cell = |kind: &str, text: &str, attrs: Value| json!({ "type": kind, "attrs": attrs, "content": [p(vec![t(text)])] });
    let mut rows = vec![json!({ "type": "tableRow", "content": [
        cell("tableHeader", "Year", json!({ "colwidth": [200], "background": "#cde0f3" })),
        cell("tableHeader", "Count", json!({ "colwidth": [100], "align": "center" })),
    ] })];
    rows.push(json!({ "type": "tableRow", "content": [cell("tableCell", "Spanning both", json!({ "colspan": 2 }))] }));
    rows.push(json!({ "type": "tableRow", "content": [cell("tableCell", "Tall", json!({ "rowspan": 2 })), cell("tableCell", "R3", json!({}))] }));
    rows.push(json!({ "type": "tableRow", "content": [cell("tableCell", "R4", json!({}))] }));
    for i in 0..50 {
        rows.push(json!({ "type": "tableRow", "content": [cell("tableCell", &format!("Y{i}"), json!({})), cell("tableCell", &format!("{i}"), json!({}))] }));
    }
    let body = doc(vec![
        json!({ "type": "table", "attrs": { "segmentId": "tb", "borders": "all", "repeatHeader": true, "tableTitle": "Incidents by year" }, "content": rows }),
    ]);
    let s = settings("apa7", Value::Null);
    let bytes = pdf(&body, &s);
    let pages = read_pdf(&bytes);
    let (tp, tl) = find(&pages, "Table 1");
    let (_, title) = find(&pages, "Incidents by year");
    let (yp, year) = find(&pages, "Year");
    assert!(
        tp == yp && tl.1 > title.1 && title.1 > year.3,
        "label, title, then the table"
    );
    let header_pages: Vec<usize> = segs(&pages, "Year").iter().map(|x| x.0).collect();
    assert!(
        header_pages.len() >= 2 && header_pages.windows(2).all(|w| w[0] < w[1]),
        "header repeated on each page: {header_pages:?}"
    );
    let (_, count) = find(&pages, "Count");
    assert!(
        count.0 > 72.0 + 468.0 * 2.0 / 3.0 - 2.0,
        "first column two thirds wide: {count:?}"
    );
    let (_, span) = find(&pages, "Spanning both");
    assert!(span.0 < 100.0, "{span:?}");
    let ph = sizes(&bytes)[0].1;
    let (yp, yr) = find(&pages, "Year");
    let shade = (yr.0 - 3.0, yr.1 - 3.0, yr.0 - 1.0, yr.3);
    assert!(
        any_pixel(&bytes, yp, shade, ph, |c| c[2] > 230 && c[0] < 215 && c[0] > 190),
        "shaded cell"
    );
    let (_, tall) = find(&pages, "Tall");
    let (_, r4) = find(&pages, "R4");
    assert!(
        r4.0 > tall.2 && r4.3 < tall.1,
        "R4 sits right of the tall cell, below its top line"
    );

    let parts = docx(&body, &s);
    let d = docx_part(&parts, "word/document.xml");
    for want in [
        "<w:gridCol w:w=\"6240\"/><w:gridCol w:w=\"3120\"/>",
        "<w:gridSpan w:val=\"2\"/>",
        "<w:vMerge w:val=\"restart\"/>",
        "<w:vMerge/>",
        "w:fill=\"CDE0F3\"",
        "<w:tblHeader/>",
        "<w:insideV w:val=\"single\"",
        "<w:jc w:val=\"center\"/>",
        ">Table 1<",
        "Incidents by year",
    ] {
        assert!(d.contains(want), "{want}");
    }
    let hm = html(&body, &s);
    assert!(
        hm.contains("colspan=\"2\"")
            && hm.contains("rowspan=\"2\"")
            && hm.contains("background:#cde0f3")
            && hm.contains("class=\"all\"")
    );
}

#[test]
fn contents_cross_references_bookmarks_rules_and_internal_links() {
    let fig = json!({ "type": "image", "attrs": { "segmentId": "fig", "assetId": "none", "alt": "Chart", "figure": true, "figureTitle": "Chart of blame" } });
    let body = doc(vec![
        json!({ "type": "tableOfContents", "attrs": { "segmentId": "toc", "kind": "contents", "levels": 2 } }),
        json!({ "type": "tableOfContents", "attrs": { "segmentId": "lof", "kind": "figures" } }),
        json!({ "type": "tableOfContents", "attrs": { "segmentId": "lot", "kind": "tables", "title": "Tables" } }),
        h(1, "hA", "Alpha"),
        h(2, "hB", "Beta"),
        h(3, "hC", "Deep heading"),
        p(vec![
            t("See "),
            json!({ "type": "crossRef", "attrs": { "targetId": "tT", "show": "label" } }),
            t(", "),
            json!({ "type": "crossRef", "attrs": { "targetId": "fig", "show": "label" } }),
            t(", the section on page "),
            json!({ "type": "crossRef", "attrs": { "targetId": "hG", "show": "page" } }),
            t(" and "),
            json!({ "type": "crossRef", "attrs": { "targetId": "tT", "show": "text" } }),
            t(" and "),
            tm(
                "the marked place",
                json!([{ "type": "link", "attrs": { "href": "#mark-one" } }]),
            ),
            t("."),
        ]),
        json!({ "type": "horizontalRule", "attrs": { "segmentId": "hr" } }),
        json!({ "type": "pageBreak" }),
        h(1, "hG", "Gamma"),
        pa(
            json!({ "segmentId": "bm", "bookmark": "mark-one" }),
            vec![t("Marked passage")],
        ),
        json!({ "type": "table", "attrs": { "segmentId": "tT", "tableTitle": "Counts" }, "content": [
            { "type": "tableRow", "content": [{ "type": "tableCell", "content": [p(vec![t("cell")])] }] }] }),
        fig,
    ]);
    let s = settings("apa7", Value::Null);
    let bytes = pdf(&body, &s);
    let pages = read_pdf(&bytes);
    let text = all_text(&pages);
    let gamma_page = segs(&pages, "Gamma").last().expect("heading").0;
    let alpha_page = segs(&pages, "Alpha").last().expect("heading").0;
    // Contents: each entry ends with its heading's page; level 3 is left out.
    let toc_line = |w: &str| {
        text.lines()
            .find(|l| l.contains(w) && l.contains(". ."))
            .unwrap_or_else(|| panic!("{w} entry in {text}"))
            .to_string()
    };
    assert!(
        toc_line("Gamma").trim_end().ends_with(&gamma_page.to_string()),
        "{}",
        toc_line("Gamma")
    );
    assert!(toc_line("Alpha").trim_end().ends_with(&alpha_page.to_string()));
    assert!(
        !text
            .lines()
            .any(|l| l.contains("Deep heading") && l.contains(". .")),
        "levels 1–2 only"
    );
    assert!(text.contains("List of Figures") && toc_line("Figure 1. Chart of blame").contains("Figure 1"));
    assert!(toc_line("Table 1. Counts").contains("Counts"));
    assert!(
        text.contains("See Table 1, Figure 1, the section on page"),
        "{text}"
    );
    assert!(
        text.contains(&format!("page {gamma_page} and Counts")),
        "page reference: {text}"
    );
    let raw = String::from_utf8_lossy(&bytes);
    assert!(
        raw.contains("/Dests") && raw.contains("/Dest (hG)") && raw.contains("/Dest (bm)"),
        "internal links"
    );

    let parts = docx(&body, &s);
    let d = docx_part(&parts, "word/document.xml");
    for want in [
        "TOC \\o \"1-2\" \\h \\z \\u",
        "PAGEREF hG \\h",
        "<w:bookmarkStart w:id=",
        "w:name=\"hG\"",
        "w:name=\"mark-one\"",
        "<w:hyperlink w:anchor=\"bm\"",
        "<w:hyperlink w:anchor=\"tT\"",
        "<w:pBdr><w:bottom",
        "<w:pStyle w:val=\"TOC1\"/>",
        "<w:tab w:val=\"right\" w:leader=\"dot\"",
    ] {
        assert!(d.contains(want), "{want}");
    }
    assert_eq!(
        d.matches("<w:bookmarkStart").count(),
        d.matches("<w:bookmarkEnd").count()
    );
    let hm = html(&body, &s);
    assert!(
        hm.contains("<nav class=\"toc\">")
            && hm.contains("href=\"#hG\"")
            && hm.contains("<hr>")
            && hm.contains("id=\"mark-one\"")
    );
    let md = String::from_utf8(render(&body, &s, &[], &Assets::new(), Format::Markdown).expect("md"))
        .expect("utf8");
    assert!(
        md.contains("- [Alpha](#hA)") && md.contains("[Table 1](#tT)"),
        "{md}"
    );
    // Same paper, same bytes.
    assert_eq!(bytes, pdf(&body, &s));
}

/// Writes a sample paper with every layout tool to `$FOLIO_LAYOUT_SAMPLE.{pdf,docx,html}` for a
/// look by eye (run with `--ignored`).
#[test]
#[ignore]
fn write_layout_sample() {
    let Ok(base) = std::env::var("FOLIO_LAYOUT_SAMPLE") else {
        return;
    };
    let item = |s: &str| json!({ "type": "listItem", "content": [p(vec![t(s)])] });
    let cell = |kind: &str, text: &str, attrs: Value| json!({ "type": kind, "attrs": attrs, "content": [p(vec![t(text)])] });
    let mut blocks = vec![
        json!({ "type": "tableOfContents", "attrs": { "segmentId": "toc", "kind": "contents", "levels": 2 } }),
        json!({ "type": "tableOfContents", "attrs": { "segmentId": "lot", "kind": "tables" } }),
        json!({ "type": "pageBreak" }),
        h(1, "hA", "Introduction"),
        pa(
            json!({ "textAlign": "justify" }),
            vec![
                t("Justified text with "),
                tm("bold", json!([{ "type": "bold" }])),
                t(", "),
                tm(
                    "Arial in red",
                    json!([{ "type": "textStyle", "attrs": { "fontFamily": "arial", "color": "#c00000" } }]),
                ),
                t(", "),
                tm(
                    "highlighted words",
                    json!([{ "type": "highlight", "attrs": { "color": "#f5df9e" } }]),
                ),
                t(", H"),
                tm("2", json!([{ "type": "subscript" }])),
                t("O, E = mc"),
                tm("2", json!([{ "type": "superscript" }])),
                t(", "),
                tm("struck", json!([{ "type": "strike" }])),
                t(", "),
                tm("Small Caps", json!([{ "type": "smallCaps" }])),
                t(". See "),
                json!({ "type": "crossRef", "attrs": { "targetId": "tT", "show": "labelPage" } }),
                t(&format!(
                    ". {}",
                    "Words fill the line so justification shows across the measure. ".repeat(6)
                )),
            ],
        ),
        h(2, "hB", "Lists"),
        json!({ "type": "orderedList", "attrs": { "listStyle": "upperRoman" }, "content": [item("First point"), item("Second point")] }),
        json!({ "type": "bulletList", "attrs": { "listStyle": "square" }, "content": [item("A square bullet")] }),
        json!({ "type": "horizontalRule", "attrs": { "segmentId": "hr" } }),
        h(2, "hC", "A table"),
        json!({ "type": "table", "attrs": { "segmentId": "tT", "borders": "all", "tableTitle": "Incidents by year" }, "content": [
            { "type": "tableRow", "content": [cell("tableHeader", "Year", json!({ "colwidth": [200], "background": "#cde0f3" })), cell("tableHeader", "Count", json!({ "colwidth": [100], "align": "center" }))] },
            { "type": "tableRow", "content": [cell("tableCell", "Both columns", json!({ "colspan": 2 }))] },
            { "type": "tableRow", "content": [cell("tableCell", "2023", json!({})), cell("tableCell", "14", json!({ "align": "center" }))] }] }),
        json!({ "type": "sectionBreak", "attrs": { "segmentId": "sb", "kind": "nextPage", "setup": { "orientation": "landscape", "columns": 2, "header": { "left": "{title}", "center": "", "right": "Page {page} of {pages}" } } } }),
        h(1, "hD", "A landscape section in two columns"),
    ];
    for i in 0..6 {
        blocks.push(p(vec![t(&format!(
            "Paragraph {i}. {}",
            "Two columns on a landscape page carry the text across and down. ".repeat(5)
        ))]));
    }
    let body = doc(blocks);
    let s = settings(
        "apa7",
        json!({ "page": { "footer": { "left": "", "center": "{author}", "right": "" } } }),
    );
    for (f, ext) in [
        (Format::Pdf, "pdf"),
        (Format::Docx, "docx"),
        (Format::Html, "html"),
    ] {
        std::fs::write(
            format!("{base}.{ext}"),
            render(&body, &s, &[], &Assets::new(), f).expect("render"),
        )
        .expect("write");
    }
}

/// Live pagination (ADR-0055): where each page begins, as the PDF itself is laid out, with the
/// passage and how far into it. Checked against the PDF read back with PDFium.
#[test]
fn page_starts_follow_the_pdfs_own_pages() {
    let word = |i: usize, k: usize| format!("w{i:02}x{k:02}");
    let mut blocks = Vec::new();
    for i in 0..30 {
        let words: Vec<String> = (0..90).map(|k| word(i, k)).collect();
        blocks.push(pa(
            json!({ "segmentId": format!("seg_p{i:02}") }),
            vec![t(&words.join(" "))],
        ));
    }
    blocks.insert(20, json!({ "type": "pageBreak" }));
    let body = doc(blocks);
    let s = settings("apa7", Value::Null);
    let starts = page_starts(&body, &s, &[], &Assets::new()).expect("pages");
    let pages = read_pdf(&pdf(&body, &s));
    assert_eq!(starts.len(), pages.len(), "one start per printed page");
    // APA's title page is the first page: it begins with no passage of the paper's own.
    assert_eq!(starts[0].segment, None);
    assert_eq!(starts[1].segment.as_deref(), Some("seg_p00"));
    assert_eq!(starts[1].at, 0.0);
    let mut mid = 0;
    for (k, st) in starts.iter().enumerate().skip(2) {
        let printed = k + 1;
        let seg = st.segment.as_deref().expect("a passage");
        let i: usize = seg[5..].parse().expect("n");
        // The word the start points at (within one word) opens that printed page.
        let n = ((st.at * 90.0).round() as usize).min(89);
        let ok = [n.saturating_sub(1), n, (n + 1).min(89)].iter().any(|&m| {
            find(&pages, &word(i, m)).0 == printed
                && (m == 0 || find(&pages, &word(i, m - 1)).0 == printed - 1)
        });
        assert!(
            ok,
            "page {printed} begins at {seg} {:.3}, not where the PDF's page {printed} begins",
            st.at
        );
        if st.at > 0.0 {
            mid += 1;
        }
        assert!(!st.after);
        assert_eq!(st.columns, 1);
        assert_eq!(st.number, printed.to_string());
    }
    assert!(mid > 0, "some page begins inside a passage");
    // The page break: the passage after it opens a page at its start.
    assert!(starts
        .iter()
        .any(|s| s.segment.as_deref() == Some("seg_p20") && s.at == 0.0));
}

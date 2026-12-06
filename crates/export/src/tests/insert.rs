//! Pictures arranged with Picture Format › Arrange, text boxes and caption positions in every
//! export (ADR-0074): DOCX keeps wrapping, side and width (Word's own anchors); PDF keeps side and
//! width (a square wrap is laid out on its own lines); HTML keeps all three; text keeps the box.

use super::*;

/// A 400 × 200 picture (300 × 150 points at 96 dpi).
fn wide_pic() -> Picture {
    Picture::new(400, 200, [90u8, 120, 160, 255].repeat(400 * 200)).expect("picture")
}

fn pic_assets() -> Assets {
    let mut a = Assets::new();
    a.insert("w".into(), Asset::Picture(wide_pic()));
    a
}

fn picture(attrs: Value) -> Value {
    let mut a = json!({ "segmentId": "img", "assetId": "w", "alt": "A harbour" });
    if let (Some(o), Some(extra)) = (a.as_object_mut(), attrs.as_object()) {
        o.extend(extra.clone());
    }
    json!({ "type": "image", "attrs": a })
}

fn page_of(blocks: Vec<Value>) -> Value {
    let words = "Thresholds are set long before any incident happens. ".repeat(8);
    let mut content = vec![
        json!({ "type": "paragraph", "attrs": { "segmentId": "p0" }, "content": [text("Opening words.")] }),
    ];
    content.extend(blocks);
    content.push(json!({ "type": "paragraph", "attrs": { "segmentId": "p9" }, "content": [text(&words)] }));
    json!({ "type": "doc", "content": content })
}

fn document_xml(body: &Value) -> String {
    let bytes = render(body, &settings("apa7"), &[], &pic_assets(), Format::Docx).expect("docx");
    docx_part(&read_stored(&bytes).expect("zip"), "word/document.xml")
}

fn extent_cx(xml: &str) -> u64 {
    let at = xml.find("<wp:extent cx=\"").expect("extent") + 15;
    xml[at..].split('"').next().expect("cx").parse().expect("number")
}

#[test]
fn docx_keeps_a_pictures_wrapping_side_and_width() {
    // As large as fits: in line, centred, at its own size (300 pt = 3 810 000 EMU).
    let plain = document_xml(&page_of(vec![picture(json!({}))]));
    assert!(plain.contains("<wp:inline") && !plain.contains("<wp:anchor"));
    assert!(plain.contains("<w:jc w:val=\"center\"/></w:pPr><w:r><w:drawing>"));
    assert_eq!(extent_cx(&plain), 3_810_000);
    // Square, on the right, half the column: anchored with Word's square wrapping.
    let square = document_xml(&page_of(vec![picture(
        json!({ "wrap": "square", "align": "right", "width": 50 }),
    )]));
    assert!(
        square.contains("<wp:anchor") && square.contains("<wp:wrapSquare wrapText=\"bothSides\"/>"),
        "{square}"
    );
    assert!(
        square.contains("<wp:positionH relativeFrom=\"column\"><wp:align>right</wp:align></wp:positionH>")
    );
    // US Letter with 1-inch margins: a 468 pt column, half of it 234 pt.
    assert_eq!(extent_cx(&square), 234 * 12_700);
    // Top and bottom, on the left; and in line on the left, enlarged to the whole column.
    let tb = document_xml(&page_of(vec![picture(
        json!({ "wrap": "topBottom", "align": "left" }),
    )]));
    assert!(tb.contains("<wp:wrapTopAndBottom/>") && tb.contains("<wp:align>left</wp:align>"));
    let full = document_xml(&page_of(vec![picture(json!({ "align": "left", "width": 100 }))]));
    assert!(full.contains("<wp:inline") && full.contains("<w:jc w:val=\"left\"/></w:pPr><w:r><w:drawing>"));
    assert_eq!(extent_cx(&full), 468 * 12_700);
}

#[test]
fn pdf_keeps_a_pictures_side_and_width_and_lays_square_wrap_on_its_own_lines() {
    let place = |attrs: Value| {
        let bytes = render(
            &page_of(vec![picture(attrs)]),
            &settings("apa7"),
            &[],
            &pic_assets(),
            Format::Pdf,
        )
        .expect("pdf");
        let pages = read_pdf(&bytes);
        let at = pages.iter().position(|p| !p.images.is_empty()).expect("image");
        let img = pages[at].images[0];
        (img, pages.into_iter().nth(at).expect("page"))
    };
    // Letter, 1-inch margins: the column runs from 72 to 540 pt.
    let ((l, _, r, _), _) = place(json!({ "align": "left" }));
    assert!(
        (l - 72.0).abs() < 1.5 && (r - 372.0).abs() < 1.5,
        "left: {l}..{r}"
    );
    let ((l, _, r, _), _) = place(json!({ "align": "right", "width": 50 }));
    assert!(
        (r - 540.0).abs() < 1.5 && (r - l - 234.0).abs() < 1.5,
        "right half: {l}..{r}"
    );
    let ((l, _, r, _), _) = place(json!({}));
    assert!(((l + r) / 2.0 - 306.0).abs() < 1.5, "centred: {l}..{r}");
    // Square wrap in PDF: no words beside the picture (it sits on its own lines).
    let ((l, b, r, t), pages) = place(json!({ "wrap": "square", "align": "left", "width": 40 }));
    assert!(r - l < 190.0);
    let beside: Vec<_> = pages
        .segments
        .iter()
        .filter(|(_, s)| s.1 < t - 1.0 && s.3 > b + 1.0 && s.0 > r)
        .collect();
    assert!(
        beside.is_empty(),
        "words beside a square-wrapped picture in PDF: {beside:?} picture {l},{b},{r},{t}"
    );
}

#[test]
fn html_floats_a_square_wrapped_picture_and_sizes_it() {
    let out = |attrs: Value| {
        String::from_utf8(
            render(
                &page_of(vec![picture(attrs)]),
                &settings("apa7"),
                &[],
                &pic_assets(),
                Format::Html,
            )
            .expect("html"),
        )
        .expect("utf8")
    };
    let square = out(json!({ "wrap": "square", "align": "right", "width": 40 }));
    assert!(
        square.contains("alt=\"A harbour\" style=\"width:40%;float:right;"),
        "{square}"
    );
    let left = out(json!({ "align": "left" }));
    assert!(left.contains("style=\"max-width:100%;display:block;margin:0.5em auto 0.5em 0\""));
    let tb = out(json!({ "wrap": "topBottom", "align": "center" }));
    assert!(tb.contains("display:block;margin:0.5em auto") && !tb.contains("float:"));
}

fn boxed() -> Value {
    json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": "p1" }, "content": [text("Before the box.")] },
        { "type": "textBox", "attrs": { "segmentId": "tb" }, "content": [
            { "type": "paragraph", "attrs": { "segmentId": "b1" }, "content": [text("Key term: threshold.")] },
            { "type": "paragraph", "attrs": { "segmentId": "b2" }, "content": [{ "type": "text", "text": "Set in advance.", "marks": [{ "type": "italic" }] }] }
        ]},
        { "type": "paragraph", "attrs": { "segmentId": "p2" }, "content": [text("After the box.")] }
    ]})
}

#[test]
fn a_text_box_is_a_bordered_box_in_every_export() {
    let s = settings("apa7");
    let docx_bytes = render(&boxed(), &s, &[], &Assets::new(), Format::Docx).expect("docx");
    let xml = docx_part(&read_stored(&docx_bytes).expect("zip"), "word/document.xml");
    let tbl = &xml[xml.find("<w:tbl>").expect("a one-cell table")..];
    assert!(tbl.contains("Key term: threshold.") && tbl.contains("Set in advance."));
    assert_eq!(tbl.matches("<w:tc>").count(), 1, "one cell");
    assert!(
        tbl.contains("<w:top w:val=\"single\"") && tbl.contains("<w:left w:val=\"single\""),
        "a box border: {tbl}"
    );
    // It is not a numbered table.
    assert!(!xml.contains("Table 1"));
    // No first-line indent inside a text box, whatever the body's Normal style says (Word's
    // way; the paper on screen agrees).
    assert!(tbl.contains("<w:ind w:firstLine=\"0\"/>"), "{tbl}");
    let html = String::from_utf8(render(&boxed(), &s, &[], &Assets::new(), Format::Html).expect("html"))
        .expect("utf8");
    assert!(html.contains("<div class=\"textbox\" style=\"border:1px solid #000;"));
    assert!(html.contains("Key term: threshold.</p>") && html.contains("<em>Set in advance.</em>"));
    assert!(
        html.contains("<p style=\"text-indent:0;margin:0\">Key term: threshold.</p>"),
        "{html}"
    );
    let pdf = render(&boxed(), &s, &[], &Assets::new(), Format::Pdf).expect("pdf");
    let text = all_text(&read_pdf(&pdf));
    assert!(
        text.contains("Key term: threshold.") && text.contains("Set in advance."),
        "{text}"
    );
    let plain = String::from_utf8(render(&boxed(), &s, &[], &Assets::new(), Format::Text).expect("text"))
        .expect("utf8");
    assert!(
        plain.contains("----\nKey term: threshold.\nSet in advance.\n----"),
        "{plain}"
    );
    let md = String::from_utf8(render(&boxed(), &s, &[], &Assets::new(), Format::Markdown).expect("md"))
        .expect("utf8");
    assert!(
        md.contains("> Key term: threshold.\n>\n> *Set in advance.*"),
        "{md}"
    );
}

#[test]
fn a_table_caption_chosen_below_follows_the_table() {
    let table = |pos: Option<&str>| {
        json!({ "type": "doc", "content": [{ "type": "table", "attrs": { "segmentId": "t", "tableTitle": "Counts", "captionPosition": pos }, "content": [
            { "type": "tableRow", "content": [{ "type": "tableCell", "content": [{ "type": "paragraph", "content": [text("cell words")] }] }] }] }] })
    };
    let html = |b: &Value| {
        String::from_utf8(render(b, &settings("apa7"), &[], &Assets::new(), Format::Html).expect("html"))
            .expect("utf8")
    };
    let above = html(&table(None));
    assert!(above.find("Table 1").expect("label") < above.find("cell words").expect("cell"));
    let below = html(&table(Some("below")));
    assert!(
        below.find("Table 1").expect("label") > below.find("cell words").expect("cell"),
        "{below}"
    );
}

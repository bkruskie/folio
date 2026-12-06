//! Wave 17 (pictures 2): crop, turn and mirror honoured in DOCX (Word's own `a:srcRect` and shape
//! rotation), PDF and HTML (the picture as shown); caption numbering with chapters in labels,
//! lists and cross-references; captioned listings and a List of Listings; text boxes written as
//! real Word text boxes (DrawingML with a VML fallback), checked against the schema rules that
//! can be checked offline, and opened by LibreOffice when it is installed.

use super::*;
use quick_xml::events::Event;
use quick_xml::name::ResolveResult;
use quick_xml::NsReader;

/// A 400 × 200 picture: left half red, right half blue (so a crop or a turn shows).
fn halves() -> Picture {
    let mut px = Vec::with_capacity(400 * 200 * 4);
    for _y in 0..200 {
        for x in 0..400 {
            px.extend_from_slice(if x < 200 {
                &[220, 20, 20, 255]
            } else {
                &[20, 20, 220, 255]
            });
        }
    }
    Picture::new(400, 200, px).expect("picture")
}

fn assets() -> Assets {
    let mut a = Assets::new();
    a.insert("w".into(), Asset::Picture(halves()));
    a
}

fn picture(attrs: Value) -> Value {
    let mut a = json!({ "segmentId": "img", "assetId": "w", "alt": "Two halves" });
    if let (Some(o), Some(extra)) = (a.as_object_mut(), attrs.as_object()) {
        o.extend(extra.clone());
    }
    json!({ "type": "image", "attrs": a })
}

fn doc_of(blocks: Vec<Value>) -> Value {
    let mut content = vec![
        json!({ "type": "paragraph", "attrs": { "segmentId": "p0" }, "content": [text("Opening words.")] }),
    ];
    content.extend(blocks);
    content.push(
        json!({ "type": "paragraph", "attrs": { "segmentId": "p9" }, "content": [text("Closing words.")] }),
    );
    json!({ "type": "doc", "content": content })
}

fn docx_parts(body: &Value, s: &Settings) -> Vec<(String, Vec<u8>)> {
    read_stored(&render(body, s, &[], &assets(), Format::Docx).expect("docx")).expect("zip")
}

fn document_xml(body: &Value) -> String {
    let parts = docx_parts(body, &settings("apa7"));
    let xml = docx_part(&parts, "word/document.xml");
    check_schema(&xml);
    xml
}

fn attr<'a>(xml: &'a str, tag: &str, name: &str) -> &'a str {
    let at = xml.find(tag).unwrap_or_else(|| panic!("{tag} missing in {xml}"));
    let rest = &xml[at..];
    let end = rest.find('>').expect("tag end");
    let t = &rest[..end];
    let k = t
        .find(&format!(" {name}=\""))
        .unwrap_or_else(|| panic!("{name} missing in {t}"));
    t[k + name.len() + 3..].split('"').next().expect("value")
}

// ---- Schema rules checked offline ----------------------------------------------------------------

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const V: &str = "urn:schemas-microsoft-com:vml";

fn short(ns: &str) -> &'static str {
    match ns {
        W => "w",
        WP => "wp",
        A => "a",
        PIC => "pic",
        WPS => "wps",
        MC => "mc",
        V => "v",
        _ => "?",
    }
}

/// The children an element may have, in the order ECMA-376 (transitional) and the Office 2010
/// wordprocessingShape schema require (a sequence; each name at most where listed). Elements not
/// listed are not checked.
fn order(of: &str) -> Option<&'static [&'static str]> {
    Some(match of {
        "wp:inline" => &[
            "wp:extent",
            "wp:effectExtent",
            "wp:docPr",
            "wp:cNvGraphicFramePr",
            "a:graphic",
        ],
        "wp:anchor" => &[
            "wp:simplePos",
            "wp:positionH",
            "wp:positionV",
            "wp:extent",
            "wp:effectExtent",
            "wp:wrapNone|wp:wrapSquare|wp:wrapTight|wp:wrapThrough|wp:wrapTopAndBottom",
            "wp:docPr",
            "wp:cNvGraphicFramePr",
            "a:graphic",
        ],
        "pic:pic" => &["pic:nvPicPr", "pic:blipFill", "pic:spPr"],
        "pic:blipFill" => &["a:blip", "a:srcRect", "a:tile|a:stretch"],
        "pic:spPr" | "wps:spPr" => &[
            "a:xfrm",
            "a:custGeom|a:prstGeom",
            "a:noFill|a:solidFill|a:gradFill|a:blipFill|a:pattFill|a:grpFill",
            "a:ln",
        ],
        "a:xfrm" => &["a:off", "a:ext"],
        "wps:wsp" => &[
            "wps:cNvPr",
            "wps:cNvSpPr|wps:cNvCnPr",
            "wps:spPr",
            "wps:style",
            "wps:txbx|wps:linkedTxbx",
            "wps:bodyPr",
        ],
        "wps:txbx" => &["w:txbxContent"],
        "mc:AlternateContent" => &["mc:Choice", "mc:Choice", "mc:Fallback"],
        "a:graphic" => &["a:graphicData"],
        _ => return None,
    })
}

/// Check a DOCX part: well formed, every prefix bound, children in the schema's order for the
/// drawing elements Folio writes, attribute values of the right kind, `wp:docPr` ids unique.
pub(crate) fn check_schema(xml: &str) {
    let mut r = NsReader::from_str(xml);
    let mut stack: Vec<(String, Vec<String>)> = Vec::new();
    let mut doc_pr = std::collections::HashSet::new();
    let mut seen = |name: &str, e: &quick_xml::events::BytesStart<'_>| {
        let get = |k: &str| {
            e.attributes()
                .flatten()
                .find(|a| a.key.as_ref() == k)
                .map(|a| a.value.to_string())
        };
        let int = |k: &str| {
            get(k).map(|v| {
                v.parse::<i64>()
                    .unwrap_or_else(|_| panic!("{name} {k}={v} is not a whole number"))
            })
        };
        match name {
            "wp:docPr" => {
                let id = int("id").expect("docPr id");
                assert!(doc_pr.insert(id), "wp:docPr id {id} used twice");
            }
            "a:srcRect" => {
                for k in ["l", "t", "r", "b"] {
                    if let Some(v) = int(k) {
                        assert!((0..100_000).contains(&v), "srcRect {k}={v}");
                    }
                }
            }
            "a:xfrm" => {
                if let Some(rot) = int("rot") {
                    assert!((0..21_600_000).contains(&rot), "rot {rot}");
                }
                for k in ["flipH", "flipV"] {
                    if let Some(v) = get(k) {
                        assert!(matches!(v.as_str(), "0" | "1" | "true" | "false"), "{k}={v}");
                    }
                }
            }
            "wp:extent" | "a:ext" => {
                for k in ["cx", "cy"] {
                    assert!(int(k).expect("size") >= 0, "{name} {k} negative");
                }
            }
            "wp:effectExtent" => {
                for k in ["l", "t", "r", "b"] {
                    int(k).expect("effect extent");
                }
            }
            _ => {}
        }
    };
    loop {
        let (res, ev) = r.read_resolved_event().expect("well-formed XML");
        let name_of = |res: &ResolveResult<'_>, local: &str| -> String {
            let ns = match res {
                ResolveResult::Bound(n) => n.as_ref().to_string(),
                ResolveResult::Unbound => String::new(),
                ResolveResult::Unknown(p) => panic!("unbound prefix {p}"),
            };
            format!("{}:{local}", short(&ns))
        };
        match ev {
            Event::Start(e) => {
                let n = name_of(&res, e.local_name().as_ref());
                seen(&n, &e);
                if let Some((_, kids)) = stack.last_mut() {
                    kids.push(n.clone());
                }
                stack.push((n, Vec::new()));
            }
            Event::Empty(e) => {
                let n = name_of(&res, e.local_name().as_ref());
                seen(&n, &e);
                if let Some((_, kids)) = stack.last_mut() {
                    kids.push(n);
                }
            }
            Event::End(_) => {
                let (n, kids) = stack.pop().expect("open element");
                if let Some(seq) = order(&n) {
                    let mut at = 0usize;
                    for k in &kids {
                        let pos = seq[at..]
                            .iter()
                            .position(|s| s.split('|').any(|x| x == k))
                            .unwrap_or_else(|| {
                                panic!("<{k}> out of order or not allowed in <{n}>: {kids:?}")
                            });
                        at += pos + 1;
                    }
                    if n == "mc:AlternateContent" {
                        assert!(kids.first().is_some_and(|k| k == "mc:Choice"), "{kids:?}");
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    assert!(stack.is_empty());
}

// ---- Crop, turn, mirror --------------------------------------------------------------------------

#[test]
fn the_picture_as_shown_is_cropped_mirrored_then_turned() {
    let l = |a: Value| crate::model::PictureLayout::from_attrs(&a);
    let p = halves();
    // Cropping the right half leaves the red half only.
    let red = img::shown(&p, &l(json!({ "cropRight": 50 })));
    assert_eq!((red.width(), red.height()), (200, 200));
    assert!(red.rgba().as_chunks::<4>().0.iter().all(|c| c[0] == 220));
    // A quarter turn clockwise: 200 wide, 400 tall, the left (red) half now on top.
    let turned = img::shown(&p, &l(json!({ "rotate": 90 })));
    assert_eq!((turned.width(), turned.height()), (200, 400));
    let at = |q: &Picture, x: u32, y: u32| q.rgba()[((y * q.width() + x) * 4) as usize];
    assert_eq!((at(&turned, 10, 10), at(&turned, 10, 390)), (220, 20));
    // Turned left instead: red at the bottom.
    let left = img::shown(&p, &l(json!({ "rotate": 270 })));
    assert_eq!((at(&left, 10, 10), at(&left, 10, 390)), (20, 220));
    // Mirrored left to right: blue on the left.
    let flipped = img::shown(&p, &l(json!({ "flipH": true })));
    assert_eq!((at(&flipped, 10, 10), at(&flipped, 390, 10)), (20, 220));
    // Mirrored, then turned (Word's order): blue on top.
    let both = img::shown(&p, &l(json!({ "flipH": true, "rotate": 90 })));
    assert_eq!(at(&both, 10, 10), 20);
    // Nothing asked: the very same samples.
    assert_eq!(img::shown(&p, &l(json!({}))), p);
    // A crop that would leave less than 5 % is ignored (the core refuses it on save).
    assert_eq!(l(json!({ "cropLeft": 60, "cropRight": 40 })).crop, [0; 4]);
}

#[test]
fn docx_keeps_the_crop_as_src_rect_and_the_turn_on_the_shape() {
    let xml = document_xml(&doc_of(vec![picture(
        json!({ "cropLeft": 25, "cropTop": 10, "rotate": 90, "flipV": true, "width": 50 }),
    )]));
    // Word's own crop, in thousandths of a per cent of the original picture.
    assert_eq!(attr(&xml, "<a:srcRect", "l"), "25000");
    assert_eq!(attr(&xml, "<a:srcRect", "t"), "10000");
    assert_eq!(attr(&xml, "<a:srcRect", "r"), "0");
    // The quarter turn and the mirror on the shape (60 000ths of a degree).
    assert_eq!(attr(&xml, "<a:xfrm", "rot"), "5400000");
    assert_eq!(attr(&xml, "<a:xfrm", "flipV"), "1");
    // Shown 234 pt wide (half of a 468 pt column) after the turn; the shape before its turn is
    // as tall as that, and the effect extent tells Word the space the turned picture takes.
    let cx: i64 = attr(&xml, "<wp:extent", "cx").parse().expect("cx");
    let cy: i64 = attr(&xml, "<wp:extent", "cy").parse().expect("cy");
    assert_eq!(cy, 234 * 12_700);
    // Cropped: 300 × 180 px; turned: 180 × 300 shown, so the shape is 300/180 as wide as tall.
    assert!(
        ((cx as f64 / cy as f64) - 300.0 / 180.0).abs() < 0.01,
        "{cx} × {cy}"
    );
    let l: i64 = attr(&xml, "<wp:effectExtent", "l").parse().expect("l");
    let t: i64 = attr(&xml, "<wp:effectExtent", "t").parse().expect("t");
    assert_eq!((l, t), ((cy - cx) / 2, (cx - cy) / 2));
    // The original picture is embedded whole (400 × 200), never the cropped copy.
    let parts = docx_parts(
        &doc_of(vec![picture(json!({ "cropLeft": 25 }))]),
        &settings("apa7"),
    );
    let png = &parts
        .iter()
        .find(|(k, _)| k == "word/media/image1.png")
        .expect("media")
        .1;
    assert_eq!(
        (&png[16..20], &png[20..24]),
        (&400u32.to_be_bytes()[..], &200u32.to_be_bytes()[..])
    );
    // Without any of it, nothing new is written.
    let plain = document_xml(&doc_of(vec![picture(json!({}))]));
    assert!(!plain.contains("srcRect") && !plain.contains(" rot=") && !plain.contains("flipH"));
    assert!(plain.contains("<wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>"));
}

#[test]
fn pdf_and_html_draw_the_picture_cropped_and_turned() {
    let pdf = |attrs: Value| {
        let bytes = render(
            &doc_of(vec![picture(attrs)]),
            &settings("apa7"),
            &[],
            &assets(),
            Format::Pdf,
        )
        .expect("pdf");
        let pages = read_pdf(&bytes);
        pages
            .iter()
            .flat_map(|p| p.images.clone())
            .next()
            .expect("an image")
    };
    let (l, b, r, t) = pdf(json!({ "rotate": 90, "width": 25 }));
    // 117 pt wide (a quarter of the column), twice as tall after the turn.
    assert!(
        ((r - l) - 117.0).abs() < 1.5 && ((t - b) - 234.0).abs() < 2.0,
        "{l},{b},{r},{t}"
    );
    let (l, b, r, t) = pdf(json!({ "cropRight": 50, "width": 25 }));
    assert!(
        ((r - l) - (t - b)).abs() < 1.5,
        "square after cropping half: {l},{b},{r},{t}"
    );
    let html = String::from_utf8(
        render(
            &doc_of(vec![picture(json!({ "rotate": 270 }))]),
            &settings("apa7"),
            &[],
            &assets(),
            Format::Html,
        )
        .expect("html"),
    )
    .expect("utf8");
    let at = html.find("data:image/png;base64,").expect("picture") + 22;
    let b64: String = html[at..].chars().take_while(|c| *c != '"').collect();
    let png = decode_b64(&b64);
    assert_eq!(
        (&png[16..20], &png[20..24]),
        (&200u32.to_be_bytes()[..], &400u32.to_be_bytes()[..])
    );
}

fn decode_b64(s: &str) -> Vec<u8> {
    let val = |c: u8| -> u32 {
        match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            _ => 63,
        }
    };
    let clean: Vec<u8> = s.bytes().filter(|c| *c != b'=').collect();
    let mut out = Vec::new();
    for ch in clean.chunks(4) {
        let mut n = 0u32;
        for (i, c) in ch.iter().enumerate() {
            n |= val(*c) << (18 - 6 * i);
        }
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..ch.len()]);
    }
    out
}

// ---- Caption numbering with chapters, listings ---------------------------------------------------

fn chaptered(captions: Value) -> Settings {
    let mut s = settings("apa7");
    s.layout = Some(
        serde_json::from_value(json!({ "page": {}, "styles": {}, "captions": captions })).expect("layout"),
    );
    s
}

fn chapters_body() -> Value {
    let h1 = |seg: &str, w: &str| json!({ "type": "heading", "attrs": { "segmentId": seg, "level": 1 }, "content": [text(w)] });
    let table = |seg: &str, title: &str| {
        json!({ "type": "table", "attrs": { "segmentId": seg, "tableTitle": title }, "content": [
            { "type": "tableRow", "content": [{ "type": "tableCell", "content": [{ "type": "paragraph", "content": [text("cell")] }] }] }] })
    };
    let code = |seg: &str, cap: &str| json!({ "type": "codeBlock", "attrs": { "segmentId": seg, "language": "python", "caption": cap }, "content": [text("print(1)")] });
    json!({ "type": "doc", "content": [
        { "type": "tableOfContents", "attrs": { "segmentId": "lf", "kind": "figures" } },
        { "type": "tableOfContents", "attrs": { "segmentId": "lt", "kind": "tables" } },
        { "type": "tableOfContents", "attrs": { "segmentId": "ll", "kind": "listings" } },
        h1("h1", "Method"),
        picture(json!({ "segmentId": "f1", "figure": true, "figureTitle": "Setup" })),
        table("t1", "Counts"),
        code("c1", "Loading the data"),
        h1("h2", "Results"),
        picture(json!({ "segmentId": "f2", "figure": true, "figureTitle": "Rates" })),
        picture(json!({ "segmentId": "f3", "figure": true, "figureTitle": "Errors" })),
        table("t2", "Totals"),
        code("c2", "Fitting the model"),
        { "type": "paragraph", "attrs": { "segmentId": "x" }, "content": [
            text("See "), { "type": "crossRef", "attrs": { "targetId": "f3", "show": "label" } },
            text(", "), { "type": "crossRef", "attrs": { "targetId": "t2", "show": "label" } },
            text(" and "), { "type": "crossRef", "attrs": { "targetId": "c2", "show": "label" } }, text(".")
        ]}
    ]})
}

fn html_of(body: &Value, s: &Settings) -> String {
    String::from_utf8(render(body, s, &[], &assets(), Format::Html).expect("html")).expect("utf8")
}

#[test]
fn captions_number_with_chapters_in_lists_labels_and_cross_references() {
    let s = chaptered(json!({ "figure": "hyphen", "table": "period", "listing": "hyphen" }));
    let html = html_of(&chapters_body(), &s);
    // Lists of figures, tables and listings, numbered by chapter.
    for entry in [
        "Figure 1-1. Setup",
        "Figure 2-1. Rates",
        "Figure 2-2. Errors",
        "Table 1.1. Counts",
        "Table 2.1. Totals",
        "Listing 1-1. Loading the data",
        "Listing 2-1. Fitting the model",
    ] {
        assert!(html.contains(entry), "{entry} missing: {html}");
    }
    assert!(html.contains("List of Listings"));
    // The printed labels of tables and listings.
    assert!(html.contains("<strong>Listing 2-1</strong>"), "{html}");
    // Cross-references say the same numbers.
    assert!(
        html.contains("Figure 2-2</a>, <a") || html.contains(">Figure 2-2<"),
        "{html}"
    );
    assert!(
        html.contains(">Table 2.1<") && html.contains(">Listing 2-1<"),
        "{html}"
    );
    // Without the setting: 1, 2, 3 through the paper, as before.
    let plain = html_of(&chapters_body(), &settings("apa7"));
    for entry in [
        "Figure 3. Errors",
        "Table 2. Totals",
        "Listing 2. Fitting the model",
    ] {
        assert!(plain.contains(entry), "{entry} missing");
    }
    // IEEE tables keep their Roman numerals after the chapter.
    let mut ieee = chaptered(json!({ "table": "hyphen" }));
    ieee.style = Some("ieee".into());
    assert!(html_of(&chapters_body(), &ieee).contains("TABLE 2-I"));
    // DOCX and PDF print the same.
    let xml = docx_part(&docx_parts(&chapters_body(), &s), "word/document.xml");
    assert!(xml.contains("Listing 1-1") && xml.contains("Table 2.1"));
    let pdf = all_text(&read_pdf(
        &render(&chapters_body(), &s, &[], &assets(), Format::Pdf).expect("pdf"),
    ));
    assert!(pdf.contains("Listing 2-1") && pdf.contains("Figure 2-2"), "{pdf}");
}

#[test]
fn an_empty_list_of_listings_says_so() {
    let body = json!({ "type": "doc", "content": [{ "type": "tableOfContents", "attrs": { "segmentId": "ll", "kind": "listings" } }] });
    let html = html_of(&body, &settings("apa7"));
    assert!(html.contains("List of Listings") && html.contains("None yet."));
    let xml = docx_part(&docx_parts(&body, &settings("apa7")), "word/document.xml");
    assert!(xml.contains("No listings yet."));
}

// ---- Text boxes as Word's own ----------------------------------------------------------------

fn boxed(extra: Vec<Value>) -> Value {
    let mut inner = vec![
        json!({ "type": "paragraph", "attrs": { "segmentId": "b1" }, "content": [text("Key term: threshold.")] }),
        json!({ "type": "paragraph", "attrs": { "segmentId": "b2" }, "content": [{ "type": "text", "text": "Set in advance.", "marks": [{ "type": "italic" }] }] }),
    ];
    inner.extend(extra);
    json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": "p1" }, "content": [text("Before the box.")] },
        { "type": "textBox", "attrs": { "segmentId": "tb" }, "content": inner },
        { "type": "paragraph", "attrs": { "segmentId": "p2" }, "content": [text("After the box.")] }
    ]})
}

#[test]
fn a_text_box_is_a_word_text_box_with_a_vml_fallback() {
    let xml = document_xml(&boxed(vec![]));
    let ac = &xml[xml.find("<mc:AlternateContent>").expect("alternate content")..];
    let choice = &ac[..ac.find("<mc:Fallback>").expect("fallback")];
    // DrawingML: a text box shape anchored to its paragraph, words above and below, with a border.
    assert!(choice.contains("<mc:Choice Requires=\"wps\">") && choice.contains("<wps:cNvSpPr txBox=\"1\"/>"));
    assert!(choice.contains("<wp:wrapTopAndBottom/>") && choice.contains("<a:ln w=\"9525\">"));
    assert!(
        choice.contains("<w:txbxContent>")
            && choice.contains("Key term: threshold.")
            && choice.contains("Set in advance.")
    );
    assert!(choice.contains("<a:spAutoFit/>"), "grows with its words");
    // VML fallback for older readers, the same words.
    let fb = &ac[ac.find("<mc:Fallback>").expect("fallback")..];
    assert!(fb.contains("<v:shape ") && fb.contains("<v:textbox") && fb.contains("Key term: threshold."));
    // Not a table any more, and no first-line indent inside.
    assert!(!xml.contains("<w:tbl>"));
    assert!(choice.contains("<w:ind w:firstLine=\"0\"/>"));
    // The namespaces are declared on the document.
    for ns in ["xmlns:wps=", "xmlns:mc=", "xmlns:v=", "xmlns:o=", "xmlns:w10="] {
        assert!(xml.contains(ns), "{ns}");
    }
}

#[test]
fn a_text_box_holding_a_note_stays_a_bordered_table_for_word() {
    let note = json!({ "type": "paragraph", "attrs": { "segmentId": "b3" }, "content": [
        text("With a note"), { "type": "footnote", "attrs": { "id": "n1", "text": "Word allows no notes in text boxes." } }] });
    let xml = document_xml(&boxed(vec![note]));
    assert!(xml.contains("<w:tbl>") && !xml.contains("<wps:txbx>"), "{xml}");
}

#[test]
fn pictures_and_text_boxes_open_in_libreoffice() {
    let Some(soffice) = [
        "/usr/bin/soffice",
        "/usr/local/bin/soffice",
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
    ]
    .into_iter()
    .map(std::path::Path::new)
    .find(|p| p.is_file()) else {
        eprintln!("LibreOffice is not installed here: the DOCX was checked against the schema rules only.");
        return;
    };
    let mut body = boxed(vec![]);
    if let Some(c) = body["content"].as_array_mut() {
        c.push(picture(
            json!({ "segmentId": "img2", "cropLeft": 20, "rotate": 90, "flipH": true, "width": 30 }),
        ));
        c.push(picture(
            json!({ "segmentId": "img3", "wrap": "square", "align": "right", "width": 40, "rotate": 180 }),
        ));
    }
    let bytes = render(&body, &settings("apa7"), &[], &assets(), Format::Docx).expect("docx");
    let dir = std::env::temp_dir().join(format!("folio-lo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let input = dir.join("boxes.docx");
    std::fs::write(&input, &bytes).expect("write");
    let status = std::process::Command::new(soffice)
        .arg(format!(
            "-env:UserInstallation=file://{}",
            dir.join("profile").display()
        ))
        .args(["--headless", "--norestore", "--convert-to", "pdf", "--outdir"])
        .arg(&dir)
        .arg(&input)
        .output()
        .expect("LibreOffice runs");
    let pdf = dir.join("boxes.pdf");
    assert!(
        status.status.success() && pdf.is_file(),
        "LibreOffice could not convert: {}",
        String::from_utf8_lossy(&status.stderr)
    );
    let pages = read_pdf(&std::fs::read(&pdf).expect("pdf"));
    let words = all_text(&pages);
    assert!(
        words.contains("Key term: threshold.") && words.contains("After the box."),
        "{words}"
    );
    let images: usize = pages.iter().map(|p| p.images.len()).sum();
    assert!(images >= 2, "LibreOffice drew {images} pictures");
    // FOLIO_LO_KEEP=1 keeps the DOCX and LibreOffice's PDF to look at.
    if std::env::var_os("FOLIO_LO_KEEP").is_some() {
        eprintln!("kept in {}", dir.display());
    } else {
        let _ = std::fs::remove_dir_all(&dir);
    }
}

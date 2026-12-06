//! Layout in the paper body (ADR-0047): the formatting marks, paragraph and list and table
//! attributes, section breaks, contents lists and cross-references the core accepts, and how a
//! save's formatting changes are told apart from changes to the words.
//!
//! Formatting is never authorship: a save that only changes how a passage looks records a
//! `document.formatted` event naming the passages and what changed (attributes, marks), and no
//! segment history (the words are the same).

use std::collections::{BTreeSet, HashMap};

use csm::layout::{colour_ok, font_size_ok, line_spacing_ok, FontFamily, SectionSetup};
use csm::{kinds, Id};
use serde_json::{json, Map, Value};

/// Block nodes added for layout (they carry no words).
/// A text box (ADR-0074) is a layout block too: the box is formatting, the words in it are the
/// student's passages like any other.
pub const LAYOUT_BLOCKS: &[&str] = &["horizontalRule", "sectionBreak", "tableOfContents", "textBox"];
/// How a picture sits among the words (Picture Format › Arrange, ADR-0074).
pub const PICTURE_WRAPS: &[&str] = &["inline", "square", "topBottom"];
/// Where a picture goes across the column.
pub const BLOCK_ALIGNS: &[&str] = &["left", "center", "right"];
/// Where a figure's or a table's caption goes (absent: where the paper's style puts it).
pub const CAPTION_POSITIONS: &[&str] = &["above", "below"];
/// Inline atoms added for layout.
pub const LAYOUT_INLINES: &[&str] = &["crossRef"];
/// Marks: the three the contract always had plus these.
pub const LAYOUT_MARKS: &[&str] = &[
    "strike",
    "superscript",
    "subscript",
    "smallCaps",
    "textStyle",
    "highlight",
    "link",
];

/// Paragraph styles a paragraph may name (headings take theirs from their level).
const PARAGRAPH_STYLES: &[&str] = &["normal", "title", "quote", "caption", "abstract", "references"];
const BULLETS: &[&str] = &["disc", "circle", "square", "dash"];
pub const NUMBERINGS: &[&str] = &[
    "decimal",
    "decimalParen",
    "lowerAlpha",
    "lowerAlphaParen",
    "upperAlpha",
    "lowerRoman",
    "lowerRomanParen",
    "upperRoman",
    "outline",
];
const BORDERS: &[&str] = &["academic", "all", "outer", "horizontal", "none"];
const SECTION_STARTS: &[&str] = &["nextPage", "continuous", "oddPage", "evenPage"];
const CONTENTS: &[&str] = &["contents", "figures", "tables", "listings", "index"];
const CROSS_REF_SHOW: &[&str] = &["label", "text", "page", "labelPage"];

fn null(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

fn num(a: &Map<String, Value>, k: &str, lo: f64, hi: f64, what: &str) -> Result<(), String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::Number(n))
            if n.as_f64()
                .is_some_and(|v| v.is_finite() && (lo..=hi).contains(&v)) =>
        {
            Ok(())
        }
        _ => Err(format!("{what} must be a number from {lo} to {hi}.")),
    }
}

fn flag(a: &Map<String, Value>, k: &str) -> Result<(), String> {
    match a.get(k) {
        None | Some(Value::Null) | Some(Value::Bool(_)) => Ok(()),
        _ => Err(format!("\"{k}\" must be true or false.")),
    }
}

fn one_of(a: &Map<String, Value>, k: &str, allowed: &[&str], what: &str) -> Result<(), String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) if allowed.contains(&s.as_str()) => Ok(()),
        _ => Err(format!("{what} is not one Folio knows.")),
    }
}

fn text(a: &Map<String, Value>, k: &str, max: usize, what: &str) -> Result<(), String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) if s.chars().count() <= max => Ok(()),
        _ => Err(format!("{what} must be text of up to {max} characters.")),
    }
}

fn colour(a: &Map<String, Value>, k: &str) -> Result<(), String> {
    match a.get(k) {
        None | Some(Value::Null) => Ok(()),
        Some(Value::String(s)) => colour_ok(s),
        _ => Err("A colour must be written #rrggbb.".into()),
    }
}

/// A bookmark name: letters, digits, `_` and `-`, up to 40, starting with a letter.
pub fn bookmark_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Check the layout attributes of a node (the generic checks have run). `setup` is the
/// section break's page setup (an object, checked here as a whole).
pub fn check_attrs(ty: &str, a: &Map<String, Value>, setup: Option<&Value>) -> Result<(), String> {
    match ty {
        "paragraph" | "heading" | "caption" => {
            one_of(
                a,
                "textAlign",
                &["left", "center", "right", "justify"],
                "That alignment",
            )?;
            match a.get("lineHeight") {
                None | Some(Value::Null) => {}
                Some(Value::Number(n)) => line_spacing_ok(n.as_f64().unwrap_or(f64::NAN))?,
                _ => return Err("Line spacing must be a number.".into()),
            }
            num(a, "spaceBefore", 0.0, 720.0, "Space before a paragraph")?;
            num(a, "spaceAfter", 0.0, 720.0, "Space after a paragraph")?;
            num(a, "indentLeft", -144.0, 720.0, "A left indent")?;
            num(a, "indentRight", -144.0, 720.0, "A right indent")?;
            num(a, "indentFirst", -720.0, 720.0, "A first-line indent")?;
            for k in [
                "keepNext",
                "keepLines",
                "pageBreakBefore",
                "widowControl",
                "noHyphen",
            ] {
                flag(a, k)?;
            }
            if ty == "paragraph" {
                one_of(a, "styleId", PARAGRAPH_STYLES, "That paragraph style")?;
            } else if !null(a.get("styleId")) {
                return Err("Only paragraphs name a style; a heading's is its level.".into());
            }
            match a.get("bookmark") {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if bookmark_ok(s) => {}
                _ => {
                    return Err(
                        "A bookmark name starts with a letter and has up to 40 letters, digits, - or _."
                            .into(),
                    )
                }
            }
            match a.get("tabs") {
                None | Some(Value::Null) => {}
                Some(Value::Array(t))
                    if t.len() <= 20
                        && t.iter()
                            .all(|x| x.as_f64().is_some_and(|v| (0.0..=1440.0).contains(&v))) => {}
                _ => return Err("Tab stops must be up to 20 positions from 0 to 1440 points.".into()),
            }
        }
        "bulletList" => one_of(a, "listStyle", BULLETS, "That bullet")?,
        "orderedList" => {
            one_of(a, "listStyle", NUMBERINGS, "That numbering")?;
            num(a, "start", 0.0, 100_000.0, "A list's first number")?;
            flag(a, "continueNumbering")?;
        }
        "table" => {
            one_of(a, "borders", BORDERS, "That table border")?;
            colour(a, "borderColor")?;
            flag(a, "repeatHeader")?;
            text(a, "tableTitle", 500, "A table's title")?;
            one_of(a, "captionPosition", CAPTION_POSITIONS, "That caption position")?;
        }
        "image" => {
            one_of(a, "wrap", PICTURE_WRAPS, "That text wrapping")?;
            one_of(a, "align", BLOCK_ALIGNS, "That picture alignment")?;
            num(
                a,
                "width",
                10.0,
                100.0,
                "A picture's width (per cent of the column)",
            )?;
            one_of(a, "captionPosition", CAPTION_POSITIONS, "That caption position")?;
            check_picture_crop(a)?;
        }
        "tableCell" | "tableHeader" => {
            num(a, "colspan", 1.0, 100.0, "A cell's column span")?;
            num(a, "rowspan", 1.0, 100.0, "A cell's row span")?;
            match a.get("colwidth") {
                None | Some(Value::Null) => {}
                Some(Value::Array(w))
                    if w.len() <= 100
                        && w.iter().all(|x| {
                            x.is_null() || x.as_f64().is_some_and(|v| (0.0..=4000.0).contains(&v))
                        }) => {}
                _ => return Err("A cell's column widths must be numbers.".into()),
            }
            one_of(a, "align", &["left", "center", "right"], "That cell alignment")?;
            one_of(a, "valign", &["top", "middle", "bottom"], "That cell alignment")?;
            colour(a, "background")?;
        }
        "sectionBreak" => {
            match a.get("kind") {
                Some(Value::String(s)) if SECTION_STARTS.contains(&s.as_str()) => {}
                _ => return Err("A section break must say where the next section starts.".into()),
            }
            match setup {
                None | Some(Value::Null) => {}
                Some(v @ Value::Object(_)) => {
                    let s: SectionSetup = serde_json::from_value(v.clone())
                        .map_err(|_| "A section's page setup has a field Folio does not know.".to_string())?;
                    s.check()?;
                }
                Some(_) => return Err("A section's page setup must be an object.".into()),
            }
        }
        "tableOfContents" => {
            match a.get("kind") {
                Some(Value::String(s)) if CONTENTS.contains(&s.as_str()) => {}
                _ => {
                    return Err(
                        "A contents list must be of contents, figures, tables or listings, or an index."
                            .into(),
                    )
                }
            }
            num(a, "levels", 1.0, 6.0, "A contents list's levels")?;
            text(a, "title", 200, "A contents list's title")?;
            // An index's columns (1 or 2) and letter headings (ADR-0076).
            match a.get("columns") {
                None | Some(Value::Null) => {}
                Some(Value::Number(n)) if matches!(n.as_u64(), Some(1 | 2)) => {}
                _ => return Err("An index has one or two columns.".into()),
            }
            flag(a, "letters")?;
        }
        "crossRef" => {
            match a.get("targetId").and_then(Value::as_str) {
                Some(t) if t.parse::<Id<kinds::Segment>>().is_ok() => {}
                _ => return Err("A cross-reference must point at a passage of the paper.".into()),
            }
            one_of(a, "show", CROSS_REF_SHOW, "That cross-reference form")?;
        }
        _ => {}
    }
    Ok(())
}

/// The sides of a picture that can be cropped (per cent of the original picture cut from that
/// side; Picture Format › Crop, wave 17).
pub const CROP_SIDES: &[&str] = &["cropTop", "cropRight", "cropBottom", "cropLeft"];
/// Quarter turns a picture can be rotated by (clockwise, degrees).
pub const PICTURE_ROTATIONS: &[u64] = &[0, 90, 180, 270];

/// A picture's crop, rotation and flips: kept as attributes; the original file is untouched.
fn check_picture_crop(a: &Map<String, Value>) -> Result<(), String> {
    for k in CROP_SIDES {
        num(a, k, 0.0, 90.0, "A picture's crop (per cent of a side)")?;
    }
    let side = |k: &str| a.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    if side("cropTop") + side("cropBottom") > 95.0 || side("cropLeft") + side("cropRight") > 95.0 {
        return Err("A crop must leave at least 5 per cent of the picture each way.".into());
    }
    match a.get("rotate") {
        None | Some(Value::Null) => {}
        Some(Value::Number(n)) if n.as_u64().is_some_and(|r| PICTURE_ROTATIONS.contains(&r)) => {}
        _ => return Err("A picture turns by 0, 90, 180 or 270 degrees.".into()),
    }
    flag(a, "flipH")?;
    flag(a, "flipV")
}

/// Check a mark beyond its name.
pub fn check_mark(mark: &Value) -> Result<(), String> {
    let ty = mark.get("type").and_then(Value::as_str).unwrap_or("");
    if let Some(o) = mark.as_object() {
        if o.keys().any(|k| k != "type" && k != "attrs") {
            return Err("A format has a field Folio does not know.".into());
        }
    }
    let attrs = match mark.get("attrs") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(a)) => a.clone(),
        Some(_) => return Err("A format's attributes must be an object.".into()),
    };
    let allowed: &[&str] = match ty {
        "textStyle" => &["fontFamily", "fontSize", "color"],
        "highlight" => &["color"],
        "link" => &["href", "target", "rel", "class", "title"],
        _ => &[],
    };
    if let Some(k) = attrs.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!("The {ty} format has no \"{k}\"."));
    }
    match ty {
        "textStyle" => {
            match attrs.get("fontFamily") {
                None | Some(Value::Null) => {}
                Some(Value::String(f)) if FontFamily::parse(f).is_some() => {}
                _ => return Err("That typeface is not one Folio carries.".into()),
            }
            match attrs.get("fontSize") {
                None | Some(Value::Null) => {}
                Some(Value::Number(n)) => font_size_ok(n.as_f64().unwrap_or(f64::NAN))?,
                _ => return Err("A font size must be a number.".into()),
            }
            colour(&attrs, "color")?;
        }
        "highlight" => match attrs.get("color") {
            Some(Value::String(c)) => colour_ok(c)?,
            _ => return Err("A highlight needs a colour.".into()),
        },
        "link" => {
            let href = attrs.get("href").and_then(Value::as_str).unwrap_or("");
            let lower = href.to_ascii_lowercase();
            let ok = href.len() <= 2_000
                && !href.chars().any(char::is_control)
                && (lower.starts_with("https://")
                    || lower.starts_with("http://")
                    || lower.starts_with("mailto:")
                    || href
                        .strip_prefix('#')
                        .is_some_and(|t| t.parse::<Id<kinds::Segment>>().is_ok() || bookmark_ok(t)));
            if !ok {
                return Err(
                    "A link must go to an https://, http:// or mailto: address, or to a place in the paper."
                        .into(),
                );
            }
            for k in ["target", "rel", "class", "title"] {
                text(&attrs, k, 200, "A link's detail")?;
            }
        }
        _ => {
            if !attrs.is_empty() {
                return Err(format!("The {ty} format has no settings."));
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Formatting changes

/// Blocks by segment id: type, attributes, and the look of a text block's content.
type Shapes = HashMap<String, (String, Map<String, Value>, Option<Value>)>;

/// Every block with a segment id: its type, attributes (without the id) and, for text blocks,
/// the marks and inline layout of its content (everything but the words).
fn shapes(body: &Value) -> Shapes {
    fn looks(n: &Value) -> Value {
        // The content with every text replaced by its length: what changes when only marks do.
        let items = n
            .get("content")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Value::Array(
            items
                .iter()
                .map(|c| {
                    let mut c = c.clone();
                    if let Some(o) = c.as_object_mut() {
                        o.remove("text");
                    }
                    c
                })
                .collect(),
        )
    }
    fn go(n: &Value, out: &mut Shapes) {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(seg) = n.pointer("/attrs/segmentId").and_then(Value::as_str) {
            let mut a = n
                .get("attrs")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            a.remove("segmentId");
            let textual = matches!(ty.as_str(), "paragraph" | "heading" | "caption");
            out.insert(seg.to_string(), (ty.clone(), a, textual.then(|| looks(n))));
        }
        if let Some(c) = n.get("content").and_then(Value::as_array) {
            for k in c {
                go(k, out);
            }
        }
    }
    let mut out = HashMap::new();
    go(body, &mut out);
    out
}

/// What a save changed in how the paper looks, apart from its words: passages whose attributes
/// or marks changed (with the same words), and layout blocks added or removed. `None` when
/// nothing about the layout changed.
pub fn formatting_changes(old: &Value, new: &Value) -> Option<Value> {
    let (a, b) = (shapes(old), shapes(new));
    let words = |body: &Value| -> HashMap<String, String> {
        crate::documents::text_segments(body).into_iter().collect()
    };
    let (wa, wb) = (words(old), words(new));
    let mut changed = Vec::new();
    let mut keys: Vec<&String> = b.keys().collect();
    keys.sort();
    for seg in keys {
        let (ty, attrs, look) = &b[seg];
        let Some((ty0, attrs0, look0)) = a.get(seg) else {
            continue;
        };
        if ty0 != ty {
            changed.push(json!({ "segment_id": seg, "type": ty, "was": ty0, "attrs": [], "marks": false }));
            continue;
        }
        let names: BTreeSet<&String> = attrs.keys().chain(attrs0.keys()).collect();
        let diff: Vec<&String> = names
            .into_iter()
            .filter(|k| attrs.get(*k).unwrap_or(&Value::Null) != attrs0.get(*k).unwrap_or(&Value::Null))
            .collect();
        // Marks count as formatting only when the words are the same (otherwise it is an edit).
        let marks = wa.get(seg) == wb.get(seg) && look != look0;
        if !diff.is_empty() || marks {
            changed.push(json!({ "segment_id": seg, "type": ty, "attrs": diff, "marks": marks }));
        }
    }
    let layout = |m: &Shapes, other: &Shapes| {
        let mut v: Vec<Value> = m
            .iter()
            .filter(|(s, (t, _, _))| LAYOUT_BLOCKS.contains(&t.as_str()) && !other.contains_key(*s))
            .map(|(s, (t, _, _))| json!({ "segment_id": s, "type": t }))
            .collect();
        v.sort_by(|x, y| x["segment_id"].as_str().cmp(&y["segment_id"].as_str()));
        v
    };
    let added = layout(&b, &a);
    let removed = layout(&a, &b);
    if changed.is_empty() && added.is_empty() && removed.is_empty() {
        return None;
    }
    Some(json!({ "passages": changed, "layout_added": added, "layout_removed": removed }))
}

/// What a settings change did to the layout: the parts that changed (`page`, `preset`,
/// `style:<id>`), or `None`.
pub fn layout_changes(
    old: Option<&csm::layout::PaperLayout>,
    new: Option<&csm::layout::PaperLayout>,
) -> Option<Vec<String>> {
    let d = csm::layout::PaperLayout::default();
    let (o, n) = (old.unwrap_or(&d), new.unwrap_or(&d));
    let mut out = Vec::new();
    if o.preset != n.preset {
        out.push("preset".to_string());
    }
    if o.page != n.page {
        out.push("page".to_string());
    }
    if o.captions != n.captions {
        out.push("captions".to_string());
    }
    let ids: BTreeSet<&String> = o.styles.keys().chain(n.styles.keys()).collect();
    for id in ids {
        if o.styles.get(id) != n.styles.get(id) {
            out.push(format!("style:{id}"));
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_numbering_is_a_layout_change_and_crop_attributes_are_checked() {
        let with = |v: Value| -> csm::layout::PaperLayout { serde_json::from_value(v).expect("layout") };
        let plain = with(json!({ "page": {}, "styles": {} }));
        let chaptered = with(json!({ "page": {}, "styles": {}, "captions": { "table": "period" } }));
        assert_eq!(
            layout_changes(Some(&plain), Some(&chaptered)),
            Some(vec!["captions".to_string()])
        );
        assert_eq!(layout_changes(Some(&chaptered), Some(&chaptered)), None);
        let attrs = |v: Value| v.as_object().cloned().expect("object");
        assert!(check_attrs(
            "image",
            &attrs(json!({ "cropTop": 12.5, "rotate": 180, "flipV": true })),
            None
        )
        .is_ok());
        assert!(check_attrs("image", &attrs(json!({ "cropTop": 50, "cropBottom": 46 })), None).is_err());
        assert!(check_attrs("image", &attrs(json!({ "rotate": 30 })), None).is_err());
        assert!(check_attrs("image", &attrs(json!({ "rotate": -90 })), None).is_err());
        assert!(check_attrs("tableOfContents", &attrs(json!({ "kind": "listings" })), None).is_ok());
    }
}

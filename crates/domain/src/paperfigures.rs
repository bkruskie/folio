//! `paperfigures`: a Glass Screen figure (or a whole picture source) in the paper, with its
//! label and the source credit written in the paper's citation style by `crates/cite`.
//!
//! * **Stored as structure, rendered when shown.** A placed figure is one `image` node with
//!   `figure: true`, the student's `figureTitle`, the printed `figurePage` they typed, and the
//!   `sourceId` it credits. Its number ("Figure 3") is its place among the paper's pictures,
//!   counted when the paper is shown or exported ([`expand`]), so figures renumber when moved,
//!   added or removed; its credit is formatted from the source record in the paper's style at
//!   that moment, so changing the style re-renders every credit. Nothing about the label or the
//!   credit is stored as text.
//! * **Older papers** (figures placed before this, as an image plus caption text) keep their
//!   written captions as they are: they are read in their old shape and still counted in the
//!   numbering, but their caption text is the student's and is never rewritten.
//! * **Alt text** comes from the student's own description of the figure ("Your description"),
//!   never from a model's reading; with no description it is left empty for the student to write.
//! * **Credit** is formatted from the source's recorded fields; nothing is invented (missing
//!   fields are listed). With no source record there is no credit, and the reason is given.
//! * **Page**: only a page the student typed (the page as printed in the source). A PDF's page
//!   index is not the printed page number, so it is never used on its own.
//! * **IEEE** credits by reference number, which only the whole paper knows, so its caption
//!   carries a `citation` node that export numbers; the other styles write the credit as text.

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::layout::{CaptionCounter, CaptionKind, CaptionNumber, CaptionSetup, ChapterSeparator};
use csm::{kinds, CitationStyle, Id, TextRun};

/// What to place: a saved figure (evidence of kind figure) or a whole picture source.
#[derive(Debug, Clone, Deserialize)]
pub struct PlacementRequest {
    pub evidence_id: Option<String>,
    pub asset_id: Option<String>,
    pub style: Option<String>,
    /// The figure's number where it would go (for the preview only; never stored).
    #[serde(default = "one")]
    pub number: u32,
    /// The student's title for the figure; may be empty.
    #[serde(default)]
    pub title: String,
    /// The page in the source, as printed, when the student typed one.
    #[serde(default)]
    pub page: Option<String>,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Serialize)]
pub struct Placement {
    pub asset_id: String,
    pub evidence_id: Option<String>,
    pub source_id: Option<String>,
    /// From the student's description; empty when they have not written one.
    pub alt: String,
    /// The block to insert: one `image` node carrying the figure's structure.
    pub nodes: Vec<Value>,
    /// The label at that place (preview; the paper numbers figures by order).
    pub label: String,
    /// Fields the credit needs that the source record lacks, in words.
    pub missing: Vec<String>,
    /// Why there is no credit, when there is none.
    pub note: Option<String>,
    /// The credit as plain text (for the preview).
    pub credit: Option<String>,
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn text(t: &str, mark: Option<&str>) -> Option<Value> {
    if t.is_empty() {
        return None;
    }
    Some(match mark {
        Some(m) => json!({ "type": "text", "text": t, "marks": [{ "type": m }] }),
        None => json!({ "type": "text", "text": t }),
    })
}

fn runs(rs: &[TextRun]) -> Vec<Value> {
    rs.iter()
        .filter_map(|r| text(&r.text, r.italic.then_some("italic")))
        .collect()
}

/// Build the placement. `Err` carries a reason in words.
pub fn placement(conn: &Connection, req: &PlacementRequest) -> Result<Placement, String> {
    let style = req
        .style
        .as_deref()
        .and_then(CitationStyle::parse)
        .unwrap_or(CitationStyle::Apa7);
    if req.number == 0 || req.number > 10_000 {
        return Err("A figure number must be 1 or more.".into());
    }
    let title = req.title.trim();
    if title.chars().count() > 500 {
        return Err("The figure's title is too long.".into());
    }
    let page = req
        .page
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string);
    if page.as_ref().is_some_and(|p| p.chars().count() > 40) {
        return Err("The page is too long.".into());
    }
    let read = |_| "Folio could not read the figure.".to_string();
    // What is placed, and which source it credits.
    let (asset, evidence, source, alt) = match (&req.evidence_id, &req.asset_id) {
        (Some(e), _) => {
            let id: Id<kinds::Evidence> = e.parse().map_err(|_| "That is not a figure.".to_string())?;
            let f = crate::vision::figure(conn, id)
                .map_err(read)?
                .ok_or("That figure does not exist in this project.")?;
            let ev = crate::research::evidence_item(conn, id)
                .map_err(read)?
                .ok_or("That figure does not exist in this project.")?;
            (
                f.asset_id.to_string(),
                Some(id.to_string()),
                ev.source_id.map(|s| s.to_string()),
                f.your_description.unwrap_or_default(),
            )
        }
        (None, Some(a)) => {
            let id: Id<kinds::SourceAsset> = a.parse().map_err(|_| "That is not a file.".to_string())?;
            let file = crate::assets::get(conn, id)
                .map_err(read)?
                .ok_or("That file is not in this project.")?;
            if !crate::vision::is_image(&file.media_type) {
                return Err("Only pictures and saved figures can be placed in the paper.".into());
            }
            let src: Option<String> = conn
                .query_row(crate::sourcemgr::SOURCE_OF_ASSET, [id.to_string()], |r| r.get(0))
                .optional()
                .map_err(read)?;
            (id.to_string(), None, src, String::new())
        }
        (None, None) => return Err("Choose a figure or a picture.".into()),
    };
    let mut image_attrs = json!({
        "segmentId": seg(), "assetId": asset, "alt": alt,
        "figure": true, "figureTitle": title, "figurePage": page,
    });
    if let Some(e) = &evidence {
        image_attrs["evidenceId"] = json!(e);
    }
    if let Some(s) = &source {
        image_attrs["sourceId"] = json!(s);
    }
    let image = json!({ "type": "image", "attrs": image_attrs });
    let cap = caption(conn, style, req.number, &image)?;
    Ok(Placement {
        asset_id: asset,
        evidence_id: evidence,
        source_id: source,
        alt,
        nodes: vec![image],
        label: cap.label,
        missing: cap.missing,
        note: cap.note,
        credit: cap.credit,
    })
}

/// A figure's label and credit, as rendered now (for the paper on screen and for export).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FigureCaption {
    /// "Figure 3" (APA), "Fig. 3." (MLA, IEEE), "Figure 3." (Chicago).
    pub label: String,
    /// The student's title, as typed.
    pub title: String,
    /// The credit in the style (IEEE: the reference entry, credited in the paper as
    /// "Reproduced from [n]"); none without a source record.
    pub credit_runs: Option<Vec<TextRun>>,
    pub credit: Option<String>,
    /// Fields the credit needs that the source record lacks, in words.
    pub missing: Vec<String>,
    /// Why there is no credit, when there is none.
    pub note: Option<String>,
    /// APA puts the label and title above the figure and the note below; the others put one
    /// caption below.
    pub above: bool,
    /// Where the label (and title) go: the style's place (APA above, the others below) unless
    /// the student chose a position in References › Insert caption (`captionPosition`,
    /// ADR-0074). APA's note with the credit stays below the figure either way.
    pub label_above: bool,
    /// IEEE credits through a citation numbered with the reference list.
    pub by_reference: bool,
}

fn str_attr<'a>(image: &'a Value, k: &str) -> Option<&'a str> {
    image.pointer(&format!("/attrs/{k}")).and_then(Value::as_str)
}

/// Is this a figure stored as structure (placed since figures renumber)?
pub fn is_structured(image: &Value) -> bool {
    image.get("type").and_then(Value::as_str) == Some("image")
        && image.pointer("/attrs/figure").and_then(Value::as_bool) == Some(true)
}

/// The label and credit of a figure `image` node at `number`, in `style`.
pub fn caption(
    conn: &Connection,
    style: CitationStyle,
    number: u32,
    image: &Value,
) -> Result<FigureCaption, String> {
    caption_numbered(conn, style, &number.to_string(), image)
}

/// [`caption`] with the number already written ("2-3" when figures are numbered with chapters).
pub fn caption_numbered(
    conn: &Connection,
    style: CitationStyle,
    number: &str,
    image: &Value,
) -> Result<FigureCaption, String> {
    let read = |_| "Folio could not read the figure's source.".to_string();
    let title = str_attr(image, "figureTitle").unwrap_or("").trim().to_string();
    let page = str_attr(image, "figurePage")
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let src = match str_attr(image, "sourceId") {
        Some(s) => {
            let id: Id<kinds::Source> = s
                .parse()
                .map_err(|_| "The figure names a malformed source.".to_string())?;
            crate::research::source(conn, id).map_err(read)?
        }
        None => None,
    };
    let credit = src.as_ref().map(|s| {
        cite::figure_credit(
            style,
            &cite::Source {
                key: s.id.to_string(),
                kind: s.kind,
                fields: s.fields.clone(),
            },
            page,
        )
    });
    let note = src.is_none().then(|| {
        "This picture has no source record, so Folio wrote no credit. Add its source (who made it, when, where it was published) and Folio will credit it, or write the credit yourself.".to_string()
    });
    Ok(FigureCaption {
        label: cite::figure_label_text(style, number),
        title,
        credit_runs: credit.as_ref().map(|c| c.runs.clone()),
        credit: credit.as_ref().map(|c| cite::plain(&c.runs)),
        missing: credit.as_ref().map(|c| c.missing.clone()).unwrap_or_default(),
        note,
        above: style == CitationStyle::Apa7,
        label_above: match str_attr(image, "captionPosition") {
            Some("above") => true,
            Some("below") => false,
            _ => style == CitationStyle::Apa7,
        },
        by_reference: style == CitationStyle::Ieee,
    })
}

fn caption_node(content: Vec<Value>) -> Value {
    json!({ "type": "caption", "attrs": { "segmentId": seg() }, "content": content })
}

/// The caption blocks of a figure, to write around its image: (above, below).
pub fn caption_blocks(cap: &FigureCaption, image: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut above = Vec::new();
    let mut below = Vec::new();
    if cap.above {
        // APA 7: the number in bold, the title in italics on the next line, above the figure;
        // the note with the credit below it.
        let mut line: Vec<Value> = text(&cap.label, Some("bold")).into_iter().collect();
        if !cap.title.is_empty() {
            line.push(json!({ "type": "hardBreak" }));
            line.extend(text(&cap.title, Some("italic")));
        }
        if cap.label_above {
            above.push(caption_node(line));
        } else {
            below.push(caption_node(line));
        }
        if let Some(r) = &cap.credit_runs {
            below.push(caption_node(runs(r)));
        }
        return (above, below);
    }
    // MLA, Chicago, IEEE: one caption under the figure: label, title, credit.
    let mut head = format!("{} ", cap.label);
    if !cap.title.is_empty() {
        head.push_str(cap.title.trim_end_matches('.'));
        head.push_str(". ");
    }
    let mut line: Vec<Value> = Vec::new();
    match (&cap.credit_runs, str_attr(image, "sourceId"), cap.by_reference) {
        (Some(_), Some(s), true) => {
            line.extend(text(&format!("{head}Reproduced from"), None));
            line.push(json!({ "type": "citation", "attrs": {
                "citationId": Id::<kinds::Citation>::new().to_string(),
                "claimId": null,
                "evidenceIds": str_attr(image, "evidenceId").into_iter().collect::<Vec<_>>(),
                "sourceIds": [s],
                "locator": str_attr(image, "figurePage").map(str::trim).filter(|p| !p.is_empty()),
            }}));
            line.extend(text(".", None));
        }
        (Some(r), _, _) => {
            line.extend(text(&head, None));
            line.extend(runs(r));
        }
        _ => line.extend(text(head.trim_end(), None)),
    }
    if cap.label_above {
        above.push(caption_node(line));
    } else {
        below.push(caption_node(line));
    }
    (above, below)
}

/// The paper as it is shown and exported: every structured figure written out with its label
/// (numbered by its place among the paper's pictures and charts) and its credit in `style`.
/// Older figures (image plus written caption) are left as written but counted. Read-only.
pub fn expand(conn: &Connection, body: &Value, style: CitationStyle) -> Result<Value, String> {
    expand_numbered(conn, body, style, None)
}

/// [`expand`] with the paper's caption numbering (figures numbered with chapters, wave 17).
pub fn expand_numbered(
    conn: &Connection,
    body: &Value,
    style: CitationStyle,
    captions: Option<&CaptionSetup>,
) -> Result<Value, String> {
    fn go(
        conn: &Connection,
        n: &Value,
        style: CitationStyle,
        count: &mut CaptionCounter,
    ) -> Result<Value, String> {
        let mut out = n.clone();
        let Some(kids) = n.get("content").and_then(Value::as_array) else {
            return Ok(out);
        };
        let mut next = Vec::with_capacity(kids.len());
        for k in kids {
            match k.get("type").and_then(Value::as_str) {
                Some("heading") => {
                    count.heading(k.pointer("/attrs/level").and_then(Value::as_u64).unwrap_or(1));
                }
                // A chart from a table is a figure too (ADR-0075): counted as the export counts it.
                Some("chart") => {
                    count.next(CaptionKind::Figure);
                }
                Some("image") => {
                    let number = count.next(CaptionKind::Figure);
                    if is_structured(k) {
                        let cap = caption_numbered(conn, style, &number.plain(), k)?;
                        let (above, below) = caption_blocks(&cap, k);
                        next.extend(above);
                        next.push(k.clone());
                        next.extend(below);
                        continue;
                    }
                }
                _ => {}
            }
            next.push(go(conn, k, style, count)?);
        }
        out["content"] = Value::Array(next);
        Ok(out)
    }
    go(conn, body, style, &mut CaptionCounter::new(captions))
}

/// `figure.caption {style, number, image}`: one figure's label and credit as the paper shows it.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CaptionRequest {
    pub style: Option<String>,
    pub number: u32,
    /// The chapter, when figures are numbered with chapters ("Figure 2-3"), and its separator.
    #[serde(default)]
    pub chapter: Option<u32>,
    #[serde(default)]
    pub separator: Option<ChapterSeparator>,
    /// The figure's `image` node attributes (as in the paper).
    pub attrs: Value,
}

pub fn caption_for(conn: &Connection, req: &CaptionRequest) -> Result<FigureCaption, String> {
    let style = req
        .style
        .as_deref()
        .and_then(CitationStyle::parse)
        .unwrap_or(CitationStyle::Apa7);
    if req.number == 0 || req.number > 10_000 || req.chapter.is_some_and(|c| c > 10_000) {
        return Err("A figure number must be 1 or more.".into());
    }
    let number = CaptionNumber {
        chapter: req
            .chapter
            .map(|c| (c, req.separator.unwrap_or(ChapterSeparator::Hyphen))),
        n: req.number,
    };
    caption_numbered(
        conn,
        style,
        &number.plain(),
        &json!({ "type": "image", "attrs": req.attrs }),
    )
}

/// A figure's caption as the paper shows it on screen: the label and credit, plus the very
/// caption blocks export writes around the picture ([`caption_blocks`]), so the page on screen
/// and the exported paper put the same words in the same order and the same places.
#[derive(Debug, Clone, Serialize)]
pub struct CaptionView {
    #[serde(flatten)]
    pub caption: FigureCaption,
    /// `caption` nodes written above the picture (APA's label and title by default).
    pub above_blocks: Vec<Value>,
    /// `caption` nodes written below it (APA's note; MLA's, Chicago's and IEEE's one caption).
    pub below_blocks: Vec<Value>,
}

/// `figure.caption`: [`caption_for`] with the blocks export writes ([`caption_blocks`]).
pub fn caption_view(conn: &Connection, req: &CaptionRequest) -> Result<CaptionView, String> {
    let caption = caption_for(conn, req)?;
    let image = json!({ "type": "image", "attrs": req.attrs });
    let (above_blocks, below_blocks) = caption_blocks(&caption, &image);
    Ok(CaptionView {
        caption,
        above_blocks,
        below_blocks,
    })
}

// ---------------------------------------------------------------------------------------------
// Older figures (ADR-0042 §4): a picture with written caption paragraphs, converted to the
// figure node with the student's confirmation.

/// An older figure found in the paper, and what converting it would keep.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct OldFigure {
    /// The picture's passage id (kept by the converted figure).
    pub segment_id: String,
    /// The caption passages that go (their words are kept in `title` where they are not Folio's).
    pub caption_segments: Vec<String>,
    /// The captions as written, one per line.
    pub caption_text: String,
    /// The words that differ from what Folio generates (label and credit): the figure's title.
    pub title: String,
    /// The printed page found inside Folio's credit, when there was one.
    pub page: Option<String>,
    /// Folio's label was found and left out.
    pub label_found: bool,
    /// Folio's credit was found and left out (it is written again from the source record).
    pub credit_found: bool,
    /// Why this figure cannot be converted, when it cannot (it then stays as written).
    pub refused: Option<String>,
}

const PAGE_MARK: &str = "\u{E000}";
const CITE_MARK: char = '\u{FFFC}';

fn ty(n: &Value) -> &str {
    n.get("type").and_then(Value::as_str).unwrap_or("")
}

fn seg_id(n: &Value) -> Option<&str> {
    n.pointer("/attrs/segmentId").and_then(Value::as_str)
}

/// A caption's words: text as written, a line break for `hardBreak`, a mark for a citation (its
/// locator kept so a page can be read back from an IEEE credit).
fn caption_words(n: &Value, out: &mut String, locators: &mut Vec<Option<String>>) {
    match ty(n) {
        "text" => out.push_str(n.get("text").and_then(Value::as_str).unwrap_or("")),
        "hardBreak" => out.push('\n'),
        "citation" => {
            out.push(CITE_MARK);
            locators.push(
                n.pointer("/attrs/locator")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            );
        }
        "footnote" => {}
        _ => {
            for k in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                caption_words(k, out, locators);
            }
        }
    }
}

/// Remove Folio's label ("Figure 3", "Figure 3.", "Fig. 3.") from the start of a caption line.
fn strip_label(s: &str) -> Option<String> {
    let t = s.trim_start();
    let rest = t.strip_prefix("Figure ").or_else(|| t.strip_prefix("Fig. "))?;
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 {
        return None;
    }
    let rest = &rest[digits..];
    let rest = rest.strip_prefix('.').unwrap_or(rest);
    Some(rest.to_string())
}

/// Find Folio's generated credit `gen` (where [`PAGE_MARK`] stands for the page) in `text`;
/// return the text without it and the page.
fn strip_credit(text: &str, gen: &str) -> Option<(String, Option<String>)> {
    if gen.trim().is_empty() {
        return None;
    }
    match gen.split_once(PAGE_MARK) {
        None => {
            let at = text.find(gen)?;
            Some((format!("{}{}", &text[..at], &text[at + gen.len()..]), None))
        }
        Some((pre, post)) => {
            let mut from = 0;
            while let Some(i) = text[from..].find(pre).map(|i| i + from) {
                let after = i + pre.len();
                if let Some(j) = text[after..].find(post).map(|j| j + after) {
                    let page = &text[after..j];
                    if !page.trim().is_empty() && page.chars().count() <= 40 && !page.contains('\n') {
                        return Some((
                            format!("{}{}", &text[..i], &text[j + post.len()..]),
                            Some(page.trim().to_string()),
                        ));
                    }
                }
                from = after;
            }
            None
        }
    }
}

/// Tidy what is left of a caption into a title: whitespace collapsed, separators Folio wrote
/// around the parts ("." and ":" at either end) removed. The student's words are not changed.
fn tidy(s: &str) -> String {
    let joined = s.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .trim_matches(|c: char| c == '.' || c == ':' || c == ' ' || c == ',')
        .to_string()
}

/// Read one older figure: its picture and caption nodes.
fn read_old(conn: &Connection, image: &Value, captions: &[&Value]) -> Result<OldFigure, String> {
    let mut lines = Vec::new();
    let mut locators = Vec::new();
    for c in captions {
        let mut s = String::new();
        caption_words(c, &mut s, &mut locators);
        lines.push(s);
    }
    let caption_text = lines.join("\n").replace(CITE_MARK, "[citation]");
    // The label: at the start of the first caption that has one.
    let mut label_found = false;
    for l in lines.iter_mut() {
        if let Some(rest) = strip_label(l) {
            *l = rest;
            label_found = true;
            break;
        }
    }
    let mut text = lines.join("\n");
    // The credit: Folio's credit in any style for the figure's source, with or without a page.
    let mut credit_found = false;
    let mut page = None;
    if let Some(s) = str_attr(image, "sourceId") {
        if let Ok(id) = s.parse::<Id<kinds::Source>>() {
            if let Some(src) = crate::research::source(conn, id)
                .map_err(|_| "Folio could not read the figure's source.".to_string())?
            {
                let source = cite::Source {
                    key: src.id.to_string(),
                    kind: src.kind,
                    fields: src.fields.clone(),
                };
                'styles: for style in CitationStyle::ALL {
                    for with_page in [true, false] {
                        let gen = cite::plain(
                            &cite::figure_credit(style, &source, with_page.then_some(PAGE_MARK)).runs,
                        );
                        if let Some((rest, p)) = strip_credit(&text, &gen) {
                            text = rest;
                            page = p;
                            credit_found = true;
                            break 'styles;
                        }
                    }
                }
            }
        }
        // IEEE: "Reproduced from" and the citation of the figure's source.
        if !credit_found {
            if let Some(i) = text.find(&format!("Reproduced from{CITE_MARK}")) {
                let n = text[..i].matches(CITE_MARK).count();
                page = locators.get(n).cloned().flatten();
                let end = i + "Reproduced from".len() + CITE_MARK.len_utf8();
                text = format!("{}{}", &text[..i], &text[end..]);
                credit_found = true;
            }
        }
    }
    let title = tidy(&text.replace(CITE_MARK, "[citation]"));
    let refused = (title.chars().count() > 500).then(|| {
        "Its caption has more than 500 characters of your own words, more than a figure title holds. It stays as written."
            .to_string()
    });
    Ok(OldFigure {
        segment_id: seg_id(image).unwrap_or_default().to_string(),
        caption_segments: captions
            .iter()
            .filter_map(|c| seg_id(c).map(str::to_string))
            .collect(),
        caption_text,
        title,
        page,
        label_found,
        credit_found,
        refused,
    })
}

/// For each child list: (image index, caption indices) of every older figure — a picture that
/// is not a structured figure, with the captions right after it and, when not already another
/// picture's, the caption right before it.
fn old_in(kids: &[Value]) -> Vec<(usize, Vec<usize>)> {
    let mut claimed = vec![false; kids.len()];
    let mut out = Vec::new();
    for (i, k) in kids.iter().enumerate() {
        if ty(k) != "image" || is_structured(k) {
            continue;
        }
        let mut caps = Vec::new();
        let mut j = i + 1;
        while j < kids.len() && ty(&kids[j]) == "caption" {
            caps.push(j);
            claimed[j] = true;
            j += 1;
        }
        out.push((i, caps));
    }
    for (i, caps) in out.iter_mut() {
        if *i > 0 && ty(&kids[*i - 1]) == "caption" && !claimed[*i - 1] {
            claimed[*i - 1] = true;
            caps.insert(0, *i - 1);
        }
    }
    out.retain(|(_, caps)| !caps.is_empty());
    out
}

/// The older figures in a paper (read-only), in document order.
pub fn old_figures(conn: &Connection, body: &Value) -> Result<Vec<OldFigure>, String> {
    fn go(conn: &Connection, n: &Value, out: &mut Vec<OldFigure>) -> Result<(), String> {
        let Some(kids) = n.get("content").and_then(Value::as_array) else {
            return Ok(());
        };
        let found = old_in(kids);
        for (i, k) in kids.iter().enumerate() {
            if let Some((_, caps)) = found.iter().find(|(at, _)| *at == i) {
                let caps: Vec<&Value> = caps.iter().map(|c| &kids[*c]).collect();
                out.push(read_old(conn, k, &caps)?);
            } else {
                go(conn, k, out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    go(conn, body, &mut out)?;
    Ok(out)
}

/// Convert the older figures the student confirmed (by picture passage id) to figure nodes: the
/// caption passages go, the picture keeps its id, alt text, source and evidence, and gains
/// `figure: true`, the title (the caption words that are not Folio's) and the page found in
/// Folio's credit. Every id named must be an older figure that can be converted.
pub fn convert_old(
    conn: &Connection,
    body: &Value,
    confirmed: &[String],
) -> Result<(Value, Vec<OldFigure>), String> {
    let all = old_figures(conn, body)?;
    for id in confirmed {
        match all.iter().find(|f| &f.segment_id == id) {
            None => {
                return Err(
                    "That picture is not an older figure in this version of the paper. Nothing was changed."
                        .into(),
                )
            }
            Some(f) if f.refused.is_some() => return Err(f.refused.clone().unwrap_or_default()),
            Some(_) => {}
        }
    }
    let chosen: Vec<OldFigure> = all
        .into_iter()
        .filter(|f| confirmed.contains(&f.segment_id))
        .collect();
    fn go(n: &Value, chosen: &[OldFigure]) -> Value {
        let mut out = n.clone();
        let Some(kids) = n.get("content").and_then(Value::as_array) else {
            return out;
        };
        let found = old_in(kids);
        let mut drop = std::collections::HashSet::new();
        let mut converted = std::collections::HashMap::new();
        for (i, caps) in &found {
            let Some(f) = seg_id(&kids[*i]).and_then(|s| chosen.iter().find(|f| f.segment_id == s)) else {
                continue;
            };
            drop.extend(caps.iter().copied());
            let mut img = kids[*i].clone();
            let attrs = img["attrs"].as_object_mut();
            if let Some(a) = attrs {
                a.insert("figure".into(), json!(true));
                a.insert("figureTitle".into(), json!(f.title));
                a.insert("figurePage".into(), json!(f.page));
            }
            converted.insert(*i, img);
        }
        let next: Vec<Value> = kids
            .iter()
            .enumerate()
            .filter(|(i, _)| !drop.contains(i))
            .map(|(i, k)| converted.remove(&i).unwrap_or_else(|| go(k, chosen)))
            .collect();
        out["content"] = Value::Array(next);
        out
    }
    Ok((go(body, &chosen), chosen))
}

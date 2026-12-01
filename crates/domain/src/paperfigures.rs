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
                .query_row(
                    "SELECT id FROM sources WHERE asset_id = ?1 ORDER BY created_at LIMIT 1",
                    [id.to_string()],
                    |r| r.get(0),
                )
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
        label: cite::figure_label(style, number),
        title,
        credit_runs: credit.as_ref().map(|c| c.runs.clone()),
        credit: credit.as_ref().map(|c| cite::plain(&c.runs)),
        missing: credit.as_ref().map(|c| c.missing.clone()).unwrap_or_default(),
        note,
        above: style == CitationStyle::Apa7,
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
        above.push(caption_node(line));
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
    below.push(caption_node(line));
    (above, below)
}

/// The paper as it is shown and exported: every structured figure written out with its label
/// (numbered by its place among the paper's pictures) and its credit in `style`. Older figures
/// (image plus written caption) are left as written but counted. Read-only.
pub fn expand(conn: &Connection, body: &Value, style: CitationStyle) -> Result<Value, String> {
    fn go(conn: &Connection, n: &Value, style: CitationStyle, count: &mut u32) -> Result<Value, String> {
        let mut out = n.clone();
        let Some(kids) = n.get("content").and_then(Value::as_array) else {
            return Ok(out);
        };
        let mut next = Vec::with_capacity(kids.len());
        for k in kids {
            if k.get("type").and_then(Value::as_str) == Some("image") {
                *count += 1;
                if is_structured(k) {
                    let cap = caption(conn, style, *count, k)?;
                    let (above, below) = caption_blocks(&cap, k);
                    next.extend(above);
                    next.push(k.clone());
                    next.extend(below);
                    continue;
                }
            }
            next.push(go(conn, k, style, count)?);
        }
        out["content"] = Value::Array(next);
        Ok(out)
    }
    go(conn, body, style, &mut 0)
}

/// `figure.caption {style, number, image}`: one figure's label and credit as the paper shows it.
#[derive(Debug, Clone, Deserialize)]
pub struct CaptionRequest {
    pub style: Option<String>,
    pub number: u32,
    /// The figure's `image` node attributes (as in the paper).
    pub attrs: Value,
}

pub fn caption_for(conn: &Connection, req: &CaptionRequest) -> Result<FigureCaption, String> {
    let style = req
        .style
        .as_deref()
        .and_then(CitationStyle::parse)
        .unwrap_or(CitationStyle::Apa7);
    if req.number == 0 || req.number > 10_000 {
        return Err("A figure number must be 1 or more.".into());
    }
    caption(
        conn,
        style,
        req.number,
        &json!({ "type": "image", "attrs": req.attrs }),
    )
}

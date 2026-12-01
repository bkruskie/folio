//! `paperfigures`: a Glass Screen figure (or a whole picture source) made ready to place in the
//! paper: the `image` node and its caption(s), with the label and the source credit written in
//! the paper's citation style by `crates/cite`. Read-only: the window inserts the nodes and the
//! next `document.save` records them like any other change.
//!
//! * **Alt text** comes from the student's own description of the figure ("Your description"),
//!   never from a model's reading; with no description it is left empty for the student to write.
//! * **Credit** is formatted from the source's recorded fields; nothing is invented (missing
//!   fields are listed). With no source record there is no credit, and the reason is given.
//! * **Page**: only a page the student typed (the page as printed in the source). A PDF's page
//!   index is not the printed page number, so it is never used on its own.
//! * **IEEE** credits by reference number, which only the whole paper knows, so its caption
//!   carries a `citation` node that export numbers; the other styles write the credit as text.
//!   The image names its source (`sourceId`) so export lists that source in the references.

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
    /// The figure's number in the paper (the window counts the figures before the cursor).
    pub number: u32,
    /// The student's title for the figure; may be empty.
    #[serde(default)]
    pub title: String,
    /// The page in the source, as printed, when the student typed one.
    #[serde(default)]
    pub page: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Placement {
    pub asset_id: String,
    pub evidence_id: Option<String>,
    pub source_id: Option<String>,
    /// From the student's description; empty when they have not written one.
    pub alt: String,
    /// The blocks to insert, in order (caption above for APA, the image, the caption below).
    pub nodes: Vec<Value>,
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

fn caption(content: Vec<Value>) -> Value {
    json!({ "type": "caption", "attrs": { "segmentId": seg() }, "content": content })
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
    let src = match &source {
        Some(s) => {
            let id: Id<kinds::Source> = s.parse().map_err(|_| read(rusqlite::Error::InvalidQuery))?;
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
            page.as_deref(),
        )
    });
    let note = src.is_none().then(|| {
        "This picture has no source record, so Folio wrote no credit. Add its source (who made it, when, where it was published) and place it again, or write the credit yourself.".to_string()
    });
    let mut image_attrs = json!({ "segmentId": seg(), "assetId": asset, "alt": alt });
    if let Some(e) = &evidence {
        image_attrs["evidenceId"] = json!(e);
    }
    if let Some(s) = &source {
        image_attrs["sourceId"] = json!(s);
    }
    let image = json!({ "type": "image", "attrs": image_attrs });
    let label = cite::figure_label(style, req.number);
    let mut nodes = Vec::new();
    match style {
        CitationStyle::Apa7 => {
            // APA 7: the number in bold, the title in italics on the next line, above the figure;
            // the note with the credit below it.
            let mut above: Vec<Value> = text(&label, Some("bold")).into_iter().collect();
            if !title.is_empty() {
                above.push(json!({ "type": "hardBreak" }));
                above.extend(text(title, Some("italic")));
            }
            nodes.push(caption(above));
            nodes.push(image);
            if let Some(c) = &credit {
                nodes.push(caption(runs(&c.runs)));
            }
        }
        _ => {
            // MLA, Chicago, IEEE: one caption under the figure: label, title, credit.
            let mut line = format!("{label} ");
            if !title.is_empty() {
                line.push_str(title.trim_end_matches('.'));
                line.push_str(". ");
            }
            let mut below: Vec<Value> = Vec::new();
            match (&credit, &source, style) {
                (Some(_), Some(s), CitationStyle::Ieee) => {
                    below.extend(text(&format!("{line}Reproduced from"), None));
                    below.push(json!({ "type": "citation", "attrs": {
                        "citationId": Id::<kinds::Citation>::new().to_string(),
                        "claimId": null,
                        "evidenceIds": evidence.iter().collect::<Vec<_>>(),
                        "sourceIds": [s],
                        "locator": page,
                    }}));
                    below.extend(text(".", None));
                }
                (Some(c), _, _) => {
                    below.extend(text(&line, None));
                    below.extend(runs(&c.runs));
                }
                _ => below.extend(text(line.trim_end(), None)),
            }
            nodes.push(image);
            nodes.push(caption(below));
        }
    }
    Ok(Placement {
        asset_id: asset,
        evidence_id: evidence,
        source_id: source,
        alt,
        nodes,
        missing: credit.as_ref().map(|c| c.missing.clone()).unwrap_or_default(),
        note,
        credit: credit.as_ref().map(|c| cite::plain(&c.runs)),
    })
}

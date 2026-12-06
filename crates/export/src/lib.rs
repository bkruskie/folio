//! # export — Folio's paper exports
//!
//! [`render`] turns a document (the TipTap/ProseMirror JSON contract), its settings, the sources
//! it cites and its pictures (decoded) into **DOCX, PDF, HTML, Markdown or plain text**. It
//! knows nothing about storage: the caller reads the document and hands everything in.
//!
//! The body is first turned into one layout model ([`model`]): front matter for the style (an
//! APA 7 student title page, an MLA heading block…), the text with citations formatted, the
//! reference list on its own page with hanging indents, and notes. Each format then writes that
//! model, so every format carries the same words.
//!
//! Every paragraph carries its named style (Normal, Title, Heading 1–6, Quote, Caption,
//! Abstract, References) and its own formatting; the paper has sections with their page setup,
//! headers and footers (ADR-0047).
//!
//! Everything is written by hand. DOCX is a stored ZIP of WordprocessingML with real styles,
//! sections, Word numbering for lists, fields for page numbers and contents, real footnotes and
//! hyperlinks. PDF embeds Liberation Serif/Sans/Mono and Source Serif 4 (SIL OFL 1.1, bundled
//! in `fonts/`) as subsetted TrueType fonts with a Unicode map, lays out columns and sections,
//! places footnotes at the foot of their page, makes web addresses and DOIs live links, and
//! embeds every picture as Flate samples (alpha as a soft mask). Pictures arrive already
//! decoded (in the limited extractor child, never here) as [`Picture`]s. The only outside crates are `miniz_oxide` (Flate) and `png`
//! (decoding), both pure safe Rust. Nothing is invented: a citation of a source that is missing
//! is printed visibly as "[missing source]".

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

pub use cite::{CitationStyle, Source};

pub mod chart;
mod docx;
mod feedback;
mod font;
mod html;
pub mod hyphen;
mod img;
mod instructor;
mod mathcode;
mod model;
mod pdf;
pub use pdf::PageStart;
mod report;
mod text;
mod zip;

pub use feedback::{feedback_pdf, FeedbackFacts};
pub use instructor::{instructor_pdf, instructor_pdf_in, ReportBlock, ReportFacts};
pub use model::{
    date_label, find_links, iso_utc, Block, Borders, Cell, Code, CommentNote, CommentReplyNote, Doc, Index,
    IndexEntry, ListMark, PKind, Para, ParaFmt, Run, Section, Start, Style, Table, Toc, TocEntry, Vert,
};
pub use report::{
    citation_report, citation_report_blocks, citation_report_blocks_in, citation_report_in, ReportFormat,
};
/// Read back a DOCX written by Folio (stored ZIP), checking every checksum: name → bytes.
pub use zip::read_stored;

/// What to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Docx,
    Pdf,
    Html,
    Markdown,
    Text,
}

impl Format {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "docx" => Self::Docx,
            "pdf" => Self::Pdf,
            "html" => Self::Html,
            "md" | "markdown" => Self::Markdown,
            "txt" | "text" => Self::Text,
            _ => return None,
        })
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Docx => "docx",
            Self::Pdf => "pdf",
            Self::Html => "html",
            Self::Markdown => "md",
            Self::Text => "txt",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Docx => "Word document",
            Self::Pdf => "PDF",
            Self::Html => "Web page",
            Self::Markdown => "Markdown",
            Self::Text => "Plain text",
        }
    }
}

/// Document settings (the shared contract): `{style, title, author, course, instructor, date,
/// running_head?, layout?}`. Missing values are left out of the title page, never made up.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub style: Option<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    pub course: Option<String>,
    pub instructor: Option<String>,
    pub date: Option<String>,
    pub running_head: Option<String>,
    /// Page setup and named styles (ADR-0047); absent: the style guide's.
    pub layout: Option<csm::layout::PaperLayout>,
}

impl Settings {
    pub fn from_json(v: &Value) -> Self {
        serde_json::from_value(v.clone()).unwrap_or_default()
    }
    pub fn citation_style(&self) -> CitationStyle {
        self.style
            .as_deref()
            .and_then(CitationStyle::parse)
            .unwrap_or(CitationStyle::Apa7)
    }
}

/// The most pixels a picture handed to the export may have (the child sends at most
/// 2,000 px a side; this is a second, generous check).
pub const MAX_PICTURE_PIXELS: u64 = 40_000_000;

/// A picture already decoded in the limited extractor child: 8-bit RGBA samples, row by row.
/// The export never decodes a picture file itself (ADR-0034, ADR-0037).
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Picture {
    /// `None` when the samples are not exactly `width × height × 4` or the picture is empty or
    /// larger than [`MAX_PICTURE_PIXELS`].
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Self> {
        let px = u64::from(width) * u64::from(height);
        (px > 0 && px <= MAX_PICTURE_PIXELS && rgba.len() as u64 == px * 4).then_some(Self {
            width,
            height,
            rgba,
        })
    }
    pub fn width(&self) -> u32 {
        self.width
    }
    pub fn height(&self) -> u32 {
        self.height
    }
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
    /// The picture as a PNG written from its samples (what DOCX and HTML embed).
    pub fn to_png(&self) -> Vec<u8> {
        img::encode_png(self)
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

/// A picture in the paper, by asset id: decoded, or why it could not be (the export then
/// prints a labelled placeholder for that picture alone; the rest of the paper is written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asset {
    Picture(Picture),
    Unreadable(String),
}

impl Asset {
    fn picture(&self) -> Option<&Picture> {
        match self {
            Self::Picture(p) => Some(p),
            Self::Unreadable(_) => None,
        }
    }
}

/// What the paper prints where a picture cannot be shown: the student's alt text and why.
fn placeholder(assets: &Assets, asset_id: &str, alt: &str) -> String {
    match assets.get(asset_id) {
        Some(Asset::Unreadable(why)) => {
            let why = why.trim().trim_end_matches('.');
            format!("[Picture not shown: {alt}. {why}.]")
        }
        _ => format!("[Image not available: {alt}]"),
    }
}

pub type Assets = HashMap<String, Asset>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The body is not a ProseMirror `doc`.
    NotADocument,
}

impl std::fmt::Display for ExportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotADocument => write!(f, "This is not a Folio document body."),
        }
    }
}
impl std::error::Error for ExportError {}

/// Write the paper in `format`. `sources` are the sources it may cite (the reference list
/// shows those cited, in the style's order; IEEE numbers follow the order of first citation).
pub fn render(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
    format: Format,
) -> Result<Vec<u8>, ExportError> {
    render_with_comments(body, settings, sources, assets, format, &[])
}

/// As [`render`], with the paper's comments (ADR-0066): the body's words carry `folioComment`
/// marks with the comments' numbers. DOCX writes real Word comments (anchors, replies, authors,
/// dates, resolved ones marked done); PDF draws open comments as balloons in a margin added to
/// the right of each page; HTML writes margin notes. Markdown and plain text stay clean. With no
/// comments every format is exactly the clean export.
pub fn render_with_comments(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
    format: Format,
    comments: &[CommentNote],
) -> Result<Vec<u8>, ExportError> {
    let assets = &with_charts(body, assets);
    let mut doc = model::build(body, settings, sources)?;
    // Word writes endnotes itself; every other format prints them where they are collected.
    if format != Format::Docx {
        doc.expand_endnotes();
    }
    // Only the comments handed in mark words; PDF and HTML show open ones only (a DOCX keeps
    // resolved ones, marked done, as Word does).
    let shown: Vec<CommentNote> = comments
        .iter()
        .filter(|c| format == Format::Docx || !c.resolved)
        .cloned()
        .collect();
    if !matches!(format, Format::Docx | Format::Pdf | Format::Html) {
        doc.comments.clear();
    } else {
        doc.comments = shown;
    }
    let keep: Vec<u32> = doc.comments.iter().map(|c| c.number).collect();
    let tidy = |runs: &mut Vec<Run>| {
        for r in runs.iter_mut() {
            r.comments.retain(|n| keep.contains(n));
        }
    };
    for b in &mut doc.blocks {
        match b {
            Block::P(p) => tidy(&mut p.runs),
            Block::Table(t) => {
                for c in t.rows.iter_mut().flatten() {
                    tidy(&mut c.runs);
                }
            }
            _ => {}
        }
    }
    for n in doc.notes.iter_mut().chain(doc.endnotes.iter_mut()) {
        tidy(n);
    }
    // Contents lists and page cross-references need the pages: lay the paper out, write the
    // pages in, and again until they settle (a longer number can move a line).
    if doc.needs_pages() {
        for _ in 0..3 {
            let pages = pdf::page_map(&doc, assets);
            if !doc.fill_pages(&pages) {
                break;
            }
        }
    }
    Ok(match format {
        Format::Docx => docx::write(&doc, assets),
        Format::Pdf => pdf::write(&doc, assets),
        Format::Html => html::write(&doc, assets).into_bytes(),
        Format::Markdown => text::markdown(&doc).into_bytes(),
        Format::Text => text::plain(&doc).into_bytes(),
    })
}

/// The pictures handed in, plus each chart of the body drawn from its table's current numbers
/// (ADR-0075), or the reason it cannot be drawn. Borrowed unchanged when the paper has no chart.
fn with_charts<'a>(body: &Value, assets: &'a Assets) -> std::borrow::Cow<'a, Assets> {
    let charts = chart::charts(body);
    if charts.is_empty() {
        return std::borrow::Cow::Borrowed(assets);
    }
    let mut all = assets.clone();
    for n in charts {
        let a = match chart::picture(body, n) {
            Ok(p) => Asset::Picture(p),
            Err(why) => Asset::Unreadable(why),
        };
        all.insert(chart::asset_id(n), a);
    }
    std::borrow::Cow::Owned(all)
}

/// The layout model, for callers that want to inspect it (and for tests).
pub fn layout(body: &Value, settings: &Settings, sources: &[Source]) -> Result<Doc, ExportError> {
    model::build(body, settings, sources)
}

/// Where each page begins, as the PDF export lays the paper out (contents and page
/// cross-references filled in first, as an export does). For the editor's print layout.
pub fn page_starts(
    body: &Value,
    settings: &Settings,
    sources: &[Source],
    assets: &Assets,
) -> Result<Vec<pdf::PageStart>, ExportError> {
    let assets = &with_charts(body, assets);
    let mut doc = model::build(body, settings, sources)?;
    doc.expand_endnotes();
    if doc.needs_pages() {
        for _ in 0..3 {
            let pages = pdf::page_map(&doc, assets);
            if !doc.fill_pages(&pages) {
                break;
            }
        }
    }
    Ok(pdf::page_starts(&doc, assets))
}

/// The page (as printed) of every heading, figure, table and bookmarked passage, as the PDF
/// lays the paper out.
pub fn pages_of(doc: &Doc, assets: &Assets) -> HashMap<String, String> {
    pdf::page_map(doc, assets)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_layout;
#[cfg(test)]
mod tests_refs;
#[cfg(test)]
mod tests_refs2;

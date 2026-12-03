//! # extractor: text from untrusted files (T3.5)
//!
//! Runs in a limited child process (see `runtime`). Protocol, one request per process:
//!
//! * **stdin**: one line of JSON ([`Request`]), then the file's raw bytes. The child never opens
//!   files itself.
//! * **stdout**: one JSON [`Response`]. Exit code 0 even for "this file has no extractable text";
//!   a non-zero exit means the extractor itself failed (crash, limit, bad request).
//!
//! Supported: `text/plain`, `text/markdown`, `application/json` (checked to be valid JSON),
//! `text/html` (the words a reader sees), BibTeX and RIS reference files (kept as written),
//! Word, PowerPoint and Excel (their XML parts; slides and sheets are pages), OpenDocument text
//! (`content.xml`), Rich Text (Folio's own reader, [`rtf`]), EPUB (chapters in reading order),
//! images (`image/png`, `image/jpeg`, `image/webp`: decoded here with size limits, giving their
//! dimensions and a thumbnail; their text comes from OCR in the parent), and `application/pdf`
//! through PDFium (ADR-0019), which also lists the images on each page as figure regions and can
//! render one page to PNG (`mode: "render_page"`) for OCR and figure capture. The
//! PDFium library is loaded only from the path the parent passes in the request (the verified copy
//! bundled with Folio), never from a search path.
//!
//! Encyclopedia files (Kiwix ZIM) and dictionary packs (`.folio-dict`) are read here too, from a
//! file handle the parent hands over as stdin (`--file <request>`, see [`serve_file`]): the
//! parent receives only Folio's index, articles as text, and verified pack entries (ADR-0055).
//!
//! Extracted text has line endings normalised to `\n` and a leading BOM removed. Segments are
//! paragraphs (Markdown headings stand alone; long paragraphs are split at line boundaries).
//! Every locator's `char_start..char_end` slices the extracted text to exactly the segment.

use std::io::{Read, Write};

pub mod details;
pub mod html;
pub mod office;
pub mod pack;
pub mod rtf;
pub mod worddoc;
pub mod xml;
pub mod zim;
pub mod zip;

pub use details::FileDetails;

use csm::TextLocator;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// Largest input accepted (matches the import limit).
pub const MAX_INPUT_BYTES: usize = 256 * 1024 * 1024;
/// A paragraph longer than this is split at line boundaries (or hard-split if one line is longer).
pub const MAX_SEGMENT_CHARS: usize = 2000;
pub const MAX_SEGMENTS: usize = 200_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Request {
    pub version: u32,
    pub media_type: String,
    /// Full path of the PDFium library to use for PDFs.
    #[serde(default)]
    pub pdfium: Option<String>,
    /// `extract` (default) or `render_page` (PDF only: one page as PNG).
    #[serde(default)]
    pub mode: Option<String>,
    /// For `render_page`: the 1-based page.
    #[serde(default)]
    pub page: Option<u32>,
    /// For `render_page`: the longest side in pixels (capped).
    #[serde(default)]
    pub max_px: Option<u32>,
    /// For `render_region`: `[x, y, w, h]` as fractions of the picture or page, origin top left.
    #[serde(default)]
    pub region: Option<[f32; 4]>,
    /// For `zim_article`: the article's path in the file.
    #[serde(default)]
    pub path: Option<String>,
    /// For `zim_index`: check the file's own checksum first (on install).
    #[serde(default)]
    pub check: Option<bool>,
    /// For `zim_texts`: the article place to start from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
}

/// Largest image accepted, in pixels per side and in total (decompression-bomb guard).
pub const MAX_IMAGE_SIDE: u32 = 16_384;
pub const MAX_IMAGE_PIXELS: u64 = 100_000_000;
/// Thumbnails fit in this square.
pub const THUMBNAIL_PX: u32 = 320;
/// Largest rendered page side.
pub const MAX_RENDER_PX: u32 = 4_000;
/// Most figure regions listed for one PDF.
pub const MAX_FIGURES: usize = 2_000;

/// What an image is, read from its own bytes (observed).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageInfo {
    /// `png`, `jpeg` or `webp`, from decoding, not the file name.
    pub format: String,
    pub width: u32,
    pub height: u32,
    /// A PNG thumbnail (longest side at most 320 px), base64.
    pub thumbnail_png: String,
}

/// An image placed on a PDF page: where it is, as fractions of the page (origin top left).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct FigureRegion {
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Everything one extraction found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Extraction {
    pub text: String,
    pub segments: Vec<Segment>,
    pub image: Option<ImageInfo>,
    pub figures: Vec<FigureRegion>,
    /// A PDF's page count.
    pub pages: Option<u32>,
    /// A PDF's text per page, given only when some pages have no text layer (scanned pages in a
    /// mixed PDF), so the parent can read those pages by OCR and rebuild the text page by page.
    pub page_texts: Vec<String>,
    /// What a PDF's document properties say (title, author), as written in the file.
    pub doc_meta: Option<DocMeta>,
    /// Source details read from the file's own structure (see [`details`]).
    pub details: FileDetails,
}

/// A PDF's own document properties, as the file states them. Folio offers them to the student
/// as suggestions only; they are often missing or wrong (a word processor's file name).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
}

/// Why nothing was extracted: a sentence for the student, and a code the parent can act on
/// (`no_text_layer` with the page count: the parent may run OCR on rendered pages).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub reason: String,
    pub code: Option<String>,
    pub pages: Option<u32>,
}

impl From<String> for Refusal {
    fn from(reason: String) -> Self {
        Self {
            reason,
            code: None,
            pages: None,
        }
    }
}

/// Most pages read from one PDF.
pub const MAX_PDF_PAGES: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub locator: TextLocator,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "status", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)] // one answer per process
pub enum Response {
    Extracted {
        version: u32,
        text: String,
        segments: Vec<Segment>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image: Option<ImageInfo>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        figures: Vec<FigureRegion>,
        /// A PDF's page count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<u32>,
        /// A PDF's text per page, when some pages have no text layer (see [`Extraction`]).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        page_texts: Vec<String>,
        /// A PDF's document properties (title, author), when it has any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        doc_meta: Option<DocMeta>,
        /// Source details read from the file's structure.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<FileDetails>,
    },
    /// Source details only (`mode: "detect"`): the file's text is not read again.
    Detected { version: u32, details: FileDetails },
    /// The file was read, but text could not be extracted (user-facing reason).
    Refused {
        version: u32,
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pages: Option<u32>,
    },
    /// A picture decoded for a paper export (`mode: "picture"`): 8-bit RGBA samples, row by
    /// row, base64, its longest side at most the request's `max_px` (ADR-0037, ADR-0034).
    Picture {
        version: u32,
        width: u32,
        height: u32,
        rgba: String,
    },
    /// One PDF page rendered as PNG (`mode: "render_page"`).
    Rendered {
        version: u32,
        png: String,
        width: u32,
        height: u32,
    },
    /// What Folio's own index of a ZIM file needs (`mode: "zim_index"`, file handle).
    ZimIndexed { version: u32, index: zim::ZimIndex },
    /// One encyclopedia article as text (`mode: "zim_article"`, file handle).
    ZimArticle { version: u32, article: zim::ZimArticle },
    /// A dictionary pack that checked out, with every entry (`mode: "pack_verify"`, file handle).
    Pack { version: u32, pack: pack::VerifiedPack },
    /// Whole articles for the full-text index (`mode: "zim_texts"`, file handle, ADR-0063).
    ZimTexts { version: u32, batch: zim::ZimTexts },
}

/// Extract text in-process from text formats (no PDFium needed).
pub fn extract(media_type: &str, bytes: &[u8]) -> Result<(String, Vec<Segment>), String> {
    extract_with(media_type, bytes, None)
}

/// Extract text; `pdfium` is the PDFium library to use for PDFs.
pub fn extract_with(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
) -> Result<(String, Vec<Segment>), String> {
    extract_full(media_type, bytes, pdfium)
        .map(|x| (x.text, x.segments))
        .map_err(|r| r.reason)
}

/// Everything an extraction finds: text, segments, and for images and PDFs what they show.
pub fn extract_full(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
) -> Result<Extraction, Refusal> {
    if media_type.starts_with("image/") {
        let info = image_info(media_type, bytes)?;
        return Ok(Extraction {
            image: Some(info),
            details: details::detect(media_type, bytes, &[]),
            ..Default::default()
        });
    }
    if media_type == "application/pdf" {
        let lib = pdfium.ok_or_else(|| {
            Refusal::from("PDF support files are missing from this installation.".to_string())
        })?;
        return pdf(bytes, lib);
    }
    let x = match media_type {
        m if office::is_container(m) => match office::text(m, bytes)? {
            office::OfficeText::Whole(t) => {
                let text = normalise(&t);
                let segments = segment(&text, false)?;
                Extraction {
                    pages: None,
                    text,
                    segments,
                    ..Default::default()
                }
            }
            office::OfficeText::Pages(p) => {
                let p: Vec<String> = p.iter().map(|t| normalise(t).trim_end().to_string()).collect();
                if p.iter().all(|t| t.trim().is_empty()) {
                    return Err(Refusal::from("This file has no text Folio can read.".to_string()));
                }
                let (text, segments) = join_pages(&p)?;
                Extraction {
                    pages: Some(p.len() as u32),
                    text,
                    segments,
                    ..Default::default()
                }
            }
        },
        "application/msword" => {
            let d = worddoc::parse(bytes)?;
            let text = normalise(&d.text);
            if text.trim().is_empty() {
                return Err(Refusal::from("This file has no text Folio can read.".to_string()));
            }
            let segments = segment(&text, false)?;
            Extraction {
                text,
                segments,
                ..Default::default()
            }
        }
        "application/rtf" => {
            let r = rtf::parse(bytes)?;
            let text = normalise(&r.text);
            if text.trim().is_empty() {
                return Err(Refusal::from("This file has no text Folio can read.".to_string()));
            }
            let segments = segment(&text, false)?;
            Extraction {
                text,
                segments,
                ..Default::default()
            }
        }
        _ => {
            let (text, segments) = extract_text(media_type, bytes)?;
            Extraction {
                text,
                segments,
                ..Default::default()
            }
        }
    };
    Ok(Extraction {
        details: details::detect(media_type, bytes, &[]),
        ..x
    })
}

/// Source details only, without reading the text again (for files imported before detection
/// existed, or "Look again"). PDFs need PDFium for their document properties.
pub fn detect_only(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
) -> Result<FileDetails, String> {
    if media_type == "application/pdf" {
        let lib = pdfium.ok_or("PDF support files are missing from this installation.")?;
        let p = bind(lib).map_err(|r| r.reason)?;
        let doc = p.load_pdf_from_byte_slice(bytes, None).map_err(pdf_open_error)?;
        let info = pdf_info(&doc);
        let refs: Vec<(&str, String)> = info.iter().map(|(k, v)| (*k, v.clone())).collect();
        return Ok(details::detect(media_type, bytes, &refs));
    }
    Ok(details::detect(media_type, bytes, &[]))
}

fn extract_text(media_type: &str, bytes: &[u8]) -> Result<(String, Vec<Segment>), String> {
    match media_type {
        "text/html" => {
            let raw = std::str::from_utf8(bytes).map_err(|_| "This page is not UTF-8 text.".to_string())?;
            let toks = html::tokens(raw)?;
            let text = normalise(&html::text(&toks));
            if text.trim().is_empty() {
                return Err("This page has no text Folio can read.".into());
            }
            let segments = segment(&text, false)?;
            Ok((text, segments))
        }
        "text/plain" | "text/markdown" | "application/x-bibtex" | "application/x-research-info-systems" => {
            let raw = std::str::from_utf8(bytes).map_err(|_| "This file is not UTF-8 text.".to_string())?;
            let text = normalise(raw);
            let segments = segment(&text, media_type == "text/markdown")?;
            Ok((text, segments))
        }
        "application/json" => {
            let raw = std::str::from_utf8(bytes).map_err(|_| "This file is not UTF-8 text.".to_string())?;
            // Checked, never repaired: the stored text is the file exactly as it was written, so
            // every locator points into the original.
            serde_json::from_str::<serde_json::Value>(raw).map_err(|e| {
                format!(
                    "This file is not valid JSON (line {}, column {}).",
                    e.line(),
                    e.column()
                )
            })?;
            let text = normalise(raw);
            let segments = segment(&text, false)?;
            Ok((text, segments))
        }
        _ => Err("This file type has no text extractor.".into()),
    }
}

/// PDF: each page's text layer, pages joined by a blank line so no segment spans two pages.
fn pdf(bytes: &[u8], lib: &std::path::Path) -> Result<Extraction, Refusal> {
    let pdfium = bind(lib)?;
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|e| Refusal::from(pdf_open_error(e)))?;
    let doc_meta = pdf_meta(&doc);
    let info = pdf_info(&doc);
    let info_refs: Vec<(&str, String)> = info.iter().map(|(k, v)| (*k, v.clone())).collect();
    let found = details::detect("application/pdf", bytes, &info_refs);
    let pages = doc.pages();
    if pages.len() as usize > MAX_PDF_PAGES {
        return Err(Refusal::from(format!(
            "This PDF has more than {MAX_PDF_PAGES} pages, the current limit."
        )));
    }
    let mut page_texts = Vec::with_capacity(pages.len() as usize);
    let mut figures = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let t = page.text().map(|t| t.all()).unwrap_or_default();
        page_texts.push(normalise(&t).trim_end().to_string());
        figures.extend(page_figures(
            &page,
            i as u32 + 1,
            MAX_FIGURES.saturating_sub(figures.len()),
        ));
    }
    if page_texts.iter().all(|t| t.trim().is_empty()) {
        return Err(Refusal {
            reason:
                "This PDF has no text layer (it may be a scanned image). Text recognition is not available."
                    .into(),
            code: Some("no_text_layer".into()),
            pages: Some(page_texts.len() as u32),
        });
    }
    let (text, segments) = join_pages(&page_texts)?;
    let pages = Some(page_texts.len() as u32);
    // Some pages without a text layer: hand the pages over so the parent can OCR those pages.
    let page_texts = if page_texts.iter().any(|t| t.trim().is_empty()) {
        page_texts
    } else {
        Vec::new()
    };
    Ok(Extraction {
        text,
        segments,
        image: None,
        figures,
        pages,
        page_texts,
        doc_meta,
        details: found,
    })
}

/// Every document property a PDF states, as `(name, value)`; blank, overlong and control
/// characters left out.
/// Why a PDF could not be opened, in words that say what the student can do about it: a locked
/// PDF is not a damaged one (use case: the ESL literature review with a publisher's locked file).
fn pdf_open_error(e: pdfium_render::prelude::PdfiumError) -> String {
    use pdfium_render::prelude::{PdfiumError, PdfiumInternalError};
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            "This PDF is locked with a password, so Folio cannot read it. Open it in a PDF reader with its password, save or print an unlocked copy, and import that.".into()
        }
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::SecurityError) => {
            "This PDF's security settings do not allow it to be read. Save an unlocked copy from a PDF reader and import that.".into()
        }
        _ => "This PDF could not be read: it seems to be damaged or incomplete. Download it again, or ask for another copy.".into(),
    }
}

fn pdf_info(doc: &pdfium_render::prelude::PdfDocument<'_>) -> Vec<(&'static str, String)> {
    use pdfium_render::prelude::PdfDocumentMetadataTagType as T;
    let m = doc.metadata();
    [
        (T::Title, "Title"),
        (T::Author, "Author"),
        (T::Subject, "Subject"),
        (T::Keywords, "Keywords"),
        (T::CreationDate, "CreationDate"),
    ]
    .into_iter()
    .filter_map(|(t, name)| {
        let v = m.get(t)?.value().trim().to_string();
        (!v.is_empty() && v.chars().count() <= 2 * MAX_META && !v.chars().any(char::is_control))
            .then_some((name, v))
    })
    .collect()
}

/// Longest document property kept (characters).
const MAX_META: usize = 500;

/// The title and author a PDF's document properties state, trimmed; blank or overlong values
/// and control characters are left out rather than repaired.
fn pdf_meta(doc: &pdfium_render::prelude::PdfDocument<'_>) -> Option<DocMeta> {
    use pdfium_render::prelude::*;
    let m = doc.metadata();
    let read = |t| {
        m.get(t)
            .map(|v| v.value().trim().to_string())
            .filter(|v| !v.is_empty() && v.chars().count() <= MAX_META && !v.chars().any(char::is_control))
    };
    let meta = DocMeta {
        title: read(PdfDocumentMetadataTagType::Title),
        author: read(PdfDocumentMetadataTagType::Author),
    };
    (meta.title.is_some() || meta.author.is_some()).then_some(meta)
}

/// Join page texts with a blank line so no segment spans two pages; each segment gets its page.
pub fn join_pages(page_texts: &[String]) -> Result<(String, Vec<Segment>), String> {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(page_texts.len());
    let mut count = 0usize;
    for (i, t) in page_texts.iter().enumerate() {
        if i > 0 {
            text.push_str("\n\n");
            count += 2;
        }
        starts.push(count);
        text.push_str(t);
        count += t.chars().count();
    }
    let mut segments = segment(&text, false)?;
    for s in &mut segments {
        let at = s.locator.char_start as usize;
        let page = starts.iter().rposition(|st| *st <= at).unwrap_or(0);
        s.locator.page = Some(page as u32 + 1);
    }
    Ok((text, segments))
}

/// The images placed on one page, as fractions of the page with the origin at the top left.
fn page_figures(page: &pdfium_render::prelude::PdfPage<'_>, number: u32, room: usize) -> Vec<FigureRegion> {
    use pdfium_render::prelude::*;
    let (pw, ph) = (page.width().value, page.height().value);
    if pw <= 0.0 || ph <= 0.0 || room == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for obj in page.objects().iter() {
        if out.len() >= room {
            break;
        }
        if obj.object_type() != PdfPageObjectType::Image {
            continue;
        }
        let Ok(b) = obj.bounds() else { continue };
        let (l, r, t, bo) = (b.left().value, b.right().value, b.top().value, b.bottom().value);
        let clamp = |v: f32| v.clamp(0.0, 1.0);
        let (x, y) = (clamp(l / pw), clamp(1.0 - t / ph));
        let (x2, y2) = (clamp(r / pw), clamp(1.0 - bo / ph));
        if x2 > x && y2 > y {
            out.push(FigureRegion {
                page: number,
                x,
                y,
                w: x2 - x,
                h: y2 - y,
            });
        }
    }
    out
}

/// PDFium, bound once per process from the verified path.
fn bind(lib: &std::path::Path) -> Result<&'static pdfium_render::prelude::Pdfium, Refusal> {
    use pdfium_render::prelude::*;
    // PDFium can be bound once per process (pdfium-render keeps the bindings globally), so the
    // bound library is kept for the life of the process. In the app every extraction is its own
    // process, so this binds exactly once per file.
    static PDFIUM: std::sync::OnceLock<Result<(std::path::PathBuf, Pdfium), String>> =
        std::sync::OnceLock::new();
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let bound = PDFIUM.get_or_init(|| {
        Pdfium::bind_to_library(lib)
            .map(|b| (lib.to_path_buf(), Pdfium::new(b)))
            .map_err(|_| "PDF support files could not be loaded.".to_string())
    });
    match bound {
        Ok((path, p)) if path == lib => Ok(p),
        Ok(_) => Err(Refusal::from(
            "A different PDF library is already loaded in this process.".to_string(),
        )),
        Err(e) => Err(Refusal::from(e.clone())),
    }
}

/// One PDF page as PNG, its longest side at most `max_px` (capped at 4,000).
fn page_image(
    bytes: &[u8],
    lib: &std::path::Path,
    page: u32,
    max_px: u32,
) -> Result<image::DynamicImage, String> {
    use pdfium_render::prelude::*;
    let pdfium = bind(lib).map_err(|r| r.reason)?;
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|_| "This PDF could not be read.".to_string())?;
    let pages = doc.pages();
    if page == 0 || page as usize > pages.len() as usize {
        return Err("That page is not in this PDF.".into());
    }
    let p = pages
        .get((page - 1) as i32)
        .map_err(|_| "That page could not be read.".to_string())?;
    let px = max_px.clamp(64, MAX_RENDER_PX) as i32;
    let cfg = PdfRenderConfig::new()
        .set_maximum_width(px)
        .set_maximum_height(px);
    let img = p
        .render_with_config(&cfg)
        .map_err(|_| "That page could not be drawn.".to_string())?
        .as_image()
        .map_err(|_| "That page could not be drawn.".to_string())?;
    Ok(img)
}

fn png_of(img: &image::DynamicImage) -> Result<(Vec<u8>, u32, u32), String> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| "The picture could not be encoded.".to_string())?;
    Ok((out.into_inner(), img.width(), img.height()))
}

/// Draw one PDF page as PNG, its longest side at most `max_px` (capped).
pub fn render_page(
    bytes: &[u8],
    lib: &std::path::Path,
    page: u32,
    max_px: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    png_of(&page_image(bytes, lib, page, max_px)?)
}

/// Cut a region (`[x, y, w, h]`, fractions, origin top left) out of a picture or a PDF page and
/// return it as PNG, its longest side at most `max_px`. Small regions are enlarged (up to 3x) so
/// OCR and vision models can read them.
pub fn render_region(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
    page: Option<u32>,
    region: [f32; 4],
    max_px: u32,
) -> Result<(Vec<u8>, u32, u32), String> {
    png_of(&region_image(media_type, bytes, pdfium, page, region, max_px)?)
}

fn region_image(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
    page: Option<u32>,
    region: [f32; 4],
    max_px: u32,
) -> Result<image::DynamicImage, String> {
    let [x, y, w, h] = region;
    let ok = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
    if !(ok(x) && ok(y) && ok(w) && ok(h)) || w <= 0.0 || h <= 0.0 || x + w > 1.0001 || y + h > 1.0001 {
        return Err("That region is not inside the picture.".into());
    }
    let max_px = max_px.clamp(64, MAX_RENDER_PX);
    let img = if media_type == "application/pdf" {
        let lib = pdfium.ok_or("PDF support files are missing from this installation.")?;
        page_image(bytes, lib, page.unwrap_or(1), MAX_RENDER_PX)?
    } else {
        decode_image(media_type, bytes)?
    };
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let cx = (x * iw).floor() as u32;
    let cy = (y * ih).floor() as u32;
    let cw = ((w * iw).round() as u32).clamp(1, img.width().saturating_sub(cx).max(1));
    let ch = ((h * ih).round() as u32).clamp(1, img.height().saturating_sub(cy).max(1));
    let crop = img.crop_imm(cx, cy, cw, ch);
    let longest = cw.max(ch);
    let target = if longest > max_px {
        max_px
    } else if longest < 600 {
        (longest * 3).min(1200).min(max_px)
    } else {
        longest
    };
    let out = if target == longest {
        crop
    } else {
        let scale = target as f32 / longest as f32;
        let (nw, nh) = (
            ((cw as f32 * scale).round() as u32).max(1),
            ((ch as f32 * scale).round() as u32).max(1),
        );
        crop.resize_exact(nw, nh, image::imageops::FilterType::Triangle)
    };
    Ok(out)
}

/// Longest side of a picture decoded for export (pixels); 2,000 px is about 300 dpi across a
/// page's text width.
pub const MAX_EXPORT_PX: u32 = 2_000;

/// Decode a picture for a paper export, here in the limited child: the whole picture, or a
/// region of a picture or PDF page (a Glass Screen figure). Returns width, height and 8-bit
/// RGBA samples (16-bit samples reduced, palettes and transparency expanded to alpha), the
/// longest side at most `max_px` (capped at [`MAX_EXPORT_PX`]); never enlarged.
pub fn export_pixels(
    media_type: &str,
    bytes: &[u8],
    pdfium: Option<&std::path::Path>,
    page: Option<u32>,
    region: Option<[f32; 4]>,
    max_px: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let max_px = max_px.clamp(16, MAX_EXPORT_PX);
    let img = match region {
        Some(r) => region_image(media_type, bytes, pdfium, page, r, max_px)?,
        None => decode_image(media_type, bytes)?,
    };
    let img = if img.width().max(img.height()) > max_px {
        img.resize(max_px, max_px, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Decode an image under strict limits and describe it. Nothing but its pixels is trusted.
pub fn image_info(media_type: &str, bytes: &[u8]) -> Result<ImageInfo, String> {
    use base64::Engine;
    let (img, format) = decode_with_format(media_type, bytes)?;
    let thumb = img.thumbnail(THUMBNAIL_PX, THUMBNAIL_PX);
    let mut out = std::io::Cursor::new(Vec::new());
    thumb
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|_| "A thumbnail could not be made.".to_string())?;
    Ok(ImageInfo {
        format: match format {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpeg",
            _ => "webp",
        }
        .into(),
        width: img.width(),
        height: img.height(),
        thumbnail_png: base64::engine::general_purpose::STANDARD.encode(out.into_inner()),
    })
}

/// Decode a picture under strict limits (side, pixel count, allocation).
pub fn decode_image(media_type: &str, bytes: &[u8]) -> Result<image::DynamicImage, String> {
    decode_with_format(media_type, bytes).map(|(i, _)| i)
}

fn decode_with_format(
    media_type: &str,
    bytes: &[u8],
) -> Result<(image::DynamicImage, image::ImageFormat), String> {
    use image::ImageReader;
    let format = match media_type {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" => image::ImageFormat::Jpeg,
        "image/webp" => image::ImageFormat::WebP,
        _ => return Err("This image type is not supported.".into()),
    };
    let guessed =
        image::guess_format(bytes).map_err(|_| "This file is not a picture Folio can read.".to_string())?;
    if guessed != format {
        return Err("This file's contents do not match its picture type.".into());
    }
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4);
    reader.limits(limits);
    let (w, h) = reader
        .into_dimensions()
        .map_err(|_| "This picture could not be read. It may be damaged.".to_string())?;
    if u64::from(w) * u64::from(h) > MAX_IMAGE_PIXELS {
        return Err("This picture is larger than 100 megapixels, the current limit.".into());
    }
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| "This picture could not be read. It may be damaged.".to_string())?;
    Ok((img, format))
}

/// The child-process entry point: read a request from `input`, write a response to `output`.
/// Returns the process exit code.
pub fn serve(mut input: impl Read, mut output: impl Write) -> i32 {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match input.read(&mut byte) {
            Ok(1) if byte[0] == b'\n' => break,
            Ok(1) => {
                header.push(byte[0]);
                if header.len() > 4096 {
                    return fail(&mut output, "request header too long");
                }
            }
            _ => return fail(&mut output, "missing request header"),
        }
    }
    let req: Request = match serde_json::from_slice(&header) {
        Ok(r) => r,
        Err(_) => return fail(&mut output, "malformed request header"),
    };
    if req.version != PROTOCOL_VERSION {
        return fail(&mut output, "unsupported protocol version");
    }
    let mut bytes = Vec::new();
    if input
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return fail(&mut output, "could not read input");
    }
    if bytes.len() > MAX_INPUT_BYTES {
        return fail(&mut output, "input too large");
    }
    let pdfium = req.pdfium.as_deref().map(std::path::Path::new);
    if req.mode.as_deref() == Some("render_region") {
        use base64::Engine;
        let drawn = match req.region {
            Some(region) => render_region(
                &req.media_type,
                &bytes,
                pdfium,
                req.page,
                region,
                req.max_px.unwrap_or(2000),
            ),
            None => Err("Say which region to draw.".to_string()),
        };
        let response = match drawn {
            Ok((png, width, height)) => Response::Rendered {
                version: PROTOCOL_VERSION,
                png: base64::engine::general_purpose::STANDARD.encode(png),
                width,
                height,
            },
            Err(reason) => Response::Refused {
                version: PROTOCOL_VERSION,
                reason,
                code: None,
                pages: None,
            },
        };
        return match serde_json::to_writer(&mut output, &response) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    if req.mode.as_deref() == Some("detect") {
        let response = match detect_only(&req.media_type, &bytes, pdfium) {
            Ok(details) => Response::Detected {
                version: PROTOCOL_VERSION,
                details,
            },
            Err(reason) => Response::Refused {
                version: PROTOCOL_VERSION,
                reason,
                code: None,
                pages: None,
            },
        };
        return match serde_json::to_writer(&mut output, &response) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    if req.mode.as_deref() == Some("picture") {
        use base64::Engine;
        let response = match export_pixels(
            &req.media_type,
            &bytes,
            pdfium,
            req.page,
            req.region,
            req.max_px.unwrap_or(MAX_EXPORT_PX),
        ) {
            Ok((width, height, rgba)) => Response::Picture {
                version: PROTOCOL_VERSION,
                width,
                height,
                rgba: base64::engine::general_purpose::STANDARD.encode(rgba),
            },
            Err(reason) => Response::Refused {
                version: PROTOCOL_VERSION,
                reason,
                code: None,
                pages: None,
            },
        };
        return match serde_json::to_writer(&mut output, &response) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    if req.mode.as_deref() == Some("render_page") {
        use base64::Engine;
        let response = match (pdfium, req.media_type.as_str()) {
            (Some(lib), "application/pdf") => {
                match render_page(&bytes, lib, req.page.unwrap_or(1), req.max_px.unwrap_or(1600)) {
                    Ok((png, width, height)) => Response::Rendered {
                        version: PROTOCOL_VERSION,
                        png: base64::engine::general_purpose::STANDARD.encode(png),
                        width,
                        height,
                    },
                    Err(reason) => Response::Refused {
                        version: PROTOCOL_VERSION,
                        reason,
                        code: None,
                        pages: None,
                    },
                }
            }
            _ => Response::Refused {
                version: PROTOCOL_VERSION,
                reason: "Only PDF pages can be drawn.".into(),
                code: None,
                pages: None,
            },
        };
        return match serde_json::to_writer(&mut output, &response) {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }
    let response = match extract_full(&req.media_type, &bytes, pdfium) {
        Ok(x) => Response::Extracted {
            version: PROTOCOL_VERSION,
            text: x.text,
            segments: x.segments,
            image: x.image,
            figures: x.figures,
            pages: x.pages,
            page_texts: x.page_texts,
            doc_meta: x.doc_meta,
            details: (x.details != FileDetails::default()).then_some(x.details),
        },
        Err(r) => Response::Refused {
            version: PROTOCOL_VERSION,
            reason: r.reason,
            code: r.code,
            pages: r.pages,
        },
    };
    match serde_json::to_writer(&mut output, &response) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

/// The argument after [`serve`]'s own that says the file is the child's stdin and the request
/// is the next argument (`--file <json>`): for files too large to copy through a pipe
/// (encyclopedias) or that must be read as a whole (dictionary packs).
pub const FILE_ARG: &str = "--file";

/// The child's stdin as a file it can seek (the parent opened the file and handed it over; the
/// child never opens a path).
pub fn stdin_file() -> std::io::Result<std::fs::File> {
    #[cfg(unix)]
    {
        use std::os::fd::AsFd;
        std::io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map(std::fs::File::from)
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        std::io::stdin()
            .as_handle()
            .try_clone_to_owned()
            .map(std::fs::File::from)
    }
}

/// The request argument for a file-handle mode: `zim_index` (with `check`), `zim_article`
/// (with `path`) or `pack_verify`.
pub fn file_request(mode: &str, path: Option<&str>, check: bool) -> String {
    serde_json::to_string(&Request {
        version: PROTOCOL_VERSION,
        media_type: String::new(),
        pdfium: None,
        mode: Some(mode.into()),
        page: None,
        max_px: None,
        region: None,
        path: path.map(str::to_string),
        check: Some(check),
        from: None,
    })
    .unwrap_or_default()
}

/// The request argument for `zim_texts` (whole articles from place `from`, about `budget`
/// characters) or `zim_picture` (`path`, drawn no larger than `max_px`).
pub fn zim_request(mode: &str, path: Option<&str>, from: Option<u64>, max_px: Option<u32>) -> String {
    serde_json::to_string(&Request {
        version: PROTOCOL_VERSION,
        media_type: String::new(),
        pdfium: None,
        mode: Some(mode.into()),
        page: None,
        max_px,
        region: None,
        path: path.map(str::to_string),
        check: None,
        from,
    })
    .unwrap_or_default()
}

/// Characters of whole articles read in one `zim_texts` batch.
pub const ZIM_TEXTS_BUDGET: usize = 16_000_000;

/// The child's entry point for a file handed over as stdin (see [`FILE_ARG`]).
pub fn serve_file(header: &str, file: std::fs::File, mut output: impl Write) -> i32 {
    if header.len() > 4096 {
        return fail(&mut output, "request header too long");
    }
    let req: Request = match serde_json::from_str(header) {
        Ok(r) => r,
        Err(_) => return fail(&mut output, "malformed request header"),
    };
    if req.version != PROTOCOL_VERSION {
        return fail(&mut output, "unsupported protocol version");
    }
    let refused = |reason: String| Response::Refused {
        version: PROTOCOL_VERSION,
        reason,
        code: None,
        pages: None,
    };
    let response = match req.mode.as_deref() {
        Some("zim_index") => match zim::Zim::from_file(file).and_then(|z| z.index(req.check.unwrap_or(true)))
        {
            Ok(index) => Response::ZimIndexed {
                version: PROTOCOL_VERSION,
                index,
            },
            Err(why) => refused(why),
        },
        Some("zim_article") => {
            let path = req.path.unwrap_or_default();
            if path.is_empty() || path.len() > 2_000 {
                refused("Which article?".into())
            } else {
                match zim::Zim::from_file(file).and_then(|z| z.article_answer(&path)) {
                    Ok(article) => Response::ZimArticle {
                        version: PROTOCOL_VERSION,
                        article,
                    },
                    Err(why) => refused(why),
                }
            }
        }
        Some("zim_texts") => match zim::Zim::from_file(file)
            .and_then(|z| z.texts_from(req.from.unwrap_or(0), ZIM_TEXTS_BUDGET))
        {
            Ok(batch) => Response::ZimTexts {
                version: PROTOCOL_VERSION,
                batch,
            },
            Err(why) => refused(why),
        },
        Some("zim_picture") => {
            use base64::Engine;
            let path = req.path.unwrap_or_default();
            if path.is_empty() || path.len() > 2_000 {
                refused("Which picture?".into())
            } else {
                match zim::Zim::from_file(file)
                    .and_then(|z| z.picture(&path, req.max_px.unwrap_or(800).clamp(16, 1600)))
                {
                    Ok((png, width, height)) => Response::Rendered {
                        version: PROTOCOL_VERSION,
                        png: base64::engine::general_purpose::STANDARD.encode(png),
                        width,
                        height,
                    },
                    Err(why) => refused(why),
                }
            }
        }
        Some("pack_verify") => match pack::verify_file(file) {
            Ok(pack) => Response::Pack {
                version: PROTOCOL_VERSION,
                pack,
            },
            Err(why) => refused(why),
        },
        _ => return fail(&mut output, "unknown file request"),
    };
    match serde_json::to_writer(&mut output, &response) {
        Ok(()) => 0,
        Err(_) => 1,
    }
}

fn fail(output: &mut impl Write, msg: &str) -> i32 {
    let _ = writeln!(
        output,
        "{{\"status\":\"error\",\"message\":{}}}",
        serde_json::Value::from(msg)
    );
    2
}

/// Build the stdin bytes for a request (used by the parent).
pub fn request_bytes(media_type: &str, file: &[u8]) -> Vec<u8> {
    request_bytes_with(media_type, file, None)
}

/// Build the stdin bytes for a request, naming the PDFium library to use.
pub fn request_bytes_with(media_type: &str, file: &[u8], pdfium: Option<&std::path::Path>) -> Vec<u8> {
    request_bytes_for(
        &Request {
            version: PROTOCOL_VERSION,
            media_type: media_type.to_string(),
            pdfium: pdfium.map(|p| p.to_string_lossy().into_owned()),
            mode: None,
            page: None,
            max_px: None,
            region: None,
            path: None,
            check: None,
            from: None,
        },
        file,
    )
}

/// Build the stdin bytes to detect a file's source details only (no text).
pub fn detect_request_bytes(media_type: &str, file: &[u8], pdfium: Option<&std::path::Path>) -> Vec<u8> {
    request_bytes_for(
        &Request {
            version: PROTOCOL_VERSION,
            media_type: media_type.into(),
            pdfium: pdfium.map(|p| p.to_string_lossy().into_owned()),
            mode: Some("detect".into()),
            page: None,
            max_px: None,
            region: None,
            path: None,
            check: None,
            from: None,
        },
        file,
    )
}

/// Build the stdin bytes to draw one PDF page as PNG.
pub fn render_request_bytes(file: &[u8], pdfium: &std::path::Path, page: u32, max_px: u32) -> Vec<u8> {
    request_bytes_for(
        &Request {
            version: PROTOCOL_VERSION,
            media_type: "application/pdf".into(),
            pdfium: Some(pdfium.to_string_lossy().into_owned()),
            mode: Some("render_page".into()),
            page: Some(page),
            max_px: Some(max_px),
            region: None,
            path: None,
            check: None,
            from: None,
        },
        file,
    )
}

/// Build the stdin bytes to cut a region out of a picture or PDF page as PNG.
pub fn region_request_bytes(
    media_type: &str,
    file: &[u8],
    pdfium: Option<&std::path::Path>,
    page: Option<u32>,
    region: [f32; 4],
    max_px: u32,
) -> Vec<u8> {
    request_bytes_for(
        &Request {
            version: PROTOCOL_VERSION,
            media_type: media_type.into(),
            pdfium: pdfium.map(|p| p.to_string_lossy().into_owned()),
            mode: Some("render_region".into()),
            page,
            max_px: Some(max_px),
            region: Some(region),
            path: None,
            check: None,
            from: None,
        },
        file,
    )
}

/// Build the stdin bytes to decode a picture (or a region of a picture or PDF page) for a paper
/// export, as RGBA pixels.
pub fn picture_request_bytes(
    media_type: &str,
    file: &[u8],
    pdfium: Option<&std::path::Path>,
    page: Option<u32>,
    region: Option<[f32; 4]>,
    max_px: u32,
) -> Vec<u8> {
    request_bytes_for(
        &Request {
            version: PROTOCOL_VERSION,
            media_type: media_type.into(),
            pdfium: pdfium.map(|p| p.to_string_lossy().into_owned()),
            mode: Some("picture".into()),
            page,
            max_px: Some(max_px),
            region,
            path: None,
            check: None,
            from: None,
        },
        file,
    )
}

fn request_bytes_for(req: &Request, file: &[u8]) -> Vec<u8> {
    let header = serde_json::to_vec(req).unwrap_or_default();
    let mut out = Vec::with_capacity(header.len() + 1 + file.len());
    out.extend_from_slice(&header);
    out.push(b'\n');
    out.extend_from_slice(file);
    out
}

/// Parse the child's stdout (used by the parent). Anything unexpected is an error, never trusted.
pub fn parse_response(stdout: &[u8]) -> Result<Response, String> {
    let r: Response = serde_json::from_slice(stdout)
        .map_err(|_| "The extractor returned an unreadable answer.".to_string())?;
    let version = match &r {
        Response::Extracted { version, .. }
        | Response::Refused { version, .. }
        | Response::Rendered { version, .. }
        | Response::Detected { version, .. }
        | Response::Picture { version, .. }
        | Response::ZimIndexed { version, .. }
        | Response::ZimArticle { version, .. }
        | Response::Pack { version, .. }
        | Response::ZimTexts { version, .. } => *version,
    };
    if version != PROTOCOL_VERSION {
        return Err("The extractor speaks a different protocol version.".into());
    }
    Ok(r)
}

/// Check a response's locators against its text before anything is stored: each must slice the
/// text to exactly its segment. A child that lies is caught here.
pub fn verify(text: &str, segments: &[Segment]) -> Result<(), String> {
    let chars: Vec<char> = text.chars().collect();
    let line_of = line_index(&chars);
    for s in segments {
        let (a, b) = (s.locator.char_start as usize, s.locator.char_end as usize);
        if a > b || b > chars.len() {
            return Err("The extractor returned a locator outside the text.".into());
        }
        if chars[a..b].iter().collect::<String>() != s.text {
            return Err("The extractor returned a locator that does not match its text.".into());
        }
        let first = line_of.get(a).copied().unwrap_or(0);
        let last = line_of.get(b.saturating_sub(1).max(a)).copied().unwrap_or(first);
        if s.locator.line_start != first || s.locator.line_end != last {
            return Err("The extractor returned wrong line numbers.".into());
        }
    }
    Ok(())
}

/// For tests and the app's self-test only.
#[doc(hidden)]
/// A minimal valid PDF: one page per entry, each page a list of text lines (Helvetica).
pub fn sample_pdf(pages: &[&[&str]]) -> Vec<u8> {
    let mut objs: Vec<String> = Vec::new();
    let n = pages.len();
    // 1 catalog, 2 pages, 3 font, then (page, content) pairs.
    objs.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    objs.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids.join(" "),
        n
    ));
    objs.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    for (i, lines) in pages.iter().enumerate() {
        let content_id = 5 + i * 2;
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        let mut stream = String::from("BT /F1 12 Tf 72 720 Td 16 TL\n");
        for l in lines.iter() {
            stream.push_str(&format!(
                "({}) Tj T*\n",
                l.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
            ));
        }
        stream.push_str("ET");
        objs.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            stream.len(),
            stream
        ));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", i + 1, o).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A one-page PDF with optional text lines and a small picture drawn at `rect` (x, y, width,
/// height in points, PDF coordinates with the origin bottom left). For tests and self-tests.
pub fn sample_pdf_with_image(lines: &[&str], rect: (f32, f32, f32, f32)) -> Vec<u8> {
    let (x, y, w, h) = rect;
    let mut content = String::new();
    if !lines.is_empty() {
        content.push_str("BT /F1 12 Tf 72 720 Td 16 TL\n");
        for l in lines {
            content.push_str(&format!(
                "({}) Tj T*\n",
                l.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
            ));
        }
        content.push_str("ET\n");
    }
    content.push_str(&format!("q {w} 0 0 {h} {x} {y} cm /Im1 Do Q"));
    // A 2 x 2 RGB picture: red, green, blue, white.
    let pixels: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let mut parts: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> /XObject << /Im1 6 0 R >> >> /Contents 5 0 R >>".to_vec(),
        format!("<< /Length {} >>\nstream\n{}\nendstream", content.len(), content).into_bytes(),
    ];
    let mut img = b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 12 >>\nstream\n".to_vec();
    img.extend_from_slice(&pixels);
    img.extend_from_slice(b"\nendstream");
    parts.push(img);
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in parts.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            parts.len() + 1
        )
        .as_bytes(),
    );
    out
}

/// A PDF mixing text pages and scanned pages, for tests and self-tests: a page given text lines
/// gets a text layer; a page given no lines is only a full-page picture (like a scan), with no
/// text layer.
#[doc(hidden)]
pub fn sample_mixed_pdf(pages: &[&[&str]]) -> Vec<u8> {
    let n = pages.len();
    // 1 catalog, 2 pages, 3 font, 4 picture, then (page, content) pairs.
    let mut parts: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {n} >>",
            (0..n)
                .map(|i| format!("{} 0 R", 5 + i * 2))
                .collect::<Vec<_>>()
                .join(" ")
        )
        .into_bytes(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ];
    let pixels: [u8; 12] = [255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let mut img = b"<< /Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Length 12 >>\nstream\n".to_vec();
    img.extend_from_slice(&pixels);
    img.extend_from_slice(b"\nendstream");
    parts.push(img);
    for (i, lines) in pages.iter().enumerate() {
        let content_id = 6 + i * 2;
        parts.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> /XObject << /Im1 4 0 R >> >> /Contents {content_id} 0 R >>"
        ).into_bytes());
        let mut stream = String::new();
        if lines.is_empty() {
            stream.push_str("q 612 0 0 792 0 0 cm /Im1 Do Q");
        } else {
            stream.push_str("BT /F1 12 Tf 72 720 Td 16 TL\n");
            for l in lines.iter() {
                stream.push_str(&format!(
                    "({}) Tj T*\n",
                    l.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)")
                ));
            }
            stream.push_str("ET");
        }
        parts.push(format!("<< /Length {} >>\nstream\n{}\nendstream", stream.len(), stream).into_bytes());
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in parts.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", parts.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            parts.len() + 1
        )
        .as_bytes(),
    );
    out
}

// ---------------------------------------------------------------------------------------------

fn normalise(raw: &str) -> String {
    raw.strip_prefix('\u{feff}')
        .unwrap_or(raw)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// 1-based line number of every char.
fn line_index(chars: &[char]) -> Vec<u32> {
    let mut out = Vec::with_capacity(chars.len());
    let mut line = 1u32;
    for c in chars {
        out.push(line);
        if *c == '\n' {
            line += 1;
        }
    }
    out
}

fn segment(text: &str, markdown: bool) -> Result<Vec<Segment>, String> {
    let chars: Vec<char> = text.chars().collect();
    // Lines as (start char, end char exclusive, line number); the '\n' is not part of a line.
    let mut lines = Vec::new();
    let (mut start, mut no) = (0usize, 1u32);
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' {
            lines.push((start, i, no));
            start = i + 1;
            no += 1;
        }
    }
    lines.push((start, chars.len(), no));

    let blank = |l: &(usize, usize, u32)| chars[l.0..l.1].iter().all(|c| c.is_whitespace());
    let heading = |l: &(usize, usize, u32)| markdown && chars[l.0..l.1].first() == Some(&'#');

    // Group into paragraphs.
    let mut paras: Vec<Vec<(usize, usize, u32)>> = Vec::new();
    let mut cur: Vec<(usize, usize, u32)> = Vec::new();
    for l in lines {
        if blank(&l) {
            if !cur.is_empty() {
                paras.push(std::mem::take(&mut cur));
            }
        } else if heading(&l) {
            if !cur.is_empty() {
                paras.push(std::mem::take(&mut cur));
            }
            paras.push(vec![l]);
        } else {
            cur.push(l);
        }
    }
    if !cur.is_empty() {
        paras.push(cur);
    }

    let mut out = Vec::new();
    let mut push = |a: usize, b: usize, la: u32, lb: u32| -> Result<(), String> {
        if out.len() >= MAX_SEGMENTS {
            return Err("This file has too many paragraphs to index.".into());
        }
        out.push(Segment {
            text: chars[a..b].iter().collect(),
            locator: TextLocator {
                line_start: la,
                line_end: lb,
                char_start: a as u32,
                char_end: b as u32,
                page: None,
            },
        });
        Ok(())
    };
    for p in paras {
        // Split long paragraphs at line boundaries; a single huge line is hard-split.
        let mut seg_start = p[0];
        let mut seg_end = p[0];
        for l in p.iter().skip(1) {
            if l.1 - seg_start.0 > MAX_SEGMENT_CHARS {
                emit_line_range(&mut push, seg_start, seg_end)?;
                seg_start = *l;
            }
            seg_end = *l;
        }
        emit_line_range(&mut push, seg_start, seg_end)?;
    }
    Ok(out)
}

fn emit_line_range(
    push: &mut impl FnMut(usize, usize, u32, u32) -> Result<(), String>,
    first: (usize, usize, u32),
    last: (usize, usize, u32),
) -> Result<(), String> {
    if first.2 == last.2 && last.1 - first.0 > MAX_SEGMENT_CHARS {
        let mut a = first.0;
        while a < last.1 {
            let b = (a + MAX_SEGMENT_CHARS).min(last.1);
            push(a, b, first.2, first.2)?;
            a = b;
        }
        return Ok(());
    }
    push(first.0, last.1, first.2, last.2)
}

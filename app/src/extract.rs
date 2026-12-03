//! Text extraction through a limited child process: Folio runs its own executable in
//! `--extract` mode (so only one program ships), under Windows Job Object limits (see `runtime`).
//! The child receives the bytes on stdin; its answer is parsed and every locator verified before
//! anything is stored.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use std::path::PathBuf;

use domain::assets::{Extracted, Extractor};
use domain::sourcedetails::{Detector, FileDetails};
use runtime::{run_limited, Limits, RunError};
use sha2::{Digest, Sha256};

/// The argument that switches the executable into extractor mode.
pub const EXTRACT_ARG: &str = "--extract";

/// The pinned PDFium build (ADR-0019; see tools/fetch_pdfium.py).
#[cfg(windows)]
const PDFIUM: (&str, &str) = (
    "pdfium.dll",
    "fb898a1f5ace57805834f390407500bdb6ef93eff326a252ad334a8aae809d8e",
);
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PDFIUM: (&str, &str) = (
    "libpdfium.dylib",
    "33c98063af28c0b7cbf8227f4422bf5c15942df2455cf7f0a5dce3dc601d52b0",
);
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const PDFIUM: (&str, &str) = (
    "libpdfium.dylib",
    "bbd84063a8d475c4b433056cce13451c65c2ef41e643cccbf22ba9dcc220a90d",
);
#[cfg(not(any(windows, target_os = "macos")))]
const PDFIUM: (&str, &str) = (
    "libpdfium.so",
    "224f8ece41f7e35891f11c10073b7b7062d7a18e9ef870586162a85c46130f7d",
);

/// Find the bundled PDFium and check it is exactly the pinned build. Returns its path, or why PDF
/// extraction is unavailable. Looks in `FOLIO_PDFIUM`, the installed resources, next to the
/// program, and (development builds only) the source tree.
pub fn locate_pdfium(resource_dir: Option<&Path>) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("FOLIO_PDFIUM") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(r) = resource_dir {
        candidates.push(r.join("pdfium").join(PDFIUM.0));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join("pdfium").join(PDFIUM.0));
    }
    #[cfg(debug_assertions)]
    candidates.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/pdfium")
            .join(PDFIUM.0),
    );
    let found = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or("PDF support files are missing from this installation.")?;
    let bytes = std::fs::read(&found).map_err(|_| "PDF support files could not be read.".to_string())?;
    if hex::encode(Sha256::digest(&bytes)) != PDFIUM.1 {
        return Err("PDF support files failed verification and were not used.".into());
    }
    Ok(found)
}

/// How to start the limited extractor child: this program with `--extract` in the app; the
/// standalone `folio-extractor` in tests.
#[derive(Debug, Clone)]
pub struct Child {
    pub exe: PathBuf,
    pub args: Vec<String>,
}

impl Child {
    pub fn current() -> Result<Self, String> {
        Ok(Self {
            exe: std::env::current_exe().map_err(|_| "Folio could not find its own program.".to_string())?,
            args: vec![EXTRACT_ARG.to_string()],
        })
    }

    /// Run one request in the child under limits and parse its answer.
    pub fn ask(&self, request: &[u8], limits: &Limits) -> Result<extractor::Response, String> {
        let out = run_limited(&self.exe, &self.args, request, limits).map_err(|e| match e {
            RunError::TimedOut(_) => "Extraction took too long and was stopped.".to_string(),
            RunError::OutputTooLarge(_) => {
                "Extraction produced more text than allowed and was stopped.".to_string()
            }
            RunError::Failed { .. } => {
                "The extractor stopped unexpectedly (it may have reached its memory limit).".to_string()
            }
            RunError::Spawn(_) | RunError::Limits(_) => "The extractor could not be started.".to_string(),
        })?;
        extractor::parse_response(&out)
    }

    /// Read a file's own source details in the child, under limits (no text is extracted).
    pub fn detect(
        &self,
        media_type: &str,
        bytes: &[u8],
        pdfium: Option<&Path>,
    ) -> Result<FileDetails, String> {
        let limits = Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: Duration::from_secs(60),
            wall_time: Duration::from_secs(90),
            max_output_bytes: 16 * 1024 * 1024,
        };
        match self.ask(
            &extractor::detect_request_bytes(media_type, bytes, pdfium),
            &limits,
        )? {
            extractor::Response::Detected { details, .. } => Ok(own_details(&details)),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// Cut a region out of a picture or PDF page as PNG (drawn in the child, under limits).
    pub fn region_png(
        &self,
        media_type: &str,
        bytes: &[u8],
        pdfium: Option<&Path>,
        page: Option<u32>,
        region: [f32; 4],
        max_px: u32,
    ) -> Result<Vec<u8>, String> {
        let req = extractor::region_request_bytes(media_type, bytes, pdfium, page, region, max_px);
        self.png_answer(&req)
    }

    /// Draw one PDF page as PNG (in the child, under limits).
    pub fn page_png(&self, bytes: &[u8], pdfium: &Path, page: u32, max_px: u32) -> Result<Vec<u8>, String> {
        self.png_answer(&extractor::render_request_bytes(bytes, pdfium, page, max_px))
    }

    fn png_answer(&self, req: &[u8]) -> Result<Vec<u8>, String> {
        use base64::Engine;
        match self.ask(req, &draw_limits())? {
            extractor::Response::Rendered { png, .. } => base64::engine::general_purpose::STANDARD
                .decode(png)
                .map_err(|_| "The extractor returned an unreadable picture.".to_string()),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// Decode a picture, or a region of a picture or PDF page, for a paper export: in the child,
    /// under limits, as 8-bit RGBA no larger than `max_px` a side. The parent only checks that
    /// the answer is the size it says; it never decodes a picture itself (ADR-0034, ADR-0037).
    pub fn picture(
        &self,
        media_type: &str,
        bytes: &[u8],
        pdfium: Option<&Path>,
        page: Option<u32>,
        region: Option<[f32; 4]>,
        max_px: u32,
    ) -> Result<export::Picture, String> {
        use base64::Engine;
        let req = extractor::picture_request_bytes(media_type, bytes, pdfium, page, region, max_px);
        match self.ask(&req, &draw_limits())? {
            extractor::Response::Picture {
                width, height, rgba, ..
            } => {
                let rgba = base64::engine::general_purpose::STANDARD
                    .decode(rgba)
                    .map_err(|_| "The extractor returned an unreadable picture.".to_string())?;
                let side = max_px.min(extractor::MAX_EXPORT_PX);
                if width == 0 || height == 0 || width.max(height) > side {
                    return Err("The extractor returned a picture of the wrong size.".into());
                }
                export::Picture::new(width, height, rgba)
                    .ok_or_else(|| "The extractor returned a picture of the wrong size.".to_string())
            }
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }
}

impl Child {
    /// Run a file-handle request: the opened `file` is the child's stdin (read where it is, not
    /// copied); the request goes as an argument (ADR-0055).
    fn ask_file(
        &self,
        file: std::fs::File,
        request: &str,
        limits: &Limits,
    ) -> Result<extractor::Response, String> {
        let mut args = self.args.clone();
        args.push(extractor::FILE_ARG.to_string());
        args.push(request.to_string());
        let out = runtime::run_limited_file(&self.exe, &args, file, limits).map_err(|e| match e {
            RunError::TimedOut(_) => "Reading the file took too long and was stopped.".to_string(),
            RunError::OutputTooLarge(_) => "The file holds more than Folio reads, and reading it was stopped.".to_string(),
            RunError::Failed { .. } => {
                "The file reader stopped unexpectedly (it may have reached its memory limit). Nothing was installed."
                    .to_string()
            }
            RunError::Spawn(_) | RunError::Limits(_) => "The file reader could not be started.".to_string(),
        })?;
        extractor::parse_response(&out)
    }

    /// Read a ZIM file for Folio's own index, in the child (with its checksum when `check`).
    /// The time allowed grows with the file's size.
    pub fn zim_index(&self, file: std::fs::File, check: bool) -> Result<extractor::zim::ZimIndex, String> {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let limits = Limits {
            memory_bytes: 2048 * 1024 * 1024,
            cpu_time: Duration::from_secs(120 + len / (10 * 1024 * 1024)),
            wall_time: Duration::from_secs(120 + len / (10 * 1024 * 1024)),
            max_output_bytes: 512 * 1024 * 1024,
        };
        match self.ask_file(file, &extractor::file_request("zim_index", None, check), &limits)? {
            extractor::Response::ZimIndexed { index, .. } => Ok(index),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// One article of a ZIM file as text, read in the child.
    pub fn zim_article(&self, file: std::fs::File, path: &str) -> Result<extractor::zim::ZimArticle, String> {
        let limits = Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: Duration::from_secs(30),
            wall_time: Duration::from_secs(45),
            max_output_bytes: 16 * 1024 * 1024,
        };
        match self.ask_file(
            file,
            &extractor::file_request("zim_article", Some(path), false),
            &limits,
        )? {
            extractor::Response::ZimArticle { article, .. } => Ok(article),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// One batch of whole articles of a ZIM file from place `from` (ADR-0064), read in the
    /// child under limits.
    pub fn zim_texts(&self, file: std::fs::File, from: u64) -> Result<extractor::zim::ZimTexts, String> {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let limits = Limits {
            memory_bytes: 2048 * 1024 * 1024,
            cpu_time: Duration::from_secs(120 + len / (40 * 1024 * 1024)),
            wall_time: Duration::from_secs(180 + len / (40 * 1024 * 1024)),
            // The batch's text (UTF-8, up to 4 bytes a character) with JSON escaping.
            max_output_bytes: extractor::ZIM_TEXTS_BUDGET * 6 + 64 * 1024 * 1024,
        };
        match self.ask_file(
            file,
            &extractor::zim_request("zim_texts", None, Some(from), None),
            &limits,
        )? {
            extractor::Response::ZimTexts { batch, .. } => Ok(batch),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// A picture stored in a ZIM file, decoded in the child and drawn again as PNG.
    pub fn zim_picture(
        &self,
        file: std::fs::File,
        path: &str,
        max_px: u32,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        use base64::Engine;
        let limits = Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: Duration::from_secs(30),
            wall_time: Duration::from_secs(45),
            max_output_bytes: 32 * 1024 * 1024,
        };
        match self.ask_file(
            file,
            &extractor::zim_request("zim_picture", Some(path), None, Some(max_px)),
            &limits,
        )? {
            extractor::Response::Rendered {
                png, width, height, ..
            } => {
                let png = base64::engine::general_purpose::STANDARD
                    .decode(png)
                    .map_err(|_| "The extractor returned an unreadable picture.".to_string())?;
                if !png.starts_with(b"\x89PNG\r\n\x1a\n")
                    || width == 0
                    || height == 0
                    || width.max(height) > max_px
                {
                    return Err("The extractor returned a picture of the wrong size.".into());
                }
                Ok((png, width, height))
            }
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }

    /// Verify a dictionary pack in the child; returns its manifest and every entry.
    pub fn pack_verify(&self, file: std::fs::File) -> Result<extractor::pack::VerifiedPack, String> {
        let len = file.metadata().map(|m| m.len()).unwrap_or(0);
        let limits = Limits {
            memory_bytes: (len as usize).saturating_mul(4).max(256 * 1024 * 1024),
            cpu_time: Duration::from_secs(60 + len / (5 * 1024 * 1024)),
            wall_time: Duration::from_secs(60 + len / (5 * 1024 * 1024)),
            max_output_bytes: (len as usize).saturating_mul(3).max(16 * 1024 * 1024),
        };
        match self.ask_file(
            file,
            &extractor::file_request("pack_verify", None, false),
            &limits,
        )? {
            extractor::Response::Pack { pack, .. } => Ok(pack),
            extractor::Response::Refused { reason, .. } => Err(reason),
            _ => Err("The extractor answered the wrong question.".into()),
        }
    }
}

fn draw_limits() -> Limits {
    Limits {
        memory_bytes: 1024 * 1024 * 1024,
        cpu_time: Duration::from_secs(60),
        wall_time: Duration::from_secs(90),
        max_output_bytes: 64 * 1024 * 1024,
    }
}

/// Most scanned pages read by OCR in one extraction.
pub const MAX_OCR_PAGES: u32 = 300;

/// The app's extractor: the child for reading files, and Tesseract (when installed) for pictures
/// and PDFs without a text layer.
pub fn process_extractor(pdfium: Result<PathBuf, String>) -> Extractor {
    extractor_with(Child::current, pdfium, crate::ocr::locate)
}

/// The extractor, with how to start the child and how to find OCR given (tests pass their own).
pub fn extractor_with(
    child: impl Fn() -> Result<Child, String> + Send + Sync + 'static,
    pdfium: Result<PathBuf, String>,
    ocr: impl Fn() -> Result<PathBuf, String> + Send + Sync + 'static,
) -> Extractor {
    Arc::new(move |path: &Path, media_type: &str| {
        let pdf_lib = if media_type == "application/pdf" {
            Some(pdfium.clone()?)
        } else {
            None
        };
        let child = child()?;
        let bytes = std::fs::read(path).map_err(|_| "The stored copy could not be read.".to_string())?;
        let limits = Limits {
            memory_bytes: 1024 * 1024 * 1024,
            cpu_time: Duration::from_secs(120),
            wall_time: Duration::from_secs(180),
            // The answer holds the text twice (whole and segmented) plus JSON escaping.
            max_output_bytes: (bytes.len() * 6).max(8 * 1024 * 1024),
        };
        let answer = child.ask(
            &extractor::request_bytes_with(media_type, &bytes, pdf_lib.as_deref()),
            &limits,
        )?;
        match answer {
            extractor::Response::Extracted {
                text,
                segments,
                image,
                figures,
                pages,
                page_texts,
                doc_meta,
                details,
                ..
            } => {
                extractor::verify(&text, &segments)?;
                let figures = figures
                    .into_iter()
                    .map(|f| csm::FigureArea {
                        page: Some(f.page),
                        x: f.x,
                        y: f.y,
                        w: f.w,
                        h: f.h,
                    })
                    .collect();
                let mut x = Extracted {
                    text,
                    segments: segments.into_iter().map(|s| (s.text, s.locator)).collect(),
                    figures,
                    pages,
                    doc_meta: doc_meta.map(|m| domain::sourcedetails::DocMeta {
                        title: m.title,
                        author: m.author,
                    }),
                    ..Default::default()
                };
                // A mixed PDF: pages without a text layer are drawn and read by OCR, page by
                // page; pages with a text layer keep their own text.
                if let (false, Some(lib)) = (page_texts.is_empty(), pdf_lib.as_deref()) {
                    if let Ok(tess) = ocr() {
                        let (text, segments, ocr_pages, words) =
                            read_scanned_pages(&child, &bytes, lib, &tess, page_texts)?;
                        x.text = text;
                        x.segments = segments;
                        x.ocr_pages = ocr_pages;
                        x.ocr_words = words;
                    }
                }
                if let Some(info) = image {
                    use base64::Engine;
                    x.image = Some(domain::vision::ImageMeta {
                        format: info.format,
                        width: info.width,
                        height: info.height,
                        thumbnail_png: base64::engine::general_purpose::STANDARD
                            .decode(info.thumbnail_png)
                            .unwrap_or_default(),
                    });
                    // A picture's words come only from OCR, marked as such; without OCR it has none.
                    x.text_origin = csm::TextOrigin::None;
                    if let Ok(tess) = ocr() {
                        let png =
                            child.region_png(media_type, &bytes, None, None, [0.0, 0.0, 1.0, 1.0], 4000)?;
                        let read = crate::ocr::read_png_words(&tess, &png)?;
                        if !read.text.trim().is_empty() {
                            let (text, segs) = extractor::join_pages(&[read.text])?;
                            x.ocr_words = vec![domain::ocrwords::PageWords {
                                page: None,
                                words: read.words,
                            }];
                            x.text = text;
                            // A picture has no pages.
                            x.segments = segs
                                .into_iter()
                                .map(|s| {
                                    let mut l = s.locator;
                                    l.page = None;
                                    (s.text, l)
                                })
                                .collect();
                        }
                        x.text_origin = csm::TextOrigin::Ocr;
                    }
                }
                let mut found = details.map(|d| own_details(&d)).unwrap_or_default();
                add_clues(&mut found, media_type, &x);
                x.details = Some(found);
                Ok(x)
            }
            extractor::Response::Refused {
                reason, code, pages, ..
            } => {
                let (Some("no_text_layer"), Some(n), Some(lib)) = (code.as_deref(), pages, pdf_lib) else {
                    return Err(reason);
                };
                // A scanned PDF: draw each page in the child and read it with OCR.
                let tess = ocr().map_err(|_| {
                    "This PDF has no text layer (it may be a scanned image). OCR unavailable: install Tesseract so Folio can read it."
                        .to_string()
                })?;
                if n > MAX_OCR_PAGES {
                    return Err(format!(
                        "This scanned PDF has more than {MAX_OCR_PAGES} pages, the limit for text recognition."
                    ));
                }
                let mut texts = Vec::with_capacity(n as usize);
                let mut boxes = Vec::with_capacity(n as usize);
                for page in 1..=n {
                    let png = child.page_png(&bytes, &lib, page, 2400)?;
                    let read = crate::ocr::read_png_words(&tess, &png)?;
                    texts.push(read.text);
                    boxes.push(read.words);
                }
                if texts.iter().all(|t| t.trim().is_empty()) {
                    return Err(
                        "This PDF has no text layer, and text recognition found no words in it.".into(),
                    );
                }
                let ocr_pages = (1..=n)
                    .filter(|p| !texts[*p as usize - 1].trim().is_empty())
                    .collect();
                let (text, segs) = extractor::join_pages(&texts)?;
                extractor::verify(&text, &segs)?;
                let ocr_words = page_words(&texts, boxes.into_iter().map(Some).collect());
                let mut x = Extracted {
                    text,
                    segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                    text_origin: csm::TextOrigin::Ocr,
                    pages: Some(n),
                    ocr_pages,
                    ocr_words,
                    ..Default::default()
                };
                // The file's own details (properties, XMP) are read in the child as for any PDF.
                let mut found = child
                    .detect(media_type, &bytes, Some(lib.as_path()))
                    .unwrap_or_else(|why| FileDetails {
                        notes: vec![why],
                        ..Default::default()
                    });
                add_clues(&mut found, media_type, &x);
                x.details = Some(found);
                Ok(x)
            }
            _ => Err("The extractor answered the wrong question.".into()),
        }
    })
}

/// The child's details in the core's own type (same shape; anything malformed is dropped).
fn own_details(d: &extractor::FileDetails) -> FileDetails {
    serde_json::to_value(d)
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default()
}

/// File types whose text is the student's reading matter (clues on the first page make sense);
/// reference files and data are left out (their DOIs are other works').
fn clue_worthy(media_type: &str) -> bool {
    !matches!(
        media_type,
        "application/json" | "application/x-bibtex" | "application/x-research-info-systems"
    ) && !media_type.starts_with("image/")
}

/// Add clues from the first page of the extracted text (DOI, arXiv, ISSN, journal lines, dates).
fn add_clues(found: &mut FileDetails, media_type: &str, x: &Extracted) {
    if !clue_worthy(media_type) {
        return;
    }
    let first_page = x.segments.iter().filter_map(|(_, l)| l.page).min();
    let (text, page) = match first_page {
        Some(p) => {
            let (a, b) = x
                .segments
                .iter()
                .filter(|(_, l)| l.page == Some(p))
                .fold((u32::MAX, 0), |(a, b), (_, l)| {
                    (a.min(l.char_start), b.max(l.char_end))
                });
            let t: String = x
                .text
                .chars()
                .skip(a as usize)
                .take(b.saturating_sub(a) as usize)
                .collect();
            (t, Some(p))
        }
        None => (x.text.chars().take(8_000).collect(), None),
    };
    push_clues(found, &text, page);
}

fn push_clues(found: &mut FileDetails, text: &str, page: Option<u32>) {
    let clues = extractor::details::text_clues(text, page);
    let mine: FileDetails = own_details(&extractor::FileDetails {
        details: clues,
        ..Default::default()
    });
    found.details.extend(mine.details);
}

/// The app's detector for files imported before detection existed, or "Look again": the
/// child reads the stored original's own details (no text is extracted again), and clues are
/// taken from the first page of the text Folio already stored.
pub fn process_detector(pdfium: Result<PathBuf, String>) -> Detector {
    detector_with(Child::current, pdfium)
}

/// The detector, with how to start the child given (tests pass their own).
pub fn detector_with(
    child: impl Fn() -> Result<Child, String> + Send + Sync + 'static,
    pdfium: Result<PathBuf, String>,
) -> Detector {
    Arc::new(
        move |path: &Path, media_type: &str, first: Option<(&str, Option<u32>)>| {
            let lib = if media_type == "application/pdf" {
                Some(pdfium.clone()?)
            } else {
                None
            };
            let bytes = std::fs::read(path).map_err(|_| "The stored copy could not be read.".to_string())?;
            let mut found = child()?.detect(media_type, &bytes, lib.as_deref())?;
            if let (Some((text, page)), true) = (first, clue_worthy(media_type)) {
                push_clues(&mut found, text, page);
            }
            Ok(found)
        },
    )
}

/// Text, segments, the pages read by OCR and their word boxes.
type PageRead = (
    String,
    Vec<(String, csm::TextLocator)>,
    Vec<u32>,
    Vec<domain::ocrwords::PageWords>,
);

/// Word boxes of pages joined by [`extractor::join_pages`], moved to their characters in the
/// joined text (pages are separated by a blank line). Pages without OCR words are left out.
fn page_words(
    texts: &[String],
    boxes: Vec<Option<Vec<domain::ocrwords::OcrWord>>>,
) -> Vec<domain::ocrwords::PageWords> {
    let mut at = 0u32;
    let mut out = Vec::new();
    for (i, (t, b)) in texts.iter().zip(boxes).enumerate() {
        if i > 0 {
            at += 2;
        }
        if let Some(words) = b.filter(|w| !w.is_empty()) {
            out.push(
                domain::ocrwords::PageWords {
                    page: Some(i as u32 + 1),
                    words,
                }
                .shifted(at),
            );
        }
        at += t.chars().count() as u32;
    }
    out
}

/// Read a PDF whose pages are partly scanned: each page without a text layer is drawn in the
/// child and read by Tesseract (up to [`MAX_OCR_PAGES`] of them); every other page keeps its text
/// layer. Pages stay in order, so every locator names its true page.
fn read_scanned_pages(
    child: &Child,
    bytes: &[u8],
    lib: &Path,
    tess: &Path,
    mut page_texts: Vec<String>,
) -> Result<PageRead, String> {
    let mut ocr_pages = Vec::new();
    let mut boxes = vec![None; page_texts.len()];
    let mut tried = 0u32;
    for (i, t) in page_texts.iter_mut().enumerate() {
        if !t.trim().is_empty() || tried >= MAX_OCR_PAGES {
            continue;
        }
        tried += 1;
        let page = i as u32 + 1;
        let png = child.page_png(bytes, lib, page, 2400)?;
        let read = crate::ocr::read_png_words(tess, &png)?;
        if !read.text.trim().is_empty() {
            *t = read.text;
            boxes[i] = Some(read.words);
            ocr_pages.push(page);
        }
    }
    let (text, segs) = extractor::join_pages(&page_texts)?;
    extractor::verify(&text, &segs)?;
    let words = page_words(&page_texts, boxes);
    Ok((
        text,
        segs.into_iter().map(|s| (s.text, s.locator)).collect(),
        ocr_pages,
        words,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::ocrwords::OcrWord;

    #[test]
    fn word_boxes_follow_their_page_into_the_joined_text() {
        let texts = vec!["Typed page".to_string(), "Scanned words".to_string()];
        let w = |start, end| OcrWord {
            start,
            end,
            x: 0.1,
            y: 0.1,
            w: 0.1,
            h: 0.1,
        };
        let words = page_words(&texts, vec![None, Some(vec![w(0, 7), w(8, 13)])]);
        let (joined, _) = extractor::join_pages(&texts).expect("join");
        assert_eq!(words.len(), 1);
        assert_eq!(words[0].page, Some(2));
        let first = words[0].words[1];
        let shown: String = joined
            .chars()
            .skip(first.start as usize)
            .take((first.end - first.start) as usize)
            .collect();
        assert_eq!(shown, "words");
    }
}

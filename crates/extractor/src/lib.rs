//! # extractor: text from untrusted files (T3.5)
//!
//! Runs in a limited child process (see `runtime`). Protocol, one request per process:
//!
//! * **stdin**: one line of JSON ([`Request`]), then the file's raw bytes. The child never opens
//!   files itself.
//! * **stdout**: one JSON [`Response`]. Exit code 0 even for "this file has no extractable text";
//!   a non-zero exit means the extractor itself failed (crash, limit, bad request).
//!
//! Supported: `text/plain`, `text/markdown`, `application/json` (checked to be valid JSON), and `application/pdf` through PDFium (ADR-0019). The
//! PDFium library is loaded only from the path the parent passes in the request (the verified copy
//! bundled with Folio), never from a search path.
//!
//! Extracted text has line endings normalised to `\n` and a leading BOM removed. Segments are
//! paragraphs (Markdown headings stand alone; long paragraphs are split at line boundaries).
//! Every locator's `char_start..char_end` slices the extracted text to exactly the segment.

use std::io::{Read, Write};

use csm::TextLocator;
use serde::{Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;
/// Largest input accepted (matches the import limit).
pub const MAX_INPUT_BYTES: usize = 256 * 1024 * 1024;
/// A paragraph longer than this is split at line boundaries (or hard-split if one line is longer).
pub const MAX_SEGMENT_CHARS: usize = 2000;
pub const MAX_SEGMENTS: usize = 200_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Request {
    pub version: u32,
    pub media_type: String,
    /// Full path of the PDFium library to use for PDFs.
    #[serde(default)]
    pub pdfium: Option<String>,
}

/// Most pages read from one PDF.
pub const MAX_PDF_PAGES: usize = 5000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub locator: TextLocator,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    Extracted {
        version: u32,
        text: String,
        segments: Vec<Segment>,
    },
    /// The file was read, but text could not be extracted (user-facing reason).
    Refused { version: u32, reason: String },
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
    match media_type {
        "text/plain" | "text/markdown" => {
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
        "application/pdf" => {
            let lib =
                pdfium.ok_or_else(|| "PDF support files are missing from this installation.".to_string())?;
            pdf(bytes, lib)
        }
        _ => Err("This file type has no text extractor.".into()),
    }
}

/// PDF: each page's text layer, pages joined by a blank line so no segment spans two pages.
fn pdf(bytes: &[u8], lib: &std::path::Path) -> Result<(String, Vec<Segment>), String> {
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
    let pdfium = match bound {
        Ok((path, p)) if path == lib => p,
        Ok(_) => return Err("A different PDF library is already loaded in this process.".into()),
        Err(e) => return Err(e.clone()),
    };
    let doc = pdfium
        .load_pdf_from_byte_slice(bytes, None)
        .map_err(|_| "This PDF could not be read. It may be damaged or password-protected.".to_string())?;
    let pages = doc.pages();
    if pages.len() as usize > MAX_PDF_PAGES {
        return Err(format!(
            "This PDF has more than {MAX_PDF_PAGES} pages, the current limit."
        ));
    }
    let mut page_texts = Vec::with_capacity(pages.len() as usize);
    for page in pages.iter() {
        let t = page.text().map(|t| t.all()).unwrap_or_default();
        page_texts.push(normalise(&t).trim_end().to_string());
    }
    if page_texts.iter().all(|t| t.trim().is_empty()) {
        return Err(
            "This PDF has no text layer (it may be a scanned image). Text recognition is not available yet."
                .into(),
        );
    }
    // Page i starts at char starts[i].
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
    let response = match extract_with(&req.media_type, &bytes, pdfium) {
        Ok((text, segments)) => Response::Extracted {
            version: PROTOCOL_VERSION,
            text,
            segments,
        },
        Err(reason) => Response::Refused {
            version: PROTOCOL_VERSION,
            reason,
        },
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
    let header = serde_json::to_vec(&Request {
        version: PROTOCOL_VERSION,
        media_type: media_type.to_string(),
        pdfium: pdfium.map(|p| p.to_string_lossy().into_owned()),
    })
    .unwrap_or_default();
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
        Response::Extracted { version, .. } | Response::Refused { version, .. } => *version,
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

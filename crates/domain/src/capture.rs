//! `capture` domain module: Folio Capture, web pages brought in from the student's own browser.
//!
//! The decisions this module keeps (owner, Dec 2026; ADR "Folio Capture"):
//! * **The physical snapshot is the original.** What was shown on screen is stored as a sealed,
//!   paginated PDF: each page is an image of the rendered page, with an invisible text layer made
//!   only from text that was visible on screen, at its on-screen position. Hidden page content
//!   the student never saw is not part of it. The PDF's SHA-256 is recorded when it is made and
//!   the stored copy is content-addressed and checked on every read, so it is never modified.
//! * **Citation details are detected, never invented.** What the page itself declares
//!   (`citation_*`, Dublin Core, schema.org, OpenGraph) becomes `fetched` fields that are never
//!   verified until the student checks them; anything malformed is left out, not repaired.
//! * **Link rot:** the capture keeps the URL and the retrieval date with the snapshot.
//! * The receiver is local only, paired, and off unless the student turns it on (see the app's
//!   `capture_server`). This module owns its records: `captures` (project) and the pairing
//!   records (app).

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::{kinds, Author, ErrorCode, ErrorEnvelope, Id, SourceFields};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Record a capture after its snapshot was imported (Folio itself, never the window).
pub const RECORD: &str = "capture.record";
/// Turn the local capture receiver on or off (the student).
pub const ENABLE: &str = "capture.enable";
/// A browser extension finished pairing (Folio itself, after checking the one-time code).
pub const PAIRED: &str = "capture.paired";
/// Revoke every paired browser extension (the student).
pub const REVOKE_ALL: &str = "capture.revoke_all";

/// Largest number of snapshot pages accepted in one capture.
pub const MAX_PAGES: usize = 200;
/// Largest image accepted for one snapshot page.
pub const MAX_PAGE_IMAGE: usize = 8 * 1024 * 1024;
/// Most text items accepted on one page.
pub const MAX_TEXT_ITEMS: usize = 20_000;

/// Project-database migration: the record of every capture.
pub const CAPTURES_V1: Migration = Migration {
    version: 11,
    name: "captures",
    sql: "
        CREATE TABLE captures (
            id          TEXT PRIMARY KEY,
            asset_id    TEXT NOT NULL REFERENCES assets (id),
            source_id   TEXT REFERENCES sources (id),
            url         TEXT NOT NULL,
            url_key     TEXT NOT NULL,
            title       TEXT,
            mode        TEXT NOT NULL CHECK (mode IN ('page','selection','snip')),
            captured_at INTEGER NOT NULL,
            fingerprint TEXT NOT NULL,
            pages       INTEGER NOT NULL CHECK (pages > 0),
            created_at  INTEGER NOT NULL
        );
        CREATE INDEX captures_url ON captures (url_key);
        CREATE TRIGGER captures_sealed BEFORE UPDATE ON captures
            BEGIN SELECT RAISE(ABORT, 'a capture record is sealed'); END;
        CREATE TRIGGER captures_kept BEFORE DELETE ON captures
            BEGIN SELECT RAISE(ABORT, 'a capture record is kept'); END;
    ",
};

/// App-database migration: whether the receiver is on, and paired extensions (token hashes only).
pub const CAPTURE_APP_V1: Migration = Migration {
    version: 10,
    name: "capture_pairing",
    sql: "
        CREATE TABLE capture_settings (
            id         INTEGER PRIMARY KEY CHECK (id = 1),
            enabled    INTEGER NOT NULL CHECK (enabled IN (0,1)),
            revision   INTEGER NOT NULL CHECK (revision > 0),
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE capture_tokens (
            token_hash TEXT PRIMARY KEY,
            label      TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            revoked_at INTEGER
        );
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(RECORD, &[ActorClass::System]);
    policy.grant(PAIRED, &[ActorClass::System]);
    policy.grant(ENABLE, &[ActorClass::User]);
    policy.grant(REVOKE_ALL, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: RECORD,
        scope: Scope::Project,
        handler: record,
    })
    .register(CommandSpec {
        command_type: ENABLE,
        scope: Scope::App,
        handler: enable,
    })
    .register(CommandSpec {
        command_type: PAIRED,
        scope: Scope::App,
        handler: paired,
    })
    .register(CommandSpec {
        command_type: REVOKE_ALL,
        scope: Scope::App,
        handler: revoke_all,
    });
}

// ---------------------------------------------------------------------------------------------
// The wire format the extension sends

/// One text run that was visible on screen, in CSS pixels relative to its snapshot page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub t: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A picture the student could see on a snapshot page (an `img`, `svg`, `canvas` or `video`),
/// cut by the extension from that page's own picture, so its pixels are the page's pixels. In
/// CSS pixels relative to its snapshot page. Glass Screen lists it as a picture on that page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WireImage {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    #[serde(default)]
    pub alt: Option<String>,
    pub jpeg_base64: String,
}

/// One snapshot page as the extension sends it: a JPEG of exactly what was on screen for that
/// slice of the page, the visible text on it, and the pictures on it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WirePage {
    pub width: f64,
    pub height: f64,
    pub jpeg_base64: String,
    #[serde(default)]
    pub text: Vec<TextItem>,
    #[serde(default)]
    pub images: Vec<WireImage>,
}

/// Most pictures accepted on one snapshot page.
pub const MAX_IMAGES_PER_PAGE: usize = 40;

/// What the page declared about itself, as the extension read it. Raw: Folio checks it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DetectedMeta {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub issued: Option<String>,
    #[serde(default)]
    pub container_title: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub doi: Option<String>,
    #[serde(default)]
    pub isbn: Option<String>,
    #[serde(default)]
    pub volume: Option<String>,
    #[serde(default)]
    pub issue: Option<String>,
    #[serde(default)]
    pub pages: Option<String>,
    /// Which conventions the page used (`citation`, `dc`, `jsonld`, `og`), for the record.
    #[serde(default)]
    pub found_in: Vec<String>,
}

/// A capture request from the extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CapturePayload {
    /// `page`, `selection` or `snip`.
    pub mode: String,
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    /// When the student captured it (ms since the epoch, from the browser).
    pub captured_at: i64,
    pub pages: Vec<WirePage>,
    /// The words the student selected (selection captures).
    #[serde(default)]
    pub selection: Option<String>,
    #[serde(default)]
    pub metadata: DetectedMeta,
}

/// A checked picture on a snapshot page: where it sits (CSS px) and its JPEG.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotImage {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub jpeg: Vec<u8>,
}

/// A checked snapshot page, ready to become PDF.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotPage {
    pub width: f64,
    pub height: f64,
    pub jpeg: Vec<u8>,
    pub text: Vec<TextItem>,
    pub images: Vec<SnapshotImage>,
}

impl CapturePayload {
    /// Check everything the extension sent. Refuses with a reason; never repairs.
    pub fn check(&self) -> Result<Vec<SnapshotPage>, String> {
        if !matches!(self.mode.as_str(), "page" | "selection" | "snip") {
            return Err("Unknown capture mode.".into());
        }
        if !(self.url.starts_with("https://") || self.url.starts_with("http://"))
            || self.url.len() > 4096
            || self.url.contains(char::is_whitespace)
        {
            return Err("A capture needs the page's web address (http or https).".into());
        }
        if self.pages.is_empty() || self.pages.len() > MAX_PAGES {
            return Err(format!("A capture has between 1 and {MAX_PAGES} pages."));
        }
        if self
            .selection
            .as_ref()
            .is_some_and(|s| s.chars().count() > 20_000)
        {
            return Err("The selection is too long (at most 20,000 characters).".into());
        }
        let mut out = Vec::with_capacity(self.pages.len());
        for (i, p) in self.pages.iter().enumerate() {
            let n = i + 1;
            let ok = |v: f64| v.is_finite() && v > 0.0 && v <= 20_000.0;
            if !ok(p.width) || !ok(p.height) {
                return Err(format!("Page {n} has an impossible size."));
            }
            let jpeg =
                base64_decode(&p.jpeg_base64).ok_or(format!("Page {n}'s picture could not be read."))?;
            if jpeg.len() > MAX_PAGE_IMAGE {
                return Err(format!("Page {n}'s picture is larger than 8 MB."));
            }
            jpeg_size(&jpeg).ok_or(format!("Page {n}'s picture is not a JPEG."))?;
            if p.text.len() > MAX_TEXT_ITEMS {
                return Err(format!("Page {n} has too much text."));
            }
            let text = p
                .text
                .iter()
                .filter(|t| {
                    [t.x, t.y, t.w, t.h].iter().all(|v| v.is_finite())
                        && t.w > 0.0
                        && t.h > 0.0
                        && !t.t.trim().is_empty()
                        // Only text on the page itself: anything outside it was not visible there.
                        && t.x < p.width
                        && t.y < p.height
                        && t.x + t.w > 0.0
                        && t.y + t.h > 0.0
                })
                .map(|t| TextItem {
                    t: t.t
                        .chars()
                        .filter(|c| !c.is_control() || *c == ' ')
                        .take(2_000)
                        .collect(),
                    ..t.clone()
                })
                .collect();
            if p.images.len() > MAX_IMAGES_PER_PAGE {
                return Err(format!("Page {n} has too many pictures."));
            }
            let mut images = Vec::with_capacity(p.images.len());
            for (k, im) in p.images.iter().enumerate() {
                let fits = [im.x, im.y, im.w, im.h].iter().all(|v| v.is_finite())
                    && im.x >= 0.0
                    && im.y >= 0.0
                    && im.w >= 1.0
                    && im.h >= 1.0
                    && im.x + im.w <= p.width + 0.5
                    && im.y + im.h <= p.height + 0.5;
                if !fits {
                    return Err(format!("Picture {} on page {n} is not on the page.", k + 1));
                }
                let jpeg = base64_decode(&im.jpeg_base64)
                    .filter(|b| b.len() <= MAX_PAGE_IMAGE && jpeg_size(b).is_some())
                    .ok_or(format!(
                        "Picture {} on page {n} is not a JPEG Folio can keep.",
                        k + 1
                    ))?;
                images.push(SnapshotImage {
                    x: im.x,
                    y: im.y,
                    w: im.w,
                    h: im.h,
                    jpeg,
                });
            }
            out.push(SnapshotPage {
                width: p.width,
                height: p.height,
                jpeg,
                text,
                images,
            });
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------------------------------------
// The sealed snapshot PDF

/// Width and height of a baseline or progressive JPEG, from its SOF marker. None if it is not one.
pub fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() < 4 || b[0] != 0xFF || b[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        if marker == 0xFF {
            i += 1;
            continue;
        }
        if marker == 0xD8 || (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            if i + 8 >= b.len() {
                return None;
            }
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
            let comps = b.get(i + 9).copied()?;
            // Only RGB (3) or greyscale (1) JPEGs: what a browser's canvas writes.
            return (w > 0 && h > 0 && (comps == 3 || comps == 1)).then_some((w, h));
        }
        i += 2 + len;
    }
    None
}

fn jpeg_components(b: &[u8]) -> u8 {
    // jpeg_size already proved the SOF; find the component count again.
    let mut i = 2;
    while i + 9 < b.len() {
        let marker = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            return b[i + 9];
        }
        i += 2 + len;
    }
    3
}

/// Standard base64 (with or without padding). None on any character outside the alphabet.
pub fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim();
    let s = s
        .split_once(',')
        .map_or(s, |(head, rest)| if head.starts_with("data:") { rest } else { s });
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let bytes: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let body: &[u8] = match bytes.iter().position(|&c| c == b'=') {
        Some(p) => {
            if bytes[p..].iter().any(|&c| c != b'=') || bytes.len() - p > 2 {
                return None;
            }
            &bytes[..p]
        }
        None => &bytes,
    };
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut acc = 0u32;
        for (k, &c) in chunk.iter().enumerate() {
            acc |= val(c)? << (18 - 6 * k);
        }
        let n = chunk.len() * 6 / 8;
        for k in 0..n {
            out.push((acc >> (16 - 8 * k)) as u8);
        }
    }
    Some(out)
}

/// What the PDF records about where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct SnapshotInfo {
    pub url: String,
    pub title: Option<String>,
    pub captured_at: i64,
}

/// CSS pixels to PDF points (96 px = 72 pt).
const PT: f64 = 0.75;

fn pdf_text_string(s: &str) -> String {
    // UTF-16BE with BOM, as hex: safe for any text in the Info dictionary.
    let mut h = String::from("<FEFF");
    for u in s.encode_utf16() {
        h.push_str(&format!("{u:04X}"));
    }
    h.push('>');
    h
}

/// Build the sealed snapshot: one PDF page per snapshot page, each the page's image with an
/// invisible text layer (render mode 3) placed where the text was on screen. The text layer uses
/// one Type0 font whose ToUnicode map gives every character back exactly, so PDF text extraction
/// returns the visible words as they were written, in any script.
pub fn snapshot_pdf(pages: &[SnapshotPage], info: &SnapshotInfo) -> Result<Vec<u8>, String> {
    if pages.is_empty() {
        return Err("A snapshot has at least one page.".into());
    }
    // One CID per distinct character, in order of first use (CID 0 is .notdef).
    let mut cids: Vec<char> = Vec::new();
    let mut cid_of = std::collections::HashMap::new();
    for p in pages {
        for t in &p.text {
            for c in t.t.chars() {
                if let std::collections::hash_map::Entry::Vacant(e) = cid_of.entry(c) {
                    cids.push(c);
                    e.insert(cids.len() as u32);
                }
            }
        }
    }
    if cids.len() > 65_000 {
        return Err("The page uses too many different characters.".into());
    }

    // Objects: 1 catalog, 2 pages, 3 Type0 font, 4 CIDFont, 5 descriptor, 6 ToUnicode, 7 info,
    // then for each page: page, contents, image, and one object per picture on the page.
    let mut objs: Vec<Vec<u8>> = Vec::new();
    let n = pages.len();
    let starts: Vec<usize> = pages
        .iter()
        .scan(8usize, |next, p| {
            let at = *next;
            *next += 3 + p.images.len();
            Some(at)
        })
        .collect();
    let page_obj = |i: usize| starts[i];
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
    objs.push(
        b"<< /Type /Font /Subtype /Type0 /BaseFont /Helvetica /Encoding /Identity-H /DescendantFonts [4 0 R] /ToUnicode 6 0 R >>"
            .to_vec(),
    );
    objs.push(
        b"<< /Type /Font /Subtype /CIDFontType2 /BaseFont /Helvetica /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /FontDescriptor 5 0 R /DW 500 /CIDToGIDMap /Identity >>"
            .to_vec(),
    );
    objs.push(
        b"<< /Type /FontDescriptor /FontName /Helvetica /Flags 32 /FontBBox [-166 -225 1000 931] /ItalicAngle 0 /Ascent 718 /Descent -207 /CapHeight 718 /StemV 88 >>"
            .to_vec(),
    );
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    for chunk in cids.chunks(100).enumerate() {
        let (k, chars) = chunk;
        cmap.push_str(&format!("{} beginbfchar\n", chars.len()));
        for (j, c) in chars.iter().enumerate() {
            let cid = k * 100 + j + 1;
            let mut u = String::new();
            let mut buf = [0u16; 2];
            for unit in c.encode_utf16(&mut buf) {
                u.push_str(&format!("{unit:04X}"));
            }
            cmap.push_str(&format!("<{cid:04X}> <{u}>\n"));
        }
        cmap.push_str("endbfchar\n");
    }
    cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
    objs.push(format!("<< /Length {} >>\nstream\n{cmap}\nendstream", cmap.len()).into_bytes());
    let date = pdf_date(info.captured_at);
    objs.push(
        format!(
            "<< /Producer (Folio Capture) /Creator (Folio Capture) /Title {} /Subject {} /CreationDate (D:{date}Z) >>",
            pdf_text_string(info.title.as_deref().unwrap_or(&info.url)),
            pdf_text_string(&info.url)
        )
        .into_bytes(),
    );

    for (i, p) in pages.iter().enumerate() {
        let (w, h) = (p.width * PT, p.height * PT);
        let image_obj = page_obj(i) + 2;
        let pictures: String = (0..p.images.len())
            .map(|k| format!(" /Im{} {} 0 R", k + 1, image_obj + 1 + k))
            .collect();
        objs.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w:.2} {h:.2}] /Resources << /Font << /F1 3 0 R >> /XObject << /Im0 {image_obj} 0 R{pictures} >> >> /Contents {} 0 R >>",
                page_obj(i) + 1
            )
            .into_bytes(),
        );
        let mut c = format!("q {w:.2} 0 0 {h:.2} 0 0 cm /Im0 Do Q\n");
        // Each picture the student saw is placed again, exactly over itself, as its own image:
        // the page looks the same, and PDF readers (and Glass Screen) find it as a picture.
        for (k, im) in p.images.iter().enumerate() {
            let (iw, ih) = (im.w * PT, im.h * PT);
            let (ix, iy) = (im.x * PT, h - (im.y + im.h) * PT);
            c.push_str(&format!(
                "q {iw:.2} 0 0 {ih:.2} {ix:.2} {iy:.2} cm /Im{} Do Q\n",
                k + 1
            ));
        }
        c.push_str("BT 3 Tr\n");
        for t in reading_order(&p.text) {
            let chars: Vec<char> = t.t.chars().collect();
            if chars.is_empty() {
                continue;
            }
            let size = (t.h * 0.8 * PT).clamp(1.0, 400.0);
            let natural = chars.len() as f64 * 0.5 * size; // DW 500
            let scale = ((t.w * PT) / natural * 100.0).clamp(1.0, 10_000.0);
            let x = t.x * PT;
            let baseline = h - (t.y + t.h * 0.8) * PT;
            let mut hex = String::with_capacity(chars.len() * 4);
            for ch in &chars {
                hex.push_str(&format!("{:04X}", cid_of[ch]));
            }
            c.push_str(&format!(
                "/F1 {size:.2} Tf {scale:.2} Tz 1 0 0 1 {x:.2} {baseline:.2} Tm <{hex}> Tj\n"
            ));
        }
        c.push_str("ET");
        objs.push(format!("<< /Length {} >>\nstream\n{c}\nendstream", c.len()).into_bytes());
        objs.push(jpeg_object(&p.jpeg)?);
        for im in &p.images {
            objs.push(jpeg_object(&im.jpeg)?);
        }
    }

    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objs.len());
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 7 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .as_bytes(),
    );
    Ok(out)
}

/// A JPEG as a PDF image XObject.
fn jpeg_object(jpeg: &[u8]) -> Result<Vec<u8>, String> {
    let (iw, ih) = jpeg_size(jpeg).ok_or("A picture is not a JPEG.")?;
    let cs = if jpeg_components(jpeg) == 1 {
        "/DeviceGray"
    } else {
        "/DeviceRGB"
    };
    let mut img = format!(
        "<< /Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace {cs} /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
        jpeg.len()
    )
    .into_bytes();
    img.extend_from_slice(jpeg);
    img.extend_from_slice(b"\nendstream");
    Ok(img)
}

/// `YYYYMMDDHHmmSS` in UTC for a time in ms since the epoch.
fn pdf_date(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    let s = ms.div_euclid(1000).rem_euclid(86_400);
    format!("{y:04}{m:02}{d:02}{:02}{:02}{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// The UTC calendar date of a time in ms since the epoch, as `YYYY-MM-DD`.
pub fn utc_date(ms: i64) -> String {
    let (y, m, d) = civil(ms.div_euclid(86_400_000));
    format!("{y:04}-{m:02}-{d:02}")
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// ---------------------------------------------------------------------------------------------
// Detected citation details

/// A person's name as a page declares it, split into family and given names without guessing:
/// "Family, Given" is split at the comma; "Given Family" at the last space; one word is a
/// family name (or an organisation).
pub fn author_from(raw: &str) -> Option<Author> {
    let s: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim().trim_end_matches(',').trim();
    if s.is_empty() || s.chars().count() > 300 {
        return None;
    }
    if let Some((family, given)) = s.split_once(',') {
        let (family, given) = (family.trim(), given.trim());
        if family.is_empty() {
            return None;
        }
        return Some(Author {
            family: family.to_string(),
            given: (!given.is_empty()).then(|| given.to_string()),
        });
    }
    match s.rsplit_once(' ') {
        Some((given, family)) => Some(Author {
            family: family.to_string(),
            given: Some(given.to_string()),
        }),
        None => Some(Author {
            family: s.to_string(),
            given: None,
        }),
    }
}

/// A declared date as `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, taken only from ISO-like forms
/// (`2024-03-07T…`, `2024/03/07`, `2024`). Anything else is left out, never guessed.
pub fn date_from(raw: &str) -> Option<String> {
    let s = raw.trim();
    let head: String = s
        .chars()
        .take(10)
        .map(|c| if c == '/' { '-' } else { c })
        .collect();
    let parts: Vec<&str> = head.split('-').collect();
    let num = |p: &str, n: usize| p.len() == n && p.bytes().all(|b| b.is_ascii_digit());
    let cand = match parts.as_slice() {
        [y, m, d, ..] if num(y, 4) && num(m, 2) && d.len() >= 2 && num(&d[..2], 2) => {
            format!("{y}-{m}-{}", &d[..2])
        }
        [y, m] if num(y, 4) && num(m, 2) => format!("{y}-{m}"),
        [y] if num(y, 4) && (s.len() == 4 || !s.as_bytes()[4].is_ascii_digit()) => y.to_string(),
        _ => return None,
    };
    let only = SourceFields {
        issued: Some(cand.clone()),
        ..Default::default()
    };
    crate::research::clean(&only).ok().and_then(|f| f.issued)
}

/// The detected details as source fields. Each field is checked on its own; a malformed one is
/// left out (missing), never repaired, and never makes the whole capture fail.
pub fn detected_fields(m: &DetectedMeta, url: &str, captured_at: i64) -> SourceFields {
    let one = |f: SourceFields| crate::research::clean(&f).ok();
    let text = |v: &Option<String>| -> Option<String> {
        let f = SourceFields {
            title: v.clone(),
            ..Default::default()
        };
        one(f).and_then(|f| f.title)
    };
    let authors: Vec<Author> = m
        .authors
        .iter()
        .filter_map(|a| author_from(a))
        .take(100)
        .collect();
    let authors = one(SourceFields {
        authors: authors.clone(),
        ..Default::default()
    })
    .map(|f| f.authors)
    .unwrap_or_default();
    SourceFields {
        title: text(&m.title),
        authors,
        issued: m.issued.as_deref().and_then(date_from),
        container_title: text(&m.container_title),
        publisher: text(&m.publisher),
        volume: text(&m.volume),
        issue: text(&m.issue),
        pages: text(&m.pages),
        doi: m.doi.as_deref().and_then(|d| {
            one(SourceFields {
                doi: Some(d.to_string()),
                ..Default::default()
            })
            .and_then(|f| f.doi)
        }),
        isbn: m.isbn.as_deref().and_then(|d| {
            one(SourceFields {
                isbn: Some(d.to_string()),
                ..Default::default()
            })
            .and_then(|f| f.isbn)
        }),
        url: one(SourceFields {
            url: Some(url.to_string()),
            ..Default::default()
        })
        .and_then(|f| f.url),
        retrieved: Some(utc_date(captured_at)),
        edition: None,
        handle: None,
    }
}

// ---------------------------------------------------------------------------------------------
// URLs

/// A URL's comparison key: scheme and host lower-cased, default port, fragment and trailing
/// slash removed. Query strings are kept: they often name the document.
pub fn url_key(url: &str) -> String {
    let u = url.trim();
    let u = u.split_once('#').map_or(u, |(a, _)| a);
    let (scheme, rest) = match u.split_once("://") {
        Some((s, r)) => (s.to_ascii_lowercase(), r),
        None => return u.to_string(),
    };
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let mut host = authority.to_ascii_lowercase();
    if (scheme == "https" && host.ends_with(":443")) || (scheme == "http" && host.ends_with(":80")) {
        host.truncate(host.rfind(':').unwrap_or(host.len()));
    }
    let path = if path.len() > 1 {
        path.trim_end_matches('/')
    } else {
        ""
    };
    let path = path
        .strip_prefix('/')
        .map_or(path.to_string(), |p| format!("/{p}"));
    format!("{scheme}://{host}{path}")
}

/// The source captured from this web address, if any (latest capture first). Used by the
/// editor's paste handling: pasted HTML that names its `SourceURL` is matched here.
pub fn source_for_url(conn: &Connection, url: &str) -> rusqlite::Result<Option<Id<kinds::Source>>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT source_id FROM captures WHERE url_key = ?1 AND source_id IS NOT NULL
             ORDER BY captured_at DESC, id DESC LIMIT 1",
            [url_key(url)],
            |r| r.get(0),
        )
        .optional()?;
    Ok(id.and_then(|s| s.parse().ok()))
}

/// A capture as listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureRow {
    pub id: String,
    pub asset_id: String,
    pub source_id: Option<String>,
    pub url: String,
    pub title: Option<String>,
    pub mode: String,
    pub captured_at: i64,
    pub fingerprint: String,
    pub pages: u32,
}

pub fn list(conn: &Connection) -> rusqlite::Result<Vec<CaptureRow>> {
    let mut st = conn.prepare(
        "SELECT id, asset_id, source_id, url, title, mode, captured_at, fingerprint, pages FROM captures
         ORDER BY captured_at DESC, id DESC",
    )?;
    let rows = st.query_map([], |r| {
        Ok(CaptureRow {
            id: r.get(0)?,
            asset_id: r.get(1)?,
            source_id: r.get(2)?,
            url: r.get(3)?,
            title: r.get(4)?,
            mode: r.get(5)?,
            captured_at: r.get(6)?,
            fingerprint: r.get(7)?,
            pages: r.get(8)?,
        })
    })?;
    rows.collect()
}

// ---------------------------------------------------------------------------------------------
// Receiver state (app database)

/// Whether the student has turned the receiver on. Off by default.
pub fn enabled(app: &Connection) -> rusqlite::Result<bool> {
    Ok(app
        .query_row("SELECT enabled FROM capture_settings WHERE id = 1", [], |r| {
            r.get::<_, i64>(0)
        })
        .optional()?
        .unwrap_or(0)
        == 1)
}

/// SHA-256 of a pairing token, hex. Only this is stored.
pub fn token_hash(token: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Is this token a paired, unrevoked extension's?
pub fn token_valid(app: &Connection, token: &str) -> rusqlite::Result<bool> {
    if token.len() < 32 || token.len() > 256 {
        return Ok(false);
    }
    app.query_row(
        "SELECT EXISTS (SELECT 1 FROM capture_tokens WHERE token_hash = ?1 AND revoked_at IS NULL)",
        [token_hash(token)],
        |r| r.get(0),
    )
}

/// What Folio proves it is with (audit O7): `HMAC-SHA256(key = SHA-256(token), "folio-capture-proof-v1:" + nonce)`,
/// hex. Before the extension sends its token or a capture, it asks whoever answers on the
/// receiver's port to compute this for a fresh nonce. Only the real Folio, which stored the
/// token's hash at pairing, can; another program that took the port cannot, and the extension
/// then sends nothing. The token's id is the first 16 hex digits of its hash (not secret).
pub fn proof_for(token_hash_hex: &str, nonce: &str) -> Option<String> {
    let key = hex::decode(token_hash_hex).ok()?;
    let msg = format!("{PROOF_LABEL}{nonce}");
    Some(hex::encode(hmac_sha256(&key, msg.as_bytes())))
}

/// The text the proof is computed over, before the nonce.
pub const PROOF_LABEL: &str = "folio-capture-proof-v1:";

/// Folio's proof for a paired, unrevoked token's id and a nonce; `None` when the id is not a
/// paired extension's or either value is malformed (nonce: 32 to 128 hex digits).
pub fn proof(app: &Connection, token_id: &str, nonce: &str) -> rusqlite::Result<Option<String>> {
    let hexy = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if token_id.len() != 16 || !hexy(token_id) || !(32..=128).contains(&nonce.len()) || !hexy(nonce) {
        return Ok(None);
    }
    let hash: Option<String> = app
        .query_row(
            "SELECT token_hash FROM capture_tokens WHERE substr(token_hash, 1, 16) = ?1 AND revoked_at IS NULL",
            [token_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(hash.and_then(|h| proof_for(&h, nonce)))
}

/// HMAC-SHA256 (RFC 2104) over `sha2`, which Folio already uses; no new dependency.
pub fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    use sha2::{Digest, Sha256};
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let pad = |b: u8| k.map(|x| x ^ b);
    let inner = Sha256::new().chain_update(pad(0x36)).chain_update(msg).finalize();
    Sha256::new()
        .chain_update(pad(0x5c))
        .chain_update(inner)
        .finalize()
        .into()
}

/// How many extensions are paired and not revoked.
pub fn paired_count(app: &Connection) -> rusqlite::Result<u32> {
    app.query_row(
        "SELECT COUNT(*) FROM capture_tokens WHERE revoked_at IS NULL",
        [],
        |r| r.get(0),
    )
}

/// Is this file a capture's sealed snapshot?
pub fn is_snapshot(conn: &Connection, asset: Id<kinds::SourceAsset>) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM captures WHERE asset_id = ?1)",
        [asset.to_string()],
        |r| r.get(0),
    )
}

/// Where each visible line of the snapshot sits, in the snapshot's extracted text: each line the
/// browser laid out (`pages[i].text`, in the order the snapshot writes them) is found, word for
/// word, in that page's text (`segments` give each page's characters), and its box becomes a
/// fraction of the page. Observed, never estimated: a line that cannot be found is left out.
pub fn word_positions(
    text: &str,
    segments: &[csm::TextSegment],
    pages: &[SnapshotPage],
) -> Vec<crate::ocrwords::PageWords> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let n = i as u32 + 1;
        let on_page: Vec<&csm::TextSegment> = segments.iter().filter(|s| s.locator.page == Some(n)).collect();
        let (Some(from), Some(to)) = (
            on_page.iter().map(|s| s.locator.char_start as usize).min(),
            on_page.iter().map(|s| s.locator.char_end as usize).max(),
        ) else {
            continue;
        };
        let mut cursor = from;
        let mut words = Vec::new();
        for t in reading_order(&p.text) {
            let found = crate::research::quote_range(&chars, cursor, to, &t.t)
                .or_else(|| crate::research::quote_range(&chars, from, to, &t.t));
            let Some((a, b)) = found else { continue };
            if a >= cursor {
                cursor = b;
            }
            let clamp = |v: f64| (v as f32).clamp(0.0, 1.0);
            let (x, y) = (clamp(t.x / p.width), clamp(t.y / p.height));
            words.push(crate::ocrwords::OcrWord {
                start: a as u32,
                end: b as u32,
                x,
                y,
                w: clamp(t.w / p.width).min(1.0 - x),
                h: clamp(t.h / p.height).min(1.0 - y),
            });
        }
        if !words.is_empty() {
            out.push(crate::ocrwords::PageWords { page: Some(n), words });
        }
    }
    out
}

/// Top to bottom, then left to right: the order the snapshot's text layer is written in, which
/// is the order PDF text extraction follows.
fn reading_order(items: &[TextItem]) -> Vec<&TextItem> {
    let mut v: Vec<&TextItem> = items.iter().collect();
    v.sort_by(|a, b| {
        (a.y + a.h * 0.5)
            .partial_cmp(&(b.y + b.h * 0.5))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
    });
    v
}

// ---------------------------------------------------------------------------------------------
// Handlers

fn bad(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn io(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "capture write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordPayload {
    asset_id: String,
    source_id: Option<String>,
    url: String,
    title: Option<String>,
    mode: String,
    captured_at: i64,
    fingerprint: String,
    pages: u32,
    /// Where each visible line sat on its snapshot page, as the browser laid it out, matched to
    /// the snapshot's text (see [`word_positions`]). Kept with the source's word positions.
    #[serde(default)]
    words: Vec<crate::ocrwords::PageWords>,
    /// The person at this computer who captured the page (ADR-0060): Folio records the capture,
    /// at their request, so it counts under their name rather than Folio's.
    #[serde(default)]
    requested_by: Option<Id<kinds::Person>>,
}

fn record(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RecordPayload = serde_json::from_value(payload.clone())
        .map_err(|_| bad(ctx, "The capture record was not understood."))?;
    let asset: Id<kinds::SourceAsset> = p.asset_id.parse().map_err(|_| bad(ctx, "Unknown file."))?;
    let a = crate::assets::get(ctx.tx(), asset)
        .map_err(|e| io(ctx, e))?
        .ok_or_else(|| bad(ctx, "The snapshot is not in this project."))?;
    if a.sha256 != p.fingerprint {
        return Err(bad(
            ctx,
            "The snapshot's fingerprint does not match the stored file.",
        ));
    }
    if !matches!(p.mode.as_str(), "page" | "selection" | "snip") || p.pages == 0 {
        return Err(bad(ctx, "Unknown capture mode."));
    }
    if !p.words.is_empty() {
        let len = ctx
            .tx()
            .query_row(
                "SELECT length(text) FROM assets WHERE id = ?1",
                [&p.asset_id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .map_err(|e| io(ctx, e))?
            .unwrap_or(0);
        let fraction = |v: f32| v.is_finite() && (0.0..=1.0).contains(&v);
        let sound = p.words.iter().all(|pw| {
            pw.page.is_some_and(|n| n >= 1 && n <= p.pages)
                && pw.words.iter().all(|w| {
                    w.start < w.end
                        && i64::from(w.end) <= len
                        && fraction(w.x)
                        && fraction(w.y)
                        && fraction(w.w)
                        && fraction(w.h)
                        && w.x + w.w <= 1.001
                        && w.y + w.h <= 1.001
                })
        });
        if !sound {
            return Err(bad(ctx, "The capture's word positions do not fit its snapshot."));
        }
        crate::ocrwords::store(ctx.tx(), asset, &p.words).map_err(|e| io(ctx, e))?;
    }
    let id: Id<kinds::Capture> = Id::new();
    ctx.tx()
        .execute(
            "INSERT INTO captures (id, asset_id, source_id, url, url_key, title, mode, captured_at, fingerprint, pages, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                id.to_string(),
                p.asset_id,
                p.source_id,
                p.url,
                url_key(&p.url),
                p.title,
                p.mode,
                p.captured_at,
                p.fingerprint,
                p.pages,
                csm::now_ms()
            ],
        )
        .map_err(|e| io(ctx, e))?;
    let mut body = json!({ "id": id, "asset_id": p.asset_id, "source_id": p.source_id, "url": p.url, "mode": p.mode,
        "fingerprint": p.fingerprint, "pages": p.pages, "captured_at": p.captured_at });
    if let Some(person) = p.requested_by {
        body["requested_by"] = json!(person);
    }
    ctx.emit("capture.recorded", Some(id.to_string()), None, body.clone());
    Ok(body)
}

fn enable(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let on = payload["enabled"]
        .as_bool()
        .ok_or_else(|| bad(ctx, "Say whether capture is on or off."))?;
    ctx.tx()
        .execute(
            "INSERT INTO capture_settings (id, enabled, revision, updated_at) VALUES (1, ?1, 1, ?2)
             ON CONFLICT (id) DO UPDATE SET enabled = excluded.enabled, revision = revision + 1, updated_at = excluded.updated_at",
            params![i64::from(on), csm::now_ms()],
        )
        .map_err(|e| io(ctx, e))?;
    let body = json!({ "enabled": on });
    ctx.emit(
        if on { "capture.enabled" } else { "capture.disabled" },
        Some("capture".into()),
        None,
        body.clone(),
    );
    Ok(body)
}

fn paired(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let hash = payload["token_hash"]
        .as_str()
        .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| bad(ctx, "The pairing was not understood."))?;
    let label: String = payload["label"]
        .as_str()
        .unwrap_or("Browser extension")
        .chars()
        .filter(|c| !c.is_control())
        .take(100)
        .collect();
    ctx.tx()
        .execute(
            "INSERT INTO capture_tokens (token_hash, label, created_at) VALUES (?1, ?2, ?3)",
            params![hash, label, csm::now_ms()],
        )
        .map_err(|e| io(ctx, e))?;
    // The token itself is never recorded, not even its hash, in the event.
    let body = json!({ "label": label });
    ctx.emit("capture.paired", Some("capture".into()), None, body.clone());
    Ok(body)
}

fn revoke_all(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let n = ctx
        .tx()
        .execute(
            "UPDATE capture_tokens SET revoked_at = ?1 WHERE revoked_at IS NULL",
            [csm::now_ms()],
        )
        .map_err(|e| io(ctx, e))?;
    let body = json!({ "revoked": n });
    ctx.emit("capture.revoked", Some("capture".into()), None, body.clone());
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_and_refuses_junk() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(base64_decode("aGVsbG8").as_deref(), Some(&b"hello"[..]));
        assert_eq!(
            base64_decode("data:image/jpeg;base64,AAEC").as_deref(),
            Some(&[0u8, 1, 2][..])
        );
        assert!(base64_decode("aGVs*G8=").is_none());
        assert!(base64_decode("a").is_none());
        assert!(base64_decode("aG=Vs").is_none());
    }

    #[test]
    fn urls_compare_by_what_names_the_document() {
        assert_eq!(
            url_key("HTTPS://Example.org:443/a/b/#x"),
            "https://example.org/a/b"
        );
        assert_eq!(url_key("https://example.org/a/b"), "https://example.org/a/b");
        assert_eq!(url_key("https://example.org/"), "https://example.org");
        assert_ne!(
            url_key("https://example.org/a?id=1"),
            url_key("https://example.org/a?id=2")
        );
    }

    #[test]
    fn names_and_dates_are_split_or_left_out_never_guessed() {
        assert_eq!(
            author_from("Lindqvist, Anna"),
            Some(Author {
                family: "Lindqvist".into(),
                given: Some("Anna".into())
            })
        );
        assert_eq!(
            author_from("Anna  M. Lindqvist"),
            Some(Author {
                family: "Lindqvist".into(),
                given: Some("Anna M.".into())
            })
        );
        assert_eq!(
            author_from("UNESCO"),
            Some(Author {
                family: "UNESCO".into(),
                given: None
            })
        );
        assert_eq!(author_from("  "), None);
        assert_eq!(date_from("2024-03-07T10:00:00Z").as_deref(), Some("2024-03-07"));
        assert_eq!(date_from("2024/03/07").as_deref(), Some("2024-03-07"));
        assert_eq!(date_from("2024").as_deref(), Some("2024"));
        assert_eq!(date_from("2024-03").as_deref(), Some("2024-03"));
        assert_eq!(date_from("March 7, 2024"), None);
        assert_eq!(date_from("2024-13-01"), None);
        assert_eq!(date_from("20240307"), None);
        assert_eq!(utc_date(0), "1970-01-01");
        assert_eq!(utc_date(1_764_547_200_000), "2025-12-01");
    }

    #[test]
    fn detected_fields_keep_what_checks_out_and_drop_the_rest() {
        let m = DetectedMeta {
            title: Some("  Designing Responsibility ".into()),
            authors: vec!["Lindqvist, Anna".into(), "".into()],
            issued: Some("sometime in spring".into()),
            doi: Some("not-a-doi".into()),
            container_title: Some("Journal of Strategic Studies".into()),
            ..Default::default()
        };
        let f = detected_fields(&m, "https://example.org/a", 1_764_547_200_000);
        assert_eq!(f.title.as_deref(), Some("Designing Responsibility"));
        assert_eq!(f.authors.len(), 1);
        assert_eq!(f.issued, None, "an unreadable date is left out");
        assert_eq!(f.doi, None, "a malformed DOI is left out");
        assert_eq!(f.url.as_deref(), Some("https://example.org/a"));
        assert_eq!(f.retrieved.as_deref(), Some("2025-12-01"));
    }
}

#[cfg(test)]
mod proof_tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_4231() {
        // Test case 2 of RFC 4231.
        assert_eq!(
            hex::encode(hmac_sha256(b"Jefe", b"what do ya want for nothing?")),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // Test case 6: a key longer than the block.
        assert_eq!(
            hex::encode(hmac_sha256(
                &[0xaa; 131],
                b"Test Using Larger Than Block-Size Key - Hash Key First"
            )),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn only_a_paired_token_s_id_gets_a_proof() {
        let app = Connection::open_in_memory().expect("db");
        app.execute_batch(
            "CREATE TABLE capture_tokens (token_hash TEXT PRIMARY KEY, label TEXT, created_at INTEGER, revoked_at INTEGER);",
        )
        .expect("table");
        let token = "a".repeat(64);
        let h = token_hash(&token);
        app.execute(
            "INSERT INTO capture_tokens (token_hash, label, created_at) VALUES (?1, 'x', 1)",
            [&h],
        )
        .expect("insert");
        let nonce = "0123456789abcdef".repeat(2);
        let p = proof(&app, &h[..16], &nonce).expect("q").expect("paired");
        assert_eq!(Some(p.clone()), proof_for(&h, &nonce));
        assert_eq!(p.len(), 64);
        // Another nonce, another proof; an unknown id, a short nonce, or capitals: none.
        assert_ne!(proof(&app, &h[..16], &"1".repeat(32)).expect("q"), Some(p));
        assert_eq!(proof(&app, "0000000000000000", &nonce).expect("q"), None);
        assert_eq!(proof(&app, &h[..16], "abc").expect("q"), None);
        assert_eq!(proof(&app, &h[..16].to_uppercase(), &nonce).expect("q"), None);
        app.execute("UPDATE capture_tokens SET revoked_at = 2", [])
            .expect("revoke");
        assert_eq!(proof(&app, &h[..16], &nonce).expect("q"), None);
    }
}

//! Source details read from a file's own structure, in the limited child (ADR-0048).
//!
//! Every value keeps where it was found (which property or tag, and the page when there is one)
//! and how much it can be relied on, and nothing is merged: two places that disagree give two
//! values. Values are read, never made up; the only changes are stated normalisations (dates to
//! `YYYY[-MM[-DD]]` with the written form kept, DOI prefixes removed, whitespace squashed).
//! What can be read: PDF document properties and XMP, Word/PowerPoint/Excel properties, EPUB
//! package metadata, HTML meta tags (Highwire `citation_*`, Dublin Core, PRISM, OpenGraph,
//! schema.org JSON-LD, canonical link, `<title>`, byline), picture metadata (EXIF, XMP, IPTC,
//! PNG text), Markdown/text front matter, JSON with bibliographic keys, and reference files
//! (BibTeX, RIS, CSL-JSON), whose entries are listed one by one.

use csm::{Author, SourceFields, SourceKind};
use serde::{Deserialize, Serialize};

use crate::html::Token;
use crate::xml::Node;

/// Bumped when detection learns something new: files detected by an older version are looked at
/// again in the background.
pub const DETECTOR_VERSION: u32 = 1;
/// Most details kept for one file.
pub const MAX_DETAILS: usize = 300;
/// Most reference entries kept from one reference file.
pub const MAX_REFERENCES: usize = 5_000;
/// Longest value kept (characters); longer ones are left out, not cut.
pub const MAX_VALUE_CHARS: usize = 1_000;

/// How much a detected value can be relied on, by where it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Written for citation: publisher tags (`citation_*`, PRISM), reference entries, an
    /// identifier whose form or check digit is right.
    High,
    /// General properties often right and often not (document properties, OpenGraph, EXIF).
    Medium,
    /// A guess by a stated rule (a page `<title>`, a byline, a licensee's company).
    Low,
}

/// One value found in a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detail {
    /// A source field (`title`, `authors`, `issued`, `container_title`, `publisher`, `volume`,
    /// `issue`, `pages`, `doi`, `isbn`, `url`, `retrieved`) or an informational one (`issn`,
    /// `arxiv`, `pmid`, `pmcid`, `subject`, `keywords`, `rights`, `credit`, `language`,
    /// `created`, `description`, `company`).
    pub field: String,
    pub value: String,
    /// The value as written, when Folio normalised it (dates).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw: Option<String>,
    /// Where it was found, in words.
    pub found_in: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    pub confidence: Confidence,
}

/// One entry of a reference file (BibTeX, RIS, CSL-JSON), as the file gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefEntry {
    pub kind: SourceKind,
    pub fields: SourceFields,
    /// The entry's key or type as written (`@article{lindqvist2024`, `TY  - JOUR`).
    pub label: String,
    /// Where in the file (entry number, line).
    pub found_in: String,
    /// Fields the entry has that Folio could not read, in words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<String>,
}

/// Everything detection found in one file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDetails {
    #[serde(default)]
    pub details: Vec<Detail>,
    #[serde(default)]
    pub references: Vec<RefEntry>,
    /// What could not be read, in words.
    #[serde(default)]
    pub notes: Vec<String>,
}

impl FileDetails {
    fn add(&mut self, field: &str, value: &str, found_in: impl Into<String>, confidence: Confidence) {
        self.add_full(field, value, None, found_in.into(), None, confidence);
    }
    fn add_date(&mut self, field: &str, raw: &str, found_in: impl Into<String>, confidence: Confidence) {
        if let Some(d) = iso_date(raw) {
            let raw = raw.trim();
            let keep = (raw != d).then(|| raw.to_string());
            self.add_full(field, &d, keep, found_in.into(), None, confidence);
        }
    }
    fn add_full(
        &mut self,
        field: &str,
        value: &str,
        raw: Option<String>,
        found_in: String,
        page: Option<u32>,
        confidence: Confidence,
    ) {
        let v = squash(value);
        if v.is_empty() || v.chars().count() > MAX_VALUE_CHARS || v.chars().any(char::is_control) {
            return;
        }
        let v = match field {
            "doi" => match doi_of(&v) {
                Some(d) => d,
                None => return,
            },
            "isbn" => match isbn_of(&v) {
                Some(d) => d,
                None => return,
            },
            "url" if !(v.starts_with("https://") || v.starts_with("http://")) => return,
            _ => v,
        };
        if self.details.len() >= MAX_DETAILS
            || self
                .details
                .iter()
                .any(|d| d.field == field && d.value == v && d.found_in == found_in)
        {
            return;
        }
        self.details.push(Detail {
            field: field.into(),
            value: v,
            raw,
            found_in,
            page,
            confidence,
        });
    }
}

/// Whitespace runs as one space, trimmed.
pub fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A DOI in its bare `10.x/y` form, when the value is one.
pub fn doi_of(s: &str) -> Option<String> {
    let mut d = s.trim();
    for p in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "doi.org/",
        "info:doi/",
        "doi:",
        "DOI:",
        "DOI ",
        "doi ",
    ] {
        if let Some(rest) = d.strip_prefix(p) {
            d = rest.trim();
        }
    }
    let (prefix, suffix) = d.split_once('/')?;
    let reg = prefix.strip_prefix("10.")?;
    let ok = (4..=9).contains(&reg.split('.').next()?.len())
        && reg.chars().all(|c| c.is_ascii_digit() || c == '.')
        && !suffix.is_empty()
        && !suffix.contains(char::is_whitespace);
    ok.then(|| d.trim_end_matches(['.', ',', ';']).to_string())
}

/// An ISBN whose check digit matches, digits only.
pub fn isbn_of(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s
        .strip_prefix("urn:isbn:")
        .or_else(|| s.strip_prefix("ISBN"))
        .or_else(|| s.strip_prefix("isbn:"))
        .unwrap_or(s)
        .trim_start_matches([':', ' ', '-']);
    let c: Vec<char> = s.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    match c.len() {
        10 => {
            let mut sum = 0;
            for (i, ch) in c.iter().enumerate() {
                let v = if i == 9 && matches!(ch, 'X' | 'x') {
                    10
                } else {
                    ch.to_digit(10)?
                };
                sum += v * (10 - i as u32);
            }
            (sum % 11 == 0).then(|| c.iter().collect::<String>().to_uppercase())
        }
        13 => {
            let mut sum = 0;
            for (i, ch) in c.iter().enumerate() {
                sum += ch.to_digit(10)? * if i % 2 == 0 { 1 } else { 3 };
            }
            (sum % 10 == 0).then(|| c.iter().collect())
        }
        _ => None,
    }
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

fn month_of(w: &str) -> Option<u32> {
    let w = w.trim_end_matches('.').to_ascii_lowercase();
    if w.len() < 3 {
        return None;
    }
    let pos = MONTHS.iter().position(|m| w.starts_with(m))?;
    // "March", "Mar", "Sept"; not words that merely start like a month ("mayor").
    let full = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ][pos];
    (full.starts_with(&w) || w == "sept").then_some(pos as u32 + 1)
}

fn ymd(y: u32, m: Option<u32>, d: Option<u32>) -> Option<String> {
    if !(1000..=2999).contains(&y) {
        return None;
    }
    match (m, d) {
        (None, _) => Some(format!("{y:04}")),
        (Some(m), None) if (1..=12).contains(&m) => Some(format!("{y:04}-{m:02}")),
        (Some(m), Some(d)) if (1..=12).contains(&m) && (1..=31).contains(&d) => {
            Some(format!("{y:04}-{m:02}-{d:02}"))
        }
        _ => None,
    }
}

/// A date as `YYYY`, `YYYY-MM` or `YYYY-MM-DD`, read by stated rules from the forms files use:
/// ISO 8601 (time dropped), `YYYY/MM/DD`, EXIF `YYYY:MM:DD`, PDF `D:YYYYMMDD…`, IPTC
/// `YYYYMMDD`, "12 March 2020", "March 12, 2020", "March 2020", "2020 Mar 12". Day-first or
/// month-first numbers (`03/04/2020`) are ambiguous and give nothing.
pub fn iso_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    let s = s.strip_prefix("D:").unwrap_or(s);
    let num = |t: &str| t.parse::<u32>().ok();
    // Compact digits: YYYYMMDD[...] (PDF, IPTC) or YYYY.
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() >= 8 && (s.len() == digits.len() || !s[digits.len()..].starts_with(['-', '/', ':', '.']))
    {
        return ymd(
            num(&digits[..4])?,
            Some(num(&digits[4..6])?),
            Some(num(&digits[6..8])?),
        );
    }
    if digits.len() == 4 && s.len() > 4 && s[4..].starts_with(['-', '/', ':', '.']) {
        // YYYY-MM[-DD][Thh…]
        let head: String = s
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != 'T')
            .collect();
        let parts: Vec<&str> = head.split(['-', '/', ':', '.']).collect();
        let y = num(parts[0])?;
        let m = parts
            .get(1)
            .filter(|p| p.len() <= 2 && !p.is_empty())
            .and_then(|p| num(p));
        let d = parts
            .get(2)
            .filter(|p| p.len() <= 2 && !p.is_empty())
            .and_then(|p| num(p));
        if parts.get(1).is_some() && m.is_none() {
            return None;
        }
        return ymd(y, m, d);
    }
    if digits.len() == 4 && s.len() == 4 {
        return ymd(num(s)?, None, None);
    }
    // Words: day, month name and year in any of the usual orders.
    let words: Vec<String> = s
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .map(|w| w.trim_end_matches(['.', ',']).to_string())
        .collect();
    if words.len() > 4 {
        return None;
    }
    let mut y = None;
    let mut m = None;
    let mut d = None;
    for w in &words {
        let wl = w
            .trim_end_matches("st")
            .trim_end_matches("nd")
            .trim_end_matches("rd")
            .trim_end_matches("th");
        if let Some(mm) = month_of(w) {
            if m.replace(mm).is_some() {
                return None;
            }
        } else if w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()) {
            if y.replace(num(w)?).is_some() {
                return None;
            }
        } else if (1..=2).contains(&wl.len()) && wl.chars().all(|c| c.is_ascii_digit()) {
            if d.replace(num(wl)?).is_some() {
                return None;
            }
        } else {
            return None;
        }
    }
    let y = y?;
    if d.is_some() && m.is_none() {
        return None;
    }
    ymd(y, m, d)
}

// ---------------------------------------------------------------------------------------------
// Entry point

/// Detect what a file says about its source. `pdf_info` carries a PDF's document properties
/// (read by PDFium in [`crate::extract_full`]) as `(property, value)` pairs.
pub fn detect(media_type: &str, bytes: &[u8], pdf_info: &[(&str, String)]) -> FileDetails {
    let mut out = FileDetails::default();
    let r = match media_type {
        "application/pdf" => {
            pdf(&mut out, bytes, pdf_info);
            Ok(())
        }
        "text/html" => std::str::from_utf8(bytes)
            .map_err(|_| "This page is not UTF-8 text.".to_string())
            .and_then(|s| html(&mut out, s, "the page")),
        "text/markdown" | "text/plain" => {
            if let Ok(s) = std::str::from_utf8(bytes) {
                front_matter(&mut out, s);
            }
            Ok(())
        }
        "application/json" => std::str::from_utf8(bytes)
            .map_err(|_| "This file is not UTF-8 text.".to_string())
            .and_then(|s| json(&mut out, s)),
        "application/x-bibtex" => std::str::from_utf8(bytes)
            .map_err(|_| "This file is not UTF-8 text.".to_string())
            .map(|s| bibtex(&mut out, s)),
        "application/x-research-info-systems" => std::str::from_utf8(bytes)
            .map_err(|_| "This file is not UTF-8 text.".to_string())
            .map(|s| ris(&mut out, s)),
        "image/jpeg" | "image/png" | "image/webp" => {
            image(&mut out, media_type, bytes);
            Ok(())
        }
        m if crate::office::is_ooxml(m) => crate::zip::Zip::open(bytes).and_then(|z| ooxml(&mut out, &z, m)),
        "application/epub+zip" => crate::zip::Zip::open(bytes).and_then(|z| epub(&mut out, &z)),
        crate::office::ODT => crate::zip::Zip::open(bytes).and_then(|z| odf_meta(&mut out, &z)),
        "application/rtf" => crate::rtf::parse(bytes).map(|r| rtf_info(&mut out, &r)),
        "application/msword" => crate::worddoc::parse(bytes).map(|d| doc_info(&mut out, &d)),
        _ => Ok(()),
    };
    if let Err(why) = r {
        out.notes.push(why);
    }
    out
}

// ---------------------------------------------------------------------------------------------
// PDF

/// Largest XMP packet read from a PDF.
const MAX_XMP: usize = 2 * 1024 * 1024;

fn pdf(out: &mut FileDetails, bytes: &[u8], info: &[(&str, String)]) {
    use Confidence::*;
    for (k, v) in info {
        let at = format!("the PDF's document properties ({k})");
        match *k {
            "Title" => out.add("title", v, at, Medium),
            "Author" => out.add("authors", v, at, Medium),
            "Subject" => {
                out.add("subject", v, at.clone(), Low);
                // Publishers often put the whole citation here, DOI included.
                if let Some(d) = find_doi_in(v) {
                    out.add("doi", &d, at, Medium);
                }
            }
            "Keywords" => out.add("keywords", v, at, Low),
            "CreationDate" => out.add_date("created", v, at, Low),
            _ => {}
        }
    }
    for x in xmp_packets(bytes) {
        match crate::xml::parse(&x) {
            Ok(root) => xmp(out, &root, "the PDF's XMP metadata"),
            Err(_) => out.notes.push("The PDF's XMP metadata could not be read.".into()),
        }
    }
}

/// The first DOI written anywhere in a short text.
fn find_doi_in(s: &str) -> Option<String> {
    let i = s.find("10.")?;
    let rest: String = s[i..].chars().take_while(|c| !c.is_whitespace()).collect();
    doi_of(rest.trim_end_matches([')', ']', '.', ',', ';']))
}

/// XMP packets in a PDF: uncompressed packets found by their wrapper (as the XMP standard
/// intends), and metadata streams compressed with Flate, inflated under a limit.
fn xmp_packets(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let find = |hay: &[u8], needle: &[u8], from: usize| {
        hay.get(from..)?
            .windows(needle.len())
            .position(|w| w == needle)
            .map(|p| p + from)
    };
    let mut from = 0;
    while out.len() < 4 {
        let Some(s) = find(bytes, b"<x:xmpmeta", from) else {
            break;
        };
        let Some(e) = find(bytes, b"</x:xmpmeta>", s) else {
            break;
        };
        let end = e + b"</x:xmpmeta>".len();
        if end - s <= MAX_XMP {
            out.push(String::from_utf8_lossy(&bytes[s..end]).into_owned());
        }
        from = end;
    }
    if !out.is_empty() {
        return out;
    }
    // Compressed metadata streams: a dictionary naming /Type /Metadata and /FlateDecode.
    let mut from = 0;
    let mut tried = 0;
    while tried < 8 {
        let Some(at) = find(bytes, b"/Metadata", from) else {
            break;
        };
        from = at + 9;
        let dict_start = bytes[..at].iter().rposition(|&b| b == b'<').unwrap_or(0);
        let Some(stream) = find(bytes, b"stream", at) else {
            break;
        };
        if stream - at > 512 {
            continue;
        }
        let dict = &bytes[dict_start.saturating_sub(1)..stream];
        if !dict.windows(6).any(|w| w == b"/Type ") && !dict.windows(5).any(|w| w == b"/Type") {
            continue;
        }
        tried += 1;
        let mut data_start = stream + 6;
        while data_start < bytes.len() && (bytes[data_start] == b'\r' || bytes[data_start] == b'\n') {
            data_start += 1;
        }
        let Some(end) = find(bytes, b"endstream", data_start) else {
            break;
        };
        let data = &bytes[data_start..end];
        let text = if dict.windows(11).any(|w| w == b"FlateDecode") {
            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(data, MAX_XMP).ok()
        } else {
            Some(data.to_vec())
        };
        if let Some(t) = text {
            let t = String::from_utf8_lossy(&t).into_owned();
            if t.contains("xmpmeta") || t.contains("rdf:RDF") {
                out.push(t);
            }
        }
    }
    out
}

/// The values of XMP properties, as (canonical name, values) in document order: from attributes
/// of `rdf:Description` and from property elements (`rdf:Seq`/`Bag`/`Alt` items, the
/// `x-default` language first).
fn xmp_props(root: &Node) -> Vec<(String, Vec<String>)> {
    let mut props: Vec<(String, Vec<String>)> = Vec::new();
    let mut descs = Vec::new();
    root.find_all("rdf:Description", &mut descs);
    for d in descs {
        for (k, v) in &d.attrs {
            if !k.starts_with("rdf:") && k.contains(':') {
                props.push((k.clone(), vec![v.clone()]));
            }
        }
        for p in &d.children {
            let container = p
                .children
                .iter()
                .find(|c| matches!(c.name.as_str(), "rdf:Seq" | "rdf:Bag" | "rdf:Alt"));
            let values = match container {
                Some(c) => {
                    let mut items: Vec<&Node> = c.children.iter().filter(|n| n.name == "rdf:li").collect();
                    items.sort_by_key(|n| n.attr("xml:lang") != Some("x-default"));
                    items.into_iter().map(|n| n.all_text()).collect()
                }
                None => vec![p.all_text()],
            };
            let values: Vec<String> = values
                .into_iter()
                .map(|v| squash(&v))
                .filter(|v| !v.is_empty())
                .collect();
            if !values.is_empty() {
                props.push((p.name.clone(), values));
            }
        }
    }
    props
}

/// Map XMP properties to details. `whose` says where ("the PDF's XMP metadata").
fn xmp(out: &mut FileDetails, root: &Node, whose: &str) {
    use Confidence::*;
    let props = xmp_props(root);
    let get = |n: &str| props.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
    let mut start_end = (None, None);
    for (name, values) in &props {
        let at = format!("{whose} ({name})");
        let first = values[0].as_str();
        match name.as_str() {
            "dc:title" => out.add("title", first, at, Medium),
            "dc:creator" => out.add("authors", &values.join("; "), at, Medium),
            "dc:publisher" => out.add("publisher", first, at, Medium),
            "dc:date" => out.add_date("issued", first, at, Medium),
            "dc:identifier" => {
                if let Some(d) = doi_of(first) {
                    out.add("doi", &d, at, High);
                } else if let Some(i) = isbn_of(first) {
                    out.add("isbn", &i, at, High);
                }
            }
            "dc:rights" => out.add("rights", first, at, Medium),
            "dc:description" => out.add("description", first, at, Low),
            "dc:subject" => out.add("keywords", &values.join("; "), at, Low),
            "prism:doi" | "pdfx:doi" | "pdfx:DOI" => out.add("doi", first, at, High),
            "prism:url" => out.add("url", first, at, Medium),
            "prism:publicationName" => out.add("container_title", first, at, High),
            "prism:volume" => out.add("volume", first, at, High),
            "prism:number" | "prism:issueIdentifier" => out.add("issue", first, at, High),
            "prism:pageRange" => out.add("pages", &first.replace(['–', '—'], "-"), at, High),
            "prism:startingPage" => start_end.0 = Some(first.to_string()),
            "prism:endingPage" => start_end.1 = Some(first.to_string()),
            "prism:coverDate" | "prism:publicationDate" | "prism:coverDisplayDate" => {
                out.add_date("issued", first, at, High)
            }
            "prism:issn" | "prism:eIssn" => out.add("issn", first, at, High),
            "prism:isbn" => out.add("isbn", first, at, High),
            "xmp:CreateDate" => out.add_date("created", first, at, Low),
            "photoshop:Credit" => out.add("credit", first, at, Medium),
            "photoshop:DateCreated" => out.add_date("created", first, at, Medium),
            "photoshop:Source" => out.add("credit", first, at, Low),
            "xmpRights:WebStatement" => out.add("rights", first, at, Low),
            _ => {}
        }
    }
    if let (Some(s), e) = start_end {
        let pages = match e {
            Some(e) if e != s => format!("{s}-{e}"),
            _ => s,
        };
        out.add(
            "pages",
            &pages,
            format!("{whose} (prism:startingPage/endingPage)"),
            High,
        );
    }
    let _ = get;
}

// ---------------------------------------------------------------------------------------------
// Word, PowerPoint, Excel

fn ooxml(out: &mut FileDetails, z: &crate::zip::Zip<'_>, media_type: &str) -> Result<(), String> {
    use Confidence::*;
    let what = crate::office::kind_word(media_type);
    if let Some(core) = z.text("docProps/core.xml")? {
        let root = crate::xml::parse(&core)?;
        for c in &root.children {
            let at = format!("the {what} file's properties ({})", c.name);
            let v = c.all_text();
            match c.name.as_str() {
                "dc:title" => out.add("title", &v, at, Medium),
                "dc:creator" => out.add("authors", &v, at, Medium),
                "dc:subject" => out.add("subject", &v, at, Low),
                "dc:description" => out.add("description", &v, at, Low),
                "cp:keywords" => out.add("keywords", &v, at, Low),
                "dcterms:created" => out.add_date("created", &v, at, Low),
                "dc:language" => out.add("language", &v, at, Low),
                "dc:identifier" => {
                    if let Some(d) = doi_of(&v) {
                        out.add("doi", &d, at, Medium);
                    }
                }
                _ => {}
            }
        }
    }
    if let Some(app) = z.text("docProps/app.xml")? {
        let root = crate::xml::parse(&app)?;
        if let Some(c) = root.children.iter().find(|c| c.local() == "Company") {
            out.add(
                "company",
                &c.all_text(),
                format!("the {what} file's properties (Company: the organisation the program was set up for, often not the publisher)"),
                Low,
            );
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// OpenDocument and Rich Text

/// An OpenDocument file's `meta.xml`: title, the person who first created it (the author; the
/// file's `dc:creator` is whoever saved it last), subject, description, keywords, creation date
/// and language. Word processors fill these from the program's settings, so they are suggestions
/// of low or medium reliability.
fn odf_meta(out: &mut FileDetails, z: &crate::zip::Zip<'_>) -> Result<(), String> {
    use Confidence::*;
    let Some(meta) = z.text("meta.xml")? else {
        return Ok(());
    };
    let root = crate::xml::parse(&meta)?;
    let Some(m) = root.first("office:meta") else {
        return Ok(());
    };
    let mut keywords = Vec::new();
    for c in &m.children {
        let at = format!("the OpenDocument file's properties (meta.xml, {})", c.name);
        let v = c.all_text();
        match c.name.as_str() {
            "dc:title" => out.add("title", &v, at, Medium),
            "meta:initial-creator" => out.add("authors", &v, at, Medium),
            // dc:creator is whoever saved the file last: not taken as the author.
            "dc:subject" => out.add("subject", &v, at, Low),
            "dc:description" => out.add("description", &v, at, Low),
            "meta:keyword" => keywords.push(squash(&v)),
            "meta:creation-date" => out.add_date("created", &v, at, Low),
            "dc:language" => out.add("language", &v, at, Low),
            _ => {}
        }
    }
    keywords.retain(|k| !k.is_empty());
    if !keywords.is_empty() {
        out.add(
            "keywords",
            &keywords.join("; "),
            "the OpenDocument file's properties (meta.xml, meta:keyword)".to_string(),
            Low,
        );
    }
    Ok(())
}

/// A Rich Text file's information group (`\info`).
fn rtf_info(out: &mut FileDetails, r: &crate::rtf::Rtf) {
    use Confidence::*;
    for (k, v) in &r.info {
        let at = format!("the Rich Text file's information group (\\{k})");
        match k.as_str() {
            "title" => out.add("title", v, at, Medium),
            "author" => out.add("authors", v, at, Medium),
            "subject" => out.add("subject", v, at, Low),
            "keywords" => out.add("keywords", v, at, Low),
            "description" => out.add("description", v, at, Low),
            "created" => out.add_date("created", v, at, Low),
            "company" => out.add(
                "company",
                v,
                format!("{at}: the organisation the program was set up for, often not the publisher"),
                Low,
            ),
            _ => {}
        }
    }
    out.notes.extend(r.notes.iter().cloned());
}

/// A Word 97-2003 document's properties (its SummaryInformation).
fn doc_info(out: &mut FileDetails, d: &crate::worddoc::WordDoc) {
    use Confidence::*;
    for (k, v) in &d.info {
        let at = format!("the Word document's properties ({k})");
        match k.as_str() {
            "title" => out.add("title", v, at, Medium),
            "author" => out.add("authors", v, at, Medium),
            "subject" => out.add("subject", v, at, Low),
            "keywords" => out.add("keywords", v, at, Low),
            "comments" => out.add("description", v, at, Low),
            "created" => out.add_date("created", v, at, Low),
            "company" => out.add(
                "company",
                v,
                format!("{at}: the organisation the program was set up for, often not the publisher"),
                Low,
            ),
            _ => {}
        }
    }
    out.notes.extend(d.notes.iter().cloned());
}

// ---------------------------------------------------------------------------------------------
// EPUB

fn epub(out: &mut FileDetails, z: &crate::zip::Zip<'_>) -> Result<(), String> {
    use Confidence::*;
    let (opf_path, root) = crate::office::epub_package(z)?;
    let Some(meta) = root.children.iter().find(|c| c.local() == "metadata") else {
        return Ok(());
    };
    // EPUB 3 roles: <meta refines="#id" property="role">aut</meta>.
    let role_of = |id: Option<&str>| -> Option<String> {
        let id = id?;
        meta.children
            .iter()
            .find(|m| {
                m.local() == "meta"
                    && m.attr("refines") == Some(&format!("#{id}"))
                    && m.attr("property") == Some("role")
            })
            .map(|m| m.all_text().trim().to_string())
    };
    let mut authors = Vec::new();
    for c in &meta.children {
        let at = format!("the EPUB's package metadata ({}, {opf_path})", c.name);
        let v = c.all_text();
        match c.name.as_str() {
            "dc:title" => out.add("title", &v, at, High),
            "dc:creator" => {
                let role = c
                    .attr_local("role")
                    .map(str::to_string)
                    .or_else(|| role_of(c.attr("id")));
                if role.as_deref().is_none_or(|r| r == "aut") {
                    // `file-as` is the sorting form, "Family, Given": the name as the book files it.
                    let name = c
                        .attr_local("file-as")
                        .map(str::to_string)
                        .unwrap_or_else(|| squash(&v));
                    if !name.is_empty() {
                        authors.push(name);
                    }
                }
            }
            "dc:publisher" => out.add("publisher", &v, at, High),
            "dc:date" => out.add_date("issued", &v, at, High),
            "dc:identifier" => {
                if let Some(i) = isbn_of(&v) {
                    out.add("isbn", &i, at, High);
                } else if let Some(d) = doi_of(&v) {
                    out.add("doi", &d, at, High);
                }
            }
            "dc:language" => out.add("language", &v, at, Low),
            "dc:rights" => out.add("rights", &v, at, Medium),
            _ => {}
        }
    }
    if !authors.is_empty() {
        out.add(
            "authors",
            &authors.join("; "),
            format!("the EPUB's package metadata (dc:creator, {opf_path})"),
            High,
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// HTML

/// Meta tags, the canonical link, the page title, a byline and JSON-LD blocks.
fn html(out: &mut FileDetails, src: &str, whose: &str) -> Result<(), String> {
    use Confidence::*;
    let toks = crate::html::tokens(src)?;
    let mut first_last = (None::<String>, None::<String>);
    let mut authors_hw: Vec<String> = Vec::new();
    let mut title_tag: Option<String> = None;
    let mut byline: Option<String> = None;
    let mut in_byline = 0usize;
    let mut byline_tag = String::new();
    let mut in_title = false;
    for t in &toks {
        match t {
            Token::Open { name, attrs } if name == "meta" => {
                let key = attrs
                    .iter()
                    .find(|(k, _)| k == "name" || k == "property" || k == "itemprop")
                    .map(|(_, v)| v.trim().to_string());
                let content = attrs.iter().find(|(k, _)| k == "content").map(|(_, v)| v.clone());
                if let (Some(key), Some(v)) = (key, content) {
                    let lk = key.to_ascii_lowercase();
                    let at = format!("{whose}'s {key} tag");
                    match lk.as_str() {
                        "citation_title" => out.add("title", &v, at, High),
                        "citation_author" => authors_hw.push(squash(&v)),
                        "citation_publication_date" | "citation_date" | "citation_cover_date" => {
                            out.add_date("issued", &v, at, High)
                        }
                        "citation_online_date" => out.add_date("issued", &v, at, Medium),
                        "citation_journal_title"
                        | "citation_conference_title"
                        | "citation_book_title"
                        | "citation_inbook_title" => out.add("container_title", &v, at, High),
                        "citation_publisher"
                        | "citation_technical_report_institution"
                        | "citation_dissertation_institution" => out.add("publisher", &v, at, High),
                        "citation_volume" => out.add("volume", &v, at, High),
                        "citation_issue" => out.add("issue", &v, at, High),
                        "citation_firstpage" => first_last.0 = Some(squash(&v)),
                        "citation_lastpage" => first_last.1 = Some(squash(&v)),
                        "citation_doi" => out.add("doi", &v, at, High),
                        "citation_isbn" => out.add("isbn", &v, at, High),
                        "citation_issn" | "citation_eissn" => out.add("issn", &v, at, High),
                        "citation_pmid" => out.add("pmid", &v, at, High),
                        "citation_arxiv_id" => out.add("arxiv", &v, at, High),
                        "citation_abstract_html_url"
                        | "citation_fulltext_html_url"
                        | "citation_public_url" => out.add("url", &v, at, Medium),
                        "citation_language" => out.add("language", &v, at, Low),
                        "dc.title" | "dcterms.title" => out.add("title", &v, at, Medium),
                        "dc.creator" | "dcterms.creator" | "dc.creator.personalname" => {
                            out.add("authors", &v, at, Medium)
                        }
                        "dc.date" | "dcterms.issued" | "dc.date.issued" | "dcterms.date" => {
                            out.add_date("issued", &v, at, Medium)
                        }
                        "dc.publisher" | "dcterms.publisher" => out.add("publisher", &v, at, Medium),
                        "dc.identifier" | "dcterms.identifier" => {
                            if let Some(d) = doi_of(&v) {
                                out.add("doi", &d, at, High);
                            } else if let Some(i) = isbn_of(&v) {
                                out.add("isbn", &i, at, High);
                            } else if v.starts_with("http") {
                                out.add("url", &v, at, Medium);
                            }
                        }
                        "dc.rights" | "dcterms.rights" => out.add("rights", &v, at, Medium),
                        "dc.language" | "dcterms.language" => out.add("language", &v, at, Low),
                        "dc.source" | "dcterms.ispartof" => out.add("container_title", &v, at, Medium),
                        "prism.publicationname" => out.add("container_title", &v, at, High),
                        "prism.volume" => out.add("volume", &v, at, High),
                        "prism.number" | "prism.issueidentifier" => out.add("issue", &v, at, High),
                        "prism.startingpage" => first_last.0 = first_last.0.take().or(Some(squash(&v))),
                        "prism.endingpage" => first_last.1 = first_last.1.take().or(Some(squash(&v))),
                        "prism.doi" => out.add("doi", &v, at, High),
                        "prism.publicationdate" | "prism.coverdate" => out.add_date("issued", &v, at, High),
                        "prism.issn" | "prism.eissn" => out.add("issn", &v, at, High),
                        "prism.url" => out.add("url", &v, at, Medium),
                        "og:title" => out.add("title", &v, at, Medium),
                        "og:site_name" => out.add("container_title", &v, at, Medium),
                        "og:url" => out.add("url", &v, at, Medium),
                        "article:published_time" | "datepublished" => out.add_date("issued", &v, at, Medium),
                        "article:author" | "author" | "byl" | "parsely-author" | "sailthru.author" => {
                            if !v.trim_start().starts_with("http") {
                                let v = v.trim().strip_prefix("By ").unwrap_or(v.trim()).to_string();
                                out.add("authors", &v, at, Medium);
                            }
                        }
                        "copyright" => out.add("rights", &v, at, Low),
                        _ => {}
                    }
                }
            }
            Token::Open { name, attrs } if name == "link" => {
                let rel = attrs
                    .iter()
                    .find(|(k, _)| k == "rel")
                    .map(|(_, v)| v.to_ascii_lowercase());
                let href = attrs.iter().find(|(k, _)| k == "href").map(|(_, v)| v.clone());
                if let (Some(rel), Some(h)) = (rel, href) {
                    if rel.split_whitespace().any(|r| r == "canonical") {
                        out.add("url", &h, format!("{whose}'s canonical link"), Medium);
                    }
                }
            }
            Token::Open { name, .. } if name == "title" => in_title = true,
            Token::Close { name } if name == "title" => in_title = false,
            Token::Text(s) if in_title && title_tag.is_none() => title_tag = Some(squash(s)),
            Token::Open { name, attrs } => {
                let is_byline = attrs.iter().any(|(k, v)| {
                    (k == "class"
                        && v.to_ascii_lowercase()
                            .split_whitespace()
                            .any(|c| c.contains("byline")))
                        || (k == "rel" && v.eq_ignore_ascii_case("author"))
                        || (k == "itemprop" && v.eq_ignore_ascii_case("author"))
                });
                if in_byline > 0 && name == &byline_tag {
                    in_byline += 1;
                } else if is_byline && byline.is_none() && in_byline == 0 {
                    in_byline = 1;
                    byline_tag = name.clone();
                    byline = Some(String::new());
                }
            }
            Token::Close { name } if in_byline > 0 && name == &byline_tag => {
                in_byline -= 1;
            }
            Token::Text(s) if in_byline > 0 => {
                if let Some(b) = byline.as_mut() {
                    if b.len() < 300 {
                        b.push_str(s);
                        b.push(' ');
                    }
                }
            }
            Token::JsonLd(j) => jsonld(out, j, whose),
            _ => {}
        }
    }
    if !authors_hw.is_empty() {
        out.add(
            "authors",
            &authors_hw.join("; "),
            format!("{whose}'s citation_author tags"),
            High,
        );
    }
    if let (Some(f), l) = first_last {
        let pages = match l {
            Some(l) if l != f => format!("{f}-{l}"),
            _ => f,
        };
        out.add(
            "pages",
            &pages,
            format!("{whose}'s first and last page tags"),
            High,
        );
    }
    if let Some(t) = title_tag {
        out.add(
            "title",
            &t,
            format!("{whose}'s <title> (it often adds the site's name)"),
            Low,
        );
    }
    if let Some(b) = byline {
        let b = squash(&b);
        let b = b
            .strip_prefix("By ")
            .or_else(|| b.strip_prefix("by "))
            .unwrap_or(&b)
            .to_string();
        if !b.is_empty() && b.split_whitespace().count() <= 12 {
            out.add("authors", &b, format!("{whose}'s byline"), Low);
        }
    }
    Ok(())
}

/// schema.org JSON-LD: articles, books, chapters, reports and web pages.
fn jsonld(out: &mut FileDetails, src: &str, whose: &str) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(src) else {
        out.notes.push(format!(
            "A schema.org block in {whose} could not be read as JSON."
        ));
        return;
    };
    let mut items = Vec::new();
    collect_ld(&v, &mut items, 0);
    for item in items.into_iter().take(4) {
        ld_item(out, item, whose);
    }
}

const LD_TYPES: &[&str] = &[
    "ScholarlyArticle",
    "MedicalScholarlyArticle",
    "Article",
    "NewsArticle",
    "BlogPosting",
    "TechArticle",
    "Report",
    "Book",
    "Chapter",
    "WebPage",
    "Thesis",
    "Dataset",
    "CreativeWork",
    "AnalysisNewsArticle",
    "ReportageNewsArticle",
    "Periodical",
];

fn ld_types(v: &serde_json::Value) -> Vec<String> {
    match &v["@type"] {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    }
}

fn collect_ld<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>, depth: usize) {
    if depth > 6 || out.len() > 16 {
        return;
    }
    match v {
        serde_json::Value::Array(a) => a.iter().take(64).for_each(|x| collect_ld(x, out, depth + 1)),
        serde_json::Value::Object(o) => {
            if ld_types(v).iter().any(|t| LD_TYPES.contains(&t.as_str())) {
                out.push(v);
            }
            if let Some(g) = o.get("@graph") {
                collect_ld(g, out, depth + 1);
            }
            if let Some(m) = o.get("mainEntity") {
                collect_ld(m, out, depth + 1);
            }
        }
        _ => {}
    }
}

fn ld_str(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Array(a) => a.first().and_then(ld_str),
        serde_json::Value::Object(o) => o.get("name").or_else(|| o.get("@value")).and_then(ld_str),
        _ => None,
    }
}

fn ld_people(v: &serde_json::Value) -> Vec<String> {
    let one = |p: &serde_json::Value| -> Option<String> {
        match p {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Object(o) => match (
                o.get("familyName").and_then(ld_str),
                o.get("givenName").and_then(ld_str),
            ) {
                (Some(f), Some(g)) => Some(format!("{f}, {g}")),
                (Some(f), None) => Some(f),
                _ => o.get("name").and_then(ld_str),
            },
            _ => None,
        }
    };
    match v {
        serde_json::Value::Array(a) => a.iter().take(100).filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    }
}

fn ld_item(out: &mut FileDetails, v: &serde_json::Value, whose: &str) {
    use Confidence::*;
    let types = ld_types(v);
    let ty = types.first().cloned().unwrap_or_default();
    let scholarly = types.iter().any(|t| {
        matches!(
            t.as_str(),
            "ScholarlyArticle" | "MedicalScholarlyArticle" | "Book" | "Chapter" | "Report" | "Thesis"
        )
    });
    let conf = if scholarly { High } else { Medium };
    let at = |p: &str| format!("{whose}'s schema.org data ({ty} {p})");
    if let Some(t) = v.get("headline").or_else(|| v.get("name")).and_then(ld_str) {
        out.add("title", &t, at("headline"), conf);
    }
    let people = v
        .get("author")
        .or_else(|| v.get("creator"))
        .map(ld_people)
        .unwrap_or_default();
    let people: Vec<String> = people.into_iter().filter(|p| !p.starts_with("http")).collect();
    if !people.is_empty() {
        out.add("authors", &people.join("; "), at("author"), conf);
    }
    if let Some(d) = v
        .get("datePublished")
        .or_else(|| v.get("dateCreated"))
        .and_then(ld_str)
    {
        out.add_date("issued", &d, at("datePublished"), conf);
    }
    if let Some(p) = v.get("publisher").and_then(ld_str) {
        // A news article's or page's publisher is the site or paper it appeared in.
        let news = types
            .iter()
            .any(|t| t.contains("News") || t == "WebPage" || t == "BlogPosting");
        out.add(
            if news { "container_title" } else { "publisher" },
            &p,
            at("publisher"),
            Medium,
        );
    }
    // isPartOf: Periodical / PublicationVolume / PublicationIssue, nested.
    let mut part = v.get("isPartOf");
    let mut depth = 0;
    while let Some(p) = part {
        if depth > 4 {
            break;
        }
        depth += 1;
        let pt = ld_types(p);
        if let Some(n) = p.get("issueNumber").and_then(ld_str) {
            out.add("issue", &n, at("isPartOf issueNumber"), conf);
        }
        if let Some(n) = p.get("volumeNumber").and_then(ld_str) {
            out.add("volume", &n, at("isPartOf volumeNumber"), conf);
        }
        if pt
            .iter()
            .any(|t| t == "Periodical" || t == "Book" || t == "WebSite")
            || p.is_string()
        {
            if let Some(n) = ld_str(p) {
                out.add("container_title", &n, at("isPartOf name"), conf);
            }
        }
        part = p.get("isPartOf");
    }
    match (
        v.get("pageStart").and_then(ld_str),
        v.get("pageEnd").and_then(ld_str),
    ) {
        (Some(s), Some(e)) => out.add("pages", &format!("{s}-{e}"), at("pageStart/pageEnd"), conf),
        (Some(s), None) => out.add("pages", &s, at("pageStart"), conf),
        _ => {
            if let Some(p) = v.get("pagination").and_then(ld_str) {
                out.add("pages", &p.replace(['–', '—'], "-"), at("pagination"), conf);
            }
        }
    }
    for key in ["identifier", "sameAs", "doi"] {
        let vals: Vec<String> = match v.get(key) {
            Some(serde_json::Value::Array(a)) => a.iter().take(16).filter_map(ld_str).collect(),
            Some(x) => ld_str(x).into_iter().collect(),
            None => Vec::new(),
        };
        for s in vals {
            if let Some(d) = doi_of(&s) {
                out.add("doi", &d, at(key), High);
            }
        }
    }
    if let Some(i) = v.get("isbn").and_then(ld_str) {
        out.add("isbn", &i, at("isbn"), High);
    }
    if let Some(u) = v.get("url").and_then(ld_str) {
        out.add("url", &u, at("url"), Medium);
    }
}

// ---------------------------------------------------------------------------------------------
// Front matter (Markdown, text)

/// YAML-style front matter between `---` lines at the very start, read as `key: value` lines
/// and `- item` lists (no other YAML is interpreted); or a Pandoc title block (`% Title`,
/// `% Authors`, `% Date`).
fn front_matter(out: &mut FileDetails, src: &str) {
    use Confidence::*;
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let mut lines = src.lines();
    let first = lines.next().unwrap_or("");
    if first.starts_with("% ") {
        let block: Vec<&str> = src.lines().take(3).take_while(|l| l.starts_with('%')).collect();
        let at = |n: &str| format!("the Pandoc title block ({n} line)");
        if let Some(t) = block.first() {
            out.add("title", t.trim_start_matches('%'), at("title"), Medium);
        }
        if let Some(a) = block.get(1) {
            out.add("authors", a.trim_start_matches('%'), at("author"), Medium);
        }
        if let Some(d) = block.get(2) {
            out.add_date("issued", d.trim_start_matches('%'), at("date"), Medium);
        }
        return;
    }
    if first.trim_end() != "---" {
        return;
    }
    let mut pairs: Vec<(String, Vec<String>, usize)> = Vec::new();
    for (n, line) in lines.enumerate().take(300) {
        let line_no = n + 2;
        if line.trim_end() == "---" || line.trim_end() == "..." {
            break;
        }
        let unq = |s: &str| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string();
        if let Some(item) = line.trim_start().strip_prefix("- ") {
            if let Some(last) = pairs.last_mut() {
                if line.starts_with([' ', '-']) {
                    last.1.push(unq(item));
                }
            }
            continue;
        }
        if line.starts_with(' ') {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let v = v.trim();
            let values = if let Some(inner) = v.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
                inner.split(',').map(unq).filter(|x| !x.is_empty()).collect()
            } else if v.is_empty() {
                Vec::new()
            } else {
                vec![unq(v)]
            };
            pairs.push((k.trim().to_ascii_lowercase(), values, line_no));
        }
    }
    for (k, values, line_no) in pairs {
        if values.is_empty() {
            continue;
        }
        let at = format!("the front matter ({k}, line {line_no})");
        let first = values[0].as_str();
        match k.as_str() {
            "title" => out.add("title", first, at, Medium),
            "author" | "authors" | "creator" | "creators" => {
                out.add("authors", &values.join("; "), at, Medium)
            }
            "date" | "issued" | "published" | "year" => out.add_date("issued", first, at, Medium),
            "doi" => out.add("doi", first, at, High),
            "isbn" => out.add("isbn", first, at, High),
            "url" | "link" | "source_url" | "canonical_url" => out.add("url", first, at, Medium),
            "journal" | "container-title" | "container_title" | "publication" | "booktitle" | "site"
            | "website" => out.add("container_title", first, at, Medium),
            "publisher" => out.add("publisher", first, at, Medium),
            "volume" => out.add("volume", first, at, Medium),
            "issue" | "number" => out.add("issue", first, at, Medium),
            "pages" | "page" => out.add("pages", first, at, Medium),
            "accessed" | "retrieved" => out.add_date("retrieved", first, at, Medium),
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------------------------
// JSON

fn json(out: &mut FileDetails, src: &str) -> Result<(), String> {
    use Confidence::*;
    let v: serde_json::Value =
        serde_json::from_str(src).map_err(|_| "This file is not valid JSON.".to_string())?;
    // CSL-JSON: an array of items (or one item) with a type and a title or author.
    let looks_csl = |o: &serde_json::Value| {
        o.get("type").and_then(|t| t.as_str()).is_some()
            && (o.get("title").is_some() || o.get("author").is_some())
    };
    match &v {
        serde_json::Value::Array(a) if !a.is_empty() && a.iter().take(5).all(looks_csl) => {
            for (i, item) in a.iter().enumerate().take(MAX_REFERENCES) {
                if let Some(e) = csl_entry(item, i + 1) {
                    out.references.push(e);
                }
            }
            return Ok(());
        }
        o if looks_csl(o) && o.get("@context").is_none() => {
            if let Some(e) = csl_entry(o, 1) {
                out.references.push(e);
            }
            return Ok(());
        }
        _ => {}
    }
    if v.get("@context").is_some() || v.get("@graph").is_some() {
        jsonld(out, src, "the JSON");
        return Ok(());
    }
    let Some(o) = v.as_object() else { return Ok(()) };
    let at = |k: &str| format!("the JSON's \"{k}\" key");
    for (k, val) in o.iter().take(500) {
        let lk = k.to_ascii_lowercase();
        let s = match val {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Array(a) if matches!(lk.as_str(), "author" | "authors" | "creators") => {
                let names = ld_people(&serde_json::Value::Array(a.clone()));
                if !names.is_empty() {
                    out.add("authors", &names.join("; "), at(k), Medium);
                }
                continue;
            }
            _ => continue,
        };
        match lk.as_str() {
            "title" => out.add("title", &s, at(k), Medium),
            "author" | "authors" | "creator" => out.add("authors", &s, at(k), Medium),
            "date" | "issued" | "published" | "year" | "publication_date" => {
                out.add_date("issued", &s, at(k), Medium)
            }
            "doi" => out.add("doi", &s, at(k), High),
            "isbn" => out.add("isbn", &s, at(k), High),
            "url" => out.add("url", &s, at(k), Medium),
            "journal" | "container-title" | "container_title" | "publication" => {
                out.add("container_title", &s, at(k), Medium)
            }
            "publisher" => out.add("publisher", &s, at(k), Medium),
            "volume" => out.add("volume", &s, at(k), Medium),
            "issue" | "number" => out.add("issue", &s, at(k), Medium),
            "pages" | "page" => out.add("pages", &s, at(k), Medium),
            _ => {}
        }
    }
    Ok(())
}

fn csl_kind(t: &str) -> SourceKind {
    match t {
        "article-journal" | "article" | "paper-conference" | "article-magazine" | "article-newspaper" => {
            SourceKind::JournalArticle
        }
        "book" | "thesis" => SourceKind::Book,
        "chapter" => SourceKind::BookChapter,
        "entry-dictionary" => SourceKind::DictionaryEntry,
        "entry-encyclopedia" => SourceKind::EncyclopediaEntry,
        "report" => SourceKind::Report,
        "webpage" | "post-weblog" | "post" => SourceKind::WebPage,
        "graphic" | "figure" | "map" => SourceKind::Image,
        "personal_communication" | "interview" => SourceKind::Personal,
        _ => SourceKind::Other,
    }
}

fn csl_date(v: &serde_json::Value) -> Option<String> {
    if let Some(parts) = v
        .get("date-parts")
        .and_then(|p| p.get(0))
        .and_then(|p| p.as_array())
    {
        let n = |i: usize| {
            parts
                .get(i)
                .and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok()))
                .map(|x| x as u32)
        };
        return ymd(n(0)?, n(1), n(1).and(n(2)));
    }
    v.get("raw")
        .or_else(|| v.get("literal"))
        .and_then(|r| r.as_str())
        .and_then(iso_date)
}

fn csl_entry(o: &serde_json::Value, n: usize) -> Option<RefEntry> {
    let t = o.get("type")?.as_str().unwrap_or("");
    let s = |k: &str| {
        o.get(k)
            .and_then(ld_str)
            .map(|x| squash(&x))
            .filter(|x| !x.is_empty())
    };
    let mut f = SourceFields {
        title: s("title"),
        container_title: s("container-title"),
        publisher: s("publisher"),
        volume: s("volume"),
        issue: s("issue"),
        pages: s("page").map(|p| p.replace(['–', '—'], "-")),
        doi: s("DOI").and_then(|d| doi_of(&d)),
        isbn: s("ISBN").and_then(|i| isbn_of(&i)),
        url: s("URL"),
        issued: o.get("issued").and_then(csl_date),
        retrieved: o.get("accessed").and_then(csl_date).filter(|d| d.len() == 10),
        edition: s("edition"),
        ..Default::default()
    };
    if let Some(a) = o.get("author").and_then(|a| a.as_array()) {
        for p in a.iter().take(100) {
            let family = p
                .get("family")
                .and_then(ld_str)
                .or_else(|| p.get("literal").and_then(ld_str));
            if let Some(family) = family {
                f.authors.push(Author {
                    family: squash(&family),
                    given: p
                        .get("given")
                        .and_then(ld_str)
                        .map(|g| squash(&g))
                        .filter(|g| !g.is_empty()),
                });
            }
        }
    }
    let mut skipped = Vec::new();
    if o.get("DOI").is_some() && f.doi.is_none() {
        skipped.push("DOI (not in DOI form)".into());
    }
    if o.get("ISBN").is_some() && f.isbn.is_none() {
        skipped.push("ISBN (check digit does not match)".into());
    }
    if o.get("issued").is_some() && f.issued.is_none() {
        skipped.push("date (not readable)".into());
    }
    let id = o.get("id").and_then(ld_str).unwrap_or_default();
    Some(RefEntry {
        kind: csl_kind(t),
        fields: f,
        label: if id.is_empty() {
            t.to_string()
        } else {
            format!("{t} {id}")
        },
        found_in: format!("item {n} of the CSL-JSON"),
        skipped,
    })
}

// ---------------------------------------------------------------------------------------------
// BibTeX

/// LaTeX markup in a BibTeX value made plain: braces dropped, common accents and escapes read.
pub fn delatex(s: &str) -> String {
    let accents: &[(&str, &str, &str)] = &[
        ("'", "aeiouAEIOUyYcCnN", "áéíóúÁÉÍÓÚýÝćĆńŃ"),
        ("`", "aeiouAEIOU", "àèìòùÀÈÌÒÙ"),
        ("\"", "aeiouAEIOUy", "äëïöüÄËÏÖÜÿ"),
        ("^", "aeiouAEIOU", "âêîôûÂÊÎÔÛ"),
        ("~", "anoANO", "ãñõÃÑÕ"),
        ("c", "cC", "çÇ"),
    ];
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            // \'e, \'{e}, \c{c}
            if let Some((_, from, to)) = accents.iter().find(|(a, _, _)| a.starts_with(n)) {
                let mut j = i + 2;
                if j < chars.len() && (chars[j] == '{' || (n == 'c' && chars[j] == ' ')) {
                    j += 1;
                }
                if let Some(&base) = chars.get(j) {
                    if let Some(pos) = from.chars().position(|x| x == base) {
                        out.push(to.chars().nth(pos).unwrap_or(base));
                        j += 1;
                        if chars.get(j) == Some(&'}') {
                            j += 1;
                        }
                        i = j;
                        continue;
                    }
                }
            }
            if matches!(n, '&' | '%' | '$' | '#' | '_' | '{' | '}') {
                out.push(n);
                i += 2;
                continue;
            }
            // A command name: dropped, its argument kept (\textit{x} → x).
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            let name: String = chars[i + 1..j].iter().collect();
            match name.as_str() {
                "ss" => out.push('ß'),
                "o" => out.push('ø'),
                "O" => out.push('Ø'),
                "aa" => out.push('å'),
                "ae" => out.push('æ'),
                _ => {}
            }
            i = if j == i + 1 { i + 2 } else { j };
            continue;
        }
        match c {
            '{' | '}' => {}
            '~' => out.push(' '),
            _ => out.push(c),
        }
        i += 1;
    }
    squash(&out.replace("---", "—").replace("--", "–"))
}

/// Names as BibTeX writes them: separated by the word "and"; "Family, Given", "Given Family" or
/// "{Organisation Name}" (kept whole).
fn bib_people(raw: &str) -> Vec<Author> {
    let mut people = Vec::new();
    let mut depth = 0i32;
    let mut cur = String::new();
    let words: Vec<&str> = raw.split_whitespace().collect();
    for w in words {
        let opens = w.matches('{').count() as i32;
        let closes = w.matches('}').count() as i32;
        if depth == 0 && w.eq_ignore_ascii_case("and") {
            people.push(std::mem::take(&mut cur));
            continue;
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
        depth += opens - closes;
    }
    people.push(cur);
    people
        .into_iter()
        .take(100)
        .filter_map(|p| {
            let p = p.trim();
            if p.is_empty() || p.eq_ignore_ascii_case("others") {
                return None;
            }
            if p.starts_with('{') && p.ends_with('}') && p.matches('{').count() == 1 {
                return Some(Author {
                    family: delatex(p),
                    given: None,
                });
            }
            if let Some((f, g)) = p.split_once(',') {
                let g = delatex(g);
                return Some(Author {
                    family: delatex(f),
                    given: (!g.is_empty()).then_some(g),
                });
            }
            let words: Vec<&str> = p.split_whitespace().collect();
            let (f, g) = words.split_last()?;
            let g = delatex(&g.join(" "));
            Some(Author {
                family: delatex(f),
                given: (!g.is_empty()).then_some(g),
            })
        })
        .filter(|a| !a.family.is_empty())
        .collect()
}

fn bib_kind(t: &str, has_url: bool) -> SourceKind {
    match t {
        "article" => SourceKind::JournalArticle,
        "book" | "mvbook" | "phdthesis" | "mastersthesis" | "thesis" | "proceedings" => SourceKind::Book,
        "inbook" | "incollection" | "inproceedings" | "conference" | "bookinbook" => SourceKind::BookChapter,
        "techreport" | "report" => SourceKind::Report,
        "online" | "electronic" | "www" => SourceKind::WebPage,
        "misc" if has_url => SourceKind::WebPage,
        _ => SourceKind::Other,
    }
}

/// Read `{…}`, `"…"`, a number or a macro name, with `#` concatenation; returns value and end.
fn bib_value(c: &[char], mut i: usize) -> (String, usize) {
    let mut out = String::new();
    loop {
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        if i >= c.len() {
            return (out, i);
        }
        match c[i] {
            '{' => {
                let mut depth = 0;
                let start = i;
                while i < c.len() {
                    match c[i] {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    i += 1;
                }
                out.extend(&c[start + 1..i.min(c.len())]);
                i += 1;
            }
            '"' => {
                let start = i + 1;
                i += 1;
                let mut depth = 0;
                while i < c.len() && !(c[i] == '"' && depth == 0) {
                    match c[i] {
                        '{' => depth += 1,
                        '}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                out.extend(&c[start..i.min(c.len())]);
                i += 1;
            }
            _ => {
                let start = i;
                while i < c.len() && !matches!(c[i], ',' | '}' | ')' | '#') && !c[i].is_whitespace() {
                    i += 1;
                }
                let word: String = c[start..i].iter().collect();
                out.push_str(&word);
            }
        }
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        if i < c.len() && c[i] == '#' {
            i += 1;
            continue;
        }
        return (out, i);
    }
}

fn bib_month(m: &str) -> Option<u32> {
    m.trim()
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=12).contains(n))
        .or_else(|| month_of(m.trim()))
}

/// Every `@type{key, field = value, …}` entry; `@string`, `@comment` and `@preamble` are skipped.
fn bibtex(out: &mut FileDetails, src: &str) {
    let c: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut n = 0usize;
    let line_at = |pos: usize| c[..pos].iter().filter(|&&x| x == '\n').count() + 1;
    while i < c.len() && out.references.len() < MAX_REFERENCES {
        if c[i] != '@' {
            i += 1;
            continue;
        }
        let at = i;
        let mut j = i + 1;
        while j < c.len() && c[j].is_ascii_alphabetic() {
            j += 1;
        }
        let ty: String = c[i + 1..j].iter().collect::<String>().to_ascii_lowercase();
        while j < c.len() && c[j].is_whitespace() {
            j += 1;
        }
        if j >= c.len() || !matches!(c[j], '{' | '(') {
            i = j;
            continue;
        }
        if matches!(ty.as_str(), "string" | "comment" | "preamble") || ty.is_empty() {
            // Skip the balanced block.
            let mut depth = 0;
            while j < c.len() {
                match c[j] {
                    '{' | '(' => depth += 1,
                    '}' | ')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        j += 1;
        let ks = j;
        while j < c.len() && c[j] != ',' && c[j] != '}' {
            j += 1;
        }
        let key: String = c[ks..j].iter().collect::<String>().trim().to_string();
        let mut fields: Vec<(String, String)> = Vec::new();
        while j < c.len() && c[j] == ',' {
            j += 1;
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            let ns = j;
            while j < c.len() && (c[j].is_alphanumeric() || matches!(c[j], '-' | '_' | ':')) {
                j += 1;
            }
            let name: String = c[ns..j].iter().collect::<String>().to_ascii_lowercase();
            while j < c.len() && c[j].is_whitespace() {
                j += 1;
            }
            if name.is_empty() || j >= c.len() || c[j] != '=' {
                break;
            }
            let (v, e) = bib_value(&c, j + 1);
            j = e;
            if fields.len() < 100 {
                fields.push((name, v));
            }
        }
        while j < c.len() && !matches!(c[j], '}' | ')' | '@') {
            j += 1;
        }
        i = j + 1;
        n += 1;
        let get = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
        let plain = |k: &str| get(k).map(|v| delatex(&v)).filter(|v| !v.is_empty());
        let mut skipped = Vec::new();
        let mut f = SourceFields {
            title: plain("title"),
            container_title: plain("journal")
                .or_else(|| plain("journaltitle"))
                .or_else(|| plain("booktitle"))
                .or_else(|| plain("maintitle")),
            publisher: plain("publisher")
                .or_else(|| plain("institution"))
                .or_else(|| plain("organization"))
                .or_else(|| plain("school")),
            volume: plain("volume"),
            issue: plain("number").or_else(|| plain("issue")),
            pages: plain("pages").map(|p| p.replace(['–', '—'], "-")),
            url: plain("url"),
            edition: plain("edition"),
            ..Default::default()
        };
        if let Some(d) = get("doi") {
            f.doi = doi_of(&delatex(&d));
            if f.doi.is_none() {
                skipped.push("doi (not in DOI form)".into());
            }
        }
        if let Some(d) = get("isbn") {
            f.isbn = isbn_of(&delatex(&d));
            if f.isbn.is_none() {
                skipped.push("isbn (check digit does not match)".into());
            }
        }
        f.issued = match (plain("date"), plain("year")) {
            (Some(d), _) => iso_date(&d),
            (None, Some(y)) => {
                let y: u32 = y.trim().parse().unwrap_or(0);
                ymd(y, plain("month").as_deref().and_then(bib_month), None)
            }
            _ => None,
        };
        if (get("date").is_some() || get("year").is_some()) && f.issued.is_none() {
            skipped.push("date (not readable)".into());
        }
        f.retrieved = plain("urldate")
            .and_then(|d| iso_date(&d))
            .filter(|d| d.len() == 10);
        if let Some(a) = get("author") {
            f.authors = bib_people(&a);
        }
        out.references.push(RefEntry {
            kind: bib_kind(&ty, f.url.is_some()),
            fields: f,
            label: format!("@{ty}{{{key}"),
            found_in: format!("entry {n}, line {}", line_at(at)),
            skipped,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// RIS

fn ris_kind(t: &str) -> SourceKind {
    match t {
        "JOUR" | "JFULL" | "MGZN" | "NEWS" | "EJOUR" | "CPAPER" => SourceKind::JournalArticle,
        "BOOK" | "EBOOK" | "THES" | "EDBOOK" => SourceKind::Book,
        "CHAP" | "ECHAP" => SourceKind::BookChapter,
        "DICT" => SourceKind::DictionaryEntry,
        "ENCYC" => SourceKind::EncyclopediaEntry,
        "RPRT" | "GOVDOC" => SourceKind::Report,
        "ELEC" | "WEB" | "BLOG" => SourceKind::WebPage,
        "ART" | "FIGURE" | "MAP" => SourceKind::Image,
        "PCOMM" => SourceKind::Personal,
        _ => SourceKind::Other,
    }
}

/// A record being read: its type, first line and tags.
type RisRecord = (String, usize, Vec<(String, String)>);

/// `TY  - JOUR` … `ER  -` records; one tag per line (continuation lines appended).
fn ris(out: &mut FileDetails, src: &str) {
    let mut cur: Option<RisRecord> = None;
    let mut n = 0usize;
    let finish = |out: &mut FileDetails, ty: String, line: usize, tags: Vec<(String, String)>, n: usize| {
        let all = |k: &str| {
            tags.iter()
                .filter(|(t, _)| t == k)
                .map(|(_, v)| v.clone())
                .collect::<Vec<_>>()
        };
        let one = |ks: &[&str]| {
            ks.iter()
                .find_map(|k| all(k).into_iter().next())
                .map(|v| squash(&v))
                .filter(|v| !v.is_empty())
        };
        let mut skipped = Vec::new();
        let sp = one(&["SP"]);
        let ep = one(&["EP"]);
        let pages = match (sp, ep) {
            (Some(s), Some(e)) if s != e && !s.contains('-') => Some(format!("{s}-{e}")),
            (Some(s), _) => Some(s.replace(['–', '—'], "-")),
            _ => None,
        };
        let date_raw = one(&["DA", "PY", "Y1"]);
        // RIS dates: YYYY/MM/DD/other or YYYY.
        let issued = date_raw.as_deref().and_then(|d| {
            let p: Vec<&str> = d.split('/').collect();
            let y = p.first()?.trim().parse().ok()?;
            let m = p.get(1).and_then(|x| x.trim().parse().ok());
            let dd = p.get(2).and_then(|x| x.trim().parse().ok());
            ymd(y, m, m.and(dd))
        });
        if date_raw.is_some() && issued.is_none() {
            skipped.push("date (not readable)".into());
        }
        let sn = one(&["SN"]);
        let doi_raw = one(&["DO"]);
        let doi = doi_raw.as_deref().and_then(doi_of);
        if doi_raw.is_some() && doi.is_none() {
            skipped.push("DO (not in DOI form)".into());
        }
        let mut authors = Vec::new();
        for k in ["AU", "A1"] {
            for a in all(k).into_iter().take(100) {
                let a = squash(&a);
                if let Some((f, g)) = a.split_once(',') {
                    let g = g.trim().to_string();
                    authors.push(Author {
                        family: f.trim().to_string(),
                        given: (!g.is_empty()).then_some(g),
                    });
                } else if !a.is_empty() {
                    authors.push(Author {
                        family: a,
                        given: None,
                    });
                }
            }
        }
        let fields = SourceFields {
            title: one(&["TI", "T1", "CT"]),
            authors,
            issued,
            container_title: one(&["T2", "JO", "JF", "JA", "BT"]),
            publisher: one(&["PB"]),
            volume: one(&["VL"]),
            issue: one(&["IS"]),
            pages,
            doi,
            isbn: sn.as_deref().and_then(isbn_of),
            url: one(&["UR"]),
            retrieved: one(&["Y2"])
                .and_then(|d| iso_date(&d.replace('/', "-")))
                .filter(|d| d.len() == 10),
            edition: one(&["ET"]),
            handle: None,
        };
        out.references.push(RefEntry {
            kind: ris_kind(&ty),
            fields,
            label: format!("TY  - {ty}"),
            found_in: format!("record {n}, line {line}"),
            skipped,
        });
    };
    for (ln, line) in src.lines().enumerate() {
        if out.references.len() >= MAX_REFERENCES {
            break;
        }
        let line = line.trim_end();
        let tag = line.get(..2).unwrap_or("");
        let is_tag = line.len() >= 5
            && tag.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            && line[2..].starts_with("  -");
        if is_tag {
            let value = line[5..].trim().to_string();
            match tag {
                "TY" => {
                    if let Some((ty, l, tags)) = cur.take() {
                        n += 1;
                        finish(out, ty, l, tags, n);
                    }
                    cur = Some((value, ln + 1, Vec::new()));
                }
                "ER" => {
                    if let Some((ty, l, tags)) = cur.take() {
                        n += 1;
                        finish(out, ty, l, tags, n);
                    }
                }
                _ => {
                    if let Some((_, _, tags)) = cur.as_mut() {
                        if tags.len() < 500 {
                            tags.push((tag.to_string(), value));
                        }
                    }
                }
            }
        } else if let Some((_, _, tags)) = cur.as_mut() {
            if let Some(last) = tags.last_mut() {
                if !line.trim().is_empty() && last.1.len() < 4000 {
                    last.1.push(' ');
                    last.1.push_str(line.trim());
                }
            }
        }
    }
    if let Some((ty, l, tags)) = cur.take() {
        n += 1;
        finish(out, ty, l, tags, n);
    }
}

// ---------------------------------------------------------------------------------------------
// Pictures: EXIF, XMP, IPTC, PNG text

/// Most metadata segments or chunks walked in one picture.
const MAX_CHUNKS: usize = 4_000;
const MAX_TEXT_CHUNK: usize = 1024 * 1024;

fn image(out: &mut FileDetails, media_type: &str, b: &[u8]) {
    match media_type {
        "image/jpeg" => jpeg_meta(out, b),
        "image/png" => png_meta(out, b),
        _ => webp_meta(out, b),
    }
}

fn jpeg_meta(out: &mut FileDetails, b: &[u8]) {
    let mut i = 2;
    let mut seen = 0;
    while i + 4 <= b.len() && seen < MAX_CHUNKS {
        seen += 1;
        if b[i] != 0xFF {
            return;
        }
        let marker = b[i + 1];
        if marker == 0xD9 || marker == 0xDA {
            return;
        }
        if (0xD0..=0xD7).contains(&marker) || marker == 0x01 {
            i += 2;
            continue;
        }
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if len < 2 || i + 2 + len > b.len() {
            return;
        }
        let seg = &b[i + 4..i + 2 + len];
        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") {
            tiff(out, &seg[6..], "the picture's EXIF");
        } else if marker == 0xE1 && seg.starts_with(b"http://ns.adobe.com/xap/1.0/\0") {
            let x = String::from_utf8_lossy(&seg[29..]);
            if let Ok(root) = crate::xml::parse(&x) {
                xmp(out, &root, "the picture's XMP metadata");
            }
        } else if marker == 0xED && seg.starts_with(b"Photoshop 3.0\0") {
            photoshop_iptc(out, &seg[14..]);
        }
        i += 2 + len;
    }
}

fn png_meta(out: &mut FileDetails, b: &[u8]) {
    let mut i = 8;
    let mut seen = 0;
    while i + 12 <= b.len() && seen < MAX_CHUNKS {
        seen += 1;
        let len = u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let ty = &b[i + 4..i + 8];
        let Some(data) = b.get(i + 8..(i + 8).saturating_add(len)) else {
            return;
        };
        match ty {
            b"eXIf" => tiff(out, data, "the picture's EXIF"),
            b"tEXt" if len <= MAX_TEXT_CHUNK => {
                if let Some(z) = data.iter().position(|&c| c == 0) {
                    let k = String::from_utf8_lossy(&data[..z]).into_owned();
                    let v: String = data[z + 1..].iter().map(|&c| c as char).collect(); // Latin-1
                    png_text(out, &k, &v);
                }
            }
            b"iTXt" if len <= MAX_TEXT_CHUNK => {
                // keyword \0 compressed-flag method lang \0 translated \0 text
                if let Some(z) = data.iter().position(|&c| c == 0) {
                    let k = String::from_utf8_lossy(&data[..z]).into_owned();
                    let rest = &data[z + 1..];
                    if rest.len() >= 2 {
                        let compressed = rest[0] == 1;
                        let mut r = &rest[2..];
                        for _ in 0..2 {
                            match r.iter().position(|&c| c == 0) {
                                Some(p) => r = &r[p + 1..],
                                None => r = &[],
                            }
                        }
                        let text = if compressed {
                            miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(r, MAX_XMP).ok()
                        } else {
                            Some(r.to_vec())
                        };
                        if let Some(t) = text {
                            let t = String::from_utf8_lossy(&t).into_owned();
                            if k == "XML:com.adobe.xmp" {
                                if let Ok(root) = crate::xml::parse(&t) {
                                    xmp(out, &root, "the picture's XMP metadata");
                                }
                            } else {
                                png_text(out, &k, &t);
                            }
                        }
                    }
                }
            }
            b"IEND" => return,
            _ => {}
        }
        i += 12 + len;
    }
}

fn png_text(out: &mut FileDetails, k: &str, v: &str) {
    use Confidence::*;
    let at = format!("the picture's text chunk ({k})");
    match k {
        "Title" => out.add("title", v, at, Medium),
        "Author" => out.add("authors", v, at, Medium),
        "Copyright" => out.add("rights", v, at, Medium),
        "Description" => out.add("description", v, at, Low),
        "Creation Time" => out.add_date("created", v, at, Medium),
        "Source" => out.add("credit", v, at, Low),
        _ => {}
    }
}

fn webp_meta(out: &mut FileDetails, b: &[u8]) {
    let mut i = 12;
    let mut seen = 0;
    while i + 8 <= b.len() && seen < MAX_CHUNKS {
        seen += 1;
        let ty = &b[i..i + 4];
        let len = u32::from_le_bytes([b[i + 4], b[i + 5], b[i + 6], b[i + 7]]) as usize;
        let Some(data) = b.get(i + 8..(i + 8).saturating_add(len)) else {
            return;
        };
        match ty {
            b"EXIF" => tiff(
                out,
                data.strip_prefix(b"Exif\0\0").unwrap_or(data),
                "the picture's EXIF",
            ),
            b"XMP " => {
                if let Ok(root) = crate::xml::parse(&String::from_utf8_lossy(data)) {
                    xmp(out, &root, "the picture's XMP metadata");
                }
            }
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
}

/// EXIF (a TIFF structure): IFD0 and the EXIF IFD, a few tags only.
fn tiff(out: &mut FileDetails, t: &[u8], whose: &str) {
    use Confidence::*;
    if t.len() < 8 {
        return;
    }
    let le = match &t[..2] {
        b"II" => true,
        b"MM" => false,
        _ => return,
    };
    let u16_at = |i: usize| -> Option<u16> {
        let s = t.get(i..i + 2)?;
        Some(if le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    };
    let u32_at = |i: usize| -> Option<u32> {
        let s = t.get(i..i + 4)?;
        let a = [s[0], s[1], s[2], s[3]];
        Some(if le {
            u32::from_le_bytes(a)
        } else {
            u32::from_be_bytes(a)
        })
    };
    // (tag, type, count, value-or-offset position)
    let read_ifd = |off: usize| -> Vec<(u16, u16, u32, usize)> {
        let Some(n) = u16_at(off) else { return Vec::new() };
        (0..n.min(512) as usize)
            .filter_map(|k| {
                let e = off + 2 + k * 12;
                Some((u16_at(e)?, u16_at(e + 2)?, u32_at(e + 4)?, e + 8))
            })
            .collect()
    };
    let bytes_of = |ty: u16, count: u32, at: usize| -> Option<&[u8]> {
        let size = match ty {
            1 | 2 | 7 => 1usize,
            3 => 2,
            4 => 4,
            _ => return None,
        };
        let total = size.checked_mul(count as usize)?;
        if total > 64 * 1024 {
            return None;
        }
        let start = if total <= 4 { at } else { u32_at(at)? as usize };
        t.get(start..start.checked_add(total)?)
    };
    let ascii = |ty: u16, count: u32, at: usize| -> Option<String> {
        let b = bytes_of(ty, count, at)?;
        let b = b.split(|&c| c == 0).next()?;
        Some(String::from_utf8_lossy(b).trim().to_string())
    };
    let utf16 = |ty: u16, count: u32, at: usize| -> Option<String> {
        let b = bytes_of(ty, count, at)?;
        let units: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .collect();
        Some(String::from_utf16_lossy(&units).trim().to_string())
    };
    let Some(ifd0) = u32_at(4) else { return };
    let mut exif_ifd = None;
    for (tag, ty, count, at) in read_ifd(ifd0 as usize) {
        let label = |n: &str| format!("{whose} ({n})");
        match tag {
            0x010E => {
                if let Some(v) = ascii(ty, count, at) {
                    out.add("description", &v, label("ImageDescription"), Low);
                }
            }
            0x013B => {
                if let Some(v) = ascii(ty, count, at) {
                    out.add("authors", &v, label("Artist"), Medium);
                }
            }
            0x8298 => {
                if let Some(v) = ascii(ty, count, at) {
                    out.add("rights", &v, label("Copyright"), Medium);
                }
            }
            0x9C9B => {
                if let Some(v) = utf16(ty, count, at) {
                    out.add("title", &v, label("XPTitle"), Medium);
                }
            }
            0x9C9D => {
                if let Some(v) = utf16(ty, count, at) {
                    out.add("authors", &v, label("XPAuthor"), Medium);
                }
            }
            0x8769 => exif_ifd = u32_at(at),
            _ => {}
        }
    }
    if let Some(off) = exif_ifd.filter(|&o| o != ifd0) {
        for (tag, ty, count, at) in read_ifd(off as usize) {
            if tag == 0x9003 {
                if let Some(v) = ascii(ty, count, at) {
                    out.add_date(
                        "created",
                        &v,
                        format!("{whose} (DateTimeOriginal: when the picture was taken)"),
                        Medium,
                    );
                }
            }
        }
    }
}

/// IPTC-IIM records inside a Photoshop resource block (8BIM 0x0404).
fn photoshop_iptc(out: &mut FileDetails, b: &[u8]) {
    use Confidence::*;
    let mut i = 0;
    let mut seen = 0;
    while i + 12 <= b.len() && seen < MAX_CHUNKS {
        seen += 1;
        if &b[i..i + 4] != b"8BIM" {
            return;
        }
        let id = u16::from_be_bytes([b[i + 4], b[i + 5]]);
        let name_len = b[i + 6] as usize;
        let mut p = i + 7 + name_len;
        if (name_len + 1) % 2 == 1 {
            p += 1;
        }
        let Some(size) = b
            .get(p..p + 4)
            .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]) as usize)
        else {
            return;
        };
        let Some(data) = b.get(p + 4..(p + 4).saturating_add(size)) else {
            return;
        };
        if id == 0x0404 {
            let mut j = 0;
            let mut by_line = Vec::new();
            while j + 5 <= data.len() {
                if data[j] != 0x1C {
                    break;
                }
                let (rec, ds) = (data[j + 1], data[j + 2]);
                let len = u16::from_be_bytes([data[j + 3], data[j + 4]]) as usize;
                let Some(v) = data.get(j + 5..j + 5 + len) else {
                    break;
                };
                let v = String::from_utf8_lossy(v).into_owned();
                let at = |n: &str| format!("the picture's IPTC ({n})");
                if rec == 2 {
                    match ds {
                        5 => out.add("title", &v, at("Object Name"), Medium),
                        80 => by_line.push(squash(&v)),
                        55 => out.add_date("created", &v, at("Date Created"), Medium),
                        116 => out.add("rights", &v, at("Copyright Notice"), Medium),
                        110 => out.add("credit", &v, at("Credit"), Medium),
                        115 => out.add("credit", &v, at("Source"), Low),
                        120 => out.add("description", &v, at("Caption"), Low),
                        _ => {}
                    }
                }
                j += 5 + len;
            }
            if !by_line.is_empty() {
                out.add(
                    "authors",
                    &by_line.join("; "),
                    "the picture's IPTC (By-line)",
                    Medium,
                );
            }
        }
        i = p + 4 + size + (size & 1);
    }
}

// ---------------------------------------------------------------------------------------------
// Clues in the text of the first page

/// Most characters of a first page read for clues.
const MAX_CLUE_TEXT: usize = 20_000;

/// Clues in the stored text of a file's first page (or its opening): DOI, arXiv id, PMID,
/// PMCID, ISSN and ISBN (form or check digit checked), labelled journal, volume, issue and page
/// lines, and labelled received / accepted / published dates. `page` is the page the text is
/// from, if it has pages. Each clue says the page (or line) it was found on. Run in the parent on
/// text already extracted (it reads no file).
pub fn text_clues(text: &str, page: Option<u32>) -> Vec<Detail> {
    let text: String = text.chars().take(MAX_CLUE_TEXT).collect();
    let mut out = FileDetails::default();
    let place = |line: usize| match page {
        Some(p) => format!("page {p} of the file's text"),
        None => format!("line {line} of the file's text"),
    };
    let mut add =
        |out: &mut FileDetails, field: &str, value: &str, raw: Option<String>, line: usize, c: Confidence| {
            out.add_full(field, value, raw, place(line), page, c);
        };
    let mut first_doi = false;
    for (n, line) in text.lines().enumerate() {
        let ln = n + 1;
        let lower = line.to_ascii_lowercase();
        if !first_doi {
            if let Some(d) = find_doi_in(line) {
                add(&mut out, "doi", &d, None, ln, Confidence::Medium);
                first_doi = true;
            }
        }
        if let Some(i) = lower.find("arxiv:") {
            let id: String = line[i + 6..]
                .trim_start()
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != ',' && *c != ']')
                .collect();
            let new_style = id.is_ascii()
                && id.len() >= 9
                && id[..4].chars().all(|c| c.is_ascii_digit())
                && id[4..].starts_with('.')
                && id[5..].chars().take_while(char::is_ascii_digit).count() >= 4;
            let old_style = id.contains('/')
                && id
                    .rsplit('/')
                    .next()
                    .is_some_and(|t| t.len() == 7 && t.chars().all(|c| c.is_ascii_digit()));
            if new_style || old_style {
                add(&mut out, "arxiv", &id, None, ln, Confidence::Medium);
            }
        }
        for (label, field) in [("pmid", "pmid"), ("pmcid", "pmcid")] {
            if let Some(i) = lower
                .find(&format!("{label}:"))
                .or_else(|| lower.find(&format!("{label} ")))
            {
                let rest = line[i + label.len() + 1..].trim_start();
                let v: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
                let ok = match field {
                    "pmid" => (1..=9).contains(&v.len()) && v.chars().all(|c| c.is_ascii_digit()),
                    _ => v.starts_with("PMC") && v.len() > 3 && v[3..].chars().all(|c| c.is_ascii_digit()),
                };
                if ok {
                    add(&mut out, field, &v, None, ln, Confidence::Medium);
                }
            }
        }
        if let Some(i) = line.find("PMC").filter(|_| !lower.contains("pmcid")) {
            let v: String = line[i..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if (8..=12).contains(&v.len())
                && v[3..].chars().all(|c| c.is_ascii_digit())
                && (i == 0 || !line.as_bytes()[i - 1].is_ascii_alphanumeric())
            {
                add(&mut out, "pmcid", &v, None, ln, Confidence::Low);
            }
        }
        if let Some(i) = line.find("ISSN") {
            let rest = &line[i + 4..];
            for cand in rest
                .split(|c: char| !(c.is_ascii_digit() || c == '-' || c == 'X' || c == 'x'))
                .filter(|t| t.len() == 9)
                .take(2)
            {
                if issn_ok(cand) {
                    add(&mut out, "issn", &cand.to_uppercase(), None, ln, Confidence::High);
                }
            }
        }
        if let Some(i) = line.find("ISBN") {
            let rest = &line[i..];
            let cand: String = rest[4..]
                .trim_start_matches(['-', '1', '3', '0', ':', ' '].as_ref())
                .chars()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | 'X' | 'x'))
                .collect();
            // "ISBN-13:" prefixes: try the text after the label as written too.
            let after_label: String = rest[4..]
                .trim_start_matches(['-', ':', ' '])
                .trim_start_matches("13")
                .trim_start_matches("10")
                .trim_start_matches([':', ' '])
                .chars()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | 'X' | 'x'))
                .collect();
            if let Some(n) = isbn_of(after_label.trim()).or_else(|| isbn_of(cand.trim())) {
                add(&mut out, "isbn", &n, None, ln, Confidence::High);
            }
        }
        if line.chars().count() <= 240 {
            journal_line(&mut out, line, ln, &mut add);
            dated_line(&mut out, line, ln, &mut add);
        }
    }
    out.details
}

fn issn_ok(s: &str) -> bool {
    let c: Vec<char> = s.chars().filter(|c| *c != '-').collect();
    if c.len() != 8 || s.as_bytes().get(4) != Some(&b'-') {
        return false;
    }
    let mut sum = 0;
    for (i, ch) in c[..7].iter().enumerate() {
        let Some(d) = ch.to_digit(10) else { return false };
        sum += d * (8 - i as u32);
    }
    let check = (11 - sum % 11) % 11;
    let last = c[7];
    if check == 10 {
        matches!(last, 'X' | 'x')
    } else {
        last.to_digit(10) == Some(check)
    }
}

/// The number (or `12-34` range) right after a label such as "Vol." in a line.
fn after_label(line: &str, labels: &[&str], range: bool) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    for l in labels {
        let mut from = 0;
        while let Some(i) = lower[from..].find(l) {
            let at = from + i;
            from = at + l.len();
            if at > 0 && lower.as_bytes()[at - 1].is_ascii_alphabetic() {
                continue;
            }
            let rest = line[at + l.len()..].trim_start_matches(['.', ':', ' ']);
            let v: String = rest
                .chars()
                .take_while(|c| c.is_ascii_digit() || (range && matches!(c, '-' | '–' | '—' | ' ')))
                .collect();
            let v = v
                .trim()
                .trim_end_matches(['-', '–', '—'])
                .replace(['–', '—'], "-")
                .replace(' ', "");
            if !v.is_empty() && v.chars().next().is_some_and(|c| c.is_ascii_digit()) && v.len() <= 15 {
                return Some(v);
            }
        }
    }
    None
}

type Add<'a> = dyn FnMut(&mut FileDetails, &str, &str, Option<String>, usize, Confidence) + 'a;

/// "Journal of X, Vol. 47, No. 2, pp. 112–138" or "47(2), 112–138".
fn journal_line(out: &mut FileDetails, line: &str, ln: usize, add: &mut Add<'_>) {
    let vol = after_label(line, &["vol", "volume"], false);
    let issue = after_label(line, &["no", "issue", "number", "nr"], false);
    let pages = after_label(line, &["pp", "pages"], true).filter(|p| p.contains('-'));
    if let Some(v) = &vol {
        add(out, "volume", v, Some(squash(line)), ln, Confidence::Low);
        if let Some(i) = issue.as_ref() {
            add(out, "issue", i, Some(squash(line)), ln, Confidence::Low);
        }
        // The words before ", Vol" may be the journal's name.
        let lower = line.to_ascii_lowercase();
        if let Some(cut) = lower.find(", vol") {
            let name = squash(&line[..cut]);
            let words = name.split_whitespace().count();
            if (2..=14).contains(&words)
                && name.starts_with(|c: char| c.is_uppercase())
                && !name.contains("http")
            {
                add(
                    out,
                    "container_title",
                    &name,
                    Some(squash(line)),
                    ln,
                    Confidence::Low,
                );
            }
        }
    }
    if let Some(p) = pages {
        if vol.is_some() || line.to_ascii_lowercase().contains("pp") {
            add(out, "pages", &p, Some(squash(line)), ln, Confidence::Low);
        }
    }
    // Compact "47(2), 112–138" / "47(2):112-138".
    if vol.is_none() {
        let b: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_digit() && (i == 0 || !b[i - 1].is_alphanumeric()) {
                let s = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                if i < b.len() && b[i] == '(' {
                    let v: String = b[s..i].iter().collect();
                    let is = i + 1;
                    let mut j = is;
                    while j < b.len() && b[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j > is && j < b.len() && b[j] == ')' {
                        let iss: String = b[is..j].iter().collect();
                        let rest: String = b[j + 1..].iter().collect();
                        let rest = rest.trim_start_matches([',', ':', ' ']);
                        let p: String = rest
                            .chars()
                            .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '–' | '—'))
                            .collect();
                        if p.contains(['-', '–', '—']) && v.len() <= 4 && iss.len() <= 4 {
                            let raw = Some(squash(line));
                            add(out, "volume", &v, raw.clone(), ln, Confidence::Low);
                            add(out, "issue", &iss, raw.clone(), ln, Confidence::Low);
                            add(
                                out,
                                "pages",
                                &p.replace(['–', '—'], "-"),
                                raw,
                                ln,
                                Confidence::Low,
                            );
                            return;
                        }
                    }
                }
            }
            i += 1;
        }
    }
}

/// "Received: 12 March 2023; Accepted: 2 May 2023; Published online: 7 June 2023".
fn dated_line(out: &mut FileDetails, line: &str, ln: usize, add: &mut Add<'_>) {
    let lower = line.to_ascii_lowercase();
    for (label, field) in [
        ("received", "received"),
        ("accepted", "accepted"),
        ("published online", "issued"),
        ("first published", "issued"),
        ("available online", "issued"),
        ("published", "issued"),
    ] {
        let Some(i) = lower.find(label) else { continue };
        if field == "issued"
            && label == "published"
            && (lower.contains("published online") || lower.contains("first published"))
        {
            continue;
        }
        let rest = &line[i + label.len()..];
        let rest = rest.trim_start_matches([':', ' ']).trim_start();
        let rest = rest.strip_prefix("on ").unwrap_or(rest).trim_start();
        // The date runs to the next separator.
        let seg: String = rest
            .chars()
            .take_while(|c| !matches!(c, ';' | '|' | '(' | ')'))
            .collect();
        let words: Vec<&str> = seg.split_whitespace().take(4).collect();
        for n in (1..=words.len()).rev() {
            let cand = words[..n].join(" ");
            let cand = cand.trim_end_matches(['.', ',']);
            if let Some(d) = iso_date(cand) {
                if d.len() >= 7 {
                    let raw: String = squash(&line[i..]).chars().take(120).collect();
                    add(out, field, &d, Some(raw), ln, Confidence::Low);
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_read_by_stated_rules_and_ambiguity_gives_nothing() {
        for (raw, want) in [
            ("2020", Some("2020")),
            ("2020-03", Some("2020-03")),
            ("2020-03-12T10:00:00Z", Some("2020-03-12")),
            ("2020:03:12 10:11:12", Some("2020-03-12")),
            ("D:20200312101010+01'00'", Some("2020-03-12")),
            ("20200312", Some("2020-03-12")),
            ("12 March 2020", Some("2020-03-12")),
            ("March 12, 2020", Some("2020-03-12")),
            ("Mar. 2020", Some("2020-03")),
            ("2020 Mar 12", Some("2020-03-12")),
            ("03/04/2020", None),
            ("last spring", None),
            ("2020-13", None),
        ] {
            assert_eq!(iso_date(raw).as_deref(), want, "{raw}");
        }
    }

    #[test]
    fn bibtex_entries_are_read_one_by_one() {
        let src = r#"@string{jsj = "Journal of Strategic Studies"}
@article{lindqvist2024,
  author = {Lindqvist, Anna and Morgan Hale and {World Health Organization}},
  title = {Designing {Responsibility}: \'{E}tudes in \textit{AI}},
  journal = jsj # " Online",
  year = 2024, month = mar,
  volume = {47}, number = "2", pages = {112--138},
  doi = {https://doi.org/10.1080/01402390.2024.1234567},
}
@comment{ignored}
@book{b, title={A Book}, isbn={978-0-306-40615-8}, year={2019}}"#;
        let mut d = FileDetails::default();
        bibtex(&mut d, src);
        assert_eq!(d.references.len(), 2);
        let a = &d.references[0];
        assert_eq!(a.kind, SourceKind::JournalArticle);
        assert_eq!(
            a.fields.title.as_deref(),
            Some("Designing Responsibility: Études in AI")
        );
        assert_eq!(a.fields.authors.len(), 3);
        assert_eq!(a.fields.authors[1].family, "Hale");
        assert_eq!(a.fields.authors[2].family, "World Health Organization");
        assert_eq!(a.fields.issued.as_deref(), Some("2024-03"));
        assert_eq!(a.fields.pages.as_deref(), Some("112-138"));
        assert_eq!(a.fields.doi.as_deref(), Some("10.1080/01402390.2024.1234567"));
        assert_eq!(
            a.fields.container_title.as_deref(),
            Some("jsj Online"),
            "macros are not expanded"
        );
        let b = &d.references[1];
        assert!(b.fields.isbn.is_none());
        assert!(b.skipped.iter().any(|s| s.contains("check digit")));
    }

    #[test]
    fn ris_records_are_read_with_their_tags() {
        let src = "TY  - JOUR\nAU  - Lindqvist, Anna\nAU  - Hale, M.\nTI  - Designing responsibility\nT2  - Journal of Ethics\nPY  - 2024/03/07/\nVL  - 47\nIS  - 2\nSP  - 112\nEP  - 138\nDO  - 10.1080/01402390.2024.1234567\nER  - \nTY  - ELEC\nTI  - A page\nUR  - https://example.org/x\nER  - \n";
        let mut d = FileDetails::default();
        ris(&mut d, src);
        assert_eq!(d.references.len(), 2);
        let a = &d.references[0].fields;
        assert_eq!(a.issued.as_deref(), Some("2024-03-07"));
        assert_eq!(a.pages.as_deref(), Some("112-138"));
        assert_eq!(a.authors[1].given.as_deref(), Some("M."));
        assert_eq!(d.references[1].kind, SourceKind::WebPage);
    }

    #[test]
    fn first_page_clues_are_found_with_their_place() {
        let page = "Journal of Strategic Studies, Vol. 47, No. 2, pp. 112–138\n\
            Received: 12 March 2023; Accepted: 2 May 2023; Published online: 7 June 2023\n\
            https://doi.org/10.1080/01402390.2024.1234567 · arXiv:2101.01234v2 · PMID: 12345678 · PMCID: PMC1234567\n\
            ISSN 0140-2390 (print) · ISBN-13: 978-0-306-40615-7\n\
            Cited: doi 10.9999/other.1\n";
        let c = text_clues(page, Some(1));
        let v = |f: &str| {
            c.iter()
                .filter(|d| d.field == f)
                .map(|d| d.value.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            v("doi"),
            vec!["10.1080/01402390.2024.1234567"],
            "only the first DOI on the page"
        );
        assert_eq!(v("volume"), vec!["47"]);
        assert_eq!(v("issue"), vec!["2"]);
        assert_eq!(v("pages"), vec!["112-138"]);
        assert_eq!(v("container_title"), vec!["Journal of Strategic Studies"]);
        assert_eq!(v("received"), vec!["2023-03-12"]);
        assert_eq!(v("accepted"), vec!["2023-05-02"]);
        assert_eq!(v("issued"), vec!["2023-06-07"]);
        assert_eq!(v("arxiv"), vec!["2101.01234v2"]);
        assert_eq!(v("pmid"), vec!["12345678"]);
        assert_eq!(v("pmcid"), vec!["PMC1234567"]);
        assert_eq!(v("issn"), vec!["0140-2390"]);
        assert_eq!(v("isbn"), vec!["9780306406157"]);
        assert!(c
            .iter()
            .all(|d| d.page == Some(1) && d.found_in == "page 1 of the file's text"));
        let compact = text_clues("Ethics 47(2): 112-138 (2024)", None);
        assert!(compact
            .iter()
            .any(|d| d.field == "issue" && d.value == "2" && d.found_in == "line 1 of the file's text"));
        assert!(text_clues("ISSN 0140-2391", None).is_empty(), "wrong check digit");
        // Any text, however odd, is read without a panic.
        let alphabet: Vec<char> = "aZ09 .,:;()-–—/é漢🧭\nVol.No.pp.ISSNISBNarXiv:PMIDPMCReceivedPublished10."
            .chars()
            .collect();
        let mut x: u64 = 7;
        for _ in 0..300 {
            let s: String = (0..200)
                .map(|_| {
                    x = x
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    alphabet[(x >> 33) as usize % alphabet.len()]
                })
                .collect();
            let _ = text_clues(&s, Some(3));
            let _ = iso_date(&s);
        }
    }

    #[test]
    fn front_matter_and_pandoc_blocks() {
        let mut d = FileDetails::default();
        front_matter(&mut d, "---\ntitle: \"Notes on rivers\"\nauthors:\n  - Ada Lovelace\n  - Hale, Morgan\ndate: 2021-05-02\ndoi: 10.1234/abcd\n---\n# Body\n");
        let f = |n: &str| d.details.iter().find(|x| x.field == n).map(|x| x.value.clone());
        assert_eq!(f("title").as_deref(), Some("Notes on rivers"));
        assert_eq!(f("authors").as_deref(), Some("Ada Lovelace; Hale, Morgan"));
        assert_eq!(f("issued").as_deref(), Some("2021-05-02"));
        assert!(d.details.iter().any(|x| x.found_in.contains("line 2")));
        let mut p = FileDetails::default();
        front_matter(&mut p, "% A Title\n% Ada Lovelace\n% 1843\n\nText");
        assert_eq!(p.details.len(), 3);
    }
}

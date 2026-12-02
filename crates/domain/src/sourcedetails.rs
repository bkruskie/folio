//! Source details: what Folio can read about a source from its file, and how a source would read
//! in a reference list before it is saved (ADR-0043, ADR-0048).
//!
//! * **Detected, never invented.** The extractor child reads what the file itself declares
//!   (PDF properties and XMP, Word/PowerPoint/Excel properties, EPUB package metadata, HTML
//!   tags and schema.org data, picture EXIF/XMP/IPTC, front matter, JSON keys) and clues in the
//!   first page of its text (DOI, arXiv, PMID/PMCID, ISSN, ISBN, journal/volume/issue/pages
//!   lines, received/published dates). Each value is kept here with where it was found, the
//!   page, and how much it can be relied on (`asset_details`). Nothing is merged: when places
//!   disagree, every value is shown and the field is listed as a conflict.
//! * **Suggestions only.** Nothing here is written into a source. Only when the student uses a
//!   value does `source.create` / `source.update` name it in `from_file`; the core checks it
//!   against what was detected and records it as from the file (unverified) only if it matches.
//!   Entries of a reference file (BibTeX, RIS, CSL-JSON) are listed one by one; each becomes a
//!   source only when the student adds it (`from_reference`).
//! * **Backfill.** Files imported before detection existed (or detected by an older version)
//!   are looked at again from their stored originals in the background when the project opens,
//!   or on demand (`source.look_again`). Looking again replaces only the detected values; what
//!   the student typed or verified is never touched.
//! * **Preview, nothing stored.** `reference.preview` formats the fields as typed with the same
//!   engine as the reference list (`crates/cite`) and lists what the style and the kind need.

use std::path::Path;
use std::sync::Arc;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, Actor, Author, CitationStyle, DetectConfidence, DetectConflict, DetectedReference, DetectedValue,
    ErrorCode, ErrorEnvelope, FileDetection, Id, ReferencePreview, ResourceClass, SourceFields, SourceKind,
};
use storage::{BlobStore, Migration};

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};
use crate::scheduler::{Job, JobCtx, JobFailure};
use crate::tasks::NewTask;

/// Look at a file again for its details (student; target: the file).
pub const LOOK_AGAIN: &str = "source.look_again";
/// The background task that reads a stored original for its details.
pub const DETECT_TASK: &str = "asset.detect";
/// Keep in step with `extractor::details::DETECTOR_VERSION`: files detected by an older version
/// are looked at again in the background.
pub const DETECTOR_VERSION: u32 = 1;

/// Project-database migration: a PDF's document properties as read from the file.
pub const SOURCE_DETAILS_V1: Migration = Migration {
    version: 21,
    name: "asset_doc_meta",
    sql: "
        CREATE TABLE asset_doc_meta (
            asset_id TEXT PRIMARY KEY REFERENCES assets (id),
            title    TEXT,
            author   TEXT
        );
    ",
};

/// Project-database migration: every detected value with its place and reliability, reference
/// file entries, when each file was last looked at, and the file types Folio now imports
/// (Word, PowerPoint, Excel, EPUB, HTML, BibTeX, RIS). `assets` is rebuilt to widen its type
/// list (migrations run with foreign keys off, so references stay intact). PDF properties
/// read before are carried over as detected values.
pub const SOURCE_DETAILS_V2: Migration = Migration {
    version: 24,
    name: "detected_details",
    sql: "
        CREATE TABLE assets_v3 (
            id               TEXT PRIMARY KEY,
            name             TEXT NOT NULL,
            media_type       TEXT NOT NULL CHECK (media_type IN ('text/plain', 'text/markdown', 'application/json', 'application/pdf', 'image/png', 'image/jpeg', 'image/webp',
                'text/html', 'application/x-bibtex', 'application/x-research-info-systems', 'application/epub+zip',
                'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
                'application/vnd.openxmlformats-officedocument.presentationml.presentation',
                'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet')),
            size             INTEGER NOT NULL CHECK (size >= 0),
            sha256           TEXT NOT NULL UNIQUE,
            retention        TEXT NOT NULL CHECK (retention IN ('kept', 'missing')),
            extraction       TEXT NOT NULL CHECK (extraction IN ('pending', 'running', 'extracted', 'failed', 'unsupported')),
            extraction_error TEXT,
            text             TEXT,
            revision         INTEGER NOT NULL CHECK (revision > 0),
            created_at       INTEGER NOT NULL,
            updated_at       INTEGER NOT NULL,
            text_origin      TEXT NOT NULL DEFAULT 'text_layer' CHECK (text_origin IN ('text_layer', 'ocr', 'none'))
        );
        INSERT INTO assets_v3 SELECT id, name, media_type, size, sha256, retention, extraction, extraction_error,
            text, revision, created_at, updated_at, text_origin FROM assets;
        DROP TABLE assets;
        ALTER TABLE assets_v3 RENAME TO assets;

        CREATE TABLE asset_details (
            asset_id   TEXT NOT NULL REFERENCES assets (id),
            seq        INTEGER NOT NULL,
            field      TEXT NOT NULL,
            value      TEXT NOT NULL,
            raw        TEXT,
            found_in   TEXT NOT NULL,
            page       INTEGER CHECK (page IS NULL OR page > 0),
            confidence TEXT NOT NULL CHECK (confidence IN ('high', 'medium', 'low')),
            PRIMARY KEY (asset_id, seq)
        );
        CREATE TABLE asset_reference_entries (
            asset_id TEXT NOT NULL REFERENCES assets (id),
            seq      INTEGER NOT NULL CHECK (seq > 0),
            kind     TEXT NOT NULL,
            fields   TEXT NOT NULL,
            label    TEXT NOT NULL,
            found_in TEXT NOT NULL,
            skipped  TEXT NOT NULL,
            PRIMARY KEY (asset_id, seq)
        );
        CREATE TABLE asset_detection (
            asset_id    TEXT PRIMARY KEY REFERENCES assets (id),
            detector    INTEGER NOT NULL,
            detected_at INTEGER NOT NULL,
            notes       TEXT NOT NULL DEFAULT '[]'
        );
        INSERT INTO asset_details (asset_id, seq, field, value, found_in, confidence)
            SELECT asset_id, 1, 'title', title, 'the PDF''s document properties (Title)', 'medium'
            FROM asset_doc_meta WHERE title IS NOT NULL;
        INSERT INTO asset_details (asset_id, seq, field, value, found_in, confidence)
            SELECT asset_id, 2, 'authors', author, 'the PDF''s document properties (Author)', 'medium'
            FROM asset_doc_meta WHERE author IS NOT NULL;
    ",
};

/// A PDF's own document properties, as the file states them.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocMeta {
    pub title: Option<String>,
    pub author: Option<String>,
}

/// One value found in a file, as the extractor child reports it (same shape as
/// `extractor::details::Detail`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Detail {
    pub field: String,
    pub value: String,
    #[serde(default)]
    pub raw: Option<String>,
    pub found_in: String,
    #[serde(default)]
    pub page: Option<u32>,
    pub confidence: DetectConfidence,
}

/// One entry of a reference file, as the child reports it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RefEntry {
    pub kind: SourceKind,
    pub fields: SourceFields,
    pub label: String,
    pub found_in: String,
    #[serde(default)]
    pub skipped: Vec<String>,
}

/// Everything detection found in one file (same shape as `extractor::FileDetails`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileDetails {
    #[serde(default)]
    pub details: Vec<Detail>,
    #[serde(default)]
    pub references: Vec<RefEntry>,
    #[serde(default)]
    pub notes: Vec<String>,
}

/// How a stored original is read for its details: the extractor child in the app; tests pass
/// an in-process function. The third argument is the file's stored first-page text and its page
/// (for clues such as a DOI), when the file has text.
pub type Detector =
    Arc<dyn Fn(&Path, &str, Option<(&str, Option<u32>)>) -> Result<FileDetails, String> + Send + Sync>;

fn conf_str(c: DetectConfidence) -> &'static str {
    match c {
        DetectConfidence::High => "high",
        DetectConfidence::Medium => "medium",
        DetectConfidence::Low => "low",
    }
}
fn conf_of(s: &str) -> DetectConfidence {
    match s {
        "high" => DetectConfidence::High,
        "medium" => DetectConfidence::Medium,
        _ => DetectConfidence::Low,
    }
}

/// Keep what extraction read from the file's properties (replacing an earlier reading).
pub fn store_doc_meta(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    meta: Option<&DocMeta>,
) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM asset_doc_meta WHERE asset_id = ?1", [id.to_string()])?;
    if let Some(m) = meta {
        conn.execute(
            "INSERT INTO asset_doc_meta (asset_id, title, author) VALUES (?1, ?2, ?3)",
            params![id.to_string(), m.title, m.author],
        )?;
    }
    Ok(())
}

/// A PDF's title and author properties as detected values (for extractors that report only
/// those).
pub fn details_from_doc_meta(m: &DocMeta) -> FileDetails {
    let mut d = FileDetails::default();
    for (field, v, prop) in [("title", &m.title, "Title"), ("authors", &m.author, "Author")] {
        if let Some(v) = v {
            d.details.push(Detail {
                field: field.into(),
                value: v.clone(),
                raw: None,
                found_in: format!("the PDF's document properties ({prop})"),
                page: None,
                confidence: DetectConfidence::Medium,
            });
        }
    }
    d
}

/// Most details and entries stored for one file (the child caps them too).
const MAX_STORED_DETAILS: usize = 500;
const MAX_STORED_REFERENCES: usize = 5_000;
const MAX_TEXT: usize = 2_000;

/// Replace a file's detected values and reference entries (inside the caller's transaction) and
/// record when it was looked at. Values are checked for length and control characters; the
/// student's sources are never touched.
pub fn store_details(conn: &Connection, id: Id<kinds::SourceAsset>, d: &FileDetails) -> rusqlite::Result<()> {
    store_values(conn, id, d)?;
    mark_detected(conn, id, &d.notes)
}

/// Replace a file's detected values and entries without recording a look by the current
/// detection (for extractors that report only a PDF's title and author: the file is still
/// looked at in full later).
pub fn store_values(conn: &Connection, id: Id<kinds::SourceAsset>, d: &FileDetails) -> rusqlite::Result<()> {
    let a = id.to_string();
    conn.execute("DELETE FROM asset_details WHERE asset_id = ?1", [&a])?;
    conn.execute("DELETE FROM asset_reference_entries WHERE asset_id = ?1", [&a])?;
    let ok = |s: &str| !s.is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control);
    let mut seq = 0;
    for x in d.details.iter().take(MAX_STORED_DETAILS) {
        if !ok(&x.field) || !ok(&x.value) || !ok(&x.found_in) || x.raw.as_deref().is_some_and(|r| !ok(r)) {
            continue;
        }
        seq += 1;
        conn.execute(
            "INSERT INTO asset_details (asset_id, seq, field, value, raw, found_in, page, confidence)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                a,
                seq,
                x.field,
                x.value,
                x.raw,
                x.found_in,
                x.page.filter(|p| *p > 0),
                conf_str(x.confidence)
            ],
        )?;
    }
    for (i, r) in d.references.iter().take(MAX_STORED_REFERENCES).enumerate() {
        conn.execute(
            "INSERT INTO asset_reference_entries (asset_id, seq, kind, fields, label, found_in, skipped)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                a,
                i as i64 + 1,
                r.kind.as_str(),
                serde_json::to_string(&r.fields).unwrap_or_else(|_| "{}".into()),
                r.label.chars().take(200).collect::<String>(),
                r.found_in.chars().take(200).collect::<String>(),
                serde_json::to_string(&r.skipped).unwrap_or_else(|_| "[]".into()),
            ],
        )?;
    }
    Ok(())
}

/// Record that a file was looked at by the current detection (with what could not be read).
fn mark_detected(conn: &Connection, id: Id<kinds::SourceAsset>, notes: &[String]) -> rusqlite::Result<()> {
    let a = id.to_string();
    let ok = |s: &str| !s.is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control);
    let notes: Vec<&String> = notes.iter().filter(|n| ok(n)).take(20).collect();
    conn.execute(
        "INSERT INTO asset_detection (asset_id, detector, detected_at, notes) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (asset_id) DO UPDATE SET detector = ?2, detected_at = ?3, notes = ?4",
        params![
            a,
            DETECTOR_VERSION,
            csm::now_ms(),
            serde_json::to_string(&notes).unwrap_or_else(|_| "[]".into())
        ],
    )?;
    Ok(())
}

/// Names as a file's author property writes them, read by one stated rule: people are separated
/// by `;`, ` and ` or ` & `; "Family, Given" is read as written; otherwise the last word is the
/// family name and the words before it the given names. The student checks the reading.
pub fn read_authors(s: &str) -> Vec<Author> {
    let s = s.trim();
    let people: Vec<&str> = if s.contains(';') {
        s.split(';').collect()
    } else {
        s.split(" and ").flat_map(|p| p.split(" & ")).collect()
    };
    people
        .into_iter()
        .filter_map(|p| {
            let p = p.trim();
            if p.is_empty() {
                return None;
            }
            if let Some((family, given)) = p.split_once(',') {
                let given = given.trim();
                return Some(Author {
                    family: family.trim().to_string(),
                    given: (!given.is_empty()).then(|| given.to_string()),
                });
            }
            let words: Vec<&str> = p.split_whitespace().collect();
            let (family, given) = words.split_last()?;
            Some(Author {
                family: (*family).to_string(),
                given: (!given.is_empty()).then(|| given.join(" ")),
            })
        })
        .filter(|a| !a.family.is_empty())
        .collect()
}

/// The first DOI in a text and where it starts (character index), checked for form.
pub fn find_doi(text: &str) -> Option<(String, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i + 3 < chars.len() {
        let starts = chars[i] == '1'
            && chars[i + 1] == '0'
            && chars[i + 2] == '.'
            && (i == 0 || !chars[i - 1].is_alphanumeric());
        if starts {
            let end = chars[i..]
                .iter()
                .position(|c| c.is_whitespace() || matches!(c, '"' | '<' | '>' | '\'' | '“' | '”'))
                .map_or(chars.len(), |n| i + n);
            let mut cand: String = chars[i..end].iter().collect();
            while cand.ends_with(['.', ',', ';', ':', ')', ']']) {
                cand.pop();
            }
            if let Some(d) = crate::research::normalize_doi(&cand) {
                if crate::citecheck::doi_ok(&d) {
                    return Some((d, i));
                }
            }
        }
        i += 1;
    }
    None
}

/// The first ISBN in a text (after the word "ISBN") whose check digit matches, and where it is.
pub fn find_isbn(text: &str) -> Option<(String, usize)> {
    let mut from = 0;
    while let Some(off) = text[from..].find("ISBN") {
        let at = from + off;
        // "ISBN-13:" / "ISBN-10:" / "ISBN:" / "ISBN " prefixes; then digits, hyphens, spaces, X.
        let after = &text[at + 4..];
        let rest = after
            .strip_prefix("-13")
            .or_else(|| after.strip_prefix("-10"))
            .unwrap_or(after)
            .trim_start_matches([':', ' ']);
        let cand: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | ' ' | 'X' | 'x'))
            .take(20)
            .collect();
        let cand = cand.trim().trim_end_matches('-').to_string();
        if let Some(n) = crate::research::normalize_isbn(&cand) {
            return Some((n, text[..at].chars().count()));
        }
        from = at + 4;
    }
    None
}

/// The page (or line) of the stored text where character `at` falls, and the words for it.
fn place_in_text(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    at: usize,
) -> rusqlite::Result<(String, Option<u32>)> {
    let found: Option<(Option<u32>, u32)> = conn
        .query_row(
            "SELECT page, line_start FROM asset_segments
             WHERE asset_id = ?1 AND char_start <= ?2 AND char_end > ?2",
            params![id.to_string(), at as i64],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(match found {
        Some((Some(p), _)) => (format!("page {p} of the file's text"), Some(p)),
        Some((None, l)) => (format!("line {l} of the file's text"), None),
        None => ("the file's text".into(), None),
    })
}

/// Source fields a detected value can fill.
const SOURCE_FIELDS: &[&str] = &[
    "title",
    "authors",
    "issued",
    "container_title",
    "publisher",
    "volume",
    "issue",
    "pages",
    "doi",
    "isbn",
    "url",
    "retrieved",
    "edition",
];

/// One detected value as source fields (only that field set).
fn fields_of(field: &str, value: &str, authors: &[Author]) -> SourceFields {
    let mut f = SourceFields::default();
    let v = Some(value.to_string());
    match field {
        "title" => f.title = v,
        "authors" => f.authors = authors.to_vec(),
        "issued" => f.issued = v,
        "container_title" => f.container_title = v,
        "publisher" => f.publisher = v,
        "volume" => f.volume = v,
        "issue" => f.issue = v,
        "pages" => f.pages = v,
        "doi" => f.doi = v,
        "isbn" => f.isbn = v,
        "url" => f.url = v,
        "retrieved" => f.retrieved = v,
        "edition" => f.edition = v,
        _ => {}
    }
    f
}

/// A field's value as one comparable string ("" when empty).
fn key_of(f: &SourceFields, field: &str) -> String {
    let s = |o: &Option<String>| o.clone().unwrap_or_default();
    match field {
        "title" => s(&f.title),
        "authors" => serde_json::to_string(&f.authors).unwrap_or_default(),
        "issued" => s(&f.issued),
        "container_title" => s(&f.container_title),
        "publisher" => s(&f.publisher),
        "volume" => s(&f.volume),
        "issue" => s(&f.issue),
        "pages" => s(&f.pages),
        "doi" => s(&f.doi).to_lowercase(),
        "isbn" => s(&f.isbn),
        "url" => s(&f.url),
        "retrieved" => s(&f.retrieved),
        "edition" => s(&f.edition),
        _ => String::new(),
    }
}

fn value_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<DetectedValue> {
    let field: String = r.get(0)?;
    let value: String = r.get(1)?;
    let authors = if field == "authors" {
        read_authors(&value)
    } else {
        Vec::new()
    };
    let usable = SOURCE_FIELDS.contains(&field.as_str())
        && (field != "authors" || !authors.is_empty())
        && crate::research::clean(&fields_of(&field, &value, &authors)).is_ok();
    Ok(DetectedValue {
        field,
        value,
        raw: r.get(2)?,
        authors,
        found_in: r.get(3)?,
        page: r.get(4)?,
        confidence: conf_of(&r.get::<_, String>(5)?),
        usable,
    })
}

/// Detected values grouped by field: the fields for which two places disagree. Values are
/// compared after the same cleaning a typed value gets (authors by the names as read), with
/// case and spacing ignored; a value is never dropped for disagreeing.
fn conflicts(values: &[DetectedValue]) -> Vec<DetectConflict> {
    let mut out: Vec<DetectConflict> = Vec::new();
    let norm = |v: &DetectedValue| -> String {
        let k = match crate::research::clean(&fields_of(&v.field, &v.value, &v.authors)) {
            Ok(f) if SOURCE_FIELDS.contains(&v.field.as_str()) => key_of(&f, &v.field),
            _ => v.value.clone(),
        };
        k.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let mut fields: Vec<&str> = values.iter().map(|v| v.field.as_str()).collect();
    fields.dedup();
    let mut seen = std::collections::BTreeSet::new();
    for f in fields {
        if !seen.insert(f) {
            continue;
        }
        let mut distinct: Vec<(String, String)> = Vec::new();
        for v in values.iter().filter(|v| v.field == f) {
            let n = norm(v);
            if !distinct.iter().any(|(k, _)| *k == n) {
                distinct.push((n, v.value.clone()));
            }
        }
        if distinct.len() > 1 {
            out.push(DetectConflict {
                field: f.to_string(),
                values: distinct.into_iter().map(|(_, v)| v).collect(),
            });
        }
    }
    out
}

/// A reference entry's fields, each checked on its own as if typed: a value that would be
/// refused is left out and said in `skipped`.
fn clean_entry(fields: &SourceFields, skipped: &mut Vec<String>) -> SourceFields {
    let mut out = SourceFields::default();
    for name in SOURCE_FIELDS {
        let one = fields_of(name, &key_raw(fields, name), &fields.authors);
        if key_raw(fields, name).is_empty() && !(*name == "authors" && !fields.authors.is_empty()) {
            continue;
        }
        match crate::research::clean(&one) {
            Ok(c) => merge_field(&mut out, &c, name),
            Err(why) => skipped.push(why),
        }
    }
    out
}

fn key_raw(f: &SourceFields, field: &str) -> String {
    if field == "authors" {
        return String::new();
    }
    key_of(f, field)
}

fn merge_field(into: &mut SourceFields, from: &SourceFields, field: &str) {
    match field {
        "title" => into.title.clone_from(&from.title),
        "authors" => into.authors.clone_from(&from.authors),
        "issued" => into.issued.clone_from(&from.issued),
        "container_title" => into.container_title.clone_from(&from.container_title),
        "publisher" => into.publisher.clone_from(&from.publisher),
        "volume" => into.volume.clone_from(&from.volume),
        "issue" => into.issue.clone_from(&from.issue),
        "pages" => into.pages.clone_from(&from.pages),
        "doi" => into.doi.clone_from(&from.doi),
        "isbn" => into.isbn.clone_from(&from.isbn),
        "url" => into.url.clone_from(&from.url),
        "retrieved" => into.retrieved.clone_from(&from.retrieved),
        "edition" => into.edition.clone_from(&from.edition),
        _ => {}
    }
}

/// The entries of a reference file, cleaned field by field, with any source already in the
/// project that has the same DOI, ISBN or title.
pub fn references(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Vec<DetectedReference>> {
    let mut st = conn.prepare(
        "SELECT seq, kind, fields, label, found_in, skipped FROM asset_reference_entries
         WHERE asset_id = ?1 ORDER BY seq",
    )?;
    let rows = st
        .query_map([id.to_string()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let sources = crate::research::sources(conn)?;
    let squash = |s: &str| s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(rows
        .into_iter()
        .map(|(seq, kind, fields, label, found_in, skipped)| {
            let mut skipped: Vec<String> = serde_json::from_str(&skipped).unwrap_or_default();
            let raw: SourceFields = serde_json::from_str(&fields).unwrap_or_default();
            let fields = clean_entry(&raw, &mut skipped);
            let already = sources
                .iter()
                .find(|s| {
                    (fields.doi.is_some()
                        && s.fields.doi.as_deref().map(str::to_lowercase)
                            == fields.doi.as_deref().map(str::to_lowercase))
                        || (fields.isbn.is_some() && s.fields.isbn == fields.isbn)
                        || (fields.title.is_some()
                            && s.fields.title.as_deref().map(squash) == fields.title.as_deref().map(squash))
                })
                .map(|s| s.id);
            DetectedReference {
                index: seq as u32,
                kind: SourceKind::parse(&kind).unwrap_or(SourceKind::Other),
                fields,
                label,
                found_in,
                skipped,
                already,
            }
        })
        .collect())
}

/// One entry of a reference file, cleaned (for `source.create` with `from_reference`).
pub fn reference(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
    index: u32,
) -> rusqlite::Result<Option<DetectedReference>> {
    Ok(references(conn, id)?.into_iter().find(|r| r.index == index))
}

/// `source.detect {asset_id}`: what the file itself says about its source. `None` when the file
/// is not in the project.
pub fn detect(conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<Option<FileDetection>> {
    let Some(asset) = crate::assets::get(conn, id)? else {
        return Ok(None);
    };
    let mut values: Vec<DetectedValue> = {
        let mut st = conn.prepare(
            "SELECT field, value, raw, found_in, page, confidence FROM asset_details WHERE asset_id = ?1 ORDER BY seq",
        )?;
        let rows = st.query_map([id.to_string()], value_of)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let run: Option<(i64, String)> = conn
        .query_row(
            "SELECT detected_at, notes FROM asset_detection WHERE asset_id = ?1",
            [id.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let mut notes: Vec<String> = run
        .as_ref()
        .map(|(_, n)| serde_json::from_str(n).unwrap_or_default())
        .unwrap_or_default();
    if run.is_none() {
        // Not looked at by the current detection yet: what the text shows is still offered.
        notes.push(
            "Folio has not read this file's details with its current detection yet; it will in the background, or choose Look again."
                .into(),
        );
        let text: Option<String> = conn
            .query_row("SELECT text FROM assets WHERE id = ?1", [id.to_string()], |r| {
                r.get(0)
            })
            .optional()?
            .flatten();
        if let Some(text) = text {
            if let Some((d, at)) = find_doi(&text) {
                let (found_in, page) = place_in_text(conn, id, at)?;
                values.push(DetectedValue {
                    field: "doi".into(),
                    value: d,
                    raw: None,
                    authors: Vec::new(),
                    found_in,
                    page,
                    confidence: DetectConfidence::Medium,
                    usable: true,
                });
            }
            if let Some((n, at)) = find_isbn(&text) {
                let (found_in, page) = place_in_text(conn, id, at)?;
                values.push(DetectedValue {
                    field: "isbn".into(),
                    value: n,
                    raw: None,
                    authors: Vec::new(),
                    found_in,
                    page,
                    confidence: DetectConfidence::High,
                    usable: true,
                });
            }
        } else if asset.extraction != csm::ExtractionState::Extracted {
            notes.push("The file's text has not been read, so Folio could not look for clues in it.".into());
        }
    }
    let references = references(conn, id)?;
    if values.is_empty() && references.is_empty() && run.is_some() {
        notes
            .push("This file declares no source details Folio can read. Type what the original says.".into());
    }
    Ok(Some(FileDetection {
        asset_id: id,
        conflicts: conflicts(&values),
        values,
        references,
        notes,
        detected_at: run.map(|(t, _)| t),
        looking: false,
    }))
}

/// Does `fields` hold exactly what the file gives for `field`, in any of the places it was
/// found? (Both cleaned the same way.)
pub fn matches_detected(found: &FileDetection, field: &str, fields: &SourceFields) -> bool {
    let have = key_of(fields, field);
    if have.is_empty() || (field == "authors" && fields.authors.is_empty()) {
        return false;
    }
    found
        .values
        .iter()
        .filter(|v| v.field == field && v.usable)
        .any(|v| {
            crate::research::clean(&fields_of(&v.field, &v.value, &v.authors))
                .map(|want| key_of(&want, field) == have)
                .unwrap_or(false)
        })
}

/// The fields of `fields` that equal the entry's own values (both cleaned).
pub fn matching_reference_fields(entry: &DetectedReference, fields: &SourceFields) -> Vec<&'static str> {
    SOURCE_FIELDS
        .iter()
        .copied()
        .filter(|n| {
            let have = key_of(fields, n);
            let empty = if *n == "authors" {
                fields.authors.is_empty()
            } else {
                have.is_empty()
            };
            !empty && key_of(&entry.fields, n) == have
        })
        .collect()
}

/// The stored text of a file's first page (or its opening, when it has no pages), for clues.
pub fn first_page_text(
    conn: &Connection,
    id: Id<kinds::SourceAsset>,
) -> rusqlite::Result<Option<(String, Option<u32>)>> {
    let text: Option<String> = conn
        .query_row("SELECT text FROM assets WHERE id = ?1", [id.to_string()], |r| {
            r.get(0)
        })
        .optional()?
        .flatten();
    let Some(text) = text else { return Ok(None) };
    let first: Option<(i64, i64, Option<u32>)> = conn
        .query_row(
            "SELECT MIN(char_start), MAX(char_end), page FROM asset_segments
             WHERE asset_id = ?1 AND page = (SELECT MIN(page) FROM asset_segments WHERE asset_id = ?1)",
            [id.to_string()],
            |r| {
                Ok((
                    r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    r.get(2)?,
                ))
            },
        )
        .optional()?;
    Ok(Some(match first {
        Some((a, b, Some(p))) if b > a => (
            text.chars().skip(a as usize).take((b - a) as usize).collect(),
            Some(p),
        ),
        _ => (text.chars().take(8_000).collect(), None),
    }))
}

// ---------------------------------------------------------------------------------------------
// Looking again (on demand and in the background)

pub fn grant(policy: &mut Policy) {
    policy.grant(LOOK_AGAIN, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: LOOK_AGAIN,
        scope: Scope::Project,
        handler: look_again,
    });
}

/// The jobs the scheduler runs for this module.
pub fn jobs(detector: Detector) -> Vec<(&'static str, Job)> {
    vec![(
        DETECT_TASK,
        Arc::new(move |ctx: &JobCtx<'_>, input: &Value| detect_job(ctx, input, &detector)) as Job,
    )]
}

/// `source.look_again` (target: the file): forget when it was last looked at, so the shell
/// queues a fresh look ([`resume`]). Detected values stay until the new look replaces them.
fn look_again(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let id: Id<kinds::SourceAsset> = ctx
        .target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which file to look at again."))?;
    let a = crate::assets::get(ctx.tx(), id)
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not read the file."))?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That file is not in this project."))?;
    if a.retention != csm::Retention::Kept {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "The stored copy of this file is missing, so Folio cannot look at it again.",
        ));
    }
    ctx.tx()
        .execute(
            "DELETE FROM asset_detection WHERE asset_id = ?1",
            [id.to_string()],
        )
        .map_err(|_| {
            ctx.error(
                ErrorCode::StorageIo,
                "Could not ask for another look. Nothing was changed.",
            )
        })?;
    ctx.emit(
        "source.look_again_requested",
        Some(id.to_string()),
        None,
        json!({ "asset_id": id, "name": a.name }),
    );
    Ok(json!({ "asset_id": id, "queued": true }))
}

/// When a project opens (or after "Look again"): queue a look at every kept file not yet read by
/// the current detection, unless one is already waiting. Returns how many were queued.
pub fn resume(
    project_conn: &Connection,
    app_conn: &Connection,
    project: Id<kinds::Project>,
) -> rusqlite::Result<usize> {
    let waiting: std::collections::HashSet<String> = {
        let mut st = app_conn.prepare(
            "SELECT json_extract(input, '$.asset_id') FROM tasks
             WHERE kind = ?1 AND state IN ('queued', 'running') AND json_extract(input, '$.project_id') = ?2",
        )?;
        let rows = st.query_map(params![DETECT_TASK, project.to_string()], |r| {
            r.get::<_, Option<String>>(0)
        })?;
        rows.filter_map(|r| r.ok().flatten()).collect()
    };
    let due: Vec<(String, String)> = {
        let mut st = project_conn.prepare(
            "SELECT a.id, a.name FROM assets a LEFT JOIN asset_detection d ON d.asset_id = a.id
             WHERE a.retention = 'kept' AND a.extraction IN ('extracted', 'failed')
               AND (d.asset_id IS NULL OR d.detector < ?1)",
        )?;
        let rows = st.query_map([DETECTOR_VERSION], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut n = 0;
    for (id, name) in due {
        if waiting.contains(&id) {
            continue;
        }
        crate::tasks::enqueue(
            app_conn,
            &Actor::System,
            "detect",
            NewTask {
                project_id: Some(project),
                kind: DETECT_TASK,
                class: ResourceClass::Extract,
                label: &format!("Read source details from {name}"),
                input: json!({ "project_id": project, "asset_id": id }),
            },
        )?;
        n += 1;
    }
    Ok(n)
}

/// Is a look at this file waiting or running?
pub fn looking(app_conn: &Connection, id: Id<kinds::SourceAsset>) -> rusqlite::Result<bool> {
    app_conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM tasks WHERE kind = ?1 AND state IN ('queued', 'running')
             AND json_extract(input, '$.asset_id') = ?2)",
        params![DETECT_TASK, id.to_string()],
        |r| r.get(0),
    )
}

fn detect_job(ctx: &JobCtx<'_>, input: &Value, detector: &Detector) -> Result<Value, JobFailure> {
    let fail = |m: &str| JobFailure::Failed(m.to_string());
    let project: Id<kinds::Project> = input["project_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("Incomplete request."))?;
    let id: Id<kinds::SourceAsset> = input["asset_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| fail("Incomplete request."))?;
    let dir = crate::project::project_dir(ctx.data_root(), project);
    let conn = storage::connect(
        &dir.join(crate::project::DB_FILE),
        crate::migrations::PROJECT_DB_VERSION,
    )
    .map_err(|_| fail("The project could not be opened."))?;
    let asset = crate::assets::get(&conn, id)
        .map_err(|_| fail("Could not read the file."))?
        .ok_or_else(|| fail("The file is no longer in the project."))?;
    let blobs = BlobStore::open(&dir.join("blobs"))
        .map_err(|_| fail("The project's storage could not be opened."))?;
    // Reading verifies the hash: a changed or missing original is never read.
    blobs
        .read(&asset.sha256)
        .map_err(|_| fail("The stored copy of this file is missing or was changed outside Folio."))?;
    let path = blobs
        .path_for(&asset.sha256)
        .map_err(|_| fail("Bad stored file."))?;
    let first = first_page_text(&conn, id).map_err(|_| fail("Could not read the file's text."))?;
    if ctx.cancel_requested() {
        return Err(JobFailure::Cancelled);
    }
    let found = detector(
        &path,
        &asset.media_type,
        first.as_ref().map(|(t, p)| (t.as_str(), *p)),
    )
    .map_err(JobFailure::Failed)?;
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|_| fail("The project could not be updated."))?;
    let ev = csm::EventEnvelope {
        event_id: Id::new(),
        event_type: "source.details_detected".into(),
        schema_version: 1,
        occurred_at: csm::now_ms(),
        project_id: None,
        record_id: Some(id.to_string()),
        revision: None,
        actor: Actor::System,
        correlation_id: ctx.task.id.to_string(),
        causation_id: None,
        payload: json!({ "asset_id": id, "values": found.details.len(), "references": found.references.len() }),
    };
    let stored = store_details(&conn, id, &found)
        .and_then(|()| crate::outbox::write(&conn, &ev))
        .and_then(|()| crate::audit::append(&conn, DETECT_TASK, &ev));
    match stored.and_then(|()| conn.execute_batch("COMMIT")) {
        Ok(()) => {}
        Err(_) => {
            let _ = conn.execute_batch("ROLLBACK");
            return Err(fail("The detected details could not be saved."));
        }
    }
    ctx.changed();
    Ok(json!({ "asset_id": id, "values": found.details.len(), "references": found.references.len() }))
}

/// `reference.preview {style, kind, fields}`: the entry as it would read, nothing stored.
pub fn preview(style: CitationStyle, kind: SourceKind, fields: &SourceFields) -> ReferencePreview {
    let fields = match crate::research::clean(fields) {
        Ok(f) => f,
        Err(problem) => {
            return ReferencePreview {
                runs: Vec::new(),
                text: String::new(),
                in_text: String::new(),
                missing: Vec::new(),
                required_missing: crate::research::missing_for(kind, fields),
                listed: true,
                problem: Some(problem),
            }
        }
    };
    let src = cite::Source {
        key: "preview".into(),
        kind,
        fields: fields.clone(),
    };
    let bib = cite::Bibliography::new(style, std::slice::from_ref(&src));
    let f = cite::format(style, &src);
    ReferencePreview {
        text: f.text(),
        in_text: bib.in_text("preview", None, false).unwrap_or_default(),
        runs: f.runs,
        missing: f.missing,
        required_missing: crate::research::missing_for(kind, &fields),
        listed: f.listed,
        problem: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authors_are_read_by_the_stated_rule() {
        let a = read_authors("A. Lindqvist");
        assert_eq!(
            a,
            vec![Author {
                family: "Lindqvist".into(),
                given: Some("A.".into())
            }]
        );
        let a = read_authors("Hale, Morgan; Rivera, S.");
        assert_eq!(
            a[0],
            Author {
                family: "Hale".into(),
                given: Some("Morgan".into())
            }
        );
        assert_eq!(
            a[1],
            Author {
                family: "Rivera".into(),
                given: Some("S.".into())
            }
        );
        let a = read_authors("Ada Lovelace and Charles Babbage");
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].family, "Babbage");
        assert_eq!(
            read_authors("UNESCO"),
            vec![Author {
                family: "UNESCO".into(),
                given: None
            }]
        );
        assert!(read_authors("  ;  ").is_empty());
    }

    #[test]
    fn dois_and_isbns_are_found_and_checked() {
        let t = "See https://doi.org/10.1080/01402390.2024.1234567. More text.";
        let (d, at) = find_doi(t).expect("doi");
        assert_eq!(d, "10.1080/01402390.2024.1234567");
        assert_eq!(&t[at..at + 3], "10.");
        assert!(find_doi("version 10.2 of the tool, page 110.5").is_none());
        assert!(find_doi("x10.1234/abc").is_none(), "inside a word is not a DOI");
        let (i, _) = find_isbn("Printed. ISBN-13: 978-0-306-40615-7 (paper)").expect("isbn");
        assert_eq!(i, "9780306406157");
        assert!(find_isbn("ISBN 978-0-306-40615-8").is_none(), "wrong check digit");
        let (i, _) = find_isbn("ISBN 0-306-40615-2").expect("isbn");
        assert_eq!(i, "0306406152");
    }

    #[test]
    fn preview_formats_without_storing_and_says_what_is_missing() {
        let f = SourceFields {
            title: Some("Designing responsibility".into()),
            authors: vec![Author {
                family: "Lindqvist".into(),
                given: Some("A.".into()),
            }],
            issued: Some("2024".into()),
            ..Default::default()
        };
        let p = preview(CitationStyle::Apa7, SourceKind::JournalArticle, &f);
        assert!(p.problem.is_none());
        assert!(p.text.contains("Lindqvist"), "{}", p.text);
        assert_eq!(p.in_text, "(Lindqvist, 2024)");
        assert!(
            p.required_missing
                .iter()
                .any(|m| m == "journal, book or site name"),
            "{:?}",
            p.required_missing
        );
        assert!(p.required_missing.iter().any(|m| m == "volume"));
        let bad = SourceFields {
            issued: Some("last year".into()),
            ..f
        };
        let p = preview(CitationStyle::Apa7, SourceKind::JournalArticle, &bad);
        assert!(p.problem.expect("problem").contains("YYYY"));
        assert!(p.text.is_empty());
    }
}

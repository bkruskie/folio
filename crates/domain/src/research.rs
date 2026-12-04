//! `research` domain module: the project's research store (sources and evidence).
//!
//! The only writer of `sources` and `evidence`. Built for Folio around two rules (see
//! `csm::research`): nothing about a source is invented, and every quotation's words come from
//! the original itself. The assistant may propose evidence; only the student accepts or rejects
//! it, and a quotation that is not in its source can never be accepted.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, AddObservation, CaptureEvidence, CreateSource, DecideEvidence, DetectedFields, ErrorCode,
    ErrorEnvelope, EvidenceAuthor, EvidenceKind, EvidenceState, EvidenceView, FieldOrigin, FieldState, Id,
    ProposeEvidence, QuoteCheck, Revision, SourceFields, SourceKind, SourceView, TextLocator, UpdateSource,
    VerifyFields,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const SOURCE_CREATE: &str = "source.create";
pub const SOURCE_UPDATE: &str = "source.update";
pub const SOURCE_VERIFY: &str = "source.verify";
pub const SOURCE_DETECTED: &str = "source.detected";
pub const EVIDENCE_CAPTURE: &str = "evidence.capture";
pub const EVIDENCE_OBSERVE: &str = "evidence.observe";
pub const EVIDENCE_PROPOSE: &str = "evidence.propose";
pub const EVIDENCE_DECIDE: &str = "evidence.decide";
/// Set a source's cautions (user-generated, contested) with the student's reason.
pub const SOURCE_MARK: &str = "source.mark";
/// The student compared OCR'd evidence with the picture (ADR-0053).
pub const EVIDENCE_CONFIRM_OCR: &str = "evidence.confirm_ocr";

const MAX_FIELD: usize = 1_000;
const MAX_AUTHORS: usize = 100;
const MAX_EVIDENCE: usize = 20_000;
const MAX_NOTE: usize = 4_000;

/// Project-database migration: the research store.
pub const RESEARCH_V1: Migration = Migration {
    version: 7,
    name: "research_store",
    sql: "
        CREATE TABLE sources (
            id           TEXT PRIMARY KEY,
            kind         TEXT NOT NULL,
            fields       TEXT NOT NULL,
            field_states TEXT NOT NULL,
            asset_id     TEXT REFERENCES assets (id),
            revision     INTEGER NOT NULL CHECK (revision > 0),
            created_at   INTEGER NOT NULL,
            updated_at   INTEGER NOT NULL
        );
        CREATE INDEX sources_asset ON sources (asset_id);

        CREATE TABLE evidence (
            id          TEXT PRIMARY KEY,
            kind        TEXT NOT NULL CHECK (kind IN ('quote','paraphrase','statistic','figure','observation')),
            text        TEXT NOT NULL,
            asset_id    TEXT REFERENCES assets (id),
            source_id   TEXT REFERENCES sources (id),
            line_start  INTEGER,
            line_end    INTEGER,
            char_start  INTEGER,
            char_end    INTEGER,
            page        INTEGER,
            quote_check TEXT CHECK (quote_check IN ('found','not_found')),
            note        TEXT,
            author      TEXT NOT NULL,
            state       TEXT NOT NULL CHECK (state IN ('proposed','accepted','rejected')),
            reason      TEXT,
            revision    INTEGER NOT NULL CHECK (revision > 0),
            created_at  INTEGER NOT NULL,
            updated_at  INTEGER NOT NULL,
            CHECK (state <> 'accepted' OR kind <> 'quote' OR quote_check = 'found')
        );
        CREATE INDEX evidence_asset ON evidence (asset_id);
        -- The words and where they came from never change once recorded.
        CREATE TRIGGER evidence_words_fixed BEFORE UPDATE OF text, asset_id, kind, char_start, char_end,
            page, quote_check, author ON evidence
            BEGIN SELECT RAISE(ABORT, 'evidence words and origin are fixed'); END;
        CREATE TRIGGER evidence_never_deleted BEFORE DELETE ON evidence
            BEGIN SELECT RAISE(ABORT, 'evidence is never deleted; reject it instead'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [
        SOURCE_CREATE,
        SOURCE_UPDATE,
        SOURCE_VERIFY,
        EVIDENCE_CAPTURE,
        EVIDENCE_OBSERVE,
        EVIDENCE_DECIDE,
        SOURCE_MARK,
        EVIDENCE_CONFIRM_OCR,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
    // Values read from a file or fetched online are recorded by Folio itself, never by the window.
    policy.grant(SOURCE_DETECTED, &[ActorClass::System]);
    // The assistant may only propose.
    policy.grant(EVIDENCE_PROPOSE, &[ActorClass::Assistant, ActorClass::System]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 10] = [
        (SOURCE_MARK, source_mark),
        (EVIDENCE_CONFIRM_OCR, evidence_confirm_ocr),
        (SOURCE_CREATE, source_create),
        (SOURCE_UPDATE, source_update),
        (SOURCE_VERIFY, source_verify),
        (SOURCE_DETECTED, source_detected),
        (EVIDENCE_CAPTURE, evidence_capture),
        (EVIDENCE_OBSERVE, evidence_observe),
        (EVIDENCE_PROPOSE, evidence_propose),
        (EVIDENCE_DECIDE, evidence_decide),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Quotes

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where `quote` first appears in `chars[from..to]`, by the rule of [`quote_found`] (runs of
/// whitespace match any run of whitespace; nothing else is forgiven), as a character range of
/// `chars`. None when it is not there.
pub fn quote_range(chars: &[char], from: usize, to: usize, quote: &str) -> Option<(usize, usize)> {
    let tokens: Vec<Vec<char>> = quote.split_whitespace().map(|t| t.chars().collect()).collect();
    let to = to.min(chars.len());
    if tokens.is_empty() || from >= to {
        return None;
    }
    'start: for s in from..to {
        let mut i = s;
        for (k, t) in tokens.iter().enumerate() {
            if k > 0 {
                let ws = i;
                while i < to && chars[i].is_whitespace() {
                    i += 1;
                }
                if i == ws {
                    continue 'start;
                }
            }
            if i + t.len() > to || chars[i..i + t.len()] != t[..] {
                continue 'start;
            }
            i += t.len();
        }
        return Some((s, i));
    }
    None
}

/// Is `quote` in `text`, character for character? Runs of whitespace (line breaks, double
/// spaces) count as one space on both sides; nothing else is forgiven: not case, not
/// punctuation, not ellipses.
pub fn quote_found(text: &str, quote: &str) -> bool {
    let q = squash(quote);
    !q.is_empty() && squash(text).contains(&q)
}

// ---------------------------------------------------------------------------------------------
// Source fields: checks, origins and what a citation still needs

/// Every field name, in display order.
pub const FIELD_NAMES: &[&str] = &[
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
    "handle",
];

pub(crate) fn field_value(f: &SourceFields, name: &str) -> Option<String> {
    let s = |o: &Option<String>| o.clone();
    match name {
        "title" => s(&f.title),
        "authors" => (!f.authors.is_empty()).then(|| serde_json::to_string(&f.authors).unwrap_or_default()),
        "issued" => s(&f.issued),
        "container_title" => s(&f.container_title),
        "publisher" => s(&f.publisher),
        "volume" => s(&f.volume),
        "issue" => s(&f.issue),
        "pages" => s(&f.pages),
        "doi" => s(&f.doi),
        "isbn" => s(&f.isbn),
        "url" => s(&f.url),
        "retrieved" => s(&f.retrieved),
        "edition" => s(&f.edition),
        "handle" => s(&f.handle),
        _ => None,
    }
}

pub(crate) fn label(name: &str) -> &'static str {
    match name {
        "title" => "title",
        "authors" => "author",
        "issued" => "publication date",
        "container_title" => "journal, book or site name",
        "publisher" => "publisher",
        "volume" => "volume",
        "issue" => "issue",
        "pages" => "page range",
        "doi" => "DOI",
        "isbn" => "ISBN",
        "url" => "web address",
        "retrieved" => "date retrieved",
        "edition" => "edition or version",
        "handle" => "account handle",
        _ => "field",
    }
}

/// The fields a reference of this kind needs (APA 7 core elements). Missing ones are reported,
/// never filled in.
fn required(kind: SourceKind) -> &'static [&'static str] {
    match kind {
        SourceKind::JournalArticle => &["authors", "issued", "title", "container_title", "volume"],
        SourceKind::Book => &["authors", "issued", "title", "publisher"],
        SourceKind::BookChapter => &[
            "authors",
            "issued",
            "title",
            "container_title",
            "publisher",
            "pages",
        ],
        SourceKind::Report => &["authors", "issued", "title", "publisher"],
        SourceKind::WebPage => &["authors", "issued", "title", "container_title", "url"],
        SourceKind::Image => &["authors", "issued", "title"],
        SourceKind::Personal => &[],
        // A reference work's entry is cited by its headword and the work (APA 10.3); no author
        // or date is required ("n.d." is the style's own form).
        SourceKind::DictionaryEntry | SourceKind::EncyclopediaEntry => &["title", "container_title"],
        SourceKind::SocialPost => &["handle", "issued", "title", "container_title", "url"],
        SourceKind::Other => &["authors", "issued", "title"],
    }
}

/// The fields a reference of this kind needs that `fields` lacks, in words.
pub fn missing_for(kind: SourceKind, fields: &SourceFields) -> Vec<String> {
    required(kind)
        .iter()
        .filter(|n| field_value(fields, n).is_none())
        .map(|n| label(n).to_string())
        .collect()
}

/// Trim every value, drop empties, and check the formats that have one. Returns the cleaned
/// fields or the problem in words.
pub fn clean(f: &SourceFields) -> Result<SourceFields, String> {
    fn t(o: &Option<String>, what: &str) -> Result<Option<String>, String> {
        let Some(v) = o else { return Ok(None) };
        let v = v.trim();
        if v.is_empty() {
            return Ok(None);
        }
        if v.chars().count() > MAX_FIELD || v.chars().any(|c| c.is_control()) {
            return Err(format!("The {what} is too long or contains control characters."));
        }
        Ok(Some(v.to_string()))
    }
    let mut out = SourceFields {
        title: t(&f.title, "title")?,
        authors: Vec::new(),
        issued: t(&f.issued, "publication date")?,
        container_title: t(&f.container_title, "journal, book or site name")?,
        publisher: t(&f.publisher, "publisher")?,
        volume: t(&f.volume, "volume")?,
        issue: t(&f.issue, "issue")?,
        pages: t(&f.pages, "page range")?,
        doi: t(&f.doi, "DOI")?,
        isbn: t(&f.isbn, "ISBN")?,
        url: t(&f.url, "web address")?,
        retrieved: t(&f.retrieved, "date retrieved")?,
        edition: t(&f.edition, "edition or version")?,
        handle: t(&f.handle, "account handle")?,
    };
    if let Some(h) = &out.handle {
        let h = h.trim_start_matches('@');
        if h.is_empty() || h.chars().count() > 100 || h.contains(char::is_whitespace) {
            return Err("Write the account handle as @name, without spaces.".into());
        }
        out.handle = Some(format!("@{h}"));
    }
    if f.authors.len() > MAX_AUTHORS {
        return Err(format!("A source can list at most {MAX_AUTHORS} authors."));
    }
    for a in &f.authors {
        let family = t(&Some(a.family.clone()), "author's name")?
            .ok_or("Every author needs a family name (or an organisation's name).")?;
        out.authors.push(csm::Author {
            family,
            given: t(&a.given, "author's given name")?,
        });
    }
    if let Some(d) = &out.issued {
        if !date_ok(d) {
            return Err("Write the publication date as YYYY, YYYY-MM or YYYY-MM-DD.".into());
        }
    }
    if let Some(d) = &out.retrieved {
        if !date_ok(d) || d.len() != 10 {
            return Err("Write the date retrieved as YYYY-MM-DD.".into());
        }
    }
    if let Some(doi) = &out.doi {
        out.doi = Some(
            normalize_doi(doi)
                .ok_or("That is not a DOI. A DOI starts with 10., such as 10.1080/01402390.2024.1234567.")?,
        );
    }
    if let Some(isbn) = &out.isbn {
        out.isbn = Some(
            normalize_isbn(isbn)
                .ok_or("That ISBN's check digit does not match. Check it against the book.")?,
        );
    }
    if let Some(u) = &out.url {
        if !(u.starts_with("https://") || u.starts_with("http://")) || u.contains(char::is_whitespace) {
            return Err("A web address starts with https:// or http:// and has no spaces.".into());
        }
    }
    Ok(out)
}

fn date_ok(d: &str) -> bool {
    let parts: Vec<&str> = d.split('-').collect();
    let num = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    let ranged = |s: &str, lo: u32, hi: u32| s.parse::<u32>().is_ok_and(|v| (lo..=hi).contains(&v));
    match parts.as_slice() {
        [y] => num(y, 4),
        [y, m] => num(y, 4) && num(m, 2) && ranged(m, 1, 12),
        [y, m, day] => num(y, 4) && num(m, 2) && ranged(m, 1, 12) && num(day, 2) && ranged(day, 1, 31),
        _ => false,
    }
}

/// `10.xxxx/...`, with any `https://doi.org/` or `doi:` prefix removed. None when it is not one.
pub fn normalize_doi(s: &str) -> Option<String> {
    let mut d = s.trim();
    for p in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "doi:",
        "DOI:",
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
    ok.then(|| d.to_string())
}

/// Digits only (and a final X for ISBN-10), checksum verified. None when it does not check out.
pub fn normalize_isbn(s: &str) -> Option<String> {
    let c: Vec<char> = s.chars().filter(|c| !matches!(c, '-' | ' ')).collect();
    let digit = |ch: char| ch.to_digit(10);
    match c.len() {
        10 => {
            let mut sum = 0;
            for (i, ch) in c.iter().enumerate() {
                let v = if i == 9 && (*ch == 'X' || *ch == 'x') {
                    10
                } else {
                    digit(*ch)?
                };
                sum += v * (10 - i as u32);
            }
            (sum % 11 == 0).then(|| c.iter().collect::<String>().to_uppercase())
        }
        13 => {
            let mut sum = 0;
            for (i, ch) in c.iter().enumerate() {
                sum += digit(*ch)? * if i % 2 == 0 { 1 } else { 3 };
            }
            (sum % 10 == 0).then(|| c.iter().collect())
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn view_of(
    id: Id<kinds::Source>,
    kind: SourceKind,
    fields: SourceFields,
    states: Vec<FieldState>,
    asset_id: Option<Id<kinds::SourceAsset>>,
    revision: u64,
    created_at: i64,
    updated_at: i64,
) -> SourceView {
    let missing = missing_for(kind, &fields);
    let unverified = states
        .iter()
        .filter(|s| !s.verified)
        .map(|s| label(&s.field).to_string())
        .collect();
    // A social post is always written by a user of the platform.
    let marks = if kind == SourceKind::SocialPost {
        vec![csm::SourceMark::UserGenerated]
    } else {
        Vec::new()
    };
    SourceView {
        id,
        kind,
        fields,
        field_states: states,
        asset_id,
        missing,
        unverified,
        marks,
        mark_note: None,
        revision: Revision(revision),
        created_at,
        updated_at,
    }
}

/// The new field states after a change: a field whose value changed takes `origin` and is
/// unverified; an unchanged field keeps its state; an emptied field has none.
fn next_states(
    before: &SourceFields,
    before_states: &[FieldState],
    after: &SourceFields,
    origin: FieldOrigin,
) -> Vec<FieldState> {
    FIELD_NAMES
        .iter()
        .filter_map(|n| {
            let v = field_value(after, n)?;
            let unchanged = field_value(before, n).as_deref() == Some(v.as_str());
            let kept = before_states.iter().find(|s| s.field == *n).filter(|_| unchanged);
            Some(kept.cloned().unwrap_or(FieldState {
                field: n.to_string(),
                origin,
                verified: false,
            }))
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Reading

fn source_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SourceView> {
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let id: String = r.get(0)?;
    let kind: String = r.get(1)?;
    let fields: String = r.get(2)?;
    let states: String = r.get(3)?;
    let asset: Option<String> = r.get(4)?;
    let marks: Option<String> = r.get(8)?;
    let note: Option<String> = r.get(9)?;
    let mut v = view_of(
        id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
        SourceKind::parse(&kind).ok_or_else(|| bad(1, kind.clone()))?,
        serde_json::from_str(&fields).map_err(|e| bad(2, e.to_string()))?,
        serde_json::from_str(&states).map_err(|e| bad(3, e.to_string()))?,
        asset
            .map(|a| a.parse().map_err(|e: csm::IdError| bad(4, e.to_string())))
            .transpose()?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
    );
    let stored: Vec<csm::SourceMark> = marks
        .map(|m| serde_json::from_str(&m).map_err(|e| bad(8, e.to_string())))
        .transpose()?
        .unwrap_or_default();
    for m in stored {
        if !v.marks.contains(&m) {
            v.marks.push(m);
        }
    }
    v.mark_note = note;
    Ok(v)
}

const SOURCE_COLS: &str =
    "s.id, s.kind, s.fields, s.field_states, s.asset_id, s.revision, s.created_at, s.updated_at,
    m.marks, m.note";
const SOURCE_FROM: &str = "sources s LEFT JOIN source_marks m ON m.source_id = s.id";

/// Project migration: source cautions, and OCR quotations checked against the picture (ADR-0053).
pub const FOLLOWUPS_V1: Migration = Migration {
    version: 29,
    name: "source_marks_and_ocr_checks",
    sql: "
        CREATE TABLE source_marks (
            source_id  TEXT PRIMARY KEY REFERENCES sources (id),
            marks      TEXT NOT NULL,
            note       TEXT,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE evidence_ocr (
            evidence_id  TEXT PRIMARY KEY REFERENCES evidence (id),
            confirmed    TEXT CHECK (confirmed IN ('matches','differs')),
            confirmed_at INTEGER,
            note         TEXT
        );
    ",
};

pub fn sources(conn: &Connection) -> rusqlite::Result<Vec<SourceView>> {
    let mut st = conn.prepare(&format!(
        "SELECT {SOURCE_COLS} FROM {SOURCE_FROM}
         WHERE NOT EXISTS (SELECT 1 FROM source_merges sm WHERE sm.merged_id = s.id)
         ORDER BY s.created_at, s.id"
    ))?;
    let rows = st.query_map([], source_row)?;
    rows.collect()
}

/// Every source's cautions (user-generated, contested), by source id; sources without any are
/// left out.
pub fn marks_by_source(
    conn: &Connection,
) -> rusqlite::Result<std::collections::HashMap<String, Vec<csm::SourceMark>>> {
    Ok(sources(conn)?
        .into_iter()
        .filter(|s| !s.marks.is_empty())
        .map(|s| (s.id.to_string(), s.marks))
        .collect())
}

/// "user-generated, contested", for reports.
pub fn marks_words(marks: &[csm::SourceMark]) -> String {
    marks.iter().map(|m| m.words()).collect::<Vec<_>>().join(", ")
}

pub fn source(conn: &Connection, id: Id<kinds::Source>) -> rusqlite::Result<Option<SourceView>> {
    conn.query_row(
        &format!("SELECT {SOURCE_COLS} FROM {SOURCE_FROM} WHERE s.id = ?1"),
        [id.to_string()],
        source_row,
    )
    .optional()
}

const EVIDENCE_COLS: &str =
    "e.id, e.kind, e.text, e.asset_id, e.source_id, e.line_start, e.line_end, e.char_start,
    e.char_end, e.page, e.quote_check, e.note, e.author, e.state, e.reason, e.revision, e.created_at,
    o.evidence_id, o.confirmed";
const EVIDENCE_FROM: &str = "evidence e LEFT JOIN evidence_ocr o ON o.evidence_id = e.id";

fn evidence_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EvidenceView> {
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let id: String = r.get(0)?;
    let kind: String = r.get(1)?;
    let asset: Option<String> = r.get(3)?;
    let source: Option<String> = r.get(4)?;
    let line_start: Option<u32> = r.get(5)?;
    let check: Option<String> = r.get(10)?;
    let author: String = r.get(12)?;
    let state: String = r.get(13)?;
    let locator = match line_start {
        Some(line_start) => Some(TextLocator {
            line_start,
            line_end: r.get(6)?,
            char_start: r.get(7)?,
            char_end: r.get(8)?,
            page: r.get(9)?,
        }),
        None => None,
    };
    Ok(EvidenceView {
        id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
        kind: EvidenceKind::parse(&kind).ok_or_else(|| bad(1, kind.clone()))?,
        text: r.get(2)?,
        asset_id: asset
            .map(|a| a.parse().map_err(|e: csm::IdError| bad(3, e.to_string())))
            .transpose()?,
        source_id: source
            .map(|a| a.parse().map_err(|e: csm::IdError| bad(4, e.to_string())))
            .transpose()?,
        locator,
        quote_check: check.map(|c| {
            if c == "found" {
                QuoteCheck::Found
            } else {
                QuoteCheck::NotFound
            }
        }),
        note: r.get(11)?,
        author: serde_json::from_str(&author).map_err(|e| bad(12, e.to_string()))?,
        state: EvidenceState::parse(&state).ok_or_else(|| bad(13, state.clone()))?,
        reason: r.get(14)?,
        revision: Revision(r.get(15)?),
        created_at: r.get(16)?,
        ocr: match (
            r.get::<_, Option<String>>(17)?,
            r.get::<_, Option<String>>(18)?.as_deref(),
        ) {
            (None, _) => None,
            (Some(_), Some("matches")) => Some(csm::OcrCheck::Matches),
            (Some(_), Some("differs")) => Some(csm::OcrCheck::Differs),
            (Some(_), _) => Some(csm::OcrCheck::Unconfirmed),
        },
    })
}

/// All evidence, oldest first; `state` narrows it (e.g. the proposals waiting for the student).
pub fn evidence(conn: &Connection, state: Option<EvidenceState>) -> rusqlite::Result<Vec<EvidenceView>> {
    let mut st = conn.prepare(&format!(
        "SELECT {EVIDENCE_COLS} FROM {EVIDENCE_FROM} WHERE ?1 IS NULL OR e.state = ?1 ORDER BY e.created_at, e.id"
    ))?;
    let rows = st.query_map([state.map(|s| s.as_str())], evidence_row)?;
    rows.collect()
}

pub fn evidence_item(conn: &Connection, id: Id<kinds::Evidence>) -> rusqlite::Result<Option<EvidenceView>> {
    conn.query_row(
        &format!("SELECT {EVIDENCE_COLS} FROM {EVIDENCE_FROM} WHERE e.id = ?1"),
        [id.to_string()],
        evidence_row,
    )
    .optional()
}

/// `source.history {source_id}`: every recorded change to a source, from the record (the hash
/// chain), oldest first: what each field was before and after, and its check.
pub fn history(conn: &Connection, id: Id<kinds::Source>) -> rusqlite::Result<Vec<csm::SourceChange>> {
    let mut st = conn.prepare(
        "SELECT at, event_type, actor, payload FROM audit
         WHERE record_id = ?1 AND event_type LIKE 'source.%' ORDER BY seq",
    )?;
    let rows = st
        .query_map([id.to_string()], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut out = Vec::new();
    let mut before: Option<SourceView> = None;
    for (at, event, actor, payload) in rows {
        let Ok(after) = serde_json::from_str::<SourceView>(&payload) else {
            continue;
        };
        let actor = serde_json::from_str::<Value>(&actor)
            .ok()
            .and_then(|a| a.get("type").and_then(|t| t.as_str()).map(str::to_string))
            .unwrap_or_else(|| "unknown".into());
        let state = |v: Option<&SourceView>, n: &str| {
            v.and_then(|v| v.field_states.iter().find(|s| s.field == n).cloned())
        };
        let changes = FIELD_NAMES
            .iter()
            .filter_map(|n| {
                let b = before.as_ref().and_then(|v| field_value(&v.fields, n));
                let a = field_value(&after.fields, n);
                let (sb, sa) = (state(before.as_ref(), n), state(Some(&after), n));
                let vb = sb.as_ref().is_some_and(|s| s.verified);
                let va = sa.as_ref().is_some_and(|s| s.verified);
                (b != a || vb != va).then(|| csm::FieldChange {
                    field: n.to_string(),
                    before: b,
                    after: a,
                    verified_before: vb,
                    verified_after: va,
                    origin_after: sa.map(|s| s.origin),
                })
            })
            .collect();
        out.push(csm::SourceChange {
            at,
            event,
            actor,
            changes,
            kind_before: before.as_ref().map(|v| v.kind),
            kind_after: Some(after.kind),
        });
        before = Some(after);
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Handlers: sources

fn decode<T: serde::de::DeserializeOwned>(
    ctx: &HandlerCtx<'_>,
    v: &Value,
    what: &str,
) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            &format!("{what} was not understood. Nothing was changed."),
        )
    })
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "research store write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn target<K: csm::RecordKind>(ctx: &HandlerCtx<'_>) -> Result<(Id<K>, Revision), ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which record this is for and the revision you saw."))?;
    let id = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That record is not of the right kind."))?;
    let rev = t
        .expected_revision
        .ok_or_else(|| invalid(ctx, "Say the revision you saw."))?;
    Ok((id, rev))
}

fn asset_exists(ctx: &HandlerCtx<'_>, id: Id<kinds::SourceAsset>) -> Result<(), ErrorEnvelope> {
    crate::assets::get(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .map(|_| ())
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That file is not in this project. Nothing was changed.",
            )
        })
}

pub(crate) fn emit_source(
    ctx: &mut HandlerCtx<'_>,
    event: &str,
    v: &SourceView,
) -> Result<Value, ErrorEnvelope> {
    let body = serde_json::to_value(v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(event, Some(v.id.to_string()), Some(v.revision), body.clone());
    Ok(body)
}

pub(crate) fn write_source(ctx: &HandlerCtx<'_>, v: &SourceView, insert: bool) -> Result<(), ErrorEnvelope> {
    let fields =
        serde_json::to_string(&v.fields).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let states = serde_json::to_string(&v.field_states)
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let r = if insert {
        ctx.tx().execute(
            "INSERT INTO sources (id, kind, fields, field_states, asset_id, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                v.id.to_string(),
                v.kind.as_str(),
                fields,
                states,
                v.asset_id.map(|a| a.to_string()),
                v.revision.0,
                v.created_at
            ],
        )
    } else {
        ctx.tx().execute(
            "UPDATE sources SET kind = ?2, fields = ?3, field_states = ?4, revision = ?5, updated_at = ?6
             WHERE id = ?1 AND revision = ?5 - 1",
            params![
                v.id.to_string(),
                v.kind.as_str(),
                fields,
                states,
                v.revision.0,
                v.updated_at
            ],
        )
    };
    match r {
        Ok(1) => Ok(()),
        Ok(_) => Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This source changed since you opened it. Nothing was changed; reload to see the latest.",
        )),
        Err(e) => Err(storage(ctx, e)),
    }
}

fn current_source(
    ctx: &HandlerCtx<'_>,
    id: Id<kinds::Source>,
    seen: Revision,
) -> Result<SourceView, ErrorEnvelope> {
    let s = source(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That source does not exist. Nothing was changed.",
            )
        })?;
    if s.revision != seen {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This source changed since you opened it. Nothing was changed; reload to see the latest.",
        ));
    }
    Ok(s)
}

/// Fields the student took from Folio's detection in the file: the core detects them again and
/// records them as from the file (unverified) only when the value is exactly what the file
/// gives. A value the student kept unchanged keeps its earlier origin and check.
fn from_file(
    ctx: &HandlerCtx<'_>,
    asset: Option<Id<kinds::SourceAsset>>,
    names: &[String],
    fields: &SourceFields,
    before: &SourceFields,
    states: &mut [FieldState],
) -> Result<(), ErrorEnvelope> {
    if names.is_empty() {
        return Ok(());
    }
    let asset = asset.ok_or_else(|| invalid(ctx, "This source has no file to take details from."))?;
    let found = crate::sourcedetails::detect(ctx.tx(), asset)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| invalid(ctx, "That file is not in this project."))?;
    for n in names {
        if !crate::sourcedetails::matches_detected(&found, n, fields) {
            return Err(invalid(
                ctx,
                &format!(
                    "The {} given is not what Folio found in the file. Save it as typed instead.",
                    label(n)
                ),
            ));
        }
        if field_value(before, n) == field_value(fields, n) {
            continue;
        }
        if let Some(s) = states.iter_mut().find(|s| &s.field == n) {
            s.origin = FieldOrigin::File;
            s.verified = false;
        }
    }
    Ok(())
}

fn source_create(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CreateSource = decode(ctx, payload, "The new source")?;
    let fields = clean(&p.fields).map_err(|w| invalid(ctx, &w))?;
    if let Some(a) = p.asset_id {
        asset_exists(ctx, a)?;
    }
    let now = csm::now_ms();
    // What the student types is recorded as typed; Folio's own detections arrive separately.
    let mut states = next_states(&SourceFields::default(), &[], &fields, FieldOrigin::Typed);
    from_file(
        ctx,
        p.asset_id,
        &p.from_file,
        &fields,
        &SourceFields::default(),
        &mut states,
    )?;
    if let Some(r) = &p.from_reference {
        asset_exists(ctx, r.asset_id)?;
        let entry = crate::sourcedetails::reference(ctx.tx(), r.asset_id, r.index)
            .map_err(|e| storage(ctx, e))?
            .ok_or_else(|| invalid(ctx, "That entry is not in the reference file."))?;
        // Values exactly as the entry gives them are from the file; anything changed is typed.
        for n in crate::sourcedetails::matching_reference_fields(&entry, &fields) {
            if let Some(s) = states.iter_mut().find(|s| s.field == n) {
                s.origin = FieldOrigin::File;
                s.verified = false;
            }
        }
    }
    let v = view_of(Id::new(), p.kind, fields, states, p.asset_id, 1, now, now);
    write_source(ctx, &v, true)?;
    emit_source(ctx, "source.created", &v)
}

fn source_update(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: UpdateSource = decode(ctx, payload, "The change to this source")?;
    let fields = clean(&p.fields).map_err(|w| invalid(ctx, &w))?;
    let (id, seen) = target::<kinds::Source>(ctx)?;
    let cur = current_source(ctx, id, seen)?;
    // A verified value changes only after the student takes the check back (`source.verify`
    // with `verified: false`), so both steps stand in the record.
    for st in cur.field_states.iter().filter(|s| s.verified) {
        if field_value(&cur.fields, &st.field) != field_value(&fields, &st.field) {
            return Err(invalid(
                ctx,
                &format!(
                    "The {} is verified. Take back the check first (Un-verify), then change it; both steps are kept in the record.",
                    label(&st.field)
                ),
            ));
        }
    }
    let mut states = next_states(&cur.fields, &cur.field_states, &fields, FieldOrigin::Typed);
    from_file(ctx, cur.asset_id, &p.from_file, &fields, &cur.fields, &mut states)?;
    let v = view_of(
        id,
        p.kind,
        fields,
        states,
        cur.asset_id,
        seen.0 + 1,
        cur.created_at,
        csm::now_ms(),
    );
    write_source(ctx, &v, false)?;
    emit_source(ctx, "source.updated", &v)
}

fn source_verify(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: VerifyFields = decode(ctx, payload, "Which fields to check")?;
    let (id, seen) = target::<kinds::Source>(ctx)?;
    let cur = current_source(ctx, id, seen)?;
    if p.fields.is_empty() {
        return Err(invalid(ctx, "Name at least one field."));
    }
    let mut states = cur.field_states.clone();
    for f in &p.fields {
        let s = states
            .iter_mut()
            .find(|s| &s.field == f)
            .ok_or_else(|| invalid(ctx, "Only a field with a value can be checked."))?;
        s.verified = p.verified;
    }
    let v = view_of(
        id,
        cur.kind,
        cur.fields,
        states,
        cur.asset_id,
        seen.0 + 1,
        cur.created_at,
        csm::now_ms(),
    );
    write_source(ctx, &v, false)?;
    emit_source(ctx, "source.verified", &v)
}

/// The student's cautions on a source (replacing any before), with their reason. Recorded; the
/// source's own fields and revision are untouched.
fn source_mark(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::MarkSource = decode(ctx, payload, "Which marks")?;
    let (id, seen) = target::<kinds::Source>(ctx)?;
    current_source(ctx, id, seen)?;
    let mut marks = p.marks.clone();
    marks.dedup();
    if marks.len() > 2 {
        return Err(invalid(ctx, "A source has at most two marks."));
    }
    let note = p
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_string);
    if note
        .as_ref()
        .is_some_and(|n| n.chars().count() > 1_000 || n.chars().any(char::is_control))
    {
        return Err(invalid(ctx, "Keep the reason under 1,000 characters."));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO source_marks (source_id, marks, note, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (source_id) DO UPDATE SET marks = excluded.marks, note = excluded.note, updated_at = excluded.updated_at",
            rusqlite::params![
                id.to_string(),
                serde_json::to_string(&marks).unwrap_or_else(|_| "[]".into()),
                note,
                now
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    let v = source(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That source does not exist. Nothing was changed.",
            )
        })?;
    ctx.emit(
        "source.marked",
        Some(id.to_string()),
        Some(v.revision),
        json!({ "source_id": id, "marks": marks, "note": v.mark_note }),
    );
    serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

/// Folio's own detections: fill only empty fields, never overwrite, never mark verified.
fn source_detected(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DetectedFields = decode(ctx, payload, "The detected details")?;
    if !matches!(p.origin, FieldOrigin::File | FieldOrigin::Fetched) {
        return Err(invalid(
            ctx,
            "Detected details come from the file or from a lookup.",
        ));
    }
    let found = clean(&p.fields).map_err(|w| invalid(ctx, &w))?;
    let (id, seen) = target::<kinds::Source>(ctx)?;
    let cur = current_source(ctx, id, seen)?;
    let mut merged = cur.fields.clone();
    let fill = |into: &mut Option<String>, from: &Option<String>| {
        if into.is_none() {
            into.clone_from(from);
        }
    };
    fill(&mut merged.title, &found.title);
    if merged.authors.is_empty() {
        merged.authors.clone_from(&found.authors);
    }
    fill(&mut merged.issued, &found.issued);
    fill(&mut merged.container_title, &found.container_title);
    fill(&mut merged.publisher, &found.publisher);
    fill(&mut merged.volume, &found.volume);
    fill(&mut merged.issue, &found.issue);
    fill(&mut merged.pages, &found.pages);
    fill(&mut merged.doi, &found.doi);
    fill(&mut merged.isbn, &found.isbn);
    fill(&mut merged.url, &found.url);
    fill(&mut merged.retrieved, &found.retrieved);
    fill(&mut merged.edition, &found.edition);
    fill(&mut merged.handle, &found.handle);
    let states = next_states(&cur.fields, &cur.field_states, &merged, p.origin);
    let v = view_of(
        id,
        cur.kind,
        merged,
        states,
        cur.asset_id,
        seen.0 + 1,
        cur.created_at,
        csm::now_ms(),
    );
    write_source(ctx, &v, false)?;
    emit_source(ctx, "source.detected", &v)
}

// ---------------------------------------------------------------------------------------------
// Handlers: evidence

struct NewEvidence {
    kind: EvidenceKind,
    text: String,
    asset_id: Option<Id<kinds::SourceAsset>>,
    locator: Option<TextLocator>,
    check: Option<QuoteCheck>,
    note: Option<String>,
    author: EvidenceAuthor,
    state: EvidenceState,
}

fn note_ok(ctx: &HandlerCtx<'_>, n: &Option<String>) -> Result<Option<String>, ErrorEnvelope> {
    let Some(n) = n.as_deref().map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if n.chars().count() > MAX_NOTE {
        return Err(invalid(ctx, "That note is too long."));
    }
    Ok(Some(n.to_string()))
}

fn insert_evidence(ctx: &mut HandlerCtx<'_>, e: NewEvidence) -> Result<Value, ErrorEnvelope> {
    let id: Id<kinds::Evidence> = Id::new();
    let now = csm::now_ms();
    let source_id: Option<String> = match e.asset_id {
        Some(a) => ctx
            .tx()
            .query_row(crate::sourcemgr::SOURCE_OF_ASSET, [a.to_string()], |r| r.get(0))
            .optional()
            .map_err(|er| storage(ctx, er))?,
        None => None,
    };
    let author =
        serde_json::to_string(&e.author).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let l = e.locator;
    ctx.tx()
        .execute(
            "INSERT INTO evidence (id, kind, text, asset_id, source_id, line_start, line_end, char_start, char_end,
                 page, quote_check, note, author, state, revision, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, 1, ?15, ?15)",
            params![
                id.to_string(),
                e.kind.as_str(),
                e.text,
                e.asset_id.map(|a| a.to_string()),
                source_id,
                l.map(|l| l.line_start),
                l.map(|l| l.line_end),
                l.map(|l| l.char_start),
                l.map(|l| l.char_end),
                l.and_then(|l| l.page),
                e.check.map(|c| if c == QuoteCheck::Found { "found" } else { "not_found" }),
                e.note,
                author,
                e.state.as_str(),
                now
            ],
        )
        .map_err(|er| storage(ctx, er))?;
    let v = evidence_item(ctx.tx(), id)
        .map_err(|er| storage(ctx, er))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "evidence vanished"))?;
    let body = serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let event = if v.state == EvidenceState::Proposed {
        "evidence.proposed"
    } else {
        "evidence.captured"
    };
    ctx.emit(event, Some(id.to_string()), Some(v.revision), body.clone());
    Ok(body)
}

/// The asset's extracted text and its segments, or a refusal in words.
fn asset_text(
    ctx: &HandlerCtx<'_>,
    id: Id<kinds::SourceAsset>,
) -> Result<(String, Vec<csm::TextSegment>), ErrorEnvelope> {
    let t = crate::assets::text(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That file is not in this project. Nothing was changed.",
            )
        })?;
    if t.segments.is_empty() {
        return Err(invalid(
            ctx,
            "This file's text has not been read yet, so nothing can be taken from it.",
        ));
    }
    Ok((t.text, t.segments))
}

pub(crate) fn evidence_capture(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CaptureEvidence = decode(ctx, payload, "The passage to save")?;
    if p.kind == EvidenceKind::Observation {
        return Err(invalid(
            ctx,
            "An observation of your own rests on no file; add it as an observation.",
        ));
    }
    let (text, segments) = asset_text(ctx, p.asset_id)?;
    if p.char_end <= p.char_start {
        return Err(invalid(ctx, "Select some text first."));
    }
    // A passage never spans pages or segments, so its place in the original is exact.
    let seg = segments
        .iter()
        .find(|s| s.locator.char_start <= p.char_start && p.char_end <= s.locator.char_end)
        .ok_or_else(|| invalid(ctx, "A passage must sit within one page of its source."))?;
    let chars: Vec<char> = text.chars().collect();
    if p.char_end as usize > chars.len() {
        return Err(invalid(ctx, "That passage is outside the file's text."));
    }
    let words: String = chars[p.char_start as usize..p.char_end as usize].iter().collect();
    if words.trim().is_empty() || words.chars().count() > MAX_EVIDENCE {
        return Err(invalid(
            ctx,
            "Select a passage of text (at most 20,000 characters).",
        ));
    }
    let before: String = chars[seg.locator.char_start as usize..p.char_start as usize]
        .iter()
        .collect();
    let inside_lines = words.matches('\n').count() as u32;
    let line_start = seg.locator.line_start + before.matches('\n').count() as u32;
    let locator = TextLocator {
        line_start,
        line_end: line_start + inside_lines,
        char_start: p.char_start,
        char_end: p.char_end,
        page: seg.locator.page,
    };
    let note = note_ok(ctx, &p.note)?;
    let ocr = read_by_ocr(ctx.tx(), p.asset_id, locator.page).map_err(|e| storage(ctx, e))?;
    let mut v = insert_evidence(
        ctx,
        NewEvidence {
            kind: p.kind,
            text: words,
            asset_id: Some(p.asset_id),
            locator: Some(locator),
            check: Some(QuoteCheck::Found),
            note,
            author: EvidenceAuthor::Student,
            state: EvidenceState::Accepted,
        },
    )?;
    // Words cut from OCR text are found in what OCR read, not yet in the picture itself.
    if ocr {
        if let Some(id) = v["id"].as_str() {
            ctx.tx()
                .execute("INSERT INTO evidence_ocr (evidence_id) VALUES (?1)", [id])
                .map_err(|e| storage(ctx, e))?;
        }
        v["ocr"] = json!("unconfirmed");
    }
    Ok(v)
}

/// Was this page of this file read by OCR (a picture, a scan, or an OCR page of a mixed PDF)?
pub fn read_by_ocr(
    conn: &Connection,
    asset: Id<kinds::SourceAsset>,
    page: Option<u32>,
) -> rusqlite::Result<bool> {
    let origin: Option<String> = conn
        .query_row(
            "SELECT text_origin FROM assets WHERE id = ?1",
            [asset.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    if origin.as_deref() == Some("ocr") {
        return Ok(true);
    }
    Ok(match page {
        Some(p) => crate::annotations::ocr_pages(conn, asset)?.contains(&p),
        None => false,
    })
}

/// The student compared OCR'd words with the picture: recorded, with whether they match.
fn evidence_confirm_ocr(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::ConfirmOcr = decode(ctx, payload, "Whether the words match the picture")?;
    let (id, seen) = target::<kinds::Evidence>(ctx)?;
    let e = evidence_item(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That evidence does not exist. Nothing was changed.",
            )
        })?;
    if e.revision != seen {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This evidence changed since you looked. Nothing was changed.",
        ));
    }
    if e.ocr.is_none() {
        return Err(invalid(
            ctx,
            "These words were not read by OCR; there is nothing to compare.",
        ));
    }
    let note = note_ok(ctx, &p.note)?;
    let state = if p.matches { "matches" } else { "differs" };
    ctx.tx()
        .execute(
            "UPDATE evidence_ocr SET confirmed = ?2, confirmed_at = ?3, note = ?4 WHERE evidence_id = ?1",
            rusqlite::params![id.to_string(), state, csm::now_ms(), note],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "evidence.ocr_confirmed",
        Some(id.to_string()),
        Some(e.revision),
        json!({ "evidence_id": id, "matches": p.matches, "note": note }),
    );
    let v = evidence_item(ctx.tx(), id).map_err(|e| storage(ctx, e))?;
    serde_json::to_value(v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

fn evidence_observe(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: AddObservation = decode(ctx, payload, "Your observation")?;
    let text = p.text.trim().to_string();
    if text.is_empty() || text.chars().count() > MAX_EVIDENCE {
        return Err(invalid(ctx, "Write the observation (at most 20,000 characters)."));
    }
    let note = note_ok(ctx, &p.note)?;
    insert_evidence(
        ctx,
        NewEvidence {
            kind: EvidenceKind::Observation,
            text,
            asset_id: None,
            locator: None,
            check: None,
            note,
            author: EvidenceAuthor::Student,
            state: EvidenceState::Accepted,
        },
    )
}

fn evidence_propose(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ProposeEvidence = decode(ctx, payload, "The proposed evidence")?;
    // The assistant proposes inside a session; Folio itself proposes a passage the student
    // selected in their browser (Folio Capture). Either way it waits for the student.
    let author = match ctx.actor().clone() {
        csm::Actor::Assistant { session_id } => EvidenceAuthor::Assistant { session_id },
        csm::Actor::System => EvidenceAuthor::Capture,
        _ => {
            return Err(ctx.error(
                ErrorCode::AuthDenied,
                "Only the assistant or Folio Capture proposes evidence.",
            ))
        }
    };
    if p.kind == EvidenceKind::Observation {
        return Err(invalid(
            ctx,
            "The assistant cannot propose an observation of yours.",
        ));
    }
    let words = p.text.trim().to_string();
    if words.is_empty() || words.chars().count() > MAX_EVIDENCE {
        return Err(invalid(ctx, "The proposed words are empty or too long."));
    }
    let (text, segments) = asset_text(ctx, p.asset_id)?;
    // Folio looks for the words itself; the assistant's idea of where they are is not trusted.
    // The place is narrowed from the segment to the words themselves (first occurrence), so the
    // locator names exactly what was quoted.
    let chars: Vec<char> = text.chars().collect();
    let place: Option<TextLocator> = segments.iter().find(|s| quote_found(&s.text, &words)).map(|s| {
        let l = s.locator;
        match quote_range(&chars, l.char_start as usize, l.char_end as usize, &words) {
            Some((a, b)) => {
                let before = chars[l.char_start as usize..a]
                    .iter()
                    .filter(|c| **c == '\n')
                    .count() as u32;
                let inside = chars[a..b].iter().filter(|c| **c == '\n').count() as u32;
                TextLocator {
                    line_start: l.line_start + before,
                    line_end: l.line_start + before + inside,
                    char_start: a as u32,
                    char_end: b as u32,
                    page: l.page,
                }
            }
            None => l,
        }
    });
    let note = note_ok(ctx, &p.note)?;
    insert_evidence(
        ctx,
        NewEvidence {
            kind: p.kind,
            text: words,
            asset_id: Some(p.asset_id),
            locator: place,
            check: Some(if place.is_some() {
                QuoteCheck::Found
            } else {
                QuoteCheck::NotFound
            }),
            note,
            author,
            state: EvidenceState::Proposed,
        },
    )
}

fn evidence_decide(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: DecideEvidence = decode(ctx, payload, "Your decision")?;
    let (id, seen) = target::<kinds::Evidence>(ctx)?;
    let cur = evidence_item(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That evidence does not exist. Nothing was changed.",
            )
        })?;
    if cur.revision != seen {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This evidence changed since you opened it. Nothing was changed.",
        ));
    }
    if cur.state != EvidenceState::Proposed {
        return Err(invalid(ctx, "This evidence has already been decided."));
    }
    let reason = note_ok(ctx, &p.reason)?;
    let to = if p.accept {
        if cur.quote_check == Some(QuoteCheck::NotFound) {
            return Err(invalid(
                ctx,
                "These words are not in the source, so they cannot be accepted. Reject them, or select the real passage yourself.",
            ));
        }
        EvidenceState::Accepted
    } else {
        if reason.is_none() {
            return Err(invalid(ctx, "Say briefly why you are rejecting it."));
        }
        EvidenceState::Rejected
    };
    let n = ctx
        .tx()
        .execute(
            "UPDATE evidence SET state = ?2, reason = ?3, revision = revision + 1, updated_at = ?4
             WHERE id = ?1 AND revision = ?5",
            params![id.to_string(), to.as_str(), reason, csm::now_ms(), seen.0],
        )
        .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This evidence changed. Nothing was changed.",
        ));
    }
    let v = evidence_item(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "evidence vanished"))?;
    let body = serde_json::to_value(&v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    let event = if p.accept {
        "evidence.accepted"
    } else {
        "evidence.rejected"
    };
    ctx.emit(event, Some(id.to_string()), Some(v.revision), body.clone());
    Ok(json!(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_forgive_only_whitespace() {
        assert!(quote_found(
            "The engineer  who sets\nthe threshold",
            "engineer who sets the"
        ));
        assert!(!quote_found("The engineer who sets", "Engineer who sets"));
        assert!(!quote_found("The engineer who sets", "engineer…sets"));
        assert!(!quote_found("anything", "   "));
    }

    #[test]
    fn dois_and_isbns_are_checked_not_guessed() {
        assert_eq!(
            normalize_doi("https://doi.org/10.1080/01402390.2024.12").as_deref(),
            Some("10.1080/01402390.2024.12")
        );
        assert_eq!(
            normalize_doi("doi: 10.1000/xyz123").as_deref(),
            Some("10.1000/xyz123")
        );
        assert!(normalize_doi("11.1080/abc").is_none());
        assert!(normalize_doi("10.12/abc").is_none());
        assert!(normalize_doi("10.1080/").is_none());
        assert_eq!(
            normalize_isbn("978-0-306-40615-7").as_deref(),
            Some("9780306406157")
        );
        assert!(normalize_isbn("978-0-306-40615-8").is_none());
        assert_eq!(normalize_isbn("0-306-40615-2").as_deref(), Some("0306406152"));
        assert_eq!(normalize_isbn("0-8044-2957-x").as_deref(), Some("080442957X"));
    }

    #[test]
    fn dates_take_three_precisions() {
        for ok in ["2024", "2024-03", "2024-03-07"] {
            assert!(date_ok(ok), "{ok}");
        }
        for bad in [
            "24",
            "2024-13",
            "2024-3",
            "2024-03-32",
            "March 2024",
            "2024-03-07-01",
        ] {
            assert!(!date_ok(bad), "{bad}");
        }
    }
}

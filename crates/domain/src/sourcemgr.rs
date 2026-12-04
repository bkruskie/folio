//! `sourcemgr` domain module (ADR-0067): the Source Manager's table, likely duplicates and the
//! student's merges; highlight meanings; the reading summary per source and the research
//! timeline.
//!
//! * **Offered, never automatic.** Folio finds sources that look like the same work (same DOI,
//!   same ISBN, or a very similar title by the same first author) and lists them with the reason.
//!   Only the student merges (`source.merge`). A merge keeps both records: the merged source stays
//!   in the project, marked as merged into the other, and both records' histories stand in the
//!   hash-chained record. Evidence, citations in papers (each changed paper gets a new version),
//!   figure credits and concepts are re-pointed to the kept source, and the counts are recorded.
//! * **Counts and dates of recorded actions.** The reading summary and the timeline count what
//!   was recorded (a source opened, a page viewed, a highlight, a note, evidence taken) and say
//!   when. Time with a source open is never presented as time spent reading.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use cite::Source;
use csm::{
    kinds, CheckStep, CitationStyle, ErrorCode, ErrorEnvelope, EvidenceKind, FedItem, FieldState,
    HighlightColour, HighlightMeaning, Id, KindCount, LikelyDuplicate, ManagedSource, MeaningCount,
    MergeCounts, MergeSources, MergedSource, ReadingSummary, ResearchMoment, ResearchTimeline,
    SetHighlightMeanings, SourceFields, SourceManagerView, SourceUsePlace, SourceView, StepStatus,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const SOURCE_MERGE: &str = "source.merge";
pub const MEANINGS_SET: &str = "highlight.meanings.set";

/// The source a file belongs to, following a merge (the kept source, not the merged one).
pub const SOURCE_OF_ASSET: &str =
    "SELECT COALESCE((SELECT m.into_id FROM source_merges m WHERE m.merged_id = s.id), s.id)
     FROM sources s WHERE s.asset_id = ?1 ORDER BY s.created_at LIMIT 1";

/// Longest highlight meaning name, and merge reason.
const MAX_MEANING: usize = 40;
const MAX_REASON: usize = 500;
/// Most moments in one timeline (the newest are kept).
pub const TIMELINE_LIMIT: usize = 2_000;

/// Project migration: a fifth highlight colour (the highlights table is rebuilt to widen its
/// colour check, with the same triggers), the project's highlight meanings, source merges and
/// citation-style changes.
pub const SOURCE_MANAGER_V1: Migration = Migration {
    version: 37,
    name: "source_manager",
    sql: "
        CREATE TABLE highlights_v2 (
            id          TEXT PRIMARY KEY,
            asset_id    TEXT NOT NULL REFERENCES assets (id),
            page        INTEGER CHECK (page IS NULL OR page > 0),
            line_start  INTEGER NOT NULL,
            line_end    INTEGER NOT NULL,
            char_start  INTEGER NOT NULL CHECK (char_start >= 0),
            char_end    INTEGER NOT NULL CHECK (char_end > char_start),
            text        TEXT NOT NULL,
            colour      TEXT NOT NULL CHECK (colour IN ('gold', 'sage', 'sky', 'rose', 'lilac')),
            evidence_id TEXT REFERENCES evidence (id),
            removed_at  INTEGER,
            revision    INTEGER NOT NULL CHECK (revision > 0),
            created_at  INTEGER NOT NULL,
            updated_at  INTEGER NOT NULL
        );
        INSERT INTO highlights_v2 SELECT id, asset_id, page, line_start, line_end, char_start, char_end, text,
            colour, evidence_id, removed_at, revision, created_at, updated_at FROM highlights;
        DROP TABLE highlights;
        ALTER TABLE highlights_v2 RENAME TO highlights;
        CREATE INDEX highlights_asset ON highlights (asset_id, char_start);
        CREATE TRIGGER highlights_place_fixed
            BEFORE UPDATE OF id, asset_id, page, line_start, line_end, char_start, char_end, text ON highlights
            BEGIN SELECT RAISE(ABORT, 'a highlight''s place and words never change'); END;
        CREATE TRIGGER highlights_never_deleted BEFORE DELETE ON highlights
            BEGIN SELECT RAISE(ABORT, 'highlights are kept; remove hides them'); END;
        CREATE TRIGGER highlights_removed_stays BEFORE UPDATE OF removed_at ON highlights
            WHEN OLD.removed_at IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a removed highlight stays removed'); END;
        CREATE TRIGGER highlights_evidence_once BEFORE UPDATE OF evidence_id ON highlights
            WHEN OLD.evidence_id IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a highlight becomes evidence once'); END;

        CREATE TABLE highlight_meanings (
            colour     TEXT PRIMARY KEY CHECK (colour IN ('gold', 'sage', 'sky', 'rose', 'lilac')),
            name       TEXT NOT NULL,
            updated_at INTEGER NOT NULL
        );

        CREATE TABLE source_merges (
            merged_id     TEXT PRIMARY KEY REFERENCES sources (id),
            into_id       TEXT NOT NULL REFERENCES sources (id),
            at            INTEGER NOT NULL,
            reason        TEXT,
            merged_fields TEXT NOT NULL,
            merged_asset  TEXT,
            moved         TEXT NOT NULL,
            CHECK (merged_id <> into_id)
        );
        CREATE TRIGGER source_merges_kept BEFORE DELETE ON source_merges
            BEGIN SELECT RAISE(ABORT, 'a merge is kept in the record'); END;
        -- Only the kept source may move on (when it is itself merged later); the rest is fixed.
        CREATE TRIGGER source_merges_fixed
            BEFORE UPDATE OF merged_id, at, reason, merged_fields, merged_asset, moved ON source_merges
            BEGIN SELECT RAISE(ABORT, 'a merge is kept as it was'); END;

        CREATE TABLE style_changes (
            seq         INTEGER PRIMARY KEY AUTOINCREMENT,
            document_id TEXT NOT NULL REFERENCES documents (id),
            from_style  TEXT NOT NULL,
            to_style    TEXT NOT NULL,
            changed     INTEGER NOT NULL CHECK (changed >= 0),
            at          INTEGER NOT NULL
        );
        CREATE TRIGGER style_changes_kept BEFORE DELETE ON style_changes
            BEGIN SELECT RAISE(ABORT, 'style changes are kept'); END;
        CREATE TRIGGER style_changes_fixed BEFORE UPDATE ON style_changes
            BEGIN SELECT RAISE(ABORT, 'style changes are kept as they were'); END;
    ",
};

/// Only the student merges sources and names highlight meanings.
pub fn grant(policy: &mut Policy) {
    policy.grant(SOURCE_MERGE, &[ActorClass::User]);
    policy.grant(MEANINGS_SET, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 2] = [(SOURCE_MERGE, merge), (MEANINGS_SET, set_meanings)];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// Duplicates

/// A DOI compared without its resolver prefix and case.
pub fn norm_doi(d: &str) -> String {
    let t = d.trim().to_lowercase();
    let t = t
        .strip_prefix("https://doi.org/")
        .or_else(|| t.strip_prefix("http://doi.org/"))
        .or_else(|| t.strip_prefix("https://dx.doi.org/"))
        .or_else(|| t.strip_prefix("doi:"))
        .unwrap_or(&t);
    t.trim().to_string()
}

/// An ISBN as 13 digits (an ISBN-10 is converted), or none when it is not one.
pub fn norm_isbn(i: &str) -> Option<String> {
    let c: Vec<char> = i
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, 'X' | 'x'))
        .collect();
    match c.len() {
        13 => Some(c.iter().collect()),
        10 => {
            let mut s: String = "978".to_string();
            s.extend(&c[..9]);
            let sum: u32 = s
                .chars()
                .enumerate()
                .filter_map(|(k, ch)| ch.to_digit(10).map(|d| d * if k % 2 == 0 { 1 } else { 3 }))
                .sum();
            s.push(char::from_digit((10 - sum % 10) % 10, 10)?);
            Some(s)
        }
        _ => None,
    }
}

/// Lower case without accents (the common Latin letters), for comparing names and titles.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'ý' | 'ÿ' => 'y',
            _ => c,
        })
        .collect()
}

const STOP: &[&str] = &[
    "the", "a", "an", "of", "and", "in", "on", "for", "to", "de", "la", "el", "y", "los", "las",
];

/// A title's words, folded, without little words.
pub fn title_words(t: &str) -> Vec<String> {
    fold(t)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

fn first_family(f: &SourceFields) -> Option<String> {
    f.authors.first().map(|a| fold(a.family.trim()))
}

fn year(f: &SourceFields) -> Option<String> {
    f.issued
        .as_deref()
        .and_then(|d| d.get(..4))
        .filter(|y| y.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
}

/// Pairs of sources that look like the same work, with the reasons. A pair whose DOIs differ is
/// never offered (an erratum or a reply is another work); chapters of one book share its ISBN, so
/// a shared ISBN between chapters counts only with similar titles.
pub fn likely_duplicates(sources: &[SourceView]) -> Vec<LikelyDuplicate> {
    let mut out = Vec::new();
    for (i, a) in sources.iter().enumerate() {
        for b in &sources[i + 1..] {
            let (fa, fb) = (&a.fields, &b.fields);
            let mut reasons = Vec::new();
            match (fa.doi.as_deref(), fb.doi.as_deref()) {
                (Some(x), Some(y)) if norm_doi(x) == norm_doi(y) => reasons.push("same_doi"),
                (Some(_), Some(_)) => continue,
                _ => {}
            }
            let wa = title_words(fa.title.as_deref().unwrap_or(""));
            let wb = title_words(fb.title.as_deref().unwrap_or(""));
            let sa: BTreeSet<&String> = wa.iter().collect();
            let sb: BTreeSet<&String> = wb.iter().collect();
            let shared = sa.intersection(&sb).count() as u32;
            let total = sa.len().max(sb.len()) as u32;
            let similar = total > 0 && shared * 10 >= total * 8;
            let chapters = a.kind == csm::SourceKind::BookChapter || b.kind == csm::SourceKind::BookChapter;
            if let (Some(x), Some(y)) = (
                fa.isbn.as_deref().and_then(norm_isbn),
                fb.isbn.as_deref().and_then(norm_isbn),
            ) {
                if x == y && (!chapters || similar) {
                    reasons.push("same_isbn");
                }
            }
            let (ya, yb) = (year(fa), year(fb));
            let years_fit = ya.is_none() || yb.is_none() || ya == yb;
            let (aa, ab) = (first_family(fa), first_family(fb));
            if total > 0 && wa == wb && years_fit && (aa.is_none() || ab.is_none() || aa == ab) {
                reasons.push("same_title");
            } else if similar && years_fit && aa.is_some() && aa == ab {
                reasons.push("similar_title_same_author");
            }
            if !reasons.is_empty() {
                out.push(LikelyDuplicate {
                    a: a.id,
                    b: b.id,
                    reasons: reasons.into_iter().map(str::to_string).collect(),
                    shared_words: shared,
                    title_words: total,
                });
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Where sources are used

/// The text words of a block (citations and other atoms take none).
fn words_of(n: &Value, out: &mut String) {
    if let Some(t) = n.get("text").and_then(Value::as_str) {
        out.push_str(t);
    }
    for c in n.get("content").and_then(Value::as_array).into_iter().flatten() {
        words_of(c, out);
    }
}

/// A paragraph's first words, up to 120 characters.
pub fn snippet_of(block: &Value) -> String {
    let mut s = String::new();
    words_of(block, &mut s);
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > 120 {
        let cut: String = s.chars().take(117).collect();
        format!("{}…", cut.trim_end())
    } else {
        s
    }
}

/// A citation or figure in a paper, with the block it sits in.
#[derive(Debug, Clone)]
pub struct PaperUse {
    pub document_id: String,
    pub document_name: String,
    pub segment_id: Option<String>,
    pub snippet: String,
    /// `citation` or `figure`.
    pub kind: &'static str,
    pub citation_id: Option<String>,
    pub source_ids: Vec<String>,
    pub evidence_ids: Vec<String>,
    pub claim_id: Option<String>,
    pub locator: Option<String>,
}

fn strs(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

/// Every citation and credited figure in a body, in order, with the nearest block that carries a
/// segment id.
pub fn uses_in_body(doc_id: &str, doc_name: &str, body: &Value) -> Vec<PaperUse> {
    fn walk(v: &Value, block: Option<&Value>, out: &mut Vec<PaperUse>, id: &str, name: &str) {
        let here = if v.pointer("/attrs/segmentId").and_then(Value::as_str).is_some() {
            Some(v)
        } else {
            block
        };
        let seg = || {
            here.and_then(|b| {
                b.pointer("/attrs/segmentId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
        };
        match v.get("type").and_then(Value::as_str) {
            Some("citation") => {
                let a = v.get("attrs").cloned().unwrap_or(Value::Null);
                out.push(PaperUse {
                    document_id: id.to_string(),
                    document_name: name.to_string(),
                    segment_id: seg(),
                    snippet: here.map(snippet_of).unwrap_or_default(),
                    kind: "citation",
                    citation_id: a.get("citationId").and_then(Value::as_str).map(str::to_string),
                    source_ids: strs(a.get("sourceIds")),
                    evidence_ids: strs(a.get("evidenceIds")),
                    claim_id: a.get("claimId").and_then(Value::as_str).map(str::to_string),
                    locator: a
                        .get("locator")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                        .filter(|l| !l.trim().is_empty()),
                });
            }
            Some("image") => {
                if let Some(s) = v.pointer("/attrs/sourceId").and_then(Value::as_str) {
                    out.push(PaperUse {
                        document_id: id.to_string(),
                        document_name: name.to_string(),
                        segment_id: seg(),
                        snippet: here.map(snippet_of).unwrap_or_default(),
                        kind: "figure",
                        citation_id: None,
                        source_ids: vec![s.to_string()],
                        evidence_ids: Vec::new(),
                        claim_id: None,
                        locator: None,
                    });
                }
            }
            _ => {}
        }
        for c in v.get("content").and_then(Value::as_array).into_iter().flatten() {
            walk(c, here, out, id, name);
        }
    }
    let mut out = Vec::new();
    walk(body, None, &mut out, doc_id, doc_name);
    out
}

/// Every use in every active paper, with citations of evidence carrying the evidence's source
/// (as the check and the export read them).
pub fn paper_uses(conn: &Connection) -> rusqlite::Result<Vec<PaperUse>> {
    let mut out = Vec::new();
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'documents')",
        [],
        |r| r.get(0),
    )?;
    if has {
        let mut st = conn.prepare(
            "SELECT id, name, body FROM documents WHERE status = 'active' ORDER BY created_at, id",
        )?;
        let rows: Vec<(String, String, String)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (id, name, body) in rows {
            let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let body = crate::citecheck::with_evidence_places(conn, &body)?;
            out.extend(uses_in_body(&id, &name, &body));
        }
    }
    Ok(out)
}

fn place(u: &PaperUse) -> SourceUsePlace {
    SourceUsePlace {
        document_id: u.document_id.clone(),
        document_name: u.document_name.clone(),
        segment_id: u.segment_id.clone(),
        kind: u.kind.to_string(),
        citation_id: u.citation_id.clone(),
        snippet: u.snippet.clone(),
    }
}

// ---------------------------------------------------------------------------------------------
// The Source Manager

fn rank(s: StepStatus) -> u8 {
    match s {
        StepStatus::Done => 0,
        StepStatus::Waiting => 1,
        StepStatus::Attention => 2,
        StepStatus::Problem => 3,
    }
}

const STEP_NAMES: [&str; 6] = [
    "Source identified",
    "Metadata verified",
    "Evidence extracted",
    "Evidence associated with a claim",
    "Relevance reviewed",
    "Formatting validated",
];

fn step(n: u8, status: StepStatus, detail: &str) -> CheckStep {
    CheckStep {
        step: n,
        name: STEP_NAMES[(n - 1) as usize].to_string(),
        status,
        yours: n == 5,
        detail: detail.to_string(),
    }
}

/// The six steps for one source: steps 3–5 from its citations (the least finished state), steps
/// 1, 2 and 6 from the source itself.
fn steps_for(s: &SourceView, style: CitationStyle, units: &[&csm::CitationUnit]) -> Vec<CheckStep> {
    let mut out = vec![step(1, StepStatus::Done, "In the project's sources.")];
    let style_missing = cite::format(
        style,
        &Source {
            key: s.id.to_string(),
            kind: s.kind,
            fields: s.fields.clone(),
        },
    )
    .missing;
    out.push(if !s.missing.is_empty() || !style_missing.is_empty() {
        step(
            2,
            StepStatus::Problem,
            "Some details the style needs are missing.",
        )
    } else if !s.unverified.is_empty() {
        step(2, StepStatus::Waiting, "Some details are not checked yet.")
    } else {
        step(2, StepStatus::Done, "Every detail is checked.")
    });
    for n in 3..=5u8 {
        let worst = units
            .iter()
            .filter_map(|u| u.steps.iter().find(|x| x.step == n))
            .max_by_key(|x| rank(x.status));
        out.push(match worst {
            Some(w) => CheckStep {
                name: STEP_NAMES[(n - 1) as usize].to_string(),
                ..w.clone()
            },
            None => step(n, StepStatus::Waiting, "Not cited yet."),
        });
    }
    out.push(if style_missing.is_empty() {
        step(6, StepStatus::Done, "The reference formats completely.")
    } else {
        step(
            6,
            StepStatus::Attention,
            "The reference is incomplete in this style.",
        )
    });
    out
}

/// The latest recorded reading action per file (opened, page viewed, highlighted, a note).
fn last_read(conn: &Connection) -> rusqlite::Result<HashMap<String, i64>> {
    let mut out: HashMap<String, i64> = HashMap::new();
    for sql in [
        "SELECT asset_id, MAX(at) FROM research_activity
         WHERE type IN ('source_opened', 'page_viewed', 'passage_highlighted') GROUP BY asset_id",
        "SELECT asset_id, MAX(created_at) FROM source_notes GROUP BY asset_id",
    ] {
        let mut st = conn.prepare(sql)?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<i64>>(1)?)))?;
        for r in rows {
            if let (a, Some(t)) = r? {
                let e = out.entry(a).or_insert(t);
                *e = (*e).max(t);
            }
        }
    }
    Ok(out)
}

/// Everything the Source Manager shows, in one read.
pub fn manager(conn: &Connection, style: CitationStyle) -> rusqlite::Result<SourceManagerView> {
    let sources = crate::research::sources(conn)?;
    let check = crate::citecheck::check(conn, style)?;
    let uses = paper_uses(conn)?;
    let read = last_read(conn)?;
    let names: HashMap<String, String> = {
        let mut st = conn.prepare("SELECT id, name FROM assets")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let evidence: HashMap<String, u32> = {
        let mut st = conn.prepare(
            "SELECT source_id, COUNT(*) FROM evidence WHERE state = 'accepted' AND source_id IS NOT NULL GROUP BY source_id",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    let mut out = Vec::new();
    for s in &sources {
        let id = s.id.to_string();
        let units: Vec<&csm::CitationUnit> =
            check.units.iter().filter(|u| u.source_id == Some(s.id)).collect();
        let asset = s.asset_id.map(|a| a.to_string());
        out.push(ManagedSource {
            year: year(&s.fields),
            steps: steps_for(s, style, &units),
            used: uses
                .iter()
                .filter(|u| u.source_ids.contains(&id))
                .map(place)
                .collect(),
            evidence: evidence.get(&id).copied().unwrap_or(0),
            last_read: asset.as_ref().and_then(|a| read.get(a).copied()),
            file_name: asset.as_ref().and_then(|a| names.get(a).cloned()),
            source: s.clone(),
        });
    }
    Ok(SourceManagerView {
        style,
        duplicates: likely_duplicates(&sources),
        merged: merges(conn)?,
        sources: out,
    })
}

/// Sources merged into others, newest first.
pub fn merges(conn: &Connection) -> rusqlite::Result<Vec<MergedSource>> {
    let mut st = conn.prepare(
        "SELECT merged_id, into_id, at, reason, merged_fields, moved FROM source_merges ORDER BY at DESC, merged_id",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (m, i, at, reason, fields, moved) = row?;
        let (Ok(merged_id), Ok(into_id)) = (m.parse(), i.parse()) else {
            continue;
        };
        let fields: SourceFields = serde_json::from_str(&fields).unwrap_or_default();
        out.push(MergedSource {
            merged_id,
            into_id,
            title: fields.title,
            at,
            reason,
            moved: serde_json::from_str(&moved).unwrap_or_default(),
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Merging

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "source manager write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save this. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn encode<T: serde::Serialize>(ctx: &HandlerCtx<'_>, v: &T) -> Result<Value, ErrorEnvelope> {
    serde_json::to_value(v).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

/// Copy one field's value from `from` into `to` (only when `to` has none). True when copied.
fn take_field(to: &mut SourceFields, from: &SourceFields, name: &str) -> bool {
    fn one(t: &mut Option<String>, f: &Option<String>) -> bool {
        if t.is_none() && f.is_some() {
            t.clone_from(f);
            true
        } else {
            false
        }
    }
    match name {
        "title" => one(&mut to.title, &from.title),
        "authors" => {
            if to.authors.is_empty() && !from.authors.is_empty() {
                to.authors.clone_from(&from.authors);
                true
            } else {
                false
            }
        }
        "issued" => one(&mut to.issued, &from.issued),
        "container_title" => one(&mut to.container_title, &from.container_title),
        "publisher" => one(&mut to.publisher, &from.publisher),
        "volume" => one(&mut to.volume, &from.volume),
        "issue" => one(&mut to.issue, &from.issue),
        "pages" => one(&mut to.pages, &from.pages),
        "doi" => one(&mut to.doi, &from.doi),
        "isbn" => one(&mut to.isbn, &from.isbn),
        "url" => one(&mut to.url, &from.url),
        "retrieved" => one(&mut to.retrieved, &from.retrieved),
        "edition" => one(&mut to.edition, &from.edition),
        "handle" => one(&mut to.handle, &from.handle),
        _ => false,
    }
}

/// A body with every mention of `from` (citation sources, figure credits) changed to `to`.
/// Returns how many citations and figures changed.
pub fn repoint(node: &mut Value, from: &str, to: &str) -> (u32, u32) {
    let mut n = (0, 0);
    match node.get("type").and_then(Value::as_str) {
        Some("citation") => {
            if let Some(ids) = node.pointer_mut("/attrs/sourceIds").and_then(Value::as_array_mut) {
                if ids.iter().any(|i| i.as_str() == Some(from)) {
                    let mut seen = HashSet::new();
                    let next: Vec<Value> = ids
                        .iter()
                        .filter_map(|i| i.as_str())
                        .map(|i| if i == from { to } else { i })
                        .filter(|i| seen.insert(i.to_string()))
                        .map(|i| json!(i))
                        .collect();
                    *ids = next;
                    n.0 += 1;
                }
            }
        }
        Some("image") if node.pointer("/attrs/sourceId").and_then(Value::as_str) == Some(from) => {
            node["attrs"]["sourceId"] = json!(to);
            n.1 += 1;
        }
        _ => {}
    }
    if let Some(children) = node.get_mut("content").and_then(Value::as_array_mut) {
        for c in children {
            let (a, b) = repoint(c, from, to);
            n.0 += a;
            n.1 += b;
        }
    }
    n
}

fn is_merged(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM source_merges WHERE merged_id = ?1)",
        [id],
        |r| r.get(0),
    )
}

/// `source.merge` (student): see [`MergeSources`]. The kept source takes the fields the student
/// chose (unverified, keeping their origin) and, when it has no file, the merged one's file.
fn merge(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: MergeSources = decode(ctx, payload)?;
    if p.keep == p.merge {
        return Err(invalid(ctx, "Choose two different sources."));
    }
    let reason = match p.reason.as_deref().map(str::trim).filter(|r| !r.is_empty()) {
        None => None,
        Some(r) if r.chars().count() <= MAX_REASON && !r.chars().any(char::is_control) => Some(r.to_string()),
        Some(_) => return Err(invalid(ctx, "The reason is too long (at most 500 characters).")),
    };
    let get = |ctx: &HandlerCtx<'_>,
               id: Id<kinds::Source>,
               seen: csm::Revision|
     -> Result<SourceView, ErrorEnvelope> {
        let s = crate::research::source(ctx.tx(), id)
            .map_err(|e| storage(ctx, e))?
            .ok_or_else(|| {
                ctx.error(
                    ErrorCode::NotFoundRecord,
                    "That source is not in this project. Nothing was changed.",
                )
            })?;
        if s.revision != seen {
            return Err(ctx.error(
                ErrorCode::ConflictStaleRevision,
                "A source changed since you opened it. Nothing was changed; reload to see the latest.",
            ));
        }
        if is_merged(ctx.tx(), &id.to_string()).map_err(|e| storage(ctx, e))? {
            return Err(invalid(ctx, "That source was already merged into another."));
        }
        Ok(s)
    };
    let keep = get(ctx, p.keep, p.keep_revision)?;
    let gone = get(ctx, p.merge, p.merge_revision)?;
    let (keep_id, gone_id) = (keep.id.to_string(), gone.id.to_string());

    // Fields the student chose to take.
    let mut fields = keep.fields.clone();
    let mut states: Vec<FieldState> = keep.field_states.clone();
    let mut taken = Vec::new();
    for name in &p.take_fields {
        if !crate::research::FIELD_NAMES.contains(&name.as_str()) {
            return Err(invalid(ctx, "That is not a source field."));
        }
        if !take_field(&mut fields, &gone.fields, name) {
            return Err(invalid(
                ctx,
                &format!(
                    "The kept source already has a {}, or the other has none.",
                    crate::research::label(name)
                ),
            ));
        }
        let origin = gone
            .field_states
            .iter()
            .find(|s| &s.field == name)
            .map(|s| s.origin)
            .unwrap_or(csm::FieldOrigin::Typed);
        states.retain(|s| &s.field != name);
        states.push(FieldState {
            field: name.clone(),
            origin,
            verified: false,
        });
        taken.push(name.clone());
    }
    let now = csm::now_ms();
    let mut kept = crate::research::view_of(
        keep.id,
        keep.kind,
        fields,
        states,
        keep.asset_id,
        keep.revision.0 + 1,
        keep.created_at,
        now,
    );
    crate::research::write_source(ctx, &kept, false)?;
    // The file follows when the kept source has none.
    let mut file_moved = false;
    if keep.asset_id.is_none() {
        if let Some(a) = gone.asset_id {
            ctx.tx()
                .execute("UPDATE sources SET asset_id = NULL WHERE id = ?1", [&gone_id])
                .map_err(|e| storage(ctx, e))?;
            ctx.tx()
                .execute(
                    "UPDATE sources SET asset_id = ?1 WHERE id = ?2",
                    params![a.to_string(), keep_id],
                )
                .map_err(|e| storage(ctx, e))?;
            kept.asset_id = Some(a);
            file_moved = true;
        }
    }
    let mut moved = MergeCounts {
        fields: taken.clone(),
        ..Default::default()
    };
    moved.evidence = ctx
        .tx()
        .execute(
            "UPDATE evidence SET source_id = ?1 WHERE source_id = ?2",
            params![keep_id, gone_id],
        )
        .map_err(|e| storage(ctx, e))? as u32;
    // Concepts that name the merged source now name the kept one.
    let concepts: Vec<(String, String)> = {
        let mut st = ctx
            .tx()
            .prepare("SELECT id, source_ids FROM concepts WHERE source_ids LIKE ?1")
            .map_err(|e| storage(ctx, e))?;
        let rows = st
            .query_map([format!("%{gone_id}%")], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| storage(ctx, e))?;
        rows.collect::<Result<_, _>>().map_err(|e| storage(ctx, e))?
    };
    let mut concept_ids = Vec::new();
    for (cid, ids) in concepts {
        let list: Vec<String> = serde_json::from_str(&ids).unwrap_or_default();
        if !list.contains(&gone_id) {
            continue;
        }
        let mut seen = HashSet::new();
        let next: Vec<String> = list
            .into_iter()
            .map(|i| if i == gone_id { keep_id.clone() } else { i })
            .filter(|i| seen.insert(i.clone()))
            .collect();
        ctx.tx()
            .execute(
                "UPDATE concepts SET source_ids = ?1 WHERE id = ?2",
                params![serde_json::to_string(&next).unwrap_or_default(), cid],
            )
            .map_err(|e| storage(ctx, e))?;
        concept_ids.push(cid);
    }
    moved.concepts = concept_ids.len() as u32;
    // Papers: every citation and figure credit that names the merged source.
    let docs: Vec<(String, String)> = {
        let mut st = ctx
            .tx()
            .prepare("SELECT id, body FROM documents ORDER BY created_at, id")
            .map_err(|e| storage(ctx, e))?;
        let rows = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|e| storage(ctx, e))?;
        rows.collect::<Result<_, _>>().map_err(|e| storage(ctx, e))?
    };
    let mut papers = Vec::new();
    for (did, body) in docs {
        let Ok(mut body) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        let (c, f) = repoint(&mut body, &gone_id, &keep_id);
        if c + f == 0 {
            continue;
        }
        let doc: Id<kinds::Document> = did
            .parse()
            .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "document id"))?;
        let revision = crate::documents::write_rewritten(ctx, doc, "sources_merged", &body)?;
        moved.citations += c;
        moved.figures += f;
        papers.push(json!({ "document_id": did, "revision": revision }));
    }
    moved.papers = papers.len() as u32;
    // Sources merged into the merged one now point at the kept one.
    ctx.tx()
        .execute(
            "UPDATE source_merges SET into_id = ?1 WHERE into_id = ?2",
            params![keep_id, gone_id],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.tx()
        .execute(
            "INSERT INTO source_merges (merged_id, into_id, at, reason, merged_fields, merged_asset, moved)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                gone_id,
                keep_id,
                now,
                reason,
                serde_json::to_string(&gone.fields).unwrap_or_default(),
                gone.asset_id.map(|a| a.to_string()),
                serde_json::to_string(&moved).unwrap_or_default()
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    // Both records' histories: the kept source's view after, and the merged source as it was.
    let mut body = encode(ctx, &kept)?;
    body["merge"] = json!({
        "merged": gone_id, "reason": reason, "took": taken, "file_moved": file_moved,
        "moved": moved, "papers": papers, "concepts": concept_ids,
    });
    ctx.emit("source.merged", Some(keep_id.clone()), Some(kept.revision), body);
    let mut was = encode(ctx, &gone)?;
    was["merged_into"] = json!({ "into": keep_id, "reason": reason, "at": now });
    ctx.emit(
        "source.merged_into",
        Some(gone_id.clone()),
        Some(gone.revision),
        was,
    );
    encode(
        ctx,
        &MergedSource {
            merged_id: gone.id,
            into_id: keep.id,
            title: gone.fields.title.clone(),
            at: now,
            reason,
            moved,
        },
    )
}

// ---------------------------------------------------------------------------------------------
// Highlight meanings

/// Folio's default meaning for each colour (named in the window's language).
pub fn default_key(c: HighlightColour) -> &'static str {
    match c {
        HighlightColour::Gold => "key_point",
        HighlightColour::Sage => "agree",
        HighlightColour::Rose => "disagree",
        HighlightColour::Sky => "question",
        HighlightColour::Lilac => "definition",
    }
}

/// The project's highlight meanings, every colour in order.
pub fn meanings(conn: &Connection) -> rusqlite::Result<Vec<HighlightMeaning>> {
    let mut st = conn.prepare("SELECT colour, name FROM highlight_meanings")?;
    let named: HashMap<String, String> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    Ok(HighlightColour::ALL
        .into_iter()
        .map(|c| HighlightMeaning {
            colour: c,
            name: named.get(c.as_str()).cloned().unwrap_or_default(),
            default_key: default_key(c).to_string(),
        })
        .collect())
}

fn set_meanings(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetHighlightMeanings = decode(ctx, payload)?;
    let mut seen = HashSet::new();
    let now = csm::now_ms();
    for m in &p.meanings {
        if !seen.insert(m.colour) {
            return Err(invalid(ctx, "Each colour can have one meaning."));
        }
        let name = m.name.trim();
        if name.chars().count() > MAX_MEANING || name.chars().any(char::is_control) {
            return Err(invalid(ctx, "A meaning is a few words (at most 40 characters)."));
        }
        if name.is_empty() {
            ctx.tx()
                .execute(
                    "DELETE FROM highlight_meanings WHERE colour = ?1",
                    [m.colour.as_str()],
                )
                .map_err(|e| storage(ctx, e))?;
        } else {
            ctx.tx()
                .execute(
                    "INSERT INTO highlight_meanings (colour, name, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (colour) DO UPDATE SET name = excluded.name, updated_at = excluded.updated_at",
                    params![m.colour.as_str(), name, now],
                )
                .map_err(|e| storage(ctx, e))?;
        }
    }
    let all = meanings(ctx.tx()).map_err(|e| storage(ctx, e))?;
    // The student's own words for their colours, recorded as written.
    ctx.emit(
        "research.highlight_meanings_set",
        None,
        None,
        json!({ "meanings": all }),
    );
    encode(ctx, &all)
}

// ---------------------------------------------------------------------------------------------
// Reading summary and research timeline

fn paused_ever(conn: &Connection) -> rusqlite::Result<bool> {
    conn.query_row("SELECT EXISTS (SELECT 1 FROM recording_pauses)", [], |r| r.get(0))
}

/// What was recorded while reading one source (counts and dates of recorded actions).
pub fn reading(conn: &Connection, id: Id<kinds::Source>) -> rusqlite::Result<Option<ReadingSummary>> {
    let Some(s) = crate::research::source(conn, id)? else {
        return Ok(None);
    };
    let sid = id.to_string();
    let asset = s.asset_id.map(|a| a.to_string());
    let a = asset.clone().unwrap_or_default();
    let count = |sql: &str| -> rusqlite::Result<u32> { conn.query_row(sql, [&a], |r| r.get(0)) };
    let opened =
        count("SELECT COUNT(*) FROM research_activity WHERE asset_id = ?1 AND type = 'source_opened'")?;
    let mut st = conn.prepare(
        "SELECT DISTINCT page FROM research_activity WHERE asset_id = ?1 AND type = 'page_viewed' AND page IS NOT NULL ORDER BY page",
    )?;
    let pages_viewed: Vec<u32> = st.query_map([&a], |r| r.get(0))?.collect::<Result<_, _>>()?;
    let pages_total: Option<u32> = conn
        .query_row("SELECT pages FROM asset_visual WHERE asset_id = ?1", [&a], |r| {
            r.get(0)
        })
        .optional()
        .unwrap_or(None)
        .flatten();
    let mut st = conn.prepare(
        "SELECT colour, COUNT(*) FROM highlights WHERE asset_id = ?1 AND removed_at IS NULL GROUP BY colour",
    )?;
    let by: HashMap<String, u32> = st
        .query_map([&a], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let highlights = HighlightColour::ALL
        .into_iter()
        .filter_map(|c| by.get(c.as_str()).map(|n| MeaningCount { colour: c, count: *n }))
        .collect();
    let notes = count("SELECT COUNT(*) FROM source_notes WHERE asset_id = ?1 AND removed_at IS NULL")?;
    let mut st = conn.prepare(
        "SELECT kind, COUNT(*) FROM evidence WHERE source_id = ?1 AND state = 'accepted' GROUP BY kind ORDER BY kind",
    )?;
    let evidence = st
        .query_map([&sid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?)))?
        .filter_map(|r| r.ok())
        .filter_map(|(k, n)| EvidenceKind::parse(&k).map(|kind| KindCount { kind, count: n }))
        .collect();
    let claims: u32 = conn.query_row(
        "SELECT COUNT(DISTINCT l.claim_id) FROM claim_links l JOIN evidence e ON e.id = l.target_id
         WHERE l.target_type = 'evidence' AND l.state = 'accepted' AND l.withdrawn_at IS NULL AND e.source_id = ?1",
        [&sid],
        |r| r.get(0),
    )?;
    let used = paper_uses(conn)?
        .iter()
        .filter(|u| u.source_ids.contains(&sid))
        .map(place)
        .collect();
    let (first, last): (Option<i64>, Option<i64>) = conn.query_row(
        "SELECT MIN(at), MAX(at) FROM (
             SELECT at FROM research_activity WHERE asset_id = ?1
             UNION ALL SELECT created_at FROM highlights WHERE asset_id = ?1
             UNION ALL SELECT created_at FROM source_notes WHERE asset_id = ?1
             UNION ALL SELECT created_at FROM evidence WHERE source_id = ?2 AND state = 'accepted')",
        params![a, sid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(Some(ReadingSummary {
        source_id: id,
        has_file: asset.is_some(),
        opened,
        pages_viewed,
        pages_total,
        highlights,
        notes,
        evidence,
        claims,
        used,
        first_at: first,
        last_at: last,
        paused_ever: paused_ever(conn)?,
    }))
}

/// What evidence fed: the claims resting on it and the paragraphs citing it (directly, or
/// through a claim they cite).
struct Feeds {
    claims_of: HashMap<String, Vec<(String, String)>>,
    paragraphs_of_evidence: HashMap<String, Vec<FedItem>>,
    paragraphs_of_claim: HashMap<String, Vec<FedItem>>,
}

impl Feeds {
    fn read(conn: &Connection) -> rusqlite::Result<Self> {
        let mut st = conn.prepare(
            "SELECT l.target_id, c.id, c.text FROM claim_links l JOIN claims c ON c.id = l.claim_id
             WHERE l.target_type = 'evidence' AND l.state = 'accepted' AND l.withdrawn_at IS NULL ORDER BY c.created_at",
        )?;
        let mut claims_of: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for r in st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })? {
            let (e, c, t) = r?;
            claims_of.entry(e).or_default().push((c, t));
        }
        let mut paragraphs_of_evidence: HashMap<String, Vec<FedItem>> = HashMap::new();
        let mut paragraphs_of_claim: HashMap<String, Vec<FedItem>> = HashMap::new();
        for u in paper_uses(conn)? {
            let Some(seg) = u.segment_id.clone() else { continue };
            let item = FedItem {
                kind: "paragraph".into(),
                id: seg,
                label: u.snippet.clone(),
                document_id: Some(u.document_id.clone()),
            };
            for e in &u.evidence_ids {
                let v = paragraphs_of_evidence.entry(e.clone()).or_default();
                if !v.contains(&item) {
                    v.push(item.clone());
                }
            }
            if let Some(c) = &u.claim_id {
                let v = paragraphs_of_claim.entry(c.clone()).or_default();
                if !v.contains(&item) {
                    v.push(item.clone());
                }
            }
        }
        Ok(Self {
            claims_of,
            paragraphs_of_evidence,
            paragraphs_of_claim,
        })
    }

    fn of_evidence(&self, e: &str) -> Vec<FedItem> {
        let mut out: Vec<FedItem> = Vec::new();
        for (c, t) in self.claims_of.get(e).into_iter().flatten() {
            out.push(FedItem {
                kind: "claim".into(),
                id: c.clone(),
                label: t.clone(),
                document_id: None,
            });
        }
        let mut push = |i: &FedItem| {
            if !out.contains(i) {
                out.push(i.clone());
            }
        };
        for p in self.paragraphs_of_evidence.get(e).into_iter().flatten() {
            push(p);
        }
        for (c, _) in self.claims_of.get(e).into_iter().flatten() {
            for p in self.paragraphs_of_claim.get(c).into_iter().flatten() {
                push(p);
            }
        }
        out
    }
}

/// A kept highlight: when, file, page, colour, evidence.
type HighlightRow = (i64, String, Option<u32>, String, Option<String>);
/// Accepted evidence: id, when, kind, file, source, page.
type EvidenceRow = (String, i64, String, Option<String>, Option<String>, Option<u32>);

/// When what was read and highlighted, and what it fed. `only` limits it to one source.
pub fn timeline(conn: &Connection, only: Option<Id<kinds::Source>>) -> rusqlite::Result<ResearchTimeline> {
    // Sources by file, and labels.
    let sources = crate::research::sources(conn)?;
    let mut by_asset: HashMap<String, (String, String)> = HashMap::new();
    let mut label_of: HashMap<String, String> = HashMap::new();
    let names: HashMap<String, String> = {
        let mut st = conn.prepare("SELECT id, name FROM assets")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<Result<_, _>>()?
    };
    for s in &sources {
        let label = s
            .fields
            .title
            .clone()
            .or_else(|| s.asset_id.and_then(|a| names.get(&a.to_string()).cloned()))
            .unwrap_or_else(|| "[no title]".into());
        label_of.insert(s.id.to_string(), label.clone());
        if let Some(a) = s.asset_id {
            by_asset.entry(a.to_string()).or_insert((s.id.to_string(), label));
        }
    }
    let only = only.map(|o| o.to_string());
    let asset_label = |a: &str| -> (Option<String>, String) {
        match by_asset.get(a) {
            Some((s, l)) => (Some(s.clone()), l.clone()),
            None => (None, names.get(a).cloned().unwrap_or_else(|| "[file]".into())),
        }
    };
    let keep = |source: &Option<String>| only.is_none() || source.as_ref() == only.as_ref();
    let feeds = Feeds::read(conn)?;
    let mut moments: Vec<ResearchMoment> = Vec::new();
    let blank = |at: i64, action: &str, asset: Option<String>, source: Option<String>, label: String| {
        ResearchMoment {
            at,
            action: action.to_string(),
            asset_id: asset,
            source_id: source,
            label,
            pages: Vec::new(),
            colour: None,
            evidence_kind: None,
            fed: Vec::new(),
        }
    };
    // Opened, and pages viewed (one moment per source per day).
    let mut st = conn.prepare(
        "SELECT at, type, asset_id, page FROM research_activity WHERE type IN ('source_opened', 'page_viewed') ORDER BY seq",
    )?;
    let rows: Vec<(i64, String, String, Option<u32>)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut days: BTreeMap<(String, i64), (i64, BTreeSet<u32>)> = BTreeMap::new();
    for (at, ty, asset, page) in rows {
        let (source, label) = asset_label(&asset);
        if !keep(&source) {
            continue;
        }
        if ty == "source_opened" {
            moments.push(blank(at, "opened", Some(asset), source, label));
        } else if let Some(p) = page {
            let e = days
                .entry((asset, at.div_euclid(86_400_000)))
                .or_insert((at, BTreeSet::new()));
            e.1.insert(p);
        }
    }
    for ((asset, _), (at, pages)) in days {
        let (source, label) = asset_label(&asset);
        let mut m = blank(at, "pages_viewed", Some(asset), source, label);
        m.pages = pages.into_iter().collect();
        moments.push(m);
    }
    // Highlights (kept ones), with what their evidence fed.
    let mut st = conn.prepare(
        "SELECT created_at, asset_id, page, colour, evidence_id FROM highlights WHERE removed_at IS NULL ORDER BY created_at",
    )?;
    let rows: Vec<HighlightRow> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<Result<_, _>>()?;
    for (at, asset, page, colour, ev) in rows {
        let (source, label) = asset_label(&asset);
        if !keep(&source) {
            continue;
        }
        let mut m = blank(at, "highlighted", Some(asset), source, label);
        m.pages = page.into_iter().collect();
        m.colour = HighlightColour::parse(&colour);
        m.fed = ev.as_deref().map(|e| feeds.of_evidence(e)).unwrap_or_default();
        moments.push(m);
    }
    // Notes (kept ones).
    let mut st =
        conn.prepare("SELECT created_at, asset_id, page FROM source_notes WHERE removed_at IS NULL")?;
    let rows: Vec<(i64, String, Option<u32>)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (at, asset, page) in rows {
        let (source, label) = asset_label(&asset);
        if !keep(&source) {
            continue;
        }
        let mut m = blank(at, "noted", Some(asset), source, label);
        m.pages = page.into_iter().collect();
        moments.push(m);
    }
    // Evidence accepted (the student's own and accepted suggestions), with what it fed.
    let mut st = conn.prepare(
        "SELECT id, created_at, kind, asset_id, source_id, page FROM evidence WHERE state = 'accepted' ORDER BY created_at",
    )?;
    let rows: Vec<EvidenceRow> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, at, kind, asset, source, page) in rows {
        if !keep(&source) {
            continue;
        }
        let label = source
            .as_ref()
            .and_then(|s| label_of.get(s).cloned())
            .or_else(|| asset.as_ref().map(|a| asset_label(a).1))
            .unwrap_or_else(|| "[no source]".into());
        let mut m = blank(at, "evidence_taken", asset, source, label);
        m.pages = page.into_iter().collect();
        m.evidence_kind = EvidenceKind::parse(&kind);
        m.fed = feeds.of_evidence(&id);
        moments.push(m);
    }
    // Concepts defined from a source.
    let mut st = conn.prepare("SELECT id, term, source_ids, created_at FROM concepts ORDER BY created_at")?;
    let rows: Vec<(String, String, String, i64)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    for (cid, term, ids, at) in rows {
        let ids: Vec<String> = serde_json::from_str(&ids).unwrap_or_default();
        for s in ids {
            let source = Some(s.clone());
            if !keep(&source) || !label_of.contains_key(&s) {
                continue;
            }
            let mut m = blank(at, "concept", None, source, label_of[&s].clone());
            m.fed = vec![FedItem {
                kind: "concept".into(),
                id: cid.clone(),
                label: term.clone(),
                document_id: None,
            }];
            moments.push(m);
        }
    }
    moments.sort_by_key(|m| m.at);
    let truncated = moments.len() > TIMELINE_LIMIT;
    if truncated {
        moments.drain(..moments.len() - TIMELINE_LIMIT);
    }
    Ok(ResearchTimeline {
        moments,
        truncated,
        paused_ever: paused_ever(conn)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isbn_10_and_13_compare_equal() {
        assert_eq!(norm_isbn("0-306-40615-2"), Some("9780306406157".into()));
        assert_eq!(norm_isbn("978-0-306-40615-7"), Some("9780306406157".into()));
        assert_eq!(norm_isbn("12"), None);
    }

    #[test]
    fn dois_compare_without_resolver_or_case() {
        assert_eq!(
            norm_doi("https://doi.org/10.1000/ABC"),
            norm_doi("doi:10.1000/abc")
        );
    }

    #[test]
    fn titles_fold_accents_and_little_words() {
        assert_eq!(
            title_words("The Ética of Autonomous Weapons"),
            vec!["etica", "autonomous", "weapons"]
        );
    }

    #[test]
    fn repointing_dedupes_and_counts() {
        let mut body = json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":"p"},"content":[
            {"type":"citation","attrs":{"sourceIds":["a","b"]}},
            {"type":"citation","attrs":{"sourceIds":["c"]}}]},
            {"type":"image","attrs":{"segmentId":"f","sourceId":"b"}}]});
        assert_eq!(repoint(&mut body, "b", "a"), (1, 1));
        assert_eq!(
            body["content"][0]["content"][0]["attrs"]["sourceIds"],
            json!(["a"])
        );
        assert_eq!(body["content"][1]["attrs"]["sourceId"], json!("a"));
    }
}

//! `find`: one search across everything in a project (ADR-0064), and across projects from the
//! library.
//!
//! A projection, like [`crate::search`]: it reads the project's own tables and writes only its
//! own (`find_rows`, `find_fts`, `find_state`). Source text is already indexed by passage in
//! `search_index` and is searched there, not copied; everything else the student and the
//! assistant wrote is indexed here: the paper (by block, and, when asked, the text it had in
//! earlier versions), notes, highlights, evidence and quotations, claims, comments, concepts,
//! questions, learning entries, source details, captured pages, AI conversations and code runs.
//!
//! The index is kept current by the event dispatcher ([`FindProjection`]: an event names a
//! record, the record's rows are written again from its tables) and can be dropped and rebuilt
//! from the record at any time ([`rebuild`]) with the same answers.
//!
//! Matching is by words (SQLite FTS5, `unicode61 remove_diacritics 2`): case and accents are
//! ignored, `"quoted words"` match as a phrase, `word*` and the last word typed match the start
//! of a word. Nothing typed is read as search syntax. Ranking is BM25 within a group, with the
//! student's own material weighted up; groups come in a fixed order, the student's own first.

// Rows are read as plain tuples, one per table.
#![allow(clippy::type_complexity)]

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    Actor, ErrorCode, ErrorEnvelope, EventDelivery, FindGroup, FindHit, FindKind, FindPlace, FindQuery,
    FindResults, LibraryProjectHits, LibrarySearch, ShareInSearch, MATCH_END, MATCH_START,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::outbox::Subscriber;
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Hits by kind: how many matched, and the best (with their scores).
type Groups = HashMap<FindKind, (u64, Vec<(f64, FindHit)>)>;

/// Project-database migration: the index of everything but source text.
pub const FIND_V1: Migration = Migration {
    version: 35,
    name: "find_everything",
    sql: "
        CREATE TABLE find_rows (
            rowid     INTEGER PRIMARY KEY,
            kind      TEXT NOT NULL,
            record_id TEXT NOT NULL,
            part      TEXT NOT NULL DEFAULT '',
            source_id TEXT,
            asset_id  TEXT,
            person    TEXT,
            at        INTEGER,
            own       INTEGER NOT NULL DEFAULT 0,
            ai        INTEGER NOT NULL DEFAULT 0,
            title     TEXT NOT NULL,
            place     TEXT NOT NULL,
            digest    TEXT
        );
        CREATE INDEX find_rows_record ON find_rows (record_id);
        CREATE UNIQUE INDEX find_rows_version ON find_rows (record_id, part, digest)
            WHERE kind = 'paper_version';
        CREATE VIRTUAL TABLE find_fts USING fts5(
            title,
            body,
            tokenize = 'unicode61 remove_diacritics 2',
            prefix = '3 4'
        );
        CREATE TABLE find_state (key TEXT PRIMARY KEY, value TEXT NOT NULL);

        -- The passage index gains prefix indexes (search as you type over thousands of pages).
        -- It is a projection: dropped and written again from the stored passages.
        DROP TABLE search_index;
        CREATE VIRTUAL TABLE search_index USING fts5(
            asset_id UNINDEXED,
            seq UNINDEXED,
            name,
            body,
            tokenize = 'unicode61 remove_diacritics 2',
            prefix = '3 4'
        );
        INSERT INTO search_index (asset_id, seq, name, body)
            SELECT s.asset_id, s.seq, a.name, s.text FROM asset_segments s JOIN assets a ON a.id = s.asset_id
            WHERE a.extraction = 'extracted'
            ORDER BY s.asset_id, s.seq;
    ",
};

/// App-database migration: which projects are included in searches from the library.
pub const FIND_APP_V1: Migration = Migration {
    version: 15,
    name: "library_search",
    sql: "
        CREATE TABLE library_search (
            project_id TEXT PRIMARY KEY,
            shared     INTEGER NOT NULL CHECK (shared IN (0,1)),
            updated_at INTEGER NOT NULL
        );
    ",
};

/// Include a project in searches from the library, or leave it out.
pub const SHARE: &str = "project.search.share";
/// Index the whole articles of an installed encyclopedia (a background task, cancelable).
pub const ZIM_FULLTEXT: &str = "reference.pack.fulltext";
/// The background task that does it (registered by the host, which runs the extractor child).
pub const ZIM_FULLTEXT_TASK: &str = "reference.zim_fulltext";

/// Bumped when what is indexed changes: an index built by an older Folio is rebuilt on open.
const INDEX_VERSION: &str = "1";
/// Most characters of one record indexed (a code run's output, a long answer).
const MAX_BODY: usize = 20_000;
/// Most hits ranked per group before the best are shown.
const MAX_PER_GROUP: u32 = 50;
const DEFAULT_PER_GROUP: u32 = 8;

// ---------------------------------------------------------------------------------------------
// The query

/// The FTS5 expression for what the student typed, or None when there is nothing to look for.
/// Every term is quoted, so nothing typed is read as syntax.
pub fn fts_query(text: &str) -> Option<String> {
    let mut terms: Vec<String> = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect()
    };
    let mut bare: Vec<(String, bool)> = Vec::new();
    while i < chars.len() && terms.len() + bare.len() < 16 {
        let c = chars[i];
        if c == '"' || c == '\u{201C}' || c == '\u{201D}' {
            let end = chars[i + 1..]
                .iter()
                .position(|&d| d == '"' || d == '\u{201C}' || d == '\u{201D}')
                .map(|p| i + 1 + p);
            let inner: String = chars[i + 1..end.unwrap_or(chars.len())].iter().collect();
            let w = words(&inner);
            if !w.is_empty() {
                terms.push(format!("\"{}\"", w.join(" ")));
            }
            i = end.map(|e| e + 1).unwrap_or(chars.len());
            continue;
        }
        if c.is_alphanumeric() {
            let start = i;
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
            let w: String = chars[start..i].iter().collect();
            let star = i < chars.len() && chars[i] == '*';
            bare.push((w, star));
            if star {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    // The last word typed is the start of a word (search as you type) unless the text ends with
    // a space or a closing quote; a short start would match too much to be useful.
    let open_end = text.chars().last().is_some_and(char::is_alphanumeric);
    let n = bare.len();
    for (k, (w, star)) in bare.into_iter().enumerate() {
        let prefix = star || (k + 1 == n && open_end && w.chars().count() >= 3);
        terms.push(if prefix {
            format!("\"{w}\"*")
        } else {
            format!("\"{w}\"")
        });
    }
    (!terms.is_empty()).then(|| terms.join(" "))
}

// ---------------------------------------------------------------------------------------------
// Indexing

struct Row {
    kind: FindKind,
    record_id: String,
    part: String,
    source_id: Option<String>,
    asset_id: Option<String>,
    person: Option<String>,
    at: Option<i64>,
    own: bool,
    ai: bool,
    title: String,
    body: String,
    place: FindPlace,
    digest: Option<String>,
}

impl Row {
    fn new(kind: FindKind, record_id: &str, title: String, body: String) -> Row {
        Row {
            kind,
            record_id: record_id.to_string(),
            part: String::new(),
            source_id: None,
            asset_id: None,
            person: None,
            at: None,
            own: false,
            ai: false,
            title,
            body,
            place: FindPlace {
                record_id: Some(record_id.to_string()),
                ..Default::default()
            },
            digest: None,
        }
    }
}

fn cut(s: &str) -> String {
    if s.len() <= MAX_BODY {
        return s.to_string();
    }
    s.chars().take(MAX_BODY).collect()
}

fn digest(s: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(&Sha256::digest(s.as_bytes())[..12])
}

/// Who an actor is, for the person filter.
pub fn person_of(actor: &Actor) -> String {
    match actor {
        Actor::User { person: Some(p) } => p.to_string(),
        Actor::User { person: None } => "student".into(),
        Actor::Assistant { .. } => "assistant".into(),
        Actor::System => "system".into(),
    }
}

fn opt_u32(v: Option<i64>) -> Option<u32> {
    v.and_then(|n| u32::try_from(n).ok())
}

fn insert(tx: &Connection, r: &Row) -> rusqlite::Result<()> {
    let place = serde_json::to_string(&r.place).unwrap_or_else(|_| "{}".into());
    let n = tx.execute(
        "INSERT OR IGNORE INTO find_rows (kind, record_id, part, source_id, asset_id, person, at, own, ai, title, place, digest)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            r.kind.as_str(),
            r.record_id,
            r.part,
            r.source_id,
            r.asset_id,
            r.person,
            r.at,
            r.own as i64,
            r.ai as i64,
            r.title,
            place,
            r.digest
        ],
    )?;
    if n == 1 {
        tx.execute(
            "INSERT INTO find_fts (rowid, title, body) VALUES (last_insert_rowid(), ?1, ?2)",
            params![r.title, cut(&r.body)],
        )?;
    }
    Ok(())
}

fn remove(conn: &Connection, record_id: &str, keep_versions: bool) -> rusqlite::Result<()> {
    let only = if keep_versions {
        " AND kind != 'paper_version'"
    } else {
        ""
    };
    conn.execute(
        &format!(
            "DELETE FROM find_fts WHERE rowid IN (SELECT rowid FROM find_rows WHERE record_id = ?1{only})"
        ),
        [record_id],
    )?;
    conn.execute(
        &format!("DELETE FROM find_rows WHERE record_id = ?1{only}"),
        [record_id],
    )?;
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row("SELECT 1 FROM sqlite_master WHERE name = ?1", [name], |_| Ok(()))
        .optional()
        .ok()
        .flatten()
        .is_some()
}

/// The current paper text of one document, by block.
fn paper_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let doc: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT name, body, updated_at FROM documents WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((name, body, at)) = doc else {
        return Ok(Vec::new());
    };
    let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let mut out = Vec::new();
    for (seg, text) in crate::documents::text_segments(&body) {
        if text.trim().is_empty() {
            continue;
        }
        let mut r = Row::new(FindKind::Paper, id, name.clone(), text);
        r.digest = Some(digest(&r.body));
        r.part = seg.clone();
        r.at = Some(at);
        r.own = true;
        r.place = FindPlace {
            document_id: Some(id.to_string()),
            segment_id: Some(seg),
            ..Default::default()
        };
        out.push(r);
    }
    Ok(out)
}

/// Text the paper's blocks had in versions not yet indexed (each distinct text once).
fn index_versions(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    let key = format!("ver:{id}");
    let done: i64 = conn
        .query_row("SELECT value FROM find_state WHERE key = ?1", [&key], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let name: String = conn
        .query_row("SELECT name FROM documents WHERE id = ?1", [id], |r| r.get(0))
        .optional()?
        .unwrap_or_default();
    let mut st = conn.prepare(
        "SELECT segment_id, revision, at, text FROM segment_history
         WHERE document_id = ?1 AND revision > ?2 AND change != 'deleted' AND length(text) > 0
         ORDER BY revision",
    )?;
    let rows: Vec<(String, i64, i64, String)> = st
        .query_map(params![id, done], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut last = done;
    for (seg, revision, at, text) in rows {
        last = last.max(revision);
        let mut r = Row::new(FindKind::PaperVersion, id, name.clone(), text.clone());
        r.part = seg.clone();
        r.at = Some(at);
        r.own = true;
        r.digest = Some(digest(&text));
        r.place = FindPlace {
            document_id: Some(id.to_string()),
            segment_id: Some(seg),
            revision: opt_u32(Some(revision)),
            ..Default::default()
        };
        insert(conn, &r)?;
    }
    conn.execute(
        "INSERT INTO find_state (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![key, last.to_string()],
    )?;
    Ok(())
}

fn source_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, Option<String>, i64)> = conn
        .query_row(
            "SELECT fields, asset_id, created_at FROM sources WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((fields, asset, at)) = found else {
        return Ok(Vec::new());
    };
    let f: Value = serde_json::from_str(&fields).unwrap_or(Value::Null);
    let s = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let authors: Vec<String> = f
        .get("authors")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .map(|x| {
                    format!(
                        "{} {}",
                        x.get("given").and_then(Value::as_str).unwrap_or(""),
                        x.get("family").and_then(Value::as_str).unwrap_or("")
                    )
                    .trim()
                    .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    let mut title = s("title");
    if title.is_empty() {
        title = "Untitled source".into();
    }
    let body = [
        authors.join("; "),
        s("container_title"),
        s("publisher"),
        s("issued"),
        s("doi"),
        s("isbn"),
        s("url"),
    ]
    .into_iter()
    .filter(|x| !x.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let mut r = Row::new(FindKind::Source, id, title, body);
    r.source_id = Some(id.to_string());
    r.asset_id = asset.clone();
    r.at = Some(at);
    r.place.source_id = Some(id.to_string());
    r.place.asset_id = asset;
    Ok(vec![r])
}

fn asset_name(conn: &Connection, asset: Option<&str>) -> rusqlite::Result<String> {
    Ok(match asset {
        Some(a) => conn
            .query_row("SELECT name FROM assets WHERE id = ?1", [a], |r| r.get(0))
            .optional()?
            .unwrap_or_default(),
        None => String::new(),
    })
}

fn source_of_asset(conn: &Connection, asset: Option<&str>) -> rusqlite::Result<Option<String>> {
    Ok(match asset {
        Some(a) => conn
            .query_row(
                "SELECT id FROM sources WHERE asset_id = ?1 ORDER BY created_at LIMIT 1",
                [a],
                |r| r.get(0),
            )
            .optional()?,
        None => None,
    })
}

fn evidence_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(
        String,
        String,
        Option<String>,
        Option<String>,
        Option<i64>,
        Option<i64>,
        Option<i64>,
        Option<String>,
        String,
        String,
        i64,
    )> = conn
        .query_row(
            "SELECT kind, text, asset_id, source_id, char_start, char_end, page, note, author, state, created_at
             FROM evidence WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            },
        )
        .optional()?;
    let Some((kind, text, asset, source, cs, ce, page, note, author, state, at)) = found else {
        return Ok(Vec::new());
    };
    if state == "rejected" {
        return Ok(Vec::new());
    }
    let title = match source.as_deref() {
        Some(s) => conn
            .query_row(
                "SELECT json_extract(fields, '$.title') FROM sources WHERE id = ?1",
                [s],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .unwrap_or_default(),
        None => String::new(),
    };
    let title = if title.is_empty() {
        asset_name(conn, asset.as_deref())?
    } else {
        title
    };
    let title = if title.is_empty() {
        "Your observation".to_string()
    } else {
        title
    };
    let ai = author.contains("assistant");
    let body = match note {
        Some(n) if !n.is_empty() => format!("{text}\n{n}"),
        _ => text,
    };
    let mut r = Row::new(FindKind::Evidence, id, title, body);
    r.source_id = source.clone();
    r.asset_id = asset.clone();
    r.at = Some(at);
    r.ai = ai;
    r.own = !ai;
    r.person = ai.then(|| "assistant".to_string());
    r.part = kind;
    r.place.asset_id = asset;
    r.place.source_id = source;
    r.place.page = opt_u32(page);
    r.place.char_start = opt_u32(cs);
    r.place.char_end = opt_u32(ce);
    Ok(vec![r])
}

fn highlight_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, Option<i64>, i64, i64, String, i64)> = conn
        .query_row(
            "SELECT asset_id, page, char_start, char_end, text, created_at FROM highlights
             WHERE id = ?1 AND removed_at IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
        )
        .optional()?;
    let Some((asset, page, cs, ce, text, at)) = found else {
        return Ok(Vec::new());
    };
    let mut r = Row::new(FindKind::Highlight, id, asset_name(conn, Some(&asset))?, text);
    r.source_id = source_of_asset(conn, Some(&asset))?;
    r.asset_id = Some(asset.clone());
    r.at = Some(at);
    r.own = true;
    r.place.asset_id = Some(asset);
    r.place.source_id = r.source_id.clone();
    r.place.page = opt_u32(page);
    r.place.char_start = opt_u32(Some(cs));
    r.place.char_end = opt_u32(Some(ce));
    Ok(vec![r])
}

fn note_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, Option<String>, Option<i64>, String, i64)> = conn
        .query_row(
            "SELECT asset_id, highlight_id, page, text, updated_at FROM source_notes
             WHERE id = ?1 AND removed_at IS NULL",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((asset, hl, page, text, at)) = found else {
        return Ok(Vec::new());
    };
    let at_chars: Option<(i64, i64)> = match hl {
        Some(h) => conn
            .query_row(
                "SELECT char_start, char_end FROM highlights WHERE id = ?1",
                [h],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?,
        None => None,
    };
    let mut r = Row::new(FindKind::Note, id, asset_name(conn, Some(&asset))?, text);
    r.source_id = source_of_asset(conn, Some(&asset))?;
    r.asset_id = Some(asset.clone());
    r.at = Some(at);
    r.own = true;
    r.place.asset_id = Some(asset);
    r.place.source_id = r.source_id.clone();
    r.place.page = opt_u32(page);
    r.place.char_start = opt_u32(at_chars.map(|c| c.0));
    r.place.char_end = opt_u32(at_chars.map(|c| c.1));
    Ok(vec![r])
}

fn claim_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT text, kind, updated_at FROM claims WHERE id = ?1 AND withdrawn = 0",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((text, kind, at)) = found else {
        return Ok(Vec::new());
    };
    let mut r = Row::new(
        FindKind::Claim,
        id,
        format!("Claim ({})", kind.replace('_', " ")),
        text,
    );
    r.at = Some(at);
    r.own = true;
    Ok(vec![r])
}

fn comment_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, String, String, String, String, i64)> = conn
        .query_row(
            "SELECT document_id, segment_id, quote, text, author, status, updated_at FROM paper_comments WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    let Some((doc, seg, quote, text, author, status, at)) = found else {
        return Ok(Vec::new());
    };
    if status == "dismissed" {
        return Ok(Vec::new());
    }
    // A comment its writer withdrew is not found; an edited one is found by its words now
    // (ADR-0066).
    let withdrawn: Option<i64> = conn
        .query_row(
            "SELECT withdrawn_at FROM paper_comments WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .unwrap_or(None);
    if withdrawn.is_some() {
        return Ok(Vec::new());
    }
    let edited: Option<String> = conn
        .query_row(
            "SELECT text FROM paper_comment_edits WHERE comment_id = ?1 ORDER BY seq DESC LIMIT 1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .unwrap_or(None);
    let mut body = edited.unwrap_or(text);
    let mut st = conn.prepare("SELECT text FROM paper_comment_replies WHERE comment_id = ?1 ORDER BY seq")?;
    for reply in st.query_map([id], |r| r.get::<_, String>(0))? {
        body.push('\n');
        body.push_str(&reply?);
    }
    let ai = author == "assistant";
    let mut r = Row::new(FindKind::Comment, id, format!("On “{quote}”"), body);
    r.at = Some(at);
    r.ai = ai;
    r.own = !ai;
    r.person = ai.then(|| "assistant".to_string());
    r.place.document_id = Some(doc);
    r.place.segment_id = Some(seg);
    Ok(vec![r])
}

fn concept_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, i64)> = conn
        .query_row(
            "SELECT term, definition, updated_at FROM concepts WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((term, def, at)) = found else {
        return Ok(Vec::new());
    };
    let mut r = Row::new(FindKind::Concept, id, term, def);
    r.at = Some(at);
    r.own = true;
    Ok(vec![r])
}

fn question_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, Option<String>, String, i64)> = conn
        .query_row(
            "SELECT text, note, status, updated_at FROM questions WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()?;
    let Some((text, note, status, at)) = found else {
        return Ok(Vec::new());
    };
    let body = match note {
        Some(n) if !n.is_empty() => format!("{text}\n{n}"),
        _ => text,
    };
    let mut r = Row::new(FindKind::Question, id, format!("Question ({status})"), body);
    r.at = Some(at);
    r.own = true;
    Ok(vec![r])
}

fn learning_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, Option<String>, Option<String>, i64)> = conn
        .query_row(
            "SELECT kind, text, before, concept_id, created_at FROM learning_entries WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((kind, text, before, concept, at)) = found else {
        return Ok(Vec::new());
    };
    let title = match kind.as_str() {
        "position" => "Your position",
        "reflection" => "Your reflection",
        "misconception" => "A misconception you corrected",
        _ => "A self-check",
    };
    let body = match before {
        Some(b) if !b.is_empty() => format!("{text}\n{b}"),
        _ => text,
    };
    let mut r = Row::new(FindKind::Learning, id, title.to_string(), body);
    r.at = Some(at);
    r.own = true;
    r.part = concept.unwrap_or_default();
    Ok(vec![r])
}

fn capture_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, Option<String>, String, Option<String>, i64)> = conn
        .query_row(
            "SELECT asset_id, source_id, url, title, captured_at FROM captures WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()?;
    let Some((asset, source, url, title, at)) = found else {
        return Ok(Vec::new());
    };
    let mut r = Row::new(FindKind::Capture, id, title.unwrap_or_else(|| url.clone()), url);
    r.asset_id = Some(asset.clone());
    r.source_id = source.clone();
    r.at = Some(at);
    r.place.asset_id = Some(asset);
    r.place.source_id = source;
    Ok(vec![r])
}

fn ai_rows(conn: &Connection, session: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, Option<i64>)> = conn
        .query_row(
            "SELECT mode, model_name, deleted_at FROM ai_sessions WHERE id = ?1",
            [session],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((mode, model, deleted)) = found else {
        return Ok(Vec::new());
    };
    if deleted.is_some() {
        return Ok(Vec::new());
    }
    let mut st = conn.prepare(
        "SELECT id, role, content, created_at FROM ai_messages
         WHERE session_id = ?1 AND content IS NOT NULL AND length(content) > 0 ORDER BY seq",
    )?;
    let msgs: Vec<(String, String, String, i64)> = st
        .query_map([session], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::new();
    for (mid, role, content, at) in msgs {
        let ai = role == "assistant";
        let title = if ai {
            format!("AI answer · {model} · {mode}")
        } else {
            format!("Your question to the AI · {mode}")
        };
        let mut r = Row::new(FindKind::Ai, session, title, content);
        r.part = mid.clone();
        r.at = Some(at);
        r.ai = ai;
        r.person = ai.then(|| "assistant".to_string());
        r.place.session_id = Some(session.to_string());
        r.place.record_id = Some(mid);
        out.push(r);
    }
    Ok(out)
}

fn code_rows(conn: &Connection, id: &str) -> rusqlite::Result<Vec<Row>> {
    let found: Option<(String, String, String, String, String, String, i64)> = conn
        .query_row(
            "SELECT kind, document_id, segment_id, language, code, stdout || char(10) || stderr, started_at
             FROM code_runs WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            },
        )
        .optional()?;
    let Some((kind, doc, seg, lang, code, output, at)) = found else {
        return Ok(Vec::new());
    };
    let title = if kind == "proof" {
        format!("Proof check ({lang})")
    } else {
        format!("Code run ({lang})")
    };
    let mut r = Row::new(FindKind::Code, id, title, format!("{code}\n{output}"));
    r.at = Some(at);
    r.place.document_id = Some(doc);
    r.place.segment_id = Some(seg);
    Ok(vec![r])
}

/// The rows of the record `id` (by its kind prefix), from the project's tables now.
fn rows_for(conn: &Connection, id: &str) -> rusqlite::Result<Option<Vec<Row>>> {
    let prefix = id.split('_').next().unwrap_or("");
    let has = |t: &str| table_exists(conn, t);
    Ok(Some(match prefix {
        "doc" => paper_rows(conn, id)?,
        "src" => source_rows(conn, id)?,
        "evd" => evidence_rows(conn, id)?,
        "hlt" if has("highlights") => highlight_rows(conn, id)?,
        "nte" if has("source_notes") => note_rows(conn, id)?,
        "clm" => claim_rows(conn, id)?,
        "cmt" if has("paper_comments") => comment_rows(conn, id)?,
        "cpt" => concept_rows(conn, id)?,
        "qst" => question_rows(conn, id)?,
        "rfl" => learning_rows(conn, id)?,
        "cap" => capture_rows(conn, id)?,
        "ais" => ai_rows(conn, id)?,
        "crn" if has("code_runs") => code_rows(conn, id)?,
        _ => return Ok(None),
    }))
}

/// Write the rows of one record again from its tables. `who` names the person when the
/// record has none recorded yet (the actor of the event that announced it).
pub fn reindex(conn: &Connection, id: &str, who: Option<&str>) -> rusqlite::Result<bool> {
    // A message names its session: the whole conversation is written again.
    let id: String = if id.starts_with("msg_") {
        match conn
            .query_row("SELECT session_id FROM ai_messages WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?
        {
            Some(s) => s,
            None => return Ok(false),
        }
    } else {
        id.to_string()
    };
    let Some(rows) = rows_for(conn, &id)? else {
        return Ok(false);
    };
    let kept: Option<String> = conn
        .query_row(
            "SELECT person FROM find_rows WHERE record_id = ?1 AND person IS NOT NULL AND person != 'assistant' LIMIT 1",
            [&id],
            |r| r.get(0),
        )
        .optional()?;
    remove(conn, &id, true)?;
    let who = kept.or(who.map(str::to_string));
    for mut r in rows {
        if r.person.is_none() && r.kind != FindKind::Paper {
            r.person = who.clone();
        }
        insert(conn, &r)?;
    }
    if id.starts_with("doc_") {
        index_versions(conn, &id)?;
    }
    Ok(true)
}

/// Every record id of the kinds indexed here, from the project's tables.
fn all_ids(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut ids = Vec::new();
    let tables: [(&str, &str); 13] = [
        ("documents", "SELECT id FROM documents"),
        ("sources", "SELECT id FROM sources"),
        ("evidence", "SELECT id FROM evidence"),
        ("highlights", "SELECT id FROM highlights"),
        ("source_notes", "SELECT id FROM source_notes"),
        ("claims", "SELECT id FROM claims"),
        ("paper_comments", "SELECT id FROM paper_comments"),
        ("concepts", "SELECT id FROM concepts"),
        ("questions", "SELECT id FROM questions"),
        ("learning_entries", "SELECT id FROM learning_entries"),
        ("captures", "SELECT id FROM captures"),
        ("ai_sessions", "SELECT id FROM ai_sessions"),
        ("code_runs", "SELECT id FROM code_runs"),
    ];
    for (t, sql) in tables {
        if !table_exists(conn, t) {
            continue;
        }
        let mut st = conn.prepare(sql)?;
        for id in st.query_map([], |r| r.get::<_, String>(0))? {
            ids.push(id?);
        }
    }
    Ok(ids)
}

/// Who first acted on each record, from the project's record.
fn first_actors(conn: &Connection) -> rusqlite::Result<HashMap<String, String>> {
    let mut st = conn.prepare(
        "SELECT record_id, actor, min(seq) FROM audit WHERE record_id IS NOT NULL GROUP BY record_id",
    )?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = HashMap::new();
    for row in rows {
        let (id, actor) = row?;
        if let Ok(a) = serde_json::from_str::<Actor>(&actor) {
            out.insert(id, person_of(&a));
        }
    }
    Ok(out)
}

/// Drop the index and write it again from the project's tables. Returns rows written.
pub fn rebuild(conn: &mut Connection) -> rusqlite::Result<usize> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM find_fts", [])?;
    tx.execute("DELETE FROM find_rows", [])?;
    tx.execute("DELETE FROM find_state", [])?;
    let who = first_actors(&tx)?;
    for id in all_ids(&tx)? {
        reindex(&tx, &id, who.get(&id).map(String::as_str))?;
    }
    tx.execute(
        "INSERT INTO find_state (key, value) VALUES ('built', ?1)",
        [INDEX_VERSION],
    )?;
    let n: i64 = tx.query_row("SELECT count(*) FROM find_rows", [], |r| r.get(0))?;
    tx.commit()?;
    Ok(n as usize)
}

/// Build the index if it was never built, or was built by an older Folio (on project open).
pub fn ensure_built(conn: &mut Connection) -> rusqlite::Result<bool> {
    let built: Option<String> = conn
        .query_row("SELECT value FROM find_state WHERE key = 'built'", [], |r| {
            r.get(0)
        })
        .optional()?;
    if built.as_deref() == Some(INDEX_VERSION) {
        return Ok(false);
    }
    rebuild(conn)?;
    Ok(true)
}

/// Keeps the index current from one project's events.
pub struct FindProjection {
    conn: Connection,
    stream: String,
    /// Records named in this dispatch pass, written once each at its end.
    pending: Vec<(String, Option<String>)>,
}

impl FindProjection {
    pub fn new(conn: Connection, project: csm::Id<csm::kinds::Project>) -> Self {
        Self {
            conn,
            stream: project.to_string(),
            pending: Vec::new(),
        }
    }
}

impl Subscriber for FindProjection {
    fn deliver(&mut self, d: &EventDelivery) -> Result<(), String> {
        if d.stream != self.stream {
            return Ok(());
        }
        if let Some(id) = d.event.record_id.as_deref() {
            if !self.pending.iter().any(|(p, _)| p == id) {
                self.pending
                    .push((id.to_string(), Some(person_of(&d.event.actor))));
            }
        }
        Ok(())
    }

    fn flush(&mut self) -> Result<(), String> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction().map_err(|e| e.to_string())?;
        for (id, who) in &self.pending {
            reindex(&tx, id, who.as_deref()).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())?;
        self.pending.clear();
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// Searching

fn place_of(json: &str) -> FindPlace {
    serde_json::from_str(json).unwrap_or_default()
}

/// The marked snippet that shows a match: the body's, or the title's when only it matched.
fn shown(title_hl: String, body_snip: String) -> String {
    if body_snip.contains(MATCH_START) || !title_hl.contains(MATCH_START) {
        body_snip
    } else {
        title_hl
    }
}

/// Which source a filter names: (source id, asset id).
fn resolve_source(conn: &Connection, s: &str) -> rusqlite::Result<(Option<String>, Option<String>)> {
    if s.starts_with("ast_") {
        let src = source_of_asset(conn, Some(s))?;
        return Ok((src, Some(s.to_string())));
    }
    let asset: Option<String> = conn
        .query_row("SELECT asset_id FROM sources WHERE id = ?1", [s], |r| r.get(0))
        .optional()?
        .flatten();
    Ok((Some(s.to_string()), asset))
}

struct Filters {
    kinds: HashSet<FindKind>,
    source: Option<(Option<String>, Option<String>)>,
    person: Option<String>,
    from: Option<i64>,
    to: Option<i64>,
}

fn find_rows_hits(conn: &Connection, fts: &str, f: &Filters, per_group: u32) -> rusqlite::Result<Groups> {
    let mut sql = String::from(
        "SELECT r.kind, r.title, r.place, r.at, r.person, r.ai,
                highlight(find_fts, 0, ?2, ?3),
                snippet(find_fts, 1, ?2, ?3, '…', 18),
                bm25(find_fts, 2.0, 1.0) * (1.0 + 0.5 * r.own) AS score,
                r.source_id, r.asset_id
         FROM find_fts JOIN find_rows r ON r.rowid = find_fts.rowid
         WHERE find_fts MATCH ?1
           AND NOT (r.kind = 'paper_version' AND EXISTS (SELECT 1 FROM find_rows p
                WHERE p.record_id = r.record_id AND p.kind = 'paper' AND p.part = r.part AND p.digest = r.digest))",
    );
    sql.push_str(
        " AND (?4 IS NULL OR r.at >= ?4) AND (?5 IS NULL OR r.at < ?5) AND (?6 IS NULL OR r.person = ?6)
         ORDER BY score",
    );
    let mut st = conn.prepare_cached(&sql)?;
    let mut rows = st.query(params![
        fts,
        MATCH_START.to_string(),
        MATCH_END.to_string(),
        f.from,
        f.to,
        f.person
    ])?;
    let mut out: Groups = HashMap::new();
    while let Some(r) = rows.next()? {
        let Some(kind) = FindKind::parse(&r.get::<_, String>(0)?) else {
            continue;
        };
        if !f.kinds.contains(&kind) {
            continue;
        }
        if let Some((src, asset)) = &f.source {
            let rs: Option<String> = r.get(9)?;
            let ra: Option<String> = r.get(10)?;
            let hit = (src.is_some() && rs == *src) || (asset.is_some() && ra == *asset);
            if !hit {
                continue;
            }
        }
        let e = out.entry(kind).or_insert((0, Vec::new()));
        e.0 += 1;
        if e.1.len() as u32 >= per_group {
            continue;
        }
        let place = place_of(&r.get::<_, String>(2)?);
        let hit = FindHit {
            kind,
            title: r.get(1)?,
            snippet: shown(r.get(6)?, r.get(7)?),
            place,
            at: r.get(3)?,
            person: r.get(4)?,
            ai: r.get::<_, i64>(5)? == 1,
        };
        e.1.push((r.get(8)?, hit));
    }
    Ok(out)
}

/// Source text hits (from the passage index), split into source text and captured pages.
fn source_text_hits(conn: &Connection, fts: &str, f: &Filters, per_group: u32) -> rusqlite::Result<Groups> {
    // Passages match by their words only (a file's name is not its text).
    let fts = &format!("body : ({fts})");
    let want_text = f.kinds.contains(&FindKind::SourceText);
    let want_capture = f.kinds.contains(&FindKind::Capture);
    let mut out: Groups = HashMap::new();
    if !want_text && !want_capture {
        return Ok(out);
    }
    // Assets the filters allow (None: every asset).
    let mut allowed: Option<HashSet<String>> = None;
    let mut narrow = |set: HashSet<String>| {
        allowed = Some(match allowed.take() {
            Some(a) => a.intersection(&set).cloned().collect(),
            None => set,
        });
    };
    if let Some((src, asset)) = &f.source {
        let mut s = HashSet::new();
        if let Some(a) = asset {
            s.insert(a.clone());
        }
        if let Some(src) = src {
            if let Some(a) = conn
                .query_row("SELECT asset_id FROM sources WHERE id = ?1", [src], |r| {
                    r.get::<_, Option<String>>(0)
                })
                .optional()?
                .flatten()
            {
                s.insert(a);
            }
        }
        narrow(s);
    }
    if f.from.is_some() || f.to.is_some() {
        let mut st = conn.prepare("SELECT id FROM assets WHERE created_at >= ?1 AND created_at < ?2")?;
        let s: HashSet<String> = st
            .query_map(
                params![f.from.unwrap_or(i64::MIN), f.to.unwrap_or(i64::MAX)],
                |r| r.get(0),
            )?
            .collect::<Result<_, _>>()?;
        narrow(s);
    }
    if let Some(p) = &f.person {
        let mut st = conn.prepare(
            "SELECT record_id, actor FROM audit WHERE event_type = 'asset.imported' AND record_id IS NOT NULL",
        )?;
        let mut s = HashSet::new();
        for row in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (id, actor) = row?;
            if serde_json::from_str::<Actor>(&actor).is_ok_and(|a| person_of(&a) == *p) {
                s.insert(id);
            }
        }
        narrow(s);
    }
    if allowed.as_ref().is_some_and(HashSet::is_empty) {
        return Ok(out);
    }
    let captured: HashSet<String> = if table_exists(conn, "captures") {
        let mut st = conn.prepare("SELECT asset_id FROM captures")?;
        let s = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
        s
    } else {
        HashSet::new()
    };
    // Counted without reading any text; then the best passages are chosen by rank alone, and
    // only those are read (snippet, place) — the expensive part never runs over every match.
    let split = allowed.is_some() || !captured.is_empty();
    let ok = |a: &str| allowed.as_ref().is_none_or(|s| s.contains(a));
    let kind_of = |a: &str| {
        if captured.contains(a) {
            FindKind::Capture
        } else {
            FindKind::SourceText
        }
    };
    let wanted =
        |k: FindKind| (k == FindKind::Capture && want_capture) || (k == FindKind::SourceText && want_text);
    if split {
        let mut st = conn.prepare_cached(
            "SELECT asset_id, count(*) FROM search_index WHERE search_index MATCH ?1 GROUP BY asset_id",
        )?;
        let counts: Vec<(String, u64)> = st
            .query_map([fts], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
            .collect::<Result<_, _>>()?;
        for (a, n) in &counts {
            let k = kind_of(a);
            if ok(a) && wanted(k) {
                out.entry(k).or_insert((0, Vec::new())).0 += n;
            }
        }
    } else if want_text {
        let mut st = conn.prepare_cached("SELECT count(*) FROM search_index WHERE search_index MATCH ?1")?;
        let n: i64 = st.query_row([fts], |r| r.get(0))?;
        if n > 0 {
            out.insert(FindKind::SourceText, (n as u64, Vec::new()));
        }
    }
    if out.is_empty() {
        return Ok(out);
    }
    // The best passages by rank (rowid and score only).
    let mut chosen: Vec<(i64, f64)> = Vec::new();
    if split {
        let mut st = conn.prepare_cached(
            "SELECT rowid, asset_id, bm25(search_index, 0.0, 0.0, 2.0, 1.0) AS score
             FROM search_index WHERE search_index MATCH ?1 ORDER BY score",
        )?;
        let mut rows = st.query([fts])?;
        let mut filled: HashMap<FindKind, u32> = HashMap::new();
        while let Some(r) = rows.next()? {
            let a: String = r.get(1)?;
            let k = kind_of(&a);
            if !ok(&a) || !wanted(k) {
                continue;
            }
            let n = filled.entry(k).or_insert(0);
            if *n < per_group {
                *n += 1;
                chosen.push((r.get(0)?, r.get(2)?));
            }
            if filled.values().sum::<u32>() >= per_group * 2 {
                break;
            }
        }
    } else {
        let mut st = conn.prepare_cached(
            "SELECT rowid, bm25(search_index, 0.0, 0.0, 2.0, 1.0) AS score
             FROM search_index WHERE search_index MATCH ?1 ORDER BY score LIMIT ?2",
        )?;
        chosen = st
            .query_map(params![fts, per_group], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<_, _>>()?;
    }
    let mut st = conn.prepare_cached(
        "SELECT i.asset_id, i.name, i.seq, snippet(search_index, 3, ?2, ?3, '…', 18),
                s.char_start, s.char_end, s.page, a.created_at
         FROM search_index i
         JOIN asset_segments s ON s.asset_id = i.asset_id AND s.seq = i.seq
         JOIN assets a ON a.id = i.asset_id
         WHERE search_index MATCH ?1 AND i.rowid = ?4",
    )?;
    let mut sources: HashMap<String, Option<String>> = HashMap::new();
    for (rowid, score) in chosen {
        let found = st
            .query_row(
                params![fts, MATCH_START.to_string(), MATCH_END.to_string(), rowid],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, Option<i64>>(4)?,
                        r.get::<_, Option<i64>>(5)?,
                        r.get::<_, Option<i64>>(6)?,
                        r.get::<_, i64>(7)?,
                    ))
                },
            )
            .optional()?;
        let Some((asset, name, seq, snippet, cs, ce, page, at)) = found else {
            continue;
        };
        let k = kind_of(&asset);
        let Some(e) = out.get_mut(&k) else { continue };
        let src = match sources.get(&asset) {
            Some(s) => s.clone(),
            None => {
                let s = source_of_asset(conn, Some(&asset))?;
                sources.insert(asset.clone(), s.clone());
                s
            }
        };
        e.1.push((
            score,
            FindHit {
                kind: k,
                title: name,
                snippet,
                place: FindPlace {
                    asset_id: Some(asset.clone()),
                    source_id: src,
                    page: opt_u32(page),
                    char_start: opt_u32(cs),
                    char_end: opt_u32(ce),
                    record_id: Some(format!("{asset}#{seq}")),
                    ..Default::default()
                },
                at: Some(at),
                person: None,
                ai: false,
            },
        ));
    }
    Ok(out)
}

/// Search everything in the project.
pub fn find(conn: &Connection, q: &FindQuery) -> rusqlite::Result<FindResults> {
    let started = Instant::now();
    let Some(fts) = fts_query(&q.text) else {
        return Ok(FindResults {
            query: q.text.clone(),
            groups: Vec::new(),
            total: 0,
            elapsed_ms: 0,
        });
    };
    let mut kinds: HashSet<FindKind> = if q.kinds.is_empty() {
        FindKind::ALL
            .into_iter()
            .filter(|k| *k != FindKind::PaperVersion)
            .collect()
    } else {
        q.kinds.iter().copied().collect()
    };
    if q.versions {
        kinds.insert(FindKind::PaperVersion);
    } else if !q.kinds.contains(&FindKind::PaperVersion) {
        kinds.remove(&FindKind::PaperVersion);
    }
    let source = match q.source.as_deref().filter(|s| !s.is_empty()) {
        Some(s) => Some(resolve_source(conn, s)?),
        None => None,
    };
    let f = Filters {
        kinds,
        source,
        person: q.person.clone().filter(|p| !p.is_empty()),
        from: q.from,
        to: q.to,
    };
    let per = q.per_group.unwrap_or(DEFAULT_PER_GROUP).clamp(1, MAX_PER_GROUP);
    let mut all = if table_exists(conn, "find_fts") {
        find_rows_hits(conn, &fts, &f, per)?
    } else {
        HashMap::new()
    };
    for (k, v) in source_text_hits(conn, &fts, &f, per)? {
        let e = all.entry(k).or_insert((0, Vec::new()));
        e.0 += v.0;
        e.1.extend(v.1);
    }
    let mut groups: Vec<FindGroup> = Vec::new();
    let mut total = 0;
    for k in FindKind::ALL {
        let Some((n, mut hits)) = all.remove(&k) else {
            continue;
        };
        if n == 0 {
            continue;
        }
        hits.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        total += n;
        groups.push(FindGroup {
            kind: k,
            label: k.label().to_string(),
            total: n,
            hits: hits.into_iter().map(|(_, h)| h).collect(),
        });
    }
    Ok(FindResults {
        query: q.text.clone(),
        groups,
        total,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

// ---------------------------------------------------------------------------------------------
// Across projects (from the library)

pub fn grant(policy: &mut Policy) {
    policy.grant(SHARE, &[ActorClass::User]);
    policy.grant(ZIM_FULLTEXT, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: SHARE,
        scope: Scope::App,
        handler: share,
    });
    core.register(CommandSpec {
        command_type: ZIM_FULLTEXT,
        scope: Scope::App,
        handler: zim_fulltext,
    });
}

/// Queue whole-article indexing of an installed encyclopedia (once: a request while it is
/// queued or running returns that task).
fn zim_fulltext(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    if !payload.is_null() && payload != &json!({}) {
        return Err(ctx.error(ErrorCode::ValidationPayload, "This takes no options."));
    }
    let id = ctx
        .target()
        .map(|t| t.record_id.clone())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which encyclopedia."))?;
    let pack = crate::reference::installed(ctx.tx())
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not read the packs."))?
        .into_iter()
        .find(|(v, _)| v.id == id)
        .map(|(v, _)| v)
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That pack is not installed."))?;
    if pack.kind != csm::PackKind::Encyclopedia {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That pack is not an encyclopedia."));
    }
    let live: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT id FROM tasks WHERE kind = ?1 AND state IN ('queued', 'running')
             AND json_extract(input, '$.pack_id') = ?2 LIMIT 1",
            params![ZIM_FULLTEXT_TASK, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not read the tasks."))?;
    if let Some(task) = live {
        return Ok(json!({ "pack_id": id, "task_id": task, "already": true }));
    }
    let actor = ctx.actor().clone();
    let task = crate::tasks::enqueue(
        ctx.tx(),
        &actor,
        "reference",
        crate::tasks::NewTask {
            project_id: None,
            kind: ZIM_FULLTEXT_TASK,
            class: csm::ResourceClass::Extract,
            label: &format!("Index the whole articles of {}", pack.name),
            input: json!({ "pack_id": id }),
        },
    )
    .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not queue the indexing."))?;
    let out = json!({ "pack_id": id, "task_id": task.id, "already": false });
    ctx.emit("reference.pack.fulltext_requested", Some(id), None, out.clone());
    Ok(out)
}

fn share(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ShareInSearch = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Say whether to include this project in searches from the library.",
        )
    })?;
    let id = ctx
        .target()
        .map(|t| t.record_id.clone())
        .filter(|r| r.parse::<csm::Id<csm::kinds::Project>>().is_ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Say which project this is for."))?;
    let exists: bool = ctx
        .tx()
        .query_row("SELECT 1 FROM projects WHERE id = ?1", [&id], |_| Ok(()))
        .optional()
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not read the projects."))?
        .is_some();
    if !exists {
        return Err(ctx.error(ErrorCode::NotFoundRecord, "That project does not exist."));
    }
    ctx.tx()
        .execute(
            "INSERT INTO library_search (project_id, shared, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (project_id) DO UPDATE SET shared = excluded.shared, updated_at = excluded.updated_at",
            params![id, p.shared as i64, csm::now_ms()],
        )
        .map_err(|_| ctx.error(ErrorCode::InternalInvariant, "Could not save that choice."))?;
    let out = json!({ "project_id": id, "shared": p.shared });
    ctx.emit("project.search_shared", Some(id), None, out.clone());
    Ok(out)
}

/// Projects included in searches from the library.
pub fn shared_projects(app: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut st = app.prepare("SELECT project_id FROM library_search WHERE shared = 1")?;
    let s = st.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?;
    Ok(s)
}

/// Open a project's database to read only (never migrated, never written).
fn open_read_only(path: &Path) -> Option<Connection> {
    let c = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    storage::harden(&c).ok()?;
    c.busy_timeout(std::time::Duration::from_secs(2)).ok()?;
    Some(c)
}

/// Search the papers, source details and source text of every project the student included,
/// each read in place from its own database (read-only; nothing is copied between projects).
pub fn library(
    app: &Connection,
    root: &Path,
    text: &str,
    per_project: u32,
) -> rusqlite::Result<LibrarySearch> {
    let started = Instant::now();
    let shared = shared_projects(app)?;
    let mut st = app
        .prepare("SELECT id, name FROM projects ORDER BY COALESCE(last_opened_at, created_at) DESC, name")?;
    let all: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let fts = fts_query(text);
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(fold)
        .collect();
    let mut projects = Vec::new();
    let mut not_shared = 0;
    for (id, name) in all {
        if !shared.contains(&id) {
            not_shared += 1;
            continue;
        }
        let folded = fold(&name);
        let name_matched = !words.is_empty() && words.iter().all(|w| folded.contains(w.as_str()));
        let mut entry = LibraryProjectHits {
            project_id: id.clone(),
            project_name: name,
            name_matched,
            total: 0,
            hits: Vec::new(),
            problem: None,
        };
        let path = root.join("projects").join(&id).join("project.sqlite");
        match (open_read_only(&path), &fts) {
            (None, _) => entry.problem = Some("Its folder could not be read.".into()),
            (Some(_), None) => {}
            (Some(conn), Some(_)) => {
                let q = FindQuery {
                    text: text.to_string(),
                    kinds: vec![
                        FindKind::Paper,
                        FindKind::Source,
                        FindKind::SourceText,
                        FindKind::Capture,
                    ],
                    per_group: Some(per_project),
                    ..Default::default()
                };
                match find(&conn, &q) {
                    Ok(r) => {
                        if !table_exists(&conn, "find_fts") {
                            entry.problem = Some(
                                "Only its sources were searched: open it once in this version of Folio to search its papers too.".into(),
                            );
                        }
                        entry.total = r.total;
                        let mut hits: Vec<FindHit> = r.groups.into_iter().flat_map(|g| g.hits).collect();
                        hits.truncate(per_project as usize);
                        entry.hits = hits;
                    }
                    Err(_) => entry.problem = Some("Its index could not be read.".into()),
                }
            }
        }
        if entry.name_matched || entry.total > 0 || entry.problem.is_some() {
            projects.push(entry);
        }
    }
    Ok(LibrarySearch {
        query: text.to_string(),
        projects,
        not_shared,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

/// Lower case without accents (for matching a project's name).
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_becomes_quoted_terms_phrases_and_prefixes() {
        assert_eq!(fts_query("river sedim").as_deref(), Some("\"river\" \"sedim\"*"));
        assert_eq!(
            fts_query("river sediment ").as_deref(),
            Some("\"river\" \"sediment\"")
        );
        assert_eq!(
            fts_query("\"rising sea levels\" coast").as_deref(),
            Some("\"rising sea levels\" \"coast\"*")
        );
        assert_eq!(fts_query("clim* data").as_deref(), Some("\"clim\"* \"data\"*"));
        assert_eq!(fts_query("ab").as_deref(), Some("\"ab\""));
        assert_eq!(fts_query("  -- ").as_deref(), None);
        // Syntax is never passed through.
        assert_eq!(
            fts_query("a OR b NEAR(c) col:d").as_deref(),
            Some("\"a\" \"OR\" \"b\" \"NEAR\" \"c\" \"col\" \"d\"")
        );
        assert_eq!(fts_query("“smart quotes”").as_deref(), Some("\"smart quotes\""));
        assert_eq!(
            fts_query("\"unclosed phrase").as_deref(),
            Some("\"unclosed phrase\"")
        );
    }
}

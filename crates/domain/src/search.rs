//! `search` projection (T3.6): full-text search over extracted text with SQLite FTS5.
//!
//! A projection, not an owner: it reads `assets` / `asset_segments` and writes only its own
//! `search_index` table. It is kept current by the event dispatcher ([`SearchProjection`] is a
//! subscriber) and can be rebuilt from scratch at any time ([`rebuild`]) with identical results.

use rusqlite::{params, Connection};

use csm::{kinds, EventDelivery, Id, SearchHit, SearchResults, TextLocator, MATCH_END, MATCH_START};
use storage::Migration;

use crate::outbox::Subscriber;

/// Project-database migration: the FTS5 index.
pub const SEARCH_V1: Migration = Migration {
    version: 4,
    name: "search_index",
    sql: "
        CREATE VIRTUAL TABLE search_index USING fts5(
            asset_id UNINDEXED,
            seq UNINDEXED,
            name,
            body,
            tokenize = 'unicode61 remove_diacritics 2'
        );
    ",
};

/// Re-index one asset from its canonical segments (idempotent: safe to repeat).
pub fn index_asset(conn: &Connection, asset: Id<kinds::SourceAsset>) -> rusqlite::Result<usize> {
    let id = asset.to_string();
    conn.execute("DELETE FROM search_index WHERE asset_id = ?1", [&id])?;
    conn.execute(
        "INSERT INTO search_index (asset_id, seq, name, body)
         SELECT s.asset_id, s.seq, a.name, s.text FROM asset_segments s JOIN assets a ON a.id = s.asset_id
         WHERE s.asset_id = ?1 AND a.extraction = 'extracted'
         ORDER BY s.seq",
        [&id],
    )
}

pub fn remove_asset(conn: &Connection, asset: Id<kinds::SourceAsset>) -> rusqlite::Result<usize> {
    conn.execute(
        "DELETE FROM search_index WHERE asset_id = ?1",
        [asset.to_string()],
    )
}

/// Drop the whole index and rebuild it from canonical records. Returns segments indexed.
pub fn rebuild(conn: &mut Connection) -> rusqlite::Result<usize> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute("DELETE FROM search_index", [])?;
    let n = tx.execute(
        "INSERT INTO search_index (asset_id, seq, name, body)
         SELECT s.asset_id, s.seq, a.name, s.text FROM asset_segments s JOIN assets a ON a.id = s.asset_id
         WHERE a.extraction = 'extracted'
         ORDER BY s.asset_id, s.seq",
        [],
    )?;
    tx.commit()?;
    Ok(n)
}

/// Search. The user's text is never passed to FTS5 as syntax: each word becomes a quoted term,
/// the last one a prefix (search as you type). Ranked by BM25, then by position for stability.
pub fn query(conn: &Connection, text: &str, limit: u32) -> rusqlite::Result<SearchResults> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(12)
        .map(|w| w.replace('"', ""))
        .collect();
    if words.is_empty() {
        return Ok(SearchResults {
            query: text.to_string(),
            hits: Vec::new(),
            truncated: false,
        });
    }
    let last = words.len() - 1;
    let fts = words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i == last {
                format!("\"{w}\"*")
            } else {
                format!("\"{w}\"")
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut st = conn.prepare(
        "SELECT i.asset_id, i.name, i.seq,
                snippet(search_index, 3, ?2, ?3, '…', 16),
                s.line_start, s.line_end, s.char_start, s.char_end, s.page
         FROM search_index i
         JOIN asset_segments s ON s.asset_id = i.asset_id AND s.seq = i.seq
         WHERE search_index MATCH ?1
         ORDER BY bm25(search_index, 0.0, 0.0, 2.0, 1.0), i.asset_id, i.seq
         LIMIT ?4",
    )?;
    let rows = st.query_map(
        params![fts, MATCH_START.to_string(), MATCH_END.to_string(), limit + 1],
        |r| {
            let id: String = r.get(0)?;
            Ok((
                id,
                r.get::<_, String>(1)?,
                r.get::<_, u32>(2)?,
                r.get::<_, String>(3)?,
                TextLocator {
                    line_start: r.get(4)?,
                    line_end: r.get(5)?,
                    char_start: r.get(6)?,
                    char_end: r.get(7)?,
                    page: r.get(8)?,
                },
            ))
        },
    )?;
    let mut hits = Vec::new();
    for row in rows {
        let (id, asset_name, seq, snippet, locator) = row?;
        let Ok(asset_id) = id.parse() else { continue };
        hits.push(SearchHit {
            asset_id,
            asset_name,
            seq,
            snippet,
            locator,
        });
    }
    let truncated = hits.len() > limit as usize;
    hits.truncate(limit as usize);
    Ok(SearchResults {
        query: text.to_string(),
        hits,
        truncated,
    })
}

/// Keeps the index current from asset events on one project's stream.
pub struct SearchProjection {
    conn: Connection,
    stream: String,
}

impl SearchProjection {
    /// `conn` is a connection to the project database whose events this follows.
    pub fn new(conn: Connection, project: Id<kinds::Project>) -> Self {
        Self {
            conn,
            stream: project.to_string(),
        }
    }
}

impl Subscriber for SearchProjection {
    fn deliver(&mut self, d: &EventDelivery) -> Result<(), String> {
        if d.stream != self.stream {
            return Ok(());
        }
        let Some(id) = d
            .event
            .record_id
            .as_deref()
            .and_then(|r| r.parse::<Id<kinds::SourceAsset>>().ok())
        else {
            return Ok(());
        };
        let r = match d.event.event_type.as_str() {
            "asset.extraction_extracted" => index_asset(&self.conn, id).map(|_| ()),
            "asset.extraction_pending" | "asset.extraction_running" | "asset.extraction_failed" => {
                remove_asset(&self.conn, id).map(|_| ())
            }
            _ => Ok(()),
        };
        // An error leaves the event undelivered; it is retried on the next dispatch.
        r.map_err(|e| e.to_string())
    }
}

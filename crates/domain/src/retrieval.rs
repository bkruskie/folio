//! `retrieval`: choosing the source passages an assistant question is answered from.
//!
//! Two rankings, fused: the project's word search (the full-text index, as before) and, when an
//! embedding model is assigned, closeness in meaning (cosine similarity between the question's
//! vector and each passage's). Ranks are combined by reciprocal-rank fusion (k = 60), so neither
//! score's scale dominates. Every passage chosen carries why ([`csm::PassageWhy`]): which ranking
//! found it and at what rank; the exchange records it.
//!
//! Passage vectors are a cache, like the search index: derived from the project's text by a
//! named model, re-computable at any time, and never evidence of anything. They are keyed by the
//! passage text's SHA-256 and the embedding model's key (runtime, name and version or file
//! identity), so a changed model or a changed passage is simply a miss and is recomputed. The
//! host computes vectors outside the core lock and stores them here; nothing in the record
//! depends on them.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection};

use csm::{kinds, Id, Passage, PassageWhy, RankSource, TextLocator};
use storage::Migration;

use crate::assistant::digest;

/// Project-database migration: the passage vector cache, and how each exchange ended, how its
/// passages were found, and (Review) the paper it read.
pub const ASSIST_V2: Migration = Migration {
    version: 18,
    name: "assistant_retrieval_streaming",
    sql: "
        CREATE TABLE passage_vectors (
            model_key  TEXT NOT NULL,
            digest     TEXT NOT NULL,
            dim        INTEGER NOT NULL CHECK (dim > 0),
            vector     BLOB NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (model_key, digest)
        );
        ALTER TABLE ai_messages ADD COLUMN outcome TEXT
            CHECK (outcome IS NULL OR outcome IN ('complete','cancelled','failed'));
        ALTER TABLE ai_messages ADD COLUMN retrieval TEXT;
        ALTER TABLE ai_messages ADD COLUMN paper TEXT;
    ",
};

/// Most passages given to a model at once.
pub const MAX_PASSAGES: usize = 24;
/// Candidates taken from each ranking before fusion.
const CANDIDATES: usize = 60;
/// Reciprocal-rank fusion constant.
const RRF_K: f64 = 60.0;

const STOP: &[&str] = &[
    "the", "and", "for", "are", "but", "not", "you", "all", "any", "can", "had", "her", "was", "one", "our",
    "out", "has", "his", "how", "its", "may", "new", "now", "see", "who", "did", "does", "what", "where",
    "when", "which", "with", "that", "this", "from", "they", "them", "then", "than", "there", "these",
    "those", "about", "into", "over", "some", "such", "only", "also", "very", "will", "would", "could",
    "should", "their", "between", "these", "your", "have", "been", "were", "why",
];

/// The searchable words of a question (lowercase, no stop words, at most 16).
pub fn query_words(question: &str) -> Vec<String> {
    question
        .split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
        .filter(|w| w.chars().count() > 2 && !STOP.contains(&w.as_str()))
        .take(16)
        .collect()
}

/// One stored passage of a source file.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub asset_id: Id<kinds::SourceAsset>,
    pub asset_name: String,
    pub seq: u32,
    pub text: String,
    pub locator: TextLocator,
    pub digest: String,
}

fn candidate(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String, u32, String, TextLocator)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        TextLocator {
            line_start: r.get(4)?,
            line_end: r.get(5)?,
            char_start: r.get(6)?,
            char_end: r.get(7)?,
            page: r.get(8)?,
        },
    ))
}

fn collect(
    rows: impl Iterator<Item = rusqlite::Result<(String, String, u32, String, TextLocator)>>,
    scope: &[Id<kinds::SourceAsset>],
) -> rusqlite::Result<Vec<Candidate>> {
    let mut out = Vec::new();
    for row in rows {
        let (asset, asset_name, seq, text, locator) = row?;
        let Ok(asset_id) = asset.parse::<Id<kinds::SourceAsset>>() else {
            continue;
        };
        if !scope.is_empty() && !scope.contains(&asset_id) {
            continue;
        }
        out.push(Candidate {
            asset_id,
            asset_name,
            seq,
            digest: digest(&text),
            text,
            locator,
        });
    }
    Ok(out)
}

/// The word search's best passages for `question`, best first (an OR query over its words, each
/// quoted so nothing typed is read as search syntax).
pub fn by_words(
    conn: &Connection,
    question: &str,
    scope: &[Id<kinds::SourceAsset>],
) -> rusqlite::Result<Vec<Candidate>> {
    let words = query_words(question);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let fts = words
        .iter()
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" OR ");
    let fts = format!("body : ({fts})");
    let mut st = conn.prepare(
        "SELECT s.asset_id, a.name, s.seq, s.text, s.line_start, s.line_end, s.char_start, s.char_end, s.page
         FROM search_index i
         JOIN asset_segments s ON s.asset_id = i.asset_id AND s.seq = i.seq
         JOIN assets a ON a.id = s.asset_id
         WHERE search_index MATCH ?1
         ORDER BY bm25(search_index, 0.0, 0.0, 0.0, 1.0), s.asset_id, s.seq
         LIMIT 200",
    )?;
    let rows = st.query_map([fts], candidate)?;
    let mut out = collect(rows, scope)?;
    out.truncate(CANDIDATES);
    Ok(out)
}

/// Every stored passage in scope, in file order.
pub fn all_passages(conn: &Connection, scope: &[Id<kinds::SourceAsset>]) -> rusqlite::Result<Vec<Candidate>> {
    let mut st = conn.prepare(
        "SELECT s.asset_id, a.name, s.seq, s.text, s.line_start, s.line_end, s.char_start, s.char_end, s.page
         FROM asset_segments s JOIN assets a ON a.id = s.asset_id
         ORDER BY s.asset_id, s.seq",
    )?;
    let rows = st.query_map([], candidate)?;
    collect(rows, scope)
}

// ---------------------------------------------------------------------------------------------
// The vector cache

fn encode(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn decode(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

/// Passages in scope with no vector for `model_key` yet: up to `limit` distinct texts (digest,
/// text), and how many are missing in all.
pub fn missing(
    conn: &Connection,
    model_key: &str,
    scope: &[Id<kinds::SourceAsset>],
    limit: usize,
) -> rusqlite::Result<(Vec<(String, String)>, usize)> {
    let have = stored_digests(conn, model_key)?;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut total = 0usize;
    for c in all_passages(conn, scope)? {
        if have.contains(&c.digest) || !seen.insert(c.digest.clone()) {
            continue;
        }
        total += 1;
        if out.len() < limit {
            out.push((c.digest, c.text));
        }
    }
    Ok((out, total))
}

fn stored_digests(conn: &Connection, model_key: &str) -> rusqlite::Result<HashSet<String>> {
    let mut st = conn.prepare("SELECT digest FROM passage_vectors WHERE model_key = ?1")?;
    let rows = st.query_map([model_key], |r| r.get::<_, String>(0))?;
    rows.collect()
}

/// Store vectors computed by `model_key` for passage texts (by digest). A vector that is empty or
/// not finite is refused, not stored. Returns how many were stored.
pub fn store(conn: &Connection, model_key: &str, items: &[(String, Vec<f32>)]) -> rusqlite::Result<usize> {
    let now = csm::now_ms();
    let mut n = 0;
    for (d, v) in items {
        if v.is_empty() || v.iter().any(|x| !x.is_finite()) || d.len() != 64 {
            continue;
        }
        n += conn.execute(
            "INSERT OR REPLACE INTO passage_vectors (model_key, digest, dim, vector, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![model_key, d, v.len() as i64, encode(v), now],
        )?;
    }
    Ok(n)
}

/// Every stored vector for `model_key`, by digest.
pub fn vectors(conn: &Connection, model_key: &str) -> rusqlite::Result<HashMap<String, Vec<f32>>> {
    let mut st = conn.prepare("SELECT digest, vector FROM passage_vectors WHERE model_key = ?1")?;
    let rows = st.query_map([model_key], |r| {
        Ok((r.get::<_, String>(0)?, decode(&r.get::<_, Vec<u8>>(1)?)))
    })?;
    rows.collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f64 {
    let (mut dot, mut na, mut nb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (f64::from(*x), f64::from(*y));
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

// ---------------------------------------------------------------------------------------------
// Ranking

/// The question's vector and the model that made it.
pub struct QueryVector<'a> {
    pub model_key: &'a str,
    pub vector: &'a [f32],
}

/// What [`choose`] found.
pub struct Chosen {
    pub passages: Vec<Passage>,
    /// Passages in scope that had no vector (ranked by words only). 0 without embeddings.
    pub unembedded: u32,
}

/// The passages to give the model for `question`, within `budget_chars`: by words only when
/// `query` is None, else words and meaning fused. Numbered 1.. as the model will see them.
pub fn choose(
    conn: &Connection,
    question: &str,
    query: Option<QueryVector<'_>>,
    scope: &[Id<kinds::SourceAsset>],
    budget_chars: usize,
) -> rusqlite::Result<Chosen> {
    let lexical = by_words(conn, question, scope)?;
    let mut unembedded = 0u32;
    let mut semantic: Vec<(Candidate, f64)> = Vec::new();
    if let Some(q) = &query {
        let stored = vectors(conn, q.model_key)?;
        for c in all_passages(conn, scope)? {
            match stored.get(&c.digest) {
                Some(v) if v.len() == q.vector.len() => {
                    let sim = cosine(q.vector, v);
                    semantic.push((c, sim));
                }
                _ => unembedded += 1,
            }
        }
        semantic.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| a.0.asset_id.to_string().cmp(&b.0.asset_id.to_string()))
                .then_with(|| a.0.seq.cmp(&b.0.seq))
        });
        semantic.truncate(CANDIDATES);
    }

    // Fuse: key = (asset, seq).
    struct Entry {
        c: Candidate,
        words: Option<u32>,
        meaning: Option<u32>,
        sim: Option<f64>,
        score: f64,
    }
    let mut by_key: HashMap<(String, u32), Entry> = HashMap::new();
    for (i, c) in lexical.into_iter().enumerate() {
        let rank = i as u32 + 1;
        by_key.insert(
            (c.asset_id.to_string(), c.seq),
            Entry {
                c,
                words: Some(rank),
                meaning: None,
                sim: None,
                score: 1.0 / (RRF_K + f64::from(rank)),
            },
        );
    }
    for (i, (c, sim)) in semantic.into_iter().enumerate() {
        let rank = i as u32 + 1;
        let add = 1.0 / (RRF_K + f64::from(rank));
        by_key
            .entry((c.asset_id.to_string(), c.seq))
            .and_modify(|e| {
                e.meaning = Some(rank);
                e.sim = Some(sim);
                e.score += add;
            })
            .or_insert(Entry {
                c,
                words: None,
                meaning: Some(rank),
                sim: Some(sim),
                score: add,
            });
    }
    let mut ranked: Vec<Entry> = by_key.into_values().collect();
    ranked.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.words.unwrap_or(u32::MAX).cmp(&b.words.unwrap_or(u32::MAX)))
            .then_with(|| a.c.asset_id.to_string().cmp(&b.c.asset_id.to_string()))
            .then_with(|| a.c.seq.cmp(&b.c.seq))
    });

    let mut passages = Vec::new();
    let mut used = 0usize;
    for e in ranked {
        if passages.len() >= MAX_PASSAGES {
            break;
        }
        let len = e.c.text.chars().count();
        if used + len > budget_chars && !passages.is_empty() {
            continue;
        }
        used += len;
        let source = match (e.words, e.meaning) {
            (Some(_), Some(_)) => RankSource::Both,
            (None, Some(_)) => RankSource::Meaning,
            _ => RankSource::Words,
        };
        passages.push(Passage {
            n: passages.len() as u32 + 1,
            asset_id: e.c.asset_id,
            asset_name: e.c.asset_name,
            seq: e.c.seq,
            locator: e.c.locator,
            digest: e.c.digest,
            text: e.c.text,
            why: Some(PassageWhy {
                source,
                words_rank: e.words,
                meaning_rank: e.meaning,
                similarity_milli: e.sim.map(|s| (s * 1000.0).round().clamp(-1000.0, 1000.0) as i32),
            }),
        });
    }
    Ok(Chosen { passages, unembedded })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vectors_round_trip_and_cosine_is_scale_free() {
        let v = vec![0.25f32, -1.5, 3.0];
        assert_eq!(decode(&encode(&v)), v);
        assert!((cosine(&[1.0, 0.0], &[5.0, 0.0]) - 1.0).abs() < 1e-9);
        assert!(cosine(&[1.0, 0.0], &[0.0, 2.0]).abs() < 1e-9);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
    }

    #[test]
    fn question_words_drop_stop_words_and_short_words() {
        assert_eq!(
            query_words("Who is responsible when THE thresholds are set?"),
            ["responsible", "thresholds", "set"]
        );
    }
}

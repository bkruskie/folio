//! Folio's own index of an installed encyclopedia (ADR-0055): written by the main process from
//! what the limited extractor child read in the ZIM file ([`extractor::zim::ZimIndex`]), so the
//! main process searches a database it wrote itself and never parses the ZIM file.
//!
//! * `titles`: every article title and redirect name, lower-cased for prefix search;
//! * `texts`: SQLite FTS5 over each article's title and opening text (the first
//!   [`extractor::zim::INDEX_TEXT_CHARS`] characters), with snippets around the matched words;
//! * `meta`: the file's UUID, namespace, metadata and what the index covers.
//!
//! Searches are by words only (no ranking model): the same words always give the same answer.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use csm::{ArticleHit, ArticleTextHit};
use extractor::zim::{ZimIndex, ZimTexts};

/// Most characters of whole articles Folio indexes from one encyclopedia (about 2 GB of
/// text); beyond it the rest of the articles are found by their opening words and titles.
pub const MAX_FULLTEXT_CHARS: u64 = 2_000_000_000;

/// How far whole-article indexing of one encyclopedia has come.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct FullText {
    /// `none`, `running`, `partial` (stopped), `capped` (size limit) or `complete`.
    pub state: String,
    /// Articles read so far (their place in the file).
    pub done: u64,
    pub total: u64,
    pub chars: u64,
    pub cut: u64,
    /// The index stores articles at their place (built by this Folio); an older index must be
    /// made again before whole articles can be added.
    pub layout: bool,
}
use rusqlite::{params, Connection, OpenFlags};

/// Folio's index of one ZIM file, open for searching.
pub struct ZimIndexDb {
    conn: Mutex<Connection>,
    meta: HashMap<String, String>,
}

fn fail(_: rusqlite::Error) -> String {
    "Folio could not write its index of that encyclopedia.".into()
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What the index covers, in words.
pub fn coverage(ix: &ZimIndex) -> String {
    let texts = ix.texts.len() as u64;
    let mut s = if ix.titles_cut {
        format!(
            "Titles: the first {} names in the file (it has more than Folio lists).",
            thousands(ix.titles.len() as u64)
        )
    } else {
        format!(
            "Titles: all {} articles{}.",
            thousands(ix.articles),
            if ix.redirects > ix.broken_redirects {
                format!(
                    " and {} other names for them",
                    thousands(ix.redirects - ix.broken_redirects)
                )
            } else {
                String::new()
            }
        )
    };
    if ix.texts_cut {
        s.push_str(&format!(
            " Words: the opening of {} of {} articles; the rest can be found by title only.",
            thousands(texts),
            thousands(ix.articles)
        ));
    } else {
        s.push_str(&format!(
            " Words: the opening of every article (about {} characters each).",
            thousands(extractor::zim::INDEX_TEXT_CHARS as u64)
        ));
    }
    if ix.unreadable > 0 {
        s.push_str(&format!(
            " {} could not be read (a damaged or oversized part of the file).",
            thousands(ix.unreadable)
        ));
    }
    if ix.broken_redirects > 0 {
        s.push_str(&format!(
            " {} names that lead nowhere or in a circle were left out.",
            thousands(ix.broken_redirects)
        ));
    }
    s
}

/// The lower-cased form titles are searched by.
pub fn norm(s: &str) -> String {
    s.trim().to_lowercase().replace('_', " ")
}

impl ZimIndexDb {
    /// Write the index for `ix` at `path` (written beside, then renamed into place).
    pub fn write(path: &Path, ix: &ZimIndex) -> Result<(), String> {
        let part = path.with_extension("part");
        let _ = std::fs::remove_file(&part);
        {
            let mut conn = Connection::open(&part).map_err(fail)?;
            conn.execute_batch(
                "PRAGMA journal_mode = OFF;
                 CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 CREATE TABLE titles (id INTEGER PRIMARY KEY, title TEXT NOT NULL, norm TEXT NOT NULL, path TEXT NOT NULL, target TEXT);
                 CREATE VIRTUAL TABLE texts USING fts5(path UNINDEXED, title, body, tokenize = 'unicode61 remove_diacritics 2');",
            )
            .map_err(fail)?;
            let tx = conn.transaction().map_err(fail)?;
            {
                let mut m = tx
                    .prepare("INSERT INTO meta (key, value) VALUES (?1, ?2)")
                    .map_err(fail)?;
                m.execute(params!["uuid", ix.uuid]).map_err(fail)?;
                m.execute(params!["namespace", ix.namespace]).map_err(fail)?;
                m.execute(params!["coverage", coverage(ix)]).map_err(fail)?;
                // Opening words are stored at their article's place (rowid = place + 1), so
                // whole articles read later replace them in place (ADR-0063).
                m.execute(params!["layout", "seq"]).map_err(fail)?;
                m.execute(params!["articles", ix.articles.to_string()])
                    .map_err(fail)?;
                for (k, v) in &ix.metadata {
                    m.execute(params![format!("M/{k}"), v]).map_err(fail)?;
                }
                let mut t = tx
                    .prepare("INSERT INTO titles (title, norm, path, target) VALUES (?1, ?2, ?3, ?4)")
                    .map_err(fail)?;
                for x in &ix.titles {
                    t.execute(params![x.title, norm(&x.title), x.path, x.target])
                        .map_err(fail)?;
                }
                let mut w = tx
                    .prepare(
                        "INSERT OR REPLACE INTO texts (rowid, path, title, body) VALUES (?1, ?2, ?3, ?4)",
                    )
                    .map_err(fail)?;
                for x in &ix.texts {
                    w.execute(params![x.seq as i64 + 1, x.path, x.title, x.text])
                        .map_err(fail)?;
                }
            }
            tx.commit().map_err(fail)?;
            conn.execute_batch("CREATE INDEX titles_norm ON titles (norm, title); INSERT INTO texts(texts) VALUES ('optimize');")
                .map_err(fail)?;
        }
        std::fs::rename(&part, path).map_err(|_| {
            let _ = std::fs::remove_file(&part);
            "Folio could not place its index of that encyclopedia.".to_string()
        })
    }

    pub fn open(path: &Path) -> Result<ZimIndexDb, String> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|_| "Folio's index of this encyclopedia is missing.".to_string())?;
        let meta = {
            let mut st = conn
                .prepare("SELECT key, value FROM meta")
                .map_err(|_| "Folio's index of this encyclopedia is damaged.".to_string())?;
            let rows = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|_| "Folio's index of this encyclopedia is damaged.".to_string())?;
            rows.flatten().collect()
        };
        Ok(ZimIndexDb {
            conn: Mutex::new(conn),
            meta,
        })
    }

    /// The UUID of the file this index was built from (hex).
    pub fn uuid(&self) -> &str {
        self.meta.get("uuid").map(String::as_str).unwrap_or("")
    }

    /// The file's metadata (`Title`, `Date`, `Creator`…), as the child read it.
    pub fn metadata(&self) -> HashMap<String, String> {
        self.meta
            .iter()
            .filter_map(|(k, v)| k.strip_prefix("M/").map(|k| (k.to_string(), v.clone())))
            .collect()
    }

    /// What the index covers, in words, with how far whole-article indexing has come.
    pub fn coverage(&self) -> String {
        let base = self.meta.get("coverage").cloned().unwrap_or_default();
        let f = self.fulltext();
        match f.state.as_str() {
            "complete" => format!(
                "{base} Whole articles: all {} are searchable word for word{}.",
                thousands(f.total),
                if f.cut > 0 {
                    format!(" ({} very long ones up to their first {} characters)", thousands(f.cut), thousands(extractor::zim::MAX_FULLTEXT_ARTICLE_CHARS as u64))
                } else {
                    String::new()
                }
            ),
            "capped" => format!(
                "{base} Whole articles: the first {} of {} (Folio's size limit for one encyclopedia was reached; the rest by their opening).",
                thousands(f.done),
                thousands(f.total)
            ),
            "partial" => format!(
                "{base} Whole articles: {} of {} so far (indexing was stopped; it can be continued).",
                thousands(f.done),
                thousands(f.total)
            ),
            _ => base,
        }
    }

    fn meta_now(&self, key: &str) -> Option<String> {
        let conn = self.conn.lock().ok()?;
        conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .ok()
    }

    /// How far whole-article indexing has come (ADR-0063).
    pub fn fulltext(&self) -> FullText {
        let n = |k: &str| self.meta_now(k).and_then(|v| v.parse().ok()).unwrap_or(0u64);
        FullText {
            state: self.meta_now("fulltext_state").unwrap_or_else(|| "none".into()),
            done: n("fulltext_next"),
            total: n("fulltext_total"),
            chars: n("fulltext_chars"),
            cut: n("fulltext_cut"),
            layout: self.meta_now("layout").as_deref() == Some("seq"),
        }
    }

    /// Add one batch of whole articles (read by the child) to the index at `path`, replacing
    /// each article's opening words, and record how far indexing has come. `stopped` marks a
    /// batch after which indexing pauses (cancelled); `capped` one after which the size limit
    /// was reached.
    pub fn add_batch(path: &Path, batch: &ZimTexts, capped: bool, stopped: bool) -> Result<FullText, String> {
        let mut conn = Connection::open(path).map_err(fail)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))
            .map_err(fail)?;
        let tx = conn.transaction().map_err(fail)?;
        let uuid: String = tx
            .query_row("SELECT value FROM meta WHERE key = 'uuid'", [], |r| r.get(0))
            .map_err(fail)?;
        if uuid != batch.uuid {
            return Err("That file is not the one this index was made from.".into());
        }
        let get = |k: &str| -> u64 {
            tx.query_row("SELECT value FROM meta WHERE key = ?1", [k], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0)
        };
        let chars = get("fulltext_chars") + batch.chars;
        let cut = get("fulltext_cut") + batch.cut;
        {
            let mut w = tx
                .prepare("INSERT OR REPLACE INTO texts (rowid, path, title, body) VALUES (?1, ?2, ?3, ?4)")
                .map_err(fail)?;
            for x in &batch.texts {
                w.execute(params![x.seq as i64 + 1, x.path, x.title, x.text])
                    .map_err(fail)?;
            }
        }
        let done = batch.next.unwrap_or(batch.total);
        let state = if batch.next.is_none() {
            "complete"
        } else if capped {
            "capped"
        } else if stopped {
            "partial"
        } else {
            "running"
        };
        for (k, v) in [
            ("fulltext_next", done.to_string()),
            ("fulltext_total", batch.total.to_string()),
            ("fulltext_chars", chars.to_string()),
            ("fulltext_cut", cut.to_string()),
            ("fulltext_state", state.to_string()),
        ] {
            tx.execute(
                "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )
            .map_err(fail)?;
        }
        tx.commit().map_err(fail)?;
        Ok(FullText {
            state: state.into(),
            done,
            total: batch.total,
            chars,
            cut,
            layout: true,
        })
    }

    /// Mark indexing stopped (cancelled between batches) without adding anything.
    pub fn mark_stopped(path: &Path) -> Result<(), String> {
        let conn = Connection::open(path).map_err(fail)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))
            .map_err(fail)?;
        conn.execute(
            "UPDATE meta SET value = 'partial' WHERE key = 'fulltext_state' AND value = 'running'",
            [],
        )
        .map_err(fail)?;
        Ok(())
    }

    /// Articles whose titles (or other names) start with `prefix`, at most `limit`, and
    /// whether there were more.
    pub fn search_titles(&self, prefix: &str, limit: usize) -> (Vec<ArticleHit>, bool) {
        let p = norm(prefix);
        if p.is_empty() {
            return (Vec::new(), false);
        }
        let Ok(conn) = self.conn.lock() else {
            return (Vec::new(), false);
        };
        let hi = format!("{p}\u{10FFFF}");
        let Ok(mut st) = conn.prepare_cached(
            "SELECT title, path, target FROM titles WHERE norm >= ?1 AND norm < ?2 ORDER BY norm, title LIMIT ?3",
        ) else {
            return (Vec::new(), false);
        };
        let rows = st.query_map(params![p, hi, (limit * 3 + 1) as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        });
        let mut hits: Vec<ArticleHit> = Vec::new();
        let mut targets: Vec<String> = Vec::new();
        let mut more = false;
        for (title, path, target) in rows.into_iter().flatten().flatten() {
            let goes_to = target.clone().unwrap_or_else(|| path.clone());
            if targets.contains(&goes_to) {
                continue;
            }
            if hits.len() >= limit {
                more = true;
                break;
            }
            targets.push(goes_to);
            hits.push(ArticleHit { title, path });
        }
        (hits, more)
    }

    /// Articles whose title or opening text has every word of `query` (the last word may be
    /// the start of a word), best matches first, with the words around the match.
    pub fn search_text(&self, query: &str, limit: usize) -> (Vec<ArticleTextHit>, bool) {
        let words: Vec<String> = query
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .take(12)
            .map(str::to_lowercase)
            .collect();
        if words.is_empty() {
            return (Vec::new(), false);
        }
        let last = words.len() - 1;
        let fts: Vec<String> = words
            .iter()
            .enumerate()
            .map(|(i, w)| {
                if i == last && w.chars().count() >= 3 {
                    format!("\"{w}\"*")
                } else {
                    format!("\"{w}\"")
                }
            })
            .collect();
        let q = fts.join(" ");
        let Ok(conn) = self.conn.lock() else {
            return (Vec::new(), false);
        };
        let Ok(mut st) = conn.prepare_cached(
            "SELECT path, title, snippet(texts, 2, char(2), char(3), '…', 14)
             FROM texts WHERE texts MATCH ?1 ORDER BY bm25(texts, 0.0, 6.0, 1.0) LIMIT ?2",
        ) else {
            return (Vec::new(), false);
        };
        let rows = st.query_map(params![q, (limit + 1) as i64], |r| {
            Ok(ArticleTextHit {
                path: r.get(0)?,
                title: r.get(1)?,
                snippet: r.get(2)?,
            })
        });
        let mut hits: Vec<ArticleTextHit> = rows.into_iter().flatten().flatten().collect();
        let more = hits.len() > limit;
        hits.truncate(limit);
        (hits, more)
    }
}

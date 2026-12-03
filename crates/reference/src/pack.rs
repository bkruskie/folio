//! Folio dictionary packs (`.folio-dict`): optional, separately distributed reference data such
//! as a Wiktionary extract, installed only when the student chooses one. A pack is a SQLite file
//! with two tables and nothing else:
//!
//! * `pack_manifest(key, value)`: `format` = [`FORMAT`], `id`, `kind` = `dictionary`, `name`,
//!   `version`, `licence`, `attribution` (required), `licence_url`, `language`, `publisher`,
//!   `source_url`, `entry_url` (an address with `{word}`), `data_date`, `created`, `entries` and
//!   `content_sha256`;
//! * `entries(id, word, key, body)`: one row per entry; `key` is the look-up form
//!   ([`key_of`]); `body` is a [`csm::PackEntry`] as JSON.
//!
//! `content_sha256` is the SHA-256 of every entry, in id order, written
//! `"{id}\t{word}\t{key}\t{body}\n"`. The pack's **fingerprint** is the SHA-256 of its manifest
//! (sorted `key=value` lines): a publisher states it beside the download, and Folio shows it, so
//! the student can compare. Installing checks the file's structure, SQLite integrity, every
//! manifest field and the content hash, **in the limited extractor child** (`extractor::pack`);
//! the main process writes its own copy from the verified rows and never opens the student's
//! file ([`write_verified`], ADR-0054). Any change to any entry is refused. (Without a signing
//! key this proves the file is unchanged since its manifest was written, not who wrote it; the
//! fingerprint is what ties it to the publisher's page.)

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use csm::{PackEntry, PackSense};
use rusqlite::{params, Connection, OpenFlags};
use sha2::{Digest, Sha256};

pub use extractor::pack::{fingerprint, VerifiedPack, FORMAT, MAX_BODY};
/// File name extension of a Folio dictionary pack.
pub const EXTENSION: &str = "folio-dict";

/// A verified manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub values: BTreeMap<String, String>,
    pub fingerprint: String,
}

impl Manifest {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.values.get(k).map(String::as_str).filter(|v| !v.is_empty())
    }
    pub fn id(&self) -> &str {
        self.get("id").unwrap_or("")
    }
    pub fn entries(&self) -> u64 {
        self.get("entries").and_then(|v| v.parse().ok()).unwrap_or(0)
    }
}

/// The look-up form of a word: lower case, single spaces, plain apostrophes.
pub fn key_of(word: &str) -> String {
    crate::lookup::normalise(word).to_lowercase()
}

fn open_ro(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| "This file is not a Folio dictionary pack (it could not be opened).".to_string())?;
    // A pack's schema is data: nothing in it may run.
    conn.pragma_update(None, "trusted_schema", false)
        .map_err(|_| "This file could not be read safely.".to_string())?;
    conn.pragma_update(None, "query_only", true)
        .map_err(|_| "This file could not be read safely.".to_string())?;
    Ok(conn)
}

fn bad(_: rusqlite::Error) -> String {
    "This file is not a Folio dictionary pack, or it is damaged.".into()
}

/// Check a pack completely: structure, integrity, manifest and content hash. Returns the
/// manifest, or why the pack is refused (in words). **In this process**: for tools and tests
/// only. Folio itself verifies packs in the limited extractor child and keeps the copy it
/// writes from the child's answer ([`write_verified`], ADR-0054).
pub fn verify(path: &Path) -> Result<Manifest, String> {
    let f = std::fs::File::open(path).map_err(|_| "Folio could not open that file.".to_string())?;
    let v = extractor::pack::verify_file(f)?;
    Ok(Manifest {
        values: v.manifest,
        fingerprint: v.fingerprint,
    })
}

/// Write Folio's own copy of a pack from what the child verified: the rows and manifest are
/// checked again here (count, sizes, content hash, fields) and written exactly as they were, so
/// the copy has the publisher's fingerprint. The main process reads only this copy.
pub fn write_verified(path: &Path, v: &VerifiedPack) -> Result<Manifest, String> {
    extractor::pack::check_manifest(&v.manifest)?;
    extractor::pack::check_rows(&v.manifest, &v.entries)?;
    let fp = fingerprint(&v.manifest);
    if fp != v.fingerprint {
        return Err("The pack's fingerprint did not check out. It was not installed.".into());
    }
    let fail = |_: rusqlite::Error| "Folio could not write its copy of the pack.".to_string();
    let _ = std::fs::remove_file(path);
    let mut conn = Connection::open(path).map_err(fail)?;
    conn.execute_batch(
        "PRAGMA journal_mode = OFF;
         CREATE TABLE pack_manifest (key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE entries (id INTEGER PRIMARY KEY, word TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL);",
    )
    .map_err(fail)?;
    {
        let tx = conn.transaction().map_err(fail)?;
        {
            let mut m = tx
                .prepare("INSERT INTO pack_manifest (key, value) VALUES (?1, ?2)")
                .map_err(fail)?;
            for (k, val) in &v.manifest {
                m.execute(params![k, val]).map_err(fail)?;
            }
            let mut e = tx
                .prepare("INSERT INTO entries (id, word, key, body) VALUES (?1, ?2, ?3, ?4)")
                .map_err(fail)?;
            for r in &v.entries {
                e.execute(params![r.id, r.word, r.key, r.body]).map_err(fail)?;
            }
        }
        tx.commit().map_err(fail)?;
    }
    conn.execute_batch("CREATE INDEX entries_key ON entries (key);")
        .map_err(fail)?;
    drop(conn);
    Ok(Manifest {
        values: v.manifest.clone(),
        fingerprint: fp,
    })
}

/// An installed dictionary pack, open for reading.
pub struct DictPack {
    conn: Mutex<Connection>,
    pub manifest: Manifest,
}

impl DictPack {
    /// Open an installed pack. Its manifest must still give `fingerprint` (the full content check
    /// ran when it was installed; "Check again" runs [`verify`]).
    pub fn open(path: &Path, expected_fingerprint: &str) -> Result<DictPack, String> {
        let conn = open_ro(path)?;
        let mut values = BTreeMap::new();
        {
            let mut st = conn
                .prepare("SELECT key, value FROM pack_manifest")
                .map_err(bad)?;
            let rows = st
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(bad)?;
            for r in rows {
                let (k, v) = r.map_err(bad)?;
                values.insert(k, v);
            }
        }
        let fp = fingerprint(&values);
        if fp != expected_fingerprint {
            return Err("This pack's file changed since it was installed. Install it again.".into());
        }
        Ok(DictPack {
            conn: Mutex::new(conn),
            manifest: Manifest {
                values,
                fingerprint: fp,
            },
        })
    }

    /// Entries for a word (as typed, then its look-up form), at most `max`.
    pub fn lookup(&self, word: &str, max: usize) -> Vec<PackEntry> {
        let key = key_of(word);
        let Ok(conn) = self.conn.lock() else {
            return Vec::new();
        };
        let Ok(mut st) = conn.prepare_cached("SELECT body FROM entries WHERE key = ?1 ORDER BY id LIMIT ?2")
        else {
            return Vec::new();
        };
        let rows = st.query_map(params![key, max as i64], |r| r.get::<_, String>(0));
        let Ok(rows) = rows else {
            return Vec::new();
        };
        rows.flatten()
            .filter(|b| b.len() <= MAX_BODY)
            .filter_map(|b| serde_json::from_str::<PackEntry>(&b).ok())
            .map(clip_entry)
            .collect()
    }

    /// Does the pack have an entry for this word (its look-up form) that is not only a
    /// misspelling? (Wiktionary lists common misspellings such as "recieve" as entries; those
    /// never make a word correct.)
    pub fn has(&self, word: &str) -> bool {
        self.lookup(word, 20).iter().any(|e| !only_misspelling(e))
    }

    /// The entry's page on the original site, when the pack says how to write it.
    pub fn entry_url(&self, word: &str) -> Option<String> {
        let t = self.manifest.get("entry_url")?;
        Some(t.replace("{word}", &crate::online::encode_title(word)))
    }
}

/// Every sense of the entry says it is a misspelling.
pub fn only_misspelling(e: &PackEntry) -> bool {
    !e.senses.is_empty()
        && e.senses.iter().all(|s| {
            s.labels.iter().any(|l| l.eq_ignore_ascii_case("misspelling"))
                || s.glosses.iter().any(|g| {
                    let g = g.to_lowercase();
                    g.starts_with("misspelling of") || g.starts_with("common misspelling of")
                })
        })
}

/// Keep what is shown within reason (an entry may hold hundreds of senses).
fn clip_entry(mut e: PackEntry) -> PackEntry {
    let cut = |s: &mut String, n: usize| {
        if s.chars().count() > n {
            *s = s.chars().take(n).collect::<String>() + "…";
        }
    };
    e.senses.truncate(60);
    for s in &mut e.senses {
        s.glosses.truncate(6);
        s.examples.truncate(4);
        s.labels.truncate(12);
        for g in s.glosses.iter_mut().chain(s.examples.iter_mut()) {
            cut(g, 1_200);
        }
    }
    if let Some(et) = e.etymology.as_mut() {
        cut(et, 2_000);
    }
    e.forms.truncate(24);
    e.pronunciations.truncate(6);
    e
}

/// Writes a pack (Folio's tests and tools; the published converter is
/// `data/build_wiktionary_pack.py`, which writes the same format).
pub struct PackWriter {
    conn: Connection,
    values: BTreeMap<String, String>,
    hash: Sha256,
    n: i64,
}

impl PackWriter {
    /// Start a pack with these manifest fields (without `format`, `entries` and
    /// `content_sha256`, which are written on [`PackWriter::finish`]).
    pub fn create(path: &Path, fields: &[(&str, &str)]) -> rusqlite::Result<PackWriter> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "CREATE TABLE pack_manifest (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE entries (id INTEGER PRIMARY KEY, word TEXT NOT NULL, key TEXT NOT NULL, body TEXT NOT NULL);
             CREATE INDEX entries_key ON entries (key);
             BEGIN;",
        )?;
        let mut values: BTreeMap<String, String> = fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        values.insert("format".into(), FORMAT.into());
        values.entry("kind".into()).or_insert_with(|| "dictionary".into());
        Ok(PackWriter {
            conn,
            values,
            hash: Sha256::new(),
            n: 0,
        })
    }

    pub fn add(&mut self, entry: &PackEntry) -> rusqlite::Result<()> {
        self.n += 1;
        let key = key_of(&entry.word);
        let body = serde_json::to_string(entry).unwrap_or_default();
        self.hash
            .update(format!("{}\t{}\t{key}\t{body}\n", self.n, entry.word).as_bytes());
        self.conn.execute(
            "INSERT INTO entries (id, word, key, body) VALUES (?1, ?2, ?3, ?4)",
            params![self.n, entry.word, key, body],
        )?;
        Ok(())
    }

    /// Write the manifest; returns the pack's fingerprint.
    pub fn finish(mut self) -> rusqlite::Result<String> {
        self.values.insert("entries".into(), self.n.to_string());
        self.values
            .insert("content_sha256".into(), hex::encode(self.hash.finalize()));
        for (k, v) in &self.values {
            self.conn.execute(
                "INSERT INTO pack_manifest (key, value) VALUES (?1, ?2)",
                params![k, v],
            )?;
        }
        self.conn.execute_batch("COMMIT; VACUUM;")?;
        Ok(fingerprint(&self.values))
    }
}

/// A sense for a [`PackEntry`] (tests and tools).
pub fn sense(gloss: &str, labels: &[&str], examples: &[&str]) -> PackSense {
    PackSense {
        glosses: vec![gloss.into()],
        labels: labels.iter().map(|s| s.to_string()).collect(),
        examples: examples.iter().map(|s| s.to_string()).collect(),
    }
}

/// The dictionary packs open in this process, by id (filled by the host when Folio starts and
/// when a pack is installed or removed). The writing check asks it about words.
pub fn registry() -> &'static RwLock<BTreeMap<String, Arc<DictPack>>> {
    static R: OnceLock<RwLock<BTreeMap<String, Arc<DictPack>>>> = OnceLock::new();
    R.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// An open dictionary pack by id.
pub fn open_pack(id: &str) -> Option<Arc<DictPack>> {
    registry().read().ok()?.get(id).cloned()
}

//! Folio dictionary packs (`.folio-dict`) verified in the limited child (ADR-0052 §3,
//! ADR-0054). A pack is a SQLite file someone else made: Folio's main process never opens it.
//! The child is handed the open file, loads it into memory (read-only, never through a path),
//! checks its structure, integrity, manifest and content hash, and answers with the manifest and
//! every entry; the main process writes its own copy from those rows and reads only that.
//!
//! Format: `pack_manifest(key, value)` and `entries(id, word, key, body)` and nothing else (an
//! index `entries_key` allowed). `content_sha256` is the SHA-256 of every entry in id order,
//! written `"{id}\t{word}\t{key}\t{body}\n"`; the fingerprint is the SHA-256 of the manifest's
//! sorted `key=value` lines.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use rusqlite::{Connection, MAIN_DB};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const FORMAT: &str = "folio.reference-pack/1";
/// Largest pack file read.
pub const MAX_PACK_BYTES: u64 = 512 * 1024 * 1024;
/// Largest entry body read (bytes).
pub const MAX_BODY: usize = 256 * 1024;
/// Most entries in one pack.
pub const MAX_ENTRIES: u64 = 5_000_000;
const REQUIRED: &[&str] = &[
    "format",
    "id",
    "kind",
    "name",
    "version",
    "licence",
    "attribution",
    "entries",
    "content_sha256",
];
pub const ALLOWED: &[&str] = &[
    "format",
    "id",
    "kind",
    "name",
    "version",
    "licence",
    "licence_url",
    "attribution",
    "language",
    "publisher",
    "source_url",
    "entry_url",
    "data_date",
    "created",
    "entries",
    "content_sha256",
];

/// One entry row, exactly as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackRow {
    pub id: i64,
    pub word: String,
    pub key: String,
    pub body: String,
}

/// A pack that checked out: its manifest, fingerprint and rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedPack {
    pub manifest: BTreeMap<String, String>,
    pub fingerprint: String,
    pub entries: Vec<PackRow>,
}

/// The fingerprint of a manifest: SHA-256 of its sorted `key=value` lines.
pub fn fingerprint(values: &BTreeMap<String, String>) -> String {
    let mut h = Sha256::new();
    for (k, v) in values {
        h.update(k.as_bytes());
        h.update(b"=");
        h.update(v.as_bytes());
        h.update(b"\n");
    }
    hex(&h.finalize())
}

/// The content hash of rows in order.
pub fn content_hash(rows: &[PackRow]) -> String {
    let mut h = Sha256::new();
    for r in rows {
        h.update(format!("{}\t{}\t{}\t{}\n", r.id, r.word, r.key, r.body).as_bytes());
    }
    hex(&h.finalize())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && id.chars().next().is_some_and(|c| c.is_ascii_lowercase())
}

fn valid_date(d: &str) -> bool {
    let p: Vec<&str> = d.split('-').collect();
    let num = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_digit());
    match p.as_slice() {
        [y] => num(y, 4),
        [y, m] => num(y, 4) && num(m, 2),
        [y, m, day] => num(y, 4) && num(m, 2) && num(day, 2),
        _ => false,
    }
}

fn bad(_: rusqlite::Error) -> String {
    "This file is not a Folio dictionary pack, or it is damaged.".into()
}

/// Check a manifest's fields (shared with the main process, which checks the child's answer
/// again before writing its own copy).
pub fn check_manifest(values: &BTreeMap<String, String>) -> Result<(), String> {
    for (k, v) in values {
        if !ALLOWED.contains(&k.as_str()) {
            return Err(format!("The pack's manifest has an unknown field ({k:?})."));
        }
        if v.chars().count() > 2_000 || v.chars().any(char::is_control) {
            return Err(format!("The pack's manifest field {k:?} is not readable text."));
        }
    }
    for k in REQUIRED {
        if values.get(*k).is_none_or(|v| v.trim().is_empty()) {
            return Err(format!("The pack's manifest has no {k}; it was not installed."));
        }
    }
    let get = |k: &str| values.get(k).map(String::as_str).unwrap_or("");
    if get("format") != FORMAT {
        return Err(format!(
            "This pack is in a format this version of Folio does not read ({}).",
            get("format")
        ));
    }
    if get("kind") != "dictionary" {
        return Err("Folio reads dictionary packs only (encyclopedias are ZIM files).".into());
    }
    if !valid_id(get("id")) {
        return Err("The pack's id is not valid.".into());
    }
    for k in ["data_date", "created"] {
        if values.get(k).is_some_and(|d| !valid_date(d)) {
            return Err(format!("The pack's {k} is not a date (YYYY-MM-DD)."));
        }
    }
    for k in ["licence_url", "source_url", "entry_url"] {
        if values
            .get(k)
            .is_some_and(|u| !u.starts_with("https://") && !u.starts_with("http://"))
        {
            return Err(format!("The pack's {k} is not a web address."));
        }
    }
    let declared: u64 = get("entries")
        .parse()
        .map_err(|_| "The pack's entry count is not a number.".to_string())?;
    if declared > MAX_ENTRIES {
        return Err("This pack has more entries than Folio reads.".into());
    }
    Ok(())
}

/// Check rows against the manifest (count, sizes, content hash). Shared with the main process.
pub fn check_rows(values: &BTreeMap<String, String>, rows: &[PackRow]) -> Result<(), String> {
    let declared: u64 = values
        .get("entries")
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "The pack's entry count is not a number.".to_string())?;
    let mut last = i64::MIN;
    for r in rows {
        if r.body.len() > MAX_BODY || r.word.len() > 1_000 || r.key.len() > 1_000 {
            return Err("An entry in this pack is larger than Folio reads.".into());
        }
        if r.id <= last {
            return Err("This pack's entries are out of order.".into());
        }
        last = r.id;
        // A body is an entry as JSON: anything else is not shown, so it is refused here.
        if !r.body.trim_start().starts_with('{')
            || serde_json::from_str::<serde_json::Value>(&r.body).is_err()
        {
            return Err("An entry in this pack is not readable.".into());
        }
    }
    if rows.len() as u64 != declared {
        return Err(format!(
            "The pack says it has {declared} entries but holds {}: it was changed or is incomplete. It was not installed.",
            rows.len()
        ));
    }
    if values.get("content_sha256").map(String::as_str) != Some(content_hash(rows).as_str()) {
        return Err(
            "The pack's entries do not match its manifest: it was changed after it was made. It was not installed."
                .into(),
        );
    }
    Ok(())
}

/// Verify a pack from its open file: loaded into memory read-only (SQLite never sees a path),
/// schema, integrity, manifest and content hash. Returns the manifest and every row.
pub fn verify_file(mut f: File) -> Result<VerifiedPack, String> {
    let len = f
        .seek(SeekFrom::End(0))
        .map_err(|_| "Folio could not read that file.".to_string())?;
    f.seek(SeekFrom::Start(0))
        .map_err(|_| "Folio could not read that file.".to_string())?;
    if len > MAX_PACK_BYTES {
        return Err(format!(
            "This pack is larger than Folio reads ({} MB).",
            MAX_PACK_BYTES / (1024 * 1024)
        ));
    }
    let mut magic = [0u8; 16];
    if len < 512 || f.read_exact(&mut magic).is_err() || &magic != b"SQLite format 3\0" {
        return Err("This file is not a Folio dictionary pack.".into());
    }
    f.seek(SeekFrom::Start(0))
        .map_err(|_| "Folio could not read that file.".to_string())?;
    let mut conn = Connection::open_in_memory().map_err(bad)?;
    conn.deserialize_read_exact(MAIN_DB, &mut f, len as usize, true)
        .map_err(|_| "This file is not a Folio dictionary pack (it could not be opened).".to_string())?;
    verify_conn(&conn)
}

/// The checks, on an open connection.
fn verify_conn(conn: &Connection) -> Result<VerifiedPack, String> {
    // A pack's schema is data: nothing in it may run.
    conn.pragma_update(None, "trusted_schema", false)
        .map_err(|_| "This file could not be read safely.".to_string())?;
    conn.pragma_update(None, "query_only", true)
        .map_err(|_| "This file could not be read safely.".to_string())?;
    let objects: Vec<(String, String)> = {
        let mut st = conn
            .prepare("SELECT type, name FROM sqlite_master")
            .map_err(bad)?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(bad)?;
        rows.collect::<rusqlite::Result<_>>().map_err(bad)?
    };
    for (ty, name) in &objects {
        let ok = match ty.as_str() {
            "table" => name == "pack_manifest" || name == "entries",
            "index" => name == "entries_key" || name.starts_with("sqlite_autoindex_"),
            _ => false,
        };
        if !ok {
            return Err(format!(
                "This pack holds something a Folio pack may not ({ty} {name:?}); it was not installed."
            ));
        }
    }
    if objects.iter().filter(|(t, _)| t == "table").count() != 2 {
        return Err("This file is not a Folio dictionary pack.".into());
    }
    let check: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(bad)?;
    if check != "ok" {
        return Err("This pack is damaged (its database does not check out); it was not installed.".into());
    }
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
            if values.len() > ALLOWED.len() {
                return Err("The pack's manifest has too many fields.".into());
            }
            values.insert(k, v);
        }
    }
    check_manifest(&values)?;
    let declared: u64 = values.get("entries").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut entries = Vec::new();
    {
        let mut st = conn
            .prepare("SELECT id, word, key, body FROM entries ORDER BY id")
            .map_err(bad)?;
        let mut rows = st.query([]).map_err(bad)?;
        while let Some(r) = rows.next().map_err(bad)? {
            if entries.len() as u64 > declared {
                break; // more than it says: refused by the count below
            }
            let body: String = r.get(3).map_err(bad)?;
            let word: String = r.get(1).map_err(bad)?;
            if body.len() > MAX_BODY || word.len() > 1_000 {
                return Err("An entry in this pack is larger than Folio reads.".into());
            }
            entries.push(PackRow {
                id: r.get(0).map_err(bad)?,
                word,
                key: r.get(2).map_err(bad)?,
                body,
            });
        }
    }
    check_rows(&values, &entries)?;
    let fp = fingerprint(&values);
    Ok(VerifiedPack {
        manifest: values,
        fingerprint: fp,
        entries,
    })
}

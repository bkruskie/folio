//! `archive`: one `.folio` file per project (ADR-0030).
//!
//! A package is a SQLite file with two tables: `manifest` (format, encryption parameters) and
//! `entries` (opaque keys → data). The first entry, `index`, lists every file in the project
//! (path, SHA-256, size) with the project's name, id, export time and the record's fingerprint.
//! Files are the project database (a consistent snapshot through SQLite's backup API) and every
//! stored source file. A package is written beside its final name and renamed when complete, so a
//! cut-short export never looks like a package.
//!
//! **Checks on reading** (all of them, before anything is written into Folio's folders): it is a
//! package of a format this build knows; with a password, the password is right; every file's
//! bytes match the index (size and SHA-256); there are no files the index does not list and none
//! missing; paths are only `project.sqlite` and `blobs/<aa>/<sha256>`; each blob's name is its own
//! hash; the database passes SQLite's integrity check, opens under this build's migrations, and its
//! record's hash chain verifies and ends at the fingerprint the index names.
//!
//! **Encryption** (optional): a key is derived from the password with Argon2id (64 MiB, 3 passes)
//! and a random 16-byte salt; every entry, the index included, is sealed with
//! ChaCha20-Poly1305 under a fresh random nonce, with the entry's key as associated data. Without
//! the password the package shows only that it is encrypted: not the project's name, not its
//! file names or hashes. Keys are zeroized after use; the password is never stored or logged.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use csm::{kinds, Id, PackageInfo};

/// The package format this build writes and reads.
pub const FORMAT: &str = "folio.package/1";
/// The file extension of a package.
pub const EXTENSION: &str = "folio";

const VERIFIER: &[u8] = b"folio package password check";
const KDF_MEMORY_KIB: u32 = 64 * 1024;
const KDF_PASSES: u32 = 3;
const KDF_LANES: u32 = 1;
/// The longest password accepted (bytes).
pub const MAX_PASSWORD: usize = 1024;
/// Shortest password a new sealed package accepts (the window says so too; the core enforces
/// it, audit 2026-12). Opening keeps accepting any length, so older packages still open.
pub const MIN_PASSWORD: usize = 8;

/// Why a package could not be written or read. `summary` is safe to show and never contains a
/// path or a password.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("{0}")]
    Refused(String),
    #[error("This package is encrypted. Enter its password.")]
    NeedsPassword,
    #[error("That password does not open this package. Nothing was changed.")]
    WrongPassword,
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
}

impl ArchiveError {
    /// A sentence for the student. Internal errors become a plain refusal.
    pub fn summary(&self) -> String {
        match self {
            ArchiveError::Refused(s) => s.clone(),
            ArchiveError::NeedsPassword | ArchiveError::WrongPassword => self.to_string(),
            ArchiveError::Io(_) | ArchiveError::Db(_) => {
                "This file could not be read as a Folio project. It may be damaged or cut short. Nothing was changed.".into()
            }
        }
    }
}

fn refused(s: &str) -> ArchiveError {
    ArchiveError::Refused(s.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IndexEntry {
    key: String,
    path: String,
    sha256: String,
    size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Index {
    format: String,
    project_id: String,
    name: String,
    exported_at: i64,
    events: u64,
    fingerprint: String,
    record_intact: bool,
    entries: Vec<IndexEntry>,
}

// ---------------------------------------------------------------------------------------------
// Keys

struct Sealer {
    cipher: ChaCha20Poly1305,
}

impl Sealer {
    fn derive(password: &str, salt: &[u8]) -> Result<Self, ArchiveError> {
        if password.is_empty() || password.len() > MAX_PASSWORD {
            return Err(refused("A password needs 1 to 1024 characters."));
        }
        let params = argon2::Params::new(KDF_MEMORY_KIB, KDF_PASSES, KDF_LANES, Some(32))
            .map_err(|_| refused("The encryption settings are invalid."))?;
        let kdf = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
        let mut key = Zeroizing::new([0u8; 32]);
        kdf.hash_password_into(password.as_bytes(), salt, key.as_mut())
            .map_err(|_| refused("The password could not be used."))?;
        let cipher = ChaCha20Poly1305::new(Key::from_slice(key.as_ref()));
        Ok(Self { cipher })
    }
    fn seal(&self, aad: &[u8], plain: &[u8]) -> Result<([u8; 12], Vec<u8>), ArchiveError> {
        let mut nonce = [0u8; 12];
        getrandom::fill(&mut nonce).map_err(|_| refused("No secure random numbers are available."))?;
        let ct = self
            .cipher
            .encrypt(Nonce::from_slice(&nonce), Payload { msg: plain, aad })
            .map_err(|_| refused("The package could not be encrypted."))?;
        Ok((nonce, ct))
    }
    fn open(&self, aad: &[u8], nonce: &[u8], ct: &[u8]) -> Option<Vec<u8>> {
        if nonce.len() != 12 {
            return None;
        }
        self.cipher
            .decrypt(Nonce::from_slice(nonce), Payload { msg: ct, aad })
            .ok()
    }
}

// ---------------------------------------------------------------------------------------------
// Writing

/// The record's state in a project database: (events, fingerprint, intact).
fn record_state(conn: &Connection) -> Result<(u64, String, bool), ArchiveError> {
    let c = crate::audit::verify_chain(conn)?;
    Ok((c.rows, c.head, c.broken_at.is_none()))
}

/// Every file of a project folder that belongs in a package, by package path, sorted. The
/// project's own pre-migration backups are left out (they are copies of older schema states).
fn blob_files(project: &Path) -> Result<Vec<(String, PathBuf)>, ArchiveError> {
    let mut out = Vec::new();
    let blobs = project.join("blobs");
    if blobs.is_dir() {
        for shard in fs::read_dir(&blobs)? {
            let shard = shard?;
            let name = shard.file_name().to_string_lossy().into_owned();
            if !shard.file_type()?.is_dir() || name == "tmp" {
                continue;
            }
            for f in fs::read_dir(shard.path())? {
                let f = f?;
                if f.file_type()?.is_file() {
                    let file = f.file_name().to_string_lossy().into_owned();
                    out.push((format!("blobs/{name}/{file}"), f.path()));
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Write project `id` (its folder under `root`) as a package at `dest`. With `password`, the
/// package is encrypted. The destination is written beside its final name and renamed when
/// complete; an existing file at `dest` is replaced only then.
pub fn export(
    root: &Path,
    id: Id<kinds::Project>,
    name: &str,
    dest: &Path,
    password: Option<&str>,
) -> Result<PackageInfo, ArchiveError> {
    if password.is_some_and(|p| p.chars().count() < MIN_PASSWORD) {
        return Err(refused(
            "A password for a sealed Folio file needs at least 8 characters. Nothing was exported.",
        ));
    }
    let project = crate::project::project_dir(root, id);
    let db = project.join(crate::project::DB_FILE);
    if !db.is_file() {
        return Err(refused("This project's files are missing. Nothing was exported."));
    }
    let parent = dest.parent().unwrap_or_else(|| Path::new("."));
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let snap = parent.join(format!(".folio-snapshot-{}-{stamp}.sqlite", std::process::id()));
    let part = parent.join(format!(".folio-export-{}-{stamp}.part", std::process::id()));
    let cleanup = |p: &Path| {
        let _ = fs::remove_file(p);
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut side = p.as_os_str().to_owned();
            side.push(suffix);
            let _ = fs::remove_file(PathBuf::from(side));
        }
    };
    let result = (|| {
        // 1. A consistent snapshot of the database (safe while the project is open).
        {
            let src = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            let mut dst = Connection::open(&snap)?;
            rusqlite::backup::Backup::new(&src, &mut dst)?.run_to_completion(
                256,
                std::time::Duration::ZERO,
                None,
            )?;
            // The copy inherits WAL mode; switch it back so no -wal/-shm files appear beside it.
            dst.query_row("PRAGMA journal_mode = DELETE", [], |_| Ok(()))?;
        }
        let (events, fingerprint, intact) = {
            let c = Connection::open_with_flags(&snap, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            record_state(&c)?
        };
        let mut files = vec![("project.sqlite".to_string(), snap.clone())];
        files.extend(blob_files(&project)?);

        // 2. The package itself.
        let out = Connection::open(&part)?;
        out.execute_batch(
            "PRAGMA journal_mode = DELETE;
             CREATE TABLE manifest (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE entries (key TEXT PRIMARY KEY, nonce BLOB, data BLOB NOT NULL);",
        )?;
        let sealer = match password {
            Some(pw) => {
                let mut salt = [0u8; 16];
                getrandom::fill(&mut salt).map_err(|_| refused("No secure random numbers are available."))?;
                let s = Sealer::derive(pw, &salt)?;
                let (vn, vc) = s.seal(FORMAT.as_bytes(), VERIFIER)?;
                let m = [
                    ("encryption", "chacha20poly1305+argon2id".to_string()),
                    ("kdf_memory_kib", KDF_MEMORY_KIB.to_string()),
                    ("kdf_passes", KDF_PASSES.to_string()),
                    ("kdf_lanes", KDF_LANES.to_string()),
                    ("salt", hex::encode(salt)),
                    ("verifier_nonce", hex::encode(vn)),
                    ("verifier", hex::encode(vc)),
                ];
                for (k, v) in m {
                    out.execute("INSERT INTO manifest VALUES (?1, ?2)", params![k, v])?;
                }
                Some(s)
            }
            None => {
                out.execute("INSERT INTO manifest VALUES ('encryption', 'none')", [])?;
                None
            }
        };
        out.execute("INSERT INTO manifest VALUES ('format', ?1)", [FORMAT])?;

        let tx = out.unchecked_transaction()?;
        let mut index = Index {
            format: FORMAT.into(),
            project_id: id.to_string(),
            name: name.to_string(),
            exported_at: csm::now_ms(),
            events,
            fingerprint,
            record_intact: intact,
            entries: Vec::new(),
        };
        let mut bytes = 0u64;
        for (n, (path, file)) in files.iter().enumerate() {
            let data = fs::read(file)?;
            let key = format!("e{n:06}");
            index.entries.push(IndexEntry {
                key: key.clone(),
                path: path.clone(),
                sha256: hex::encode(Sha256::digest(&data)),
                size: data.len() as u64,
            });
            bytes += data.len() as u64;
            match &sealer {
                Some(s) => {
                    let (nonce, ct) = s.seal(key.as_bytes(), &data)?;
                    tx.execute(
                        "INSERT INTO entries VALUES (?1, ?2, ?3)",
                        params![key, &nonce[..], ct],
                    )?;
                }
                None => {
                    tx.execute("INSERT INTO entries VALUES (?1, NULL, ?2)", params![key, data])?;
                }
            }
        }
        let index_json =
            serde_json::to_vec(&index).map_err(|_| refused("The package index could not be written."))?;
        match &sealer {
            Some(s) => {
                let (nonce, ct) = s.seal(b"index", &index_json)?;
                tx.execute(
                    "INSERT INTO entries VALUES ('index', ?1, ?2)",
                    params![&nonce[..], ct],
                )?;
            }
            None => {
                tx.execute(
                    "INSERT INTO entries VALUES ('index', NULL, ?1)",
                    params![index_json],
                )?;
                tx.execute(
                    "INSERT INTO manifest VALUES ('index_sha256', ?1)",
                    [hex::encode(Sha256::digest(&index_json))],
                )?;
            }
        }
        tx.commit()?;
        drop(out);
        // Windows flushes only through a handle opened for writing (FlushFileBuffers).
        fs::OpenOptions::new().write(true).open(&part)?.sync_all()?;
        fs::rename(&part, dest)?;
        Ok(PackageInfo {
            format: FORMAT.into(),
            project_id: id,
            name: index.name,
            exported_at: index.exported_at,
            encrypted: password.is_some(),
            entries: index.entries.len() as u32,
            bytes,
            events: index.events,
            fingerprint: index.fingerprint,
            record_intact: index.record_intact,
        })
    })();
    cleanup(&snap);
    if result.is_err() {
        cleanup(&part);
    }
    result
}

// ---------------------------------------------------------------------------------------------
// Reading

struct Opened {
    conn: Connection,
    sealer: Option<Sealer>,
}

fn open_package(path: &Path, password: Option<&str>) -> Result<Opened, ArchiveError> {
    let not_package = || refused("This is not a Folio project file, or it is damaged. Nothing was changed.");
    // A SQLite file starts with this header; anything else is refused before SQLite parses it.
    let mut head = [0u8; 16];
    fs::File::open(path)?
        .read_exact(&mut head)
        .map_err(|_| not_package())?;
    if &head != b"SQLite format 3\0" {
        return Err(not_package());
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| not_package())?;
    // Someone else's file (audit O9): defensive mode, no functions from its schema, cells checked.
    storage::harden(&conn).map_err(|_| not_package())?;
    let ok: String = conn
        .query_row("PRAGMA quick_check", [], |r| r.get(0))
        .map_err(|_| not_package())?;
    if ok != "ok" {
        return Err(not_package());
    }
    let manifest: BTreeMap<String, String> = {
        let mut st = conn
            .prepare("SELECT key, value FROM manifest")
            .map_err(|_| not_package())?;
        let rows = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| not_package())?;
        rows.collect::<Result<_, _>>().map_err(|_| not_package())?
    };
    match manifest.get("format").map(String::as_str) {
        Some(FORMAT) => {}
        Some(f) if f.starts_with("folio.package/") => {
            return Err(refused(
                "This package was made by a newer version of Folio. Update Folio to open it.",
            ))
        }
        _ => return Err(not_package()),
    }
    let sealer = match manifest.get("encryption").map(String::as_str) {
        Some("none") => None,
        Some("chacha20poly1305+argon2id") => {
            let pw = password.ok_or(ArchiveError::NeedsPassword)?;
            let get = |k: &str| manifest.get(k).ok_or_else(not_package);
            let num = |k: &str| get(k).and_then(|v| v.parse::<u32>().map_err(|_| not_package()));
            if (num("kdf_memory_kib")?, num("kdf_passes")?, num("kdf_lanes")?)
                != (KDF_MEMORY_KIB, KDF_PASSES, KDF_LANES)
            {
                return Err(refused(
                    "This package's encryption settings are not ones Folio uses.",
                ));
            }
            let salt = hex::decode(get("salt")?).map_err(|_| not_package())?;
            let s = Sealer::derive(pw, &salt)?;
            let vn = hex::decode(get("verifier_nonce")?).map_err(|_| not_package())?;
            let vc = hex::decode(get("verifier")?).map_err(|_| not_package())?;
            match s.open(FORMAT.as_bytes(), &vn, &vc) {
                Some(v) if v == VERIFIER => Some(s),
                _ => return Err(ArchiveError::WrongPassword),
            }
        }
        _ => return Err(not_package()),
    };
    Ok(Opened { conn, sealer })
}

fn entry(o: &Opened, key: &str) -> Result<Option<Vec<u8>>, ArchiveError> {
    let row: Option<(Option<Vec<u8>>, Vec<u8>)> = o
        .conn
        .query_row("SELECT nonce, data FROM entries WHERE key = ?1", [key], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()?;
    let Some((nonce, data)) = row else { return Ok(None) };
    match (&o.sealer, nonce) {
        (Some(s), Some(n)) => s
            .open(key.as_bytes(), &n, &data)
            .map(Some)
            .ok_or_else(|| refused("This package was altered after it was made. Nothing was changed.")),
        (None, None) => Ok(Some(data)),
        _ => Err(refused(
            "This package was altered after it was made. Nothing was changed.",
        )),
    }
}

fn read_index(o: &Opened) -> Result<Index, ArchiveError> {
    let altered = || refused("This package was altered after it was made. Nothing was changed.");
    let raw = entry(o, "index")?.ok_or_else(altered)?;
    if o.sealer.is_none() {
        let want: Option<String> = o
            .conn
            .query_row("SELECT value FROM manifest WHERE key = 'index_sha256'", [], |r| {
                r.get(0)
            })
            .optional()?;
        if want.as_deref() != Some(hex::encode(Sha256::digest(&raw)).as_str()) {
            return Err(altered());
        }
    }
    let index: Index = serde_json::from_slice(&raw).map_err(|_| altered())?;
    if index.format != FORMAT {
        return Err(altered());
    }
    Ok(index)
}

fn valid_path(p: &str) -> bool {
    if p == "project.sqlite" {
        return true;
    }
    let parts: Vec<&str> = p.split('/').collect();
    let hex = |s: &str, n: usize| {
        s.len() == n
            && s.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    };
    matches!(parts.as_slice(), ["blobs", shard, file] if hex(shard, 2) && hex(file, 64) && file.starts_with(shard))
}

/// Check a package completely and unpack it into `into` (a new, empty folder). Nothing outside
/// `into` is touched; on any refusal the caller removes `into`.
pub fn unpack(path: &Path, password: Option<&str>, into: &Path) -> Result<PackageInfo, ArchiveError> {
    let altered = || refused("This package was altered after it was made. Nothing was changed.");
    let o = open_package(path, password)?;
    let index = read_index(&o)?;
    let project_id: Id<kinds::Project> = index.project_id.parse().map_err(|_| altered())?;

    // The entries table holds exactly the index's files, and nothing else.
    let keys: HashSet<String> = {
        let mut st = o.conn.prepare("SELECT key FROM entries WHERE key <> 'index'")?;
        let rows = st.query_map([], |r| r.get(0))?;
        rows.collect::<Result<_, _>>()?
    };
    let listed: HashSet<String> = index.entries.iter().map(|e| e.key.clone()).collect();
    if keys != listed || listed.len() != index.entries.len() {
        return Err(altered());
    }
    let mut paths = HashSet::new();
    if !index.entries.iter().any(|e| e.path == "project.sqlite") {
        return Err(altered());
    }

    fs::create_dir_all(into)?;
    let mut bytes = 0u64;
    for e in &index.entries {
        if !valid_path(&e.path) || !paths.insert(e.path.clone()) {
            return Err(altered());
        }
        let data = entry(&o, &e.key)?.ok_or_else(altered)?;
        let sha = hex::encode(Sha256::digest(&data));
        if data.len() as u64 != e.size || sha != e.sha256 {
            return Err(altered());
        }
        // A stored source file is named by its own hash.
        if e.path.starts_with("blobs/") && !e.path.ends_with(&sha) {
            return Err(altered());
        }
        bytes += e.size;
        let dest = into.join(&e.path);
        if let Some(p) = dest.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&dest, &data)?;
        if e.path.starts_with("blobs/") {
            let mut perms = fs::metadata(&dest)?.permissions();
            perms.set_readonly(true);
            fs::set_permissions(&dest, perms)?;
        }
    }
    fs::create_dir_all(into.join("blobs"))?;
    fs::create_dir_all(into.join("backups"))?;

    // The database: intact, openable by this build, and its record is the one the index names.
    let db = into.join(crate::project::DB_FILE);
    {
        let c = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        // Someone else's file: its schema may not call functions from views or triggers, and
        // SQLite reads it defensively (audit O9).
        storage::harden(&c).map_err(|_| altered())?;
        let ok: String = c.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if ok != "ok" {
            return Err(altered());
        }
        let (events, fingerprint, intact) = record_state(&c)?;
        if events != index.events || fingerprint != index.fingerprint {
            return Err(altered());
        }
        if !intact {
            return Err(refused(
                "This project's record was altered before it was packaged (its hash chain does not verify). Nothing was imported.",
            ));
        }
        // Exactly the structure Folio's migrations make at the package's version (audit
        // 2026-12): no planted trigger that would run on Folio's own writes once it is opened,
        // no "never changed" guard removed, no table swapped for a view. A newer version is left
        // to the migration check below, which says so.
        let version: u32 = c
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |r| r.get(0),
            )
            .map_err(|_| altered())?;
        if version as usize <= crate::migrations::PROJECT.len() {
            let problems = crate::integrity::structure_problems(&c, crate::migrations::PROJECT)?;
            if let Some(p) = problems.first() {
                return Err(refused(&format!(
                    "This project's database was changed outside Folio ({}). Nothing was imported.",
                    p.detail.trim_end_matches('.')
                )));
            }
        }
    }
    storage::Database::open(&db, crate::migrations::PROJECT, &into.join("backups")).map_err(|e| match e {
        storage::StorageError::NewerSchema { .. } => {
            refused("This project was saved by a newer version of Folio. Update Folio to open it.")
        }
        _ => refused(
            "This project's database could not be opened by this version of Folio. Nothing was imported.",
        ),
    })?;
    Ok(PackageInfo {
        format: FORMAT.into(),
        project_id,
        name: index.name,
        exported_at: index.exported_at,
        encrypted: o.sealer.is_some(),
        entries: index.entries.len() as u32,
        bytes,
        events: index.events,
        fingerprint: index.fingerprint,
        record_intact: true,
    })
}

/// Check a package completely without keeping anything (backups' "Verify"). Unpacks into a
/// temporary folder inside `scratch` and removes it.
pub fn verify(path: &Path, password: Option<&str>, scratch: &Path) -> Result<PackageInfo, ArchiveError> {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let tmp = scratch.join(format!(".folio-verify-{}-{stamp}", std::process::id()));
    let r = unpack(path, password, &tmp);
    let _ = crate::project::remove_tree(&tmp);
    r
}

/// The record fingerprint a package was made at, read from its index without unpacking it.
pub fn fingerprint_of(path: &Path, password: Option<&str>) -> Result<String, ArchiveError> {
    let o = open_package(path, password)?;
    Ok(read_index(&o)?.fingerprint)
}

/// Whether a package is encrypted (read from its manifest only; no password needed).
pub fn is_encrypted(path: &Path) -> Result<bool, ArchiveError> {
    match open_package(path, None) {
        Ok(_) => Ok(false),
        Err(ArchiveError::NeedsPassword) => Ok(true),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::valid_path;

    #[test]
    fn only_the_database_and_hash_named_blobs_are_valid_paths() {
        let sha = "ab".to_string() + &"0".repeat(62);
        assert!(valid_path("project.sqlite"));
        assert!(valid_path(&format!("blobs/ab/{sha}")));
        for bad in [
            "../project.sqlite",
            "blobs/../../etc/passwd",
            "/etc/passwd",
            "blobs/AB/x",
            &format!("blobs/cd/{sha}"),
            &format!("blobs/ab/{sha}/x"),
            "backups/old.sqlite",
            "C:\\Windows\\x",
        ] {
            assert!(!valid_path(bad), "{bad}");
        }
    }
}

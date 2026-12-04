//! Class review (ADR-0071): a folder of `.folio` submissions read one by one, each verified and
//! unpacked into its own temporary copy, read, and removed. Nothing is written back to any
//! file, nothing is added to the library, nothing is recorded. A package Folio refuses (altered,
//! sealed, from a newer Folio) gets a row that says so.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::archive::{self, ArchiveError};

use super::overview;

/// One submission in the class list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ClassRow {
    pub index: u32,
    pub file_name: String,
    /// `intact`, `not_covered` (intact, but a paper's text predates fingerprints), `disagrees`
    /// (the tables differ from the record), `altered`, `sealed`, `newer`, `unreadable`.
    pub status: String,
    /// Folio's words when a package was refused or the data disagrees.
    pub status_detail: Option<String>,
    pub project_name: String,
    /// Members' names as recorded (empty for a project without members).
    pub people: Vec<String>,
    pub group: bool,
    pub paper_title: String,
    /// The paper's author as the student wrote it on the title page.
    pub author: String,
    pub papers: u32,
    pub words: u32,
    pub style: String,
    pub events: u64,
    pub fingerprint: String,
    pub exported_at: i64,
    pub checkpoints: u32,
    /// Checkpoints whose fingerprint is still in the record.
    pub checkpoints_continued: u32,
    pub citations_open: Option<u32>,
    pub writing_open: Option<u32>,
    /// None when the student never ran the originality check.
    pub originality_open: Option<u32>,
    pub accessibility_open: Option<u32>,
    pub ai_sessions: i64,
    pub ai_passages: u32,
    pub exports: u32,
    /// Names of submitted files whose bytes equal one of this project's recorded exports.
    pub submitted: Vec<String>,
    /// Every hash in the record, in order (to check an instructor's fingerprints later).
    #[serde(skip)]
    pub hashes: Vec<String>,
    /// SHA-256 of every recorded export.
    #[serde(skip)]
    pub export_hashes: Vec<String>,
}

/// The `.folio` files directly in a folder, by name.
pub fn packages_in(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case(archive::EXTENSION))
        })
        .collect();
    v.sort();
    Ok(v)
}

/// SHA-256 of a file, streamed (at most 2 GiB).
pub fn hash_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > 2 << 30 {
            return Err(std::io::Error::other("too large"));
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Read one package into a row. `staging` is a new folder for its temporary copy; it is removed
/// before this returns, whatever happened.
pub fn scan_package(path: &Path, staging: &Path, index: u32) -> ClassRow {
    let mut row = ClassRow {
        index,
        file_name: name_of(path),
        ..Default::default()
    };
    let info = match archive::unpack(path, None, staging) {
        Ok(i) => i,
        Err(e) => {
            let _ = crate::project::remove_tree(staging);
            let (status, detail) = match &e {
                ArchiveError::NeedsPassword | ArchiveError::WrongPassword => ("sealed", None),
                ArchiveError::Refused(s) if s.contains("newer version") => ("newer", Some(s.clone())),
                ArchiveError::Refused(s) => ("altered", Some(s.clone())),
                ArchiveError::Io(_) | ArchiveError::Db(_) => ("unreadable", Some(e.summary())),
            };
            row.status = status.into();
            row.status_detail = detail;
            return row;
        }
    };
    row.project_name = info.name.clone();
    row.exported_at = info.exported_at;
    let db = staging.join(crate::project::DB_FILE);
    let read = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| e.to_string())
        .and_then(|c| storage::harden(&c).map(|_| c).map_err(|e| e.to_string()))
        .and_then(|c| fill(&c, &info.project_id.to_string(), &mut row).map_err(|e| e.to_string()));
    if let Err(e) = read {
        tracing::warn!(error = %e, "could not read a submission");
        row.status = "unreadable".into();
        row.status_detail = Some("Folio could not read this project's data.".into());
    }
    let _ = crate::project::remove_tree(staging);
    row
}

fn fill(c: &Connection, project_id: &str, row: &mut ClassRow) -> rusqlite::Result<()> {
    let rec = overview::record(c, project_id)?;
    row.events = rec.events;
    row.fingerprint = rec.fingerprint.clone();
    row.checkpoints = rec.checkpoints.len() as u32;
    row.checkpoints_continued = rec.checkpoints.iter().filter(|k| k.still_in_record).count() as u32;
    row.status = if !rec.intact {
        "altered"
    } else if !rec.data_agrees || rec.combination_problem.is_some() {
        "disagrees"
    } else if rec.papers_not_covered > 0 {
        "not_covered"
    } else {
        "intact"
    }
    .into();
    if row.status == "disagrees" {
        row.status_detail = rec
            .data_problems
            .first()
            .cloned()
            .or(rec.combination_problem.clone());
    }
    let papers = overview::papers(c)?;
    row.papers = papers.len() as u32;
    if let Some(p) = papers.iter().max_by_key(|p| p.words) {
        row.paper_title = if p.title.trim().is_empty() {
            p.name.clone()
        } else {
            p.title.clone()
        };
        row.author = p.author.clone();
        row.style = p.style.clone();
    }
    row.words = papers.iter().map(|p| p.words).sum();
    if super::has_table(c, "members") {
        // Instructors review; they are not the students whose work this is.
        let members: Vec<_> = crate::people::members(c, None)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| !crate::roles::is_instructor(c, &m.person_id.to_string()))
            .collect();
        row.group = members.len() > 1;
        row.people = members
            .into_iter()
            .map(|m| m.display_name)
            .filter(|n| !n.trim().is_empty())
            .collect();
    }
    row.citations_open = overview::citations(c).ok().map(|s| s.open);
    row.writing_open = overview::writing(c).ok().filter(|s| s.ran).map(|s| s.open);
    row.originality_open = overview::originality(c).ok().filter(|s| s.ran).map(|s| s.open);
    row.accessibility_open = overview::access(c).ok().filter(|s| s.ran).map(|s| s.open);
    row.ai_sessions = c
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'ai.session.started'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    row.ai_passages = super::origin_tally(c)
        .map(|t| t.ai_passages.len() as u32)
        .unwrap_or(0);
    let mut st = c.prepare("SELECT hash FROM audit ORDER BY seq")?;
    row.hashes = st
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut st =
        c.prepare("SELECT payload FROM audit WHERE event_type = 'document.exported' ORDER BY seq")?;
    let payloads: Vec<String> = st
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<_>>()?;
    row.exports = payloads.len() as u32;
    row.export_hashes = payloads
        .iter()
        .filter_map(|p| serde_json::from_str::<serde_json::Value>(p).ok())
        .filter_map(|v| v["sha256"].as_str().map(str::to_string))
        .collect();
    Ok(())
}

/// Read every package in `paths`, in order. `staging` makes a new temporary folder for each;
/// `progress` is told after each one; `cancel` stops before the next one.
pub fn scan(
    paths: &[PathBuf],
    staging: &dyn Fn() -> PathBuf,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(usize, &ClassRow),
) -> Vec<ClassRow> {
    let mut out = Vec::with_capacity(paths.len());
    for (i, p) in paths.iter().enumerate() {
        if cancel.load(Ordering::SeqCst) {
            break;
        }
        let row = scan_package(p, &staging(), i as u32);
        progress(i + 1, &row);
        out.push(row);
    }
    out
}

/// Match submitted files (name, SHA-256) to the rows whose record holds an export with exactly
/// those bytes.
pub fn match_submitted(rows: &mut [ClassRow], submitted: &[(String, String)]) {
    for r in rows.iter_mut() {
        r.submitted = submitted
            .iter()
            .filter(|(_, h)| r.export_hashes.iter().any(|e| e == h))
            .map(|(n, _)| n.clone())
            .collect();
    }
}

/// Where an earlier fingerprint sits in a row's record (1-based), if it does. Packages whose
/// chain does not verify are refused before they get here, so every hash is part of an intact
/// chain.
pub fn anchor(row: &ClassRow, fingerprint: &str) -> Option<u64> {
    let want = fingerprint.trim().to_ascii_lowercase();
    if want.len() != 64 || row.status == "altered" {
        return None;
    }
    row.hashes.iter().position(|h| *h == want).map(|p| p as u64 + 1)
}

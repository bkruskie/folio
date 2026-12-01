//! `backups`: automatic local backups of projects, kept as `.folio` packages (ADR-0030).
//!
//! Each project's backups live in `<data>/backups/projects/<project id>/<time>.folio`, a folder
//! the window never names. A project is backed up when backups are on and its newest backup is
//! older than the interval and the project changed since (its record's fingerprint differs);
//! older backups beyond the number to keep are removed, newest kept. Backups are not encrypted
//! (they cannot ask for a password); they stay in Folio's own data folder.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use csm::{kinds, BackupEntry, Id, PackageInfo};

use crate::archive::{self, ArchiveError};

/// Where a project's backups are kept.
pub fn dir(root: &Path, id: Id<kinds::Project>) -> PathBuf {
    root.join("backups").join("projects").join(id.to_string())
}

/// A backup's file name is `<milliseconds>.folio`; anything else is not a backup.
pub fn valid_file(name: &str) -> bool {
    name.strip_suffix(".folio")
        .is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A project's backups, newest first.
pub fn list(root: &Path, id: Id<kinds::Project>) -> std::io::Result<Vec<BackupEntry>> {
    let d = dir(root, id);
    let mut out = Vec::new();
    if d.is_dir() {
        for e in fs::read_dir(&d)? {
            let e = e?;
            let file = e.file_name().to_string_lossy().into_owned();
            if !valid_file(&file) {
                continue;
            }
            let created_at = file.trim_end_matches(".folio").parse().unwrap_or(0);
            out.push(BackupEntry {
                file,
                project_id: id,
                created_at,
                bytes: e.metadata()?.len(),
            });
        }
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.created_at));
    Ok(out)
}

/// The path of a named backup, if it exists and the name is a backup's.
pub fn path_of(root: &Path, id: Id<kinds::Project>, file: &str) -> Option<PathBuf> {
    valid_file(file)
        .then(|| dir(root, id).join(file))
        .filter(|p| p.is_file())
}

/// Back a project up now. Returns the package written.
pub fn back_up(
    root: &Path,
    id: Id<kinds::Project>,
    name: &str,
) -> Result<(String, PackageInfo), ArchiveError> {
    let d = dir(root, id);
    fs::create_dir_all(&d)?;
    let mut now = csm::now_ms();
    while d.join(format!("{now}.folio")).exists() {
        now += 1;
    }
    let file = format!("{now}.folio");
    let info = archive::export(root, id, name, &d.join(&file), None)?;
    Ok((file, info))
}

/// Remove the oldest backups beyond `keep`. Returns how many were removed.
pub fn prune(root: &Path, id: Id<kinds::Project>, keep: u32) -> std::io::Result<usize> {
    let all = list(root, id)?;
    let mut n = 0;
    for old in all.iter().skip(keep.max(1) as usize) {
        fs::remove_file(dir(root, id).join(&old.file))?;
        n += 1;
    }
    Ok(n)
}

/// The fingerprint of a project's live record (the last hash of its chain).
fn live_fingerprint(root: &Path, id: Id<kinds::Project>) -> Option<String> {
    let db = crate::project::project_dir(root, id).join(crate::project::DB_FILE);
    let c = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    crate::audit::verify_chain(&c).ok().map(|c| c.head)
}

/// One project that is due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub id: Id<kinds::Project>,
    pub name: String,
}

/// Which active projects are due for a backup at `now`.
pub fn due(app: &Connection, root: &Path, now: i64) -> Result<Vec<Due>, csm::ErrorEnvelope> {
    let s = crate::settings::backups(app)?;
    if !s.enabled {
        return Ok(Vec::new());
    }
    let interval = i64::from(s.interval_hours) * 3_600_000;
    let mut out = Vec::new();
    for p in crate::project::list(app, Some(root))? {
        if p.status != csm::ProjectStatus::Active || !p.folder_present {
            continue;
        }
        let newest = list(root, p.id).ok().and_then(|l| l.into_iter().next());
        let is_due = match newest {
            None => true,
            Some(b) if now - b.created_at < interval => false,
            // Due by time: back up only if the project changed since its newest backup.
            Some(b) => {
                let before = archive::fingerprint_of(&dir(root, p.id).join(&b.file), None).ok();
                before.is_none() || before != live_fingerprint(root, p.id)
            }
        };
        if is_due {
            out.push(Due {
                id: p.id,
                name: p.name,
            });
        }
    }
    Ok(out)
}

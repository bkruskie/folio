//! The draft journal (ADR-0053): words typed since the last save, kept on disk so a crash or a
//! power cut loses at most a fraction of a second of typing.
//!
//! * **What is written.** The editor sends, a fraction of a second after typing (`draft.journal`,
//!   a session action, not a record), the top-level blocks that differ from the saved version it
//!   started from, the block order when it changed, and the origins it saw. One JSON line per
//!   write is appended to `<project>/drafts/<document id>.jsonl`; the file is synced to disk in
//!   batches ([`DraftWriter::sync`], every quarter second) and compacted to its last line when it
//!   grows.
//! * **What is offered.** On opening the paper, a journal whose text differs from the saved paper
//!   is offered back (`draft.pending` → [`DraftOffer`]): how many words, which passages. Nothing
//!   is applied without the student: `document.recover_draft` saves it as a new version with the
//!   origin `restored` (from the journal, with its time) and records `document.draft_recovered`;
//!   `document.discard_draft` records `document.draft_discarded`. Either removes the journal.
//! * **What is not.** The journal is not part of the record, of packages or of backups: it is a
//!   safety copy of the window's unsaved state, cleared (`draft.clear`) once a save has it.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use csm::{kinds, DocumentStatus, DraftJournalWrite, DraftOffer, Id, SegmentOriginReport};

/// The folder in a project's directory that holds draft journals.
pub const DIR: &str = "drafts";
/// Largest write accepted (the changed blocks of one editor state).
pub const MAX_WRITE_BYTES: usize = 4 * 1024 * 1024;
/// A journal longer than this is rewritten as its last entry.
const COMPACT_AT: u64 = 256 * 1024;
/// How often batched writes are synced to disk.
pub const SYNC_EVERY_MS: u64 = 250;

/// One line of a journal: what the window sent, and when Folio wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub document_id: String,
    pub base_revision: u64,
    pub seq: u64,
    pub at: i64,
    #[serde(default)]
    pub order: Option<Vec<String>>,
    #[serde(default)]
    pub blocks: Vec<Value>,
    #[serde(default)]
    pub origins: Vec<SegmentOriginReport>,
}

/// Where a document's journal lives in a project folder.
pub fn journal_path(project_dir: &Path, document: Id<kinds::Document>) -> PathBuf {
    project_dir.join(DIR).join(format!("{document}.jsonl"))
}

/// Check a write from the window: sizes, segment ids, blocks that are objects with a segment id.
pub fn check(w: &DraftJournalWrite) -> Result<(), String> {
    if w.base_revision == 0 {
        return Err("Say which saved version the text is based on.".into());
    }
    if w.blocks.len() > 60_000 || w.order.as_ref().is_some_and(|o| o.len() > 60_000) {
        return Err("Too many passages in one draft.".into());
    }
    let ok_id = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    if let Some(o) = &w.order {
        if !o.iter().all(|s| ok_id(s)) {
            return Err("A passage id in the draft is malformed.".into());
        }
    }
    for b in &w.blocks {
        match b.pointer("/attrs/segmentId").and_then(Value::as_str) {
            Some(s) if ok_id(s) => {}
            _ => return Err("Every passage in a draft needs its id.".into()),
        }
    }
    if w.origins.len() > 10_000 {
        return Err("Too many change reports in one draft.".into());
    }
    Ok(())
}

/// The journal's last complete entry (a line cut short by a crash is skipped).
pub fn latest(path: &Path) -> Option<Entry> {
    let text = fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .find_map(|l| serde_json::from_str::<Entry>(l).ok())
}

/// The paper as the journal has it: the base version's blocks, with the journal's blocks put in
/// their place and in the journal's order.
pub fn reconstruct(base: &Value, e: &Entry) -> Result<Value, String> {
    let blocks = base
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let seg = |b: &Value| {
        b.pointer("/attrs/segmentId")
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let base_order: Vec<String> = blocks.iter().filter_map(seg).collect();
    let mut by_id: HashMap<String, Value> = blocks
        .into_iter()
        .filter_map(|b| seg(&b).map(|s| (s, b)))
        .collect();
    for b in &e.blocks {
        if let Some(s) = seg(b) {
            by_id.insert(s, b.clone());
        }
    }
    let order = e.order.clone().unwrap_or(base_order);
    let mut content = Vec::with_capacity(order.len());
    for s in &order {
        match by_id.get(s) {
            Some(b) => content.push(b.clone()),
            None => return Err("The draft names a passage Folio does not have.".into()),
        }
    }
    Ok(json!({ "type": "doc", "content": content }))
}

/// What the journal would bring back for `document`, if it differs from the saved paper: the
/// offer, the body it would save and the entry. `None` when there is no journal, it cannot be
/// read, it is for a version Folio does not have, or it holds nothing the saved paper lacks.
pub fn offer(
    conn: &Connection,
    project_dir: &Path,
    document: Id<kinds::Document>,
) -> rusqlite::Result<Option<(DraftOffer, Value, Entry)>> {
    let Some(e) = latest(&journal_path(project_dir, document)) else {
        return Ok(None);
    };
    if e.document_id != document.to_string() {
        return Ok(None);
    }
    let Some(cur) = crate::documents::get(conn, document)? else {
        return Ok(None);
    };
    if cur.summary.status == DocumentStatus::Archived || e.base_revision > cur.summary.revision.0 {
        return Ok(None);
    }
    let Some(base) = crate::documents::version(conn, document, e.base_revision)? else {
        return Ok(None);
    };
    let Ok(body) = reconstruct(&base.body, &e) else {
        return Ok(None);
    };
    let now = crate::documents::text_segments(&cur.body);
    let then = crate::documents::text_segments(&body);
    if body == cur.body {
        return Ok(None);
    }
    let old: HashMap<&str, &str> = now.iter().map(|(s, t)| (s.as_str(), t.as_str())).collect();
    let new_ids: std::collections::HashSet<&str> = then.iter().map(|(s, _)| s.as_str()).collect();
    let (mut added, mut removed, mut passages) = (0u32, 0u32, 0u32);
    let mut preview = String::new();
    for (s, t) in &then {
        let before = old.get(s.as_str()).copied().unwrap_or("");
        if before == t {
            continue;
        }
        passages += 1;
        let (a, r) = word_change(before, t);
        added += a;
        removed += r;
        if preview.is_empty() {
            preview = t.chars().take(160).collect();
        }
    }
    for (s, t) in &now {
        if !new_ids.contains(s.as_str()) {
            passages += 1;
            removed += t.split_whitespace().count() as u32;
        }
    }
    // Only formatting differs: still the student's unsaved work.
    let passages = passages.max(1);
    Ok(Some((
        DraftOffer {
            document_id: document,
            base_revision: e.base_revision,
            journaled_at: e.at,
            words_added: added,
            words_removed: removed,
            passages,
            preview,
        },
        body,
        e,
    )))
}

/// Words in `after` that `before` does not have, and the other way round (as multisets).
pub fn word_change(before: &str, after: &str) -> (u32, u32) {
    let mut counts: HashMap<&str, i64> = HashMap::new();
    for w in before.split_whitespace() {
        *counts.entry(w).or_default() += 1;
    }
    let mut added = 0u32;
    for w in after.split_whitespace() {
        let c = counts.entry(w).or_default();
        if *c > 0 {
            *c -= 1;
        } else {
            added += 1;
        }
    }
    let removed = counts.values().filter(|c| **c > 0).sum::<i64>() as u32;
    (added, removed)
}

/// Appends journal lines and syncs them to disk in batches. One per app; the host calls
/// [`DraftWriter::sync`] on a short timer.
#[derive(Default)]
pub struct DraftWriter {
    open: HashMap<PathBuf, (File, bool)>,
}

impl DraftWriter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one write for a document of the project in `project_dir`. Written at once (so a
    /// crash of Folio alone loses nothing); synced to disk by the next [`Self::sync`].
    pub fn append(&mut self, project_dir: &Path, w: &DraftJournalWrite, at: i64) -> std::io::Result<()> {
        let path = journal_path(project_dir, w.document_id);
        let entry = Entry {
            document_id: w.document_id.to_string(),
            base_revision: w.base_revision,
            seq: w.seq,
            at,
            order: w.order.clone(),
            blocks: w.blocks.clone(),
            origins: w.origins.clone(),
        };
        let mut line = serde_json::to_vec(&entry).map_err(std::io::Error::other)?;
        line.push(b'\n');
        let long = fs::metadata(&path).map(|m| m.len() > COMPACT_AT).unwrap_or(false);
        if long {
            // Rewrite as this entry alone: written beside, synced, then renamed over.
            self.open.remove(&path);
            let part = path.with_extension("jsonl.part");
            {
                let mut f = File::create(&part)?;
                f.write_all(&line)?;
                f.sync_data()?;
            }
            fs::rename(&part, &path)?;
            sync_dir(path.parent());
            return Ok(());
        }
        if !self.open.contains_key(&path) {
            let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
            let new_dir = !dir.exists();
            fs::create_dir_all(&dir)?;
            let existed = path.exists();
            let f = OpenOptions::new().create(true).append(true).open(&path)?;
            if new_dir {
                sync_dir(dir.parent());
            }
            if !existed {
                sync_dir(Some(&dir));
            }
            self.open.insert(path.clone(), (f, false));
        }
        let (f, dirty) = self.open.get_mut(&path).expect("just opened");
        f.write_all(&line)?;
        *dirty = true;
        Ok(())
    }

    /// Sync every journal written since the last sync. Returns how many were synced.
    pub fn sync(&mut self) -> usize {
        let mut n = 0;
        for (f, dirty) in self.open.values_mut() {
            if *dirty {
                if let Err(e) = f.sync_data() {
                    tracing::warn!(error = %e, "could not sync a draft journal");
                }
                *dirty = false;
                n += 1;
            }
        }
        n
    }

    /// The window has saved everything up to `through_seq`: remove the journal unless a later
    /// write is in it.
    pub fn clear(&mut self, project_dir: &Path, document: Id<kinds::Document>, through_seq: u64) -> bool {
        let path = journal_path(project_dir, document);
        match latest(&path) {
            Some(e) if e.seq > through_seq => false,
            _ => {
                self.open.remove(&path);
                let _ = fs::remove_file(&path);
                true
            }
        }
    }

    /// Forget a journal (after it was recovered or discarded).
    pub fn forget(&mut self, path: &Path) {
        self.open.remove(path);
    }

    /// Close every open journal (a project closed).
    pub fn close_all(&mut self) {
        self.sync();
        self.open.clear();
    }
}

/// Make a new file's name durable (Unix; elsewhere the file system does it).
fn sync_dir(dir: Option<&Path>) {
    #[cfg(unix)]
    if let Some(d) = dir {
        if let Ok(f) = File::open(d) {
            let _ = f.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(seg: &str, text: &str) -> Value {
        json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": text }] })
    }

    #[test]
    fn a_journal_rebuilds_the_paper_from_its_base_and_skips_a_torn_last_line() {
        let base = json!({ "type": "doc", "content": [p("seg_a", "One."), p("seg_b", "Two.")] });
        let e = Entry {
            document_id: "doc_x".into(),
            base_revision: 3,
            seq: 1,
            at: 5,
            order: Some(vec!["seg_a".into(), "seg_c".into(), "seg_b".into()]),
            blocks: vec![p("seg_c", "Three words here."), p("seg_a", "One more.")],
            origins: vec![],
        };
        let body = reconstruct(&base, &e).expect("test");
        let texts: Vec<String> = crate::documents::text_segments(&body)
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(texts, ["One more.", "Three words here.", "Two."]);
        let missing = Entry {
            order: Some(vec!["seg_z".into()]),
            ..e.clone()
        };
        assert!(reconstruct(&base, &missing).is_err());

        let dir = tempfile::tempdir().expect("test");
        let path = dir.path().join("j.jsonl");
        let mut text = serde_json::to_string(&e).expect("test");
        text.push('\n');
        text.push_str("{\"document_id\":\"doc_x\",\"base_rev");
        fs::write(&path, text).expect("test");
        assert_eq!(latest(&path), Some(e));
    }

    #[test]
    fn words_are_counted_as_added_and_removed() {
        assert_eq!(
            word_change("The cat sat.", "The cat sat. It purred loudly."),
            (3, 0)
        );
        assert_eq!(word_change("a b c", "a c"), (0, 1));
        assert_eq!(word_change("", ""), (0, 0));
    }

    #[test]
    fn the_writer_appends_syncs_compacts_and_clears_only_what_was_saved() {
        let dir = tempfile::tempdir().expect("test");
        let doc: Id<kinds::Document> = Id::new();
        let mut w = DraftWriter::new();
        let write = |seq: u64, text: &str| DraftJournalWrite {
            document_id: doc,
            base_revision: 1,
            seq,
            order: None,
            blocks: vec![p("seg_a", text)],
            origins: vec![],
        };
        w.append(dir.path(), &write(1, "first"), 10).expect("test");
        w.append(dir.path(), &write(2, "second"), 11).expect("test");
        assert_eq!(w.sync(), 1);
        assert_eq!(w.sync(), 0);
        let path = journal_path(dir.path(), doc);
        assert_eq!(latest(&path).expect("test").seq, 2);
        assert_eq!(fs::read_to_string(&path).expect("test").lines().count(), 2);
        // Saved through 1 only: the journal stays.
        assert!(!w.clear(dir.path(), doc, 1));
        assert!(path.exists());
        // A long journal is rewritten as its last entry.
        let big = "word ".repeat(70_000);
        w.append(dir.path(), &write(3, &big), 12).expect("test");
        w.append(dir.path(), &write(4, "short"), 13).expect("test");
        assert_eq!(fs::read_to_string(&path).expect("test").lines().count(), 1);
        assert_eq!(latest(&path).expect("test").seq, 4);
        assert!(w.clear(dir.path(), doc, 4));
        assert!(!path.exists());
    }

    #[test]
    fn malformed_writes_are_refused() {
        let doc: Id<kinds::Document> = Id::new();
        let mut w = DraftJournalWrite {
            document_id: doc,
            base_revision: 1,
            seq: 1,
            order: None,
            blocks: vec![],
            origins: vec![],
        };
        assert!(check(&w).is_ok());
        w.blocks = vec![json!({ "type": "paragraph" })];
        assert!(check(&w).is_err());
        w.blocks = vec![];
        w.order = Some(vec!["../etc".into()]);
        assert!(check(&w).is_err());
        w.order = None;
        w.base_revision = 0;
        assert!(check(&w).is_err());
    }
}

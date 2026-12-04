//! Insight (ADR-0071): statistics, the overview, and the class review of a folder of `.folio`
//! submissions. Everything here reads: the open project's database through read-only queries,
//! and each submission through its own temporary unpacked copy, removed once read. Folders come
//! from the system's own dialogs; the window never sees a path, only file names.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use csm::{ErrorCode, ErrorEnvelope};
use domain::insight::{self, class, ActivityKind};
use domain::project;
use serde_json::{json, Value};

use super::{encode, internal, no_project, stopped, CoreHost};

/// The class review in progress or done: the rows read so far and where each file is.
#[derive(Default)]
pub struct ClassState {
    /// Bumped by every new review: a scan of an older one stops writing here.
    generation: u64,
    folder: String,
    paths: Vec<PathBuf>,
    rows: Vec<class::ClassRow>,
    running: bool,
    cancel: Arc<AtomicBool>,
    submitted_folder: Option<String>,
    submitted: Vec<(String, String)>,
}

pub type ClassReview = Arc<Mutex<ClassState>>;

/// Called with progress (`{ running, done, total }`) after each package.
pub type Notify = Arc<dyn Fn(Value) + Send + Sync>;

fn bad(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "insight")
}

fn label(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn list_value(s: &ClassState) -> Value {
    json!({
        "folder": s.folder,
        "running": s.running,
        "done": s.rows.len(),
        "total": s.paths.len(),
        "rows": s.rows,
        "submitted_folder": s.submitted_folder,
        "submitted_files": s.submitted.len(),
    })
}

impl CoreHost {
    /// Read every `.folio` file in `folder` (chosen in the system's dialog) on a thread of its
    /// own; `notify` hears progress after each one. A review already running is stopped.
    pub fn class_review_start(&self, folder: &Path, notify: Notify) -> Result<Value, ErrorEnvelope> {
        let paths = class::packages_in(folder).map_err(|_| internal("Folio could not read that folder."))?;
        let cancel = Arc::new(AtomicBool::new(false));
        let generation = {
            let mut s = self.class.lock().map_err(|_| stopped())?;
            s.cancel.store(true, Ordering::SeqCst);
            s.generation += 1;
            s.folder = label(folder);
            s.paths = paths.clone();
            s.rows = Vec::with_capacity(paths.len());
            s.running = !paths.is_empty();
            s.cancel = cancel.clone();
            s.submitted_folder = None;
            s.submitted.clear();
            s.generation
        };
        let state = self.class.clone();
        let root = self.dirs.data.clone();
        let total = paths.len();
        let started = json!({ "running": total > 0, "done": 0, "total": total, "folder": label(folder) });
        let spawned = std::thread::Builder::new()
            .name("folio-class-review".into())
            .spawn(move || {
                let staging = || project::new_staging(&root);
                let rows = class::scan(&paths, &staging, &cancel, &mut |done, row| {
                    let mine = match state.lock() {
                        Ok(mut s) if s.generation == generation => {
                            s.rows.push(row.clone());
                            true
                        }
                        _ => false,
                    };
                    if mine {
                        notify(json!({ "running": done < total, "done": done, "total": total }));
                    }
                });
                if let Ok(mut s) = state.lock() {
                    if s.generation == generation {
                        s.running = false;
                        let submitted = s.submitted.clone();
                        class::match_submitted(&mut s.rows, &submitted);
                        let done = s.rows.len();
                        drop(s);
                        notify(json!({ "running": false, "done": done, "total": total, "cancelled": rows.len() < total }));
                    }
                }
            });
        if spawned.is_err() {
            return Err(internal("Folio could not start reading the folder."));
        }
        Ok(started)
    }

    /// Stop a class review that is running (the rows read so far stay).
    pub fn class_review_cancel(&self) {
        if let Ok(s) = self.class.lock() {
            s.cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Forget the class list.
    pub fn class_review_clear(&self) {
        if let Ok(mut s) = self.class.lock() {
            s.cancel.store(true, Ordering::SeqCst);
            let generation = s.generation + 1;
            *s = ClassState {
                generation,
                ..Default::default()
            };
        }
    }

    /// Hash every file in `folder` (submitted papers, chosen in the system's dialog) and match
    /// each to the rows whose record holds an export with exactly those bytes.
    pub fn class_review_submitted(&self, folder: &Path) -> Result<Value, ErrorEnvelope> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
            .map_err(|_| internal("Folio could not read that folder."))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        let hashed: Vec<(String, String)> = files
            .iter()
            .filter_map(|p| class::hash_file(p).ok().map(|h| (label(p), h)))
            .collect();
        let mut s = self.class.lock().map_err(|_| stopped())?;
        s.submitted_folder = Some(label(folder));
        s.submitted = hashed;
        let submitted = s.submitted.clone();
        class::match_submitted(&mut s.rows, &submitted);
        let matched = s.rows.iter().filter(|r| !r.submitted.is_empty()).count();
        Ok(json!({ "files": s.submitted.len(), "matched": matched }))
    }

    /// The path of one row's file, to open it for review (the shell opens it; the window gets
    /// the name only).
    pub fn class_review_path(&self, index: u32) -> Result<PathBuf, ErrorEnvelope> {
        let s = self.class.lock().map_err(|_| stopped())?;
        s.paths
            .get(index as usize)
            .cloned()
            .ok_or_else(|| bad("That submission is not in the class list."))
    }

    /// Queries for the statistics, the overview and the class list. `None` when the name is not
    /// one of these.
    pub(super) fn insight_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        if !matches!(
            name,
            "insight.statistics" | "insight.overview" | "insight.entries" | "class.list" | "class.anchor"
        ) {
            return None;
        }
        Some(self.insight_query_in(name, args))
    }

    fn insight_query_in(&self, name: &str, args: &Value) -> Result<Value, ErrorEnvelope> {
        match name {
            "class.list" => {
                let s = self.class.lock().map_err(|_| stopped())?;
                return Ok(list_value(&s));
            }
            // Does an instructor's earlier fingerprint lie in this submission's record?
            "class.anchor" => {
                let index = args["index"].as_u64().ok_or_else(|| bad("Which submission?"))?;
                let fp = args["fingerprint"].as_str().unwrap_or("");
                if fp.len() > 200 {
                    return Err(bad("A fingerprint is 64 hexadecimal characters."));
                }
                let s = self.class.lock().map_err(|_| stopped())?;
                let row = s
                    .rows
                    .iter()
                    .find(|r| u64::from(r.index) == index)
                    .ok_or_else(|| bad("That submission is not in the class list."))?;
                return Ok(json!({
                    "index": index,
                    "found_at": class::anchor(row, fp),
                    "events": row.events,
                    "well_formed": fp.trim().len() == 64 && fp.trim().bytes().all(|b| b.is_ascii_hexdigit()),
                }));
            }
            _ => {}
        }
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let conn = db.conn();
        match name {
            "insight.statistics" => {
                encode(insight::statistics(conn).map_err(|_| internal("Could not count the statistics."))?)
            }
            "insight.overview" => {
                let id = core.open_project_id().ok_or_else(no_project)?;
                encode(
                    insight::overview::overview(conn, &id.to_string())
                        .map_err(|_| internal("Could not read the overview."))?,
                )
            }
            "insight.entries" => {
                let key = args["person"].as_str().unwrap_or("");
                let kind = args["kind"]
                    .as_str()
                    .and_then(ActivityKind::parse)
                    .ok_or_else(|| bad("Which activity?"))?;
                let day = args["day"].as_i64();
                let (entries, more) = insight::activity_entries(conn, key, kind, day)
                    .map_err(|_| internal("Could not read the record."))?;
                Ok(json!({ "entries": entries, "more": more }))
            }
            _ => Err(bad("Unknown query.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::time::Duration;

    #[test]
    fn insight_queries_read_and_the_class_review_reads_a_folder_in_the_background() {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        // No project: the project queries say so; the class list is empty.
        assert!(h.query("insight.statistics", &json!({})).is_err());
        let l = h.query("class.list", &json!({})).expect("list");
        assert_eq!(l["total"], 0);
        // An empty folder of submissions: done at once.
        let folder = d.path().join("subs");
        std::fs::create_dir_all(&folder).expect("dir");
        std::fs::write(folder.join("readme.txt"), "x").expect("write");
        let heard: Arc<Mutex<Vec<Value>>> = Arc::default();
        let h2 = heard.clone();
        let r = h
            .class_review_start(&folder, Arc::new(move |v| h2.lock().expect("lock").push(v)))
            .expect("start");
        assert_eq!(r["total"], 0);
        for _ in 0..50 {
            if h.query("class.list", &json!({})).expect("list")["running"] == false {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let l = h.query("class.list", &json!({})).expect("list");
        assert_eq!(l["running"], false);
        assert_eq!(l["folder"], "subs");
        assert!(h.class_review_path(0).is_err());
        assert!(h
            .query("class.anchor", &json!({ "index": 0, "fingerprint": "a" }))
            .is_err());
        h.class_review_clear();
        assert_eq!(h.query("class.list", &json!({})).expect("list")["folder"], "");
    }
}

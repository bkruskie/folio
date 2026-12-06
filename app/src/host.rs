//! The trusted host: owns the core, the session, the scheduler and the search projection, and is
//! the only thing the window's IPC commands talk to. Kept free of Tauri types so it is tested
//! without a window.
//!
//! * The actor is fixed here (the local user). Nothing sent from the window can change it.
//! * Commands arrive as untrusted JSON and are decoded here; malformed input becomes an
//!   `ErrorEnvelope`, never a panic.
//! * Some commands are host-only: the window can never send them (e.g. `asset.import`, which
//!   takes file paths; paths come only from the native file dialog and drag-drop, in Rust).
//! * After every change the outbox is drained to the window and to the search projection.
//!   Events are hints; the UI re-queries on gaps (ADR-0008).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use csm::{kinds, Actor, AppearanceSettings, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id};
use domain::assets::{self, Extractor};
use domain::migrations::{APP, APP_DB_VERSION};
use domain::models;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::search::{self, SearchProjection};
use domain::{assistant, project, research, settings, tasks, Core, Policy, Session, Subscriber};
use inference::backends::{self, ChatBackend};
use storage::Database;

use crate::models::ModelRuntime;

mod assist;
mod capture_ingest;
mod checkpoints;
mod compute;
mod doctor;
pub mod feedback;
mod glass;
mod groupwork;
mod handoff;
mod insight;
pub use insight::Notify as InsightNotify;
mod merge;
mod originality;
mod pictures;
mod reference;
mod sources;
pub use assist::{ASSIST_STOP, MODELS_TEST};
pub use capture_ingest::{MAX_WRONG_CODES, NO_PROJECT, PAIRING_TTL};
pub use compute::{Interpreter, CODE_RUN, CODE_STOP};
pub use glass::{set_child, set_pdfium, READ_FIGURE};
pub use originality::{CHECK as ORIGINALITY_CHECK, MEANING as ORIGINALITY_MEANING};
pub use reference::CITE as REFERENCE_CITE;

/// Event stream name for the app database. A project's stream is named by its project ID.
pub const APP_STREAM: &str = "app";

/// Closes the open project. A session action, not a record change: it is handled by the host,
/// writes nothing and is therefore not audited.
pub const CLOSE_PROJECT: &str = "session.close_project";
/// Rebuild the open project's search index from its records (a projection, not audited).
pub const REBUILD_SEARCH: &str = "search.rebuild";

/// Load a registered model into the local server (a session action: which model runs is the
/// user's choice, not a record). Payload: `LoadModel`.
pub const RUNTIME_LOAD: &str = "runtime.load";
/// Stop the local server.
pub const RUNTIME_UNLOAD: &str = "runtime.unload";

/// The editor's unsaved state, written to the project's draft journal (a session action, not a
/// record; ADR-0053). Payload: `DraftJournalWrite`.
pub const DRAFT_JOURNAL: &str = "draft.journal";
/// Everything up to `through_seq` is saved: the journal can go. Payload: `{ document_id, through_seq }`.
pub const DRAFT_CLEAR: &str = "draft.clear";

/// Open a project read-only, to review it (ADR-0053): every change is refused until it is closed
/// or opened normally; nothing is recorded in it, not even the visit or reading activity.
/// Target: the project.
pub const REVIEW_PROJECT: &str = "session.review_project";
/// What the window may still do while a project is open for review.
const REVIEW_ALLOWED: &[&str] = &[
    CLOSE_PROJECT,
    REVIEW_PROJECT,
    project::OPEN,
    RUNTIME_LOAD,
    RUNTIME_UNLOAD,
];

/// Commands only trusted code may run. Refused when they come from the window.
const HOST_ONLY: &[&str] = &[
    domain::documents::EXPORT_WRITTEN,
    assets::IMPORT,
    domain::vision::PROJECTOR_SET,
    models::REGISTER,
    models::SET_IMAGE,
    assistant::SESSION_START,
    assistant::EXCHANGE_RECORD,
    assistant::VISION_RECORD,
    domain::capture::ENABLE,
    domain::people::ENSURE,
    domain::people::JOIN,
    domain::people::PASS,
    domain::people::RECEIVE,
    domain::group::PERSON_REKEY,
    domain::group::REKEY,
    domain::group::REPLACE_KEY,
    domain::merge::APPLY,
    domain::roles::ADD_INSTRUCTOR,
    domain::roles::KEY_BREAK,
    domain::problems::RECORD,
    domain::problems::FIXED,
    project::IMPORT_UNPACKED,
    project::PACKAGE_WRITTEN,
    domain::compute::LAKE_SET,
    domain::reference::PACK_INSTALL,
    domain::feedback::SUBMISSION_OPEN,
    domain::feedback::FILE_WRITTEN,
    domain::feedback::IMPORT,
];

#[cfg(test)]
mod find_tests;
mod packages;
#[cfg(test)]
mod policy_audit;

/// Open an assistant session (a session action: the host fills in the model it will really use
/// and records `ai.session.start`). Payload: `StartAssist`.
pub const ASSIST_START: &str = "assistant.start";
/// Ask in a session (a session action: the host finds the passages, calls the local model
/// outside the core lock, and records the exchange as Folio). Payload: `AskAssist`.
pub const ASSIST_ASK: &str = "assistant.ask";
/// What the assistant actor may do inside a session: propose, never decide.
pub const ASSISTANT_MAY: &[&str] = &[
    research::EVIDENCE_PROPOSE,
    domain::claims::SUGGEST_KIND,
    domain::claims::PROPOSE_LINK,
    domain::comments::PROPOSE,
    domain::learning::PROPOSE_CONNECTION,
    domain::learning::PROPOSE_LINKS,
];
/// Turn statements of a recorded answer into connections the assistant suggests (a session
/// action: the student asks; Folio reads each statement and its passages from the record).
/// Payload: `{ session_id, message_id, statements: [index], concept_id? }`.
pub const ASSIST_CONNECTIONS: &str = "assistant.propose_connections";
/// Turn statements of a recorded answer that name two or more of the student's concepts into
/// links the assistant suggests between them (a session action: the student asks; Folio reads
/// each statement and finds the concepts it names). Payload: `{ session_id, message_id,
/// statements: [index] }` (ADR-0062).
pub const ASSIST_CONCEPT_LINKS: &str = "assistant.propose_concept_links";
/// Turn Review findings into comments the assistant proposes on the paper (a session action:
/// the student asks; Folio reads each finding from the recorded exchange and proposes it as the
/// assistant of that session). Payload: `{ session_id, message_id, findings: [index] }`.
pub const ASSIST_REVIEW_COMMENTS: &str = "assistant.review_comments";
/// Characters of source text given to a model when its context size is not known.
const DEFAULT_PASSAGE_BUDGET: usize = 6_000;

/// Re-read the models folder and register any GGUF file found there (a session action).
pub const SCAN_MODELS: &str = "models.scan";

/// Largest label picture accepted.
pub const MAX_LABEL_IMAGE: u64 = 1024 * 1024;

/// Where the app keeps its data. Created on first start.
#[derive(Debug, Clone)]
pub struct DataDirs {
    pub data: PathBuf,
    pub backups: PathBuf,
    pub logs: PathBuf,
}

impl DataDirs {
    pub fn under(root: &Path) -> Self {
        Self {
            data: root.to_path_buf(),
            backups: root.join("backups"),
            logs: root.join("logs"),
        }
    }
}

pub struct CoreHost {
    core: Mutex<Core>,
    projection: Mutex<Option<Projections>>,
    scheduler: Mutex<Option<Scheduler>>,
    session: Session,
    dirs: DataDirs,
    models: Arc<ModelRuntime>,
    /// Folio Capture's one-time pairing code and when it expires (memory only).
    capture_pairing: Mutex<Option<(String, std::time::Instant)>>,
    /// The port the capture receiver listens on, 0 when it is not listening (set by the shell).
    capture_listening: std::sync::atomic::AtomicU32,
    /// Another program already holds the receiver's port (audit O7): no code is shown.
    capture_port_taken: std::sync::atomic::AtomicBool,
    /// The last earlier fingerprint checked with `record.anchor`, and its project: the
    /// instructor report made next for that project says whether it was found (audit O3).
    checked_anchor: Mutex<Option<(String, String)>>,
    /// Wrong pairing codes tried against the code being shown.
    capture_wrong_codes: std::sync::atomic::AtomicU32,
    /// Dropping this stops the automatic backup thread.
    backup_stop: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    /// A fixed assistant backend (tests and demos); `None` uses the assigned models.
    assist_backend: Mutex<Option<Arc<dyn ChatBackend>>>,
    /// Answers being written now, by session: Stop cancels them.
    asking: Mutex<std::collections::HashMap<Id<kinds::AiSession>, inference::http::Cancel>>,
    /// True once a detector runs in the background (files are then looked at on project open).
    detecting: std::sync::atomic::AtomicBool,
    /// Draft journals: appended at once, synced to disk in batches by a timer thread.
    drafts: Arc<Mutex<domain::drafts::DraftWriter>>,
    /// True while the open project is open for review (read-only).
    review: std::sync::atomic::AtomicBool,
    /// A `.folio` file opened for review without being brought in (ADR-0055): its summary, until
    /// the review ends and its unpacked copy is removed.
    review_package: Mutex<Option<csm::ProjectSummary>>,
    /// A group member's hand-off file waiting for the student's decision (ADR-0059).
    pending_handoff: Mutex<Option<handoff::PendingHandoff>>,
    /// The class review (ADR-0071): a folder of submissions read in the background.
    class: insight::ClassReview,
}

/// The open project's projections: the search index follows its events.
struct Projections {
    search: SearchProjection,
    /// Everything else in the project (ADR-0064).
    find: domain::find::FindProjection,
}
impl Subscriber for Projections {
    fn deliver(&mut self, d: &EventDelivery) -> Result<(), String> {
        self.search.deliver(d)?;
        self.find.deliver(d)
    }
    fn flush(&mut self) -> Result<(), String> {
        self.search.flush()?;
        self.find.flush()
    }
}

struct Collect(Vec<EventDelivery>);
impl Subscriber for Collect {
    fn deliver(&mut self, d: &EventDelivery) -> Result<(), String> {
        self.0.push(d.clone());
        Ok(())
    }
}

/// The draft-journal writer and its timer thread, which syncs batched writes to disk every
/// quarter second and stops when the writer is dropped.
fn draft_writer() -> Arc<Mutex<domain::drafts::DraftWriter>> {
    let w = Arc::new(Mutex::new(domain::drafts::DraftWriter::new()));
    let weak = Arc::downgrade(&w);
    let _ = std::thread::Builder::new()
        .name("draft-journal-sync".into())
        .spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(domain::drafts::SYNC_EVERY_MS));
            let Some(writer) = weak.upgrade() else { return };
            if let Ok(mut g) = writer.lock() {
                g.sync();
            }
            drop(writer);
        });
    w
}

/// Every change refused while a project is open for review.
pub(crate) fn review_refusal() -> ErrorEnvelope {
    ErrorEnvelope::new(
        ErrorCode::AuthDenied,
        "This project is open for review: nothing in it can be changed. Close it, or open it normally, to work in it.",
        "review",
    )
}

fn internal(summary: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::InternalInvariant, summary, "host")
}

fn encode<T: serde::Serialize>(v: T) -> Result<Value, ErrorEnvelope> {
    serde_json::to_value(v).map_err(|_| internal("Could not encode the answer."))
}

fn stopped() -> ErrorEnvelope {
    internal("The core stopped after an earlier error. Restart Folio.")
}

fn no_project() -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::NotFoundProject, "Open a project first.", "host")
}

impl CoreHost {
    /// Open (and if needed create or upgrade, with a backup first) the app database.
    pub fn open(dirs: &DataDirs) -> Result<Self, storage::StorageError> {
        std::fs::create_dir_all(&dirs.data)?;
        let db = Database::open(&dirs.data.join("app.sqlite"), APP, &dirs.backups)?;
        let mut policy = Policy::new();
        settings::grant(&mut policy);
        project::grant(&mut policy);
        tasks::grant(&mut policy);
        assets::grant(&mut policy);
        models::grant(&mut policy);
        research::grant(&mut policy);
        domain::claims::grant(&mut policy);
        domain::citecheck::grant(&mut policy);
        domain::provenance::grant(&mut policy);
        domain::learning::grant(&mut policy);
        domain::capture::grant(&mut policy);
        domain::documents::grant(&mut policy);
        domain::comments::grant(&mut policy);
        domain::assignment::grant(&mut policy);
        assistant::grant(&mut policy);
        domain::vision::grant(&mut policy);
        domain::annotations::grant(&mut policy);
        domain::sourcedetails::grant(&mut policy);
        domain::writing::grant(&mut policy);
        domain::compute::grant(&mut policy);
        domain::reference::grant(&mut policy);
        domain::people::grant(&mut policy);
        domain::group::grant(&mut policy);
        domain::merge::grant(&mut policy);
        domain::integrity::grant(&mut policy);
        domain::find::grant(&mut policy);
        domain::sourcemgr::grant(&mut policy);
        domain::stylechange::grant(&mut policy);
        domain::roles::grant(&mut policy);
        domain::problems::grant(&mut policy);
        domain::feedback::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(&dirs.data);
        settings::register(&mut core);
        project::register(&mut core);
        tasks::register(&mut core);
        assets::register(&mut core);
        models::register(&mut core);
        research::register(&mut core);
        domain::claims::register(&mut core);
        domain::citecheck::register(&mut core);
        domain::provenance::register(&mut core);
        domain::learning::register(&mut core);
        domain::capture::register(&mut core);
        domain::documents::register(&mut core);
        domain::comments::register(&mut core);
        domain::assignment::register(&mut core);
        assistant::register(&mut core);
        domain::vision::register(&mut core);
        domain::annotations::register(&mut core);
        domain::sourcedetails::register(&mut core);
        domain::writing::register(&mut core);
        domain::compute::register(&mut core);
        domain::reference::register(&mut core);
        domain::integrity::register(&mut core);
        domain::people::register(&mut core);
        domain::group::register(&mut core);
        domain::merge::register(&mut core);
        domain::find::register(&mut core);
        domain::sourcemgr::register(&mut core);
        domain::stylechange::register(&mut core);
        domain::roles::register(&mut core);
        domain::problems::register(&mut core);
        domain::feedback::register(&mut core);
        // This computer's person, made on first use; every change the window asks for is theirs.
        let me = handoff::ensure_person(&mut core).map_err(|e| {
            storage::StorageError::Io(std::io::Error::other(format!(
                "could not make this computer's person: {}",
                e.summary
            )))
        })?;
        // Made before any window listens: nothing to deliver.
        let _ = core.dispatch(&mut []);
        // Tidy anything a crash left half-made (never touches registered projects).
        match project::reconcile(core.app_db().conn(), &dirs.data) {
            Ok(r) if r != project::Reconciled::default() => tracing::warn!(
                staging = r.staging_removed,
                trash = r.trash_removed,
                orphans = r.orphans_moved.len(),
                "tidied project folders left by an interrupted operation"
            ),
            Ok(_) => {}
            Err(e) => tracing::error!(error = %e.summary, "could not check project folders"),
        }
        let host = Self {
            core: Mutex::new(core),
            projection: Mutex::new(None),
            scheduler: Mutex::new(None),
            session: Session::new(Actor::person(me.id)),
            dirs: dirs.clone(),
            models: Arc::new(ModelRuntime::new(None, None, dirs.logs.clone())),
            capture_pairing: Mutex::new(None),
            capture_listening: std::sync::atomic::AtomicU32::new(0),
            capture_port_taken: std::sync::atomic::AtomicBool::new(false),
            checked_anchor: Mutex::new(None),
            capture_wrong_codes: std::sync::atomic::AtomicU32::new(0),
            backup_stop: Mutex::new(None),
            assist_backend: Mutex::new(None),
            asking: Mutex::new(std::collections::HashMap::new()),
            detecting: std::sync::atomic::AtomicBool::new(false),
            drafts: draft_writer(),
            review: std::sync::atomic::AtomicBool::new(false),
            review_package: Mutex::new(None),
            pending_handoff: Mutex::new(None),
            class: Default::default(),
        };
        host.reference_load();
        Ok(host)
    }

    /// Use this model runtime (the shell passes the located server and the built-in manifest).
    pub fn with_runtime(mut self, rt: ModelRuntime) -> Self {
        self.models = Arc::new(rt);
        self
    }

    /// Answer every assistant question with this backend instead of the assigned model (tests and
    /// offline demos).
    pub fn with_assistant_backend(self, b: Arc<dyn ChatBackend>) -> Self {
        if let Ok(mut slot) = self.assist_backend.lock() {
            *slot = Some(b);
        }
        self
    }

    pub fn runtime(&self) -> &ModelRuntime {
        &self.models
    }

    /// Register a model file chosen in the native dialog (trusted callers only): read its header
    /// here, in bounded safe code, then record it through the pipeline.
    pub fn register_model_path(&self, path: &Path) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let bad = |s: String| ErrorEnvelope::new(ErrorCode::ValidationPayload, &s, "model");
        let info = inference::gguf::read(path).map_err(|e| bad(format!("{e}. Nothing was registered.")))?;
        let meta = std::fs::metadata(path).map_err(|e| bad(format!("Could not read the file: {e}.")))?;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let payload = csm::RegisterModel {
            path: path.to_string_lossy().into_owned(),
            organization: info.organization.clone(),
            size_label: info.size_label.clone(),
            name: info
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(file_name),
            file_size: meta.len(),
            file_mtime_ms: models::mtime_ms(&meta),
            architecture: info.architecture,
            quantization: info.file_type,
            parameters: info.parameters,
            trained_context: info.trained_context,
            layers: info.layers,
            embedding: info.embedding,
            heads: info.heads,
            heads_kv: info.heads_kv,
            key_length: info.key_length,
            value_length: info.value_length,
            has_chat_template: info.has_chat_template,
        };
        let payload = serde_json::to_value(payload).map_err(|_| internal("Could not encode the model."))?;
        self.run(&CommandEnvelope::new(models::REGISTER, None, payload))
    }

    /// Folio's own models folder: GGUF files put here appear in the library.
    pub fn models_folder(&self) -> PathBuf {
        self.dirs.data.join("models")
    }

    /// Bring a model file you chose (or dropped) into the models folder, so the folder and the
    /// library always agree. The file is checked to be a model before anything is copied; a file
    /// already in the folder is used where it is; the copy is written beside its final name and
    /// renamed only when complete, so a cut-short copy never looks like a model. `progress` gets
    /// (bytes copied, total). Your original is left untouched.
    pub fn adopt_model_file(
        &self,
        path: &Path,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<PathBuf, ErrorEnvelope> {
        use std::io::{Read, Write};
        let bad = |s: String| ErrorEnvelope::new(ErrorCode::ValidationPayload, &s, "model");
        inference::gguf::read(path).map_err(|e| bad(format!("{e}. Nothing was copied.")))?;
        let dir = self.models_folder();
        std::fs::create_dir_all(&dir).map_err(|e| bad(format!("Could not make the models folder: {e}.")))?;
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if canon(path).parent() == Some(canon(&dir).as_path()) {
            return Ok(path.to_path_buf());
        }
        let total = std::fs::metadata(path)
            .map_err(|e| bad(format!("Could not read the file: {e}.")))?
            .len();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "model.gguf".into());
        let stem = Path::new(&name)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        // A copy that was cut short (a crash, a full disk) leaves a part file; day-old ones go.
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age > std::time::Duration::from_secs(24 * 3600));
                if old && e.file_name().to_string_lossy().ends_with(".part") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        // The same name already there: the same file (same bytes, not just the same size: two
        // fine-tunes of one model are the same size) is reused; another gets "(2)", "(3)"…
        let mut dest = dir.join(&name);
        let mut n = 2;
        while dest.exists() {
            if std::fs::metadata(&dest).is_ok_and(|m| m.len() == total) && same_bytes(path, &dest) {
                progress(total, total);
                return Ok(dest);
            }
            dest = dir.join(format!("{stem} ({n}).gguf"));
            n += 1;
        }
        // Its own part name, so two adds of one file at once never write the same part.
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        let part = dest.with_extension(format!("gguf.{}-{stamp}.part", std::process::id()));
        let copy = || -> std::io::Result<()> {
            let mut src = std::fs::File::open(path)?;
            let mut out = std::fs::File::create(&part)?;
            let mut buf = vec![0u8; 8 << 20];
            let mut done = 0u64;
            loop {
                let k = src.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                out.write_all(&buf[..k])?;
                done += k as u64;
                progress(done, total);
            }
            out.sync_all()?;
            drop(out);
            std::fs::rename(&part, &dest)
        };
        let mut copy = copy;
        copy().map_err(|e| {
            let _ = std::fs::remove_file(&part);
            bad(format!(
                "Could not copy the model into the models folder: {e}. Nothing was registered."
            ))
        })?;
        Ok(dest)
    }

    /// Register every GGUF file in the models folder that is new or changed. Files that are not
    /// models are skipped (their reasons are returned, not raised). Returns (registered, skipped).
    pub fn scan_models_folder(&self) -> (Vec<String>, Vec<(String, String)>) {
        let dir = self.models_folder();
        let _ = std::fs::create_dir_all(&dir);
        let known: std::collections::HashMap<String, (u64, i64)> = match self.core.lock() {
            Ok(core) => models::list(core.app_db().conn())
                .unwrap_or_default()
                .into_iter()
                .map(|m| (m.summary.path.clone(), (m.summary.file_size, m.file_mtime_ms)))
                .collect(),
            Err(_) => return (Vec::new(), Vec::new()),
        };
        let mut added = Vec::new();
        let mut skipped = Vec::new();
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return (added, skipped);
        };
        for e in entries.flatten() {
            let path = e.path();
            if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf")) || !path.is_file() {
                continue;
            }
            let key = path.to_string_lossy().into_owned();
            let unchanged = std::fs::metadata(&path).ok().is_some_and(|m| {
                known
                    .get(&key)
                    .is_some_and(|(size, mtime)| *size == m.len() && *mtime == models::mtime_ms(&m))
            });
            if unchanged {
                continue;
            }
            match self.register_model_path(&path) {
                Ok(_) => added.push(key),
                Err(e) => skipped.push((key, e.summary)),
            }
        }
        (added, skipped)
    }

    /// Set a model's label picture from a file the user chose in the native dialog (trusted
    /// path). Only PNG, JPEG or WebP up to 1 MB, checked by content; stored by its SHA-256.
    pub fn set_label_image(
        &self,
        model: &str,
        path: &Path,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let bad = |s: &str| ErrorEnvelope::new(ErrorCode::ValidationPayload, s, "model");
        let meta = std::fs::metadata(path).map_err(|_| bad("That picture could not be read."))?;
        if meta.len() > MAX_LABEL_IMAGE {
            return Err(bad("Choose a picture under 1 MB."));
        }
        let bytes = std::fs::read(path).map_err(|_| bad("That picture could not be read."))?;
        let media_type = image_type(&bytes).ok_or_else(|| bad("Choose a PNG, JPEG or WebP picture."))?;
        let sha = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes));
        let dir = self.dirs.data.join("model-labels");
        std::fs::create_dir_all(&dir).map_err(|_| internal("Could not store the picture."))?;
        let dest = dir.join(&sha);
        if !dest.exists() {
            let tmp = dir.join(format!("{sha}.part"));
            std::fs::write(&tmp, &bytes).map_err(|_| internal("Could not store the picture."))?;
            std::fs::rename(&tmp, &dest).map_err(|_| internal("Could not store the picture."))?;
        }
        let mut cmd = CommandEnvelope::new(
            models::SET_IMAGE,
            None,
            json!({ "sha256": sha, "media_type": media_type }),
        );
        cmd.target = Some(csm::Target {
            record_id: model.to_string(),
            expected_revision: None,
        });
        self.run(&cmd)
    }

    /// Start background work: first mark anything left queued or running as interrupted (never
    /// resumed silently), then start the scheduler. `notify` is called after every background
    /// change so the shell can call [`CoreHost::drain`] and deliver events.
    pub fn start_background(
        &self,
        notify: Arc<dyn Fn() + Send + Sync>,
        extractor: Extractor,
    ) -> Result<usize, String> {
        self.start_background_with(notify, extractor, None)
    }

    /// As [`CoreHost::start_background`], with a detector that reads stored originals for their
    /// source details (files imported before detection existed, and "Look again").
    pub fn start_background_with(
        &self,
        notify: Arc<dyn Fn() + Send + Sync>,
        extractor: Extractor,
        detector: Option<domain::sourcedetails::Detector>,
    ) -> Result<usize, String> {
        let app_db = self.dirs.data.join("app.sqlite");
        let mut conn = storage::connect(&app_db, APP_DB_VERSION).map_err(|e| e.to_string())?;
        let interrupted = tasks::recover(&mut conn).map_err(|e| e.to_string())?;
        let sched = Scheduler::start(SchedulerConfig {
            app_db,
            app_db_version: APP_DB_VERSION,
            data_root: self.dirs.data.clone(),
            limits: SchedulerConfig::default_limits(),
            notify,
        });
        for (kind, job) in assets::jobs(extractor) {
            sched.register(kind, job);
        }
        if let Some(d) = detector {
            for (kind, job) in domain::sourcedetails::jobs(d) {
                sched.register(kind, job);
            }
            self.detecting.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        for (kind, job) in models::jobs(crate::models::benchmarker(self.models.clone())) {
            sched.register(kind, job);
        }
        for (kind, job) in domain::originality::jobs() {
            sched.register(kind, job);
        }
        for (kind, job) in reference::fulltext_jobs(glass::child) {
            sched.register(kind, job);
        }
        *self.scheduler.lock().map_err(|_| "scheduler lock".to_string())? = Some(sched);
        Ok(interrupted)
    }

    /// Stop background work (on exit). Running tasks are left for start-up recovery. A `.folio`
    /// file open for review is closed and its unpacked copy removed.
    pub fn stop_background(&self) {
        if let Ok(mut s) = self.scheduler.lock() {
            s.take();
        }
        if let Ok(mut core) = self.core.lock() {
            self.end_package_review(&mut core);
        }
    }

    /// End a review of a `.folio` file opened without bringing it in: its copy goes.
    fn end_package_review(&self, core: &mut domain::Core) {
        let ended = self.review_package.lock().ok().and_then(|mut g| g.take());
        if let Some(p) = ended {
            // Close the search projection's connection first: Windows will not delete an open
            // database file.
            if let Ok(mut pr) = self.projection.lock() {
                *pr = None;
            }
            project::end_package_review(core, p.id);
            self.review.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn poke(&self) {
        if let Ok(s) = self.scheduler.lock() {
            if let Some(s) = s.as_ref() {
                s.poke();
            }
        }
    }

    /// Execute an untrusted command from the window. Returns the result and the events to emit.
    pub fn execute(&self, raw: Value) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let cmd: CommandEnvelope = serde_json::from_value(raw).map_err(|_| {
            ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "The request was not a valid command. Nothing was changed.",
                "invalid",
            )
        })?;
        if HOST_ONLY.contains(&cmd.command_type.as_str()) {
            return Err(ErrorEnvelope::new(
                ErrorCode::AuthDenied,
                "This action can only be started from Folio itself. Nothing was changed.",
                &cmd.correlation_id,
            ));
        }
        // The instructor's feedback writes only to their own app database (ADR-0070).
        if self.in_review()
            && !REVIEW_ALLOWED.contains(&cmd.command_type.as_str())
            && !domain::feedback::REVIEW_COMMANDS.contains(&cmd.command_type.as_str())
            && cmd.command_type != feedback::OPEN
        {
            return Err(review_refusal());
        }
        if cmd.command_type == DRAFT_JOURNAL || cmd.command_type == DRAFT_CLEAR {
            return self.draft_command(&cmd).map(|v| (v, Vec::new()));
        }
        if let Some(r) = self.feedback_command(&cmd) {
            return r;
        }
        if let Some(r) = self.vision_command(&cmd) {
            return r;
        }
        if let Some(r) = self.originality_command(&cmd) {
            return r;
        }
        if let Some(r) = self.compute_command(&cmd) {
            return r;
        }
        if let Some(r) = self.reference_command(&cmd) {
            return r;
        }
        let (out, mut events) = self.run(&cmd)?;
        // A problem whose suggested step this was resolves by itself (ADR-0073).
        let fix = match cmd.command_type.as_str() {
            domain::people::RENAME => Some(csm::ProblemFix::NameWritten),
            domain::group::CONFIRM_KEY | domain::roles::CONFIRM_SIGNED => Some(csm::ProblemFix::KeyConfirmed),
            _ => None,
        };
        if let Some(fix) = fix {
            events.extend(self.problems_fixed(fix, cmd.project_id.map(|p| p.to_string()), None));
        }
        Ok((out, events))
    }

    /// Import files chosen in the native dialog or dropped on the window (trusted callers only).
    pub fn import_paths(&self, paths: Vec<PathBuf>) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(review_refusal());
        }
        let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.run(&CommandEnvelope::new(
            assets::IMPORT,
            None,
            json!({ "paths": list }),
        ))
    }

    fn run(&self, cmd: &CommandEnvelope) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let mut core = self.core.lock().map_err(|_| stopped())?;
        // Opening or closing anything ends a review of a `.folio` file (its copy is removed).
        if matches!(
            cmd.command_type.as_str(),
            project::OPEN | REVIEW_PROJECT | CLOSE_PROJECT
        ) {
            self.end_package_review(&mut core);
        }
        let result = match cmd.command_type.as_str() {
            project::OPEN
                if cmd
                    .target
                    .as_ref()
                    .and_then(|t| t.record_id.parse().ok())
                    .is_some_and(|id| self.passed_on(&core, id)) =>
            {
                // Passed on to a group member (ADR-0059): this copy opens read-only until it
                // comes back, so two people never change two copies by accident.
                let mut r = project::open_for_review(&mut core, &self.session, cmd)?.result;
                self.review.store(true, std::sync::atomic::Ordering::SeqCst);
                if let Some(id) = core.open_project_id() {
                    let made = self.projections(id);
                    if let (Some(made), Ok(mut p)) = (made, self.projection.lock()) {
                        *p = Some(made);
                    }
                }
                r["review"] = json!(true);
                r["passed_on"] = json!(true);
                r
            }
            project::OPEN => {
                let r = project::open(&mut core, &self.session, cmd)?.result;
                self.review.store(false, std::sync::atomic::Ordering::SeqCst);
                // This computer's person is a member of every project they open (ADR-0059).
                if let Err(e) = self.join_open_project(&mut core) {
                    tracing::warn!(error = %e.summary, "could not record this person as a member");
                }
                self.attach_project(&core);
                r
            }
            REVIEW_PROJECT => {
                let mut r = project::open_for_review(&mut core, &self.session, cmd)?.result;
                self.review.store(true, std::sync::atomic::Ordering::SeqCst);
                // Search only: no interrupted reading is resumed, nothing is tidied.
                if let Some(id) = core.open_project_id() {
                    let made = self.projections(id);
                    if let (Some(made), Ok(mut p)) = (made, self.projection.lock()) {
                        *p = Some(made);
                    }
                }
                r["review"] = json!(true);
                r
            }
            CLOSE_PROJECT => {
                self.review.store(false, std::sync::atomic::Ordering::SeqCst);
                project::close(&mut core);
                if let Ok(mut p) = self.projection.lock() {
                    *p = None;
                }
                json!({ "open_project": null })
            }
            RUNTIME_LOAD => {
                let p: csm::LoadModel = serde_json::from_value(cmd.payload.clone()).map_err(|_| {
                    ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "Say which model and context to load.",
                        &cmd.correlation_id,
                    )
                })?;
                let m = models::get(core.app_db().conn(), p.model_id)
                    .map_err(|_| internal("Could not read the model list."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(
                            ErrorCode::NotFoundRecord,
                            "That model is not registered.",
                            &cmd.correlation_id,
                        )
                    })?;
                // A vision model starts with its projector, so Glass Screen can read pictures.
                let projector = self.projector_for(core.app_db().conn(), p.model_id);
                let status = self.models.load_with_projector(
                    &m,
                    p.context,
                    runtime::hardware::memory_available(),
                    runtime::hardware::inference_threads(),
                    projector,
                )?;
                encode(status)?
            }
            SCAN_MODELS => {
                drop(core);
                let (added, skipped) = self.scan_models_folder();
                let mut core = self.core.lock().map_err(|_| stopped())?;
                let events = self.drain_locked(&mut core);
                let skipped: Vec<Value> = skipped
                    .into_iter()
                    .map(|(p, why)| json!({ "path": p, "reason": why }))
                    .collect();
                return Ok((json!({ "added": added, "skipped": skipped }), events));
            }
            RUNTIME_UNLOAD => {
                self.models.unload();
                encode(self.models.status())?
            }
            models::REMOVE
                if self
                    .models
                    .loaded_model()
                    .is_some_and(|id| cmd.target.as_ref().is_some_and(|t| t.record_id == id.to_string())) =>
            {
                return Err(ErrorEnvelope::new(
                    ErrorCode::ValidationPayload,
                    "This model is loaded. Unload it before removing it. Nothing was changed.",
                    &cmd.correlation_id,
                ));
            }
            ASSIST_START => {
                let p: csm::StartAssist = serde_json::from_value(cmd.payload.clone()).map_err(|_| {
                    ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "Say which mode to start in.",
                        &cmd.correlation_id,
                    )
                })?;
                let project = core.open_project_id().ok_or_else(no_project)?;
                let (backend, used) = self.assistant_backend(&core, p.mode)?;
                drop(backend);
                let start = CommandEnvelope::new(
                    assistant::SESSION_START,
                    Some(project),
                    json!({ "mode": p.mode, "model": used }),
                );
                core.execute(&self.session, &start)?.result
            }
            ASSIST_ASK => {
                drop(core);
                return self.ask(cmd);
            }
            ASSIST_STOP => {
                drop(core);
                return self.stop_answer(cmd);
            }
            ASSIST_REVIEW_COMMENTS => {
                drop(core);
                return self.review_comments(cmd);
            }
            ASSIST_CONNECTIONS => {
                drop(core);
                return self.propose_connections(cmd);
            }
            ASSIST_CONCEPT_LINKS => {
                drop(core);
                return self.propose_concept_links(cmd);
            }
            REBUILD_SEARCH => {
                let id = core.open_project_id().ok_or_else(no_project)?;
                let mut conn = self.project_conn(id)?;
                let n = search::rebuild(&mut conn)
                    .map_err(|_| internal("Could not rebuild the search index."))?;
                let rows = domain::find::rebuild(&mut conn)
                    .map_err(|_| internal("Could not rebuild the search index."))?;
                json!({ "segments": n, "records": rows })
            }
            _ => {
                let r = core.execute(&self.session, cmd)?.result;
                if cmd.command_type == assets::EXTRACT
                    || cmd.command_type == domain::sourcedetails::LOOK_AGAIN
                {
                    self.resume_extraction(&core);
                }
                r
            }
        };
        let events = self.drain_locked(&mut core);
        drop(core);
        self.poke();
        Ok((result, events))
    }

    /// The model for `mode`, from the student's role assignment: the reasoning role for reasoning
    /// (else the writing role), the writing role for everything else; unassigned means the model
    /// loaded in Folio's own runtime. Other runtimes are reached on this computer only.
    fn assistant_backend(
        &self,
        core: &Core,
        mode: csm::AssistMode,
    ) -> Result<(Arc<dyn ChatBackend>, csm::ModelUsed), ErrorEnvelope> {
        const MAX_TOKENS: u32 = 900;
        const TEMPERATURE: f32 = 0.2;
        if let Some(b) = self.assist_backend.lock().ok().and_then(|b| b.clone()) {
            let used = assistant::model_used(
                csm::BackendKind::BuiltIn,
                &b.model(),
                TEMPERATURE,
                MAX_TOKENS,
                None,
                None,
            );
            return Ok((b, used));
        }
        let roles = settings::model_roles(core.app_db().conn())?.roles;
        let role = match mode {
            csm::AssistMode::Reasoning => roles.reasoning.or(roles.writing),
            _ => roles.writing,
        };
        self.chat_backend_for(core, role)
    }

    /// The chat model a role names: a runtime on this computer, or (unassigned or built-in) the
    /// model loaded in Folio's own runtime.
    fn chat_backend_for(
        &self,
        core: &Core,
        role: Option<csm::RoleModel>,
    ) -> Result<(Arc<dyn ChatBackend>, csm::ModelUsed), ErrorEnvelope> {
        const MAX_TOKENS: u32 = 900;
        const TEMPERATURE: f32 = 0.2;
        let refuse = |s: &str| ErrorEnvelope::new(ErrorCode::ValidationPayload, s, "assistant");
        match role {
            Some(r) if r.backend != csm::BackendKind::BuiltIn => {
                let kind = if r.backend == csm::BackendKind::Ollama {
                    backends::Kind::Ollama
                } else {
                    backends::Kind::LmStudio
                };
                let port = match r.port.or_else(|| backends::default_port(kind)) {
                    Some(p) => backends::loopback_port(&format!("127.0.0.1:{p}")).map_err(|e| refuse(&e))?,
                    None => return Err(refuse("Say which port the runtime listens on.")),
                };
                let b: Arc<dyn ChatBackend> = if kind == backends::Kind::Ollama {
                    Arc::new(backends::Ollama {
                        port,
                        model: r.model.clone(),
                    })
                } else {
                    Arc::new(backends::OpenAiCompatible {
                        port,
                        model: r.model.clone(),
                    })
                };
                Ok((
                    b,
                    assistant::model_used(r.backend, &r.model, TEMPERATURE, MAX_TOKENS, None, None),
                ))
            }
            _ => {
                let id = self.models.loaded_model().ok_or_else(|| {
                    refuse(
                        "No model is loaded. Load one in Models, or assign Ollama or LM Studio to this role.",
                    )
                })?;
                let server = self
                    .models
                    .server()
                    .ok_or_else(|| refuse("No model is loaded."))?;
                let name = models::get(core.app_db().conn(), id)
                    .map_err(|_| internal("Could not read the model list."))?
                    .map(|m| m.summary.name)
                    .unwrap_or_else(|| id.to_string());
                let ep = server
                    .wait_ready(std::time::Duration::from_secs(5))
                    .map_err(|_| refuse("The model is still loading. Try again when it says Ready."))?;
                let context = self.models.status().context;
                let b: Arc<dyn ChatBackend> = Arc::new(backends::BuiltIn {
                    endpoint: ep,
                    model: name.clone(),
                });
                Ok((
                    b,
                    assistant::model_used(
                        csm::BackendKind::BuiltIn,
                        &name,
                        TEMPERATURE,
                        MAX_TOKENS,
                        context,
                        None,
                    ),
                ))
            }
        }
    }

    /// Run a proposal as the assistant inside an open session (trusted callers only). Only
    /// proposing commands are allowed; the policy refuses anything else for this actor anyway.
    pub fn run_as_assistant(
        &self,
        session_id: Id<kinds::AiSession>,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if !ASSISTANT_MAY.contains(&cmd.command_type.as_str()) {
            return Err(ErrorEnvelope::new(
                ErrorCode::AuthDenied,
                "The assistant may only propose. Nothing was changed.",
                &cmd.correlation_id,
            ));
        }
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let open = assistant::session(db.conn(), session_id)
            .map_err(|_| internal("Could not read the session."))?
            .is_some_and(|s| s.deleted_at.is_none() && s.ended_at.is_none());
        if !open {
            return Err(ErrorEnvelope::new(
                ErrorCode::NotFoundRecord,
                "That session is not open.",
                &cmd.correlation_id,
            ));
        }
        let result = core
            .execute(&Session::new(Actor::Assistant { session_id }), cmd)?
            .result;
        let events = self.drain_locked(&mut core);
        Ok((result, events))
    }

    /// Deliver pending events (from commands or background work) to the search projection and
    /// return them for the window.
    pub fn drain(&self) -> Vec<EventDelivery> {
        match self.core.lock() {
            Ok(mut core) => self.drain_locked(&mut core),
            Err(_) => Vec::new(),
        }
    }

    fn drain_locked(&self, core: &mut Core) -> Vec<EventDelivery> {
        let mut sink = Collect(Vec::new());
        let mut projection = self.projection.lock().ok();
        let result = match projection.as_mut().and_then(|p| p.as_mut()) {
            Some(p) => core.dispatch(&mut [p, &mut sink]),
            None => core.dispatch(&mut [&mut sink]),
        };
        // A failed drain only delays events: they stay in the outbox and go out next time.
        if let Err(e) = result {
            tracing::warn!(error = %e, "outbox dispatch failed; events will be retried");
        }
        sink.0
    }

    /// What the file at `path` is (ADR-0026). The path comes from the system's open dialog, never
    /// from the window. The file is only read: never imported, opened, unpacked or run.
    pub fn identify_file(&self, path: &Path) -> Result<csm::FileIdentity, ErrorEnvelope> {
        domain::fileintel::identify_path(path)
            .map_err(|_| internal("That file could not be read. Nothing was changed."))
    }

    /// A source's extracted content as structured JSON, written at a path the user chose in the
    /// system's save dialog (never one the window supplies). For a PDF every passage carries its
    /// page, lines and exact character positions. Written beside its final name, then renamed.
    pub fn export_source_json(&self, asset: &str, path: &Path) -> Result<u64, ErrorEnvelope> {
        let text = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let id: Id<kinds::SourceAsset> = asset
                .parse()
                .map_err(|_| ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "export"))?;
            let t = assets::text(db.conn(), id)
                .map_err(|_| internal("Could not read the source."))?
                .ok_or_else(|| {
                    ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That source does not exist.", "export")
                })?;
            serde_json::to_string_pretty(&source_json(&t))
                .map_err(|_| internal("Could not encode the source."))?
        };
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("json.{}.part", std::process::id()));
        std::fs::write(&part, text.as_bytes()).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        Ok(text.len() as u64)
    }

    /// A paper written out in `format`, read from the editor's `documents` table: its body,
    /// settings, the sources it may cite and the bytes of its images. "No document yet" when the
    /// table or the document does not exist.
    pub fn export_document(
        &self,
        document_id: &str,
        format: export::Format,
    ) -> Result<(String, Vec<u8>), ErrorEnvelope> {
        self.export_document_with(document_id, format, None)
    }

    /// As [`Self::export_document`], with the paper's comments when `comments` says how to
    /// colour them (`"author"` or `"kind"`; ADR-0066): Word comments in a DOCX, balloons in the
    /// margin of a PDF, margin notes in HTML. `None`: the clean export.
    pub fn export_document_with(
        &self,
        document_id: &str,
        format: export::Format,
        comments: Option<&str>,
    ) -> Result<(String, Vec<u8>), ErrorEnvelope> {
        let mut p = self.paper_for_export(document_id)?;
        let notes = match comments {
            Some(by) => {
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                let doc: Id<kinds::Document> = document_id.parse().map_err(|_| {
                    ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which paper?", "export")
                })?;
                let list = domain::comments::for_export(db.conn(), doc)
                    .map_err(|_| internal("Could not read the comments."))?;
                let marks: Vec<(u32, String, u32, u32)> = list
                    .iter()
                    .map(|c| (c.number, c.segment_id.clone(), c.start, c.end))
                    .collect();
                p.body = domain::comments::mark_body(&p.body, &marks);
                comment_notes(&list, by == "kind")
            }
            None => Vec::new(),
        };
        let bytes = export::render_with_comments(&p.body, &p.settings, &p.sources, &p.files, format, &notes)
            .map_err(|e| {
                ErrorEnvelope::new(
                    ErrorCode::ValidationPayload,
                    format!("{e} Nothing was exported."),
                    "export",
                )
            })?;
        Ok((p.name, bytes))
    }

    /// The instructor report (one PDF): the paper as exported, the citation check, the AI use
    /// statement and the process summary, the record's fingerprint (its last hash) on every page.
    pub fn export_instructor_report(&self, document_id: &str) -> Result<(String, Vec<u8>), ErrorEnvelope> {
        self.export_instructor_report_in(document_id, csm::ReportLang::En)
    }

    /// The instructor report with Folio's headings and phrases in a language (ADR-0063); the
    /// paper, the student's words and the sources are never translated.
    pub fn export_instructor_report_in(
        &self,
        document_id: &str,
        lang: csm::ReportLang,
    ) -> Result<(String, Vec<u8>), ErrorEnvelope> {
        let p = self.paper_for_export(document_id)?;
        let (facts, sections) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let conn = db.conn();
            let project = core
                .open_project_id()
                .and_then(|id| {
                    project::list(core.app_db().conn(), core.data_root())
                        .ok()?
                        .into_iter()
                        .find(|x| x.id == id)
                        .map(|x| x.name)
                })
                .unwrap_or_else(|| "this project".into());
            let now = csm::now_ms();
            let style = p.settings.citation_style();
            let check = domain::citecheck::check(conn, style)
                .map_err(|_| internal("Could not check the citations."))?;
            let refs = domain::citecheck::references(conn, style, true)
                .map_err(|_| internal("Could not build the reference list."))?;
            let fail = |_| internal("Could not write the report.");
            let ai = domain::provreport::localize(
                domain::provreport::ai_statement_parts(conn, &project, now).map_err(fail)?,
                lang,
            );
            let made = domain::provreport::localize(
                domain::provreport::project_report_parts(conn, &project, now).map_err(fail)?,
                lang,
            );
            let blocks =
                |b: &[domain::provreport::Block]| -> Result<Vec<export::ReportBlock>, ErrorEnvelope> {
                    serde_json::from_value(domain::provreport::blocks_json(b))
                        .map_err(|_| internal("Could not write the report."))
                };
            let sections = vec![
                export::citation_report_blocks_in(&p.name, &check, &refs, lang),
                blocks(&ai.blocks)?,
                blocks(&made.blocks)?,
            ];
            (
                export::ReportFacts {
                    project,
                    paper: p.name.clone(),
                    made: domain::provreport::when(now),
                    fingerprint: ai.fingerprint,
                    record_intact: ai.record_intact,
                    record_notes: checkpoints::record_notes(
                        conn,
                        self.anchor_for(core.open_project_id()).as_deref(),
                    ),
                },
                sections,
            )
        };
        let bytes = export::instructor_pdf_in(
            &p.body,
            &p.settings,
            &p.sources,
            &p.files,
            &facts,
            &sections,
            lang,
        )
        .map_err(|e| {
            ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                format!("{e} Nothing was exported."),
                "export",
            )
        })?;
        Ok((p.name, bytes))
    }

    /// Write the instructor report at a path the user chose. Written beside, then renamed.
    pub fn export_instructor_report_to(&self, document_id: &str, path: &Path) -> Result<u64, ErrorEnvelope> {
        self.export_instructor_report_to_in(document_id, path, csm::ReportLang::En)
    }

    /// As `export_instructor_report_to`, in a language.
    pub fn export_instructor_report_to_in(
        &self,
        document_id: &str,
        path: &Path,
        lang: csm::ReportLang,
    ) -> Result<u64, ErrorEnvelope> {
        let (_, bytes) = self.export_instructor_report_in(document_id, lang)?;
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("pdf.{}.part", std::process::id()));
        std::fs::write(&part, &bytes).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        self.record_export(document_id, "instructor", path, &bytes);
        Ok(bytes.len() as u64)
    }

    /// Everything a paper export needs: its body (evidence places filled in, figures expanded),
    /// settings, the sources it may cite, and its pictures decoded in the extractor child.
    fn paper_for_export(&self, document_id: &str) -> Result<PaperForExport, ErrorEnvelope> {
        let (name, settings, body, sources, stored, figures) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let conn = db.conn();
            let (name, settings, body) = domain::citecheck::document_body(conn, document_id)
                .map_err(|_| internal("Could not read the document."))?
                .ok_or_else(|| {
                    ErrorEnvelope::new(
                        ErrorCode::NotFoundRecord,
                        "No document yet. Write your paper in the editor first; nothing was exported.",
                        "export",
                    )
                })?;
            // Citations print the page and source their evidence carries, as the check reads them.
            let body = domain::citecheck::with_evidence_places(conn, &body)
                .map_err(|_| internal("Could not read the evidence."))?;
            // Figures are numbered by their place and credited in the paper's style now.
            let paper_settings = export::Settings::from_json(&settings);
            let body = domain::paperfigures::expand_numbered(
                conn,
                &body,
                paper_settings.citation_style(),
                paper_settings.layout.as_ref().and_then(|l| l.captions.as_ref()),
            )
            .map_err(|why| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "export"))?;
            // Computed outputs print as what they show: a picture, a table or text (ADR-0049).
            let (body, computed) = domain::compute::expand_outputs(conn, &body)
                .map_err(|_| internal("Could not read the computed outputs."))?;
            let sources: Vec<cite::Source> = research::sources(conn)
                .map_err(|_| internal("Could not read the sources."))?
                .into_iter()
                .map(|s| cite::Source {
                    key: s.id.to_string(),
                    kind: s.kind,
                    fields: s.fields,
                })
                .collect();
            let mut stored = Vec::new();
            // Computed outputs' pictures are decoded in the child like any other picture.
            stored.extend(computed);
            let mut ids = Vec::new();
            let mut figures = Vec::new();
            image_ids(&body, &mut ids, &mut figures);
            ids.sort();
            ids.dedup();
            figures.sort();
            figures.dedup();
            if let (Some(root), Some(pid)) = (core.data_root(), core.open_project_id()) {
                let blobs = storage::BlobStore::open(&project::project_dir(root, pid).join("blobs")).ok();
                for id in ids {
                    let Ok(aid) = id.parse::<Id<kinds::SourceAsset>>() else {
                        continue;
                    };
                    let Ok(Some(a)) = assets::get(conn, aid) else {
                        continue;
                    };
                    if let Some(bytes) = blobs.as_ref().and_then(|b| b.read(&a.sha256).ok()) {
                        stored.push((id, a.media_type, bytes));
                    }
                }
            }
            (name, settings, body, sources, stored, figures)
        };
        // Pictures are decoded only in the limited extractor child, one picture per child, so a
        // hostile file can stop only its own picture: that one is printed as a labelled
        // placeholder and the rest of the paper is written (ADR-0034, ADR-0037).
        let mut files = export::Assets::new();
        for (id, media, bytes) in stored {
            let decoded = glass::child()
                .and_then(|c| c.picture(&media, &bytes, None, None, None, extractor::MAX_EXPORT_PX));
            files.insert(id, export_asset(decoded));
        }
        // A figure is a region of a picture or page: cut out in the child, as Glass Screen
        // shows it.
        for id in figures {
            let decoded = self.figure_export_picture(&id).map_err(|e| e.summary);
            files.insert(id, export_asset(decoded));
        }
        Ok(PaperForExport {
            name,
            settings: export::Settings::from_json(&settings),
            body,
            sources,
            files,
        })
    }

    /// Where each page begins when the PDF export lays out `body` (the editor's paper as it is
    /// now, saved or not) with the paper's saved settings and sources (ADR-0055). Pictures are
    /// given their real sizes but never decoded (blank samples, so nothing untrusted is read
    /// here); nothing is written or recorded.
    pub fn document_pages(
        &self,
        document_id: &str,
        body: Option<Value>,
    ) -> Result<csm::PageLayout, ErrorEnvelope> {
        let started = std::time::Instant::now();
        let (settings, body, sources, sizes) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let conn = db.conn();
            let (_, settings, saved) = domain::citecheck::document_body(conn, document_id)
                .map_err(|_| internal("Could not read the document."))?
                .ok_or_else(|| ErrorEnvelope::new(ErrorCode::NotFoundRecord, "No document yet.", "pages"))?;
            let body = body.filter(|b| b["type"] == "doc").unwrap_or(saved);
            let body = domain::citecheck::with_evidence_places(conn, &body)
                .map_err(|_| internal("Could not read the evidence."))?;
            let paper_settings = export::Settings::from_json(&settings);
            let body = domain::paperfigures::expand_numbered(
                conn,
                &body,
                paper_settings.citation_style(),
                paper_settings.layout.as_ref().and_then(|l| l.captions.as_ref()),
            )
            .map_err(|why| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "pages"))?;
            let (body, computed) = domain::compute::expand_outputs(conn, &body)
                .map_err(|_| internal("Could not read the computed outputs."))?;
            let sources: Vec<cite::Source> = research::sources(conn)
                .map_err(|_| internal("Could not read the sources."))?
                .into_iter()
                .map(|s| cite::Source {
                    key: s.id.to_string(),
                    kind: s.kind,
                    fields: s.fields,
                })
                .collect();
            let mut ids = Vec::new();
            let mut figures = Vec::new();
            image_ids(&body, &mut ids, &mut figures);
            let mut sizes: Vec<(String, u32, u32)> = Vec::new();
            for id in ids {
                let size = id
                    .parse::<Id<kinds::SourceAsset>>()
                    .ok()
                    .and_then(|a| domain::vision::visual(conn, a).ok().flatten())
                    .and_then(|v| v.image)
                    .map(|i| (i.width, i.height));
                if let Some((w, h)) = size {
                    sizes.push((id, w, h));
                }
            }
            // A figure is a region of a picture or a page: the region's share of a page-sized
            // picture (its source's size is not needed to place it closely enough).
            for id in figures {
                let area = id
                    .parse::<Id<kinds::Evidence>>()
                    .ok()
                    .and_then(|e| domain::vision::figure(conn, e).ok().flatten())
                    .map(|f| (f.area.w, f.area.h));
                if let Some((w, h)) = area {
                    sizes.push((id, (1700.0 * w).max(1.0) as u32, (2200.0 * h).max(1.0) as u32));
                }
            }
            // Computed pictures: their PNG header says their size.
            for (id, _, bytes) in computed {
                if bytes.len() >= 24 && bytes.starts_with(b"\x89PNG") {
                    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
                    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
                    sizes.push((id, w, h));
                }
            }
            (settings, body, sources, sizes)
        };
        let mut files = export::Assets::new();
        for (id, w, h) in sizes {
            // As large as the export would draw it (2,000 px a side at most), never decoded.
            let k = (f64::from(extractor::MAX_EXPORT_PX) / f64::from(w.max(h).max(1))).min(1.0);
            let (w, h) = (
                ((f64::from(w) * k) as u32).max(1),
                ((f64::from(h) * k) as u32).max(1),
            );
            if let Some(p) = export::Picture::new(w, h, vec![0u8; (w * h * 4) as usize]) {
                files.insert(id, export::Asset::Picture(p));
            }
        }
        let starts = export::page_starts(&body, &export::Settings::from_json(&settings), &sources, &files)
            .map_err(|e| ErrorEnvelope::new(ErrorCode::ValidationPayload, e.to_string(), "pages"))?;
        Ok(csm::PageLayout {
            pages: starts
                .into_iter()
                .map(|s| csm::PageStartView {
                    number: s.number,
                    segment_id: s.segment,
                    at: s.at,
                    after: s.after,
                    columns: s.columns,
                })
                .collect(),
            elapsed_ms: started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32,
        })
    }

    /// Write an export at a path the user chose in the save dialog. Written beside, then renamed.
    pub fn export_document_to(
        &self,
        document_id: &str,
        format: export::Format,
        path: &Path,
    ) -> Result<u64, ErrorEnvelope> {
        self.export_document_to_with(document_id, format, path, None)
    }

    /// As [`Self::export_document_to`], with the paper's comments (see
    /// [`Self::export_document_with`]).
    pub fn export_document_to_with(
        &self,
        document_id: &str,
        format: export::Format,
        path: &Path,
        comments: Option<&str>,
    ) -> Result<u64, ErrorEnvelope> {
        let (_, bytes) = self.export_document_with(document_id, format, comments)?;
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("{}.{}.part", format.extension(), std::process::id()));
        std::fs::write(&part, &bytes).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        self.record_export(document_id, format.extension(), path, &bytes);
        Ok(bytes.len() as u64)
    }

    /// True while the open project is open for review (read-only).
    pub fn in_review(&self) -> bool {
        self.review.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Write the editor's unsaved state to the open project's draft journal, or clear it once
    /// saved. Never a record; refused for any project but the open one.
    fn draft_command(&self, cmd: &CommandEnvelope) -> Result<Value, ErrorEnvelope> {
        let refuse = |why: &str| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, &cmd.correlation_id);
        let dir = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let id = core.open_project_id().ok_or_else(no_project)?;
            if cmd.project_id.is_some_and(|p| p != id) {
                return Err(refuse("That paper is not in the open project."));
            }
            project::project_dir(&self.dirs.data, id)
        };
        let mut w = self.drafts.lock().map_err(|_| stopped())?;
        if cmd.command_type == DRAFT_CLEAR {
            let doc: Id<kinds::Document> = cmd.payload["document_id"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| refuse("Say which paper."))?;
            let through = cmd.payload["through_seq"].as_u64().unwrap_or(0);
            return Ok(json!({ "cleared": w.clear(&dir, doc, through) }));
        }
        if cmd.payload.to_string().len() > domain::drafts::MAX_WRITE_BYTES {
            return Err(refuse("This draft is too large to keep."));
        }
        let write: csm::DraftJournalWrite = serde_json::from_value(cmd.payload.clone())
            .map_err(|_| refuse("The draft was not understood."))?;
        domain::drafts::check(&write).map_err(|why| refuse(&why))?;
        w.append(&dir, &write, csm::now_ms()).map_err(|e| {
            tracing::warn!(error = %e, "could not write the draft journal");
            internal("Folio could not keep a safety copy of your typing.")
        })?;
        Ok(json!({ "seq": write.seq }))
    }

    /// Record an export Folio wrote (`document.exported`): format, the paper's version, the
    /// file's name (never its folder), size and SHA-256. A failure to record is logged; the file
    /// is written either way. The events go out with the next drain.
    fn record_export(&self, document_id: &str, format: &str, path: &Path, bytes: &[u8]) {
        use sha2::Digest;
        // A reviewer's export is theirs, not the student's: nothing is written to the project.
        if self.in_review() {
            return;
        }
        let sha = sha2::Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Ok(mut core) = self.core.lock() else {
            return;
        };
        let cmd = CommandEnvelope::new(
            domain::documents::EXPORT_WRITTEN,
            core.open_project_id(),
            json!({ "document_id": document_id, "format": format, "file_name": file_name, "bytes": bytes.len(), "sha256": sha }),
        );
        if let Err(e) = core.execute(&self.session, &cmd) {
            tracing::warn!(error = %e.summary, "could not record an export");
        }
    }

    /// The open project's projections: the passage index and the index of everything else
    /// (built now if an older Folio never built it, ADR-0064).
    fn projections(&self, id: Id<kinds::Project>) -> Option<Projections> {
        let search = self.project_conn(id).ok()?;
        let mut find = self.project_conn(id).ok()?;
        if let Err(e) = domain::find::ensure_built(&mut find) {
            tracing::error!(error = %e, "the project search index could not be built");
        }
        Some(Projections {
            search: SearchProjection::new(search, id),
            find: domain::find::FindProjection::new(find, id),
        })
    }

    fn project_conn(&self, id: Id<kinds::Project>) -> Result<rusqlite::Connection, ErrorEnvelope> {
        project::connect(&self.dirs.data, id).map_err(|_| internal("Could not open the project's database."))
    }

    /// After a project opens: follow its events for search, resume interrupted extraction and
    /// tidy temporary files abandoned by a crash.
    fn attach_project(&self, core: &Core) {
        let Some(id) = core.open_project_id() else {
            if let Ok(mut p) = self.projection.lock() {
                *p = None;
            }
            return;
        };
        match self.projections(id) {
            Some(made) => {
                if let Ok(mut p) = self.projection.lock() {
                    *p = Some(made);
                }
            }
            None => tracing::error!("search will not follow this project"),
        }
        self.resume_extraction(core);
        if let Ok(blobs) = storage::BlobStore::open(&project::project_dir(&self.dirs.data, id).join("blobs"))
        {
            blobs.clean_tmp(std::time::Duration::from_secs(600));
        }
    }

    fn resume_extraction(&self, core: &Core) {
        if let (Some(id), Some(pdb)) = (core.open_project_id(), core.project_db()) {
            if let Err(e) = assets::resume(pdb.conn(), core.app_db().conn(), id) {
                tracing::warn!(error = %e, "could not queue interrupted extraction");
            }
            // Files not yet read by the current detection are looked at in the background.
            if self.detecting.load(std::sync::atomic::Ordering::SeqCst) {
                if let Err(e) = domain::sourcedetails::resume(pdb.conn(), core.app_db().conn(), id) {
                    tracing::warn!(error = %e, "could not queue source detail detection");
                }
            }
        }
    }

    /// Check the paper's passages as they are in the editor (`writing_check`). The core lock is
    /// held only to read the paper's settings; the checking itself runs without it.
    pub fn writing_check(&self, req: csm::WritingCheckRequest) -> Result<csm::WritingReport, ErrorEnvelope> {
        if req.segments.len() > 20_000
            || req.segments.iter().map(|s| s.text.len()).sum::<usize>() > 4 * 1024 * 1024
        {
            return Err(ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "The paper is too large to check.",
                "writing",
            ));
        }
        let id: Id<kinds::Document> = req
            .document_id
            .parse()
            .map_err(|_| ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which document?", "writing"))?;
        let opts = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let style = domain::documents::get(db.conn(), id)
                .map_err(|_| internal("Could not read the document."))?
                .ok_or_else(|| {
                    ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That paper does not exist.", "writing")
                })?
                .settings
                .style;
            domain::writing::options(db.conn(), id, style)
                .map_err(|_| internal("Could not read the checker settings."))?
        };
        let mut report = prose::Checker::shared().check(&req.segments, &opts, req.deep);
        if let Some(db) = self.core.lock().map_err(|_| stopped())?.project_db() {
            domain::reference::accept_pack_words(db.conn(), &req.document_id, &mut report);
        }
        Ok(report)
    }

    /// Read-only queries the window may make. Unknown names are refused.
    pub fn query(&self, name: &str, args: &Value) -> Result<Value, ErrorEnvelope> {
        if let Some(r) = self.package_query(name, args) {
            return r;
        }
        if let Some(r) = self.groupwork_query(name, args) {
            return r;
        }
        if let Some(r) = self.feedback_query(name, args) {
            return r;
        }
        if let Some(r) = self.people_query(name, args) {
            return r;
        }
        if let Some(r) = self.vision_query(name, args) {
            return r;
        }
        if let Some(r) = self.originality_query(name, args) {
            return r;
        }
        if let Some(r) = self.compute_query(name, args) {
            return r;
        }
        if let Some(r) = self.reference_query(name, args) {
            return r;
        }
        if let Some(r) = self.sources_query(name, args) {
            return r;
        }
        if let Some(r) = self.insight_query(name, args) {
            return r;
        }
        let core = self.core.lock().map_err(|_| stopped())?;
        match name {
            "settings.appearance" => {
                let a: AppearanceSettings = settings::appearance(core.app_db().conn())?;
                serde_json::to_value(a).map_err(|_| internal("Could not encode settings."))
            }
            "projects.list" => encode(project::list(core.app_db().conn(), core.data_root())?),
            "projects.deleted" => match core.data_root() {
                Some(root) => encode(project::deleted_backups(root)?),
                None => encode(Vec::<csm::DeletedProjectBackup>::new()),
            },
            "project.current" => encode(core.open_project_id().map(|id| id.to_string())),
            "project.activity" => encode(project::activity(&core, 50)?),
            // The research store: sources and evidence (read-only here; changes are commands).
            "sources.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(research::sources(db.conn()).map_err(|_| internal("Could not read the sources."))?)
            }
            "evidence.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let state = match args["state"].as_str() {
                    None => None,
                    Some(s) => Some(csm::EvidenceState::parse(s).ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Unknown evidence state.", "query")
                    })?),
                };
                encode(
                    research::evidence(db.conn(), state)
                        .map_err(|_| internal("Could not read the evidence."))?,
                )
            }
            // Claims with their links and standing, computed now by stated rules.
            "claims.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(domain::claims::list(db.conn()).map_err(|_| internal("Could not read the claims."))?)
            }
            // The six-step citation check, reference lists and the verification report.
            "citations.check" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::citecheck::check(db.conn(), style_arg(args)?)
                        .map_err(|_| internal("Could not check the citations."))?,
                )
            }
            "references.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let cited_only = args["cited_only"].as_bool().unwrap_or(false);
                encode(
                    domain::citecheck::references(db.conn(), style_arg(args)?, cited_only)
                        .map_err(|_| internal("Could not build the reference list."))?,
                )
            }
            "citations.report" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let style = style_arg(args)?;
                let check = domain::citecheck::check(db.conn(), style)
                    .map_err(|_| internal("Could not check the citations."))?;
                let refs = domain::citecheck::references(db.conn(), style, true)
                    .map_err(|_| internal("Could not build the reference list."))?;
                let fmt = match args["format"].as_str() {
                    Some("html") => export::ReportFormat::Html,
                    _ => export::ReportFormat::Markdown,
                };
                let name = args["title"].as_str().unwrap_or("this project");
                let lang = csm::ReportLang::from_tag(args["lang"].as_str().unwrap_or("en"));
                Ok(json!({ "text": export::citation_report_in(name, &check, &refs, fmt, lang) }))
            }
            // The process record (ADR provenance): work sessions, milestones, research use,
            // timeline, traces, learning, and the deterministic reports. All read-only.
            "provenance.work" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::provenance::work_summary(db.conn(), csm::now_ms())
                        .map_err(|_| internal("Could not read the work record."))?,
                )
            }
            "provenance.milestones" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::provenance::milestones(db.conn())
                        .map_err(|_| internal("Could not read the milestones."))?,
                )
            }
            "provenance.sources" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::provenance::source_use(db.conn())
                        .map_err(|_| internal("Could not read source use."))?,
                )
            }
            "annotations.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::SourceAsset> = args["asset_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "query")
                    })?;
                encode(
                    domain::annotations::annotations(db.conn(), id)
                        .map_err(|_| internal("Could not read the highlights and notes."))?,
                )
            }
            "provenance.timeline" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let after = args["after"].as_i64().unwrap_or(0);
                let limit = args["limit"].as_u64().unwrap_or(500).min(2000) as u32;
                encode(domain::provenance::timeline(db.conn(), after, limit)?)
            }
            "provenance.trace" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id = args["id"].as_str().ok_or_else(|| {
                    ErrorEnvelope::new(ErrorCode::ValidationPayload, "What should be traced?", "query")
                })?;
                encode(domain::provenance::trace(db.conn(), id)?)
            }
            // Research maps (Phase 5): read-only graphs and a timeline of existing records.
            "maps.evidence" | "maps.argument" | "maps.sources" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let g = match name {
                    "maps.evidence" => domain::maps::evidence_map(db.conn()),
                    "maps.argument" => domain::maps::argument_map(db.conn()),
                    _ => domain::maps::source_map(db.conn()),
                };
                encode(g.map_err(|_| internal("Could not draw this map."))?)
            }
            "maps.timeline" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let limit = args["writing_limit"]
                    .as_u64()
                    .map(|n| n.clamp(1, 20_000) as u32)
                    .unwrap_or(domain::maps::DEFAULT_WRITING_LIMIT);
                encode(
                    domain::maps::timeline(db.conn(), csm::now_ms(), limit)
                        .map_err(|_| internal("Could not draw the timeline."))?,
                )
            }
            "learning.view" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::learning::view(db.conn())
                        .map_err(|_| internal("Could not read the learning record."))?,
                )
            }
            // Knowledge development: computed connections, the learning review, the knowledge map.
            "learning.connections" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::knowledge::connections(db.conn())
                        .map_err(|_| internal("Could not find the connections."))?,
                )
            }
            "learning.review" => {
                let db = core.project_db().ok_or_else(no_project)?;
                // One person's learning in a group project, or everyone's (ADR-0059).
                encode(
                    domain::people::learning_review(db.conn(), args["person"].as_str())
                        .map_err(|_| internal("Could not read the learning review."))?,
                )
            }
            "maps.knowledge" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::knowledge::knowledge_map(db.conn())
                        .map_err(|_| internal("Could not draw this map."))?,
                )
            }
            "provenance.ai_statement" | "provenance.report" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let title = core
                    .open_project_id()
                    .and_then(|id| {
                        project::list(core.app_db().conn(), core.data_root())
                            .ok()?
                            .into_iter()
                            .find(|p| p.id == id)
                            .map(|p| p.name)
                    })
                    .unwrap_or_else(|| "this project".into());
                let lang = csm::ReportLang::from_tag(args["lang"].as_str().unwrap_or("en"));
                let r = if name == "provenance.ai_statement" {
                    domain::provreport::ai_statement_in(db.conn(), &title, csm::now_ms(), lang)
                } else {
                    domain::provreport::project_report_in(db.conn(), &title, csm::now_ms(), lang)
                };
                encode(r.map_err(|_| internal("Could not write the report."))?)
            }
            // Papers: the documents, their versions and each passage's history.
            "documents.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::documents::list(db.conn())
                        .map_err(|_| internal("Could not read the documents."))?,
                )
            }
            "document.get" | "document.versions" | "document.version" | "segment.history"
            | "comments.list" | "document.compare" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::Document> = args["document_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which document?", "query")
                    })?;
                let read = |_| internal("Could not read the document.");
                let missing =
                    || ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That does not exist.", "query");
                match name {
                    "document.get" => encode(
                        domain::documents::get(db.conn(), id)
                            .map_err(read)?
                            .ok_or_else(missing)?,
                    ),
                    "document.versions" => encode(domain::documents::versions(db.conn(), id).map_err(read)?),
                    // Comments on the paper, each anchored against the paper as it is now.
                    // `mine` marks the comments this computer's person wrote (ADR-0066).
                    "comments.list" => {
                        let me = self.session.actor().person_id().map(|p| p.to_string());
                        encode(domain::comments::list_for(db.conn(), id, me.as_deref()).map_err(read)?)
                    }
                    // Two versions compared passage by passage (read-only track changes).
                    "document.compare" => {
                        let rev = |k: &str| {
                            args[k].as_u64().ok_or_else(|| {
                                ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which versions?", "query")
                            })
                        };
                        encode(
                            domain::compare::compare(db.conn(), id, rev("from")?, rev("to")?)
                                .map_err(read)?
                                .ok_or_else(missing)?,
                        )
                    }
                    "document.version" => {
                        let rev = args["revision"].as_u64().ok_or_else(|| {
                            ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which version?", "query")
                        })?;
                        encode(
                            domain::documents::version(db.conn(), id, rev)
                                .map_err(read)?
                                .ok_or_else(missing)?,
                        )
                    }
                    _ => {
                        let seg = args["segment_id"]
                            .as_str()
                            .filter(|s| s.parse::<Id<kinds::Segment>>().is_ok())
                            .ok_or_else(|| {
                                ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which passage?", "query")
                            })?;
                        encode(domain::documents::segment_history(db.conn(), id, seg).map_err(read)?)
                    }
                }
            }
            // The writing checker: a paper's settings and the project's dictionary, Folio's rules,
            // and the writing summary for Project insights.
            "writing.settings" | "writing.rules" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::Document> = args["document_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which document?", "query")
                    })?;
                if name == "writing.rules" {
                    let style = domain::documents::get(db.conn(), id)
                        .map_err(|_| internal("Could not read the document."))?
                        .map(|d| d.settings.style)
                        .unwrap_or_default();
                    return encode(prose::catalogue(style));
                }
                encode(
                    domain::writing::settings(db.conn(), id)
                        .map_err(|_| internal("Could not read the checker settings."))?,
                )
            }
            "writing.summary" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::writing::summary(db.conn())
                        .map_err(|_| internal("Could not read the writing summary."))?,
                )
            }
            // The project's assignment details (instructions, question, discipline, style, format).
            "assignment.get" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::assignment::get(db.conn())
                        .map_err(|_| internal("Could not read the assignment details."))?,
                )
            }
            // What a file says about its own source (document properties, a DOI or ISBN in its
            // text), offered as suggestions; nothing is written.
            "source.detect" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::SourceAsset> = args["asset_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which file?", "query")
                    })?;
                let mut found = domain::sourcedetails::detect(db.conn(), id)
                    .map_err(|_| internal("Could not read the file's details."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(
                            ErrorCode::NotFoundRecord,
                            "That file is not in this project.",
                            "query",
                        )
                    })?;
                found.looking = domain::sourcedetails::looking(core.app_db().conn(), id).unwrap_or(false);
                encode(found)
            }
            // Every recorded change to a source's details, read from the record.
            "source.history" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::Source> = args["source_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "query")
                    })?;
                encode(
                    research::history(db.conn(), id)
                        .map_err(|_| internal("Could not read the source's history."))?,
                )
            }
            // How a source would read in a reference list, as typed; nothing is stored.
            "reference.preview" => {
                let kind: csm::SourceKind = serde_json::from_value(args["kind"].clone()).map_err(|_| {
                    ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which kind of source?", "query")
                })?;
                let fields: csm::SourceFields =
                    serde_json::from_value(args["fields"].clone()).map_err(|_| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which details?", "query")
                    })?;
                encode(domain::sourcedetails::preview(style_arg(args)?, kind, &fields))
            }
            // Older figures (picture + written caption) in a paper, and what converting keeps.
            "document.old_figures" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::Document> = args["document_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which document?", "query")
                    })?;
                let d = domain::documents::get(db.conn(), id)
                    .map_err(|_| internal("Could not read the document."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(
                            ErrorCode::NotFoundRecord,
                            "That document does not exist.",
                            "query",
                        )
                    })?;
                let figures = domain::paperfigures::old_figures(db.conn(), &d.body)
                    .map_err(|why| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "query"))?;
                encode(json!({ "revision": d.summary.revision, "figures": figures }))
            }
            // A figure's label and credit as the paper shows them now (numbered by its place).
            "figure.caption" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let req: domain::paperfigures::CaptionRequest = serde_json::from_value(args.clone())
                    .map_err(|_| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which figure?", "query")
                    })?;
                encode(
                    domain::paperfigures::caption_view(db.conn(), &req)
                        .map_err(|why| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "query"))?,
                )
            }
            // A figure or picture made ready for the paper: image and caption(s) in the style.
            "figure.placement" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let req: domain::paperfigures::PlacementRequest = serde_json::from_value(args.clone())
                    .map_err(|_| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which figure?", "query")
                    })?;
                encode(
                    domain::paperfigures::placement(db.conn(), &req)
                        .map_err(|why| ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "query"))?,
                )
            }
            // Recompute the project's record (hash chain) and say where it breaks, if anywhere.
            // Read before a project is open too: what the import dialog and the empty states list.
            "import.types" => encode(assets::IMPORTABLE),
            "session.review" => {
                let package = self.review_package.lock().ok().and_then(|g| g.clone());
                encode(
                    json!({ "review": self.in_review(), "project_id": core.open_project_id(), "package": package }),
                )
            }
            "draft.pending" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let pid = core.open_project_id().ok_or_else(no_project)?;
                let id: Id<kinds::Document> = args["document_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Say which paper.", "query")
                    })?;
                let offer = domain::drafts::offer(db.conn(), &project::project_dir(&self.dirs.data, pid), id)
                    .map_err(|_| internal("Could not read the draft journal."))?;
                encode(offer.map(|(o, _, _)| o))
            }
            "record.verify" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let c = domain::audit::verify_chain(db.conn())
                    .map_err(|_| internal("Could not read the record."))?;
                Ok(json!({ "events": c.rows, "fingerprint": c.head, "broken_at": c.broken_at }))
            }
            // The chain and whether the project's tables agree with it (audit 2026-12). Slower
            // than `record.verify`: asked for on demand (review banner, reports), not per event.
            "record.check" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let c = domain::audit::verify_chain(db.conn())
                    .map_err(|_| internal("Could not read the record."))?;
                let data = domain::integrity::check(db.conn(), domain::migrations::PROJECT)
                    .map_err(|_| internal("Could not compare the project with its record."))?;
                Ok(json!({
                    "events": c.rows, "fingerprint": c.head, "broken_at": c.broken_at,
                    "agrees": data.agrees(), "summary": data.sentence(), "data": data,
                }))
            }
            // Does today's record contain an earlier fingerprint (kept outside this computer)?
            "record.anchor" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let fp = args["fingerprint"].as_str().unwrap_or_default();
                if fp.len() > 200 {
                    return Err(ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "A fingerprint is 64 hexadecimal characters.",
                        "record",
                    ));
                }
                let a = domain::audit::find_anchor(db.conn(), fp)
                    .map_err(|_| internal("Could not read the record."))?;
                self.remember_anchor(core.open_project_id(), fp);
                encode(a)
            }
            // Checkpoints the student made, each still found in the record or not (audit O3).
            "record.checkpoints" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::integrity::checkpoints(db.conn())
                        .map_err(|_| internal("Could not read the record."))?,
                )
            }
            "asset.json" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::SourceAsset> = args["asset_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "query")
                    })?;
                let t = assets::text(db.conn(), id)
                    .map_err(|_| internal("Could not read the source."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That source does not exist.", "query")
                    })?;
                Ok(source_json(&t))
            }
            "file.identify" => {
                // What a stored source is, from its own bytes (ADR-0026). Read-only; the name
                // shown is the one it was imported under.
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::SourceAsset> = args["asset_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "query")
                    })?;
                let asset = assets::get(db.conn(), id)
                    .map_err(|_| internal("Could not read the source."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That source does not exist.", "query")
                    })?;
                let missing =
                    || internal("The stored copy of this file is missing or was changed outside Folio.");
                let (root, id) = (
                    core.data_root().ok_or_else(no_project)?,
                    core.open_project_id().ok_or_else(no_project)?,
                );
                let path = storage::BlobStore::open(&project::project_dir(root, id).join("blobs"))
                    .and_then(|b| b.path_for(&asset.sha256))
                    .map_err(|_| missing())?;
                encode(domain::fileintel::identify_path_as(&path, &asset.name).map_err(|_| missing())?)
            }
            // Folio Capture: the switch, paired extensions, and whether the receiver listens.
            "capture.status" => {
                let app = core.app_db().conn();
                let enabled = domain::capture::enabled(app)
                    .map_err(|_| internal("Could not read capture settings."))?;
                let paired = domain::capture::paired_count(app)
                    .map_err(|_| internal("Could not read capture settings."))?;
                Ok(json!({
                    "enabled": enabled,
                    "paired": paired,
                    "listening": self.capture_port().is_some(),
                    "port": self.capture_port().unwrap_or(crate::capture_server::PORT),
                    // Another program holds the port: Capture is off until it is closed.
                    "port_taken": self.capture_port_taken(),
                }))
            }
            "captures.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    domain::capture::list(db.conn()).map_err(|_| internal("Could not read the captures."))?,
                )
            }
            "assets.list" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(assets::list(db.conn()).map_err(|_| internal("Could not list sources."))?)
            }
            "asset.text" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let id: Id<kinds::SourceAsset> = args["asset_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which source?", "query")
                    })?;
                let t = assets::text(db.conn(), id)
                    .map_err(|_| internal("Could not read the source."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That source does not exist.", "query")
                    })?;
                encode(t)
            }
            "models.list" => {
                let available = runtime::hardware::memory_available();
                let list =
                    models::list(core.app_db().conn()).map_err(|_| internal("Could not list models."))?;
                let out: Vec<csm::ModelListing> = list
                    .into_iter()
                    .map(|m| {
                        let ctx = m
                            .summary
                            .trained_context
                            .map_or(models::DEFAULT_CONTEXT, |t| t.min(models::DEFAULT_CONTEXT));
                        let benchmark = models::latest_benchmark(core.app_db().conn(), &m.summary)
                            .ok()
                            .flatten();
                        let appearance = models::appearance(core.app_db().conn(), m.summary.id)
                            .ok()
                            .flatten()
                            .unwrap_or(csm::ModelAppearance {
                                display_name: None,
                                note: String::new(),
                                tags: vec![],
                                color: models::PALETTE[0].1.into(),
                                default_color: models::PALETTE[0].1.into(),
                                favorite: false,
                                image_sha256: None,
                                revision: csm::Revision(1),
                                nickname: None,
                            });
                        csm::ModelListing {
                            admission: models::admission(&m, ctx, available),
                            model: m.summary,
                            appearance,
                            benchmark,
                        }
                    })
                    .collect();
                encode(out)
            }
            "model.admission" => {
                let id: Id<kinds::ModelProfile> = args["model_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which model?", "query")
                    })?;
                let ctx = args["context"].as_u64().unwrap_or(models::DEFAULT_CONTEXT);
                let m = models::get(core.app_db().conn(), id)
                    .map_err(|_| internal("Could not read the model list."))?
                    .ok_or_else(|| {
                        ErrorEnvelope::new(
                            ErrorCode::NotFoundRecord,
                            "That model is not registered.",
                            "query",
                        )
                    })?;
                encode(models::admission(&m, ctx, runtime::hardware::memory_available()))
            }
            "runtime.status" => encode(self.models.status()),
            // Is a registered model ready, and for what (header, runtime, projector), in words.
            "models.doctor" => {
                let id: Id<kinds::ModelProfile> = args["model_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which model?", "query")
                    })?;
                encode(doctor::examine(core.app_db().conn(), &self.models, id)?)
            }
            "models.folder" => encode(self.models_folder().to_string_lossy().into_owned()),
            "model.label_image" => {
                let id: Id<kinds::ModelProfile> = args["model_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| {
                        ErrorEnvelope::new(ErrorCode::ValidationPayload, "Which model?", "query")
                    })?;
                let Some((sha, ty)) = models::image_of(core.app_db().conn(), id)
                    .map_err(|_| internal("Could not read the model."))?
                else {
                    return encode(Value::Null);
                };
                drop(core);
                let bytes = std::fs::read(self.dirs.data.join("model-labels").join(&sha))
                    .map_err(|_| internal("The picture is missing."))?;
                // Served only if it is still what was checked and recorded.
                if hex::encode(<sha2::Sha256 as sha2::Digest>::digest(&bytes)) != sha
                    || image_type(&bytes) != Some(ty.as_str())
                {
                    return Err(internal("The picture changed on disk and was not shown."));
                }
                encode(format!("data:{ty};base64,{}", base64(&bytes)))
            }
            "hardware.profile" => {
                drop(core); // probing can take a moment on Windows; do not hold the core
                encode(runtime::hardware::probe(&self.dirs.data))
            }
            "tasks.active" => {
                encode(tasks::active(core.app_db().conn()).map_err(|_| internal("Could not list tasks."))?)
            }
            "tasks.list" => {
                let id = core.open_project_id();
                encode(
                    tasks::list(core.app_db().conn(), id, 100)
                        .map_err(|_| internal("Could not list tasks."))?,
                )
            }
            // The assistant's record: sessions with every message, and suggestions.
            "ai.sessions" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(assistant::sessions(db.conn()).map_err(|_| internal("Could not read the sessions."))?)
            }
            "ai.suggestions" => {
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    assistant::suggestions(db.conn())
                        .map_err(|_| internal("Could not read the suggestions."))?,
                )
            }
            "models.roles" => encode(settings::model_roles(core.app_db().conn())?),
            // Which models a runtime on this computer offers (a connection test). Loopback only.
            MODELS_TEST => {
                drop(core);
                let role = args["role"].as_str().unwrap_or("");
                encode(self.test_role(role)?)
            }
            "runtime.connections" => {
                drop(core);
                let kind = match args["backend"].as_str() {
                    Some("ollama") => backends::Kind::Ollama,
                    Some("lm_studio") => backends::Kind::LmStudio,
                    _ => {
                        return Err(ErrorEnvelope::new(
                            ErrorCode::ValidationPayload,
                            "Which runtime?",
                            "query",
                        ))
                    }
                };
                let address = match args["address"].as_str() {
                    Some(a) => a.to_string(),
                    None => format!("127.0.0.1:{}", backends::default_port(kind).unwrap_or(0)),
                };
                let port = backends::loopback_port(&address)
                    .map_err(|e| ErrorEnvelope::new(ErrorCode::ValidationPayload, &e, "query"))?;
                Ok(match backends::list_models(kind, port) {
                    Ok(models) => json!({ "reachable": true, "port": port, "models": models }),
                    Err(why) => json!({ "reachable": false, "port": port, "models": [], "reason": why }),
                })
            }
            "search.query" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let text = args["text"].as_str().unwrap_or("");
                if text.chars().count() > 500 {
                    return Err(ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "That search is too long.",
                        "query",
                    ));
                }
                encode(search::query(db.conn(), text, 30).map_err(|_| internal("Search failed."))?)
            }
            // One search across everything in the project (ADR-0064).
            "search.everything" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let q: csm::FindQuery = serde_json::from_value(args["query"].clone()).map_err(|_| {
                    ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "That search was not understood.",
                        "query",
                    )
                })?;
                if q.text.chars().count() > 500 {
                    return Err(ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "That search is too long.",
                        "query",
                    ));
                }
                encode(domain::find::find(db.conn(), &q).map_err(|_| internal("Search failed."))?)
            }
            // Who can be chosen in the search's person filter: the project's members.
            "search.people" => {
                let db = core.project_db().ok_or_else(no_project)?;
                let mut st = db
                    .conn()
                    .prepare("SELECT person_id, display_name FROM members ORDER BY joined_at")
                    .map_err(|_| internal("Could not read the members."))?;
                let people: Vec<Value> = st
                    .query_map([], |r| {
                        Ok(json!({ "id": r.get::<_, String>(0)?, "name": r.get::<_, String>(1)? }))
                    })
                    .map_err(|_| internal("Could not read the members."))?
                    .flatten()
                    .collect();
                Ok(json!(people))
            }
            // Search across the projects the student included, read-only (ADR-0064).
            "library.search" => {
                let text = args["text"].as_str().unwrap_or("");
                if text.chars().count() > 500 {
                    return Err(ErrorEnvelope::new(
                        ErrorCode::ValidationPayload,
                        "That search is too long.",
                        "query",
                    ));
                }
                let root = core
                    .data_root()
                    .ok_or_else(|| internal("Folio's data folder is not set."))?;
                encode(
                    domain::find::library(core.app_db().conn(), root, text, 5)
                        .map_err(|_| internal("Search failed."))?,
                )
            }
            "library.search.shared" => encode(
                domain::find::shared_projects(core.app_db().conn())
                    .map_err(|_| internal("Could not read the projects."))?
                    .into_iter()
                    .collect::<std::collections::BTreeSet<_>>(),
            ),
            _ => Err(ErrorEnvelope::new(
                ErrorCode::ValidationUnknownCommand,
                "Unknown query.",
                "query",
            )),
        }
    }
}

/// A source's extracted content as structured JSON: what it is, and every passage with its exact
/// place (page, lines, characters). Locators index into `text`, which is kept exactly.
/// The citation style a query asks for (`{style}`), APA 7 when none is given.
fn style_arg(args: &Value) -> Result<csm::CitationStyle, ErrorEnvelope> {
    match args["style"].as_str() {
        None => Ok(csm::CitationStyle::Apa7),
        Some(s) => csm::CitationStyle::parse(s).ok_or_else(|| {
            ErrorEnvelope::new(ErrorCode::ValidationPayload, "Unknown citation style.", "query")
        }),
    }
}

/// Colours for comments in exports, as the window draws them (ADR-0066): by author, an
/// accessible palette chosen by a stable hash of the person; by kind, one colour per kind.
const AUTHOR_COLOURS: [[u8; 3]; 8] = [
    [0x1F, 0x6F, 0xB2],
    [0xB3, 0x5C, 0x00],
    [0x2E, 0x7D, 0x32],
    [0x8E, 0x24, 0xAA],
    [0xC6, 0x28, 0x28],
    [0x00, 0x83, 0x8F],
    [0x6D, 0x4C, 0x41],
    [0xAD, 0x14, 0x57],
];

/// The author colour of a person key (FNV-1a, as `ui/src/app/comments/colours.ts`).
pub fn author_colour(key: &str) -> [u8; 3] {
    let mut h: u32 = 0x811c_9dc5;
    for b in key.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    AUTHOR_COLOURS[(h % AUTHOR_COLOURS.len() as u32) as usize]
}

fn kind_colour(kind: Option<&str>) -> [u8; 3] {
    match kind {
        Some("praise") => [0x2E, 0x7D, 0x32],
        Some("suggestion") => [0x1F, 0x6F, 0xB2],
        Some("question") => [0x8E, 0x24, 0xAA],
        Some("must_fix") => [0xC6, 0x28, 0x28],
        _ => [0x75, 0x6E, 0x63],
    }
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "praise" => "Praise",
        "suggestion" => "Suggestion",
        "question" => "Question",
        "must_fix" => "Must fix",
        _ => "Comment",
    }
}

fn initials(name: &str) -> String {
    let i: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().next())
        .take(3)
        .flat_map(char::to_uppercase)
        .collect();
    if i.is_empty() {
        "?".into()
    } else {
        i
    }
}

/// The paper's comments as the exports write them.
fn comment_notes(list: &[domain::comments::ExportComment], by_kind: bool) -> Vec<export::CommentNote> {
    list.iter()
        .map(|c| export::CommentNote {
            number: c.number,
            initials: initials(&c.author),
            author: c.author.clone(),
            at_ms: c.at,
            kind: c.kind.as_deref().map(|k| kind_label(k).to_string()),
            text: c.text.clone(),
            resolved: c.resolved,
            color: if by_kind {
                kind_colour(c.kind.as_deref())
            } else {
                author_colour(&c.person_key)
            },
            replies: c
                .replies
                .iter()
                .map(|r| export::CommentReplyNote {
                    initials: initials(&r.author),
                    author: r.author.clone(),
                    at_ms: r.at,
                    text: r.text.clone(),
                })
                .collect(),
        })
        .collect()
}

struct PaperForExport {
    name: String,
    settings: export::Settings,
    body: Value,
    sources: Vec<cite::Source>,
    files: export::Assets,
}

/// A picture for the export: decoded, or the reason it could not be (logged, and printed in the
/// paper's placeholder).
fn export_asset(decoded: Result<export::Picture, String>) -> export::Asset {
    match decoded {
        Ok(p) => export::Asset::Picture(p),
        Err(why) => {
            tracing::warn!(error = %why, "a picture could not be decoded for export");
            export::Asset::Unreadable(why)
        }
    }
}

/// Asset ids of every whole picture in a document body, and evidence ids of every figure.
fn image_ids(v: &Value, out: &mut Vec<String>, figures: &mut Vec<String>) {
    if v["type"] == "image" {
        if let Some(e) = v["attrs"]["evidenceId"].as_str() {
            figures.push(e.to_string());
        } else if let Some(id) = v["attrs"]["assetId"].as_str() {
            out.push(id.to_string());
        }
    }
    if let Some(c) = v["content"].as_array() {
        for x in c {
            image_ids(x, out, figures);
        }
    }
}

pub fn source_json(t: &csm::AssetText) -> Value {
    json!({
        "format": "folio.source/1",
        "source": {
            "id": t.asset.id,
            "name": t.asset.name,
            "media_type": t.asset.media_type,
            "sha256": t.asset.sha256,
            "size": t.asset.size,
        },
        "text": t.text,
        "passages": t.segments.iter().map(|s| json!({
            "seq": s.seq,
            "page": s.locator.page,
            "line_start": s.locator.line_start,
            "line_end": s.locator.line_end,
            "char_start": s.locator.char_start,
            "char_end": s.locator.char_end,
            "text": s.text,
        })).collect::<Vec<_>>(),
    })
}

/// The media type of a PNG, JPEG or WebP picture, judged by its content.
pub fn image_type(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Standard base64 (for data: URLs).
pub fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// Whether two files hold the same bytes. Stops at the first difference; an unreadable file is
/// "not the same", so the caller copies rather than reuses.
fn same_bytes(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(mut a), Ok(mut b)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let (mut x, mut y) = (vec![0u8; 4 << 20], vec![0u8; 4 << 20]);
    loop {
        let Ok(n) = a.read(&mut x) else { return false };
        if n == 0 {
            return matches!(b.read(&mut y), Ok(0));
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn host() -> (tempfile::TempDir, CoreHost) {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        (d, h)
    }

    fn save(expected: u64) -> Value {
        json!({
            "contract_version": "1.0",
            "command_id": "cmd_01a1cdcbf7cb7a478afc86e0dc7f7ca1",
            "command_type": "settings.appearance.set",
            "project_id": null,
            "target": { "record_id": "appearance", "expected_revision": expected },
            "idempotency_key": null,
            "correlation_id": "c1",
            "payload": { "theme": "dark", "motion": "off" }
        })
    }

    #[test]
    fn a_window_command_runs_as_the_user_and_returns_its_event() {
        let (_d, h) = host();
        let (result, events) = h.execute(save(0)).expect("save");
        assert_eq!(result["revision"], json!(1));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].stream, APP_STREAM);
        assert_eq!(events[0].event.event_type, "settings.appearance.changed");
        assert!(events[0].event.actor.is_user());
        assert_eq!(
            h.query("settings.appearance", &Value::Null).expect("q")["theme"],
            json!("dark")
        );
    }

    #[test]
    fn event_sequences_keep_increasing_across_commands() {
        let (_d, h) = host();
        let (_, a) = h.execute(save(0)).expect("1");
        let mut second = save(1);
        second["command_id"] = json!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7ca2");
        let (_, b) = h.execute(second).expect("2");
        assert!(b[0].sequence > a[0].sequence);
    }

    #[test]
    fn malformed_input_from_the_window_is_refused_not_trusted() {
        let (_d, h) = host();
        for bad in [
            json!("rm -rf"),
            json!({}),
            json!({"command_type": "settings.appearance.set"}),
        ] {
            let e = h.execute(bad).expect_err("refused");
            assert_eq!(e.code, ErrorCode::ValidationPayload);
        }
        // An actor smuggled into the envelope has no effect: the session decides who acts.
        let mut sneaky = save(0);
        sneaky["actor"] = json!({"type": "system"});
        let (_, events) = h.execute(sneaky).expect("runs as the user");
        assert!(events[0].event.actor.is_user());
        assert!(h.query("../../secrets", &Value::Null).is_err());
        assert_eq!(
            h.query("projects.delete_all", &Value::Null)
                .expect_err("unknown")
                .code,
            ErrorCode::ValidationUnknownCommand
        );
    }

    #[test]
    fn reopening_keeps_saved_settings() {
        let d = tempfile::tempdir().expect("tempdir");
        let dirs = DataDirs::under(d.path());
        CoreHost::open(&dirs)
            .expect("open")
            .execute(save(0))
            .expect("save");
        let again = CoreHost::open(&dirs).expect("reopen");
        assert_eq!(
            again.query("settings.appearance", &Value::Null).expect("q")["revision"],
            json!(1)
        );
    }

    fn command(t: &str, payload: Value, target: Option<(&str, Option<u64>)>, n: u8) -> Value {
        json!({
            "contract_version": "1.0",
            "command_id": format!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7c{n:02x}"),
            "command_type": t,
            "project_id": null,
            "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
            "idempotency_key": null,
            "correlation_id": format!("c{n}"),
            "payload": payload
        })
    }

    fn in_project(mut c: Value, project: &str) -> Value {
        c["project_id"] = json!(project);
        c
    }

    #[test]
    fn the_editors_paper_is_paginated_as_the_pdf_export_lays_it_out_without_saving() {
        let (_d, h) = host();
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Pages"}), None, 0x60))
            .expect("create");
        let pid = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&pid, None)), 0x61))
            .expect("open");
        let (doc, _) = h
            .execute(in_project(
                command("document.create", json!({"name": "Long"}), None, 0x62),
                &pid,
            ))
            .expect("doc");
        let did = doc["summary"]["id"].as_str().expect("id").to_string();
        // The editor's unsaved paper: forty long paragraphs.
        let paras: Vec<Value> = (0..40)
            .map(|i| {
                let words = vec!["word"; 120].join(" ");
                json!({ "type": "paragraph", "attrs": { "segmentId": format!("seg_01a1cdcbf7cb7a478afc86e0dc7f7c{i:02}") }, "content": [{ "type": "text", "text": words }] })
            })
            .collect();
        let before = h.query("record.verify", &Value::Null).expect("v")["events"].clone();
        let layout = h
            .document_pages(&did, Some(json!({ "type": "doc", "content": paras })))
            .expect("pages");
        assert!(layout.pages.len() > 10, "{}", layout.pages.len());
        assert!(layout.pages.iter().skip(1).all(|p| p.segment_id.is_some()));
        assert!(
            layout.pages.iter().any(|p| p.at > 0.0 && p.at < 1.0),
            "a page begins inside a passage"
        );
        // The saved paper (empty: APA's title page and the first page); nothing was saved or
        // recorded.
        assert!(h.document_pages(&did, None).expect("saved").pages.len() <= 2);
        assert_eq!(
            h.query("record.verify", &Value::Null).expect("v")["events"],
            before
        );
    }

    #[test]
    fn typing_is_journaled_offered_back_exports_are_recorded_and_review_changes_nothing() {
        let (d, h) = host();
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, 0x40))
            .expect("create");
        let pid = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&pid, None)), 0x41))
            .expect("open");
        let (doc, _) = h
            .execute(in_project(
                command("document.create", json!({"name": "Essay"}), None, 0x42),
                &pid,
            ))
            .expect("doc");
        let did = doc["summary"]["id"].as_str().expect("id").to_string();
        let seg = "seg_01a1cdcbf7cb7a478afc86e0dc7f7ca1";
        let para = |t: &str| json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": t }] });
        let (saved, _) = h
            .execute(in_project(
                command(
                    "document.save",
                    json!({ "body": { "type": "doc", "content": [para("Saved.")] }, "origins": [] }),
                    Some((&did, Some(1))),
                    0x43,
                ),
                &pid,
            ))
            .expect("save");
        assert_eq!(saved["summary"]["revision"], 2);
        // The editor journals words typed after the save; nothing is recorded for that.
        let (_, ev) = h
            .execute(in_project(
                command(DRAFT_JOURNAL, json!({ "document_id": did, "base_revision": 2, "seq": 5, "blocks": [para("Saved. And typed after.")] }), None, 0x44),
                &pid,
            ))
            .expect("journaled");
        assert!(ev.is_empty());
        let offer = h
            .query("draft.pending", &json!({ "document_id": did }))
            .expect("pending");
        assert_eq!(offer["words_added"], 3);
        // A malformed write is refused.
        assert!(h
            .execute(in_project(command(DRAFT_JOURNAL, json!({ "document_id": did, "base_revision": 2, "seq": 6, "blocks": [{ "type": "paragraph" }] }), None, 0x45), &pid))
            .is_err());
        let (rec, ev) = h
            .execute(in_project(
                command("document.recover_draft", json!({}), Some((&did, Some(2))), 0x46),
                &pid,
            ))
            .expect("recovered");
        assert_eq!(rec["summary"]["revision"], 3);
        assert!(ev
            .iter()
            .any(|e| e.event.event_type == "document.draft_recovered"));
        assert_eq!(
            h.query("draft.pending", &json!({ "document_id": did }))
                .expect("none"),
            Value::Null
        );

        // An export is written and recorded with the file's name only.
        let out = d.path().join("Essay.txt");
        h.export_document_to(&did, export::Format::Text, &out)
            .expect("export");
        let exported = h
            .drain()
            .into_iter()
            .find(|e| e.event.event_type == "document.exported")
            .expect("recorded");
        assert_eq!(exported.event.payload["file_name"], "Essay.txt");
        assert_eq!(exported.event.payload["revision"], 3);
        assert_eq!(exported.event.payload["sha256"].as_str().map(str::len), Some(64));
        assert!(!exported
            .event
            .payload
            .to_string()
            .contains(&d.path().to_string_lossy().into_owned()));

        // Opened for review: nothing can be changed, and nothing is recorded.
        let before = h.query("record.verify", &Value::Null).expect("verify")["events"].clone();
        h.execute(command(CLOSE_PROJECT, json!({}), None, 0x47))
            .expect("close");
        h.execute(command(REVIEW_PROJECT, json!({}), Some((&pid, None)), 0x48))
            .expect("review");
        assert_eq!(
            h.query("session.review", &Value::Null).expect("r")["review"],
            true
        );
        let refused = h
            .execute(in_project(
                command(
                    "document.save",
                    json!({ "body": { "type": "doc", "content": [] }, "origins": [] }),
                    Some((&did, Some(3))),
                    0x49,
                ),
                &pid,
            ))
            .expect_err("read-only");
        assert!(refused.summary.contains("open for review"));
        assert!(h
            .execute(in_project(
                command(
                    DRAFT_JOURNAL,
                    json!({ "document_id": did, "base_revision": 3, "seq": 7, "blocks": [] }),
                    None,
                    0x4a
                ),
                &pid
            ))
            .is_err());
        assert!(h.import_paths(vec![out.clone()]).is_err());
        // Host-only paths the window reaches through a dialog are refused too (audit 2026-12:
        // the Lake folder dialog wrote `compute.lake.set` into a project open for review).
        let lake = d.path().join("lake");
        std::fs::create_dir_all(&lake).expect("lake");
        std::fs::write(lake.join("lakefile.toml"), "name = \"x\"\n").expect("lakefile");
        let e = h.set_lake_project(Some(&lake)).expect_err("read-only");
        assert!(e.summary.contains("open for review"), "{}", e.summary);
        assert!(h.set_lake_project(None).is_err());
        h.export_document_to(&did, export::Format::Text, &d.path().join("Review.txt"))
            .expect("reviewer export");
        assert_eq!(
            h.query("record.verify", &Value::Null).expect("verify")["events"],
            before
        );
        // Opening normally ends review.
        h.execute(command("project.open", json!({}), Some((&pid, None)), 0x4b))
            .expect("open");
        assert_eq!(
            h.query("session.review", &Value::Null).expect("r")["review"],
            false
        );
    }

    #[test]
    fn a_project_lifecycle_through_the_window_bridge() {
        let (_d, h) = host();
        let (created, ev) = h
            .execute(command("project.create", json!({"name": "Thesis"}), None, 1))
            .expect("create");
        let types: Vec<&str> = ev.iter().map(|e| e.event.event_type.as_str()).collect();
        assert_eq!(types, ["project.created"]);
        let id = created["id"].as_str().expect("id").to_string();
        assert_eq!(
            h.query("projects.list", &Value::Null).expect("list")[0]["name"],
            json!("Thesis")
        );
        assert_eq!(
            h.query("project.current", &Value::Null).expect("cur"),
            Value::Null
        );

        let (_, ev) = h
            .execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        assert_eq!(ev[0].event.event_type, "project.opened");
        assert_eq!(h.query("project.current", &Value::Null).expect("cur"), json!(id));
        assert_eq!(
            h.query("project.activity", &Value::Null).expect("act")["entries"],
            json!([])
        );

        let e = h
            .execute(command(
                "project.delete",
                json!({"confirm_name": "Thesis"}),
                Some((&id, Some(1))),
                3,
            ))
            .expect_err("open project");
        assert!(e.summary.contains("Close"));
        h.execute(command(CLOSE_PROJECT, json!({}), None, 4))
            .expect("close");
        assert_eq!(
            h.query("project.current", &Value::Null).expect("cur"),
            Value::Null
        );
        let (r, _) = h
            .execute(command(
                "project.delete",
                json!({"confirm_name": "Thesis"}),
                Some((&id, Some(1))),
                5,
            ))
            .expect("delete");
        assert_eq!(
            h.query("projects.deleted", &Value::Null).expect("deleted")[0]["backup_id"],
            r["backup_id"]
        );
        assert_eq!(h.query("projects.list", &Value::Null).expect("list"), json!([]));
    }

    fn inproc_extractor() -> Extractor {
        std::sync::Arc::new(|path: &std::path::Path, media: &str| {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (text, segs) = extractor::extract(media, &bytes)?;
            Ok(assets::Extracted {
                text,
                segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                ..Default::default()
            })
        })
    }

    /// Wait until no task is queued or running (returns as soon as that is so). The ceiling is
    /// generous because tests that run the real model share the CPU when run together.
    fn settle(h: &CoreHost) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
            let busy = tasks.as_array().is_some_and(|t| {
                t.iter()
                    .any(|t| t["state"] == "queued" || t["state"] == "running")
            });
            if !busy || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.drain();
    }

    #[test]
    fn the_window_cannot_import_paths_but_trusted_code_can_and_search_follows() {
        let (d, h) = host();
        h.start_background(std::sync::Arc::new(|| {}), inproc_extractor())
            .expect("background");
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Library"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");

        // The window may not name files on disk.
        let e = h
            .execute(command(
                "asset.import",
                json!({"paths": ["/etc/passwd"]}),
                None,
                3,
            ))
            .expect_err("host-only");
        assert_eq!(e.code, ErrorCode::AuthDenied);

        // Trusted code (file dialog / drop handler) may.
        let file = d.path().join("field-notes.md");
        std::fs::write(
            &file,
            "# Field notes\n\nThe river sediment samples were taken at dawn.",
        )
        .expect("w");
        h.import_paths(vec![file]).expect("import");
        settle(&h);
        let assets = h.query("assets.list", &Value::Null).expect("assets");
        assert_eq!(assets[0]["extraction"], json!("extracted"));
        let hits = h
            .query("search.query", &json!({"text": "sedim"}))
            .expect("search");
        assert_eq!(hits["hits"][0]["asset_name"], json!("field-notes.md"));
        let text = h
            .query("asset.text", &json!({"asset_id": assets[0]["id"]}))
            .expect("text");
        assert!(text["text"].as_str().expect("t").contains("river sediment"));

        // What a stored file is, from its bytes: the name it was imported under, the stored
        // copy's hash, and nothing claimed beyond what Folio can do with it.
        let asset_id = h.query("assets.list", &json!({})).expect("assets")[0]["id"].clone();
        let what = h
            .query("file.identify", &json!({ "asset_id": asset_id }))
            .expect("identify");
        assert_eq!(what["name"], json!("field-notes.md"));
        assert_eq!(what["format_id"], json!("markdown"));
        assert_eq!(what["family"], json!("text"));
        assert_eq!(
            what["sha256"],
            h.query("assets.list", &json!({})).expect("assets")[0]["sha256"]
        );
        let reached: Vec<&str> = what["levels"]
            .as_array()
            .expect("levels")
            .iter()
            .filter(|l| l["reached"] == json!(true))
            .filter_map(|l| l["level"].as_str())
            .collect();
        assert_eq!(reached, ["identify", "read"]);
        assert_eq!(
            h.query(
                "file.identify",
                &json!({ "asset_id": Id::<kinds::SourceAsset>::new() })
            )
            .expect_err("no such file")
            .code,
            ErrorCode::NotFoundRecord
        );

        // The research store through the window: capture a passage, read it back, export the
        // source as JSON with exact places, and check the project's record.
        let line = "The river sediment samples were taken at dawn.";
        let whole = text["text"].as_str().expect("t").to_string();
        let at = whole.find(line).expect("line");
        let start = whole[..at].chars().count() as u32;
        let (ev, _) = h
            .execute(in_project(command(
                "evidence.capture",
                json!({ "asset_id": asset_id, "char_start": start, "char_end": start + line.chars().count() as u32, "kind": "quote" }),
                None,
                5,
            ), &id))
            .expect("capture");
        assert_eq!(ev["text"], json!(line));
        let listed = h.query("evidence.list", &json!({})).expect("evidence");
        assert_eq!(listed[0]["quote_check"], json!("found"));
        let as_json = h
            .query("asset.json", &json!({ "asset_id": asset_id }))
            .expect("json");
        assert_eq!(as_json["format"], json!("folio.source/1"));
        let p = &as_json["passages"].as_array().expect("passages")[1];
        let (a, b) = (
            p["char_start"].as_u64().expect("a") as usize,
            p["char_end"].as_u64().expect("b") as usize,
        );
        assert_eq!(
            whole.chars().skip(a).take(b - a).collect::<String>(),
            p["text"].as_str().expect("text")
        );
        let scratch = tempfile::tempdir().expect("scratch");
        let file = scratch.path().join("field-notes.json");
        let bytes = h
            .export_source_json(asset_id.as_str().expect("id"), &file)
            .expect("export");
        assert_eq!(
            bytes as usize,
            std::fs::read_to_string(&file).expect("read").len()
        );
        assert_eq!(
            std::fs::read_dir(scratch.path()).expect("dir").count(),
            1,
            "no part file left"
        );
        let record = h.query("record.verify", &json!({})).expect("verify");
        assert_eq!(record["broken_at"], Value::Null);
        assert!(record["events"].as_u64().expect("n") >= 1);

        // Rebuilding the index gives the same answer.
        h.execute(command("search.rebuild", json!({}), None, 4))
            .expect("rebuild");
        assert_eq!(
            h.query("search.query", &json!({"text": "sedim"}))
                .expect("search"),
            hits
        );
        h.stop_background();
    }

    #[test]
    fn a_model_from_elsewhere_is_copied_into_the_models_folder_and_your_original_is_left_alone() {
        let (dir, h) = host();
        let elsewhere = dir.path().join("downloads");
        std::fs::create_dir_all(&elsewhere).expect("dir");
        let original = elsewhere.join("tiny.gguf");
        std::fs::copy(tiny_model(), &original).expect("copy");
        let before = std::fs::read(&original).expect("read");
        let mut seen = Vec::new();
        let dest = h
            .adopt_model_file(&original, &mut |d, t| seen.push((d, t)))
            .expect("adopt");
        assert_eq!(dest, h.models_folder().join("tiny.gguf"));
        assert_eq!(std::fs::read(&dest).expect("copy"), before, "byte for byte");
        assert_eq!(
            std::fs::read(&original).expect("original"),
            before,
            "the original is untouched"
        );
        assert_eq!(
            seen.last(),
            Some(&(before.len() as u64, before.len() as u64)),
            "progress ends at the total"
        );
        let parts = || {
            std::fs::read_dir(h.models_folder())
                .expect("folder")
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
                .count()
        };
        assert_eq!(parts(), 0, "no half copy left");
        // The same file again is reused, not copied twice.
        assert_eq!(
            h.adopt_model_file(&original, &mut |_, _| {}).expect("again"),
            dest
        );
        // A file already in the folder stays where it is.
        assert_eq!(h.adopt_model_file(&dest, &mut |_, _| {}).expect("in place"), dest);
        // A different model with the same name gets its own name.
        let mut other = before.clone();
        other.extend_from_slice(&[0; 64]);
        std::fs::write(&original, &other).expect("write");
        let second = h.adopt_model_file(&original, &mut |_, _| {}).expect("second");
        assert_eq!(second, h.models_folder().join("tiny (2).gguf"));
        // Another model of the same name AND the same size (two fine-tunes of one model) is
        // still a different model: it is copied, never mistaken for the one already there.
        *other.last_mut().expect("bytes") = 1;
        std::fs::write(&original, &other).expect("write");
        let third = h.adopt_model_file(&original, &mut |_, _| {}).expect("third");
        assert_eq!(third, h.models_folder().join("tiny (3).gguf"));
        assert_eq!(std::fs::read(&third).expect("read"), other);
        assert_eq!(parts(), 0);
        // Not a model: refused before anything is copied.
        let fake = elsewhere.join("notes.gguf");
        std::fs::write(&fake, b"not a model").expect("write");
        assert!(h.adopt_model_file(&fake, &mut |_, _| {}).is_err());
        assert!(!h.models_folder().join("notes.gguf").exists());
        // And the scan registers what was copied in.
        let (added, _) = h.scan_models_folder();
        assert_eq!(added.len(), 3, "{added:?}");
    }

    fn tiny_model() -> PathBuf {
        let m = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/test-model/tiny-llama.gguf");
        assert!(m.is_file(), "run tools/make_test_model.py");
        m
    }

    fn cmd(command_type: &str, target: Option<(String, u64)>, payload: Value) -> Value {
        json!({
            "contract_version": "1.0",
            "command_id": csm::Id::<kinds::Command>::new().to_string(),
            "command_type": command_type,
            "project_id": null,
            "target": target.map(|(id, rev)| json!({"record_id": id, "expected_revision": rev})),
            "idempotency_key": null,
            "correlation_id": "c-model",
            "payload": payload
        })
    }

    #[test]
    fn the_window_cannot_register_a_model_path() {
        let (_d, h) = host();
        let e = h
            .execute(cmd(
                models::REGISTER,
                None,
                json!({"path": "C:/Windows/System32/x.gguf"}),
            ))
            .expect_err("host only");
        assert_eq!(e.code, ErrorCode::AuthDenied);
    }

    #[test]
    fn a_file_that_is_not_a_model_is_refused_with_a_reason() {
        let (d, h) = host();
        let f = d.path().join("notes.gguf");
        std::fs::write(&f, b"just text").expect("write");
        let e = h.register_model_path(&f).expect_err("refused");
        assert!(e.summary.contains("not a GGUF model file"), "{}", e.summary);
        assert_eq!(h.query("models.list", &Value::Null).expect("q"), json!([]));
    }

    #[test]
    fn without_the_server_in_the_build_loading_says_so() {
        let (_d, h) = host();
        let (out, _) = h.register_model_path(&tiny_model()).expect("register");
        let id = out["id"].as_str().expect("id").to_string();
        let e = h
            .execute(cmd(RUNTIME_LOAD, None, json!({"model_id": id, "context": 512})))
            .expect_err("no server");
        assert!(e.summary.contains("not included in this build"), "{}", e.summary);
        assert_eq!(
            h.query("runtime.status", &Value::Null).expect("q")["state"],
            json!("not_installed")
        );
    }

    #[test]
    fn an_oversize_load_is_refused_with_the_numbers() {
        let (d, h) = host();
        let rt = ModelRuntime::new(
            crate::models::locate_server(None),
            crate::models::built_manifest(),
            d.path().to_path_buf(),
        );
        let (out, _) = h.register_model_path(&tiny_model()).expect("register");
        let id: Id<kinds::ModelProfile> = out["id"].as_str().and_then(|s| s.parse().ok()).expect("id");
        let core = h.core.lock().expect("core");
        let m = models::get(core.app_db().conn(), id).expect("get").expect("some");
        let e = rt
            .load(&m, 4096, 100 * 1024 * 1024, 1)
            .expect_err("too big for 100 MB free");
        assert!(
            e.summary
                .starts_with("Not loaded: at 4096 tokens this model needs about"),
            "{}",
            e.summary
        );
        assert!(e.summary.contains("100 MB is free"), "{}", e.summary);
        assert!(rt.server().is_none(), "nothing was started");
    }

    #[test]
    fn a_registered_model_loads_reports_ready_and_unloads() {
        let (d, h) = host();
        let h = h.with_runtime(ModelRuntime::new(
            crate::models::locate_server(None),
            crate::models::built_manifest(),
            d.path().to_path_buf(),
        ));
        let seen = Arc::new(Mutex::new(Vec::<csm::RuntimeState>::new()));
        let s2 = seen.clone();
        h.runtime().set_sink(Arc::new(move |s: &csm::RuntimeStatus| {
            s2.lock().expect("lock").push(s.state)
        }));
        let (out, events) = h.register_model_path(&tiny_model()).expect("register");
        assert_eq!(events[0].event.event_type, models::REGISTERED);
        let id = out["id"].as_str().expect("id").to_string();
        let list = h.query("models.list", &Value::Null).expect("list");
        assert_eq!(list[0]["model"]["name"], json!("folio-tiny-test"));
        assert_eq!(list[0]["admission"]["fits"], json!(true));
        assert_eq!(
            h.query("runtime.status", &Value::Null).expect("q")["installed"]["llama_commit"],
            json!("0c1e57098")
        );

        let (st, _) = h
            .execute(cmd(RUNTIME_LOAD, None, json!({"model_id": id, "context": 1024})))
            .expect("load");
        assert_eq!(st["model_id"], json!(id));
        let t = std::time::Instant::now();
        // The window is told (no polling needed): wait for the pushed "ready".
        while !seen.lock().expect("lock").contains(&csm::RuntimeState::Ready) {
            assert!(
                t.elapsed() < std::time::Duration::from_secs(60),
                "ready reported in time"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // The loaded model cannot be removed from under the server.
        let e = h
            .execute(cmd(models::REMOVE, Some((id.clone(), 1)), json!({})))
            .expect_err("loaded");
        assert!(e.summary.contains("Unload it"), "{}", e.summary);
        // Inference works through the runtime's server.
        let server = h.runtime().server().expect("server");
        let ep = server.endpoint().expect("ep");
        let mut req = inference::adapter::ChatRequest::new(vec![inference::adapter::Message::user("hi")]);
        req.max_tokens = 8;
        let out = inference::adapter::chat(&ep, &req, &inference::http::Cancel::new(), |_| {}).expect("chat");
        assert_eq!(out.pieces, 8);
        drop(server);

        let (st, _) = h.execute(cmd(RUNTIME_UNLOAD, None, json!({}))).expect("unload");
        assert_eq!(st["state"], json!("idle"));
        h.execute(cmd(models::REMOVE, Some((id, 1)), json!({})))
            .expect("now it can go");
        let seen = seen.lock().expect("lock").clone();
        assert!(seen.contains(&csm::RuntimeState::Ready), "{seen:?}");
        assert_eq!(seen.last(), Some(&csm::RuntimeState::Idle), "{seen:?}");
    }

    #[test]
    fn a_benchmark_is_queued_like_any_task_and_stored_for_the_model() {
        let (d, h) = host();
        let h = h.with_runtime(ModelRuntime::new(
            crate::models::locate_server(None),
            crate::models::built_manifest(),
            d.path().to_path_buf(),
        ));
        h.start_background(Arc::new(|| {}), inproc_extractor())
            .expect("background");
        let (out, _) = h.register_model_path(&tiny_model()).expect("register");
        let id = out["id"].as_str().expect("id").to_string();

        // Not loaded: the task runs and fails with a reason (it never loads a model by itself).
        h.execute(cmd(models::BENCHMARK, Some((id.clone(), 1)), json!({})))
            .expect("queue");
        settle(&h);
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let failed = &tasks.as_array().expect("list")[0];
        assert_eq!(failed["state"], json!("failed"), "{failed}");
        assert!(
            failed["error"]
                .as_str()
                .unwrap_or("")
                .contains("Load this model first"),
            "{failed}"
        );

        h.execute(cmd(RUNTIME_LOAD, None, json!({"model_id": id, "context": 2048})))
            .expect("load");
        h.runtime()
            .server()
            .expect("server")
            .wait_ready(std::time::Duration::from_secs(60))
            .expect("ready");
        let (q, _) = h
            .execute(cmd(models::BENCHMARK, Some((id.clone(), 1)), json!({})))
            .expect("queue");
        assert_eq!(q["task"]["resource_class"], json!("inference"));
        settle(&h);
        let list = h.query("models.list", &Value::Null).expect("list");
        let b = &list[0]["benchmark"];
        assert_eq!(b["runs"], json!(crate::models::BENCH_RUNS), "{list}");
        assert_eq!(b["context"], json!(2048));
        assert_eq!(b["generated_tokens"], json!(crate::models::BENCH_TOKENS));
        assert_eq!(b["llama_commit"], json!("0c1e57098"));
        assert!(
            b["prompt_tokens"].as_u64().expect("n") > 200,
            "a real prompt: {b}"
        );
        assert!(b["generation_tokens_per_second"].as_f64().expect("tps") > 0.0);
        assert!(b["prompt_tokens_per_second"].as_f64().expect("tps") > 0.0);
        assert!(b["peak_memory_bytes"].as_u64().expect("measured") > 10 * 1024 * 1024);
        h.runtime().unload();
        h.stop_background();
    }

    #[test]
    fn pictures_are_judged_by_content_and_encoded_exactly() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            image_type(b"<svg onload=alert(1)>"),
            None,
            "no SVG (it can carry script)"
        );
        assert_eq!(image_type(b"GIF89a"), None);
        for (input, out) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(input.as_bytes()), out);
        }
    }

    #[test]
    fn the_models_folder_is_scanned_and_label_pictures_are_checked() {
        let (d, h) = host();
        let folder = h.models_folder();
        std::fs::create_dir_all(&folder).expect("folder");
        std::fs::copy(tiny_model(), folder.join("tiny.gguf")).expect("copy");
        std::fs::write(folder.join("broken.gguf"), b"not a model").expect("write");
        std::fs::write(folder.join("notes.txt"), b"ignored").expect("write");
        let (r, _) = h.execute(cmd(SCAN_MODELS, None, json!({}))).expect("scan");
        assert_eq!(r["added"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(
            r["skipped"][0]["reason"]
                .as_str()
                .map(|s| s.contains("not a GGUF model")),
            Some(true),
            "{r}"
        );
        let (again, _) = h.execute(cmd(SCAN_MODELS, None, json!({}))).expect("rescan");
        assert_eq!(
            again["added"],
            json!([]),
            "unchanged files are not registered twice"
        );
        let list = h.query("models.list", &Value::Null).expect("list");
        let id = list[0]["model"]["id"].as_str().expect("id").to_string();
        assert_eq!(list[0]["appearance"]["revision"], json!(1));

        // The window may not set a picture path directly.
        let sneaky = cmd(
            models::SET_IMAGE,
            Some((id.clone(), 1)),
            json!({"sha256": "a".repeat(64), "media_type": "image/png"}),
        );
        assert_eq!(
            h.execute(sneaky).expect_err("host only").code,
            ErrorCode::AuthDenied
        );
        // Oversized and non-pictures are refused; a real PNG is stored and served back.
        let big = d.path().join("big.png");
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.resize(MAX_LABEL_IMAGE as usize + 1, 0);
        std::fs::write(&big, &b).expect("w");
        assert!(h
            .set_label_image(&id, &big)
            .expect_err("big")
            .summary
            .contains("under 1 MB"));
        let svg = d.path().join("evil.png");
        std::fs::write(
            &svg,
            b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>",
        )
        .expect("w");
        assert!(h
            .set_label_image(&id, &svg)
            .expect_err("svg")
            .summary
            .contains("PNG, JPEG or WebP"));
        let png = d.path().join("ok.png");
        std::fs::write(&png, b"\x89PNG\r\n\x1a\nIHDR....").expect("w");
        h.set_label_image(&id, &png).expect("png");
        let url = h.query("model.label_image", &json!({"model_id": id})).expect("q");
        assert_eq!(
            url,
            json!(format!(
                "data:image/png;base64,{}",
                base64(b"\x89PNG\r\n\x1a\nIHDR....")
            ))
        );
        // A picture changed on disk afterwards is not shown.
        let sha = h.query("models.list", &Value::Null).expect("list")[0]["appearance"]["image_sha256"]
            .as_str()
            .expect("sha")
            .to_string();
        std::fs::write(
            d.path().join("model-labels").join(&sha),
            b"\x89PNG\r\n\x1a\nswapped",
        )
        .expect("w");
        assert!(h.query("model.label_image", &json!({"model_id": id})).is_err());
    }

    #[test]
    fn a_reference_is_previewed_as_typed_and_a_file_is_asked_what_it_says() {
        let (_d, h) = host();
        let p = h
            .query(
                "reference.preview",
                &json!({"style": "apa7", "kind": "book", "fields": {"title": "Machines and blame",
                    "authors": [{"family": "Abbott", "given": "Bea"}], "issued": "2019"}}),
            )
            .expect("preview");
        assert_eq!(p["text"], json!("Abbott, B. (2019). Machines and blame."));
        assert_eq!(p["in_text"], json!("(Abbott, 2019)"));
        assert_eq!(p["required_missing"], json!(["publisher"]));
        let bad = h
            .query(
                "reference.preview",
                &json!({"style": "mla9", "kind": "book", "fields": {"doi": "not a doi"}}),
            )
            .expect("preview");
        assert!(bad["problem"].as_str().expect("problem").contains("DOI"));
        assert!(h
            .query("reference.preview", &json!({"kind": "scroll", "fields": {}}))
            .is_err());
        // Detection needs an open project and a real file of it.
        assert!(h
            .query(
                "source.detect",
                &json!({"asset_id": Id::<kinds::SourceAsset>::new().to_string()})
            )
            .is_err());
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let e = h
            .query(
                "source.detect",
                &json!({"asset_id": Id::<kinds::SourceAsset>::new().to_string()}),
            )
            .expect_err("no such file");
        assert_eq!(e.code, ErrorCode::NotFoundRecord);
    }

    #[test]
    fn citations_are_checked_listed_and_a_paper_exports_once_the_editor_has_one() {
        let (_d, h) = host();
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let (src, _) = h
            .execute(in_project(
                command(
                    "source.create",
                    json!({"kind": "book", "fields": {"title": "Machines and blame",
                        "authors": [{"family": "Abbott", "given": "Bea"}], "issued": "2019", "publisher": "Harbor Press"}}),
                    None,
                    3,
                ),
                &id,
            ))
            .expect("source");
        let src = src["id"].as_str().expect("id").to_string();

        let refs = h
            .query("references.list", &json!({"style": "apa7"}))
            .expect("refs");
        assert_eq!(
            refs[0]["text"],
            json!("Abbott, B. (2019). Machines and blame. Harbor Press.")
        );
        assert_eq!(
            refs[0]["runs"][1],
            json!({"text": "Machines and blame", "italic": true})
        );
        assert!(h
            .query("references.list", &json!({"style": "chicago99"}))
            .is_err());
        let check = h
            .query("citations.check", &json!({"style": "mla9"}))
            .expect("check");
        assert_eq!(check["findings"][0]["kind"], json!("never_cited"));
        let report = h
            .query(
                "citations.report",
                &json!({"format": "markdown", "title": "Essay"}),
            )
            .expect("report");
        assert!(report["text"]
            .as_str()
            .expect("text")
            .starts_with("# Citation check: Essay"));

        // Before the editor has made the document, exporting says so plainly.
        let e = h
            .export_document("doc_1", export::Format::Pdf)
            .expect_err("no document");
        assert!(e.summary.starts_with("No document yet"), "{}", e.summary);

        // The paper, written through the editor's own commands.
        let (made, _) = h
            .execute(in_project(
                command(
                    "document.create",
                    json!({"name": "Essay", "settings": {"style": "apa7", "title": "Essay", "author": "Mara Jensen"}}),
                    None,
                    4,
                ),
                &id,
            ))
            .expect("document");
        let doc = made["summary"]["id"].as_str().expect("id").to_string();
        let rev = made["summary"]["revision"].as_u64().expect("revision");
        let body = json!({"type": "doc", "content": [{"type": "paragraph",
            "attrs": {"segmentId": csm::Id::<csm::kinds::Segment>::new().to_string()}, "content": [
            {"type": "text", "text": "Blame follows design "},
            {"type": "citation", "attrs": {"citationId": csm::Id::<csm::kinds::Citation>::new().to_string(),
                "claimId": null, "evidenceIds": [], "sourceIds": [src], "locator": "12"}}]}]});
        h.execute(in_project(
            command("document.save", json!({"body": body}), Some((&doc, Some(rev))), 5),
            &id,
        ))
        .expect("save");
        let (name, txt) = h.export_document(&doc, export::Format::Text).expect("text");
        assert_eq!(name, "Essay");
        let txt = String::from_utf8(txt).expect("utf8");
        assert!(
            txt.contains("Blame follows design (Abbott, 2019, p. 12)"),
            "{txt}"
        );
        assert!(txt.contains("Abbott, B. (2019). Machines and blame. Harbor Press."));
        let d = tempfile::tempdir().expect("tmp");
        let out = d.path().join("essay.docx");
        let n = h
            .export_document_to(&doc, export::Format::Docx, &out)
            .expect("docx");
        let bytes = std::fs::read(&out).expect("written");
        assert_eq!(bytes.len() as u64, n);
        assert!(export::read_stored(&bytes)
            .expect("zip")
            .iter()
            .any(|(k, _)| k == "word/document.xml"));
        let check = h.query("citations.check", &json!({})).expect("check");
        assert_eq!(check["units"][0]["origin"], json!("document"));
        assert_eq!(check["units"][0]["in_text"], json!("(Abbott, 2019, p. 12)"));
    }
    #[test]
    fn a_paper_exports_with_its_comments_only_when_asked() {
        let (_d, h) = host();
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let (made, _) = h
            .execute(in_project(
                command("document.create", json!({"name": "Essay"}), None, 3),
                &id,
            ))
            .expect("document");
        let doc = made["summary"]["id"].as_str().expect("id").to_string();
        let rev = made["summary"]["revision"].as_u64().expect("revision");
        let seg = csm::Id::<csm::kinds::Segment>::new().to_string();
        let body = json!({"type": "doc", "content": [{"type": "paragraph", "attrs": {"segmentId": seg},
            "content": [{"type": "text", "text": "Renewable energy matters."}]}]});
        let (saved, _) = h
            .execute(in_project(
                command("document.save", json!({"body": body}), Some((&doc, Some(rev))), 4),
                &id,
            ))
            .expect("save");
        let rev = saved["summary"]["revision"].as_u64().expect("revision");
        let (c, _) = h
            .execute(in_project(
                command(
                    "comment.add",
                    json!({"document_id": doc, "revision": rev, "segment_id": seg, "start": 0, "end": 16,
                        "text": "Cite a source.", "kind": "must_fix"}),
                    None,
                    5,
                ),
                &id,
            ))
            .expect("comment");
        assert_eq!(c["mine"], json!(true), "the window's person wrote it");
        let listed = h
            .query("comments.list", &json!({"document_id": doc}))
            .expect("list");
        assert_eq!(listed[0]["mine"], json!(true));
        assert!(
            listed[0]["person_id"].is_string(),
            "named by this computer's person"
        );

        let d = tempfile::tempdir().expect("tmp");
        let clean = d.path().join("clean.docx");
        h.export_document_to(&doc, export::Format::Docx, &clean)
            .expect("clean");
        let parts = export::read_stored(&std::fs::read(&clean).expect("read")).expect("zip");
        assert!(
            !parts.iter().any(|(k, _)| k == "word/comments.xml"),
            "clean without the option"
        );
        let with = d.path().join("with.docx");
        h.export_document_to_with(&doc, export::Format::Docx, &with, Some("kind"))
            .expect("with");
        let parts = export::read_stored(&std::fs::read(&with).expect("read")).expect("zip");
        let xml = |n: &str| {
            String::from_utf8(parts.iter().find(|(k, _)| k == n).expect(n).1.clone()).expect("utf8")
        };
        let comments = xml("word/comments.xml");
        assert!(
            comments.contains("Must fix: ") && comments.contains("Cite a source."),
            "{comments}"
        );
        let document = xml("word/document.xml");
        let s = document.find("<w:commentRangeStart w:id=\"0\"/>").expect("start");
        let e = document.find("<w:commentRangeEnd w:id=\"0\"/>").expect("end");
        assert!(document[s..e].contains("Renewable energy") && !document[s..e].contains("matters"));
        let (_, pdf) = h
            .export_document_with(&doc, export::Format::Pdf, Some("author"))
            .expect("pdf");
        let (_, plain) = h.export_document(&doc, export::Format::Pdf).expect("pdf");
        assert!(pdf.len() > plain.len(), "the PDF carries the margin");
        // Both exports are recorded; the paper did not change.
        let after = h
            .query("document.get", &json!({"document_id": doc}))
            .expect("get");
        assert_eq!(after["summary"]["revision"].as_u64(), Some(rev));
        // The window's palette slots for the same keys (ui/src/app/comments/stack.test.ts).
        assert_eq!(author_colour("owner"), AUTHOR_COLOURS[4]);
        assert_eq!(author_colour("assistant"), AUTHOR_COLOURS[7]);
    }
    #[test]
    fn the_assistant_answers_from_your_sources_and_folio_checks_and_records_it() {
        let d = tempfile::tempdir().expect("tempdir");
        let good = json!({ "statements": [{ "text": "The samples were taken at dawn.", "label": "documented",
            "passages": [1], "quote": "The river sediment samples were taken at dawn." }],
            "not_found": false, "suggestion": "" });
        let made_up = json!({ "statements": [{ "text": "The samples were taken at noon.", "label": "documented",
            "passages": [1], "quote": "samples were taken at noon" }, { "text": "Another file says so.",
            "label": "documented", "passages": [7], "quote": "" }], "not_found": false, "suggestion": "" });
        // Replies are taken from the end.
        let scripted = backends::Scripted {
            model: "scripted-1b".into(),
            reply: Mutex::new(vec![made_up.to_string(), good.to_string()]),
        };
        let h = CoreHost::open(&DataDirs::under(d.path()))
            .expect("open")
            .with_assistant_backend(Arc::new(scripted));
        h.start_background(Arc::new(|| {}), inproc_extractor())
            .expect("background");
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Field"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let file = d.path().join("field-notes.md");
        std::fs::write(
            &file,
            "# Field notes\n\nThe river sediment samples were taken at dawn.",
        )
        .expect("w");
        h.import_paths(vec![file]).expect("import");
        settle(&h);

        // The window can neither forge a model's identity nor its answer.
        for t in [
            assistant::SESSION_START,
            assistant::EXCHANGE_RECORD,
            assistant::VISION_RECORD,
        ] {
            let e = h
                .execute(in_project(command(t, json!({}), None, 3), &id))
                .expect_err("host-only");
            assert_eq!(e.code, ErrorCode::AuthDenied);
        }
        let (s, ev) = h
            .execute(in_project(
                command(ASSIST_START, json!({ "mode": "research" }), None, 4),
                &id,
            ))
            .expect("start");
        assert_eq!(s["model"]["model"], json!("scripted-1b"));
        assert!(ev.iter().any(|e| e.event.event_type == "ai.session.started"));
        let sid = s["id"].as_str().expect("sid").to_string();

        let ask = |q: &str, n: u8| {
            h.execute(in_project(
                command(
                    ASSIST_ASK,
                    json!({ "session_id": sid, "question": q, "scope": [] }),
                    None,
                    n,
                ),
                &id,
            ))
            .expect("asked")
        };
        let (a, ev) = ask("When were the sediment samples taken?", 5);
        assert!(ev.iter().any(|e| e.event.event_type == "ai.exchange.recorded"));
        assert_eq!(a["answer"]["statements"][0]["supported"], json!(true));
        assert_eq!(a["answer"]["statements"][0]["quote_found"], json!(true));
        assert_eq!(a["answer"]["not_found"], json!(false));
        let (b, _) = ask("Were the sediment samples taken at noon?", 6);
        assert_eq!(b["answer"]["statements"][0]["quote_found"], json!(false));
        assert_eq!(b["answer"]["statements"][1]["supported"], json!(false));
        assert_eq!(b["answer"]["not_found"], json!(true));

        let sessions = h.query("ai.sessions", &Value::Null).expect("sessions");
        let m = &sessions[0]["messages"];
        assert_eq!(m.as_array().expect("m").len(), 4);
        assert_eq!(
            m[1]["context"][0]["text"],
            json!("The river sediment samples were taken at dawn.")
        );
        assert_eq!(
            sessions[0]["completion_tokens"],
            Value::Null,
            "not reported stays not reported"
        );

        // Inside the session the assistant may propose, and only propose.
        let sid: Id<kinds::AiSession> = sid.parse().expect("sid");
        let asset = h.query("assets.list", &Value::Null).expect("a")[0]["id"].clone();
        let mut propose = CommandEnvelope::new(
            research::EVIDENCE_PROPOSE,
            Some(id.parse().expect("pid")),
            json!({ "asset_id": asset, "kind": "quote", "text": "samples were taken at dawn" }),
        );
        let (v, _) = h.run_as_assistant(sid, &propose).expect("proposed");
        assert_eq!(v["quote_check"], json!("found"));
        let no = CommandEnvelope::new("project.delete", None, json!({}));
        assert_eq!(
            h.run_as_assistant(sid, &no).expect_err("decide").code,
            ErrorCode::AuthDenied
        );
        propose.command_id = CommandEnvelope::new("x", None, json!({})).command_id;
        assert_eq!(
            h.run_as_assistant(Id::new(), &propose)
                .expect_err("no session")
                .code,
            ErrorCode::NotFoundRecord
        );
    }

    #[test]
    fn learning_connections_review_and_knowledge_map_are_queries_and_suggestions_need_a_session() {
        let (_d, h) = host();
        assert!(
            h.query("learning.review", &Value::Null).is_err(),
            "no project open"
        );
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Learning"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let (c, _) = h
            .execute(in_project(
                command(
                    "learning.concept.add",
                    json!({"term": "accountability", "definition": "Answering for a decision."}),
                    None,
                    3,
                ),
                &id,
            ))
            .expect("concept");
        let concept = c["id"].as_str().expect("id").to_string();
        let before = h.query("record.verify", &Value::Null).expect("verify")["events"].clone();
        let km = h.query("maps.knowledge", &Value::Null).expect("knowledge map");
        assert_eq!(km["nodes"][0]["id"], json!(concept));
        assert_eq!(km["nodes"][0]["kind"], json!("concept"));
        let r = h.query("learning.review", &Value::Null).expect("review");
        assert_eq!(r["sections"][1]["topic"], json!("concepts"));
        assert_eq!(r["shared_in_reports"], json!(false));
        let cx = h
            .query("learning.connections", &Value::Null)
            .expect("connections");
        assert_eq!(cx["sources_read"], json!(0));
        assert_eq!(
            h.query("record.verify", &Value::Null).expect("verify")["events"],
            before,
            "reading writes nothing"
        );
        // Suggesting a connection needs an open assistant session; the window cannot suggest.
        let e = h
            .execute(in_project(
                command(
                    ASSIST_CONNECTIONS,
                    json!({"session_id": Id::<kinds::AiSession>::new(), "message_id": "msg_x", "statements": [0]}),
                    None,
                    4,
                ),
                &id,
            ))
            .expect("asked")
            .0;
        assert_eq!(e["proposed"], json!([]));
        assert_eq!(e["refused"][0]["statement"], json!(0));
        assert!(h
            .execute(in_project(
                command(
                    "learning.connection.propose",
                    json!({"message_id": "m", "statement": 0}),
                    None,
                    5
                ),
                &id,
            ))
            .is_err());
        // Links between concepts: the same — asked for by the student, run as the assistant of
        // an open session (refused here: no such session), never sent by the window itself.
        let e = h
            .execute(in_project(
                command(
                    ASSIST_CONCEPT_LINKS,
                    json!({"session_id": Id::<kinds::AiSession>::new(), "message_id": "msg_x", "statements": [1]}),
                    None,
                    6,
                ),
                &id,
            ))
            .expect("asked")
            .0;
        assert_eq!(e["proposed"], json!([]));
        assert_eq!(e["refused"][0]["statement"], json!(1));
        assert!(h
            .execute(in_project(
                command(
                    "learning.link.propose",
                    json!({"message_id": "m", "statement": 0}),
                    None,
                    7
                ),
                &id,
            ))
            .is_err());
    }

    #[test]
    fn the_research_maps_are_read_only_queries_of_the_open_project() {
        let (_d, h) = host();
        assert!(h.query("maps.evidence", &Value::Null).is_err(), "no project open");
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Maps"}), None, 1))
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&id, None)), 2))
            .expect("open");
        let (src, _) = h
            .execute(in_project(
                command(
                    "source.create",
                    json!({"kind": "book", "fields": {"title": "Machines and blame"}}),
                    None,
                    3,
                ),
                &id,
            ))
            .expect("source");
        let src = src["id"].as_str().expect("id").to_string();
        let (claim, _) = h
            .execute(in_project(
                command(
                    "claim.create",
                    json!({"text": "Blame follows design.", "kind": "argument", "evidence": []}),
                    None,
                    4,
                ),
                &id,
            ))
            .expect("claim");
        let claim = claim["id"].as_str().expect("id").to_string();
        let before = h.query("record.verify", &Value::Null).expect("verify")["events"].clone();

        let ev = h.query("maps.evidence", &Value::Null).expect("evidence map");
        assert_eq!(ev["nodes"][0]["id"], json!(claim));
        assert_eq!(ev["nodes"][0]["kind"], json!("claim"));
        let arg = h.query("maps.argument", &Value::Null).expect("argument map");
        assert_eq!(arg["nodes"][0]["claim_kind"], json!("argument"));
        let sm = h.query("maps.sources", &Value::Null).expect("source map");
        assert_eq!(sm["nodes"][0]["id"], json!(src));
        assert_eq!(sm["nodes"][0]["flags"], json!(["not_cited"]));
        assert!(sm["notes"][0].as_str().expect("note").starts_with("No paper yet"));
        let tl = h
            .query("maps.timeline", &json!({"writing_limit": 10}))
            .expect("timeline");
        assert!(tl["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|i| i["lane"] == json!("sources") && i["record_id"] == json!(src)));
        assert_eq!(tl["truncated"], json!(false));
        // Reading a map writes nothing to the record.
        assert_eq!(
            h.query("record.verify", &Value::Null).expect("verify")["events"],
            before
        );
    }

    #[test]
    fn connection_tests_only_reach_this_computer() {
        let (_d, h) = host();
        for a in ["192.168.1.5:11434", "https://127.0.0.1:1234", "example.com:1234"] {
            let e = h
                .query(
                    "runtime.connections",
                    &json!({ "backend": "ollama", "address": a }),
                )
                .expect_err("refused");
            assert_eq!(e.code, ErrorCode::ValidationPayload, "{a}");
        }
        // Nothing listening on a free loopback port: answered, not reachable.
        let port = 9; // discard: nothing listens there on a test machine
        let r = h
            .query(
                "runtime.connections",
                &json!({ "backend": "lm_studio", "address": format!("127.0.0.1:{port}") }),
            )
            .expect("answered");
        assert_eq!(r["reachable"], json!(false));
        assert_eq!(
            h.query("models.roles", &Value::Null).expect("roles")["revision"],
            json!(0)
        );
    }
}

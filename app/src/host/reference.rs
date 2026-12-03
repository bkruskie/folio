//! The Reference panel on the host (ADR-0052): look-ups in the built-in dictionary and in
//! installed packs, installing packs chosen in the native file dialog (verified before they are
//! recorded), opening online look-ups in the student's own browser (recorded; refused under
//! strict isolation by the core), and keeping an entry as a citable source.
//!
//! Folio has no HTTP client: nothing here connects anywhere. Packs and encyclopedias are files
//! someone else made, so this process never parses them (ADR-0055): a dictionary pack is handed
//! to the limited extractor child, which verifies it and sends back its entries, and Folio writes
//! its own copy from them; a ZIM file is read where it is, by the child only: on install it
//! checks the file's own MD5 checksum and reads every title and each article's opening words,
//! from which Folio writes its own search index; an article is read by the child when opened.
//! Folio notices if the file changes size or moves, and the child's answer names the file's UUID.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use csm::{
    ArticleSearch, ArticleTextSearch, ArticleView, CiteEntry, CommandEnvelope, ErrorCode, ErrorEnvelope,
    EventDelivery, PackKind, PackLookup, PackView, PacksOverview, ThesaurusRequest,
};
use domain::{assets, reference as records, research, settings};
use reference::pack::{self, DictPack};
use reference::zim;
use reference::zimindex::ZimIndexDb;

use super::{internal, no_project, stopped, CoreHost};

/// The background job that indexes an encyclopedia's whole articles, batch by batch, in the
/// extractor child (ADR-0063): resumable (each batch records where the next starts),
/// cancelable between batches, and stopped at [`reference::zimindex::MAX_FULLTEXT_CHARS`].
pub fn fulltext_jobs(
    child: impl Fn() -> Result<crate::extract::Child, String> + Send + Sync + 'static,
) -> Vec<(&'static str, domain::scheduler::Job)> {
    let job = move |ctx: &domain::scheduler::JobCtx<'_>,
                    input: &Value|
          -> Result<Value, domain::scheduler::JobFailure> {
        use domain::scheduler::JobFailure;
        let fail = |m: &str| JobFailure::Failed(m.to_string());
        let id = input["pack_id"].as_str().unwrap_or("").to_string();
        if !valid_pack_id(&id) {
            return Err(fail("Which encyclopedia?"));
        }
        let (v, file) = records::installed(ctx.app())
            .map_err(|_| fail("Could not read the packs."))?
            .into_iter()
            .find(|(v, _)| v.id == id)
            .ok_or_else(|| fail("That pack is not installed."))?;
        if let Some(p) = CoreHost::pack_problem(&v, &file) {
            return Err(JobFailure::Failed(p));
        }
        let at = ctx
            .data_root()
            .join("reference")
            .join("index")
            .join(format!("{id}.sqlite"));
        let open = || ZimIndexDb::open(&at).map_err(JobFailure::Failed);
        let child = child().map_err(JobFailure::Failed)?;
        let mut status = if at.is_file() {
            open()?.fulltext()
        } else {
            Default::default()
        };
        if !status.layout {
            // An index made by an older Folio stores articles in another order: made again
            // first (the child reads the file as on install).
            let f = std::fs::File::open(&file).map_err(|_| fail("Folio could not open that file."))?;
            let ix = child.zim_index(f, false).map_err(JobFailure::Failed)?;
            if let Ok(mut z) = zims().lock() {
                z.remove(&id);
            }
            if let Some(dir) = at.parent() {
                std::fs::create_dir_all(dir).map_err(|_| fail("Could not prepare Folio's index folder."))?;
            }
            ZimIndexDb::write(&at, &ix).map_err(JobFailure::Failed)?;
            status = open()?.fulltext();
        }
        if status.state == "complete" {
            return Ok(json!({ "state": "complete", "done": status.done, "total": status.total }));
        }
        let mut from = status.done;
        let mut chars = status.chars;
        loop {
            if let Err(e) = ctx.progress(from, (status.total > 0).then_some(status.total)) {
                let _ = ZimIndexDb::mark_stopped(&at);
                return Err(e);
            }
            let f = std::fs::File::open(&file).map_err(|_| fail("Folio could not open that file."))?;
            let batch = child.zim_texts(f, from).map_err(JobFailure::Failed)?;
            let capped = chars + batch.chars >= reference::zimindex::MAX_FULLTEXT_CHARS;
            let stopped = ctx.cancel_requested();
            status = ZimIndexDb::add_batch(&at, &batch, capped, stopped).map_err(JobFailure::Failed)?;
            ctx.changed();
            from = status.done;
            chars = status.chars;
            if stopped {
                return Err(JobFailure::Cancelled);
            }
            if batch.next.is_none() || capped {
                let _ = ctx.progress(status.total, Some(status.total));
                return Ok(json!({ "state": status.state, "done": status.done, "total": status.total }));
            }
        }
    };
    vec![(
        domain::find::ZIM_FULLTEXT_TASK,
        Arc::new(job) as domain::scheduler::Job,
    )]
}

/// Host action: keep an entry as a source (`{ entry: CiteEntry }`). Runs off the window's thread.
pub const CITE: &str = "reference.cite";
const EXTRACT_WAIT: Duration = Duration::from_secs(60);

fn bad(why: impl Into<String>) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "reference")
}

fn not_found(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::NotFoundRecord, why, "reference")
}

/// Folio's own indexes of installed ZIM files, by pack id.
fn zims() -> &'static Mutex<HashMap<String, Arc<ZimIndexDb>>> {
    static Z: OnceLock<Mutex<HashMap<String, Arc<ZimIndexDb>>>> = OnceLock::new();
    Z.get_or_init(|| Mutex::new(HashMap::new()))
}

fn child() -> Result<crate::extract::Child, ErrorEnvelope> {
    super::glass::child().map_err(|e| internal(&e))
}

fn today() -> String {
    domain::capture::utc_date(csm::now_ms())
}

/// Open the system's browser on an address Folio built (never one from the window).
fn open_in_browser(url: &str) -> Result<(), ErrorEnvelope> {
    if !url.starts_with("https://") {
        return Err(bad("Folio only opens secure (https) addresses."));
    }
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| internal(&format!("Could not open your browser: {e}")))
}

impl CoreHost {
    fn packs_dir(&self) -> PathBuf {
        self.dirs.data.join("reference").join("packs")
    }

    fn index_path(&self, id: &str) -> PathBuf {
        self.dirs
            .data
            .join("reference")
            .join("index")
            .join(format!("{id}.sqlite"))
    }

    /// Open every installed pack (Folio starts; a pack is installed or removed).
    pub fn reference_load(&self) {
        let list = match self.core.lock() {
            Ok(core) => records::installed(core.app_db().conn()).unwrap_or_default(),
            Err(_) => return,
        };
        let mut reg = pack::registry()
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        reg.clear();
        for (v, file) in list {
            if v.kind == PackKind::Dictionary {
                match DictPack::open(Path::new(&file), &v.fingerprint) {
                    Ok(p) => {
                        reg.insert(v.id.clone(), Arc::new(p));
                    }
                    Err(e) => tracing::warn!(pack = %v.id, error = %e, "dictionary pack not opened"),
                }
            }
        }
        if let Ok(mut z) = zims().lock() {
            z.clear();
        }
    }

    fn pack_row(&self, id: &str) -> Result<(PackView, String), ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        records::installed(core.app_db().conn())
            .map_err(|_| internal("Could not read the packs."))?
            .into_iter()
            .find(|(v, _)| v.id == id)
            .ok_or_else(|| not_found("That pack is not installed."))
    }

    /// Whether an installed pack's file is still as it was installed (cheap checks).
    fn pack_problem(v: &PackView, file: &str) -> Option<String> {
        let meta = std::fs::metadata(file).ok();
        match meta {
            None => Some("Its file is missing (moved or deleted). Install it again.".into()),
            Some(m) if v.kind == PackKind::Encyclopedia && m.len() != v.size_bytes => {
                Some("Its file changed since it was installed. Install it again.".into())
            }
            _ => None,
        }
    }

    /// An installed encyclopedia: its record, its file and Folio's index of it. An index that
    /// is missing (installed before Folio kept one) is built now, in the child.
    fn zim_for(&self, id: &str) -> Result<(PackView, String, Arc<ZimIndexDb>), ErrorEnvelope> {
        let (v, file) = self.pack_row(id)?;
        if v.kind != PackKind::Encyclopedia {
            return Err(bad("That pack is not an encyclopedia."));
        }
        if let Some(p) = Self::pack_problem(&v, &file) {
            return Err(bad(p));
        }
        let mut z = zims().lock().map_err(|_| stopped())?;
        if let Some(open) = z.get(id) {
            return Ok((v, file, open.clone()));
        }
        let at = self.index_path(id);
        if !at.is_file() {
            let f = std::fs::File::open(&file).map_err(|_| bad("Folio could not open that file."))?;
            let ix = child()?.zim_index(f, false).map_err(bad)?;
            self.write_index(&at, &ix)?;
        }
        let open = Arc::new(ZimIndexDb::open(&at).map_err(bad)?);
        if open.uuid() != v.fingerprint.split(':').next().unwrap_or("") {
            return Err(bad(
                "That file is not the one installed under this name. Install it again.",
            ));
        }
        z.insert(id.to_string(), open.clone());
        Ok((v, file, open))
    }

    fn write_index(&self, at: &Path, ix: &zim::ZimIndex) -> Result<(), ErrorEnvelope> {
        if let Some(dir) = at.parent() {
            std::fs::create_dir_all(dir).map_err(|_| internal("Could not prepare Folio's index folder."))?;
        }
        ZimIndexDb::write(at, ix).map_err(|e| internal(&e))
    }

    /// One article, read from the file by the child.
    fn article(&self, id: &str, path: &str) -> Result<(ArticleView, Arc<ZimIndexDb>), ErrorEnvelope> {
        let (v, file, ix) = self.zim_for(id)?;
        if path.is_empty() || path.len() > 1_000 {
            return Err(bad("Which article?"));
        }
        let f = std::fs::File::open(&file).map_err(|_| bad("Folio could not open that file."))?;
        let a = child()?.zim_article(f, path).map_err(bad)?;
        if a.uuid != ix.uuid() {
            return Err(bad(
                "That file is not the one installed under this name. Install it again.",
            ));
        }
        let meta = ix.metadata();
        let view = ArticleView {
            pack: v,
            url: zim::article_url(&meta, &a.path),
            title: a.title,
            path: a.path,
            redirected_from: a.redirected_from,
            sections: a.sections,
            snapshot_date: meta.get("Date").cloned(),
            revision: (a.revision > 0).then(|| a.revision.to_string()),
            truncated: a.truncated,
        };
        Ok((view, ix))
    }

    pub(super) fn reference_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        let enc = |v: Result<Value, serde_json::Error>| v.map_err(|_| internal("encode"));
        Some(match name {
            "reference.define" => {
                let q = args["query"].as_str().unwrap_or("");
                enc(serde_json::to_value(reference::define(q)))
            }
            "reference.thesaurus" => {
                match serde_json::from_value::<ThesaurusRequest>(args["request"].clone()) {
                    Ok(r) => enc(serde_json::to_value(reference::thesaurus(&r))),
                    Err(_) => Err(bad("Say which word of which passage.")),
                }
            }
            "reference.packs" => self.packs_overview(args["document_id"].as_str()),
            "reference.wordnet_licence" => Ok(json!({ "text": reference::WORDNET_LICENCE })),
            "reference.pack.lookup" => (|| {
                let id = args["pack_id"].as_str().unwrap_or("");
                let word = reference::online::clean_term(args["word"].as_str().unwrap_or("")).map_err(bad)?;
                let (v, file) = self.pack_row(id)?;
                if let Some(p) = Self::pack_problem(&v, &file) {
                    return Err(bad(p));
                }
                let p = pack::open_pack(id)
                    .ok_or_else(|| bad("That pack could not be opened. Install it again."))?;
                let entries = p.lookup(&word, 12);
                let url = (!entries.is_empty()).then(|| p.entry_url(&word)).flatten();
                enc(serde_json::to_value(PackLookup {
                    pack: v,
                    query: word,
                    entries,
                    url,
                }))
            })(),
            "reference.article.search" => (|| {
                let (v, _, z) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                let q = reference::online::clean_term(args["query"].as_str().unwrap_or("")).map_err(bad)?;
                let (hits, more) = z.search_titles(&q, 20);
                enc(serde_json::to_value(ArticleSearch {
                    pack: v,
                    query: q,
                    hits,
                    more,
                }))
            })(),
            "reference.article.fulltext" => (|| {
                let (v, _, z) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                let q = args["query"].as_str().unwrap_or("").trim();
                if q.is_empty() || q.chars().count() > 200 {
                    return Err(bad("Type the words to look for."));
                }
                let (hits, more) = z.search_text(q, 20);
                enc(serde_json::to_value(ArticleTextSearch {
                    pack: v,
                    query: q.to_string(),
                    hits,
                    more,
                    coverage: z.coverage(),
                }))
            })(),
            // A picture in an article, decoded in the child from the file itself (ADR-0063).
            "reference.article.picture" => (|| {
                let (_, file, ix) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                let path = args["path"].as_str().unwrap_or("");
                if path.is_empty() || path.len() > 1_000 {
                    return Err(bad("Which picture?"));
                }
                let max = args["max_px"].as_u64().unwrap_or(640).clamp(32, 1200) as u32;
                let f = std::fs::File::open(&file).map_err(|_| bad("Folio could not open that file."))?;
                let _ = ix;
                let (png, width, height) = child()?.zim_picture(f, path, max).map_err(bad)?;
                use base64::Engine;
                enc(serde_json::to_value(csm::ArticlePicture {
                    path: path.to_string(),
                    data_url: format!(
                        "data:image/png;base64,{}",
                        base64::engine::general_purpose::STANDARD.encode(png)
                    ),
                    width,
                    height,
                }))
            })(),
            "reference.pack.fulltext_status" => (|| {
                let (_, _, z) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                enc(serde_json::to_value(z.fulltext()).map(|mut v| {
                    v["coverage"] = json!(z.coverage());
                    v
                }))
            })(),
            "reference.article" => (|| {
                let (a, _) = self.article(
                    args["pack_id"].as_str().unwrap_or(""),
                    args["path"].as_str().unwrap_or(""),
                )?;
                enc(serde_json::to_value(a))
            })(),
            _ => return None,
        })
    }

    fn packs_overview(&self, document: Option<&str>) -> Result<Value, ErrorEnvelope> {
        let (list, strict, spelling) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let list = records::installed(core.app_db().conn())
                .map_err(|_| internal("Could not read the packs."))?;
            let strict = settings::network(core.app_db().conn())?.0;
            let spelling = match (document, core.project_db()) {
                (Some(d), Some(db)) => records::spelling_packs(db.conn(), d).unwrap_or_default(),
                _ => Vec::new(),
            };
            (list, strict, spelling)
        };
        let installed = list
            .into_iter()
            .map(|(mut v, file)| {
                v.problem = Self::pack_problem(&v, &file);
                v.spelling = spelling.contains(&v.id);
                v
            })
            .collect();
        serde_json::to_value(PacksOverview {
            installed,
            sources: reference::online::pack_sources(),
            online: reference::online::services(),
            strict_isolation: strict,
            built_in: reference::wordnet_work(),
        })
        .map_err(|_| internal("encode"))
    }

    pub(super) fn reference_command(
        &self,
        cmd: &CommandEnvelope,
    ) -> Option<Result<(Value, Vec<EventDelivery>), ErrorEnvelope>> {
        match cmd.command_type.as_str() {
            records::ONLINE_OPEN => Some((|| {
                // Recorded first (and refused under strict isolation), then opened.
                let (r, events) = self.run(cmd)?;
                let url = r["url"].as_str().unwrap_or_default().to_string();
                open_in_browser(&url)?;
                Ok((r, events))
            })()),
            records::PACK_REMOVE => Some((|| {
                let (r, events) = self.run(cmd)?;
                // Reload first so the removed pack's open handle is closed: Windows will not
                // delete a file that is still open.
                self.reference_load();
                // Only Folio's own copies are deleted; a ZIM file read in place is left alone, and
                // Folio's index of it goes.
                if let Some(f) = r["file"].as_str() {
                    let p = PathBuf::from(f);
                    if p.starts_with(self.packs_dir()) {
                        let _ = std::fs::remove_file(&p);
                    }
                }
                if let Some(id) = cmd.target.as_ref().map(|t| t.record_id.clone()) {
                    if valid_pack_id(&id) {
                        let _ = std::fs::remove_file(self.index_path(&id));
                    }
                }
                Ok((r, events))
            })()),
            CITE => Some(self.reference_cite(&cmd.payload)),
            _ => None,
        }
    }

    /// Verify a pack chosen in the native file dialog and record it. Dictionary packs are copied
    /// into Folio's folder first and the copy is verified; ZIM files are checked where they are.
    pub fn install_pack(&self, path: &Path) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let size = std::fs::metadata(path)
            .map_err(|_| bad("Folio could not read that file."))?
            .len();
        let (view, file) = if ext == "zim" {
            // Read by the child only: the file's own checksum, its metadata, every title and
            // each article's opening words. Folio writes its own index from the answer.
            let f = std::fs::File::open(path).map_err(|_| bad("Folio could not read that file."))?;
            let ix = child()?.zim_index(f, true).map_err(bad)?;
            let sum = ix
                .checksum
                .clone()
                .ok_or_else(|| bad("This ZIM file has no checksum to check it against."))?;
            if ix.uuid.len() != 32 || !ix.uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(bad("This ZIM file's identity could not be read."));
            }
            let meta: HashMap<String, String> = ix.metadata.clone().into_iter().collect();
            let (licence, licence_url) = zim::licence(&meta);
            let title = meta
                .get("Title")
                .cloned()
                .unwrap_or_else(|| name.trim_end_matches(".zim").to_string());
            let id = zim_id(meta.get("Name").map(String::as_str).unwrap_or(&title));
            let creator = meta.get("Creator").cloned();
            let publisher = meta.get("Publisher").cloned();
            let attribution = match (&creator, &publisher) {
                (Some(c), Some(p)) => format!("{title}: content by {c}, packaged by {p}"),
                (Some(c), None) => format!("{title}: content by {c}"),
                (None, Some(p)) => format!("{title}: packaged by {p}"),
                (None, None) => format!("{title} (no author named in the file)"),
            };
            // The index of the same id now open is closed before its file is replaced.
            if let Ok(mut z) = zims().lock() {
                z.remove(&id);
            }
            self.write_index(&self.index_path(&id), &ix)?;
            (
                PackView {
                    id,
                    kind: PackKind::Encyclopedia,
                    name: title,
                    version: meta.get("Date").cloned().unwrap_or_else(|| "undated".into()),
                    language: meta.get("Language").cloned(),
                    licence,
                    licence_url,
                    attribution,
                    publisher: creator,
                    source_url: meta.get("Source").cloned(),
                    data_date: meta.get("Date").cloned(),
                    entries: ix.articles,
                    // The file's identity (its UUID) and its own checksum.
                    fingerprint: format!("{}:{sum}", ix.uuid),
                    file_name: name.clone(),
                    size_bytes: size,
                    installed_at: csm::now_ms(),
                    spelling: false,
                    problem: None,
                },
                path.to_string_lossy().into_owned(),
            )
        } else {
            // Verified in the child; Folio writes its own copy from the verified entries and
            // never opens the student's file here.
            let f = std::fs::File::open(path).map_err(|_| bad("Folio could not read that file."))?;
            let verified = child()?.pack_verify(f).map_err(bad)?;
            let dir = self.packs_dir();
            std::fs::create_dir_all(&dir).map_err(|_| internal("Could not prepare Folio's packs folder."))?;
            let part = dir.join(format!("incoming-{}.part", csm::now_ms()));
            let m = match pack::write_verified(&part, &verified) {
                Ok(m) => m,
                Err(why) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(bad(why));
                }
            };
            drop(verified);
            let dest = dir.join(format!("{}.{}", m.id(), pack::EXTENSION));
            // The pack of that id now open in this process is closed before its file is replaced.
            if let Ok(mut reg) = pack::registry().write() {
                reg.remove(m.id());
            }
            std::fs::rename(&part, &dest).map_err(|_| {
                let _ = std::fs::remove_file(&part);
                internal("Could not place the pack.")
            })?;
            let get = |k: &str| m.get(k).map(str::to_string);
            (
                PackView {
                    id: m.id().to_string(),
                    kind: PackKind::Dictionary,
                    name: get("name").unwrap_or_default(),
                    version: get("version").unwrap_or_default(),
                    language: get("language"),
                    licence: get("licence").unwrap_or_default(),
                    licence_url: get("licence_url"),
                    attribution: get("attribution").unwrap_or_default(),
                    publisher: get("publisher"),
                    source_url: get("source_url"),
                    data_date: get("data_date"),
                    entries: m.entries(),
                    fingerprint: m.fingerprint.clone(),
                    file_name: name.clone(),
                    size_bytes: size,
                    installed_at: csm::now_ms(),
                    spelling: false,
                    problem: None,
                },
                dest.to_string_lossy().into_owned(),
            )
        };
        let r = self.run(&CommandEnvelope::new(
            records::PACK_INSTALL,
            None,
            json!({ "view": view, "file": file }),
        ));
        self.reference_load();
        r
    }

    /// Keep an entry as a source: a text copy imported like any file, then a source of the right
    /// kind with the details the data gives (from the file, unverified until the student checks).
    fn reference_cite(&self, payload: &Value) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let entry: CiteEntry =
            serde_json::from_value(payload["entry"].clone()).map_err(|_| bad("Say which entry to keep."))?;
        let project = self
            .core
            .lock()
            .map_err(|_| stopped())?
            .open_project_id()
            .ok_or_else(no_project)?;
        let day = today();
        let src = match &entry {
            CiteEntry::Dictionary { word } => {
                let w = reference::online::clean_term(word).map_err(bad)?;
                let d = reference::define(&w);
                reference::entries::dictionary(&d.entries, &w, &day)
                    .ok_or_else(|| not_found("The dictionary has no entry for that word."))?
            }
            CiteEntry::PackEntry { pack_id, word } => {
                let w = reference::online::clean_term(word).map_err(bad)?;
                let (v, _) = self.pack_row(pack_id)?;
                let p = pack::open_pack(pack_id).ok_or_else(|| bad("That pack could not be opened."))?;
                let found = p.lookup(&w, 12);
                let url = p.entry_url(&w);
                reference::entries::pack_entry(&v, &found, url.as_deref(), &day)
                    .ok_or_else(|| not_found("That pack has no entry for that word."))?
            }
            CiteEntry::Article { pack_id, path } => {
                let (a, ix) = self.article(pack_id, path)?;
                let meta = ix.metadata();
                let work = meta
                    .get("Creator")
                    .cloned()
                    .unwrap_or_else(|| a.pack.name.clone());
                reference::entries::article(
                    &a.pack,
                    &work,
                    None,
                    &a.title,
                    &a.sections,
                    a.url.as_deref(),
                    a.snapshot_date.as_deref(),
                    &day,
                )
            }
        };
        let dir = self.dirs.data.join("reference").join("kept");
        std::fs::create_dir_all(&dir).map_err(|_| internal("Could not prepare the entry."))?;
        let file = dir.join(&src.file_name);
        std::fs::write(&file, src.text.as_bytes()).map_err(|_| internal("Could not prepare the entry."))?;
        let sha = {
            use sha2::Digest;
            hex::encode(sha2::Sha256::digest(src.text.as_bytes()))
        };
        let mut events = Vec::new();
        let (_, ev) = self.import_paths(vec![file.clone()]).inspect_err(|_| {
            let _ = std::fs::remove_file(&file);
        })?;
        events.extend(ev);
        // Wait for the copy to be stored and read, so passages can be quoted from it at once.
        let waited = self.wait_for_copy(project, &sha, &mut events);
        // The import copied the file into the project; Folio's temporary copy goes.
        let _ = std::fs::remove_file(&file);
        let asset = waited?;
        let mut create = CommandEnvelope::new(
            research::SOURCE_CREATE,
            Some(project),
            json!({ "kind": src.kind.as_str(), "asset_id": asset.id }),
        );
        create.target = None;
        let (s, ev) = self.run(&create)?;
        events.extend(ev);
        let sid = s["id"]
            .as_str()
            .ok_or_else(|| internal("The source was not created."))?
            .to_string();
        let revision = s["revision"].as_u64().unwrap_or(1);
        let mut detected = CommandEnvelope::new(
            research::SOURCE_DETECTED,
            Some(project),
            json!({ "origin": "file", "fields": src.fields }),
        );
        detected.target = Some(csm::Target {
            record_id: sid.clone(),
            expected_revision: Some(csm::Revision(revision)),
        });
        let (s, ev) = self.run_system(&detected)?;
        events.extend(ev);
        Ok((json!({ "source": s, "asset_id": asset.id }), events))
    }
}

impl CoreHost {
    /// Wait until the imported copy (by its SHA-256) is stored and its text read.
    fn wait_for_copy(
        &self,
        project: csm::Id<csm::kinds::Project>,
        sha: &str,
        events: &mut Vec<EventDelivery>,
    ) -> Result<csm::AssetSummary, ErrorEnvelope> {
        let deadline = Instant::now() + EXTRACT_WAIT;
        loop {
            let found = {
                let core = self.core.lock().map_err(|_| stopped())?;
                if core.open_project_id() != Some(project) {
                    return Err(bad("The project was closed while the entry was being kept."));
                }
                let db = core.project_db().ok_or_else(no_project)?;
                assets::list(db.conn())
                    .map_err(|_| internal("Could not read the sources."))?
                    .into_iter()
                    .find(|a| a.sha256 == sha)
            };
            match found {
                Some(a)
                    if !matches!(
                        a.extraction,
                        csm::ExtractionState::Pending | csm::ExtractionState::Running
                    ) || Instant::now() > deadline =>
                {
                    return Ok(a)
                }
                None if Instant::now() > deadline => {
                    return Err(internal("The entry was not stored. Nothing else was changed."))
                }
                _ => {
                    self.poke();
                    events.extend(self.drain());
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
    }
}

/// A stable pack id for a ZIM file from its name ("wikipedia_en_all_maxi" → "zim-wikipedia-en-all-maxi").
fn zim_id(name: &str) -> String {
    let mut id: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    while id.contains("--") {
        id = id.replace("--", "-");
    }
    let id = id.trim_matches('-');
    let id: String = format!("zim-{id}").chars().take(64).collect();
    id.trim_end_matches('-').to_string()
}

/// A pack id Folio made (letters, digits, dashes and dots), safe as a file name.
fn valid_pack_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && !id.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::super::{CoreHost, DataDirs};
    use super::*;

    fn host() -> (tempfile::TempDir, CoreHost) {
        let dir = tempfile::tempdir().expect("dir");
        let h = CoreHost::open(&DataDirs::under(dir.path())).expect("host");
        (dir, h)
    }

    fn cmd(t: &str, payload: Value, project: Option<&str>) -> Value {
        serde_json::to_value(CommandEnvelope::new(
            t,
            project.and_then(|p| p.parse().ok()),
            payload,
        ))
        .expect("envelope")
    }

    #[test]
    fn the_window_cannot_install_a_pack_or_name_a_file() {
        let (_d, h) = host();
        let e = h
            .execute(cmd(
                records::PACK_INSTALL,
                json!({ "view": {}, "file": "/etc/passwd" }),
                None,
            ))
            .expect_err("host only");
        assert_eq!(e.code, ErrorCode::AuthDenied);
    }

    #[test]
    fn online_look_ups_are_refused_while_strict_isolation_is_on() {
        let (_d, h) = host();
        let e = h
            .execute(cmd(
                records::ONLINE_OPEN,
                json!({ "service": "urban_dictionary", "term": "rizz" }),
                None,
            ))
            .expect_err("refused");
        assert!(e.summary.contains("Strict network isolation"), "{}", e.summary);
    }

    #[test]
    fn the_dictionary_and_thesaurus_answer_queries() {
        let (_d, h) = host();
        let d = h
            .query("reference.define", &json!({ "query": "dog" }))
            .expect("define");
        assert_eq!(d["work"]["name"], "WordNet");
        let t = h
            .query(
                "reference.thesaurus",
                &json!({ "request": { "passage": "Smith calls it \u{201C}huge\u{201D}.", "start": 16, "end": 20 } }),
            )
            .expect("thesaurus");
        assert_eq!(t["quoted"], true);
        assert!(t["refusal"].as_str().expect("refused").contains("quotation"));
    }

    #[test]
    fn a_dictionary_entry_is_kept_as_a_citable_source_whose_words_can_be_quoted() {
        let (_d, h) = host();
        let ex: domain::assets::Extractor = Arc::new(|path: &Path, media: &str| {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (text, segs) = extractor::extract(media, &bytes)?;
            Ok(domain::assets::Extracted {
                text,
                segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                ..Default::default()
            })
        });
        h.start_background(Arc::new(|| {}), ex).expect("bg");
        let (p, _) = h
            .execute(cmd("project.create", json!({ "name": "Paper" }), None))
            .expect("create");
        let mut open = cmd("project.open", json!({}), None);
        open["target"] = json!({ "record_id": p["id"], "expected_revision": null });
        h.execute(open).expect("open");
        let pid = p["id"].as_str().expect("id").to_string();
        let (r, _) = h
            .execute(cmd(
                CITE,
                json!({ "entry": { "type": "dictionary", "word": "corpora" } }),
                None,
            ))
            .expect("kept");
        let s = &r["source"];
        assert_eq!(s["kind"], "dictionary_entry");
        assert_eq!(s["fields"]["title"], "corpus");
        assert_eq!(s["fields"]["container_title"], "WordNet");
        assert_eq!(s["fields"]["edition"], "3.1");
        assert!(s["field_states"]
            .as_array()
            .expect("states")
            .iter()
            .all(|f| f["origin"] == "file" && f["verified"] == false));
        assert_eq!(s["missing"].as_array().map(Vec::len), Some(0));
        // The kept text holds the definition, so a passage can be taken from it word for word.
        let text = h
            .query("asset.text", &json!({ "asset_id": r["asset_id"] }))
            .expect("text");
        let full = text["text"].as_str().expect("text");
        let phrase = "a collection of writings";
        let at = full.find(phrase).expect("the definition is in the kept copy");
        let start = full[..at].chars().count() as u32;
        let (e, _) = h
            .execute(cmd(
                research::EVIDENCE_CAPTURE,
                json!({ "asset_id": r["asset_id"], "kind": "quote", "char_start": start,
                    "char_end": start + phrase.chars().count() as u32 }),
                Some(&pid),
            ))
            .expect("quoted as evidence");
        assert_eq!(e["text"], phrase);
        // Its reference in APA 7.
        let refs = h
            .query("references.list", &json!({ "style": "apa7" }))
            .expect("refs")
            .to_string();
        assert!(
            refs.contains("In WordNet (Version 3.1). Princeton University."),
            "{refs}"
        );
    }

    #[test]
    fn zim_ids_are_safe() {
        assert_eq!(zim_id("wikipedia_en_all_maxi"), "zim-wikipedia-en-all-maxi");
        assert_eq!(zim_id("Wikipedia (English)!"), "zim-wikipedia-english");
    }
}

//! The Reference panel on the host (ADR-0052): look-ups in the built-in dictionary and in
//! installed packs, installing packs chosen in the native file dialog (verified before they are
//! recorded), opening online look-ups in the student's own browser (recorded; refused under
//! strict isolation by the core), and keeping an entry as a citable source.
//!
//! Folio has no HTTP client: nothing here connects anywhere. A dictionary pack is copied into
//! Folio's data folder and verified there (so the checked copy is the one read); a ZIM file is
//! read where it is, after its own MD5 checksum is checked, and Folio notices if it changes size
//! or moves.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use csm::{
    ArticleSearch, ArticleView, CiteEntry, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery,
    PackKind, PackLookup, PackView, PacksOverview, ThesaurusRequest,
};
use domain::{assets, reference as records, research, settings};
use reference::pack::{self, DictPack};
use reference::zim::{self, Zim};

use super::{internal, no_project, stopped, CoreHost};

/// Host action: keep an entry as a source (`{ entry: CiteEntry }`). Runs off the window's thread.
pub const CITE: &str = "reference.cite";
const EXTRACT_WAIT: Duration = Duration::from_secs(60);

fn bad(why: impl Into<String>) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "reference")
}

fn not_found(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::NotFoundRecord, why, "reference")
}

/// Open ZIM files, by pack id.
fn zims() -> &'static Mutex<HashMap<String, Arc<Zim>>> {
    static Z: OnceLock<Mutex<HashMap<String, Arc<Zim>>>> = OnceLock::new();
    Z.get_or_init(|| Mutex::new(HashMap::new()))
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

    fn zim_for(&self, id: &str) -> Result<(PackView, Arc<Zim>), ErrorEnvelope> {
        let (v, file) = self.pack_row(id)?;
        if v.kind != PackKind::Encyclopedia {
            return Err(bad("That pack is not an encyclopedia."));
        }
        if let Some(p) = Self::pack_problem(&v, &file) {
            return Err(bad(p));
        }
        let mut z = zims().lock().map_err(|_| stopped())?;
        if let Some(open) = z.get(id) {
            return Ok((v, open.clone()));
        }
        let open = Arc::new(Zim::open(Path::new(&file)).map_err(bad)?);
        if hex::encode(open.header.uuid) != v.fingerprint.split(':').next().unwrap_or("") {
            return Err(bad(
                "That file is not the one installed under this name. Install it again.",
            ));
        }
        z.insert(id.to_string(), open.clone());
        Ok((v, open))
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
                let (v, z) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                let q = reference::online::clean_term(args["query"].as_str().unwrap_or("")).map_err(bad)?;
                let (hits, more) = z.search_titles(&q, 20);
                enc(serde_json::to_value(ArticleSearch {
                    pack: v,
                    query: q,
                    hits,
                    more,
                }))
            })(),
            "reference.article" => (|| {
                let (v, z) = self.zim_for(args["pack_id"].as_str().unwrap_or(""))?;
                let path = args["path"].as_str().unwrap_or("");
                if path.is_empty() || path.len() > 1_000 {
                    return Err(bad("Which article?"));
                }
                enc(serde_json::to_value(read_article(&v, &z, path)?))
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
                // Only Folio's own copies are deleted; a ZIM file read in place is left alone.
                if let Some(f) = r["file"].as_str() {
                    let p = PathBuf::from(f);
                    if p.starts_with(self.packs_dir()) {
                        let _ = std::fs::remove_file(&p);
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
            let sum = zim::verify_checksum(path).map_err(bad)?;
            let z = Zim::open(path).map_err(bad)?;
            let meta = z.all_metadata();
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
                    entries: z.header.entry_count as u64,
                    // The file's identity (its UUID) and its own checksum.
                    fingerprint: format!("{}:{sum}", hex::encode(z.header.uuid)),
                    file_name: name.clone(),
                    size_bytes: size,
                    installed_at: csm::now_ms(),
                    spelling: false,
                    problem: None,
                },
                path.to_string_lossy().into_owned(),
            )
        } else {
            let dir = self.packs_dir();
            std::fs::create_dir_all(&dir).map_err(|_| internal("Could not prepare Folio's packs folder."))?;
            let part = dir.join(format!("incoming-{}.part", csm::now_ms()));
            std::fs::copy(path, &part).map_err(|_| internal("Could not copy the pack."))?;
            let m = match pack::verify(&part) {
                Ok(m) => m,
                Err(why) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(bad(why));
                }
            };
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
                let (v, z) = self.zim_for(pack_id)?;
                let a = read_article(&v, &z, path)?;
                let meta = z.all_metadata();
                let work = meta.get("Creator").cloned().unwrap_or_else(|| v.name.clone());
                reference::entries::article(
                    &v,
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

fn read_article(v: &PackView, z: &Zim, path: &str) -> Result<ArticleView, ErrorEnvelope> {
    let a = z.read_article(path).map_err(bad)?;
    let meta = z.all_metadata();
    Ok(ArticleView {
        pack: v.clone(),
        url: zim::article_url(&meta, &a.path),
        title: a.title,
        path: a.path,
        redirected_from: a.redirected_from,
        sections: a.sections,
        snapshot_date: meta.get("Date").cloned(),
        revision: (a.revision > 0).then(|| a.revision.to_string()),
        truncated: a.truncated,
    })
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
    fn a_pack_is_copied_verified_listed_read_and_removed() {
        let (dir, h) = host();
        let src = dir.path().join("my-slang.folio-dict");
        let mut w = pack::PackWriter::create(
            &src,
            &[
                ("id", "my-slang"),
                ("name", "My slang"),
                ("version", "1"),
                ("licence", "CC BY-SA 4.0"),
                ("attribution", "Contributors"),
            ],
        )
        .expect("pack");
        w.add(&csm::PackEntry {
            word: "rizz".into(),
            pos: Some("noun".into()),
            etymology: None,
            senses: vec![pack::sense("Charm (test).", &["slang"], &[])],
            forms: vec![],
            pronunciations: vec![],
        })
        .expect("add");
        w.finish().expect("finish");
        h.install_pack(&src).expect("installed");
        let o = h.query("reference.packs", &json!({})).expect("packs");
        assert_eq!(o["installed"][0]["id"], "my-slang");
        assert_eq!(o["installed"][0]["problem"], Value::Null);
        assert_eq!(o["strict_isolation"], true);
        let l = h
            .query(
                "reference.pack.lookup",
                &json!({ "pack_id": "my-slang", "word": "Rizz" }),
            )
            .expect("lookup");
        assert_eq!(l["entries"][0]["senses"][0]["labels"][0], "slang");
        // The copy lives in Folio's folder; the student's original is left alone.
        assert!(src.exists());
        assert!(dir.path().join("reference/packs/my-slang.folio-dict").exists());
        let mut rm = cmd(records::PACK_REMOVE, json!({}), None);
        rm["target"] = json!({ "record_id": "my-slang", "expected_revision": null });
        h.execute(rm).expect("removed");
        assert!(!dir.path().join("reference/packs/my-slang.folio-dict").exists());
        assert!(src.exists());
        assert!(h
            .query(
                "reference.pack.lookup",
                &json!({ "pack_id": "my-slang", "word": "rizz" })
            )
            .is_err());
    }

    #[test]
    fn a_tampered_pack_is_refused_and_nothing_is_left_behind() {
        let (dir, h) = host();
        let src = dir.path().join("bad.folio-dict");
        let mut w = pack::PackWriter::create(
            &src,
            &[
                ("id", "bad"),
                ("name", "Bad"),
                ("version", "1"),
                ("licence", "L"),
                ("attribution", "A"),
            ],
        )
        .expect("pack");
        w.add(&csm::PackEntry {
            word: "x".into(),
            pos: None,
            etymology: None,
            senses: vec![pack::sense("y", &[], &[])],
            forms: vec![],
            pronunciations: vec![],
        })
        .expect("add");
        w.finish().expect("finish");
        let c = rusqlite::Connection::open(&src).expect("open");
        c.execute("UPDATE entries SET word = 'z'", []).expect("tamper");
        drop(c);
        let e = h.install_pack(&src).expect_err("refused");
        assert!(e.summary.contains("changed after it was made"), "{}", e.summary);
        let left: Vec<_> = std::fs::read_dir(dir.path().join("reference/packs"))
            .expect("dir")
            .collect();
        assert!(left.is_empty(), "no copy kept");
        let o = h.query("reference.packs", &json!({})).expect("packs");
        assert_eq!(o["installed"].as_array().map(Vec::len), Some(0));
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

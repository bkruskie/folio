//! Running code blocks and checking Lean in the host (ADR-0049).
//!
//! * **Interpreters are found, never fetched.** Python, R (`Rscript`), Julia, Node and Lean
//!   (`lean`, `lake`, also in `~/.elan/bin`) are looked for on this computer's `PATH`; each one's
//!   own `--version` line is what the record names.
//! * **Only saved code runs.** The host reads the block from the saved paper; the core refuses a
//!   record whose code differs from it.
//! * **Sandboxed.** Every run is a child under `runtime::sandbox`: no network (strict isolation
//!   refuses to run when that cannot be guaranteed, and says so), a fresh working folder in the
//!   project's `scratch` area, the student's time and memory limits, output caps, killable by
//!   Stop. The folder is removed once its outputs are recorded.
//! * **Outputs**: what the code printed (as a text output), and the files it wrote into
//!   `outputs/` — PNG or JPEG pictures, CSV tables, text. Python figures left open by matplotlib
//!   are saved there too (the Agg backend; nothing is displayed).
//! * **Lean**: `lean --json` on the block (or `lake env lean --json` in the project's Lake
//!   project, which is only read), result decided by the core from Lean's messages.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use base64::Engine;
use csm::{kinds, Actor, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id};
use domain::{compute, project, settings, Session};
use runtime::sandbox::{self, Network, SandboxError, SandboxLimits, SandboxSpec};
use serde_json::{json, Value};

use super::{internal, no_project, review_refusal, stopped, CoreHost};

/// Run a code block or check a Lean block (window → host, off the window's thread).
/// Payload: `{ document_id, segment_id }`.
pub const CODE_RUN: &str = "code.run";
/// Stop a running block. Payload: `{ segment_id }`.
pub const CODE_STOP: &str = "code.stop";

/// An interpreter found on this computer.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Interpreter {
    pub language: String,
    pub program: PathBuf,
    /// Its own `--version` line.
    pub version: String,
}

fn refuse(why: impl Into<String>) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "compute")
}

fn running() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static R: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(HashMap::new()))
}

fn interpreters_cache() -> &'static Mutex<Option<Vec<Interpreter>>> {
    static C: OnceLock<Mutex<Option<Vec<Interpreter>>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(None))
}

/// Programs looked for, by language, in order.
const PROGRAMS: &[(&str, &[&str])] = &[
    ("python", &["python3", "python"]),
    ("r", &["Rscript"]),
    ("julia", &["julia"]),
    ("javascript", &["node"]),
    ("lean", &["lean"]),
    ("lake", &["lake"]),
];

fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // elan installs Lean here and may not be on the PATH Folio was started with.
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        dirs.push(PathBuf::from(home).join(".elan").join("bin"));
    }
    dirs
}

fn find_program(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    for d in dirs {
        for candidate in [d.join(name), d.join(format!("{name}.exe"))] {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Windows (audit O2): does this interpreter start inside the AppContainer? Found out once per
/// interpreter with a one-line program in a fresh folder: an interpreter whose files the
/// container cannot read (some installs outside Program Files) fails here, and its runs then go
/// without the container, recorded as not isolated (and refused under strict isolation).
/// Elsewhere every run's folder is confined anyway, so this is always true.
fn starts_contained(program: &Path, language: &str) -> bool {
    if !cfg!(windows) {
        return true;
    }
    static SEEN: OnceLock<Mutex<HashMap<PathBuf, bool>>> = OnceLock::new();
    let seen = SEEN.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(ok) = seen.lock().ok().and_then(|m| m.get(program).copied()) {
        return ok;
    }
    let (args, expect): (Vec<String>, &str) = match language {
        "python" => (vec!["-c".into(), "print(40+2)".into()], "42"),
        "r" => (vec!["-e".into(), "cat(40+2)".into()], "42"),
        "julia" => (vec!["-e".into(), "print(40+2)".into()], "42"),
        "javascript" => (vec!["-e".into(), "console.log(40+2)".into()], "42"),
        _ => (vec!["--version".into()], ""),
    };
    let dir = std::env::temp_dir().join(format!("folio-contained-{}", Id::<kinds::CodeRun>::new()));
    let ok = std::fs::create_dir_all(&dir).is_ok() && {
        let spec = SandboxSpec {
            program: program.to_path_buf(),
            args,
            cwd: dir.clone(),
            env: base_env(program, Some(&dir)),
            stdin: Vec::new(),
            limits: SandboxLimits {
                wall_time: Duration::from_secs(30),
                cpu_time: Duration::from_secs(30),
                max_output_bytes: 16 * 1024,
                ..SandboxLimits::default()
            },
            network: Network::Required,
            own_folder: true,
        };
        matches!(
            sandbox::run_sandboxed(&spec, &AtomicBool::new(false)),
            Ok(o) if o.ended == sandbox::Ended::Exited(0)
                && String::from_utf8_lossy(&o.stdout).contains(expect)
        )
    };
    let _ = std::fs::remove_dir_all(&dir);
    if let Ok(mut m) = seen.lock() {
        m.insert(program.to_path_buf(), ok);
    }
    ok
}

/// The interpreter's own version line (`--version`), run under the same sandbox.
pub fn version_of(program: &Path) -> Option<String> {
    let dir = std::env::temp_dir();
    let spec = SandboxSpec {
        program: program.to_path_buf(),
        args: vec!["--version".into()],
        cwd: dir,
        env: base_env(program, None),
        stdin: Vec::new(),
        limits: SandboxLimits {
            wall_time: Duration::from_secs(15),
            cpu_time: Duration::from_secs(15),
            max_output_bytes: 16 * 1024,
            ..SandboxLimits::default()
        },
        network: Network::BestEffort,
        own_folder: false,
    };
    let o = sandbox::run_sandboxed(&spec, &AtomicBool::new(false)).ok()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(|l| l.chars().take(200).collect())
}

/// Look for interpreters on this computer (cached until `refresh`).
pub fn detect(refresh: bool) -> Vec<Interpreter> {
    let mut cache = interpreters_cache()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !refresh {
        if let Some(c) = cache.as_ref() {
            return c.clone();
        }
    }
    let dirs = search_dirs();
    let mut out = Vec::new();
    for (lang, names) in PROGRAMS {
        if let Some(p) = names.iter().find_map(|n| find_program(&dirs, n)) {
            let version = version_of(&p).unwrap_or_else(|| "version not reported".into());
            out.push(Interpreter {
                language: (*lang).into(),
                program: p,
                version,
            });
        }
    }
    *cache = Some(out.clone());
    out
}

/// The whole environment a run gets: nothing of Folio's (no proxy settings, no tokens).
fn base_env(program: &Path, scratch: Option<&Path>) -> Vec<(String, String)> {
    let mut path = Vec::new();
    if let Some(d) = program.parent() {
        path.push(d.to_path_buf());
    }
    for d in ["/usr/local/bin", "/usr/bin", "/bin"] {
        path.push(PathBuf::from(d));
    }
    let mut env = vec![
        (
            "PATH".to_string(),
            std::env::join_paths(path)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default(),
        ),
        ("LANG".into(), "C.UTF-8".into()),
        ("LC_ALL".into(), "C.UTF-8".into()),
        ("PYTHONDONTWRITEBYTECODE".into(), "1".into()),
        ("PYTHONIOENCODING".into(), "utf-8".into()),
        ("MPLBACKEND".into(), "Agg".into()),
        ("NO_COLOR".into(), "1".into()),
    ];
    if cfg!(windows) {
        if let Some(v) = std::env::var_os("SystemRoot") {
            env.push(("SystemRoot".into(), v.to_string_lossy().into_owned()));
        }
    }
    if let Some(s) = scratch {
        let s = s.to_string_lossy().into_owned();
        env.push(("HOME".into(), s.clone()));
        env.push(("TMPDIR".into(), format!("{s}/tmp")));
        // Windows' temporary folder too, so a run writes its temporary files in its own folder
        // (the only place it may write inside the AppContainer).
        if cfg!(windows) {
            let tmp = PathBuf::from(&s).join("tmp").to_string_lossy().into_owned();
            env.push(("TEMP".into(), tmp.clone()));
            env.push(("TMP".into(), tmp));
        }
        env.push(("MPLCONFIGDIR".into(), format!("{s}/.mpl")));
    }
    // Lean's toolchain is found through elan's own folder.
    if let Some(home) = std::env::var_os("HOME") {
        env.push((
            "ELAN_HOME".into(),
            PathBuf::from(home).join(".elan").to_string_lossy().into_owned(),
        ));
    }
    env
}

/// Saves figures matplotlib left open, after the block ran (or failed).
const PY_RUNNER: &str = r#"import os, runpy, sys
os.makedirs("outputs", exist_ok=True)
sys.argv = ["block.py"]
try:
    runpy.run_path("block.py", run_name="__main__")
finally:
    plt = sys.modules.get("matplotlib.pyplot")
    if plt is not None:
        for i, n in enumerate(plt.get_fignums(), 1):
            plt.figure(n).savefig(os.path.join("outputs", "figure-%d.png" % i), dpi=150, bbox_inches="tight")
"#;

fn file_name(lang: &str) -> &'static str {
    match lang {
        "python" => "block.py",
        "r" => "block.R",
        "julia" => "block.jl",
        "javascript" => "block.js",
        _ => "Block.lean",
    }
}

/// Files the code wrote into `outputs/`, as record outputs (pictures checked by content).
fn collect_outputs(dir: &Path) -> Vec<Value> {
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir.join("outputs"))
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    names.sort();
    let mut out = Vec::new();
    for p in names.into_iter().filter(|p| p.is_file()) {
        if out.len() >= 15 {
            break;
        }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        if bytes.len() > 8 * 1024 * 1024 {
            continue;
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let ext = p
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let (kind, media) = match (ext.as_str(), super::image_type(&bytes)) {
            (_, Some(t)) if t == "image/png" || t == "image/jpeg" => ("image", t.to_string()),
            ("csv", _) => ("table", "text/csv".to_string()),
            ("txt", _) => ("text", "text/plain".to_string()),
            _ => continue,
        };
        out.push(json!({
            "kind": kind, "name": name, "media_type": media,
            "data": base64::engine::general_purpose::STANDARD.encode(&bytes)
        }));
    }
    out
}

impl CoreHost {
    /// Window commands handled here (`code.stop`); `None` for others.
    pub(super) fn compute_command(
        &self,
        cmd: &CommandEnvelope,
    ) -> Option<Result<(Value, Vec<EventDelivery>), ErrorEnvelope>> {
        match cmd.command_type.as_str() {
            CODE_STOP => {
                let seg = cmd.payload["segment_id"].as_str().unwrap_or_default();
                let stopped = running()
                    .lock()
                    .ok()
                    .and_then(|m| m.get(seg).cloned())
                    .map(|f| f.store(true, Ordering::SeqCst))
                    .is_some();
                Some(Ok((json!({ "stopped": stopped }), Vec::new())))
            }
            CODE_RUN => Some(self.run_code(cmd, None)),
            _ => None,
        }
    }

    /// Read-only queries of this module; `None` for others.
    pub(super) fn compute_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        Some(match name {
            "compute.interpreters" => {
                let list = detect(args["refresh"].as_bool().unwrap_or(false));
                Ok(json!({
                    "interpreters": list,
                    "isolation_supported": sandbox::isolation_supported(),
                    "platform": std::env::consts::OS,
                }))
            }
            "math.check" => {
                let latex = args["latex"].as_str().unwrap_or("");
                // Quantities of different dimensions added or set equal: suggestions only.
                let units: Vec<Value> = math::units::check(latex)
                    .into_iter()
                    .map(|u| json!({ "a": u.a, "a_dim": u.a_dim, "b": u.b, "b_dim": u.b_dim }))
                    .collect();
                Ok(match math::check(latex) {
                    Ok(()) => json!({ "ok": true, "problem": null, "units": units }),
                    Err(e) => json!({ "ok": false, "problem": e.summary, "units": units }),
                })
            }
            "compute.settings" | "code.runs" | "code.run" | "code.output" => self.compute_read(name, args),
            _ => return None,
        })
    }

    fn compute_read(&self, name: &str, args: &Value) -> Result<Value, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let conn = db.conn();
        let read = |_| internal("Could not read the runs.");
        let enc = |v: &dyn erased::Ser| v.to_json().map_err(|_| internal("encode"));
        match name {
            "compute.settings" => {
                let s = compute::settings(conn).map_err(read)?;
                let strict = settings::network(core.app_db().conn())?.0;
                let mut v = enc(&s)?;
                v["strict_isolation"] = json!(strict);
                Ok(v)
            }
            "code.runs" => {
                let doc = args["document_id"].as_str().unwrap_or("");
                let seg = args["segment_id"].as_str();
                enc(&compute::runs(conn, doc, seg).map_err(read)?)
            }
            "code.run" => enc(&compute::run(conn, args["run_id"].as_str().unwrap_or("")).map_err(read)?),
            _ => {
                let run = args["run_id"].as_str().unwrap_or("");
                let idx = args["idx"].as_u64().unwrap_or(0) as u32;
                let (media, bytes) =
                    compute::output_bytes(conn, run, idx)
                        .map_err(read)?
                        .ok_or_else(|| {
                            ErrorEnvelope::new(
                                ErrorCode::NotFoundRecord,
                                "That output does not exist.",
                                "compute",
                            )
                        })?;
                Ok(json!({
                    "media_type": media,
                    "data_url": format!("data:{media};base64,{}", super::base64(&bytes)),
                    "text": (!media.starts_with("image/")).then(|| String::from_utf8_lossy(&bytes).into_owned()),
                }))
            }
        }
    }

    /// Run a saved code block (or check a Lean block) and record it. `interpreter` replaces the
    /// one found on this computer (tests).
    pub fn run_code(
        &self,
        cmd: &CommandEnvelope,
        interpreter: Option<Interpreter>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(review_refusal());
        }
        let doc_id: Id<kinds::Document> = cmd.payload["document_id"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| refuse("Say which paper the code block is in."))?;
        let seg = cmd.payload["segment_id"].as_str().unwrap_or_default().to_string();
        let (project_id, language, code, limits, strict, lake, root) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let pid = core.open_project_id().ok_or_else(no_project)?;
            let view = domain::documents::get(db.conn(), doc_id)
                .map_err(|_| internal("Could not read the paper."))?
                .ok_or_else(|| refuse("That paper is not in this project."))?;
            let block = compute::find_block(&view.body, &seg)
                .filter(|b| b["type"] == "codeBlock")
                .ok_or_else(|| refuse("Save the paper first: that code block is not in the saved paper."))?;
            let lang = block["attrs"]["language"].as_str().unwrap_or("plain").to_string();
            let s = compute::settings(db.conn()).map_err(|_| internal("Could not read the run settings."))?;
            let strict = settings::network(core.app_db().conn())?.0;
            let root = core.data_root().map(Path::to_path_buf).ok_or_else(no_project)?;
            (
                pid,
                lang,
                compute::block_code(block),
                s.clone(),
                strict,
                s.lake_project,
                root,
            )
        };
        if !compute::RUNNABLE.contains(&language.as_str()) {
            return Err(refuse(format!(
                "Folio runs Python, R, Julia and JavaScript and checks Lean; this block is {language}."
            )));
        }
        let proof = language == "lean";
        let found = detect(false);
        let pick = |l: &str| found.iter().find(|i| i.language == l).cloned();
        let interp = match interpreter {
            Some(i) => i,
            None if proof && lake.is_some() => pick("lake").ok_or_else(|| {
                refuse("This project uses a Lake project, but `lake` was not found on this computer (install Lean with elan). Folio never downloads it.")
            })?,
            None => pick(&language).ok_or_else(|| {
                refuse(format!(
                    "No {} was found on this computer. Install it yourself; Folio never downloads interpreters.",
                    match language.as_str() {
                        "python" => "Python (python3)",
                        "r" => "R (Rscript)",
                        "julia" => "Julia",
                        "javascript" => "Node.js",
                        _ => "Lean (lean, through elan)",
                    }
                ))
            })?,
        };
        // A fresh folder for this run inside the project's scratch area.
        let token = Id::<kinds::CodeRun>::new().to_string();
        let scratch = project::project_dir(&root, project_id)
            .join("scratch")
            .join(&token);
        std::fs::create_dir_all(scratch.join("outputs"))
            .and_then(|_| std::fs::create_dir_all(scratch.join("tmp")))
            .and_then(|_| std::fs::write(scratch.join(file_name(&language)), &code))
            .map_err(|_| internal("Could not prepare the run's folder."))?;
        let file = scratch.join(file_name(&language));
        let (args, cwd) = match language.as_str() {
            "python" => {
                std::fs::write(scratch.join("folio_runner.py"), PY_RUNNER)
                    .map_err(|_| internal("Could not prepare the run's folder."))?;
                (vec!["-E".into(), "folio_runner.py".into()], scratch.clone())
            }
            "lean" => match (&lake, interp.language.as_str()) {
                (Some(dir), "lake") => (
                    vec![
                        "env".into(),
                        "lean".into(),
                        "--json".into(),
                        file.to_string_lossy().into_owned(),
                    ],
                    PathBuf::from(dir),
                ),
                _ => (
                    vec!["--json".into(), file.to_string_lossy().into_owned()],
                    scratch.clone(),
                ),
            },
            _ => (vec![file_name(&language).into()], scratch.clone()),
        };
        let memory_mb = if proof {
            limits.memory_mb.max(4096)
        } else {
            limits.memory_mb
        };
        // The run's own fresh folder (never a Lean project's): on Windows this is what lets it
        // run inside the AppContainer, when the interpreter starts there at all.
        let own_folder = cwd == scratch && starts_contained(&interp.program, &interp.language);
        let spec = SandboxSpec {
            program: interp.program.clone(),
            args,
            cwd,
            env: base_env(&interp.program, Some(&scratch)),
            stdin: Vec::new(),
            limits: SandboxLimits {
                wall_time: Duration::from_secs(limits.time_limit_s as u64),
                cpu_time: Duration::from_secs(limits.time_limit_s as u64),
                memory_bytes: memory_mb as u64 * 1024 * 1024,
                max_output_bytes: 1024 * 1024,
                max_file_bytes: 64 * 1024 * 1024,
            },
            network: if strict {
                Network::Required
            } else {
                Network::BestEffort
            },
            own_folder,
        };
        let cancel = Arc::new(AtomicBool::new(false));
        if let Ok(mut m) = running().lock() {
            if m.contains_key(&seg) {
                let _ = std::fs::remove_dir_all(&scratch);
                return Err(refuse("This block is already running."));
            }
            m.insert(seg.clone(), cancel.clone());
        }
        let started = csm::now_ms();
        let outcome = sandbox::run_sandboxed(&spec, &cancel);
        if let Ok(mut m) = running().lock() {
            m.remove(&seg);
        }
        let finished = csm::now_ms();
        let o = match outcome {
            Ok(o) => o,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&scratch);
                return Err(refuse(match e {
                    SandboxError::NoIsolation(why) => format!(
                        "Not run: strict network isolation is on and Folio cannot cut this run off from the network here ({why}). \
                         Nothing ran. You can turn strict isolation off in Settings to run it without network isolation; the record will say so."
                    ),
                    SandboxError::Spawn(why) => format!("The interpreter could not be started: {why}. Nothing ran."),
                }));
            }
        };
        let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
        let mut outputs = Vec::new();
        if !proof {
            if !stdout.trim().is_empty() {
                outputs.push(json!({
                    "kind": "text", "name": "printed output", "media_type": "text/plain",
                    "data": base64::engine::general_purpose::STANDARD.encode(stdout.as_bytes())
                }));
            }
            outputs.extend(collect_outputs(&scratch));
        }
        let _ = std::fs::remove_dir_all(&scratch);
        let exit_code = match o.ended {
            sandbox::Ended::Exited(c) => Some(c),
            _ => None,
        };
        let record = CommandEnvelope::new(
            compute::RECORD,
            Some(project_id),
            json!({
                "kind": if proof { "proof" } else { "run" },
                "document_id": doc_id.to_string(),
                "segment_id": seg,
                "language": language,
                "code": code,
                "interpreter": interp.program.to_string_lossy(),
                "interpreter_version": interp.version,
                "started_at": started,
                "finished_at": finished,
                "ended": o.ended.as_str(),
                "exit_code": exit_code,
                "isolation": o.isolation.as_str(),
                "limits": {
                    "time_s": limits.time_limit_s, "memory_mb": memory_mb,
                    "output_bytes": 1024 * 1024, "file_bytes": 64 * 1024 * 1024,
                    "strict_isolation": strict,
                    // Whether the run could write only inside its own folder (Linux: Landlock;
                    // macOS: the sandbox profile; Windows: the AppContainer).
                    "files_confined": o.files_confined
                },
                "stdout": stdout,
                "stderr": stderr,
                "truncated": o.ended == sandbox::Ended::OutputLimit,
                "outputs": outputs,
                "lake_project": if proof { lake } else { None },
                "requested_by": self.session.actor().person_id(),
            }),
        );
        let (mut r, events) = {
            let mut core = self.core.lock().map_err(|_| stopped())?;
            let r = core.execute(&Session::new(Actor::System), &record)?.result;
            (r, self.drain_locked(&mut core))
        };
        r["ended_in_words"] = json!(o.ended.describe());
        Ok((r, events))
    }
}

impl CoreHost {
    /// Point the open project at a local Lake project (a folder with a lakefile), chosen in the
    /// native folder dialog; `None` clears it. Folio only reads it: Lean is run there with
    /// `lake env lean`, which builds nothing.
    pub fn set_lake_project(&self, dir: Option<&Path>) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        // `compute.lake.set` is host-only, so it never passes `execute`'s review check: a project
        // open for review must refuse it here, or choosing a folder would write to its record.
        if self.in_review() {
            return Err(super::review_refusal());
        }
        if let Some(d) = dir {
            if !(d.join("lakefile.lean").is_file() || d.join("lakefile.toml").is_file()) {
                return Err(refuse("That folder is not a Lake project (it has no lakefile.lean or lakefile.toml). Nothing was changed."));
            }
        }
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let pid = core.open_project_id().ok_or_else(no_project)?;
        let rev = compute::settings(core.project_db().ok_or_else(no_project)?.conn())
            .map_err(|_| internal("Could not read the run settings."))?
            .revision;
        let cmd = CommandEnvelope::new(
            compute::LAKE_SET,
            Some(pid),
            json!({ "path": dir.map(|d| d.to_string_lossy().into_owned()), "expected_revision": rev }),
        );
        let r = core.execute(&self.session, &cmd)?.result;
        let events = self.drain_locked(&mut core);
        Ok((r, events))
    }
}

/// `serde_json::to_value` for the few view types, without naming each.
mod erased {
    pub trait Ser {
        fn to_json(&self) -> serde_json::Result<serde_json::Value>;
    }
    impl<T: serde::Serialize> Ser for T {
        fn to_json(&self) -> serde_json::Result<serde_json::Value> {
            serde_json::to_value(self)
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use crate::host::DataDirs;

    fn host() -> (tempfile::TempDir, CoreHost, String) {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        let (created, _) = h
            .execute(
                serde_json::to_value(CommandEnvelope::new(
                    "project.create",
                    None,
                    json!({"name": "Stats"}),
                ))
                .expect("j"),
            )
            .expect("create");
        let id = created["id"].as_str().expect("id").to_string();
        let mut open = CommandEnvelope::new("project.open", None, json!({}));
        open.target = Some(csm::Target {
            record_id: id.clone(),
            expected_revision: None,
        });
        h.execute(serde_json::to_value(open).expect("j")).expect("open");
        (d, h, id)
    }

    fn pid(h: &CoreHost) -> Id<kinds::Project> {
        h.core.lock().expect("core").open_project_id().expect("open")
    }

    /// A paper with one code block; returns (document id, segment id).
    fn paper(h: &CoreHost, lang: &str, code: &str) -> (String, String) {
        let p = pid(h);
        let (doc, _) = h
            .execute(
                serde_json::to_value(CommandEnvelope::new(
                    "document.create",
                    Some(p),
                    json!({"name": "Paper"}),
                ))
                .expect("j"),
            )
            .expect("doc");
        let id = doc["summary"]["id"].as_str().expect("id").to_string();
        let seg = Id::<kinds::Segment>::new().to_string();
        let mut save = CommandEnvelope::new(
            "document.save",
            Some(p),
            json!({ "body": { "type": "doc", "content": [{ "type": "codeBlock",
                "attrs": { "segmentId": seg, "language": lang }, "content": [{ "type": "text", "text": code }] }] },
                "origins": [{ "segment_id": seg, "origin": { "type": "typed" } }] }),
        );
        save.target = Some(csm::Target {
            record_id: id.clone(),
            expected_revision: Some(csm::Revision(1)),
        });
        h.execute(serde_json::to_value(save).expect("j")).expect("save");
        (id, seg)
    }

    fn run_cmd(h: &CoreHost, doc: &str, seg: &str) -> CommandEnvelope {
        CommandEnvelope::new(
            CODE_RUN,
            Some(pid(h)),
            json!({ "document_id": doc, "segment_id": seg }),
        )
    }

    fn fake(dir: &Path, body: &str) -> Interpreter {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("fake-interpreter");
        std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).expect("write");
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        Interpreter {
            language: "python".into(),
            program: p,
            version: "Fake 1.0".into(),
        }
    }

    #[test]
    fn a_fake_interpreter_runs_the_saved_code_in_scratch_and_its_files_are_recorded() {
        let (d, h, _) = host();
        let (doc, seg) = paper(&h, "python", "print('hi')\n");
        // The fake reads the block file, prints it, writes a table and a picture-shaped file.
        let i = fake(
            d.path(),
            "cat block.py; printf 'a,b\\n1,2\\n' > outputs/t.csv; printf '\\211PNG\\r\\n\\032\\nxx' > outputs/f.png; echo $HOME >&2",
        );
        let (r, events) = h
            .run_code(&run_cmd(&h, &doc, &seg), Some(i.clone()))
            .expect("ran");
        assert_eq!(r["ended"], "exited:0");
        assert_eq!(r["interpreter_version"], "Fake 1.0");
        // Strict isolation is on (the default): the run had a network namespace or, where the
        // computer refuses those, the system-call filter; the record says which.
        let expected = runtime::sandbox::isolation_method().expect("isolation on Linux");
        assert_eq!(
            r["isolation"],
            expected.as_str(),
            "the record says how the run was isolated"
        );
        assert_eq!(r["limits"]["strict_isolation"], true);
        // Writing was confined to the run's folder wherever the kernel has Landlock, and the
        // record says which (audit 2026-12).
        assert_eq!(
            r["limits"]["files_confined"],
            runtime::sandbox::files_confinement_supported()
        );
        assert!(r["stdout"].as_str().expect("out").starts_with("print('hi')\n"));
        assert!(
            r["stderr"].as_str().expect("err").contains("/scratch/crn_"),
            "HOME is the run's folder"
        );
        let kinds: Vec<&str> = r["outputs"]
            .as_array()
            .expect("outs")
            .iter()
            .map(|o| o["kind"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(kinds, ["text", "image", "table"]);
        assert!(events.iter().any(|e| e.event.event_type == "code.run.recorded"));
        // The scratch folder is gone once recorded.
        let scratch = project::project_dir(d.path(), pid(&h)).join("scratch");
        assert_eq!(std::fs::read_dir(&scratch).map(|r| r.count()).unwrap_or(0), 0);
        // Re-running the same code with the same results says so.
        let (r2, _) = h.run_code(&run_cmd(&h, &doc, &seg), Some(i)).expect("again");
        assert_eq!(r2["outputs_changed"], false);
        // Reads: the runs of the block and an output's bytes.
        let runs = h
            .query("code.runs", &json!({ "document_id": doc, "segment_id": seg }))
            .expect("runs");
        assert_eq!(runs.as_array().expect("list").len(), 2);
        let out = h
            .query("code.output", &json!({ "run_id": r2["id"], "idx": 2 }))
            .expect("out");
        assert_eq!(out["text"], "a,b\n1,2\n");
        // The runs, the paper and their record agree (audit 2026-12).
        let check = h.query("record.check", &Value::Null).expect("check");
        assert_eq!(check["agrees"], true, "{check}");
    }

    #[test]
    fn limits_stop_and_a_missing_block_are_reported() {
        let (d, h, _) = host();
        let (doc, seg) = paper(&h, "python", "while True: pass\n");
        // Time limit from the project's settings.
        h.execute(
            serde_json::to_value(CommandEnvelope::new(
                compute::LIMITS_SET,
                Some(pid(&h)),
                json!({ "time_limit_s": 1, "memory_mb": 256, "expected_revision": 0 }),
            ))
            .expect("j"),
        )
        .expect("limits");
        let (r, _) = h
            .run_code(&run_cmd(&h, &doc, &seg), Some(fake(d.path(), "sleep 30")))
            .expect("ran");
        assert_eq!(r["ended"], "timed_out");
        assert_eq!(r["limits"]["time_s"], 1);
        // Stop from another thread.
        h.execute(
            serde_json::to_value(CommandEnvelope::new(
                compute::LIMITS_SET,
                Some(pid(&h)),
                json!({ "time_limit_s": 30, "memory_mb": 256, "expected_revision": 1 }),
            ))
            .expect("j"),
        )
        .expect("limits");
        let i = fake(d.path(), "sleep 30");
        let stopper = {
            let seg = seg.clone();
            std::thread::spawn(move || {
                for _ in 0..200 {
                    std::thread::sleep(Duration::from_millis(20));
                    if let Some(f) = running().lock().ok().and_then(|m| m.get(&seg).cloned()) {
                        f.store(true, Ordering::SeqCst);
                        return true;
                    }
                }
                false
            })
        };
        let (r, _) = h.run_code(&run_cmd(&h, &doc, &seg), Some(i)).expect("ran");
        assert!(stopper.join().expect("joined"));
        assert_eq!(r["ended"], "cancelled");
        assert_eq!(r["ended_in_words"], "Stopped by you.");
        let e = h
            .run_code(
                &run_cmd(&h, &doc, &Id::<kinds::Segment>::new().to_string()),
                Some(fake(d.path(), "true")),
            )
            .expect_err("no block");
        assert!(e.summary.contains("Save the paper first"));
    }

    #[test]
    fn a_network_attempt_from_real_python_fails_under_either_method() {
        let py = Path::new("/usr/local/bin/python3");
        let py = if py.exists() {
            py
        } else {
            Path::new("/usr/bin/python3")
        };
        if !py.exists() {
            eprintln!("python3 not installed: skipped");
            return;
        }
        let (_d, h, _) = host();
        let code = "import socket\ntry:\n    s = socket.socket()\n    s.settimeout(3)\n    s.connect(('1.1.1.1', 80))\n    print('CONNECTED')\nexcept OSError as e:\n    print('BLOCKED', e.errno)\n";
        let (doc, seg) = paper(&h, "python", code);
        let i = Interpreter {
            language: "python".into(),
            program: py.to_path_buf(),
            version: version_of(py).expect("version"),
        };
        assert!(i.version.starts_with("Python 3"), "{}", i.version);
        // Whatever this machine offers, with strict isolation on.
        let (r, _) = h
            .run_code(&run_cmd(&h, &doc, &seg), Some(i.clone()))
            .expect("ran");
        assert!(r["stdout"].as_str().expect("out").starts_with("BLOCKED"), "{r}");
        let expected = runtime::sandbox::isolation_method().expect("isolation on Linux");
        assert_eq!(r["isolation"], expected.as_str());
        // The system-call filter alone (what Ubuntu 24.04 and CI runners get): the socket itself
        // is refused with EACCES, and the record says so.
        let (r, _) = runtime::sandbox::testing::with_methods(false, true, || {
            h.run_code(&run_cmd(&h, &doc, &seg), Some(i.clone()))
        })
        .expect("ran");
        assert_eq!(r["stdout"], "BLOCKED 13\n", "{r}");
        assert_eq!(r["isolation"], "syscall_filter");
        assert_eq!(r["limits"]["strict_isolation"], true);
    }

    #[test]
    fn with_no_isolation_method_strict_isolation_refuses_the_run_and_records_nothing() {
        let (d, h, _) = host();
        let (doc, seg) = paper(&h, "python", "print('hi')\n");
        let i = fake(d.path(), "echo ran");
        let e = runtime::sandbox::testing::with_methods(false, false, || {
            h.run_code(&run_cmd(&h, &doc, &seg), Some(i.clone()))
        })
        .expect_err("refused");
        assert!(
            e.summary.contains("strict network isolation is on"),
            "{}",
            e.summary
        );
        assert!(e.summary.contains("Nothing ran"), "{}", e.summary);
        let runs = h
            .query("code.runs", &json!({ "document_id": doc, "segment_id": seg }))
            .expect("runs");
        assert_eq!(runs.as_array().expect("list").len(), 0);
        let scratch = project::project_dir(d.path(), pid(&h)).join("scratch");
        assert_eq!(std::fs::read_dir(&scratch).map(|r| r.count()).unwrap_or(0), 0);
        // With strict isolation off the same run goes ahead and is recorded as not isolated.
        let mut off = CommandEnvelope::new(settings::SET_NETWORK, None, json!({ "strict_isolation": false }));
        off.target = Some(csm::Target {
            record_id: "network".into(),
            expected_revision: Some(csm::Revision(0)),
        });
        h.execute(serde_json::to_value(off).expect("j"))
            .expect("isolation off");
        let (r, _) = runtime::sandbox::testing::with_methods(false, false, || {
            h.run_code(&run_cmd(&h, &doc, &seg), Some(i))
        })
        .expect("ran");
        assert_eq!(r["isolation"], "none");
        assert_eq!(r["stdout"], "ran\n");
    }

    #[test]
    fn a_fake_lean_reports_sorry_from_its_json_messages() {
        let (d, h, _) = host();
        let (doc, seg) = paper(&h, "lean", "theorem t : True := by\n  sorry\n");
        let lean = fake(
            d.path(),
            r#"echo '{"severity":"warning","pos":{"line":1,"column":8},"endPos":null,"fileName":"Block.lean","data":"declaration uses '"'"'sorry'"'"'"}'"#,
        );
        let lean = Interpreter {
            language: "lean".into(),
            version: "Lean (version 4.9.0, x86_64-unknown-linux-gnu)".into(),
            ..lean
        };
        let (r, events) = h.run_code(&run_cmd(&h, &doc, &seg), Some(lean)).expect("checked");
        assert_eq!(r["kind"], "proof");
        assert_eq!(r["result"], "sorry");
        assert!(events
            .iter()
            .any(|e| e.event.event_type == "proof.check.recorded"));
        // A Lake project must be a folder with a lakefile.
        let e = h.set_lake_project(Some(d.path())).expect_err("no lakefile");
        assert!(e.summary.contains("not a Lake project"));
        std::fs::write(d.path().join("lakefile.toml"), "name = \"x\"\n").expect("lakefile");
        let (v, _) = h.set_lake_project(Some(d.path())).expect("set");
        assert_eq!(v["lake_project"], d.path().to_string_lossy().as_ref());
        let m = h
            .query("math.check", &json!({ "latex": r"\frac{a}{b}" }))
            .expect("check");
        assert_eq!(m["ok"], true);
        let m = h
            .query("math.check", &json!({ "latex": r"\nosuch" }))
            .expect("check");
        assert!(m["problem"].as_str().expect("p").contains("\\nosuch"));
        // Chemistry and units export; a sum of a mass and a length is pointed out.
        let m = h
            .query("math.check", &json!({ "latex": r"\ce{2H2 + O2 -> 2H2O}" }))
            .expect("check");
        assert_eq!(m["ok"], true);
        let m = h
            .query("math.check", &json!({ "latex": r"\SI{5}{kg} + \SI{3}{m}" }))
            .expect("check");
        assert_eq!(m["ok"], true);
        assert_eq!(m["units"][0]["a_dim"], "kg");
        assert_eq!(m["units"][0]["b_dim"], "m");
    }
}

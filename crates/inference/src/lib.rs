//! # inference: the local model server (ADR-0011, ADR-0022; T4.2)
//!
//! Folio runs llama.cpp's `llama-server` as a supervised child process:
//!
//! * **Integrity first.** Before every launch, every file in the server folder is hashed and
//!   compared with the manifest compiled into Folio ([`verify`]). A changed, missing or *extra*
//!   library refuses the launch (llama.cpp loads CPU libraries from its own folder, so an extra
//!   file is as dangerous as a changed one). A refused launch is not retried.
//! * **Loopback only.** `--host 127.0.0.1`, a fresh random port and a fresh random API key per
//!   launch. Folio's HTTP client (`http`) can only connect to 127.0.0.1, so no request can leave
//!   the machine.
//! * **One slot.** `-np 1`: one inference at a time (CPU-only hardware, Stage 1).
//! * **Supervised.** Crashes restart with backoff ([`runtime::Supervisor`]); on Windows the server
//!   runs in a Job Object with a memory limit and dies with Folio.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use runtime::{Limits, RestartPolicy, Supervisor, SupervisorState};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub mod adapter;
pub mod backends;
pub mod client;
pub mod doctor;
pub mod embed;
pub mod gguf;
pub mod http;
/// The constrained-output schema subset and its validator (shared with the domain: `csm::schema`).
pub use csm::schema;

pub const EXE: &str = if cfg!(windows) {
    "llama-server.exe"
} else {
    "llama-server"
};

/// What the build recorded about the server it produced (`tools/build_llama_server.py`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub source: String,
    pub source_sha256: String,
    pub llama_commit: String,
    pub native: bool,
    pub sha256: String,
    /// Every shipped file (executable and libraries) and its SHA-256.
    pub files: BTreeMap<String, String>,
}

impl Manifest {
    pub fn parse(json: &str) -> Result<Self, String> {
        let m: Manifest = serde_json::from_str(json).map_err(|e| format!("invalid server manifest: {e}"))?;
        if m.files.get(EXE) != Some(&m.sha256) {
            return Err("server manifest does not list the server program".into());
        }
        Ok(m)
    }
}

/// Files in the server folder that are not code and may be present without being listed.
fn is_inert(name: &str) -> bool {
    name == "manifest.json" || name.starts_with("LICENSE")
}

fn sha256_file(path: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VerifyError {
    #[error("the inference server is not installed ({0})")]
    Missing(String),
    #[error("the inference server's file {0} has changed since it was built; it will not be started")]
    Changed(String),
    #[error("an unexpected file {0} is in the inference server's folder; it will not be started")]
    Unexpected(String),
}

/// Check every file in `dir` against `expected`. Ok means: exactly the listed code files are
/// present and each has the recorded hash.
pub fn verify(dir: &Path, expected: &Manifest) -> Result<(), VerifyError> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| VerifyError::Missing(format!("{}: {e}", dir.display())))?;
    let mut seen = 0usize;
    for entry in entries {
        let entry = entry.map_err(|e| VerifyError::Missing(e.to_string()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_inert(&name) {
            continue;
        }
        let Some(want) = expected.files.get(&name) else {
            return Err(VerifyError::Unexpected(name));
        };
        let got = sha256_file(&entry.path()).map_err(|_| VerifyError::Changed(name.clone()))?;
        if &got != want {
            return Err(VerifyError::Changed(name));
        }
        seen += 1;
    }
    if seen != expected.files.len() {
        let missing = expected
            .files
            .keys()
            .find(|f| !dir.join(f).is_file())
            .cloned()
            .unwrap_or_default();
        return Err(VerifyError::Missing(missing));
    }
    Ok(())
}

/// How one server launch is configured.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// The folder holding `llama-server` and its libraries.
    pub dir: PathBuf,
    pub manifest: Manifest,
    /// The GGUF model file to load.
    pub model: PathBuf,
    pub context_tokens: u32,
    pub threads: u32,
    /// Hard memory limit for the server (Windows Job Object).
    pub memory_limit_bytes: usize,
    /// Where the server's own log goes (replaced on each launch). None: discarded.
    pub log_file: Option<PathBuf>,
    pub restart: RestartPolicy,
    /// Serve an embedding model (`/v1/embeddings` only) instead of a chat model.
    pub embedding: bool,
    /// A vision model's projector (`--mmproj`): with it the server accepts pictures (Glass Screen).
    pub projector: Option<PathBuf>,
}

/// Where the current launch listens and the key it accepts. Both change on every launch.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub port: u16,
    pub key: String,
    /// Increases by one per launch, so a caller can tell a restart happened.
    pub launch: u32,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("port", &self.port)
            .field("key", &"<redacted>")
            .field("launch", &self.launch)
            .finish()
    }
}

impl Endpoint {
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

/// What the server is doing, as far as Folio can observe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "detail")]
pub enum ServerHealth {
    /// Process running, model still loading.
    Loading,
    Ready,
    /// Waiting before a restart after the process stopped.
    Restarting,
    Stopped,
    /// Repeated crashes; needs the user.
    GaveUp(String),
    /// Refused to start (integrity check, limits).
    Refused(String),
}

/// A free loopback port. (Another program could take it before the server binds; the server then
/// exits and the next launch picks a new port.)
fn free_port() -> std::io::Result<u16> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    Ok(l.local_addr()?.port())
}

fn new_key() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| format!("no secure randomness for the server key: {e}"))?;
    Ok(hex::encode(b))
}

/// The only environment variables the server inherits (what Windows needs to start a process).
const INHERITED_ENV: &[&str] = &["SystemRoot", "SystemDrive", "windir", "TEMP", "TMP"];

/// The arguments for one launch. The API key travels in an environment variable
/// (`LLAMA_API_KEY`), not on the command line, where other local programs could read it.
pub fn args(cfg: &ServerConfig, port: u16) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--model".into(),
        cfg.model.display().to_string(),
        "--host".into(),
        "127.0.0.1".into(),
        "--port".into(),
        port.to_string(),
        "--parallel".into(),
        "1".into(),
        "--ctx-size".into(),
        cfg.context_tokens.to_string(),
        "--threads".into(),
        cfg.threads.to_string(),
        "--no-webui".into(),
        // Read the weights into memory while loading instead of mapping the file: the progress
        // the server reports is then the real read, "ready" means the weights are in memory (no
        // stall on the first reply), and the admission check already counts them as resident.
        "--load-mode".into(),
        "none".into(),
        // Level 4 adds the library's load report (which device holds which part of the model),
        // which is how Folio says truthfully whether the model runs on the GPU. Prompts are
        // not logged at this level (checked by the log-scan security test).
        "--log-verbosity".into(),
        "4".into(),
    ];
    if cfg.embedding {
        // Embedding models only: the server answers /v1/embeddings, pooled as the model says.
        a.push("--embedding".into());
    }
    if let Some(p) = &cfg.projector {
        // The pinned build reads pictures through libmtmd; the projector stays on the CPU unless
        // the build offloads it, which needs no flag here.
        a.push("--mmproj".into());
        a.push(p.display().to_string());
    }
    a
}

/// How far the current launch has got with loading the model, as the server itself reports it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LoadProgress {
    /// Which part is loading ("text_model"; others for multimodal or speculative models).
    pub stage: String,
    /// The server's own fraction for that part, 0 to 1.
    pub fraction: f32,
    /// The server reported itself ready.
    pub ready: bool,
}

/// llama-server's state lines in child mode: `cmd_child_to_router:state:{json}`.
const STATE_PREFIX: &str = "cmd_child_to_router:state:";
/// Longest state line read (the ready line carries model metadata).
const MAX_STATE_LINE: u64 = 1024 * 1024;

/// Read the server's output for its state lines until it closes. Everything else is discarded.
fn read_states(out: impl std::io::Read, progress: &Mutex<Option<LoadProgress>>) {
    use std::io::{BufRead, BufReader, Read};
    let mut r = BufReader::new(out);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match (&mut r).take(MAX_STATE_LINE).read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        if buf.last() != Some(&b'\n') && buf.len() as u64 >= MAX_STATE_LINE {
            // An overlong line: skip the rest of it.
            let mut sink = Vec::new();
            if r.read_until(b'\n', &mut sink).is_err() {
                return;
            }
            continue;
        }
        let line = String::from_utf8_lossy(&buf);
        let Some(json) = line.trim().strip_prefix(STATE_PREFIX) else {
            continue;
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
            continue;
        };
        let next = match v["state"].as_str() {
            Some("loading") => Some(LoadProgress {
                stage: v["payload"]["current"]
                    .as_str()
                    .unwrap_or("text_model")
                    .to_string(),
                fraction: v["payload"]["value"]
                    .as_f64()
                    .map_or(0.0, |x| x.clamp(0.0, 1.0) as f32),
                ready: false,
            }),
            Some("ready") => Some(LoadProgress {
                stage: "ready".into(),
                fraction: 1.0,
                ready: true,
            }),
            _ => continue,
        };
        if let Ok(mut p) = progress.lock() {
            *p = next;
        }
    }
}

/// Takes file paths out of llama-server's log before it is written (audit O6, "logs never
/// contain file paths"): the model's and projector's paths, their folders, the server's folder
/// and the home folder become `<model>`, `<projector>`, `<model folder>`, `<server folder>` and
/// `<home>`, in either slash direction. The device report Folio reads is unaffected.
#[derive(Clone, Debug)]
pub struct LogScrub {
    /// (what to find, what to write), longest first so a folder never cuts a file's path.
    pairs: Vec<(Vec<u8>, &'static [u8])>,
}

impl LogScrub {
    pub fn for_config(cfg: &ServerConfig) -> Self {
        let mut found: Vec<(PathBuf, &'static [u8])> = vec![
            (cfg.model.clone(), b"<model>"),
            (cfg.dir.clone(), b"<server folder>"),
        ];
        if let Some(parent) = cfg.model.parent() {
            found.push((parent.to_path_buf(), b"<model folder>"));
        }
        if let Some(p) = &cfg.projector {
            found.push((p.clone(), b"<projector>"));
            if let Some(parent) = p.parent() {
                found.push((parent.to_path_buf(), b"<model folder>"));
            }
        }
        for var in ["HOME", "USERPROFILE"] {
            if let Some(h) = std::env::var_os(var) {
                found.push((PathBuf::from(h), b"<home>"));
            }
        }
        Self::new(found)
    }

    pub fn new(paths: Vec<(PathBuf, &'static [u8])>) -> Self {
        let mut pairs: Vec<(Vec<u8>, &'static [u8])> = Vec::new();
        for (p, label) in paths {
            let text = p.to_string_lossy().into_owned();
            // Very short "paths" (a bare `/`, a drive letter) would blank ordinary text.
            if text.trim_end_matches(['/', '\\']).len() < 3 {
                continue;
            }
            for variant in [text.clone(), text.replace('\\', "/"), text.replace('/', "\\")] {
                let v = variant.into_bytes();
                if !pairs.iter().any(|(f, _)| *f == v) {
                    pairs.push((v, label));
                }
            }
        }
        pairs.sort_by_key(|(f, _)| std::cmp::Reverse(f.len()));
        Self { pairs }
    }

    /// One line (or any text) with the paths replaced.
    pub fn line(&self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len());
        let mut i = 0;
        'outer: while i < input.len() {
            for (find, label) in &self.pairs {
                if input[i..].starts_with(find) {
                    out.extend_from_slice(label);
                    i += find.len();
                    continue 'outer;
                }
            }
            out.push(input[i]);
            i += 1;
        }
        out
    }

    /// Copy the server's error output to its log, line by line, scrubbed.
    pub fn copy(&self, from: impl std::io::Read, mut to: impl std::io::Write) {
        use std::io::BufRead;
        let mut r = std::io::BufReader::new(from);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match r.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if to.write_all(&self.line(&buf)).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = to.flush();
    }
}

/// The supervised server.
pub struct LlamaServer {
    sup: Supervisor,
    endpoint: Arc<Mutex<Option<Endpoint>>>,
    progress: Arc<Mutex<Option<LoadProgress>>>,
    log_file: Option<PathBuf>,
}

/// Where the loaded model lives, as the server's own load report says.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Placement {
    /// The GPUs the server used, as the driver names them ("NVIDIA GeForce RTX 4090 Laptop GPU").
    pub gpus: Vec<String>,
    /// Layers on the GPU, of all layers (None: the report did not say, e.g. no GPU at all).
    pub offloaded: Option<(u32, u32)>,
    /// Weights held in GPU memory and in main memory, in MiB.
    pub gpu_mib: f64,
    pub cpu_mib: f64,
}

/// The placement a server log reports (its first 8 MiB; None if the log cannot be read).
pub fn placement_from_log(path: &Path) -> Option<Placement> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(8 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .ok()?;
    // Lossy: the cut can land inside a character, and a device name need not be valid UTF-8;
    // neither may hide the placement.
    Some(parse_placement(&String::from_utf8_lossy(&bytes)))
}

/// Read the placement from a server log. When the server measured before loading (it fits the
/// model to the GPU first), the report appears twice; the last one is what was loaded.
pub fn parse_placement(log: &str) -> Placement {
    let mut p = Placement::default();
    let mut weights: Vec<(String, f64)> = Vec::new();
    for line in log.lines() {
        if let Some(rest) = line.split("using device ").nth(1) {
            // "Vulkan0 (NVIDIA GeForce RTX 4090 Laptop GPU) (unknown id) - 15000 MiB free"
            if let (Some(a), Some(b)) = (rest.find(" ("), rest.find(") (")) {
                if a + 2 <= b {
                    let name = rest[a + 2..b].to_string();
                    if !p.gpus.contains(&name) {
                        p.gpus.push(name);
                    }
                }
            }
        } else if let Some(rest) = line.split("offloaded ").nth(1) {
            if let Some((n, rest)) = rest.split_once('/') {
                if let (Ok(n), Some(t)) = (n.trim().parse::<u32>(), rest.split_whitespace().next()) {
                    if let Ok(t) = t.parse::<u32>() {
                        p.offloaded = Some((n.min(t), t));
                        weights.clear(); // a later report replaces an earlier one
                    }
                }
            }
        } else if line.contains("model buffer size =") {
            let before = line.split("model buffer size =").next().unwrap_or("");
            let device = before.rsplit(':').next().unwrap_or("").trim().to_string();
            let mib = line
                .split("model buffer size =")
                .nth(1)
                .and_then(|r| r.split_whitespace().next())
                .and_then(|v| v.parse::<f64>().ok());
            if let Some(mib) = mib {
                weights.push((device, mib));
            }
        }
    }
    for (device, mib) in weights {
        if device.starts_with("CPU") {
            p.cpu_mib += mib;
        } else {
            p.gpu_mib += mib;
        }
    }
    p
}

impl LlamaServer {
    /// Start supervising. Each launch re-verifies the files, picks a new port and key, and
    /// publishes the endpoint before the process starts.
    pub fn start(cfg: ServerConfig) -> Self {
        let log_file = cfg.log_file.clone();
        let endpoint: Arc<Mutex<Option<Endpoint>>> = Arc::new(Mutex::new(None));
        let ep = endpoint.clone();
        let progress: Arc<Mutex<Option<LoadProgress>>> = Arc::new(Mutex::new(None));
        let prog = progress.clone();
        let limits = Limits {
            memory_bytes: cfg.memory_limit_bytes,
            cpu_time: Duration::MAX,
            ..Limits::default()
        };
        let policy = cfg.restart.clone();
        let launches = std::sync::atomic::AtomicU32::new(0);
        let scrub = LogScrub::for_config(&cfg);
        let pending_log: Arc<Mutex<Option<std::fs::File>>> = Arc::new(Mutex::new(None));
        let log_slot = pending_log.clone();
        let launch = move || -> Result<Command, String> {
            if let Ok(mut e) = ep.lock() {
                *e = None;
            }
            if let Ok(mut p) = prog.lock() {
                *p = None;
            }
            verify(&cfg.dir, &cfg.manifest).map_err(|e| e.to_string())?;
            if !cfg.model.is_file() {
                return Err(format!("the model file is missing: {}", cfg.model.display()));
            }
            let port = free_port().map_err(|e| format!("no free local port: {e}"))?;
            let key = new_key()?;
            let mut cmd = Command::new(cfg.dir.join(EXE));
            // A cleared environment: llama-server reads many LLAMA_ARG_* variables, and a stray
            // one (say LLAMA_ARG_HOST) must not change where it listens or what it loads.
            cmd.env_clear();
            for k in INHERITED_ENV {
                if let Some(v) = std::env::var_os(k) {
                    cmd.env(k, v);
                }
            }
            cmd.args(args(&cfg, port))
                .env("LLAMA_API_KEY", &key)
                // Child mode: the server reports its loading progress on its output, and exits
                // when its input closes (that is, when Folio goes away). The value is unused.
                .env("LLAMA_SERVER_ROUTER_PORT", "0")
                .current_dir(&cfg.dir)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            match &cfg.log_file {
                Some(p) => {
                    // The log goes through Folio, which takes file paths out of it (audit O6:
                    // the model's path holds the student's user name).
                    let f =
                        std::fs::File::create(p).map_err(|e| format!("server log {}: {e}", p.display()))?;
                    if let Ok(mut slot) = log_slot.lock() {
                        *slot = Some(f);
                    }
                    cmd.stderr(Stdio::piped());
                }
                None => {
                    cmd.stderr(Stdio::null());
                }
            }
            let launch = launches.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            if let Ok(mut e) = ep.lock() {
                *e = Some(Endpoint { port, key, launch });
            }
            Ok(cmd)
        };
        let reader_progress = progress.clone();
        let on_spawn = move |child: &mut std::process::Child| {
            // The input pipe stays with the child (open while it runs); the output is read here.
            if let Some(out) = child.stdout.take() {
                let p = reader_progress.clone();
                std::thread::spawn(move || read_states(out, &p));
            }
            let file = pending_log.lock().ok().and_then(|mut f| f.take());
            if let (Some(err), Some(file)) = (child.stderr.take(), file) {
                let scrub = scrub.clone();
                std::thread::spawn(move || scrub.copy(err, file));
            }
        };
        let sup = Supervisor::start_with_hook(Box::new(launch), policy, Some(limits), Box::new(on_spawn));
        Self {
            sup,
            endpoint,
            progress,
            log_file,
        }
    }

    /// Where the current launch put the model (read from its log; None without a log).
    pub fn placement(&self) -> Option<Placement> {
        placement_from_log(self.log_file.as_ref()?)
    }

    /// Loading progress of the current launch, as the server reports it (None before its first
    /// report, or after a restart until the new launch reports).
    pub fn load_progress(&self) -> Option<LoadProgress> {
        self.progress.lock().ok().and_then(|p| p.clone())
    }

    /// The current launch's endpoint, if a process is (or is about to be) running.
    pub fn endpoint(&self) -> Option<Endpoint> {
        match self.sup.state() {
            SupervisorState::Running => self.endpoint.lock().ok().and_then(|e| e.clone()),
            _ => None,
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.sup.pid()
    }

    pub fn launches(&self) -> u32 {
        self.sup.starts()
    }

    /// Observe the server: supervisor state, then `/health` on the current endpoint.
    pub fn health(&self) -> ServerHealth {
        match self.sup.state() {
            SupervisorState::Refused => ServerHealth::Refused(self.sup.last_error().unwrap_or_default()),
            SupervisorState::GaveUp => ServerHealth::GaveUp(
                self.sup
                    .last_error()
                    .unwrap_or_else(|| "the inference server kept stopping".into()),
            ),
            SupervisorState::Stopped => ServerHealth::Stopped,
            SupervisorState::Backoff => ServerHealth::Restarting,
            SupervisorState::Running => match self.endpoint.lock().ok().and_then(|e| e.clone()) {
                Some(ep) if client::health(&ep) => ServerHealth::Ready,
                _ => ServerHealth::Loading,
            },
        }
    }

    /// Wait until the server answers `/health` as ready, or a terminal state, or `timeout`.
    pub fn wait_ready(&self, timeout: Duration) -> Result<Endpoint, ServerHealth> {
        let until = Instant::now() + timeout;
        loop {
            let h = self.health();
            match &h {
                ServerHealth::Ready => {
                    if let Some(ep) = self.endpoint() {
                        return Ok(ep);
                    }
                }
                ServerHealth::Refused(_) | ServerHealth::GaveUp(_) | ServerHealth::Stopped => return Err(h),
                _ => {}
            }
            if Instant::now() >= until {
                return Err(h);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Kill the running process (e.g. an inference that ignored an abort). It restarts with a new
    /// port and key.
    pub fn kill_current(&self) {
        self.sup.kill_current();
    }

    pub fn stop(self) {
        self.sup.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_reads_the_weights_while_loading_and_listens_locally() {
        let cfg = ServerConfig {
            dir: PathBuf::from("srv"),
            manifest: Manifest {
                name: "llama-server".into(),
                source: String::new(),
                source_sha256: String::new(),
                llama_commit: String::new(),
                native: false,
                sha256: String::new(),
                files: BTreeMap::new(),
            },
            model: PathBuf::from("m.gguf"),
            context_tokens: 4096,
            threads: 4,
            memory_limit_bytes: 1 << 30,
            log_file: None,
            restart: RestartPolicy::default(),
            embedding: false,
            projector: None,
        };
        let a = args(&cfg, 5000);
        // With the default (mapped) mode the reported progress jumps to the end and the real
        // reading happens during the first reply.
        assert!(a.windows(2).any(|w| w[0] == "--load-mode" && w[1] == "none"));
        let host = a.iter().position(|x| x == "--host").expect("host");
        assert_eq!(a[host + 1], "127.0.0.1");
        assert!(a.windows(2).any(|w| w[0] == "--ctx-size" && w[1] == "4096"));
    }

    #[test]
    fn state_lines_are_read_and_everything_else_ignored() {
        let mut out = Vec::new();
        out.extend_from_slice(b"some log line\n");
        out.extend_from_slice(b"cmd_child_to_router:state:{\"state\":\"loading\",\"payload\":{\"stages\":[\"text_model\"],\"current\":\"text_model\",\"value\":0.25}}\n");
        let p = Mutex::new(None);
        read_states(&out[..], &p);
        assert_eq!(
            p.lock().expect("lock").clone(),
            Some(LoadProgress {
                stage: "text_model".into(),
                fraction: 0.25,
                ready: false
            })
        );

        // Junk, an oversized line, broken bytes, bad JSON, an out-of-range value, then ready.
        let mut out = Vec::new();
        out.extend_from_slice(&vec![b'x'; 2 * 1024 * 1024]);
        out.extend_from_slice(b"\n\xff\xfe broken\n");
        out.extend_from_slice(b"cmd_child_to_router:state:{not json\n");
        out.extend_from_slice(b"cmd_child_to_router:state:{\"state\":\"loading\",\"payload\":{\"current\":\"text_model\",\"value\":7.5}}\n");
        let p = Mutex::new(None);
        read_states(&out[..], &p);
        assert_eq!(
            p.lock().expect("lock").as_ref().map(|x| x.fraction),
            Some(1.0),
            "clamped"
        );
        out.extend_from_slice(b"\ncmd_child_to_router:state:{\"state\":\"ready\",\"payload\":{}}\n");
        read_states(&out[..], &p);
        assert!(p.lock().expect("lock").as_ref().is_some_and(|x| x.ready));
    }
}

#[cfg(test)]
mod scrub_tests {
    use super::LogScrub;
    use std::path::PathBuf;

    #[test]
    fn paths_leave_the_log_and_the_device_report_stays() {
        let s = LogScrub::new(vec![
            (PathBuf::from("/home/ada/Models/tiny.gguf"), b"<model>"),
            (PathBuf::from("/home/ada/Models"), b"<model folder>"),
            (PathBuf::from("/home/ada"), b"<home>"),
            (PathBuf::from(r"C:\Users\ada\Models\tiny.gguf"), b"<model>"),
            (PathBuf::from("/"), b"<root>"),
        ]);
        let log = "llama_model_loader: loaded meta data from /home/ada/Models/tiny.gguf (version GGUF V3)\n\
                   load: also /home/ada/Models/other.gguf and /home/ada/.cache\n\
                   win: C:\\Users\\ada\\Models\\tiny.gguf and C:/Users/ada/Models/tiny.gguf\n\
                   0.00.400 I load_tensors: offloaded 37/37 layers to GPU\n";
        let mut out = Vec::new();
        s.copy(log.as_bytes(), &mut out);
        let out = String::from_utf8(out).expect("utf8");
        assert!(!out.contains("ada"), "{out}");
        assert!(out.contains("from <model> (version"), "{out}");
        assert!(
            out.contains("<model folder>/other.gguf and <home>/.cache"),
            "{out}"
        );
        assert!(out.contains("win: <model> and <model>"), "{out}");
        assert_eq!(super::parse_placement(&out).offloaded, Some((37, 37)));
    }
}

#[cfg(test)]
mod placement_tests {
    use super::parse_placement;

    #[test]
    fn a_model_fully_on_the_gpu_is_reported_with_its_device_and_layers() {
        // As the pinned server writes it (llama.cpp src/llama.cpp and src/llama-model.cpp), with
        // the fitting pass first and the real load second.
        let log = "\
0.00.020 I load_backend: loaded Vulkan backend from C:\\app\\ggml-vulkan.dll
0.00.300 I llama_model_load_from_file_impl: using device Vulkan0 (NVIDIA GeForce RTX 4090 Laptop GPU) (unknown id) - 15720 MiB free
0.00.400 I load_tensors: offloaded 20/37 layers to GPU
0.00.401 I load_tensors:      Vulkan0 model buffer size =  2000.00 MiB
0.00.402 I load_tensors:   CPU_Mapped model buffer size =  2500.00 MiB
0.01.300 I llama_model_load_from_file_impl: using device Vulkan0 (NVIDIA GeForce RTX 4090 Laptop GPU) (unknown id) - 15720 MiB free
0.01.400 I load_tensors: offloaded 37/37 layers to GPU
0.01.401 I load_tensors:      Vulkan0 model buffer size =  4403.49 MiB
0.01.402 I load_tensors:   CPU_Mapped model buffer size =   292.36 MiB
";
        let p = parse_placement(log);
        assert_eq!(p.gpus, vec!["NVIDIA GeForce RTX 4090 Laptop GPU".to_string()]);
        assert_eq!(p.offloaded, Some((37, 37)), "the last report wins");
        assert!(
            (p.gpu_mib - 4403.49).abs() < 0.01 && (p.cpu_mib - 292.36).abs() < 0.01,
            "{p:?}"
        );
    }

    #[test]
    fn a_log_with_bytes_that_are_not_text_still_gives_the_placement() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("server.log");
        let mut log = b"0.00.400 I load_tensors: offloaded 37/37 layers to GPU\n".to_vec();
        log.extend_from_slice(&[0xE2, 0x82]); // a character cut in half, as the 8 MiB cut can leave
        std::fs::write(&path, log).expect("write");
        let p = super::placement_from_log(&path).expect("placement");
        assert_eq!(p.offloaded, Some((37, 37)));
        assert!(super::placement_from_log(&dir.path().join("none.log")).is_none());
    }

    #[test]
    fn a_model_on_the_cpu_says_so() {
        let log = "0.00.103 I load_tensors:   CPU_Mapped model buffer size =    15.94 MiB\n";
        let p = parse_placement(log);
        assert!(p.gpus.is_empty() && p.offloaded.is_none());
        assert_eq!(p.gpu_mib, 0.0);
        assert!((p.cpu_mib - 15.94).abs() < 0.01);
    }
}

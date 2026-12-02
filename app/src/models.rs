//! The model runtime in the app (T4.2-T4.4 wiring): which model the local server runs, started
//! and stopped only by the user, with the admission check before every load.
//!
//! * The server's files are checked against the manifest **compiled into this build** (written
//!   by tools/build_llama_server.py, embedded by build.rs), never against a file on disk.
//! * Loading is refused, with the numbers, when the estimate does not fit in memory free right
//!   now (minus the reserve), or when the model file moved or changed since it was registered.
//! * A watcher reports every change of state (loading, ready, restarting, gave up) to the window,
//!   so a crash shows in the status bar without the UI having to ask.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use csm::{kinds, ErrorCode, ErrorEnvelope, Id, ModelFileState, RuntimeBuild, RuntimeState, RuntimeStatus};
use domain::models::{self, ModelRecord};
use inference::{LlamaServer, Manifest, ServerConfig, ServerHealth};
use runtime::RestartPolicy;

/// The server manifest recorded when this build was made, if the build included the server.
pub fn built_manifest() -> Option<Manifest> {
    option_env!("FOLIO_LLAMA_MANIFEST").and_then(|j| Manifest::parse(j).ok())
}

/// Find the bundled server folder: `FOLIO_LLAMA`, the installed resources, next to the
/// program, and (development builds only) the source tree. The folder is verified at each launch.
pub fn locate_server(resource_dir: Option<&Path>) -> Option<PathBuf> {
    let mut c: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("FOLIO_LLAMA") {
        c.push(PathBuf::from(p));
    }
    if let Some(r) = resource_dir {
        c.push(r.join("llama"));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        c.push(dir.join("llama"));
    }
    #[cfg(debug_assertions)]
    c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("resources/llama"));
    c.into_iter().find(|p| p.join(inference::EXE).is_file())
}

pub type StatusSink = Arc<dyn Fn(&RuntimeStatus) + Send + Sync>;

struct Loaded {
    server: Arc<LlamaServer>,
    model_id: Id<kinds::ModelProfile>,
    context: u64,
    threads: u32,
    watching: Arc<AtomicBool>,
    /// Started with a vision projector (`--mmproj`): it accepts pictures.
    projector: bool,
}

pub struct ModelRuntime {
    dir: Option<PathBuf>,
    manifest: Option<Manifest>,
    logs: PathBuf,
    loaded: Mutex<Option<Loaded>>,
    sink: Mutex<Option<StatusSink>>,
    /// A second server in embedding mode, for the embeddings role (started on first use).
    embedder: Mutex<Option<Embedder>>,
}

struct Embedder {
    model_id: Id<kinds::ModelProfile>,
    file: (u64, i64),
    context: u64,
    server: Arc<LlamaServer>,
}

/// Context the embedding server is started with: passages are short, so a small one suffices.
pub const EMBED_CONTEXT: u64 = 2048;

fn refuse(summary: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, summary, "runtime")
}

/// Sizes as Windows shows them (1 GB = 1024³ bytes), in MB below a gigabyte.
fn gb(b: u64) -> String {
    const G: f64 = 1024.0 * 1024.0 * 1024.0;
    if b as f64 >= G {
        format!("{:.1} GB", b as f64 / G)
    } else {
        format!("{} MB", ((b as f64 / (1024.0 * 1024.0)).round() as u64).max(1))
    }
}

fn state_of(h: &ServerHealth) -> (RuntimeState, Option<String>) {
    match h {
        ServerHealth::Loading => (RuntimeState::Loading, None),
        ServerHealth::Ready => (RuntimeState::Ready, None),
        ServerHealth::Restarting => (RuntimeState::Restarting, None),
        ServerHealth::Stopped => (RuntimeState::Idle, None),
        ServerHealth::GaveUp(w) => (RuntimeState::GaveUp, Some(w.clone())),
        ServerHealth::Refused(w) => (RuntimeState::Refused, Some(w.clone())),
    }
}

impl ModelRuntime {
    pub fn new(dir: Option<PathBuf>, manifest: Option<Manifest>, logs: PathBuf) -> Self {
        Self {
            dir,
            manifest,
            logs,
            loaded: Mutex::new(None),
            sink: Mutex::new(None),
            embedder: Mutex::new(None),
        }
    }

    /// The embedding server for `model` (an embedding GGUF), started in embedding mode on first
    /// use and kept running; a different model (or a changed file) replaces it. Returns its
    /// endpoint and the context it was started with. Loopback only, like the chat server.
    pub fn embedding_endpoint(
        &self,
        model: &ModelRecord,
        available_bytes: u64,
        threads: u32,
    ) -> Result<(inference::Endpoint, u64), ErrorEnvelope> {
        let (Some(dir), Some(manifest)) = (self.dir.clone(), self.manifest.clone()) else {
            return Err(refuse(
                "The local model server is not included in this build of Folio.",
            ));
        };
        if model.summary.file_state != ModelFileState::Present {
            return Err(refuse(
                "The embedding model's file moved or changed since it was registered. Register it again.",
            ));
        }
        let file = (model.summary.file_size, model.file_mtime_ms);
        let mut slot = self
            .embedder
            .lock()
            .map_err(|_| refuse("The embedding server is unavailable."))?;
        let reuse = slot
            .as_ref()
            .is_some_and(|e| e.model_id == model.summary.id && e.file == file);
        if !reuse {
            if let Some(old) = slot.take() {
                match Arc::try_unwrap(old.server) {
                    Ok(s) => s.stop(),
                    Err(shared) => shared.kill_current(),
                }
            }
            let context = model
                .summary
                .trained_context
                .map_or(EMBED_CONTEXT, |t| t.min(EMBED_CONTEXT))
                .max(models::MIN_CONTEXT.min(EMBED_CONTEXT));
            let a = models::admission(model, context, available_bytes);
            if !a.fits {
                return Err(refuse(&format!(
                    "The embedding model needs about {} and {} is free. Choose a smaller embedding model.",
                    gb(a.estimate.total_bytes),
                    gb(a.available_bytes)
                )));
            }
            let cfg = ServerConfig {
                dir,
                manifest,
                model: PathBuf::from(&model.summary.path),
                context_tokens: u32::try_from(context).unwrap_or(u32::MAX),
                threads: threads.max(1),
                memory_limit_bytes: usize::try_from(
                    a.estimate.total_bytes + a.estimate.total_bytes / 4 + (512 << 20),
                )
                .unwrap_or(usize::MAX),
                log_file: Some(self.logs.join("llama-server-embed.log")),
                restart: RestartPolicy::default(),
                embedding: true,
                projector: None,
            };
            *slot = Some(Embedder {
                model_id: model.summary.id,
                file,
                context,
                server: Arc::new(LlamaServer::start(cfg)),
            });
        }
        let e = slot
            .as_ref()
            .ok_or_else(|| refuse("The embedding server is unavailable."))?;
        let (server, context) = (e.server.clone(), e.context);
        drop(slot);
        let ep = server.wait_ready(Duration::from_secs(120)).map_err(|h| {
            refuse(&format!(
                "The embedding model did not start ({h:?}). Check that it is an embedding model."
            ))
        })?;
        Ok((ep, context))
    }

    /// Where state changes are reported (the shell emits them to the window).
    /// The runtime as this build has it: what was built (if anything) and whether every file in
    /// its folder still matches the build record (each file hashed now).
    pub fn facts(&self) -> inference::doctor::RuntimeFacts {
        match (&self.dir, &self.manifest) {
            (Some(dir), Some(m)) => inference::doctor::RuntimeFacts {
                commit: Some(m.llama_commit.clone()),
                source: Some(m.source.clone()),
                files: m.files.len(),
                verified: inference::verify(dir, m).map_err(|e| e.to_string()),
            },
            (None, Some(m)) => inference::doctor::RuntimeFacts {
                commit: Some(m.llama_commit.clone()),
                source: Some(m.source.clone()),
                files: m.files.len(),
                verified: Err("the runtime's folder was not found".into()),
            },
            _ => inference::doctor::RuntimeFacts {
                commit: None,
                source: None,
                files: 0,
                verified: Err("not installed".into()),
            },
        }
    }

    pub fn set_sink(&self, sink: StatusSink) {
        if let Ok(mut s) = self.sink.lock() {
            *s = Some(sink);
        }
    }

    fn installed(&self) -> Option<RuntimeBuild> {
        match (&self.dir, &self.manifest) {
            (Some(_), Some(m)) => Some(RuntimeBuild {
                llama_commit: m.llama_commit.clone(),
                source: m.source.clone(),
                files: u32::try_from(m.files.len()).unwrap_or(u32::MAX),
            }),
            _ => None,
        }
    }

    pub fn status(&self) -> RuntimeStatus {
        let installed = self.installed();
        let loaded = self.loaded.lock().ok();
        match loaded.as_ref().and_then(|l| l.as_ref()) {
            None => RuntimeStatus {
                state: if installed.is_some() {
                    RuntimeState::Idle
                } else {
                    RuntimeState::NotInstalled
                },
                installed,
                detail: None,
                model_id: None,
                context: None,
                launches: 0,
                load_fraction: None,
                placement: None,
            },
            Some(l) => {
                let (state, detail) = state_of(&l.server.health());
                RuntimeStatus {
                    installed,
                    state,
                    detail,
                    model_id: Some(l.model_id),
                    context: Some(l.context),
                    launches: l.server.launches(),
                    load_fraction: loading_fraction(state, &l.server),
                    placement: placement_of(state, &l.server),
                }
            }
        }
    }

    /// The running server, for inference (M5).
    pub fn server(&self) -> Option<Arc<LlamaServer>> {
        self.loaded
            .lock()
            .ok()
            .and_then(|l| l.as_ref().map(|l| l.server.clone()))
    }

    pub fn loaded_model(&self) -> Option<Id<kinds::ModelProfile>> {
        self.loaded
            .lock()
            .ok()
            .and_then(|l| l.as_ref().map(|l| l.model_id))
    }

    /// Start the server with `model` at `context` tokens, after the checks. Replaces any model
    /// already loaded.
    pub fn load(
        &self,
        model: &ModelRecord,
        context: u64,
        available_bytes: u64,
        threads: u32,
    ) -> Result<RuntimeStatus, ErrorEnvelope> {
        self.load_with_projector(model, context, available_bytes, threads, None)
    }

    /// Is the loaded model started with a vision projector, so it can read pictures?
    pub fn loaded_vision(&self) -> Option<Id<kinds::ModelProfile>> {
        self.loaded
            .lock()
            .ok()
            .and_then(|l| l.as_ref().filter(|l| l.projector).map(|l| l.model_id))
    }

    /// As [`Self::load`], with a vision projector (Glass Screen) when the model has one.
    pub fn load_with_projector(
        &self,
        model: &ModelRecord,
        context: u64,
        available_bytes: u64,
        threads: u32,
        projector: Option<PathBuf>,
    ) -> Result<RuntimeStatus, ErrorEnvelope> {
        let (Some(dir), Some(manifest)) = (self.dir.clone(), self.manifest.clone()) else {
            return Err(refuse(
                "The local model server is not included in this build of Folio.",
            ));
        };
        if !(models::MIN_CONTEXT..=models::MAX_CONTEXT).contains(&context) {
            return Err(refuse(&format!(
                "Choose a context between {} and {} tokens.",
                models::MIN_CONTEXT,
                models::MAX_CONTEXT
            )));
        }
        match model.summary.file_state {
            ModelFileState::Present => {}
            ModelFileState::Missing => return Err(refuse(
                "The model file is no longer where it was registered. Register it again from its new place.",
            )),
            ModelFileState::Changed => {
                return Err(refuse(
                    "The model file changed since it was registered. Register it again before loading it.",
                ))
            }
        }
        let a = models::admission(model, context, available_bytes);
        if !a.fits {
            return Err(refuse(&format!(
                "Not loaded: at {} tokens this model needs about {} (weights {}, attention cache {}, working memory {}), \
                 and {} is free with {} kept for Windows and other programs. Try a shorter context or a smaller model.",
                context,
                gb(a.estimate.total_bytes),
                gb(a.estimate.weights_bytes),
                gb(a.estimate.kv_cache_bytes),
                gb(a.estimate.overhead_bytes),
                gb(a.available_bytes),
                gb(a.reserve_bytes),
            )));
        }
        self.unload();
        let cfg = ServerConfig {
            dir,
            manifest,
            model: PathBuf::from(&model.summary.path),
            context_tokens: u32::try_from(context).unwrap_or(u32::MAX),
            threads: threads.max(1),
            // The estimate plus a margin: a hard limit that only a runaway would reach.
            memory_limit_bytes: usize::try_from(
                a.estimate.total_bytes + a.estimate.total_bytes / 4 + (512 << 20),
            )
            .unwrap_or(usize::MAX),
            log_file: Some(self.logs.join("llama-server.log")),
            restart: RestartPolicy::default(),
            embedding: false,
            projector: projector.clone(),
        };
        let server = Arc::new(LlamaServer::start(cfg));
        let watching = Arc::new(AtomicBool::new(true));
        let l = Loaded {
            server: server.clone(),
            model_id: model.summary.id,
            context,
            threads: threads.max(1),
            watching: watching.clone(),
            projector: projector.is_some(),
        };
        if let Ok(mut slot) = self.loaded.lock() {
            *slot = Some(l);
        }
        self.watch(server, model.summary.id, context, watching);
        Ok(self.status())
    }

    /// Stop the server, if one is running.
    pub fn unload(&self) {
        let taken = self.loaded.lock().ok().and_then(|mut l| l.take());
        if let Some(l) = taken {
            l.watching.store(false, Ordering::SeqCst);
            match Arc::try_unwrap(l.server) {
                Ok(s) => s.stop(),
                Err(shared) => shared.kill_current(), // still in use; the last holder stops it
            }
            self.report(&self.status());
        }
    }

    fn report(&self, s: &RuntimeStatus) {
        if let Some(sink) = self.sink.lock().ok().and_then(|s| s.clone()) {
            sink(s);
        }
    }

    fn watch(
        &self,
        server: Arc<LlamaServer>,
        model_id: Id<kinds::ModelProfile>,
        context: u64,
        on: Arc<AtomicBool>,
    ) {
        let sink = self.sink.lock().ok().and_then(|s| s.clone());
        let installed = self.installed();
        std::thread::spawn(move || {
            let mut last: Option<(RuntimeState, Option<String>, u32, Option<u32>)> = None;
            while on.load(Ordering::SeqCst) {
                let (state, detail) = state_of(&server.health());
                let fraction = loading_fraction(state, &server);
                // Report progress in whole percents (the server updates about 5 times a second).
                let now = (
                    state,
                    detail.clone(),
                    server.launches(),
                    fraction.map(|f| (f * 100.0).round() as u32),
                );
                if last.as_ref() != Some(&now) {
                    if !on.load(Ordering::SeqCst) {
                        break;
                    }
                    tracing::info!(?state, launches = now.2, "model runtime");
                    if let Some(s) = &sink {
                        s(&RuntimeStatus {
                            installed: installed.clone(),
                            state,
                            detail,
                            model_id: Some(model_id),
                            context: Some(context),
                            launches: now.2,
                            load_fraction: fraction,
                            placement: placement_of(state, &server),
                        });
                    }
                    last = Some(now);
                }
                if matches!(state, RuntimeState::GaveUp | RuntimeState::Refused) {
                    break; // terminal until the user acts
                }
                // Quick while starting (so "ready" shows promptly), slower once settled.
                let pause = if matches!(state, RuntimeState::Loading | RuntimeState::Restarting) {
                    100
                } else {
                    400
                };
                std::thread::sleep(Duration::from_millis(pause));
            }
        });
    }
}

impl Drop for ModelRuntime {
    fn drop(&mut self) {
        self.unload();
        if let Some(e) = self.embedder.lock().ok().and_then(|mut e| e.take()) {
            match Arc::try_unwrap(e.server) {
                Ok(s) => s.stop(),
                Err(shared) => shared.kill_current(),
            }
        }
    }
}

/// The server's own loading fraction, while it is loading (never invented: None until it reports).
/// Where the model is, once it is loaded (the server's load report).
fn placement_of(state: RuntimeState, server: &LlamaServer) -> Option<csm::ModelPlacement> {
    if state != RuntimeState::Ready {
        return None;
    }
    let p = server.placement()?;
    Some(csm::ModelPlacement {
        gpus: p.gpus,
        gpu_layers: p.offloaded.map(|o| o.0),
        total_layers: p.offloaded.map(|o| o.1),
        gpu_mib: p.gpu_mib.round() as u64,
        cpu_mib: p.cpu_mib.round() as u64,
    })
}

fn loading_fraction(state: RuntimeState, server: &LlamaServer) -> Option<f32> {
    match state {
        RuntimeState::Loading => server.load_progress().filter(|p| !p.ready).map(|p| p.fraction),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------
// Benchmark (T4.5)

/// Measured runs after one warm-up run.
pub const BENCH_RUNS: u32 = 3;
/// Tokens written per run.
pub const BENCH_TOKENS: u32 = 128;

/// A fixed prompt of a few hundred tokens: the same text every time, so runs compare.
pub fn bench_prompt() -> String {
    let para = "Field survey notes, section {n}. The team measured water depth, temperature and \
        sediment at each station along the river, recording the time, the instrument used and any \
        conditions that could affect the reading. Samples were sealed, labelled and logged before \
        moving on, and every observation was checked against the previous day's figures.";
    (1..=6)
        .map(|n| para.replace("{n}", &n.to_string()))
        .collect::<Vec<_>>()
        .join("\n\n")
        + "\n\nSummarize what the notes say about how readings were recorded."
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    match v.len() {
        0 => 0.0,
        n if n % 2 == 1 => v[n / 2],
        n => (v[n / 2 - 1] + v[n / 2]) / 2.0,
    }
}

/// How the benchmark task measures: the loaded server, one warm-up and [`BENCH_RUNS`] runs of a
/// fixed prompt and length with the prompt cache off; the server's own timings, median taken;
/// the server's peak memory sampled while it runs.
pub fn benchmarker(rt: Arc<ModelRuntime>) -> domain::models::Benchmarker {
    use domain::scheduler::JobFailure;
    use inference::adapter::{chat, ChatRequest, InferError, Message};
    Arc::new(move |ctx, m| {
        let fail = |s: &str| JobFailure::Failed(s.to_string());
        let (server, context, threads) = {
            let l = rt
                .loaded
                .lock()
                .map_err(|_| fail("The model runtime is unavailable."))?;
            match l.as_ref() {
                Some(l) if l.model_id == m.summary.id => (l.server.clone(), l.context, l.threads),
                _ => {
                    return Err(fail(
                        "Load this model first: the benchmark measures it as loaded.",
                    ))
                }
            }
        };
        let llama_commit = rt
            .manifest
            .as_ref()
            .map(|x| x.llama_commit.clone())
            .unwrap_or_default();
        let ep = server
            .wait_ready(Duration::from_secs(600))
            .map_err(|_| fail("The model server is not ready."))?;

        // Peak memory, sampled every 200 ms while measuring.
        let peak = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let sampling = Arc::new(AtomicBool::new(true));
        let sampler = server.pid().map(|pid| {
            let (peak, on) = (peak.clone(), sampling.clone());
            std::thread::spawn(move || {
                while on.load(Ordering::SeqCst) {
                    if let Some(b) = runtime::hardware::process_memory(pid) {
                        peak.fetch_max(b, Ordering::SeqCst);
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            })
        });

        let prompt = bench_prompt();
        let total = u64::from(BENCH_RUNS) + 1;
        let (mut p_tps, mut g_tps) = (Vec::new(), Vec::new());
        let (mut p_tokens, mut g_tokens) = (0u64, 0u64);
        let mut outcome = Ok(());
        for run in 0..total {
            if ctx.cancel_requested() {
                outcome = Err(JobFailure::Cancelled);
                break;
            }
            let mut req = ChatRequest::new(vec![Message::user(prompt.clone())]);
            req.max_tokens = BENCH_TOKENS;
            req.temperature = 0.0;
            req.seed = Some(1);
            req.cache_prompt = false;
            req.ignore_eos = true;
            let cancel = inference::http::Cancel::new();
            let res = chat(&ep, &req, &cancel, |_| {
                if ctx.cancel_requested() {
                    cancel.cancel();
                }
            });
            let t = match res {
                Ok(c) => c.timings,
                Err(InferError::Cancelled) => {
                    outcome = Err(JobFailure::Cancelled);
                    break;
                }
                Err(e) => {
                    outcome = Err(JobFailure::Failed(format!("The benchmark run failed: {e}")));
                    break;
                }
            };
            let Some(t) = t.filter(|t| t.prompt_ms > 0.0 && t.predicted_ms > 0.0) else {
                outcome = Err(fail("The model server did not report its timings."));
                break;
            };
            if run > 0 {
                p_tps.push(t.prompt_tokens as f64 * 1000.0 / t.prompt_ms);
                g_tps.push(t.predicted_tokens as f64 * 1000.0 / t.predicted_ms);
                p_tokens = t.prompt_tokens;
                g_tokens = t.predicted_tokens;
            }
            if let Err(e) = ctx.progress(run + 1, Some(total)) {
                outcome = Err(e);
                break;
            }
        }
        sampling.store(false, Ordering::SeqCst);
        if let Some(h) = sampler {
            let _ = h.join();
        }
        outcome?;
        let peak = peak.load(Ordering::SeqCst);
        Ok(domain::models::Measured {
            context,
            threads,
            llama_commit,
            runs: BENCH_RUNS,
            prompt_tokens: p_tokens,
            prompt_tps: median(p_tps),
            generated_tokens: g_tokens,
            generation_tps: median(g_tps),
            peak_memory_bytes: (peak > 0).then_some(peak),
        })
    })
}

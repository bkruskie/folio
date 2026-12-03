//! The real llama-server under supervision (T4.2). Needs the built server and the tiny test model:
//!   python3 tools/build_llama_server.py && python3 tools/make_test_model.py

use std::path::{Path, PathBuf};
use std::time::Duration;

use inference::client::post_json;
use inference::{LlamaServer, Manifest, ServerConfig, ServerHealth};
use runtime::RestartPolicy;
use serde_json::json;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn server_dir() -> PathBuf {
    let d = std::env::var_os("FOLIO_LLAMA").map_or_else(|| root().join("app/resources/llama"), PathBuf::from);
    assert!(
        d.join("manifest.json").is_file(),
        "llama-server missing at {}: run `python3 tools/build_llama_server.py`",
        d.display()
    );
    d
}

fn model() -> PathBuf {
    let m = root().join("target/test-model/tiny-llama.gguf");
    assert!(
        m.is_file(),
        "test model missing: run `python3 tools/make_test_model.py`"
    );
    m
}

fn manifest(dir: &Path) -> Manifest {
    Manifest::parse(&std::fs::read_to_string(dir.join("manifest.json")).expect("manifest")).expect("parse")
}

fn config(dir: PathBuf, manifest: Manifest) -> ServerConfig {
    ServerConfig {
        dir,
        manifest,
        model: model(),
        context_tokens: 256,
        threads: 1,
        memory_limit_bytes: 1 << 30,
        log_file: None,
        restart: RestartPolicy {
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(400),
            max_consecutive_failures: 4,
            healthy_after: Duration::from_secs(5),
        },
        embedding: false,
        projector: None,
    }
}

/// A private copy of the server folder that a test may damage.
fn copy_of_server() -> (tempfile::TempDir, Manifest) {
    let src = server_dir();
    let m = manifest(&src);
    let d = tempfile::tempdir().expect("tmp");
    for e in std::fs::read_dir(&src).expect("read") {
        let e = e.expect("entry");
        std::fs::copy(e.path(), d.path().join(e.file_name())).expect("copy");
    }
    (d, m)
}

const READY: Duration = Duration::from_secs(60);

#[test]
fn starts_on_loopback_and_requires_the_launch_key() {
    // Stray variables that llama-server would honour must not reach it: one that turns on an
    // endpoint Folio does not ask for, and another key.
    std::env::set_var("LLAMA_ARG_ENDPOINT_METRICS", "1");
    std::env::set_var("LLAMA_ARG_HOST", "0.0.0.0");
    std::env::set_var("LLAMA_API_KEY", "attacker-chosen");
    let dir = server_dir();
    let m = manifest(&dir);
    let s = LlamaServer::start(config(dir, m));
    let ep = s.wait_ready(READY).expect("ready");
    assert_eq!(ep.key.len(), 64, "256-bit key");

    let body = json!({"prompt": "hello", "n_predict": 4, "temperature": 0});
    let (status, _) = post_json(&ep, "/completion", &body, false, Duration::from_secs(30)).expect("http");
    assert_eq!(status, 401, "a request without the key is refused");
    let mut wrong = ep.clone();
    wrong.key = "0".repeat(64);
    let (status, _) = post_json(&wrong, "/completion", &body, true, Duration::from_secs(30)).expect("http");
    assert_eq!(status, 401, "a wrong key is refused");
    let (status, text) = post_json(&ep, "/completion", &body, true, Duration::from_secs(60)).expect("http");
    assert_eq!(status, 200, "{text}");
    let v: serde_json::Value = serde_json::from_str(&text).expect("json");
    assert!(v["content"].is_string());
    let (status, _) = inference::client::get_json(&ep, "/metrics", Duration::from_secs(10)).expect("http");
    assert_ne!(
        status, 200,
        "an inherited LLAMA_ARG_* variable reached the server"
    );

    #[cfg(target_os = "linux")]
    assert_eq!(
        listen_addresses(ep.port),
        vec!["127.0.0.1".to_string()],
        "listens on loopback only"
    );
    s.stop();
}

/// Audit 2026-12: the server runs at log verbosity 4 (for its device report), and its standard
/// error goes to Folio's logs folder. Prompts hold the student's paper and source passages, so
/// neither a prompt nor an answer may reach that log. (llama.cpp prints request bodies at debug
/// level; this pins that the pinned build at Folio's verbosity does not.)
#[test]
fn prompts_and_answers_never_reach_the_server_log() {
    let dir = server_dir();
    let m = manifest(&dir);
    let logs = tempfile::tempdir().expect("tmp");
    let log = logs.path().join("llama-server.log");
    let mut cfg = config(dir, m);
    cfg.log_file = Some(log.clone());
    let s = LlamaServer::start(cfg);
    let ep = s.wait_ready(READY).expect("ready");
    let canary = "CANARYPRIVATEPROMPTQ7Z";
    let body =
        json!({"prompt": format!("{canary} the student's paragraph"), "n_predict": 8, "temperature": 0});
    let (status, text) = post_json(&ep, "/completion", &body, true, Duration::from_secs(60)).expect("http");
    assert_eq!(status, 200, "{text}");
    let answer: serde_json::Value = serde_json::from_str(&text).expect("json");
    let answer = answer["content"].as_str().unwrap_or_default().trim().to_string();
    let chat = json!({"messages": [{"role": "user", "content": format!("{canary} chat")}], "max_tokens": 4});
    let (status, _) =
        post_json(&ep, "/v1/chat/completions", &chat, true, Duration::from_secs(60)).expect("http");
    assert_eq!(status, 200);
    s.stop();
    let written = std::fs::read_to_string(&log).expect("the server wrote its log");
    assert!(written.lines().count() > 10, "the log is the server's own report");
    assert!(!written.contains(canary), "a prompt reached the server log");
    // Audit O6: no file path either (the model's path holds the user's name).
    let model = model();
    assert!(
        !written.contains(&*model.to_string_lossy()),
        "the model's path reached the server log"
    );
    assert!(
        written.contains("<model>"),
        "the server did name its model; Folio replaced the path"
    );
    if let Some(parent) = model.parent() {
        assert!(
            !written.contains(&*parent.to_string_lossy()),
            "a folder reached the log"
        );
    }
    // The tiny model's answer is noise; only look for it when it is long enough to be unique.
    if answer.chars().count() >= 12 {
        assert!(!written.contains(&answer), "an answer reached the server log");
    }
}

#[test]
fn the_server_reports_its_own_loading_progress() {
    let dir = server_dir();
    let m = manifest(&dir);
    let s = LlamaServer::start(config(dir, m));
    s.wait_ready(READY).expect("ready");
    let p = s.load_progress().expect("the server reported");
    assert!(p.ready && (p.fraction - 1.0).abs() < f32::EPSILON, "{p:?}");
    // Restarted: progress starts again for the new launch.
    s.kill_current();
    let t = std::time::Instant::now();
    while s.launches() < 2 && t.elapsed() < READY {
        std::thread::sleep(Duration::from_millis(10));
    }
    s.wait_ready(READY).expect("ready again");
    // The new launch's progress is read by the next poll: give it a moment.
    let t = std::time::Instant::now();
    while !s.load_progress().is_some_and(|p| p.ready) && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        s.load_progress().is_some_and(|p| p.ready),
        "{:?}",
        s.load_progress()
    );
    s.stop();
}

#[test]
fn a_killed_server_restarts_with_a_new_port_and_key() {
    let dir = server_dir();
    let m = manifest(&dir);
    let s = LlamaServer::start(config(dir, m));
    let first = s.wait_ready(READY).expect("ready");
    let pid = s.pid().expect("pid");
    s.kill_current();
    let t = std::time::Instant::now();
    let second = loop {
        if let Ok(ep) = s.wait_ready(Duration::from_secs(1)) {
            if ep.launch > first.launch {
                break ep;
            }
        }
        assert!(t.elapsed() < READY, "restarted in time");
    };
    assert_ne!(s.pid(), Some(pid));
    assert_ne!(second.key, first.key, "a fresh key per launch");
    assert_eq!(second.launch, first.launch + 1);
    // The old key does not work on the new launch.
    let mut old = second.clone();
    old.key = first.key.clone();
    let (status, _) = post_json(
        &old,
        "/completion",
        &json!({"prompt": "x", "n_predict": 1}),
        true,
        Duration::from_secs(30),
    )
    .expect("http");
    assert_eq!(status, 401);
    s.stop();
}

#[test]
fn a_changed_library_refuses_to_launch() {
    let (d, m) = copy_of_server();
    let lib = std::fs::read_dir(d.path())
        .expect("read")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().contains("ggml"))
        })
        .expect("a library");
    let mut bytes = std::fs::read(&lib).expect("read");
    let i = bytes.len() / 2;
    bytes[i] ^= 0x01;
    std::fs::write(&lib, bytes).expect("write");
    let s = LlamaServer::start(config(d.path().to_path_buf(), m));
    match s.wait_ready(Duration::from_secs(10)) {
        Err(ServerHealth::Refused(why)) => assert!(why.contains("has changed"), "{why}"),
        other => panic!("must refuse: {other:?}"),
    }
    assert_eq!(s.launches(), 0, "nothing was started");
    assert!(s.pid().is_none());
}

#[test]
fn a_planted_library_refuses_to_launch() {
    let (d, m) = copy_of_server();
    let name = if cfg!(windows) {
        "ggml-cpu-planted.dll"
    } else {
        "libggml-cpu-planted.so"
    };
    std::fs::write(d.path().join(name), b"not ours").expect("write");
    let s = LlamaServer::start(config(d.path().to_path_buf(), m));
    match s.wait_ready(Duration::from_secs(10)) {
        Err(ServerHealth::Refused(why)) => assert!(why.contains("unexpected file"), "{why}"),
        other => panic!("must refuse: {other:?}"),
    }
    assert_eq!(s.launches(), 0);
}

#[test]
fn a_missing_model_is_refused_not_retried() {
    let dir = server_dir();
    let m = manifest(&dir);
    let mut cfg = config(dir, m);
    cfg.model = PathBuf::from("/nonexistent/model.gguf");
    let s = LlamaServer::start(cfg);
    match s.wait_ready(Duration::from_secs(10)) {
        Err(ServerHealth::Refused(why)) => assert!(why.contains("model file is missing"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_model_that_will_not_load_ends_in_gave_up() {
    let dir = server_dir();
    let m = manifest(&dir);
    let bad = tempfile::NamedTempFile::new().expect("tmp");
    std::fs::write(bad.path(), b"GGUF but not really").expect("write");
    let mut cfg = config(dir, m);
    cfg.model = bad.path().to_path_buf();
    let s = LlamaServer::start(cfg);
    match s.wait_ready(Duration::from_secs(30)) {
        Err(ServerHealth::GaveUp(_)) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(s.launches(), 4, "tried, backed off, gave up");
}

/// Local addresses listening on `port` (from /proc/net/tcp and tcp6).
#[cfg(target_os = "linux")]
fn listen_addresses(port: u16) -> Vec<String> {
    let mut out = Vec::new();
    for (file, v6) in [("/proc/net/tcp", false), ("/proc/net/tcp6", true)] {
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for line in text.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 || cols[3] != "0A" {
                continue; // not LISTEN
            }
            let (addr, p) = cols[1].split_once(':').unwrap_or_default();
            if u16::from_str_radix(p, 16).ok() != Some(port) {
                continue;
            }
            if v6 {
                out.push(format!("v6:{addr}"));
            } else if let Ok(n) = u32::from_str_radix(addr, 16) {
                out.push(std::net::Ipv4Addr::from(n.swap_bytes()).to_string());
            }
        }
    }
    out
}

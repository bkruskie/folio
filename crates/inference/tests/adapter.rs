//! The inference adapter against the real pinned server (T4.4). The test model has random weights:
//! its text is meaningless, which makes it a hard test of the schema constraint (nothing but the
//! grammar keeps it on track) and a realistic one for streaming and cancellation.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use inference::adapter::{cancel_and_confirm, chat, CancelOutcome, ChatRequest, Finish, InferError, Message};
use inference::http::Cancel;
use inference::{schema, LlamaServer, Manifest, ServerConfig};
use runtime::RestartPolicy;
use serde_json::{json, Value};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn server(context: u32) -> LlamaServer {
    let dir =
        std::env::var_os("FOLIO_LLAMA").map_or_else(|| root().join("app/resources/llama"), PathBuf::from);
    let manifest = Manifest::parse(
        &std::fs::read_to_string(dir.join("manifest.json")).expect("run tools/build_llama_server.py"),
    )
    .expect("manifest");
    let model = root().join("target/test-model/tiny-llama.gguf");
    assert!(model.is_file(), "run tools/make_test_model.py");
    let s = LlamaServer::start(ServerConfig {
        dir,
        manifest,
        model,
        context_tokens: context,
        threads: 1,
        memory_limit_bytes: 2 << 30,
        log_file: None,
        restart: RestartPolicy {
            initial_backoff: Duration::from_millis(50),
            max_backoff: Duration::from_millis(400),
            max_consecutive_failures: 4,
            healthy_after: Duration::from_secs(5),
        },
        embedding: false,
        projector: None,
    });
    s.wait_ready(Duration::from_secs(60)).expect("ready");
    s
}

fn finding_schema() -> Value {
    json!({
        "type": "object", "additionalProperties": false,
        "required": ["claim", "quotes", "confidence"],
        "properties": {
            "claim": {"type": "string", "maxLength": 40},
            "quotes": {"type": "array", "maxItems": 2, "items": {"type": "string", "maxLength": 20}},
            "confidence": {"type": "string", "enum": ["low", "medium", "high"]},
            "page": {"type": "integer", "minimum": 1, "maximum": 999}
        }
    })
}

#[test]
fn streams_in_batches_that_add_up_to_the_answer() {
    let s = server(2048);
    let ep = s.endpoint().expect("ep");
    let mut req = ChatRequest::new(vec![Message::user("Say anything.")]);
    req.max_tokens = 300;
    req.temperature = 1.0;
    req.seed = Some(7);
    let batches = Arc::new(Mutex::new(Vec::new()));
    let b2 = batches.clone();
    let out = chat(&ep, &req, &Cancel::new(), move |b| {
        b2.lock().expect("lock").push(b.clone())
    })
    .expect("chat");
    let batches = batches.lock().expect("lock");
    assert!(batches.len() >= 2, "{} batches", batches.len());
    let joined: String = batches.iter().map(|b| b.text.as_str()).collect();
    assert_eq!(joined, out.text, "batches add up to the answer");
    assert_eq!(batches.last().expect("last").pieces_total, out.pieces);
    assert!(
        batches.windows(2).all(|w| w[0].pieces_total < w[1].pieces_total),
        "counts only go up"
    );
    assert_eq!(
        out.finish,
        Finish::Length,
        "random weights rarely stop by themselves"
    );
    let t = out.timings.expect("server reports timings");
    assert_eq!(t.predicted_tokens, 300);
    assert!(t.predicted_ms > 0.0);
    s.stop();
}

#[test]
fn constrained_output_always_parses_against_the_schema() {
    let s = server(2048);
    let ep = s.endpoint().expect("ep");
    let sch = finding_schema();
    for seed in 0..20u64 {
        let mut req = ChatRequest::new(vec![
            Message::system("Answer in JSON."),
            Message::user(format!("Run {seed}: report a finding.")),
        ]);
        req.schema = Some(sch.clone());
        req.max_tokens = 400;
        req.temperature = 1.0;
        req.seed = Some(seed);
        let out = chat(&ep, &req, &Cancel::new(), |_| {}).unwrap_or_else(|e| panic!("run {seed}: {e}"));
        let v = out.json.expect("parsed");
        schema::validate(&sch, &v).expect("valid");
        assert_eq!(
            out.finish,
            Finish::Stop,
            "run {seed}: the grammar ends the answer"
        );
    }
    s.stop();
}

#[test]
fn an_unsupported_schema_is_refused_before_anything_is_sent() {
    let s = server(512);
    let ep = s.endpoint().expect("ep");
    let mut req = ChatRequest::new(vec![Message::user("x")]);
    req.schema = Some(json!({"type": "string", "pattern": "^a+$"}));
    assert!(matches!(
        chat(&ep, &req, &Cancel::new(), |_| {}),
        Err(InferError::Schema(_))
    ));
    s.stop();
}

#[test]
fn a_wrong_key_is_refused() {
    let s = server(512);
    let mut ep = s.endpoint().expect("ep");
    ep.key = "f".repeat(64);
    let req = ChatRequest::new(vec![Message::user("x")]);
    match chat(&ep, &req, &Cancel::new(), |_| {}) {
        Err(InferError::Refused { status: 401, .. }) => {}
        other => panic!("{other:?}"),
    }
    s.stop();
}

/// The plan's acceptance check: cancel confirmed within the 5 s deadline in 20 of 20 runs, with
/// the generation genuinely running when cancelled (tokens already arriving).
#[test]
fn cancel_is_confirmed_within_the_deadline_20_of_20() {
    let s = server(32768);
    let mut stopped = 0;
    let mut worst = Duration::ZERO;
    for run in 0..20u64 {
        let ep = s.endpoint().expect("ep");
        let cancel = Cancel::new();
        let c2 = cancel.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut req = ChatRequest::new(vec![Message::user(format!("Write forever, run {run}."))]);
            req.max_tokens = 30_000;
            req.temperature = 1.0;
            req.seed = Some(run);
            let mut told = false;
            chat(&ep, &req, &c2, |b| {
                if !told && b.pieces_total >= 20 {
                    let _ = tx.send(());
                    told = true;
                }
            })
        });
        rx.recv_timeout(Duration::from_secs(30))
            .expect("generation started");
        let (outcome, took) = cancel_and_confirm(&s, &cancel, Duration::from_secs(5));
        assert_ne!(outcome, CancelOutcome::NoServer);
        assert!(took <= Duration::from_millis(5_500), "run {run}: {took:?}");
        worst = worst.max(took);
        if outcome == CancelOutcome::Stopped {
            stopped += 1;
        }
        let res = worker.join().expect("join");
        assert!(matches!(res, Err(InferError::Cancelled)), "run {run}: {res:?}");
        if outcome == CancelOutcome::Killed {
            s.wait_ready(Duration::from_secs(60)).expect("back after kill");
        }
    }
    eprintln!("cancel: {stopped}/20 stopped by the server itself, worst {worst:?}");
    // The requirement is that every cancel is confirmed within the deadline (asserted per run
    // above). The server stopping by itself is the normal way; on a heavily loaded machine an
    // occasional run needs the fallback (the server is killed and restarted), which is the design.
    // More than a couple of those would mean closing the connection no longer stops generation.
    assert!(
        stopped >= 18,
        "closing the connection normally stops generation without a kill ({stopped}/20)"
    );
    s.stop();
}

#[test]
fn a_hung_generation_is_killed_at_the_deadline_and_the_server_comes_back() {
    // Simulate a server that ignores the disconnect: cancel a request that was never ours to
    // close (a second client keeps the slot busy), so only the deadline kill can free it.
    let s = server(32768);
    let ep = s.endpoint().expect("ep");
    let busy_cancel = Cancel::new();
    let bc = busy_cancel.clone();
    let ep2 = ep.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let hog = std::thread::spawn(move || {
        let mut req = ChatRequest::new(vec![Message::user("Hog the slot.")]);
        req.max_tokens = 30_000;
        req.temperature = 1.0;
        let mut told = false;
        chat(&ep2, &req, &bc, |_| {
            if !told {
                let _ = tx.send(());
                told = true;
            }
        })
    });
    rx.recv_timeout(Duration::from_secs(30)).expect("busy");
    let ours = Cancel::new(); // not attached to the busy request
    let t = Instant::now();
    let (outcome, took) = cancel_and_confirm(&s, &ours, Duration::from_secs(1));
    assert_eq!(outcome, CancelOutcome::Killed);
    assert!(took < Duration::from_secs(2), "{took:?}");
    assert!(hog.join().expect("join").is_err(), "the hog lost its server");
    let back = s.wait_ready(Duration::from_secs(60)).expect("restarted");
    assert_eq!(back.launch, ep.launch + 1);
    assert!(t.elapsed() < Duration::from_secs(60));
    s.stop();
}

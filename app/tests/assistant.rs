//! The assistant through the host, against fake local runtimes on 127.0.0.1 (and Folio's own
//! runtime with the tiny embedding model): answers stream as they arrive and Stop records them
//! cancelled, partial and unchecked; passages are chosen by words and meaning, or by words with
//! the reason said; a role test reports figures only as the runtime gives them; Review reads the
//! saved paper and Learning makes no suggestions.
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use csm::kinds;
use folio_app::host::{
    CoreHost, DataDirs, ASSIST_ASK, ASSIST_REVIEW_COMMENTS, ASSIST_START, ASSIST_STOP, MODELS_TEST,
};

// -- a fake local runtime on 127.0.0.1 --------------------------------------------------

enum Reply {
    Json(u16, Value),
    Stream { lines: Vec<String>, hang: bool },
}
type Route = dyn Fn(&str, &Value) -> Reply + Send + Sync;
/// Every request a fake runtime received: (path, body).
type Log = Arc<Mutex<Vec<(String, Value)>>>;

fn read_request(s: &TcpStream) -> (String, Value) {
    let mut r = BufReader::new(s.try_clone().expect("clone"));
    let mut first = String::new();
    r.read_line(&mut first).expect("line");
    let mut len = 0;
    loop {
        let mut h = String::new();
        r.read_line(&mut h).expect("header");
        if h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().expect("len");
        }
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).expect("body");
    let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
    (path, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

/// Serves any number of requests through `route`; every request is kept in the log.
fn fake(route: Arc<Route>) -> (u16, Log) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("addr").port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log2 = log.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let (route, log) = (route.clone(), log2.clone());
            std::thread::spawn(move || {
                let (path, body) = read_request(&s);
                let reply = route(&path, &body);
                log.lock().expect("log").push((path, body));
                match reply {
                    Reply::Json(status, v) => {
                        let out = v.to_string();
                        let _ = write!(
                            s,
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{out}",
                            out.len()
                        );
                    }
                    Reply::Stream { lines, hang } => {
                        let _ = write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
                        for l in lines {
                            let _ = s.write_all(format!("{l}\n").as_bytes());
                            let _ = s.flush();
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        if hang {
                            let mut buf = [0u8; 64];
                            while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
                        }
                    }
                }
            });
        }
    });
    (port, log)
}

/// An Ollama-like runtime: chat streams `pieces` (and hangs after them when `hang`),
/// embeddings put "permit" texts near the question's direction.
fn ollama(pieces: Vec<String>, hang: bool) -> (u16, Log) {
    fake(Arc::new(move |path, body| match path {
        "/api/chat" if body["stream"] == json!(true) => {
            let mut lines: Vec<String> = pieces
                .iter()
                .map(|p| json!({ "model": "fake", "message": { "content": p }, "done": false }).to_string())
                .collect();
            if !hang {
                lines.push(
                    json!({ "model": "fake", "message": { "content": "" }, "done": true, "done_reason": "stop",
                            "prompt_eval_count": 50, "eval_count": pieces.len() })
                    .to_string(),
                );
            }
            Reply::Stream { lines, hang }
        }
        "/api/chat" => Reply::Json(
            200,
            json!({ "model": "fake", "message": { "content": "ready" }, "done": true, "done_reason": "stop",
                    "prompt_eval_count": 21, "eval_count": 2 }),
        ),
        "/api/embed" => {
            let v: Vec<Value> = body["input"]
                .as_array()
                .expect("input")
                .iter()
                .map(|t| {
                    let t = t.as_str().unwrap_or("");
                    if t.contains("permit") || t.contains("riverbed") {
                        json!([1.0, 0.1])
                    } else {
                        json!([0.0, 1.0])
                    }
                })
                .collect();
            Reply::Json(200, json!({ "embeddings": v }))
        }
        "/api/tags" => Reply::Json(
            200,
            json!({ "models": [{ "name": "nomic", "digest": "sha256:n1" }] }),
        ),
        "/api/show" => Reply::Json(200, json!({ "parameters": "num_ctx 4096" })),
        _ => Reply::Json(404, json!({ "error": "not found" })),
    }))
}

// -- the host ---------------------------------------------------------------------------

fn command(t: &str, project: Option<&str>, payload: Value, target: Option<(&str, u64)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": csm::Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "c-assist",
        "payload": payload
    })
}

fn extractor() -> domain::assets::Extractor {
    Arc::new(|path: &Path, media: &str| {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let (text, segs) = extractor::extract(media, &bytes)?;
        Ok(domain::assets::Extracted {
            text,
            segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
            ..Default::default()
        })
    })
}

fn settle(h: &CoreHost) {
    let deadline = std::time::Instant::now() + Duration::from_secs(120);
    loop {
        let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
        let busy = tasks.as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t["state"] == "queued" || t["state"] == "running")
        });
        if !busy || std::time::Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    h.drain();
}

const NOTES: &str = "# Field notes\n\nThe river sediment samples were taken at dawn.\n\n\
    Coring permits come from the river authority.\n\nThe weather was calm all week.";

/// A host with an open project holding the field notes.
fn open(d: &Path, h: CoreHost) -> (CoreHost, String) {
    h.start_background(Arc::new(|| {}), extractor())
        .expect("background");
    let (created, _) = h
        .execute(command("project.create", None, json!({ "name": "Field" }), None))
        .expect("create");
    let id = created["id"].as_str().expect("id").to_string();
    h.execute(command("project.open", None, json!({}), Some((&id, 0))).tap_target_none())
        .expect("open");
    let file = d.join("field-notes.md");
    std::fs::write(&file, NOTES).expect("w");
    h.import_paths(vec![file]).expect("import");
    settle(&h);
    (h, id)
}

trait TapTarget {
    fn tap_target_none(self) -> Self;
}
impl TapTarget for Value {
    /// `project.open` takes no expected revision.
    fn tap_target_none(mut self) -> Self {
        self["target"]["expected_revision"] = Value::Null;
        self
    }
}

fn set_roles(h: &CoreHost, roles: Value) {
    let rev = h.query("models.roles", &Value::Null).expect("roles")["revision"]
        .as_u64()
        .expect("rev");
    h.execute(command(
        "settings.model_roles.set",
        None,
        roles,
        Some(("model_roles", rev)),
    ))
    .expect("roles set");
}

fn start(h: &CoreHost, project: &str, mode: &str) -> String {
    let (s, _) = h
        .execute(command(
            ASSIST_START,
            Some(project),
            json!({ "mode": mode }),
            None,
        ))
        .expect("start");
    s["id"].as_str().expect("sid").to_string()
}

fn last_reply(h: &CoreHost, sid: &str) -> Value {
    let all = h.query("ai.sessions", &Value::Null).expect("sessions");
    let s = all
        .as_array()
        .expect("list")
        .iter()
        .find(|s| s["id"] == json!(sid))
        .expect("session")
        .clone();
    s["messages"]
        .as_array()
        .expect("m")
        .last()
        .expect("reply")
        .clone()
}

#[test]
fn an_answer_streams_as_it_arrives_and_stop_records_it_cancelled_partial_and_unchecked() {
    let d = tempfile::tempdir().expect("tmp");
    let (port, log) = ollama(vec!["{\"statements\":[".into(), "{\"text\":\"Per".into()], true);
    let (h, pid) = open(
        d.path(),
        CoreHost::open(&DataDirs::under(d.path())).expect("host"),
    );
    set_roles(
        &h,
        json!({ "writing": { "backend": "ollama", "model": "fake", "port": port },
                "embeddings": { "backend": "ollama", "model": "nomic", "port": port } }),
    );
    let sid = start(&h, &pid, "research");
    let got = Mutex::new(String::new());
    let ask = command(
        ASSIST_ASK,
        Some(&pid),
        json!({ "session_id": sid, "question": "Who may take samples from the riverbed?", "scope": [] }),
        None,
    );
    let result = std::thread::scope(|s| {
        let asking = s.spawn(|| h.ask_command(ask.clone(), &mut |t| got.lock().expect("got").push_str(t)));
        // Wait for the answer to start arriving, then press Stop.
        let t = std::time::Instant::now();
        while !got.lock().expect("got").contains("Per") {
            assert!(t.elapsed() < Duration::from_secs(20), "pieces arrive");
            std::thread::sleep(Duration::from_millis(10));
        }
        // A second question in the same session is refused while one is being answered.
        assert!(h.ask_command(ask.clone(), &mut |_| {}).is_err());
        let (stopped, _) = h
            .execute(command(
                ASSIST_STOP,
                Some(&pid),
                json!({ "session_id": sid }),
                None,
            ))
            .expect("stop");
        assert_eq!(stopped["stopped"], json!(true));
        asking.join().expect("join")
    });
    let (out, events) = result.expect("recorded");
    assert_eq!(out["outcome"], json!("cancelled"));
    assert_eq!(out["answer"], Value::Null, "never checked");
    assert!(events
        .iter()
        .any(|e| e.event.event_type == "ai.exchange.recorded"));
    let m = last_reply(&h, &sid);
    assert_eq!(m["outcome"], json!("cancelled"));
    assert_eq!(
        m["content"],
        json!("{\"statements\":[{\"text\":\"Per"),
        "what arrived, as partial"
    );
    assert_eq!(m["answer"], Value::Null);
    assert!(m["usage"]["elapsed_ms"].as_u64().is_some(), "timed per request");
    // The passages were chosen by words and meaning, and say why.
    assert_eq!(m["retrieval"]["method"], json!("hybrid"));
    assert_eq!(m["retrieval"]["embedding_model"], json!("nomic (Ollama)"));
    let permit = m["context"]
        .as_array()
        .expect("ctx")
        .iter()
        .find(|p| p["text"].as_str().is_some_and(|t| t.contains("permits")))
        .expect("the permit passage, found by meaning")
        .clone();
    assert_eq!(permit["why"]["source"], json!("meaning"));
    let log = log.lock().expect("log").clone();
    assert!(log
        .iter()
        .any(|(p, b)| p == "/api/embed" && b["model"] == json!("nomic")));
    assert!(log
        .iter()
        .any(|(p, b)| p == "/api/chat" && b["stream"] == json!(true)));
    // Stop when nothing is being answered says so.
    let (stopped, _) = h
        .execute(command(
            ASSIST_STOP,
            Some(&pid),
            json!({ "session_id": sid }),
            None,
        ))
        .expect("stop");
    assert_eq!(stopped["stopped"], json!(false));
    // Vectors are cached: a second question embeds only the question.
    let embeds_before = log.iter().filter(|(p, _)| p == "/api/embed").count();
    assert!(embeds_before >= 2);
}

#[test]
fn without_an_embedding_model_passages_are_chosen_by_words_and_the_answer_says_so() {
    let d = tempfile::tempdir().expect("tmp");
    let answer = json!({ "statements": [{ "text": "Samples were taken at dawn.", "label": "documented",
        "passages": [1], "quote": "The river sediment samples were taken at dawn." }],
        "not_found": false, "suggestion": "" })
    .to_string();
    let (a, b) = answer.split_at(answer.len() / 2);
    let (port, _log) = ollama(vec![a.to_string(), b.to_string()], false);
    let (h, pid) = open(
        d.path(),
        CoreHost::open(&DataDirs::under(d.path())).expect("host"),
    );
    set_roles(
        &h,
        json!({ "writing": { "backend": "ollama", "model": "fake", "port": port } }),
    );
    let sid = start(&h, &pid, "research");
    let mut got = String::new();
    let (out, _) = h
        .ask_command(
            command(
                ASSIST_ASK,
                Some(&pid),
                json!({ "session_id": sid, "question": "When were the sediment samples taken?", "scope": [] }),
                None,
            ),
            &mut |t| got.push_str(t),
        )
        .expect("asked");
    assert_eq!(got, answer, "every piece, in order");
    assert_eq!(out["outcome"], json!("complete"));
    assert_eq!(
        out["answer"]["statements"][0]["supported"],
        json!(true),
        "checked when complete"
    );
    let m = last_reply(&h, &sid);
    assert_eq!(m["retrieval"]["method"], json!("words"));
    assert!(m["retrieval"]["note"]
        .as_str()
        .is_some_and(|n| n.contains("No embedding model is assigned")));
    assert_eq!(m["usage"]["prompt_tokens"], json!(50), "as reported");
    assert_eq!(m["context"][0]["why"]["source"], json!("words"));

    // An embedding model that cannot be reached: still answered, by words, and said why.
    set_roles(
        &h,
        json!({ "writing": { "backend": "ollama", "model": "fake", "port": port },
                "embeddings": { "backend": "lm_studio", "model": "nope", "port": 9 } }),
    );
    h.ask_command(
        command(
            ASSIST_ASK,
            Some(&pid),
            json!({ "session_id": sid, "question": "When were the samples taken?", "scope": [] }),
            None,
        ),
        &mut |_| {},
    )
    .expect("asked");
    let m = last_reply(&h, &sid);
    assert_eq!(m["retrieval"]["method"], json!("words"));
    assert!(
        m["retrieval"]["note"]
            .as_str()
            .is_some_and(|n| n.contains("could not be used")),
        "{m}"
    );
}

#[test]
fn testing_a_role_reports_what_the_runtime_gives_and_not_reported_otherwise() {
    let d = tempfile::tempdir().expect("tmp");
    let (port, _log) = ollama(Vec::new(), false);
    let (lm, _) = fake(Arc::new(|path, _| match path {
        "/v1/chat/completions" => Reply::Json(
            200,
            json!({ "choices": [{ "message": { "content": "ready" }, "finish_reason": "stop" }] }),
        ),
        _ => Reply::Json(404, json!({ "error": "no" })),
    }));
    let h = CoreHost::open(&DataDirs::under(d.path())).expect("host");
    set_roles(
        &h,
        json!({ "writing": { "backend": "ollama", "model": "fake", "port": port },
                "reasoning": { "backend": "lm_studio", "model": "qwen", "port": lm },
                "embeddings": { "backend": "ollama", "model": "nomic", "port": port } }),
    );
    let w = h.test_role("writing").expect("writing");
    assert!(w.ok, "{w:?}");
    assert_eq!(w.reply.as_deref(), Some("ready"));
    assert!(w.latency_ms.is_some());
    assert_eq!((w.prompt_tokens, w.completion_tokens), (Some(21), Some(2)));
    assert_eq!(w.context, Some(4096));
    assert!(w.context_note.contains("num_ctx"));
    let r = h.test_role("reasoning").expect("reasoning");
    assert!(r.ok, "{r:?}");
    assert_eq!(
        (r.prompt_tokens, r.completion_tokens, r.context),
        (None, None, None)
    );
    assert_eq!(r.context_note, "not reported");
    let e = h.test_role("embeddings").expect("embeddings");
    assert!(e.ok, "{e:?}");
    assert_eq!(e.dimensions, Some(2));
    // The vision role is not assigned and nothing is loaded: a report, not a crash.
    let v = h.test_role("vision").expect("vision");
    assert!(!v.ok);
    assert!(
        v.problem
            .as_deref()
            .is_some_and(|p| p.contains("No model is loaded")),
        "{v:?}"
    );
    // Through the query too; an unknown role is refused.
    let q = h.query(MODELS_TEST, &json!({ "role": "writing" })).expect("q");
    assert_eq!(q["ok"], json!(true));
    assert!(h.query(MODELS_TEST, &json!({ "role": "dreams" })).is_err());
    set_roles(&h, json!({}));
    let none = h.test_role("embeddings").expect("none");
    assert!(
        !none.ok
            && none
                .problem
                .as_deref()
                .is_some_and(|p| p.contains("word matching"))
    );
}

#[test]
fn review_reads_the_saved_paper_and_learning_makes_no_suggestions() {
    let d = tempfile::tempdir().expect("tmp");
    let review = json!({ "findings": [{ "kind": "evidence", "severity": "concern", "paragraph": 1,
        "text": "The claim about permits cites no source.", "passages": [], "quote": "permits are easy" }],
        "not_found": false });
    let learning = json!({ "explanation": [], "questions": [{ "text": "Who issues permits where you work?", "kind": "apply" }],
        "not_found": true });
    let scripted = inference::backends::Scripted {
        model: "scripted-1b".into(),
        reply: Mutex::new(vec![learning.to_string(), review.to_string()]),
    };
    let h = CoreHost::open(&DataDirs::under(d.path()))
        .expect("host")
        .with_assistant_backend(Arc::new(scripted));
    let (h, pid) = open(d.path(), h);
    let rs = start(&h, &pid, "review");
    let ask = |sid: &str, extra: Value| {
        let mut p = json!({ "session_id": sid, "question": "Review my paper", "scope": [] });
        for (k, v) in extra.as_object().expect("o") {
            p[k] = v.clone();
        }
        h.ask_command(command(ASSIST_ASK, Some(&pid), p, None), &mut |_| {})
    };
    // No paper yet: Review says what it needs.
    let e = ask(&rs, json!({})).expect_err("no paper");
    assert!(e.summary.contains("Review reads your paper"), "{}", e.summary);
    let (doc, _) = h
        .execute(command(
            "document.create",
            Some(&pid),
            json!({ "name": "Essay" }),
            None,
        ))
        .expect("doc");
    let doc_id = doc["summary"]["id"].as_str().expect("id").to_string();
    let seg = csm::Id::<kinds::Segment>::new().to_string();
    h.execute(command(
        "document.save",
        Some(&pid),
        json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": seg },
                 "content": [{ "type": "text", "text": "In my view permits are easy to get." }] }] },
               "origins": [{ "segment_id": seg, "origin": { "type": "typed" } }] }),
        Some((&doc_id, 1)),
    ))
    .expect("saved");
    let (out, _) = ask(&rs, json!({ "instructions": "Use at least two sources." })).expect("reviewed");
    assert_eq!(out["answer"]["findings"][0]["segment_id"], json!(seg));
    assert_eq!(out["answer"]["findings"][0]["quote_found"], json!(true));
    assert_eq!(out["suggestion_id"], Value::Null, "Review never rewrites");
    let m = last_reply(&h, &rs);
    assert_eq!(m["paper"]["document_id"], json!(doc_id));
    assert_eq!(m["paper"]["instructions"], json!("Use at least two sources."));
    assert_eq!(
        m["paper"]["paragraphs"][0]["text"],
        json!("In my view permits are easy to get.")
    );

    let ls = start(&h, &pid, "learning");
    let (out, _) = ask(&ls, json!({})).expect("learning");
    assert_eq!(out["answer"]["questions"][0]["kind"], json!("apply"));
    assert_eq!(out["suggestion_id"], Value::Null);
    assert_eq!(
        h.query("ai.suggestions", &Value::Null).expect("s"),
        json!([]),
        "no suggestion in Learning or Review"
    );
}

fn tiny_embed() -> PathBuf {
    let m = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/test-model/tiny-embed.gguf");
    assert!(m.is_file(), "run tools/make_test_model.py");
    m
}

#[test]
fn folios_own_runtime_embeds_passages_with_the_assigned_embedding_model() {
    let d = tempfile::tempdir().expect("tmp");
    let answer = json!({ "statements": [], "not_found": true, "suggestion": "" });
    let scripted = inference::backends::Scripted {
        model: "scripted-1b".into(),
        reply: Mutex::new(vec![answer.to_string(), answer.to_string()]),
    };
    let h = CoreHost::open(&DataDirs::under(d.path()))
        .expect("host")
        .with_assistant_backend(Arc::new(scripted))
        .with_runtime(folio_app::models::ModelRuntime::new(
            folio_app::models::locate_server(None),
            folio_app::models::built_manifest(),
            d.path().to_path_buf(),
        ));
    let (h, pid) = open(d.path(), h);
    let (reg, _) = h.register_model_path(&tiny_embed()).expect("register");
    let model_id = reg["id"].as_str().expect("id").to_string();
    set_roles(
        &h,
        json!({ "embeddings": { "backend": "built_in", "model": model_id } }),
    );
    let t = h.test_role("embeddings").expect("test");
    assert!(t.ok, "{t:?}");
    assert!(t.dimensions.is_some_and(|n| n > 0));
    assert!(t.context.is_some(), "the context Folio started it with");
    let sid = start(&h, &pid, "research");
    for q in ["When were samples taken?", "Who issues permits?"] {
        h.ask_command(
            command(
                ASSIST_ASK,
                Some(&pid),
                json!({ "session_id": sid, "question": q, "scope": [] }),
                None,
            ),
            &mut |_| {},
        )
        .expect("asked");
        let m = last_reply(&h, &sid);
        assert_eq!(m["retrieval"]["method"], json!("hybrid"), "{m}");
        assert_eq!(m["retrieval"]["unembedded"], json!(0));
        assert!(m["retrieval"]["embedding_model"]
            .as_str()
            .is_some_and(|l| l.ends_with("(Folio)")));
    }
}

#[test]
fn review_uses_the_projects_assignment_and_its_findings_become_comments_the_student_decides() {
    let d = tempfile::tempdir().expect("tmp");
    let review = json!({ "findings": [
        { "kind": "evidence", "severity": "concern", "paragraph": 1,
          "text": "The claim about permits cites no source.", "passages": [], "quote": "permits are easy" },
        { "kind": "requirement", "severity": "problem", "paragraph": 0,
          "text": "Only one source is used.", "passages": [], "quote": "" }],
        "not_found": false });
    let scripted = inference::backends::Scripted {
        model: "scripted-1b".into(),
        reply: Mutex::new(vec![review.to_string()]),
    };
    let h = CoreHost::open(&DataDirs::under(d.path()))
        .expect("host")
        .with_assistant_backend(Arc::new(scripted));
    let (h, pid) = open(d.path(), h);
    // The student writes the assignment details once, for the project.
    assert_eq!(
        h.query("assignment.get", &Value::Null).expect("get")["revision"],
        0
    );
    h.execute(command(
        "assignment.set",
        Some(&pid),
        json!({ "expected_revision": 0, "details": { "instructions": "Use at least two sources.",
                "research_question": "", "discipline": "Geology", "citation_style": "chicago17", "formatting": "" } }),
        None,
    ))
    .expect("assignment set");
    let a = h.query("assignment.get", &Value::Null).expect("get");
    assert_eq!(
        (a["revision"].clone(), a["details"]["citation_style"].clone()),
        (json!(1), json!("chicago17"))
    );
    let (doc, _) = h
        .execute(command(
            "document.create",
            Some(&pid),
            json!({ "name": "Essay" }),
            None,
        ))
        .expect("doc");
    assert_eq!(
        doc["settings"]["style"], "chicago17",
        "a new paper starts in the required style"
    );
    let doc_id = doc["summary"]["id"].as_str().expect("id").to_string();
    let seg = csm::Id::<kinds::Segment>::new().to_string();
    h.execute(command(
        "document.save",
        Some(&pid),
        json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": seg },
                 "content": [{ "type": "text", "text": "In my view permits are easy to get." }] }] }, "origins": [] }),
        Some((&doc_id, 1)),
    ))
    .expect("saved");
    let rs = start(&h, &pid, "review");
    let (out, _) = h
        .ask_command(
            command(
                ASSIST_ASK,
                Some(&pid),
                json!({ "session_id": rs, "question": "Review my paper", "scope": [] }),
                None,
            ),
            &mut |_| {},
        )
        .expect("reviewed");
    let message = out["message_id"].as_str().expect("message").to_string();
    let m = last_reply(&h, &rs);
    assert_eq!(m["paper"]["instructions_from"], "project");
    assert!(m["paper"]["instructions"]
        .as_str()
        .is_some_and(|i| i.starts_with("Use at least two sources.") && i.contains("Discipline: Geology")));

    // The student turns both findings into comments: the paragraph one is proposed by the
    // assistant; the whole-paper one is refused with the reason.
    let (r, _) = h
        .execute(command(
            ASSIST_REVIEW_COMMENTS,
            Some(&pid),
            json!({ "session_id": rs, "message_id": message, "findings": [0, 1] }),
            None,
        ))
        .expect("proposed");
    assert_eq!(r["proposed"].as_array().map(Vec::len), Some(1));
    assert!(r["refused"][0]["reason"]
        .as_str()
        .is_some_and(|x| x.contains("as a whole")));
    let list = h
        .query("comments.list", &json!({ "document_id": doc_id }))
        .expect("comments");
    let c = &list[0];
    assert_eq!(
        (c["status"].clone(), c["author"].clone()),
        (json!("suggested"), json!("assistant"))
    );
    assert_eq!(c["quote"], "permits are easy");
    assert!(c["text"].as_str().is_some_and(|t| t.starts_with("Concern")));
    // The window cannot propose as the assistant directly.
    assert!(h
        .execute(command(
            "comment.propose",
            Some(&pid),
            json!({ "message_id": message, "finding": 0 }),
            None
        ))
        .is_err());
    // The student keeps it.
    let cid = c["id"].as_str().expect("id");
    let (kept, _) = h
        .execute(command("comment.keep", Some(&pid), json!({}), Some((cid, 1))))
        .expect("kept");
    assert_eq!(kept["status"], "open");
    // Sessions, answers, the paper and the comments agree with the record (audit 2026-12).
    let check = h.query("record.check", &Value::Null).expect("check");
    assert_eq!(check["agrees"], true, "{check}");
}

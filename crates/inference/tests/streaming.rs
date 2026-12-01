//! Streaming, stopping, embeddings and model facts from external local runtimes (Ollama, LM
//! Studio), against fake servers on 127.0.0.1: pieces arrive in order as they are sent, a stop
//! keeps every piece that arrived, usage is read only when reported, and context sizes and
//! digests are passed on only as the runtime states them.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::Arc;

use inference::adapter::{ChatRequest, InferError, Message};
use inference::backends::{context_length, ollama_digest, ChatBackend, Kind, Ollama, OpenAiCompatible};
use inference::embed::{embed_ollama, embed_openai};
use inference::http::Cancel;
use serde_json::{json, Value};

enum Reply {
    Json(Value),
    /// Lines written one by one (a flush after each); `hang` keeps the connection open after.
    Stream {
        lines: Vec<String>,
        hang: bool,
    },
}

type Route = dyn Fn(&str, &Value) -> Reply + Send + Sync;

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

/// A server on 127.0.0.1 answering any number of requests through `route`, reporting each
/// request it received.
fn fake(route: Arc<Route>) -> (u16, mpsc::Receiver<(String, Value)>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("addr").port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let route = route.clone();
            let tx = tx.clone();
            std::thread::spawn(move || {
                let (path, body) = read_request(&s);
                let reply = route(&path, &body);
                let _ = tx.send((path, body));
                match reply {
                    Reply::Json(v) => {
                        let out = v.to_string();
                        let _ = write!(
                            s,
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{out}",
                            out.len()
                        );
                    }
                    Reply::Stream { lines, hang } => {
                        let _ = write!(
                            s,
                            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
                        );
                        for l in lines {
                            let _ = s.write_all(format!("{l}\n").as_bytes());
                            let _ = s.flush();
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        if hang {
                            // Wait until the client goes away (a stop closes its socket).
                            let mut buf = [0u8; 64];
                            while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
                        }
                    }
                }
            });
        }
    });
    (port, rx)
}

fn ask() -> ChatRequest {
    ChatRequest::new(vec![Message::user("Say hello")])
}

#[test]
fn ollama_streams_pieces_in_order_and_reads_usage_from_the_last_line() {
    let lines = vec![
        json!({ "model": "llama3.1:8b", "message": { "content": "Hel" }, "done": false }).to_string(),
        json!({ "model": "llama3.1:8b", "message": { "content": "lo" }, "done": false }).to_string(),
        json!({ "model": "llama3.1:8b", "message": { "content": "" }, "done": true, "done_reason": "stop",
                "prompt_eval_count": 12, "eval_count": 2 })
        .to_string(),
    ];
    let (port, rx) = fake(Arc::new(move |_, _| Reply::Stream {
        lines: lines.clone(),
        hang: false,
    }));
    let b = Ollama {
        port,
        model: "llama3.1:8b".into(),
    };
    let mut got = Vec::new();
    let a = b
        .stream(&ask(), &Cancel::new(), &mut |t| got.push(t.to_string()))
        .expect("answer");
    assert_eq!(got, ["Hel", "lo"], "pieces as they arrived");
    assert_eq!(a.text, "Hello");
    assert_eq!(
        (a.reported.prompt_tokens, a.reported.completion_tokens),
        (Some(12), Some(2))
    );
    let (path, sent) = rx.recv().expect("request");
    assert_eq!(path, "/api/chat");
    assert_eq!(sent["stream"], json!(true));
}

#[test]
fn openai_compatible_streams_server_sent_events_and_usage_only_when_reported() {
    let with_usage = vec![
        format!(
            "data: {}",
            json!({ "choices": [{ "delta": { "content": "Hi" }, "finish_reason": null }] })
        ),
        String::new(),
        format!(
            "data: {}",
            json!({ "choices": [{ "delta": { "content": " there" }, "finish_reason": "stop" }] })
        ),
        format!(
            "data: {}",
            json!({ "choices": [], "usage": { "prompt_tokens": 9, "completion_tokens": 3 } })
        ),
        "data: [DONE]".to_string(),
    ];
    let (port, rx) = fake(Arc::new(move |_, _| Reply::Stream {
        lines: with_usage.clone(),
        hang: false,
    }));
    let b = OpenAiCompatible {
        port,
        model: "qwen".into(),
    };
    let mut got = String::new();
    let a = b
        .stream(&ask(), &Cancel::new(), &mut |t| got.push_str(t))
        .expect("answer");
    assert_eq!((got.as_str(), a.text.as_str()), ("Hi there", "Hi there"));
    assert_eq!(
        (a.reported.prompt_tokens, a.reported.completion_tokens),
        (Some(9), Some(3))
    );
    let (path, sent) = rx.recv().expect("request");
    assert_eq!(path, "/v1/chat/completions");
    assert_eq!(sent["stream"], json!(true));
    assert_eq!(sent["stream_options"]["include_usage"], json!(true));

    let no_usage = vec![
        format!(
            "data: {}",
            json!({ "choices": [{ "delta": { "content": "ok" }, "finish_reason": "stop" }] })
        ),
        "data: [DONE]".to_string(),
    ];
    let (port, _rx) = fake(Arc::new(move |_, _| Reply::Stream {
        lines: no_usage.clone(),
        hang: false,
    }));
    let a = OpenAiCompatible {
        port,
        model: "qwen".into(),
    }
    .stream(&ask(), &Cancel::new(), &mut |_| {})
    .expect("answer");
    assert_eq!(
        (a.reported.prompt_tokens, a.reported.completion_tokens),
        (None, None),
        "never estimated"
    );
}

#[test]
fn a_stop_mid_answer_keeps_every_piece_that_arrived() {
    for kind in [Kind::Ollama, Kind::LmStudio] {
        let lines: Vec<String> = match kind {
            Kind::Ollama => ["The ", "engineer "]
                .iter()
                .map(|p| json!({ "message": { "content": p }, "done": false }).to_string())
                .collect(),
            _ => ["The ", "engineer "]
                .iter()
                .map(|p| format!("data: {}", json!({ "choices": [{ "delta": { "content": p } }] })))
                .collect(),
        };
        let (port, _rx) = fake(Arc::new(move |_, _| Reply::Stream {
            lines: lines.clone(),
            hang: true,
        }));
        let b: Box<dyn ChatBackend> = match kind {
            Kind::Ollama => Box::new(Ollama {
                port,
                model: "m".into(),
            }),
            _ => Box::new(OpenAiCompatible {
                port,
                model: "m".into(),
            }),
        };
        let cancel = Cancel::new();
        let mut got = String::new();
        let started = std::time::Instant::now();
        let r = b.stream(&ask(), &cancel, &mut |t| {
            got.push_str(t);
            if got == "The engineer " {
                // The student presses Stop (from any thread; here, as the second piece lands).
                cancel.cancel();
            }
        });
        assert!(matches!(r, Err(InferError::Cancelled)), "{kind:?}: {r:?}");
        assert_eq!(got, "The engineer ", "{kind:?}: what arrived is kept");
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "stops at once"
        );
    }
}

#[test]
fn an_error_in_the_middle_of_a_stream_is_a_refusal_not_an_answer() {
    let (port, _rx) = fake(Arc::new(|_, _| Reply::Stream {
        lines: vec![
            json!({ "message": { "content": "par" }, "done": false }).to_string(),
            json!({ "error": "model ran out of memory" }).to_string(),
        ],
        hang: false,
    }));
    let e = Ollama {
        port,
        model: "m".into(),
    }
    .stream(&ask(), &Cancel::new(), &mut |_| {})
    .expect_err("refused");
    assert!(
        matches!(&e, InferError::Refused { message, .. } if message.contains("out of memory")),
        "{e:?}"
    );
    // A stream that just stops, with no end, is not an answer either.
    let (port, _rx) = fake(Arc::new(|_, _| Reply::Stream {
        lines: vec![json!({ "message": { "content": "par" }, "done": false }).to_string()],
        hang: false,
    }));
    assert!(Ollama {
        port,
        model: "m".into()
    }
    .stream(&ask(), &Cancel::new(), &mut |_| {})
    .is_err());
}

#[test]
fn context_sizes_and_digests_are_passed_on_only_as_reported() {
    let (port, _rx) = fake(Arc::new(|path, body| match path {
        "/api/show" if body["model"] == "tuned" => Reply::Json(json!({
            "parameters": "stop \"<|eot|>\"\nnum_ctx 8192",
            "model_info": { "llama.context_length": 131072 }
        })),
        "/api/show" => Reply::Json(json!({ "model_info": { "llama.context_length": 131072 } })),
        "/api/tags" => Reply::Json(json!({ "models": [{ "name": "tuned", "digest": "sha256:abc" }] })),
        _ => Reply::Json(json!({})),
    }));
    let c = context_length(Kind::Ollama, port, "tuned").expect("num_ctx");
    assert_eq!(c.tokens, 8192);
    assert!(c.what.contains("num_ctx"));
    let c = context_length(Kind::Ollama, port, "plain").expect("trained");
    assert_eq!(c.tokens, 131072);
    assert!(c.what.contains("trained"), "{}", c.what);
    assert_eq!(ollama_digest(port, "tuned").as_deref(), Some("sha256:abc"));
    assert_eq!(ollama_digest(port, "other"), None);

    let (port, rx) = fake(Arc::new(|path, _| match path {
        "/api/v0/models/qwen%202" => Reply::Json(json!({ "max_context_length": 32768 })),
        _ => Reply::Json(json!({ "id": "x" })),
    }));
    let c = context_length(Kind::LmStudio, port, "qwen 2").expect("max");
    assert_eq!(c.tokens, 32768);
    assert_eq!(rx.recv().expect("req").0, "/api/v0/models/qwen%202");
    assert_eq!(context_length(Kind::LmStudio, port, "x"), None, "not reported");
    assert_eq!(context_length(Kind::BuiltIn, port, "x"), None);
}

#[test]
fn external_embeddings_are_checked_and_unit_length() {
    let (port, rx) = fake(Arc::new(|path, _| match path {
        "/api/embed" => Reply::Json(json!({ "model": "nomic-embed-text", "embeddings": [[3, 4], [0, 2]] })),
        "/v1/embeddings" => Reply::Json(
            json!({ "data": [{ "index": 1, "embedding": [0, 5] }, { "index": 0, "embedding": [2, 0] }] }),
        ),
        _ => Reply::Json(json!({})),
    }));
    let texts = vec!["river".to_string(), "sediment".to_string()];
    let v = embed_ollama(port, "nomic-embed-text", &texts, None).expect("ollama");
    assert_eq!(v, vec![vec![0.6, 0.8], vec![0.0, 1.0]]);
    let (path, sent) = rx.recv().expect("req");
    assert_eq!(path, "/api/embed");
    assert_eq!(sent["input"], json!(["river", "sediment"]));
    let v = embed_openai(port, "nomic", &texts, None).expect("openai");
    assert_eq!(v, vec![vec![1.0, 0.0], vec![0.0, 1.0]]);
    // A count that does not match is refused, not padded.
    assert!(embed_ollama(port, "m", &["one".to_string()], None).is_err());
}

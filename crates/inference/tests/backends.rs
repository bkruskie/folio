//! External local runtimes (Ollama, LM Studio) against fake servers on 127.0.0.1: answers and
//! usage are read as reported, missing figures stay "not reported", schemas are enforced, and no
//! address off this computer is ever accepted.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use inference::adapter::{ChatRequest, InferError, Message};
use inference::backends::{list_models, loopback_port, ChatBackend, Kind, Ollama, OpenAiCompatible};
use inference::http::Cancel;
use serde_json::{json, Value};

/// A one-request HTTP server on 127.0.0.1 that answers `reply` and hands back what it received.
fn fake(reply: Value) -> (u16, mpsc::Receiver<(String, Value)>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("addr").port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let (s, _) = l.accept().expect("accept");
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
        let _ = tx.send((path, serde_json::from_slice(&body).unwrap_or(Value::Null)));
        let out = reply.to_string();
        let mut s = s;
        write!(
            s,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{out}",
            out.len()
        )
        .expect("write");
    });
    (port, rx)
}

fn schema() -> Value {
    json!({ "type": "object", "properties": { "answer": { "type": "string" } }, "required": ["answer"], "additionalProperties": false })
}

#[test]
fn ollama_answers_are_read_with_usage_as_reported() {
    let (port, rx) = fake(json!({
        "model": "llama3.1:8b", "message": { "role": "assistant", "content": "{\"answer\":\"yes\"}" },
        "done": true, "done_reason": "stop", "prompt_eval_count": 41, "eval_count": 7
    }));
    let b = Ollama {
        port,
        model: "llama3.1:8b".into(),
    };
    let mut req = ChatRequest::new(vec![Message::user("Is it?")]);
    req.schema = Some(schema());
    let a = b.complete(&req, &Cancel::new()).expect("answer");
    assert_eq!(a.json, Some(json!({ "answer": "yes" })));
    assert_eq!(
        (a.reported.prompt_tokens, a.reported.completion_tokens),
        (Some(41), Some(7))
    );
    let (path, sent) = rx.recv().expect("request");
    assert_eq!(path, "/api/chat");
    assert_eq!(sent["stream"], json!(false));
    assert_eq!(sent["format"], schema(), "the schema constrains the answer");
}

#[test]
fn lm_studio_usage_left_out_stays_not_reported_and_bad_json_is_refused() {
    let (port, _rx) = fake(
        json!({ "choices": [{ "message": { "content": "{\"answer\":\"ok\"}" }, "finish_reason": "stop" }] }),
    );
    let b = OpenAiCompatible {
        port,
        model: "qwen".into(),
    };
    let mut req = ChatRequest::new(vec![Message::user("x")]);
    req.schema = Some(schema());
    let a = b.complete(&req, &Cancel::new()).expect("answer");
    assert_eq!(
        (a.reported.prompt_tokens, a.reported.completion_tokens),
        (None, None),
        "never estimated"
    );
    assert_eq!(b.kind(), Kind::LmStudio);

    let (port, _rx) =
        fake(json!({ "choices": [{ "message": { "content": "{\"wrong\":1}" }, "finish_reason": "stop" }] }));
    let e = OpenAiCompatible {
        port,
        model: "qwen".into(),
    }
    .complete(&req, &Cancel::new())
    .expect_err("invalid");
    assert!(matches!(e, InferError::Invalid { .. }), "{e:?}");
    let (port, _rx) = fake(
        json!({ "choices": [{ "message": { "content": "{\"answer\":\"cut" }, "finish_reason": "length" }] }),
    );
    let e = OpenAiCompatible {
        port,
        model: "qwen".into(),
    }
    .complete(&req, &Cancel::new())
    .expect_err("truncated");
    assert!(matches!(e, InferError::Truncated { .. }), "{e:?}");
}

#[test]
fn connection_tests_list_models() {
    let (port, _rx) = fake(json!({ "models": [{ "name": "llama3.1:8b" }, { "name": "llava:7b" }] }));
    assert_eq!(
        list_models(Kind::Ollama, port).expect("tags"),
        ["llama3.1:8b", "llava:7b"]
    );
}

#[test]
fn only_addresses_on_this_computer_are_accepted() {
    assert_eq!(loopback_port("http://127.0.0.1:11434"), Ok(11434));
    assert_eq!(loopback_port("localhost:1234/"), Ok(1234));
    for bad in [
        "http://192.168.1.20:11434",
        "https://127.0.0.1:1234",
        "api.example.com:443",
        "10.0.0.1:1234",
        "0.0.0.0:11434",
        "127.0.0.1",
        "127.0.0.1:0",
        "127.0.0.1:99999",
        "ftp://127.0.0.1:21",
    ] {
        assert!(loopback_port(bad).is_err(), "{bad} must be refused");
    }
}

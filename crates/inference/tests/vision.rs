//! Glass Screen, model side: a vision model is started with its projector (`--mmproj`), and a
//! picture reaches the pinned server as `{prompt_string, multimodal_data}` with the server's own
//! media marker, over loopback only. A fake server on 127.0.0.1 records exactly what is sent.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use base64::Engine;
use inference::adapter::{chat, with_media_markers, ChatRequest, Message, DEFAULT_MEDIA_MARKER};
use inference::http::Cancel;
use inference::{args, Endpoint, Manifest, ServerConfig};
use runtime::RestartPolicy;
use serde_json::{json, Value};

type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// Serve `n` requests on loopback, answering like the pinned llama-server would.
fn fake_server(n: usize, marker: &'static str) -> (u16, Seen) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("addr").port();
    let seen: Seen = Arc::default();
    let s = seen.clone();
    std::thread::spawn(move || {
        for _ in 0..n {
            let Ok((mut c, _)) = l.accept() else { return };
            let mut r = BufReader::new(c.try_clone().expect("clone"));
            let mut first = String::new();
            r.read_line(&mut first).expect("line");
            let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
            let mut len = 0usize;
            loop {
                let mut h = String::new();
                r.read_line(&mut h).expect("header");
                if h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    if k.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap_or(0);
                    }
                }
            }
            let mut body = vec![0u8; len];
            r.read_exact(&mut body).expect("body");
            let body = String::from_utf8(body).expect("utf8");
            s.lock().expect("lock").push((path.clone(), body.clone()));
            let answer = match path.as_str() {
                "/props" => json!({ "media_marker": marker }).to_string(),
                "/apply-template" => {
                    let v: Value = serde_json::from_str(&body).expect("json");
                    let all: Vec<String> = v["messages"]
                        .as_array()
                        .expect("messages")
                        .iter()
                        .map(|m| {
                            format!(
                                "<{}>{}",
                                m["role"].as_str().unwrap_or(""),
                                m["content"].as_str().unwrap_or("")
                            )
                        })
                        .collect();
                    json!({ "prompt": all.join("") }).to_string()
                }
                _ => "data: {\"content\":\"A bar chart of incidents\",\"stop\":false}\n\n\
                      data: {\"content\":\".\",\"stop\":true,\"stop_type\":\"eos\"}\n\n"
                    .to_string(),
            };
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                answer.len(),
                answer
            );
        }
    });
    (port, seen)
}

#[test]
fn a_picture_reaches_the_pinned_server_as_multimodal_data_with_its_marker() {
    let marker = "<__media_7f3a__>";
    let (port, seen) = fake_server(3, marker);
    let ep = Endpoint {
        port,
        key: "k".into(),
        launch: 1,
    };
    let picture = vec![0x89, b'P', b'N', b'G', 1, 2, 3];
    let mut req = ChatRequest::new(vec![
        Message::system("Describe only what is visible."),
        // A marker pasted into the text is removed: only Folio places pictures.
        Message::user(format!(
            "What does this figure show? {DEFAULT_MEDIA_MARKER} {marker}"
        )),
    ]);
    req.images = vec![picture.clone()];
    let done = chat(&ep, &req, &Cancel::new(), |_| {}).expect("answered");
    assert_eq!(done.text, "A bar chart of incidents.");

    let seen = seen.lock().expect("lock").clone();
    let paths: Vec<&str> = seen.iter().map(|(p, _)| p.as_str()).collect();
    assert_eq!(paths, ["/props", "/apply-template", "/completion"]);
    let body: Value = serde_json::from_str(&seen[2].1).expect("json");
    let prompt = &body["prompt"];
    let text = prompt["prompt_string"].as_str().expect("prompt_string");
    assert_eq!(
        text.matches(marker).count(),
        1,
        "exactly one marker per picture: {text}"
    );
    assert!(!text.contains(DEFAULT_MEDIA_MARKER));
    assert!(
        text.starts_with("<system>Describe only what is visible.<user><__media_7f3a__>\n"),
        "{text}"
    );
    let data = prompt["multimodal_data"].as_array().expect("data");
    assert_eq!(data.len(), 1);
    let sent = base64::engine::general_purpose::STANDARD
        .decode(data[0].as_str().expect("b64"))
        .expect("decode");
    assert_eq!(sent, picture, "the picture is sent unchanged");
}

#[test]
fn without_pictures_the_prompt_is_plain_text_and_markers_go_where_folio_puts_them() {
    let msgs = vec![
        Message::user("one"),
        Message {
            role: "assistant".into(),
            content: "two".into(),
        },
        Message::user("three"),
    ];
    let m = with_media_markers(&msgs, 2, "<M>");
    assert_eq!(m[0].content, "one");
    assert_eq!(m[2].content, "<M><M>\nthree");
    let body = inference::adapter::body(&ChatRequest::new(msgs), "p").expect("body");
    assert_eq!(body["prompt"], json!("p"));
}

#[test]
fn a_vision_model_starts_with_its_projector() {
    let cfg = ServerConfig {
        dir: PathBuf::from("/x"),
        manifest: Manifest {
            name: String::new(),
            source: String::new(),
            source_sha256: String::new(),
            llama_commit: String::new(),
            native: false,
            sha256: String::new(),
            files: Default::default(),
        },
        model: PathBuf::from("/m/vision.gguf"),
        context_tokens: 4096,
        threads: 2,
        memory_limit_bytes: 1 << 30,
        log_file: None,
        restart: RestartPolicy::default(),
        embedding: false,
        projector: Some(PathBuf::from("/m/mmproj.gguf")),
    };
    let a = args(&cfg, 5000);
    let i = a.iter().position(|x| x == "--mmproj").expect("projector flag");
    assert_eq!(a[i + 1], "/m/mmproj.gguf");
    assert_eq!(
        a[a.iter().position(|x| x == "--host").expect("host") + 1],
        "127.0.0.1",
        "loopback only"
    );
    let plain = args(
        &ServerConfig {
            projector: None,
            ..cfg
        },
        5000,
    );
    assert!(!plain.iter().any(|x| x == "--mmproj"));
}

/// A GGUF header with string and bool keys only (no tensors).
fn gguf(kv: &[(&str, Kv)]) -> Vec<u8> {
    let mut b = b"GGUF".to_vec();
    b.extend_from_slice(&3u32.to_le_bytes());
    b.extend_from_slice(&0u64.to_le_bytes());
    b.extend_from_slice(&(kv.len() as u64).to_le_bytes());
    let s = |b: &mut Vec<u8>, t: &str| {
        b.extend_from_slice(&(t.len() as u64).to_le_bytes());
        b.extend_from_slice(t.as_bytes());
    };
    for (k, v) in kv {
        s(&mut b, k);
        match v {
            Kv::S(t) => {
                b.extend_from_slice(&8u32.to_le_bytes());
                s(&mut b, t);
            }
            Kv::B(x) => {
                b.extend_from_slice(&7u32.to_le_bytes());
                b.push(u8::from(*x));
            }
        }
    }
    b.extend_from_slice(&[0u8; 64]);
    b
}

enum Kv {
    S(&'static str),
    B(bool),
}

#[test]
fn only_a_vision_projector_is_accepted_as_one() {
    use inference::gguf::parse_projector;
    let ok = gguf(&[
        ("general.architecture", Kv::S("clip")),
        ("clip.has_vision_encoder", Kv::B(true)),
        ("clip.projector_type", Kv::S("qwen2.5vl_merger")),
    ]);
    let p = parse_projector(&ok[..], ok.len() as u64).expect("projector");
    assert_eq!(p.projector_type.as_deref(), Some("qwen2.5vl_merger"));
    for bad in [
        gguf(&[("general.architecture", Kv::S("llama"))]),
        gguf(&[
            ("general.architecture", Kv::S("clip")),
            ("clip.has_vision_encoder", Kv::B(false)),
        ]),
        gguf(&[("general.architecture", Kv::S("clip"))]),
        b"not a gguf at all".to_vec(),
    ] {
        assert!(parse_projector(&bad[..], bad.len() as u64).is_err());
    }
}

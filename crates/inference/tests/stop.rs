//! Stop works across threads on every OS: reads wait on the socket at most `POLL` at a time and
//! check for a Stop between waits, so a Stop pressed in the window (another thread) ends a hung
//! answer within about 250 ms even where closing the socket does not wake the read (Windows —
//! simulated here by marking the request cancelled without closing it). Waiting never loses
//! bytes: a line or chunk header split across a pause arrives whole.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use inference::adapter::{ChatRequest, InferError, Message};
use inference::backends::{ChatBackend, Ollama};
use inference::http::{send, Cancel, HttpError, Request};
use serde_json::json;

/// Read a request's head and body (the client always sends Content-Length when it has a body).
fn read_request(s: &TcpStream) {
    let mut r = BufReader::new(s.try_clone().expect("clone"));
    let mut len = 0;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).unwrap_or(0) == 0 {
            return;
        }
        if h.trim().is_empty() {
            break;
        }
        if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") {
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; len];
    let _ = r.read_exact(&mut body);
}

/// A one-connection server: reads the request, then writes `parts` with `pause` between them,
/// then (if `hang`) keeps the connection open until the client goes away.
fn server(parts: Vec<Vec<u8>>, pause: Duration, hang: bool) -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = l.local_addr().expect("addr").port();
    std::thread::spawn(move || {
        let Ok((mut s, _)) = l.accept() else { return };
        read_request(&s);
        for (i, p) in parts.iter().enumerate() {
            if i > 0 {
                std::thread::sleep(pause);
            }
            if s.write_all(p).and_then(|()| s.flush()).is_err() {
                return;
            }
        }
        if hang {
            // Hold the connection for up to 30 s (a hung server), whether or not the client
            // has closed its side.
            let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
            let mut buf = [0u8; 64];
            while matches!(s.read(&mut buf), Ok(n) if n > 0) {}
        }
    });
    port
}

fn req(timeout: Duration) -> Request<'static> {
    Request {
        method: "POST",
        path: "/completion",
        key: None,
        body: Some(b"{}"),
        timeout,
    }
}

const HEAD: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";

/// Stop from another thread `after` the start, with `stop`; returns when the read ended relative
/// to the Stop, and the result.
fn stop_from_another_thread<T>(
    after: Duration,
    stop: fn(&Cancel),
    work: impl FnOnce(&Cancel) -> T,
) -> (Duration, T) {
    let cancel = Cancel::new();
    let (tx, rx) = mpsc::channel();
    let c = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        stop(&c);
        let _ = tx.send(Instant::now());
    });
    let r = work(&cancel);
    let ended = Instant::now();
    let stopped_at = rx.recv().expect("stopped");
    (ended.saturating_duration_since(stopped_at), r)
}

#[test]
fn a_stop_from_the_window_thread_ends_a_hung_stream_within_250_ms_even_if_the_socket_stays_open() {
    for (how, stop) in [
        (
            "flag only (as on Windows)",
            Cancel::mark_cancelled_only as fn(&Cancel),
        ),
        ("socket closed", Cancel::cancel as fn(&Cancel)),
    ] {
        let parts = vec![
            HEAD.as_bytes().to_vec(),
            b"data: one\n".to_vec(),
            b"data: two\n".to_vec(),
        ];
        let port = server(parts, Duration::from_millis(20), true);
        let mut got = Vec::new();
        let (late, r) = stop_from_another_thread(Duration::from_millis(400), stop, |c| {
            // A generous gap timeout: only the Stop can end this read.
            let resp = send(port, &req(Duration::from_secs(60)), Some(c)).expect("answer");
            resp.lines(1 << 20, |l| {
                got.push(l.to_string());
                true
            })
        });
        assert_eq!(r, Err(HttpError::Cancelled), "{how}");
        assert_eq!(got, vec!["data: one", "data: two"], "{how}: what arrived is kept");
        assert!(
            late < Duration::from_millis(250),
            "{how}: ended {late:?} after Stop"
        );
    }
}

#[test]
fn a_stop_while_waiting_for_the_server_to_answer_at_all_ends_within_250_ms() {
    let port = server(Vec::new(), Duration::ZERO, true);
    let (late, r) = stop_from_another_thread(Duration::from_millis(300), Cancel::mark_cancelled_only, |c| {
        send(port, &req(Duration::from_secs(60)), Some(c)).map(|_| ())
    });
    assert_eq!(r, Err(HttpError::Cancelled));
    assert!(late < Duration::from_millis(250), "ended {late:?} after Stop");
}

#[test]
fn a_backend_stream_stopped_from_another_thread_keeps_its_pieces() {
    let lines: Vec<Vec<u8>> = std::iter::once(HEAD.as_bytes().to_vec())
        .chain(
            ["The ", "engineer "]
                .iter()
                .map(|p| format!("{}\n", json!({ "message": { "content": p }, "done": false })).into_bytes()),
        )
        .collect();
    let port = server(lines, Duration::from_millis(10), true);
    let b = Ollama {
        port,
        model: "m".into(),
    };
    let mut got = String::new();
    let (late, r) = stop_from_another_thread(Duration::from_millis(400), Cancel::mark_cancelled_only, |c| {
        b.stream(&ChatRequest::new(vec![Message::user("Say hello")]), c, &mut |t| {
            got.push_str(t)
        })
    });
    assert!(matches!(r, Err(InferError::Cancelled)), "{r:?}");
    assert_eq!(got, "The engineer ");
    assert!(late < Duration::from_millis(250), "ended {late:?} after Stop");
}

#[test]
fn a_line_split_across_pauses_arrives_whole_even_inside_a_character() {
    // "café" with the é (C3 A9) split between two packets, 350 ms apart (several poll steps).
    let parts = vec![
        HEAD.as_bytes().to_vec(),
        b"data: caf\xC3".to_vec(),
        b"\xA9 au lait\n".to_vec(),
        b"data: end\n".to_vec(),
    ];
    let port = server(parts, Duration::from_millis(350), false);
    let mut got = Vec::new();
    send(port, &req(Duration::from_secs(10)), Some(&Cancel::new()))
        .expect("answer")
        .lines(1 << 20, |l| {
            got.push(l.to_string());
            true
        })
        .expect("read");
    assert_eq!(got, vec!["data: café au lait", "data: end"]);
}

#[test]
fn a_chunked_answer_split_inside_its_chunk_headers_is_read_whole() {
    let head = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
    let body = "data: hello world\n"; // 18 bytes = 0x12
    let parts = vec![
        head.as_bytes().to_vec(),
        b"1".to_vec(),
        b"2\r\n".to_vec(),
        body.as_bytes()[..7].to_vec(),
        body.as_bytes()[7..].to_vec(),
        b"\r".to_vec(),
        b"\n0\r\n".to_vec(),
        b"\r\n".to_vec(),
    ];
    let port = server(parts, Duration::from_millis(150), false);
    let mut got = Vec::new();
    send(port, &req(Duration::from_secs(10)), Some(&Cancel::new()))
        .expect("answer")
        .lines(1 << 20, |l| {
            got.push(l.to_string());
            true
        })
        .expect("read");
    assert_eq!(got, vec!["data: hello world"]);
    // The same through `text`.
    let port = server(
        vec![
            head.as_bytes().to_vec(),
            b"5\r".to_vec(),
            b"\nhello\r\n0\r\n\r\n".to_vec(),
        ],
        Duration::from_millis(250),
        false,
    );
    let t = send(port, &req(Duration::from_secs(10)), None)
        .expect("answer")
        .text(1024)
        .expect("text");
    assert_eq!(t, "hello");
}

#[test]
fn the_request_timeout_is_still_the_longest_gap_between_bytes() {
    let port = server(
        vec![HEAD.as_bytes().to_vec(), b"data: one\n".to_vec()],
        Duration::ZERO,
        true,
    );
    let started = Instant::now();
    let r = send(port, &req(Duration::from_millis(600)), Some(&Cancel::new()))
        .expect("answer")
        .lines(1 << 20, |_| true);
    let took = started.elapsed();
    assert_eq!(r, Err(HttpError::TimedOut));
    assert!(
        took >= Duration::from_millis(550) && took < Duration::from_secs(5),
        "{took:?}"
    );
}

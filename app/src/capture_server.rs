//! Folio Capture's local receiver: the only thing the browser extension can talk to.
//!
//! * Bound to 127.0.0.1 only, and every request's peer address is checked again.
//! * Off unless the student turns it on; turning it off closes the socket.
//! * DNS-rebinding and cross-site defence: exactly one `Host` header, naming 127.0.0.1 or
//!   localhost on this port, and any `Origin` must be a browser extension (`chrome-extension://`,
//!   `moz-extension://`, `safari-web-extension://`). A web page that tries to post here is refused
//!   before anything is read. No CORS headers are ever sent, so a page cannot read an answer.
//! * Pairing: the student starts pairing in Folio, which shows a one-time code (5 minutes). The
//!   extension posts the code once and receives a random token; only the token's SHA-256 is
//!   stored. Every other request needs `Authorization: Bearer <token>` (64 hex digits).
//! * Size limits: request line and headers 16 KB together, pairing and "show" 4 KB, a capture
//!   48 MB; larger is refused unread. Chunked bodies and repeated lengths are refused.
//! * Rate limits: at most 8 requests at once, 10 pairing attempts and 60 refused (unpaired)
//!   requests a minute, 30 captures a minute, one capture saved at a time.
//! * A capture is refused before its body is read when Folio cannot keep it (no project open,
//!   or the open project is open for review).
//! * Strict isolation (ADR-0030) does not turn the receiver off: it governs what Folio sends
//!   out, and a capture is an inbound, loopback-only action the student starts in their own
//!   browser after pairing it. The receiver has its own switch, off by default (ADR-0056 §6).
//!
//! Kept free of Tauri types; the shell supplies a [`Backend`].

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

/// The fixed local port the extension looks for.
pub const PORT: u16 = 47615;
/// Largest capture accepted.
pub const MAX_BODY: usize = 48 << 20;
const MAX_SMALL_BODY: usize = 4 << 10;
const MAX_HEADERS: usize = 16 << 10;
/// Requests served at once; more are answered "busy" and closed.
pub const MAX_CONNECTIONS: usize = 8;
const PAIR_PER_MINUTE: usize = 10;
const REFUSED_PER_MINUTE: usize = 60;
const CAPTURES_PER_MINUTE: usize = 30;
const HELLO_PER_MINUTE: usize = 60;

/// A refusal from Folio: the HTTP status and the reason shown to the student.
pub type Refusal = (u16, String);

/// What the receiver asks of Folio.
pub trait Backend: Send + Sync + 'static {
    /// Exchange a one-time pairing code for a token, or say why not.
    fn pair(&self, code: &str, label: &str) -> Result<String, String>;
    /// Is this a paired, unrevoked token (and is capture on)?
    fn authorized(&self, token: &str) -> bool;
    /// Could a capture be kept right now (a project open, not in review)? Asked before a
    /// capture's body is read.
    fn ready(&self) -> Result<(), Refusal>;
    /// Bring a capture into the open project. The answer goes back to the extension.
    fn ingest(&self, body: &[u8]) -> Result<Value, Refusal>;
    /// What the extension may know: whether a project is open, its name, whether it is
    /// open for review.
    fn status(&self) -> Value;
    /// The student asked to see a captured source in Folio ("Show in Folio").
    fn show(&self, source_id: &str) -> Result<Value, Refusal>;
    /// Folio's proof that it is the Folio this extension paired with (audit O7):
    /// [`domain::capture::proof`] for a token's id and the extension's fresh nonce. `None`:
    /// no paired extension has that id.
    fn prove(&self, token_id: &str, nonce: &str) -> Option<String>;
}

/// The HTTP status for a refusal from the core: no project or a read-only project is a
/// conflict with Folio's state (409 / 423), anything malformed is 422, a fault is 500.
pub fn status_for(e: &csm::ErrorEnvelope) -> Refusal {
    let code = match e.code {
        csm::ErrorCode::NotFoundProject => 409,
        csm::ErrorCode::AuthDenied => 423,
        csm::ErrorCode::NotFoundRecord => 404,
        csm::ErrorCode::ValidationPayload
        | csm::ErrorCode::ValidationContractVersion
        | csm::ErrorCode::ValidationUnknownCommand => 422,
        csm::ErrorCode::ConflictStaleRevision | csm::ErrorCode::ConflictIdempotency => 409,
        _ => 500,
    };
    (code, e.summary.clone())
}

/// A sliding one-minute window of events.
struct Window {
    max: usize,
    hits: Mutex<VecDeque<Instant>>,
}

impl Window {
    fn new(max: usize) -> Self {
        Self {
            max,
            hits: Mutex::new(VecDeque::new()),
        }
    }
    /// Count one more; false when the window is already full.
    fn allow(&self) -> bool {
        let Ok(mut h) = self.hits.lock() else {
            return false;
        };
        let now = Instant::now();
        while h
            .front()
            .is_some_and(|t| now.duration_since(*t) > Duration::from_secs(60))
        {
            h.pop_front();
        }
        if h.len() >= self.max {
            return false;
        }
        h.push_back(now);
        true
    }
}

struct Shared {
    backend: Arc<dyn Backend>,
    port: u16,
    active: AtomicUsize,
    pairing: Window,
    refused: Window,
    captures: Window,
    hello: Window,
    saving: Mutex<()>,
}

/// A running receiver. Dropping or [`Server::stop`] closes it.
pub struct Server {
    stop: Arc<AtomicBool>,
    port: u16,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn port(&self) -> u16 {
        self.port
    }
    pub fn stop(mut self) {
        self.halt();
    }
    fn halt(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.halt();
    }
}

/// Start listening on 127.0.0.1:`port` (0 picks a free port, for tests).
pub fn start(port: u16, backend: Arc<dyn Backend>) -> std::io::Result<Server> {
    let listener = TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port)))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let shared = Arc::new(Shared {
        backend,
        port,
        active: AtomicUsize::new(0),
        pairing: Window::new(PAIR_PER_MINUTE),
        refused: Window::new(REFUSED_PER_MINUTE),
        captures: Window::new(CAPTURES_PER_MINUTE),
        hello: Window::new(HELLO_PER_MINUTE),
        saving: Mutex::new(()),
    });
    let thread = std::thread::Builder::new()
        .name("folio-capture".into())
        .spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        if shared.active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                            shared.active.fetch_sub(1, Ordering::SeqCst);
                            let _ = busy(stream);
                            continue;
                        }
                        let shared = shared.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = serve(stream, peer, &shared) {
                                tracing::debug!(error = %e, "capture request ended early");
                            }
                            shared.active.fetch_sub(1, Ordering::SeqCst);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "capture receiver accept failed");
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
        })?;
    Ok(Server {
        stop,
        port,
        thread: Some(thread),
    })
}

/// Too many requests at once: answered without reading anything.
fn busy(stream: TcpStream) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut w = stream;
    reply(
        &mut w,
        503,
        &json!({ "error": "Folio is busy with other requests. Try again in a moment." }),
    )
}

/// The checks made before anything else is read: loopback peer, our own Host, extension Origin.
pub fn check_request(
    peer: IpAddr,
    host: Option<&str>,
    origin: Option<&str>,
    port: u16,
) -> Result<(), (u16, &'static str)> {
    if !peer.is_loopback() {
        return Err((403, "Folio Capture only accepts requests from this computer."));
    }
    let host_ok = host.is_some_and(|h| {
        let h = h.trim().to_ascii_lowercase();
        h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}")
    });
    if !host_ok {
        return Err((403, "Unexpected Host."));
    }
    if let Some(o) = origin {
        let o = o.trim().to_ascii_lowercase();
        let extension = [
            "chrome-extension://",
            "moz-extension://",
            "safari-web-extension://",
        ]
        .iter()
        .any(|p| o.starts_with(p));
        if !extension {
            return Err((403, "Only the Folio Capture extension may send captures."));
        }
    }
    Ok(())
}

/// A bearer token as the extension holds it: 64 hex digits. Anything else is not looked up.
pub fn bearer(header: &str) -> Option<String> {
    let (scheme, token) = header.trim().split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer")
        && token.len() == 64
        && token.bytes().all(|b| b.is_ascii_hexdigit()))
    .then(|| token.to_ascii_lowercase())
}

#[derive(Default)]
struct Request {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    token: Option<String>,
    length: Option<usize>,
    /// Something about the head that is refused outright (repeated or chunked framing).
    malformed: bool,
}

/// Read the request line and headers, at most [`MAX_HEADERS`] bytes in all (a line with no end
/// cannot make the receiver read without limit).
fn read_head(r: &mut impl BufRead) -> std::io::Result<Option<Request>> {
    let mut limited = r.take(MAX_HEADERS as u64);
    let mut line = String::new();
    if limited.read_line(&mut line)? == 0 || !line.ends_with('\n') {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let (method, path) = match (parts.next(), parts.next(), parts.next()) {
        (Some(m), Some(p), Some(v)) if v.starts_with("HTTP/1.") => (m.to_string(), p.to_string()),
        _ => return Ok(None),
    };
    let mut req = Request {
        method,
        path,
        ..Request::default()
    };
    loop {
        let mut h = String::new();
        let n = limited.read_line(&mut h)?;
        if n == 0 || !h.ends_with('\n') {
            // The headers did not end within the limit, or the connection closed mid-head.
            return Ok(None);
        }
        if h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => {
                    req.malformed |= req.host.is_some();
                    req.host = Some(v);
                }
                "origin" => {
                    req.malformed |= req.origin.is_some();
                    req.origin = Some(v);
                }
                "authorization" => req.token = bearer(&v),
                "content-length" => {
                    req.malformed |= req.length.is_some();
                    match v.parse() {
                        Ok(n) => req.length = Some(n),
                        Err(_) => req.malformed = true,
                    }
                }
                "transfer-encoding" => req.malformed = true,
                _ => {}
            }
        }
    }
    Ok(Some(req))
}

fn serve(stream: TcpStream, peer: SocketAddr, shared: &Shared) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut drain = stream.try_clone()?;
    let answered = answer(stream, peer, shared);
    // A refusal can come before the caller finished sending (a body refused from its header).
    // Close gently: stop writing, then read and drop what is still coming for a moment, so the
    // caller receives the answer instead of a reset connection.
    let _ = drain.shutdown(std::net::Shutdown::Write);
    let _ = drain.set_read_timeout(Some(Duration::from_millis(500)));
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut sink = [0u8; 16 << 10];
    while Instant::now() < deadline {
        match drain.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    answered
}

fn answer(stream: TcpStream, peer: SocketAddr, shared: &Shared) -> std::io::Result<()> {
    let mut w = stream.try_clone()?;
    let refuse = |w: &mut TcpStream, code: u16, why: &str| reply(w, code, &json!({ "error": why }));
    // Refuse a peer that is not this computer before reading a byte of what it sends.
    if !peer.ip().is_loopback() {
        return refuse(
            &mut w,
            403,
            "Folio Capture only accepts requests from this computer.",
        );
    }
    let mut r = BufReader::new(stream);
    let Some(req) = read_head(&mut r)? else {
        return refuse(&mut w, 400, "Bad request.");
    };
    if req.malformed {
        return refuse(&mut w, 400, "Bad request.");
    }
    if let Err((code, why)) =
        check_request(peer.ip(), req.host.as_deref(), req.origin.as_deref(), shared.port)
    {
        return refuse(&mut w, code, why);
    }
    if req.method == "OPTIONS" {
        return reply(&mut w, 204, &Value::Null);
    }
    let backend = shared.backend.as_ref();
    let authorized = req.token.as_deref().is_some_and(|t| backend.authorized(t));
    let mut body = |limit: usize| -> Result<Vec<u8>, (u16, &'static str)> {
        let n = req.length.ok_or((411, "A length is required."))?;
        if n > limit {
            return Err((413, "That capture is too large."));
        }
        let mut b = vec![0; n];
        r.read_exact(&mut b)
            .map_err(|_| (400, "The request was cut short."))?;
        Ok(b)
    };
    let route = (req.method.as_str(), req.path.as_str());
    let known = matches!(
        route,
        ("POST", "/pair")
            | ("POST", "/hello")
            | ("GET", "/status")
            | ("POST", "/capture")
            | ("POST", "/show")
    );
    if !known {
        return refuse(&mut w, 404, "Not found.");
    }
    if route != ("POST", "/pair") && route != ("POST", "/hello") && !authorized {
        // Unpaired callers are refused before any body is read, and only so often.
        if !shared.refused.allow() {
            return refuse(&mut w, 429, "Too many requests. Wait a minute and try again.");
        }
        return refuse(&mut w, 401, "Pair this extension with Folio first.");
    }
    match route {
        ("POST", "/pair") => {
            if !shared.pairing.allow() {
                return refuse(
                    &mut w,
                    429,
                    "Too many pairing attempts. Wait a minute, then show a new code in Folio.",
                );
            }
            let b = match body(MAX_SMALL_BODY) {
                Ok(b) => b,
                Err((c, why)) => return refuse(&mut w, c, why),
            };
            let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
            let (code, label) = (
                v["code"].as_str().unwrap_or(""),
                v["label"].as_str().unwrap_or("Browser extension"),
            );
            match backend.pair(code, label) {
                Ok(token) => reply(&mut w, 200, &json!({ "token": token })),
                Err(why) => refuse(&mut w, 403, &why),
            }
        }
        // Before it sends its token, the extension asks Folio to prove it is the Folio it paired
        // with; another program on this port cannot (audit O7). No token travels here.
        ("POST", "/hello") => {
            if !shared.hello.allow() {
                return refuse(&mut w, 429, "Too many requests. Wait a minute and try again.");
            }
            let b = match body(MAX_SMALL_BODY) {
                Ok(b) => b,
                Err((c, why)) => return refuse(&mut w, c, why),
            };
            let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
            match backend.prove(
                v["token_id"].as_str().unwrap_or(""),
                v["nonce"].as_str().unwrap_or(""),
            ) {
                Some(proof) => reply(&mut w, 200, &json!({ "proof": proof })),
                None => refuse(&mut w, 401, "Pair this extension with Folio first."),
            }
        }
        ("GET", "/status") => reply(&mut w, 200, &backend.status()),
        ("POST", "/show") => {
            let b = match body(MAX_SMALL_BODY) {
                Ok(b) => b,
                Err((c, why)) => return refuse(&mut w, c, why),
            };
            let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
            match backend.show(v["source_id"].as_str().unwrap_or("")) {
                Ok(v) => reply(&mut w, 200, &v),
                Err((c, why)) => refuse(&mut w, c, &why),
            }
        }
        _ => {
            // A capture: refused unread when Folio cannot keep it, when too many came this
            // minute, or while the previous one is still being saved.
            if let Err((c, why)) = backend.ready() {
                return refuse(&mut w, c, &why);
            }
            if !shared.captures.allow() {
                return refuse(
                    &mut w,
                    429,
                    "Too many captures this minute. Wait a moment and try again.",
                );
            }
            let Ok(_saving) = shared.saving.try_lock() else {
                return refuse(
                    &mut w,
                    429,
                    "Folio is still saving the previous capture. Try again in a moment.",
                );
            };
            let b = match body(MAX_BODY) {
                Ok(b) => b,
                Err((c, why)) => return refuse(&mut w, c, why),
            };
            match backend.ingest(&b) {
                Ok(v) => reply(&mut w, 200, &v),
                Err((c, why)) => refuse(&mut w, c, &why),
            }
        }
    }
}

fn reply(w: &mut TcpStream, code: u16, body: &Value) -> std::io::Result<()> {
    let text = match code {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        411 => "Length Required",
        413 => "Payload Too Large",
        423 => "Locked",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Unprocessable Entity",
    };
    let b = if code == 204 {
        String::new()
    } else {
        body.to_string()
    };
    write!(
        w,
        "HTTP/1.1 {code} {text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n{b}",
        b.len()
    )?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The servers here bind ephemeral ports and some tests check a port is free after `stop`;
    /// run them one at a time so another test's server can't take the freed port meanwhile.
    static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn serial() -> std::sync::MutexGuard<'static, ()> {
        SERIAL.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tok() -> String {
        "ab".repeat(32)
    }

    struct Fake {
        ingested: Mutex<Vec<usize>>,
        ready: Mutex<Result<(), Refusal>>,
        shown: Mutex<Vec<String>>,
    }
    impl Fake {
        fn new() -> Arc<Self> {
            Arc::new(Fake {
                ingested: Mutex::new(Vec::new()),
                ready: Mutex::new(Ok(())),
                shown: Mutex::new(Vec::new()),
            })
        }
    }
    impl Backend for Fake {
        fn pair(&self, code: &str, _label: &str) -> Result<String, String> {
            if code == "123456" {
                Ok(tok())
            } else {
                Err("That code is not valid.".into())
            }
        }
        fn authorized(&self, token: &str) -> bool {
            token == tok()
        }
        fn ready(&self) -> Result<(), Refusal> {
            self.ready.lock().expect("lock").clone()
        }
        fn ingest(&self, body: &[u8]) -> Result<Value, Refusal> {
            self.ingested.lock().expect("lock").push(body.len());
            if body.starts_with(b"{") {
                Ok(json!({ "ok": true }))
            } else {
                Err((422, "The capture was not understood.".into()))
            }
        }
        fn status(&self) -> Value {
            json!({ "project": "Paper" })
        }
        fn prove(&self, token_id: &str, nonce: &str) -> Option<String> {
            let h = domain::capture::token_hash(&tok());
            (token_id == &h[..16])
                .then(|| domain::capture::proof_for(&h, nonce))
                .flatten()
        }
        fn show(&self, source_id: &str) -> Result<Value, Refusal> {
            if source_id.starts_with("src_") {
                self.shown.lock().expect("lock").push(source_id.into());
                Ok(json!({ "shown": true }))
            } else {
                Err((404, "That source is not in the open project.".into()))
            }
        }
    }

    fn send(port: u16, raw: &[u8]) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(10)))
            .expect("timeout");
        let _ = s.write_all(raw);
        let _ = s.shutdown(std::net::Shutdown::Write);
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        let code = out
            .split_whitespace()
            .nth(1)
            .and_then(|c| c.parse().ok())
            .unwrap_or(0);
        (code, out)
    }

    fn post(port: u16, path: &str, extra: &str, body: &str) -> (u16, String) {
        send(
            port,
            format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: chrome-extension://abc\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
    }

    fn auth() -> String {
        format!("Authorization: Bearer {}\r\n", tok())
    }

    #[test]
    fn only_this_computer_and_only_the_extension_are_accepted() {
        let _serial = serial();
        let lo: IpAddr = "127.0.0.1".parse().expect("ip");
        let lan: IpAddr = "192.168.1.20".parse().expect("ip");
        assert!(check_request(lo, Some("127.0.0.1:47615"), Some("chrome-extension://abc"), 47615).is_ok());
        assert!(check_request(lo, Some("localhost:47615"), None, 47615).is_ok());
        assert_eq!(
            check_request(lan, Some("127.0.0.1:47615"), None, 47615)
                .expect_err("refused")
                .0,
            403
        );
        // A web page posting to the loopback port, or a rebinding domain, is refused.
        assert!(check_request(lo, Some("127.0.0.1:47615"), Some("https://evil.example"), 47615).is_err());
        assert!(check_request(lo, Some("127.0.0.1:47615"), Some("null"), 47615).is_err());
        assert!(check_request(lo, Some("evil.example:47615"), None, 47615).is_err());
        assert!(check_request(lo, Some("127.0.0.1:80"), None, 47615).is_err());
        assert!(check_request(lo, None, None, 47615).is_err());
    }

    #[test]
    fn a_token_is_sixty_four_hex_digits_after_bearer_in_any_case() {
        let _serial = serial();
        let t = tok();
        assert_eq!(bearer(&format!("Bearer {t}")), Some(t.clone()));
        assert_eq!(bearer(&format!("bearer {}", t.to_uppercase())), Some(t.clone()));
        assert_eq!(bearer(&format!("Basic {t}")), None);
        assert_eq!(bearer("Bearer short"), None);
        assert_eq!(bearer(&format!("Bearer {}zz", &t[..62])), None);
        assert_eq!(bearer(""), None);
    }

    #[test]
    fn refusals_from_the_core_get_the_status_that_says_why() {
        let _serial = serial();
        let e = |c, s: &str| csm::ErrorEnvelope::new(c, s, "t");
        assert_eq!(
            status_for(&e(csm::ErrorCode::NotFoundProject, "Open a project")).0,
            409
        );
        assert_eq!(status_for(&e(csm::ErrorCode::AuthDenied, "review")).0, 423);
        assert_eq!(status_for(&e(csm::ErrorCode::ValidationPayload, "bad")).0, 422);
        assert_eq!(status_for(&e(csm::ErrorCode::InternalInvariant, "oops")).0, 500);
        assert_eq!(status_for(&e(csm::ErrorCode::ValidationPayload, "bad")).1, "bad");
    }

    #[test]
    fn unpaired_web_and_oversize_requests_are_refused_and_nothing_is_ingested() {
        let _serial = serial();
        let fake = Fake::new();
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();

        // No token.
        assert_eq!(post(port, "/capture", "", "{}").0, 401);
        // Wrong token, and a token that is not a token.
        assert_eq!(
            post(
                port,
                "/capture",
                &format!("Authorization: Bearer {}\r\n", "cd".repeat(32)),
                "{}"
            )
            .0,
            401
        );
        assert_eq!(
            post(port, "/capture", "Authorization: Bearer nope\r\n", "{}").0,
            401
        );
        // A web page's origin.
        let (code, _) = send(
            port,
            format!("POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\n{}Content-Length: 2\r\n\r\n{{}}", auth()).as_bytes(),
        );
        assert_eq!(code, 403);
        // Too large: refused from the header, before the body is read.
        let (code, _) = send(
            port,
            format!(
                "POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}Content-Length: {}\r\n\r\n",
                auth(),
                MAX_BODY + 1
            )
            .as_bytes(),
        );
        assert_eq!(code, 413);
        // Wrong pairing code.
        assert_eq!(post(port, "/pair", "", r#"{"code":"000000"}"#).0, 403);
        // Unknown paths and methods.
        assert_eq!(post(port, "/admin", &auth(), "{}").0, 404);
        let (code, _) = send(
            port,
            format!(
                "DELETE /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}\r\n",
                auth()
            )
            .as_bytes(),
        );
        assert_eq!(code, 404);
        assert!(
            fake.ingested.lock().expect("lock").is_empty(),
            "nothing got through"
        );

        // The right code pairs; the token then works.
        let (code, body) = post(port, "/pair", "", r#"{"code":"123456","label":"Chrome"}"#);
        assert_eq!(code, 200, "{body}");
        let (code, body) = post(port, "/capture", &auth(), r#"{"x":1}"#);
        assert_eq!(code, 200, "{body}");
        assert!(body.contains("X-Content-Type-Options: nosniff"));
        assert!(
            !body.to_ascii_lowercase().contains("access-control-allow"),
            "no CORS, ever"
        );
        assert_eq!(*fake.ingested.lock().expect("lock"), vec![7]);
        // A malformed capture is refused with the core's reason.
        let (code, body) = post(port, "/capture", &auth(), "not json");
        assert_eq!(code, 422, "{body}");
        assert!(body.contains("not understood"));
        server.stop();
        // Off means off: nothing listens any more (the listener may take a moment to close on a
        // busy machine, so allow it up to two seconds).
        let closed = (0..40).any(|_| {
            if TcpStream::connect(("127.0.0.1", port)).is_err() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            false
        });
        assert!(closed, "the capture server still listens after stop");
    }

    #[test]
    fn malformed_heads_are_refused_without_reading_without_limit() {
        let _serial = serial();
        let fake = Fake::new();
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();
        // A request line that never ends.
        let (code, _) = send(port, &vec![b'A'; MAX_HEADERS + 10]);
        assert_eq!(code, 400);
        // Headers past the limit.
        let big = format!(
            "GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {}\r\n\r\n",
            "a".repeat(MAX_HEADERS)
        );
        assert_eq!(send(port, big.as_bytes()).0, 400);
        // Two lengths, a chunked body, two hosts, a bad length, no HTTP version.
        for extra in [
            "Content-Length: 2\r\nContent-Length: 50\r\n",
            "Transfer-Encoding: chunked\r\n",
            "Host: evil.example\r\n",
            "Content-Length: -1\r\n",
        ] {
            let raw = format!(
                "POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}{extra}\r\n{{}}",
                auth()
            );
            assert_eq!(send(port, raw.as_bytes()).0, 400, "{extra}");
        }
        assert_eq!(send(port, b"GET /status\r\n\r\n").0, 400);
        // No length at all.
        let raw = format!(
            "POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}\r\n",
            auth()
        );
        assert_eq!(send(port, raw.as_bytes()).0, 411);
        assert!(fake.ingested.lock().expect("lock").is_empty());
    }

    #[test]
    fn a_capture_folio_cannot_keep_is_refused_before_its_body_is_read() {
        let _serial = serial();
        let fake = Fake::new();
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();
        *fake.ready.lock().expect("lock") = Err((409, "Open a project in Folio first.".into()));
        // A huge declared body that never comes: answered at once, from the header.
        let t = Instant::now();
        let (code, body) = send(
            port,
            format!(
                "POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}Content-Length: 40000000\r\n\r\n",
                auth()
            )
            .as_bytes(),
        );
        assert_eq!(code, 409, "{body}");
        assert!(body.contains("Open a project"));
        assert!(t.elapsed() < Duration::from_secs(5));
        *fake.ready.lock().expect("lock") = Err((423, "This project is open for review.".into()));
        assert_eq!(post(port, "/capture", &auth(), "{}").0, 423);
        assert!(fake.ingested.lock().expect("lock").is_empty());
        // Status and Show in Folio still answer.
        let (code, body) = send(
            port,
            format!("GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}\r\n", auth()).as_bytes(),
        );
        assert_eq!(code, 200, "{body}");
        assert_eq!(post(port, "/show", &auth(), r#"{"source_id":"src_1"}"#).0, 200);
        assert_eq!(post(port, "/show", &auth(), r#"{"source_id":"nope"}"#).0, 404);
        assert_eq!(post(port, "/show", "", r#"{"source_id":"src_1"}"#).0, 401);
        assert_eq!(*fake.shown.lock().expect("lock"), vec!["src_1".to_string()]);
    }

    #[test]
    fn pairing_guesses_and_unpaired_requests_are_rate_limited() {
        let _serial = serial();
        let fake = Fake::new();
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();
        let codes: Vec<u16> = (0..PAIR_PER_MINUTE + 2)
            .map(|_| post(port, "/pair", "", r#"{"code":"000000"}"#).0)
            .collect();
        assert!(codes[..PAIR_PER_MINUTE].iter().all(|c| *c == 403), "{codes:?}");
        assert_eq!(codes[PAIR_PER_MINUTE..], [429, 429]);
        // Even the right code waits now: guessing cannot be sped up.
        assert_eq!(post(port, "/pair", "", r#"{"code":"123456"}"#).0, 429);
        let refused: Vec<u16> = (0..REFUSED_PER_MINUTE + 1)
            .map(|_| post(port, "/capture", "", "{}").0)
            .collect();
        assert_eq!(refused[REFUSED_PER_MINUTE], 429);
        // A paired extension is not held up by others' refusals.
        assert_eq!(post(port, "/capture", &auth(), "{}").0, 200);
    }

    #[test]
    fn too_many_requests_at_once_are_turned_away() {
        let _serial = serial();
        let fake = Fake::new();
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();
        // Hold MAX_CONNECTIONS connections open with half a request each.
        let held: Vec<TcpStream> = (0..MAX_CONNECTIONS)
            .map(|_| {
                let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
                s.write_all(b"GET /status HTTP/1.1\r\n").expect("write");
                s
            })
            .collect();
        std::thread::sleep(Duration::from_millis(300));
        let (code, _) = send(
            port,
            format!("GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes(),
        );
        assert_eq!(code, 503);
        drop(held);
        std::thread::sleep(Duration::from_millis(300));
        let (code, _) = send(
            port,
            format!("GET /status HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{}\r\n", auth()).as_bytes(),
        );
        assert_eq!(code, 200);
    }

    /// Audit O7: whoever answers on the port must prove it is the Folio the extension paired
    /// with, without the token travelling: only a paired token's id gets a proof, and the proof
    /// is the HMAC the extension checks.
    #[test]
    fn folio_proves_itself_without_the_token_travelling() {
        let _serial = serial();
        let server = start(0, Fake::new()).expect("start");
        let port = server.port();
        let h = domain::capture::token_hash(&tok());
        let nonce = "5a".repeat(16);
        let body = format!(r#"{{"token_id":"{}","nonce":"{nonce}"}}"#, &h[..16]);
        let (code, text) = post(port, "/hello", "", &body);
        assert_eq!(code, 200, "{text}");
        let v: Value = serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap_or("")).expect("json");
        let expected = hex::encode(domain::capture::hmac_sha256(
            &hex::decode(&h).expect("hex"),
            format!("folio-capture-proof-v1:{nonce}").as_bytes(),
        ));
        assert_eq!(v["proof"], expected.as_str());
        assert!(
            !text.contains(&tok()) && !text.contains(&h),
            "neither token nor hash is sent"
        );
        // An unknown id gets no proof.
        let (code, _) = post(
            port,
            "/hello",
            "",
            &format!(r#"{{"token_id":"0000000000000000","nonce":"{nonce}"}}"#),
        );
        assert_eq!(code, 401);
        server.stop();
    }

    /// Audit O7: when another program already listens on the port, the receiver does not
    /// start, and the error says the address is in use (the shell then shows no pairing code).
    #[test]
    fn a_port_another_program_holds_is_reported_as_taken() {
        let _serial = serial();
        let other = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = other.local_addr().expect("addr").port();
        let e = start(port, Fake::new()).err().expect("refused");
        assert_eq!(e.kind(), std::io::ErrorKind::AddrInUse);
    }
}

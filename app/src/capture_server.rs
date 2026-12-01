//! Folio Capture's local receiver: the only thing the browser extension can talk to.
//!
//! * Bound to 127.0.0.1 only, and every request's peer address is checked again.
//! * Off unless the student turns it on; turning it off closes the socket.
//! * DNS-rebinding and cross-site defence: the `Host` header must name 127.0.0.1 or localhost on
//!   this port, and any `Origin` must be a browser extension (`chrome-extension://`,
//!   `moz-extension://`, `safari-web-extension://`). A web page that tries to post here is refused
//!   before anything is read. No CORS headers are ever sent, so a page cannot read an answer.
//! * Pairing: the student starts pairing in Folio, which shows a one-time code (5 minutes). The
//!   extension posts the code once and receives a random token; only the token's SHA-256 is
//!   stored. Every other request needs `Authorization: Bearer <token>`.
//! * Size limits: headers 16 KB, pairing 4 KB, a capture 48 MB; larger is refused unread.
//!
//! Kept free of Tauri types; the shell supplies a [`Backend`].

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};

/// The fixed local port the extension looks for.
pub const PORT: u16 = 47615;
/// Largest capture accepted.
pub const MAX_BODY: usize = 48 << 20;
const MAX_PAIR_BODY: usize = 4 << 10;
const MAX_HEADERS: usize = 16 << 10;

/// What the receiver asks of Folio.
pub trait Backend: Send + Sync + 'static {
    /// Exchange a one-time pairing code for a token, or say why not.
    fn pair(&self, code: &str, label: &str) -> Result<String, String>;
    /// Is this a paired, unrevoked token (and is capture on)?
    fn authorized(&self, token: &str) -> bool;
    /// Bring a capture into the open project. The answer goes back to the extension.
    fn ingest(&self, body: &[u8]) -> Result<Value, String>;
    /// What the extension may know: whether a project is open, and its name.
    fn status(&self) -> Value;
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
    let thread = std::thread::Builder::new()
        .name("folio-capture".into())
        .spawn(move || {
            while !flag.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, peer)) => {
                        let backend = backend.clone();
                        std::thread::spawn(move || {
                            if let Err(e) = serve(stream, peer, port, backend.as_ref()) {
                                tracing::debug!(error = %e, "capture request ended early");
                            }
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

struct Request {
    method: String,
    path: String,
    host: Option<String>,
    origin: Option<String>,
    token: Option<String>,
    length: Option<usize>,
}

fn read_head(r: &mut BufReader<TcpStream>) -> std::io::Result<Option<Request>> {
    let mut line = String::new();
    let mut total = r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = match (parts.next(), parts.next()) {
        (Some(m), Some(p)) => (m.to_string(), p.to_string()),
        _ => return Ok(None),
    };
    let mut req = Request {
        method,
        path,
        host: None,
        origin: None,
        token: None,
        length: None,
    };
    loop {
        let mut h = String::new();
        let n = r.read_line(&mut h)?;
        total += n;
        if total > MAX_HEADERS {
            return Ok(None);
        }
        if n == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            let v = v.trim().to_string();
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => req.host = Some(v),
                "origin" => req.origin = Some(v),
                "authorization" => req.token = v.strip_prefix("Bearer ").map(|t| t.trim().to_string()),
                "content-length" => req.length = v.parse().ok(),
                _ => {}
            }
        }
    }
    Ok(Some(req))
}

fn serve(stream: TcpStream, peer: SocketAddr, port: u16, backend: &dyn Backend) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut w = stream.try_clone()?;
    // Refuse a peer that is not this computer before reading a byte of what it sends.
    if !peer.ip().is_loopback() {
        return reply(
            &mut w,
            403,
            &json!({ "error": "Folio Capture only accepts requests from this computer." }),
        );
    }
    let mut r = BufReader::new(stream);
    let Some(req) = read_head(&mut r)? else {
        return reply(&mut w, 400, &json!({ "error": "Bad request." }));
    };
    if let Err((code, why)) = check_request(peer.ip(), req.host.as_deref(), req.origin.as_deref(), port) {
        return reply(&mut w, code, &json!({ "error": why }));
    }
    if req.method == "OPTIONS" {
        return reply(&mut w, 204, &Value::Null);
    }
    let authorized = || req.token.as_deref().is_some_and(|t| backend.authorized(t));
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
    match (req.method.as_str(), req.path.as_str()) {
        ("POST", "/pair") => {
            let b = match body(MAX_PAIR_BODY) {
                Ok(b) => b,
                Err((c, why)) => return reply(&mut w, c, &json!({ "error": why })),
            };
            let v: Value = serde_json::from_slice(&b).unwrap_or(Value::Null);
            let (code, label) = (
                v["code"].as_str().unwrap_or(""),
                v["label"].as_str().unwrap_or("Browser extension"),
            );
            match backend.pair(code, label) {
                Ok(token) => reply(&mut w, 200, &json!({ "token": token })),
                Err(why) => reply(&mut w, 403, &json!({ "error": why })),
            }
        }
        ("GET", "/status") => {
            if !authorized() {
                return reply(
                    &mut w,
                    401,
                    &json!({ "error": "Pair this extension with Folio first." }),
                );
            }
            reply(&mut w, 200, &backend.status())
        }
        ("POST", "/capture") => {
            // Authenticated before the body is read: an unpaired caller never gets to send 48 MB.
            if !authorized() {
                return reply(
                    &mut w,
                    401,
                    &json!({ "error": "Pair this extension with Folio first." }),
                );
            }
            let b = match body(MAX_BODY) {
                Ok(b) => b,
                Err((c, why)) => return reply(&mut w, c, &json!({ "error": why })),
            };
            match backend.ingest(&b) {
                Ok(v) => reply(&mut w, 200, &v),
                Err(why) => reply(&mut w, 422, &json!({ "error": why })),
            }
        }
        _ => reply(&mut w, 404, &json!({ "error": "Not found." })),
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
        411 => "Length Required",
        413 => "Payload Too Large",
        _ => "Unprocessable Entity",
    };
    let b = if code == 204 {
        String::new()
    } else {
        body.to_string()
    };
    write!(
        w,
        "HTTP/1.1 {code} {text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{b}",
        b.len()
    )?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        ingested: Mutex<Vec<usize>>,
    }
    impl Backend for Fake {
        fn pair(&self, code: &str, _label: &str) -> Result<String, String> {
            if code == "123456" {
                Ok("t".repeat(64))
            } else {
                Err("That code is not valid.".into())
            }
        }
        fn authorized(&self, token: &str) -> bool {
            token == "t".repeat(64)
        }
        fn ingest(&self, body: &[u8]) -> Result<Value, String> {
            self.ingested.lock().expect("lock").push(body.len());
            Ok(json!({ "ok": true }))
        }
        fn status(&self) -> Value {
            json!({ "project": "Paper" })
        }
    }

    fn send(port: u16, raw: &[u8]) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        let _ = s.write_all(raw);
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

    #[test]
    fn only_this_computer_and_only_the_extension_are_accepted() {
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
        assert!(check_request(lo, Some("evil.example:47615"), None, 47615).is_err());
        assert!(check_request(lo, None, None, 47615).is_err());
    }

    #[test]
    fn unpaired_web_and_oversize_requests_are_refused_and_nothing_is_ingested() {
        let fake = Arc::new(Fake {
            ingested: Mutex::new(Vec::new()),
        });
        let server = start(0, fake.clone()).expect("start");
        let port = server.port();

        // No token.
        assert_eq!(post(port, "/capture", "", "{}").0, 401);
        // Wrong token.
        assert_eq!(
            post(port, "/capture", "Authorization: Bearer nope\r\n", "{}").0,
            401
        );
        // A web page's origin.
        let (code, _) = send(
            port,
            format!("POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://evil.example\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}", "t".repeat(64)).as_bytes(),
        );
        assert_eq!(code, 403);
        // Too large: refused from the header, before the body is read.
        let (code, _) = send(
            port,
            format!("POST /capture HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n", "t".repeat(64), MAX_BODY + 1).as_bytes(),
        );
        assert_eq!(code, 413);
        // Wrong pairing code.
        assert_eq!(post(port, "/pair", "", r#"{"code":"000000"}"#).0, 403);
        assert!(
            fake.ingested.lock().expect("lock").is_empty(),
            "nothing got through"
        );

        // The right code pairs; the token then works.
        let (code, body) = post(port, "/pair", "", r#"{"code":"123456","label":"Chrome"}"#);
        assert_eq!(code, 200, "{body}");
        let (code, body) = post(
            port,
            "/capture",
            &format!("Authorization: Bearer {}\r\n", "t".repeat(64)),
            r#"{"x":1}"#,
        );
        assert_eq!(code, 200, "{body}");
        assert_eq!(*fake.ingested.lock().expect("lock"), vec![7]);
        server.stop();
        // Off means off: nothing listens any more.
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }
}

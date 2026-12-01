//! A minimal HTTP/1.1 client for the local server only.
//!
//! It connects to 127.0.0.1 and nowhere else (the address is not a parameter), so no request can
//! leave the machine and no proxy setting applies. A request can be cancelled from another thread
//! by shutting its socket ([`Cancel`]), which unblocks a waiting read at once and tells
//! llama-server the client has gone, so it stops generating. Responses are bounded: header lines,
//! header count and body size are capped.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_LINE: usize = 16 * 1024;
const MAX_HEADERS: usize = 64;

#[derive(Debug, Clone, thiserror::Error, PartialEq, Eq)]
pub enum HttpError {
    #[error("could not reach the local model server: {0}")]
    Connect(String),
    #[error("the local model server's answer was cut off or malformed: {0}")]
    Protocol(String),
    #[error("the request was cancelled")]
    Cancelled,
    #[error("the local model server did not answer in time")]
    TimedOut,
    #[error("the answer was larger than {0} bytes")]
    TooLarge(usize),
}

/// Cancels one request from any thread.
#[derive(Clone, Default)]
pub struct Cancel {
    inner: Arc<Mutex<CancelState>>,
}

#[derive(Default)]
struct CancelState {
    cancelled: bool,
    socket: Option<TcpStream>,
}

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }
    /// Mark cancelled and close the connection, if one is open.
    pub fn cancel(&self) {
        if let Ok(mut s) = self.inner.lock() {
            s.cancelled = true;
            if let Some(sock) = s.socket.take() {
                let _ = sock.shutdown(Shutdown::Both);
            }
        }
    }
    pub fn is_cancelled(&self) -> bool {
        self.inner.lock().map(|s| s.cancelled).unwrap_or(true)
    }
    /// Attach a request's socket. Returns false if already cancelled (the caller must not send).
    fn attach(&self, sock: &TcpStream) -> bool {
        match self.inner.lock() {
            Ok(mut s) if !s.cancelled => {
                s.socket = sock.try_clone().ok();
                true
            }
            _ => false,
        }
    }
    fn detach(&self) {
        if let Ok(mut s) = self.inner.lock() {
            s.socket = None;
        }
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub key: Option<&'a str>,
    pub body: Option<&'a [u8]>,
    /// How long any single wait for the server may take (connect, or the gap between bytes).
    pub timeout: Duration,
}

/// A response whose body is read as it arrives.
pub struct Response {
    pub status: u16,
    body: Body,
    cancel: Option<Cancel>,
}

impl Drop for Response {
    fn drop(&mut self) {
        if let Some(c) = &self.cancel {
            c.detach();
        }
    }
}

enum Framing {
    Length(u64),
    Chunked { left: u64, done: bool },
    UntilClose,
}

struct Body {
    r: BufReader<TcpStream>,
    framing: Framing,
}

fn map_io(e: std::io::Error, cancel: Option<&Cancel>) -> HttpError {
    if cancel.is_some_and(Cancel::is_cancelled) {
        return HttpError::Cancelled;
    }
    match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => HttpError::TimedOut,
        _ => HttpError::Protocol(e.to_string()),
    }
}

fn read_line(r: &mut BufReader<TcpStream>) -> std::io::Result<String> {
    let mut buf = Vec::new();
    loop {
        let avail = r.fill_buf()?;
        if avail.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed",
            ));
        }
        if let Some(i) = avail.iter().position(|&b| b == b'\n') {
            buf.extend_from_slice(&avail[..i]);
            r.consume(i + 1);
            break;
        }
        let n = avail.len();
        buf.extend_from_slice(avail);
        r.consume(n);
        if buf.len() > MAX_LINE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "line too long",
            ));
        }
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    String::from_utf8(buf).map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "not text"))
}

impl Read for Body {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        match &mut self.framing {
            Framing::Length(left) => {
                if *left == 0 {
                    return Ok(0);
                }
                let max = usize::try_from((*left).min(out.len() as u64)).unwrap_or(out.len());
                let n = self.r.read(&mut out[..max])?;
                if n == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "body cut off",
                    ));
                }
                *left -= n as u64;
                Ok(n)
            }
            Framing::UntilClose => self.r.read(out),
            Framing::Chunked { left, done } => {
                if *done {
                    return Ok(0);
                }
                if *left == 0 {
                    let line = read_line(&mut self.r)?;
                    let size = line.split(';').next().unwrap_or("").trim();
                    let size = u64::from_str_radix(size, 16).map_err(|_| {
                        std::io::Error::new(std::io::ErrorKind::InvalidData, "bad chunk size")
                    })?;
                    if size == 0 {
                        // trailers until the blank line
                        while !read_line(&mut self.r)?.is_empty() {}
                        *done = true;
                        return Ok(0);
                    }
                    *left = size;
                }
                let max = usize::try_from((*left).min(out.len() as u64)).unwrap_or(out.len());
                let n = self.r.read(&mut out[..max])?;
                if n == 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "chunk cut off",
                    ));
                }
                *left -= n as u64;
                if *left == 0 && !read_line(&mut self.r)?.is_empty() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "bad chunk end",
                    ));
                }
                Ok(n)
            }
        }
    }
}

impl Response {
    /// Read the whole body (at most `max` bytes) as text.
    pub fn text(mut self, max: usize) -> Result<String, HttpError> {
        let mut out = Vec::new();
        let cancel = self.cancel.clone();
        (&mut self.body)
            .take(max as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|e| map_io(e, cancel.as_ref()))?;
        if out.len() > max {
            return Err(HttpError::TooLarge(max));
        }
        String::from_utf8(out).map_err(|_| HttpError::Protocol("the answer is not text".into()))
    }

    /// Read the body line by line (server-sent events). `f` returns false to stop early.
    pub fn lines(mut self, max_total: usize, mut f: impl FnMut(&str) -> bool) -> Result<(), HttpError> {
        let cancel = self.cancel.clone();
        let mut r = BufReader::new(&mut self.body);
        let mut total = 0usize;
        let mut line = String::new();
        loop {
            // A Stop pressed while the last piece was handled (or from another thread just
            // now) ends the read here, before waiting on a socket that may never answer: on
            // Windows a shut-down socket does not always wake a pending read.
            if cancel.as_ref().is_some_and(Cancel::is_cancelled) {
                return Err(HttpError::Cancelled);
            }
            line.clear();
            let n = (&mut r)
                .take(MAX_LINE as u64 * 64)
                .read_line(&mut line)
                .map_err(|e| map_io(e, cancel.as_ref()))?;
            if n == 0 {
                return Ok(());
            }
            total += n;
            if total > max_total {
                return Err(HttpError::TooLarge(max_total));
            }
            if !f(line.trim_end_matches(['\r', '\n'])) {
                return Ok(());
            }
        }
    }
}

/// Send `req` to 127.0.0.1:`port`.
pub fn send(port: u16, req: &Request<'_>, cancel: Option<&Cancel>) -> Result<Response, HttpError> {
    if cancel.is_some_and(Cancel::is_cancelled) {
        return Err(HttpError::Cancelled);
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let sock =
        TcpStream::connect_timeout(&addr, req.timeout).map_err(|e| HttpError::Connect(e.to_string()))?;
    sock.set_read_timeout(Some(req.timeout))
        .map_err(|e| HttpError::Connect(e.to_string()))?;
    sock.set_write_timeout(Some(req.timeout))
        .map_err(|e| HttpError::Connect(e.to_string()))?;
    let _ = sock.set_nodelay(true);
    if let Some(c) = cancel {
        if !c.attach(&sock) {
            return Err(HttpError::Cancelled);
        }
    }
    let result = exchange(sock, port, req, cancel);
    if result.is_err() {
        if let Some(c) = cancel {
            c.detach();
        }
    }
    result
}

fn exchange(
    mut sock: TcpStream,
    port: u16,
    req: &Request<'_>,
    cancel: Option<&Cancel>,
) -> Result<Response, HttpError> {
    let body = req.body.unwrap_or_default();
    let mut head = format!(
        "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: */*\r\n",
        req.method, req.path
    );
    if let Some(k) = req.key {
        head.push_str(&format!("Authorization: Bearer {k}\r\n"));
    }
    if req.body.is_some() {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    sock.write_all(head.as_bytes()).map_err(|e| map_io(e, cancel))?;
    sock.write_all(body).map_err(|e| map_io(e, cancel))?;
    sock.flush().map_err(|e| map_io(e, cancel))?;

    let mut r = BufReader::with_capacity(64 * 1024, sock);
    let status_line = read_line(&mut r).map_err(|e| map_io(e, cancel))?;
    let mut parts = status_line.splitn(3, ' ');
    let (Some(v), Some(code)) = (parts.next(), parts.next()) else {
        return Err(HttpError::Protocol("no status line".into()));
    };
    if !v.starts_with("HTTP/1.") {
        return Err(HttpError::Protocol("not HTTP/1.x".into()));
    }
    let status: u16 = code
        .parse()
        .map_err(|_| HttpError::Protocol("bad status".into()))?;
    let mut framing = Framing::UntilClose;
    for i in 0.. {
        if i > MAX_HEADERS {
            return Err(HttpError::Protocol("too many headers".into()));
        }
        let line = read_line(&mut r).map_err(|e| map_io(e, cancel))?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpError::Protocol("bad header".into()));
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name == "transfer-encoding" && value.eq_ignore_ascii_case("chunked") {
            framing = Framing::Chunked { left: 0, done: false };
        } else if name == "content-length" && !matches!(framing, Framing::Chunked { .. }) {
            framing = Framing::Length(
                value
                    .parse()
                    .map_err(|_| HttpError::Protocol("bad length".into()))?,
            );
        }
    }
    Ok(Response {
        status,
        body: Body { r, framing },
        cancel: cancel.cloned(),
    })
}

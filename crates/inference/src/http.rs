//! A minimal HTTP/1.1 client for the local server only.
//!
//! It connects to 127.0.0.1 and nowhere else (the address is not a parameter), so no request can
//! leave the machine and no proxy setting applies. A request can be cancelled from another thread
//! ([`Cancel`]): the socket is shut, which tells llama-server the client has gone (so it stops
//! generating) and on most systems wakes a waiting read at once. Because a shut-down socket does
//! not always wake a pending read (Windows), every read also waits at most [`POLL`] at a time and
//! checks for a Stop between waits, so a Stop ends even a hung answer within a few hundred
//! milliseconds on every OS. A wait that times out never loses bytes: a partial line (or chunk
//! header) is kept and completed by the next read. The request's `timeout` is the longest gap
//! between bytes. Responses are bounded: header lines, header count and body size are capped.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_LINE: usize = 16 * 1024;
/// The longest single wait on the socket before checking for a Stop.
pub const POLL: Duration = Duration::from_millis(100);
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
    /// Mark cancelled without closing the connection: what a Stop looks like where shutting a
    /// socket does not wake a pending read (Windows). Tests use it to prove the reads poll.
    #[doc(hidden)]
    pub fn mark_cancelled_only(&self) {
        if let Ok(mut s) = self.inner.lock() {
            s.cancelled = true;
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
    /// The longest gap between bytes before the read gives up.
    gap: Duration,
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
    Chunked(Chunk),
    UntilClose,
}

/// Where a chunked body is. Each line state keeps the bytes of a line read so far, so a read
/// that times out in the middle of a chunk header resumes where it stopped.
enum Chunk {
    Size(Vec<u8>),
    Data(u64),
    DataEnd(Vec<u8>),
    Trailer(Vec<u8>),
    Done,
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

fn is_wait(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
    )
}

/// Waits on the socket in [`POLL`] steps: a Stop ends the wait, as does a gap longer than
/// `gap` with no new bytes.
struct Waiter<'a> {
    cancel: Option<&'a Cancel>,
    gap: Duration,
    last: Instant,
}

impl<'a> Waiter<'a> {
    fn new(cancel: Option<&'a Cancel>, gap: Duration) -> Self {
        Self {
            cancel,
            gap,
            last: Instant::now(),
        }
    }
    fn stopped(&self) -> Result<(), HttpError> {
        if self.cancel.is_some_and(Cancel::is_cancelled) {
            return Err(HttpError::Cancelled);
        }
        Ok(())
    }
    fn progress(&mut self) {
        self.last = Instant::now();
    }
    /// After a read error: `Ok` to wait again (a poll step with time left), `Err` to give up.
    fn retry(&self, e: std::io::Error) -> Result<(), HttpError> {
        self.stopped()?;
        if is_wait(&e) {
            if self.last.elapsed() >= self.gap {
                return Err(HttpError::TimedOut);
            }
            return Ok(());
        }
        Err(map_io(e, self.cancel))
    }
}

/// Read up to the end of a line into `acc` (kept across calls: a wait that times out leaves the
/// partial line there). `Ok` once the line is complete; the newline and a final `\r` are not
/// kept.
fn read_line_into(r: &mut BufReader<TcpStream>, acc: &mut Vec<u8>) -> std::io::Result<()> {
    loop {
        let avail = r.fill_buf()?;
        if avail.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed",
            ));
        }
        if let Some(i) = avail.iter().position(|&b| b == b'\n') {
            acc.extend_from_slice(&avail[..i]);
            r.consume(i + 1);
            if acc.last() == Some(&b'\r') {
                acc.pop();
            }
            return Ok(());
        }
        let n = avail.len();
        acc.extend_from_slice(avail);
        r.consume(n);
        if acc.len() > MAX_LINE {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "line too long",
            ));
        }
    }
}

/// One header line, waiting in poll steps.
fn poll_line(r: &mut BufReader<TcpStream>, w: &mut Waiter<'_>) -> Result<String, HttpError> {
    let mut acc = Vec::new();
    loop {
        w.stopped()?;
        let before = acc.len();
        match read_line_into(r, &mut acc) {
            Ok(()) => {
                w.progress();
                return String::from_utf8(acc).map_err(|_| HttpError::Protocol("not text".into()));
            }
            Err(e) => {
                if acc.len() > before {
                    w.progress();
                }
                w.retry(e)?;
            }
        }
    }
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
            Framing::Chunked(state) => loop {
                match state {
                    Chunk::Done => return Ok(0),
                    Chunk::Size(acc) => {
                        read_line_into(&mut self.r, acc)?;
                        let line = String::from_utf8_lossy(acc);
                        let size = line.split(';').next().unwrap_or("").trim();
                        let size = u64::from_str_radix(size, 16).map_err(|_| {
                            std::io::Error::new(std::io::ErrorKind::InvalidData, "bad chunk size")
                        })?;
                        *state = if size == 0 {
                            Chunk::Trailer(Vec::new())
                        } else {
                            Chunk::Data(size)
                        };
                    }
                    Chunk::Data(left) => {
                        let max = usize::try_from((*left).min(out.len() as u64)).unwrap_or(out.len());
                        let n = self.r.read(&mut out[..max])?;
                        if n == 0 {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::UnexpectedEof,
                                "chunk cut off",
                            ));
                        }
                        *left -= n as u64;
                        if *left == 0 {
                            *state = Chunk::DataEnd(Vec::new());
                        }
                        return Ok(n);
                    }
                    Chunk::DataEnd(acc) => {
                        read_line_into(&mut self.r, acc)?;
                        if !acc.is_empty() {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "bad chunk end",
                            ));
                        }
                        *state = Chunk::Size(Vec::new());
                    }
                    // Trailers until the blank line.
                    Chunk::Trailer(acc) => {
                        read_line_into(&mut self.r, acc)?;
                        if acc.is_empty() {
                            *state = Chunk::Done;
                        } else {
                            acc.clear();
                        }
                    }
                }
            },
        }
    }
}

impl Response {
    /// Read the whole body (at most `max` bytes) as text.
    pub fn text(mut self, max: usize) -> Result<String, HttpError> {
        let cancel = self.cancel.clone();
        let mut w = Waiter::new(cancel.as_ref(), self.gap);
        let mut out = Vec::new();
        let mut buf = [0u8; 16 * 1024];
        loop {
            w.stopped()?;
            match self.body.read(&mut buf) {
                Ok(0) => {
                    // A Stop that closed the socket looks like the end: it is still a Stop.
                    w.stopped()?;
                    break;
                }
                Ok(n) => {
                    w.progress();
                    out.extend_from_slice(&buf[..n]);
                    if out.len() > max {
                        return Err(HttpError::TooLarge(max));
                    }
                }
                Err(e) => w.retry(e)?,
            }
        }
        String::from_utf8(out).map_err(|_| HttpError::Protocol("the answer is not text".into()))
    }

    /// Read the body line by line (server-sent events). `f` returns false to stop early. A Stop
    /// from any thread ends the read within about [`POLL`], keeping every line handed to `f`.
    pub fn lines(mut self, max_total: usize, mut f: impl FnMut(&str) -> bool) -> Result<(), HttpError> {
        let cancel = self.cancel.clone();
        let mut w = Waiter::new(cancel.as_ref(), self.gap);
        let mut r = BufReader::new(&mut self.body);
        let mut total = 0usize;
        // The line so far: kept whole across poll steps (even a character split between two
        // packets), handed on only once complete.
        let mut acc: Vec<u8> = Vec::new();
        loop {
            // A Stop pressed while the last piece was handled, or from another thread, ends the
            // read here; otherwise the next wait lasts at most POLL.
            w.stopped()?;
            let before = acc.len();
            match r.read_until(b'\n', &mut acc) {
                Ok(0) => {
                    // A Stop that closed the socket looks like the end: it is still a Stop.
                    w.stopped()?;
                    // The end. A last line without a newline is still a line.
                    if !acc.is_empty() {
                        let line = String::from_utf8(std::mem::take(&mut acc))
                            .map_err(|_| HttpError::Protocol("not text".into()))?;
                        f(line.trim_end_matches(['\r', '\n']));
                    }
                    return Ok(());
                }
                Ok(n) => {
                    w.progress();
                    total += n;
                    if total > max_total {
                        return Err(HttpError::TooLarge(max_total));
                    }
                    if acc.last() != Some(&b'\n') {
                        // The body ended inside this line; the next read returns 0.
                        continue;
                    }
                    let line = String::from_utf8(std::mem::take(&mut acc))
                        .map_err(|_| HttpError::Protocol("not text".into()))?;
                    if !f(line.trim_end_matches(['\r', '\n'])) {
                        return Ok(());
                    }
                }
                Err(e) => {
                    if acc.len() > before {
                        w.progress();
                        total += acc.len() - before;
                        if total > max_total {
                            return Err(HttpError::TooLarge(max_total));
                        }
                    }
                    if acc.len() > MAX_LINE * 64 {
                        return Err(HttpError::Protocol("line too long".into()));
                    }
                    w.retry(e)?;
                }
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
    // Reads wait at most POLL at a time (then check for a Stop); `req.timeout` is the longest
    // gap between bytes, counted by the reader.
    sock.set_read_timeout(Some(req.timeout.min(POLL).max(Duration::from_millis(1))))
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
    let mut w = Waiter::new(cancel, req.timeout);
    let status_line = poll_line(&mut r, &mut w)?;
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
        let line = poll_line(&mut r, &mut w)?;
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(HttpError::Protocol("bad header".into()));
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        if name == "transfer-encoding" && value.eq_ignore_ascii_case("chunked") {
            framing = Framing::Chunked(Chunk::Size(Vec::new()));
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
        gap: req.timeout,
    })
}

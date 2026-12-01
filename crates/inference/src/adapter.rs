//! The inference adapter (T4.4): one streaming chat completion against the local server.
//!
//! * Tokens arrive as server-sent events and are passed on in **batches** (every 250 ms or 32
//!   pieces), so the UI shows live, counted progress without an event per token.
//! * The prompt is rendered by the server with the model's own chat template (`/apply-template`),
//!   then generated with `/completion`. (This build's chat endpoint folds the template's
//!   generation prompt into the output grammar, which fails for some templates; rendering first
//!   keeps the constraint independent of the template.)
//! * With a schema, generation is constrained to it (`json_schema`, turned into a grammar by the
//!   server) and the answer is still parsed and validated here ([`crate::schema`]): model output
//!   is untrusted.
//! * **Cancel** closes the connection at once (the server stops generating when its client goes);
//!   [`cancel_and_confirm`] then waits for the server's one slot to be idle and, if it is not
//!   within the deadline (5 s), kills the server, which restarts.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::client::get_json;
use crate::http::{send, Cancel, HttpError, Request};
use crate::{schema, Endpoint, LlamaServer};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub content: String,
}

impl Message {
    pub fn system(c: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: c.into(),
        }
    }
    pub fn user(c: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: c.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub messages: Vec<Message>,
    /// Constrain the answer to this schema (supported subset only).
    pub schema: Option<Value>,
    pub max_tokens: u32,
    pub temperature: f32,
    pub seed: Option<u64>,
    /// Longest wait for the next byte from the server (prompt processing can be slow on CPU).
    pub stall_timeout: Duration,
    /// Reuse the server's cache of an identical prompt prefix (off for benchmarks).
    pub cache_prompt: bool,
    /// Keep generating past the model's end-of-answer token (benchmarks: a fixed length).
    pub ignore_eos: bool,
    /// Pictures for a vision model (PNG or JPEG bytes), placed at the start of the last user
    /// message. The server must have been started with a projector (`--mmproj`).
    pub images: Vec<Vec<u8>>,
}

impl ChatRequest {
    pub fn new(messages: Vec<Message>) -> Self {
        Self {
            messages,
            schema: None,
            max_tokens: 512,
            temperature: 0.2,
            seed: None,
            stall_timeout: Duration::from_secs(600),
            cache_prompt: true,
            ignore_eos: false,
            images: Vec::new(),
        }
    }
}

/// The marker the pinned server replaces with a picture. Newer builds pick their own marker and
/// report it in `/props` (`media_marker`); this is the library default.
pub const DEFAULT_MEDIA_MARKER: &str = "<__media__>";

/// The marker this server launch uses for pictures, from `/props`, or the library default.
pub fn media_marker(ep: &Endpoint) -> String {
    get_json(ep, "/props", Duration::from_secs(10))
        .ok()
        .filter(|(status, _)| *status == 200)
        .and_then(|(_, t)| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["media_marker"].as_str().map(str::to_string))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| DEFAULT_MEDIA_MARKER.to_string())
}

/// Messages with one picture marker per image at the start of the last user message. Any marker
/// already in the text (pasted or quoted from a source) is removed first, so only Folio decides
/// where pictures go.
pub fn with_media_markers(messages: &[Message], images: usize, marker: &str) -> Vec<Message> {
    let mut out: Vec<Message> = messages
        .iter()
        .map(|m| Message {
            role: m.role.clone(),
            content: m.content.replace(marker, "").replace(DEFAULT_MEDIA_MARKER, ""),
        })
        .collect();
    if images > 0 {
        if let Some(last) = out.iter_mut().rev().find(|m| m.role == "user") {
            last.content = format!("{}\n{}", marker.repeat(images), last.content);
        }
    }
    out
}

/// Pieces of text received since the last batch, with running counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenBatch {
    pub text: String,
    /// Pieces received so far in this completion (each server event carries one token's text).
    pub pieces_total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Finish {
    /// The model ended its answer.
    Stop,
    /// It reached `max_tokens`.
    Length,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Timings {
    pub prompt_tokens: u64,
    pub prompt_ms: f64,
    pub predicted_tokens: u64,
    pub predicted_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Completion {
    pub text: String,
    /// The parsed answer, when a schema was given (always valid against it).
    pub json: Option<Value>,
    pub finish: Finish,
    pub pieces: u32,
    /// As reported by the server, when it reports them.
    pub timings: Option<Timings>,
    pub elapsed: Duration,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum InferError {
    #[error("the schema is not supported: {0}")]
    Schema(String),
    #[error("the request was cancelled")]
    Cancelled,
    #[error("the local model server refused the request ({status}): {message}")]
    Refused { status: u16, message: String },
    #[error("{0}")]
    Http(HttpError),
    #[error("the model's answer did not match the required form: {reason}")]
    Invalid {
        reason: String,
        /// What the model wrote, kept so callers can record it.
        raw: String,
    },
    #[error("the model stopped at its length limit before finishing the answer")]
    Truncated {
        /// What the model wrote before the limit.
        raw: String,
    },
}

const BATCH_EVERY: Duration = Duration::from_millis(250);
const BATCH_PIECES: usize = 32;
const MAX_STREAM_BYTES: usize = 64 * 1024 * 1024;

/// The `/completion` request body for an already rendered prompt.
pub fn body(req: &ChatRequest, prompt: &str) -> Result<Value, InferError> {
    use base64::Engine;
    // With pictures, the pinned server takes `{prompt_string, multimodal_data: [base64]}`.
    let prompt = if req.images.is_empty() {
        json!(prompt)
    } else {
        let data: Vec<String> = req
            .images
            .iter()
            .map(|i| base64::engine::general_purpose::STANDARD.encode(i))
            .collect();
        json!({ "prompt_string": prompt, "multimodal_data": data })
    };
    let mut b = json!({
        "prompt": prompt,
        "stream": true,
        "n_predict": req.max_tokens,
        "temperature": req.temperature,
        "cache_prompt": req.cache_prompt,
        "ignore_eos": req.ignore_eos,
    });
    if let Some(seed) = req.seed {
        b["seed"] = json!(seed);
    }
    if let Some(s) = &req.schema {
        schema::check_schema(s).map_err(InferError::Schema)?;
        b["json_schema"] = s.clone();
    }
    Ok(b)
}

fn refused(resp: crate::http::Response) -> InferError {
    let status = resp.status;
    let text = resp.text(64 * 1024).unwrap_or_default();
    let message = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or(text);
    InferError::Refused { status, message }
}

fn http_err(e: HttpError) -> InferError {
    match e {
        HttpError::Cancelled => InferError::Cancelled,
        e => InferError::Http(e),
    }
}

/// Render `messages` with the model's chat template.
pub fn render(ep: &Endpoint, messages: &[Message], cancel: &Cancel) -> Result<String, InferError> {
    let payload = serde_json::to_vec(&json!({ "messages": messages }))
        .map_err(|e| InferError::Schema(e.to_string()))?;
    let http = Request {
        method: "POST",
        path: "/apply-template",
        key: Some(&ep.key),
        body: Some(&payload),
        timeout: Duration::from_secs(60),
    };
    let resp = send(ep.port, &http, Some(cancel)).map_err(http_err)?;
    if resp.status != 200 {
        return Err(refused(resp));
    }
    let text = resp.text(16 * 1024 * 1024).map_err(http_err)?;
    let v: Value =
        serde_json::from_str(&text).map_err(|e| InferError::Http(HttpError::Protocol(e.to_string())))?;
    v["prompt"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| InferError::Http(HttpError::Protocol("no prompt in the template answer".into())))
}

/// Run one chat completion, streaming. `on_batch` gets text as it arrives.
pub fn chat(
    ep: &Endpoint,
    req: &ChatRequest,
    cancel: &Cancel,
    mut on_batch: impl FnMut(&TokenBatch),
) -> Result<Completion, InferError> {
    let started = Instant::now();
    if let Some(s) = &req.schema {
        schema::check_schema(s).map_err(InferError::Schema)?;
    }
    let prompt = if req.images.is_empty() {
        render(ep, &req.messages, cancel)?
    } else {
        let marker = media_marker(ep);
        render(
            ep,
            &with_media_markers(&req.messages, req.images.len(), &marker),
            cancel,
        )?
    };
    let payload = serde_json::to_vec(&body(req, &prompt)?).map_err(|e| InferError::Schema(e.to_string()))?;
    let http = Request {
        method: "POST",
        path: "/completion",
        key: Some(&ep.key),
        body: Some(&payload),
        timeout: req.stall_timeout,
    };
    let resp = send(ep.port, &http, Some(cancel)).map_err(http_err)?;
    if resp.status != 200 {
        return Err(refused(resp));
    }

    let mut text = String::new();
    let mut pending = String::new();
    let mut pending_n = 0usize;
    let mut pieces = 0u32;
    let mut last_batch = Instant::now();
    let mut finish: Option<Finish> = None;
    let mut timings: Option<Timings> = None;
    let mut server_error: Option<String> = None;
    let streamed = resp.lines(MAX_STREAM_BYTES, |line| {
        let Some(data) = line.strip_prefix("data:") else {
            return true; // comments, blank separators
        };
        let data = data.trim();
        if data == "[DONE]" {
            return false;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            return true;
        };
        if let Some(msg) = v["error"]["message"].as_str() {
            server_error = Some(msg.to_string());
            return false;
        }
        if let Some(piece) = v["content"].as_str() {
            if !piece.is_empty() {
                pieces += 1;
                pending.push_str(piece);
                pending_n += 1;
            }
        }
        if v["stop"].as_bool() == Some(true) {
            finish = Some(if v["stop_type"].as_str() == Some("limit") {
                Finish::Length
            } else {
                Finish::Stop
            });
        }
        if let Some(t) = v.get("timings") {
            timings = Some(Timings {
                prompt_tokens: t["prompt_n"].as_u64().unwrap_or(0),
                prompt_ms: t["prompt_ms"].as_f64().unwrap_or(0.0),
                predicted_tokens: t["predicted_n"].as_u64().unwrap_or(0),
                predicted_ms: t["predicted_ms"].as_f64().unwrap_or(0.0),
            });
        }
        if pending_n >= BATCH_PIECES || (pending_n > 0 && last_batch.elapsed() >= BATCH_EVERY) {
            text.push_str(&pending);
            on_batch(&TokenBatch {
                text: std::mem::take(&mut pending),
                pieces_total: pieces,
            });
            pending_n = 0;
            last_batch = Instant::now();
        }
        true
    });
    // On a cancel, what arrived but was not yet passed on still goes to the caller, so a stopped
    // answer keeps every piece the server sent.
    let cancelled = matches!(streamed, Err(HttpError::Cancelled)) || cancel.is_cancelled();
    if cancelled && !pending.is_empty() {
        on_batch(&TokenBatch {
            text: std::mem::take(&mut pending),
            pieces_total: pieces,
        });
    }
    match streamed {
        Err(HttpError::Cancelled) => return Err(InferError::Cancelled),
        Err(e) => return Err(InferError::Http(e)),
        Ok(()) => {}
    }
    if cancelled {
        return Err(InferError::Cancelled);
    }
    if let Some(m) = server_error {
        return Err(InferError::Refused {
            status: 200,
            message: m,
        });
    }
    if !pending.is_empty() {
        text.push_str(&pending);
        on_batch(&TokenBatch {
            text: pending,
            pieces_total: pieces,
        });
    }
    let finish = finish
        .ok_or_else(|| InferError::Http(HttpError::Protocol("the answer ended without finishing".into())))?;
    let json = match &req.schema {
        None => None,
        Some(s) => {
            if finish == Finish::Length {
                return Err(InferError::Truncated { raw: text });
            }
            let v: Value = match serde_json::from_str(&text) {
                Ok(v) => v,
                Err(e) => {
                    return Err(InferError::Invalid {
                        reason: format!("not JSON: {e}"),
                        raw: text,
                    })
                }
            };
            if let Err(reason) = schema::validate(s, &v) {
                return Err(InferError::Invalid { reason, raw: text });
            }
            Some(v)
        }
    };
    Ok(Completion {
        text,
        json,
        finish,
        pieces,
        timings,
        elapsed: started.elapsed(),
    })
}

/// How a cancellation ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelOutcome {
    /// The server stopped work on its own within the deadline.
    Stopped,
    /// It did not; the server process was killed (it restarts).
    Killed,
    /// Nothing to confirm (no server running).
    NoServer,
}

/// Is the server's slot busy? `None` if it cannot be asked.
pub fn busy(ep: &Endpoint) -> Option<bool> {
    let (status, text) = get_json(ep, "/slots", Duration::from_secs(2)).ok()?;
    if status != 200 {
        return None;
    }
    let v: Value = serde_json::from_str(&text).ok()?;
    Some(
        v.as_array()?
            .iter()
            .any(|s| s["is_processing"].as_bool() == Some(true)),
    )
}

/// Cancel and confirm: close the connection, then wait up to `deadline` for the slot to be idle;
/// otherwise kill the server. Returns how it ended and how long it took.
pub fn cancel_and_confirm(
    server: &LlamaServer,
    cancel: &Cancel,
    deadline: Duration,
) -> (CancelOutcome, Duration) {
    let t = Instant::now();
    cancel.cancel();
    let Some(ep) = server.endpoint() else {
        return (CancelOutcome::NoServer, t.elapsed());
    };
    while t.elapsed() < deadline {
        if busy(&ep) == Some(false) {
            return (CancelOutcome::Stopped, t.elapsed());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    server.kill_current();
    (CancelOutcome::Killed, t.elapsed())
}

//! One way to ask a local model, whichever runtime hosts it: Folio's own pinned llama-server,
//! Ollama, or LM Studio (any OpenAI-compatible server). Every backend talks only to 127.0.0.1
//! through [`crate::http`] (the address is not a parameter there), so nothing can leave the
//! machine. Usage figures are passed on only when the runtime reports them; otherwise they stay
//! `None` ("not reported").

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::adapter::{chat, ChatRequest, InferError};
use crate::http::{send, Cancel, HttpError, Request};
use crate::{schema, Endpoint};

/// Which runtime a backend talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    BuiltIn,
    Ollama,
    LmStudio,
}

/// The default local port of each external runtime.
pub fn default_port(kind: Kind) -> Option<u16> {
    match kind {
        Kind::BuiltIn => None,
        Kind::Ollama => Some(11434),
        Kind::LmStudio => Some(1234),
    }
}

/// Accept only an address on this computer and return its port. `127.0.0.1` and `localhost`
/// (with a port, optionally with `http://`) are accepted; anything else is refused.
pub fn loopback_port(address: &str) -> Result<u16, String> {
    let a = address.trim();
    let a = a.strip_prefix("http://").unwrap_or(a);
    if a.starts_with("https://") || a.contains("://") {
        return Err("Only a plain local address on this computer is allowed (http://127.0.0.1:port).".into());
    }
    let a = a.trim_end_matches('/');
    let (host, port) = a
        .rsplit_once(':')
        .ok_or("Give the address with its port, such as 127.0.0.1:11434.")?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(format!(
            "Folio talks only to runtimes on this computer; {host} is not this computer. Nothing was sent."
        ));
    }
    port.parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or_else(|| "That port is not a number between 1 and 65535.".into())
}

/// What one answer cost, as reported. `None` = not reported.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reported {
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    /// The model's version or digest, when the runtime says.
    pub model_version: Option<String>,
}

/// One answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    /// Parsed and validated against the request's schema, when one was given.
    pub json: Option<Value>,
    pub reported: Reported,
    pub elapsed: Duration,
}

/// A local model, ready to answer.
pub trait ChatBackend: Send + Sync {
    fn kind(&self) -> Kind;
    /// The model's name as its runtime knows it.
    fn model(&self) -> String;
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError>;
    /// As [`Self::complete`], passing the answer's text on as it arrives. On a cancel the error
    /// is [`InferError::Cancelled`] and every piece received before it has been passed on.
    /// Runtimes that cannot stream pass the whole answer once.
    fn stream(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        let a = self.complete(req, cancel)?;
        on_text(&a.text);
        Ok(a)
    }
}

fn http_err(e: HttpError) -> InferError {
    match e {
        HttpError::Cancelled => InferError::Cancelled,
        e => InferError::Http(e),
    }
}

/// Parse and validate `text` against the request's schema (when there is one).
fn checked(req: &ChatRequest, text: String, truncated: bool) -> Result<Option<Value>, InferError> {
    let Some(s) = &req.schema else { return Ok(None) };
    if truncated {
        return Err(InferError::Truncated { raw: text });
    }
    let v: Value = serde_json::from_str(text.trim()).map_err(|e| InferError::Invalid {
        reason: format!("not JSON: {e}"),
        raw: text.clone(),
    })?;
    schema::validate(s, &v).map_err(|reason| InferError::Invalid { reason, raw: text })?;
    Ok(Some(v))
}

fn post(
    port: u16,
    path: &str,
    body: &Value,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<Value, InferError> {
    let bytes = serde_json::to_vec(body).map_err(|e| InferError::Schema(e.to_string()))?;
    let req = Request {
        method: "POST",
        path,
        key: None,
        body: Some(&bytes),
        timeout,
    };
    let resp = send(port, &req, Some(cancel)).map_err(http_err)?;
    let status = resp.status;
    let text = resp.text(64 * 1024 * 1024).map_err(http_err)?;
    let v: Value =
        serde_json::from_str(&text).map_err(|e| InferError::Http(HttpError::Protocol(e.to_string())))?;
    if status != 200 {
        let message = v["error"]["message"]
            .as_str()
            .or_else(|| v["error"].as_str())
            .unwrap_or("no reason given")
            .to_string();
        return Err(InferError::Refused { status, message });
    }
    Ok(v)
}

const MAX_STREAM: usize = 64 * 1024 * 1024;

/// POST and hand back the response to be read as it arrives; a refusal is read whole.
fn post_stream(
    port: u16,
    path: &str,
    body: &Value,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<crate::http::Response, InferError> {
    let bytes = serde_json::to_vec(body).map_err(|e| InferError::Schema(e.to_string()))?;
    let req = Request {
        method: "POST",
        path,
        key: None,
        body: Some(&bytes),
        timeout,
    };
    let resp = send(port, &req, Some(cancel)).map_err(http_err)?;
    if resp.status != 200 {
        let status = resp.status;
        let text = resp.text(64 * 1024).map_err(http_err)?;
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v["error"]["message"]
                    .as_str()
                    .or_else(|| v["error"].as_str())
                    .map(str::to_string)
            })
            .unwrap_or_else(|| "no reason given".into());
        return Err(InferError::Refused { status, message });
    }
    Ok(resp)
}

/// How a streamed read ended: cancelled, cut off, refused mid-way, or fine.
fn finish_stream(
    read: Result<(), HttpError>,
    cancel: &Cancel,
    failed: Option<String>,
) -> Result<(), InferError> {
    if cancel.is_cancelled() {
        return Err(InferError::Cancelled);
    }
    read.map_err(http_err)?;
    if let Some(message) = failed {
        return Err(InferError::Refused { status: 200, message });
    }
    Ok(())
}

fn get(port: u16, path: &str) -> Result<Value, String> {
    let req = Request {
        method: "GET",
        path,
        key: None,
        body: None,
        timeout: Duration::from_secs(3),
    };
    let r = send(port, &req, None).map_err(|e| e.to_string())?;
    if r.status != 200 {
        return Err(format!("the runtime answered {}", r.status));
    }
    let t = r.text(8 * 1024 * 1024).map_err(|e| e.to_string())?;
    serde_json::from_str(&t).map_err(|e| e.to_string())
}

/// The models an external runtime offers, to test a connection. Never reaches beyond 127.0.0.1.
pub fn list_models(kind: Kind, port: u16) -> Result<Vec<String>, String> {
    let names = match kind {
        Kind::BuiltIn => return Err("The built-in runtime's models are listed in Models.".into()),
        Kind::Ollama => get(port, "/api/tags")?["models"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["name"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
        Kind::LmStudio => get(port, "/v1/models")?["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|m| m["id"].as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default(),
    };
    Ok(names)
}

// ---------------------------------------------------------------------------------------------

/// Folio's own llama-server, with the model it has loaded.
pub struct BuiltIn {
    pub endpoint: Endpoint,
    pub model: String,
}

impl ChatBackend for BuiltIn {
    fn kind(&self) -> Kind {
        Kind::BuiltIn
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError> {
        self.stream(req, cancel, &mut |_| {})
    }
    fn stream(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        let c = chat(&self.endpoint, req, cancel, |b| on_text(&b.text))?;
        Ok(Answer {
            text: c.text,
            json: c.json,
            reported: Reported {
                prompt_tokens: c.timings.as_ref().map(|t| t.prompt_tokens),
                completion_tokens: c.timings.as_ref().map(|t| t.predicted_tokens),
                model_version: None,
            },
            elapsed: c.elapsed,
        })
    }
}

/// Ollama on 127.0.0.1 (`/api/chat`, not streamed).
pub struct Ollama {
    pub port: u16,
    pub model: String,
}

impl ChatBackend for Ollama {
    fn kind(&self) -> Kind {
        Kind::Ollama
    }
    fn stream(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        self.stream_chat(req, cancel, on_text)
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError> {
        let started = Instant::now();
        let body = self.body(req, false)?;
        let v = post(self.port, "/api/chat", &body, req.stall_timeout, cancel)?;
        let text = v["message"]["content"].as_str().unwrap_or_default().to_string();
        let truncated = v["done_reason"].as_str() == Some("length");
        let json = checked(req, text.clone(), truncated)?;
        Ok(Answer {
            text,
            json,
            reported: Reported {
                prompt_tokens: v["prompt_eval_count"].as_u64(),
                completion_tokens: v["eval_count"].as_u64(),
                model_version: v["model"].as_str().map(str::to_string),
            },
            elapsed: started.elapsed(),
        })
    }
}

impl Ollama {
    fn body(&self, req: &ChatRequest, stream: bool) -> Result<Value, InferError> {
        let mut options = json!({ "temperature": req.temperature, "num_predict": req.max_tokens });
        if let Some(s) = req.seed {
            options["seed"] = json!(s);
        }
        let mut body =
            json!({ "model": self.model, "messages": req.messages, "stream": stream, "options": options });
        if let Some(s) = &req.schema {
            schema::check_schema(s).map_err(InferError::Schema)?;
            body["format"] = s.clone();
        }
        Ok(body)
    }

    /// `/api/chat` streamed: one JSON object per line, the last with `done` and the counts.
    fn stream_chat(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        let started = Instant::now();
        let body = self.body(req, true)?;
        let resp = post_stream(self.port, "/api/chat", &body, req.stall_timeout, cancel)?;
        let mut text = String::new();
        let mut last = Value::Null;
        let mut failed: Option<String> = None;
        let read = resp.lines(MAX_STREAM, |line| {
            let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
                return true;
            };
            if let Some(e) = v["error"].as_str() {
                failed = Some(e.to_string());
                return false;
            }
            if let Some(piece) = v["message"]["content"].as_str() {
                if !piece.is_empty() {
                    text.push_str(piece);
                    on_text(piece);
                }
            }
            let done = v["done"].as_bool() == Some(true);
            if done {
                last = v;
            }
            !done
        });
        finish_stream(read, cancel, failed)?;
        if last.is_null() {
            return Err(InferError::Http(HttpError::Protocol(
                "the answer ended without finishing".into(),
            )));
        }
        let truncated = last["done_reason"].as_str() == Some("length");
        let json = checked(req, text.clone(), truncated)?;
        Ok(Answer {
            text,
            json,
            reported: Reported {
                prompt_tokens: last["prompt_eval_count"].as_u64(),
                completion_tokens: last["eval_count"].as_u64(),
                model_version: last["model"].as_str().map(str::to_string),
            },
            elapsed: started.elapsed(),
        })
    }
}

/// LM Studio or any OpenAI-compatible server on 127.0.0.1 (`/v1/chat/completions`).
pub struct OpenAiCompatible {
    pub port: u16,
    pub model: String,
}

impl ChatBackend for OpenAiCompatible {
    fn kind(&self) -> Kind {
        Kind::LmStudio
    }
    fn stream(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        self.stream_chat(req, cancel, on_text)
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError> {
        let started = Instant::now();
        let body = self.body(req, false)?;
        let v = post(
            self.port,
            "/v1/chat/completions",
            &body,
            req.stall_timeout,
            cancel,
        )?;
        let choice = &v["choices"][0];
        let text = choice["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let truncated = choice["finish_reason"].as_str() == Some("length");
        let json = checked(req, text.clone(), truncated)?;
        Ok(Answer {
            text,
            json,
            reported: Reported {
                prompt_tokens: v["usage"]["prompt_tokens"].as_u64(),
                completion_tokens: v["usage"]["completion_tokens"].as_u64(),
                model_version: v["system_fingerprint"].as_str().map(str::to_string),
            },
            elapsed: started.elapsed(),
        })
    }
}

impl OpenAiCompatible {
    fn body(&self, req: &ChatRequest, stream: bool) -> Result<Value, InferError> {
        let mut body = json!({
            "model": self.model,
            "messages": req.messages,
            "temperature": req.temperature,
            "max_tokens": req.max_tokens,
            "stream": stream,
        });
        if stream {
            // Ask for the usage figures in the last event; servers that ignore it report none.
            body["stream_options"] = json!({ "include_usage": true });
        }
        if let Some(seed) = req.seed {
            body["seed"] = json!(seed);
        }
        if let Some(s) = &req.schema {
            schema::check_schema(s).map_err(InferError::Schema)?;
            body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "answer", "strict": true, "schema": s } });
        }
        Ok(body)
    }

    /// `/v1/chat/completions` streamed as server-sent events (`data: {…}` … `data: [DONE]`).
    fn stream_chat(
        &self,
        req: &ChatRequest,
        cancel: &Cancel,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<Answer, InferError> {
        let started = Instant::now();
        let body = self.body(req, true)?;
        let resp = post_stream(
            self.port,
            "/v1/chat/completions",
            &body,
            req.stall_timeout,
            cancel,
        )?;
        let mut text = String::new();
        let mut finish: Option<String> = None;
        let mut usage = Value::Null;
        let mut fingerprint: Option<String> = None;
        let mut failed: Option<String> = None;
        let mut ended = false;
        let read = resp.lines(MAX_STREAM, |line| {
            let Some(data) = line.strip_prefix("data:") else {
                return true;
            };
            let data = data.trim();
            if data == "[DONE]" {
                ended = true;
                return false;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else {
                return true;
            };
            if let Some(m) = v["error"]["message"].as_str().or_else(|| v["error"].as_str()) {
                failed = Some(m.to_string());
                return false;
            }
            let choice = &v["choices"][0];
            if let Some(piece) = choice["delta"]["content"].as_str() {
                if !piece.is_empty() {
                    text.push_str(piece);
                    on_text(piece);
                }
            }
            if let Some(f) = choice["finish_reason"].as_str() {
                finish = Some(f.to_string());
            }
            if v["usage"].is_object() {
                usage = v["usage"].clone();
            }
            if let Some(f) = v["system_fingerprint"].as_str() {
                fingerprint = Some(f.to_string());
            }
            true
        });
        finish_stream(read, cancel, failed)?;
        if finish.is_none() && !ended {
            return Err(InferError::Http(HttpError::Protocol(
                "the answer ended without finishing".into(),
            )));
        }
        let truncated = finish.as_deref() == Some("length");
        let json = checked(req, text.clone(), truncated)?;
        Ok(Answer {
            text,
            json,
            reported: Reported {
                prompt_tokens: usage["prompt_tokens"].as_u64(),
                completion_tokens: usage["completion_tokens"].as_u64(),
                model_version: fingerprint,
            },
            elapsed: started.elapsed(),
        })
    }
}

/// A backend for tests and offline demos: answers with fixed text, reports nothing.
pub struct Scripted {
    pub model: String,
    pub reply: std::sync::Mutex<Vec<String>>,
}

impl ChatBackend for Scripted {
    fn kind(&self) -> Kind {
        Kind::BuiltIn
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, _cancel: &Cancel) -> Result<Answer, InferError> {
        let text = self
            .reply
            .lock()
            .map_err(|_| InferError::Schema("scripted backend poisoned".into()))?
            .pop()
            .unwrap_or_default();
        let json = checked(req, text.clone(), false)?;
        Ok(Answer {
            text,
            json,
            reported: Reported::default(),
            elapsed: Duration::ZERO,
        })
    }
}

// ---------------------------------------------------------------------------------------------
// What a runtime says about a model (for the Models panel's test)

/// A context size as a runtime reported it, and what kind of figure it is, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedContext {
    pub tokens: u64,
    pub what: String,
}

fn path_part(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The context size a runtime reports for `model`, when it reports one. Never estimated.
pub fn context_length(kind: Kind, port: u16, model: &str) -> Option<ReportedContext> {
    match kind {
        Kind::BuiltIn => None,
        Kind::Ollama => {
            let v = post(
                port,
                "/api/show",
                &json!({ "model": model }),
                Duration::from_secs(5),
                &Cancel::new(),
            )
            .ok()?;
            // A num_ctx set for the model is what Ollama runs it with.
            if let Some(n) = v["parameters"].as_str().and_then(|p| {
                p.lines().find_map(|l| {
                    let mut w = l.split_whitespace();
                    (w.next() == Some("num_ctx"))
                        .then(|| w.next().and_then(|n| n.parse::<u64>().ok()))
                        .flatten()
                })
            }) {
                return Some(ReportedContext {
                    tokens: n,
                    what: "num_ctx set for this model in Ollama".into(),
                });
            }
            v["model_info"].as_object()?.iter().find_map(|(k, n)| {
                (k.ends_with(".context_length")).then_some(())?;
                Some(ReportedContext {
                    tokens: n.as_u64()?,
                    what: "the model's trained context as Ollama reports it (Ollama may run it with less)"
                        .into(),
                })
            })
        }
        Kind::LmStudio => {
            let v = get(port, &format!("/api/v0/models/{}", path_part(model))).ok()?;
            if let Some(n) = v["loaded_context_length"].as_u64() {
                return Some(ReportedContext {
                    tokens: n,
                    what: "the context LM Studio loaded the model with".into(),
                });
            }
            v["max_context_length"].as_u64().map(|n| ReportedContext {
                tokens: n,
                what: "the model's maximum as LM Studio reports it".into(),
            })
        }
    }
}

/// Ollama's digest for `model` (its version), from `/api/tags`, when listed.
pub fn ollama_digest(port: u16, model: &str) -> Option<String> {
    get(port, "/api/tags").ok()?["models"]
        .as_array()?
        .iter()
        .find(|m| m["name"].as_str() == Some(model) || m["model"].as_str() == Some(model))
        .and_then(|m| m["digest"].as_str().map(str::to_string))
}

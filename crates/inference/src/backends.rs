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
        let c = chat(&self.endpoint, req, cancel, |_| {})?;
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
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError> {
        let started = Instant::now();
        let mut options = json!({ "temperature": req.temperature, "num_predict": req.max_tokens });
        if let Some(s) = req.seed {
            options["seed"] = json!(s);
        }
        let mut body =
            json!({ "model": self.model, "messages": req.messages, "stream": false, "options": options });
        if let Some(s) = &req.schema {
            schema::check_schema(s).map_err(InferError::Schema)?;
            body["format"] = s.clone();
        }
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

/// LM Studio or any OpenAI-compatible server on 127.0.0.1 (`/v1/chat/completions`).
pub struct OpenAiCompatible {
    pub port: u16,
    pub model: String,
}

impl ChatBackend for OpenAiCompatible {
    fn kind(&self) -> Kind {
        Kind::LmStudio
    }
    fn model(&self) -> String {
        self.model.clone()
    }
    fn complete(&self, req: &ChatRequest, cancel: &Cancel) -> Result<Answer, InferError> {
        let started = Instant::now();
        let mut body = json!({
            "model": self.model,
            "messages": req.messages,
            "temperature": req.temperature,
            "max_tokens": req.max_tokens,
            "stream": false,
        });
        if let Some(seed) = req.seed {
            body["seed"] = json!(seed);
        }
        if let Some(s) = &req.schema {
            schema::check_schema(s).map_err(InferError::Schema)?;
            body["response_format"] = json!({ "type": "json_schema", "json_schema": { "name": "answer", "strict": true, "schema": s } });
        }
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

//! Embeddings (G2): turn passages into vectors with a local embedding model, served by the same
//! pinned llama-server started in embedding mode (`--embedding`; see [`crate::ServerConfig`]).
//!
//! What comes back is model output, so it is checked before use: one vector per input, all the
//! same length, every number finite. Vectors are normalised here (unit length), so a dot product
//! is the cosine similarity whatever the server's own normalisation setting.

use std::time::Duration;

use serde_json::{json, Value};

use crate::http::{send, Cancel, Request};
use crate::Endpoint;

/// Most passages sent in one request (the server embeds them as one batch).
pub const MAX_BATCH: usize = 32;
/// Longest passage sent, in characters; longer ones are cut (the model's context bounds it anyway).
pub const MAX_CHARS: usize = 4000;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum EmbedError {
    #[error("the request was cancelled")]
    Cancelled,
    #[error("the local embedding server refused the request ({status}): {message}")]
    Refused { status: u16, message: String },
    #[error("the local embedding server could not be reached: {0}")]
    Http(String),
    #[error("the embedding server's answer was not usable: {0}")]
    Invalid(String),
}

/// Embed `texts` (at most [`MAX_BATCH`]), in order. Each vector has unit length.
pub fn embed(ep: &Endpoint, texts: &[String], cancel: Option<&Cancel>) -> Result<Vec<Vec<f32>>, EmbedError> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    if texts.len() > MAX_BATCH {
        return Err(EmbedError::Invalid(format!(
            "at most {MAX_BATCH} passages per request"
        )));
    }
    let input: Vec<String> = texts.iter().map(|t| cut(t)).collect();
    let body =
        serde_json::to_vec(&json!({ "input": input })).map_err(|e| EmbedError::Invalid(e.to_string()))?;
    let req = Request {
        method: "POST",
        path: "/v1/embeddings",
        key: Some(ep.key.as_str()),
        body: Some(&body),
        timeout: Duration::from_secs(300),
    };
    let r = send(ep.port, &req, cancel).map_err(|e| {
        if cancel.is_some_and(Cancel::is_cancelled) {
            EmbedError::Cancelled
        } else {
            EmbedError::Http(e.to_string())
        }
    })?;
    let status = r.status;
    let text = r
        .text(64 * 1024 * 1024)
        .map_err(|e| EmbedError::Http(e.to_string()))?;
    if status != 200 {
        return Err(EmbedError::Refused {
            status,
            message: text.chars().take(300).collect(),
        });
    }
    parse(&text, texts.len())
}

fn cut(t: &str) -> String {
    match t.char_indices().nth(MAX_CHARS) {
        Some((i, _)) => t[..i].to_string(),
        None => t.to_string(),
    }
}

/// Check and normalise an OpenAI-style embeddings answer for `n` inputs.
pub fn parse(text: &str, n: usize) -> Result<Vec<Vec<f32>>, EmbedError> {
    let bad = |m: &str| EmbedError::Invalid(m.to_string());
    let v: Value = serde_json::from_str(text).map_err(|_| bad("not JSON"))?;
    let data = v["data"].as_array().ok_or_else(|| bad("no data"))?;
    if data.len() != n {
        return Err(bad("a different number of vectors than passages"));
    }
    let mut out: Vec<Option<Vec<f32>>> = vec![None; n];
    for (pos, d) in data.iter().enumerate() {
        let i = d["index"].as_u64().map_or(pos, |i| i as usize);
        let slot = out.get_mut(i).ok_or_else(|| bad("an index out of range"))?;
        if slot.is_some() {
            return Err(bad("the same index twice"));
        }
        let nums = d["embedding"]
            .as_array()
            .ok_or_else(|| bad("a vector is missing"))?;
        let mut vec = Vec::with_capacity(nums.len());
        for x in nums {
            let f = x.as_f64().ok_or_else(|| bad("a value is not a number"))?;
            if !f.is_finite() {
                return Err(bad("a value is not finite"));
            }
            vec.push(f as f32);
        }
        *slot = Some(normalise(vec).ok_or_else(|| bad("a vector is empty or zero"))?);
    }
    let out: Vec<Vec<f32>> = out
        .into_iter()
        .map(|v| v.ok_or_else(|| bad("a vector is missing")))
        .collect::<Result<_, _>>()?;
    let dim = out[0].len();
    if out.iter().any(|v| v.len() != dim) {
        return Err(bad("vectors of different lengths"));
    }
    Ok(out)
}

/// Unit length, or None for an empty or all-zero vector.
pub fn normalise(mut v: Vec<f32>) -> Option<Vec<f32>> {
    let norm = v
        .iter()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum::<f64>()
        .sqrt();
    if v.is_empty() || norm == 0.0 || !norm.is_finite() {
        return None;
    }
    for x in &mut v {
        *x = (f64::from(*x) / norm) as f32;
    }
    Some(v)
}

// ---------------------------------------------------------------------------------------------
// External runtimes on this computer (127.0.0.1 only, like every request here)

fn post_texts(port: u16, path: &str, body: &Value, cancel: Option<&Cancel>) -> Result<String, EmbedError> {
    let bytes = serde_json::to_vec(body).map_err(|e| EmbedError::Invalid(e.to_string()))?;
    let req = Request {
        method: "POST",
        path,
        key: None,
        body: Some(&bytes),
        timeout: Duration::from_secs(300),
    };
    let r = send(port, &req, cancel).map_err(|e| {
        if cancel.is_some_and(Cancel::is_cancelled) {
            EmbedError::Cancelled
        } else {
            EmbedError::Http(e.to_string())
        }
    })?;
    let status = r.status;
    let text = r
        .text(64 * 1024 * 1024)
        .map_err(|e| EmbedError::Http(e.to_string()))?;
    if status != 200 {
        return Err(EmbedError::Refused {
            status,
            message: text.chars().take(300).collect(),
        });
    }
    Ok(text)
}

fn check_batch(texts: &[String]) -> Result<Vec<String>, EmbedError> {
    if texts.len() > MAX_BATCH {
        return Err(EmbedError::Invalid(format!(
            "at most {MAX_BATCH} passages per request"
        )));
    }
    Ok(texts.iter().map(|t| cut(t)).collect())
}

/// Embed with Ollama (`/api/embed`, answer `{embeddings: [[…]]}`), checked and normalised.
pub fn embed_ollama(
    port: u16,
    model: &str,
    texts: &[String],
    cancel: Option<&Cancel>,
) -> Result<Vec<Vec<f32>>, EmbedError> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let input = check_batch(texts)?;
    let text = post_texts(
        port,
        "/api/embed",
        &json!({ "model": model, "input": input }),
        cancel,
    )?;
    parse_ollama(&text, texts.len())
}

/// Check and normalise an Ollama `/api/embed` answer for `n` inputs.
pub fn parse_ollama(text: &str, n: usize) -> Result<Vec<Vec<f32>>, EmbedError> {
    let v: Value = serde_json::from_str(text).map_err(|_| EmbedError::Invalid("not JSON".into()))?;
    let list = v["embeddings"]
        .as_array()
        .ok_or_else(|| EmbedError::Invalid("no embeddings".into()))?;
    let data: Vec<Value> = list
        .iter()
        .enumerate()
        .map(|(i, e)| json!({ "index": i, "embedding": e }))
        .collect();
    parse(&json!({ "data": data }).to_string(), n)
}

/// Embed with LM Studio or another OpenAI-compatible server (`/v1/embeddings`).
pub fn embed_openai(
    port: u16,
    model: &str,
    texts: &[String],
    cancel: Option<&Cancel>,
) -> Result<Vec<Vec<f32>>, EmbedError> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let input = check_batch(texts)?;
    let text = post_texts(
        port,
        "/v1/embeddings",
        &json!({ "model": model, "input": input }),
        cancel,
    )?;
    parse(&text, texts.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_checked_ordered_by_index_and_normalised() {
        let ok = r#"{"data":[{"index":1,"embedding":[0,3,4]},{"index":0,"embedding":[2,0,0]}]}"#;
        let v = parse(ok, 2).expect("ok");
        assert_eq!(v[0], vec![1.0, 0.0, 0.0]);
        assert_eq!(v[1], vec![0.0, 0.6, 0.8]);
        for (bad, why) in [
            (r#"{"data":[{"embedding":[1,0]}]}"#, "count"),
            (r#"{"data":[{"embedding":[1,0]},{"embedding":[1]}]}"#, "lengths"),
            (r#"{"data":[{"embedding":[0,0]},{"embedding":[1,0]}]}"#, "zero"),
            (
                r#"{"data":[{"index":0,"embedding":[1]},{"index":0,"embedding":[1]}]}"#,
                "twice",
            ),
            (
                r#"{"data":[{"index":5,"embedding":[1]},{"index":0,"embedding":[1]}]}"#,
                "range",
            ),
            (r#"{"data":[{"embedding":["x"]},{"embedding":[1]}]}"#, "number"),
            ("nope", "json"),
        ] {
            assert!(parse(bad, 2).is_err(), "{why}: {bad}");
        }
    }

    #[test]
    fn long_passages_are_cut_on_a_character_boundary() {
        let s = "é".repeat(MAX_CHARS + 10);
        assert_eq!(cut(&s).chars().count(), MAX_CHARS);
    }
}

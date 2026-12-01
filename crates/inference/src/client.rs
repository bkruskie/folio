//! Simple requests to the local server (health, one-shot JSON). Streaming and cancellable
//! inference is in [`crate::adapter`].

use std::time::Duration;

use crate::http::{send, HttpError, Request};
use crate::Endpoint;

/// True when the server reports itself ready (`/health` 200; 503 while loading).
pub fn health(ep: &Endpoint) -> bool {
    let req = Request {
        method: "GET",
        path: "/health",
        key: None,
        body: None,
        timeout: Duration::from_secs(2),
    };
    send(ep.port, &req, None).is_ok_and(|r| r.status == 200)
}

/// GET `path` with the launch's key. Returns status and body.
pub fn get_json(ep: &Endpoint, path: &str, timeout: Duration) -> Result<(u16, String), HttpError> {
    let req = Request {
        method: "GET",
        path,
        key: Some(&ep.key),
        body: None,
        timeout,
    };
    let r = send(ep.port, &req, None)?;
    let status = r.status;
    Ok((status, r.text(16 * 1024 * 1024)?))
}

/// POST JSON to `path` with or without the launch's key. Returns status and body. (Used by tests
/// that check a request without the key is refused.)
pub fn post_json(
    ep: &Endpoint,
    path: &str,
    body: &serde_json::Value,
    with_key: bool,
    timeout: Duration,
) -> Result<(u16, String), String> {
    let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    let req = Request {
        method: "POST",
        path,
        key: with_key.then_some(ep.key.as_str()),
        body: Some(&bytes),
        timeout,
    };
    let r = send(ep.port, &req, None).map_err(|e| e.to_string())?;
    let status = r.status;
    Ok((status, r.text(16 * 1024 * 1024).map_err(|e| e.to_string())?))
}

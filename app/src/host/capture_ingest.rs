//! Folio Capture on the host: pairing and turning a capture into a sealed source.
//!
//! A capture arrives from the local receiver (never from the window). It becomes:
//! 1. a sealed PDF snapshot (the page as it looked, with the visible text as an invisible layer),
//!    imported through the ordinary import pipeline, so it is fingerprinted, kept and extracted
//!    like any other file the student brings in;
//! 2. a `web_page` source, created for the student, whose details are only what the page itself
//!    declared (marked as fetched and unverified until the student checks them);
//! 3. a sealed capture record (URL, time, fingerprint) for link rot and paste matching;
//! 4. for a selection, a proposed passage located in the snapshot, waiting for the student.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use csm::{Actor, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Target};
use domain::{assets, capture, research, Session};

use super::{internal, no_project, stopped, CoreHost};

/// How long a pairing code stays valid.
pub const PAIRING_TTL: Duration = Duration::from_secs(5 * 60);
/// Wrong codes after which the shown code stops working.
pub const MAX_WRONG_CODES: u32 = 5;
/// Why a capture is refused when no project is open.
pub const NO_PROJECT: &str = "Open a project in Folio first; captures go into the open project.";
/// Why no pairing code is shown while another program holds the receiver's port.
pub const PORT_TAKEN: &str =
    "Another program on this computer is already using Folio Capture's port, so Folio \
     cannot receive captures and shows no pairing code: the extension would be talking to that program. \
     Close the other program (or restart the computer), then turn Folio Capture off and on again.";
/// How long Folio waits for a snapshot to be read before giving up on locating text.
const EXTRACT_WAIT: Duration = Duration::from_secs(60);

fn bad(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "capture")
}

fn random_bytes<const N: usize>() -> Result<[u8; N], ErrorEnvelope> {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).map_err(|_| internal("No secure randomness is available."))?;
    Ok(b)
}

/// Compare without leaking where two strings differ.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl CoreHost {
    /// Is the student's capture switch on?
    pub fn capture_enabled(&self) -> bool {
        self.core
            .lock()
            .ok()
            .and_then(|c| capture::enabled(c.app_db().conn()).ok())
            .unwrap_or(false)
    }

    /// The student turns Folio Capture on or off (from Folio's own switch, never the extension).
    /// Turning it off also forgets any pairing code being shown.
    pub fn capture_set_enabled(&self, on: bool) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let r = self.run(&CommandEnvelope::new(
            capture::ENABLE,
            None,
            json!({ "enabled": on }),
        ))?;
        if !on {
            if let Ok(mut slot) = self.capture_pairing.lock() {
                *slot = None;
            }
        }
        Ok(r)
    }

    /// The shell says whether the receiver is listening, and on which port (shown in the
    /// network status). `None`: not listening.
    pub fn set_capture_listening(&self, port: Option<u16>) {
        self.capture_listening
            .store(port.map_or(0, u32::from), std::sync::atomic::Ordering::SeqCst);
    }

    /// The receiver could not listen because another program on this computer already holds
    /// its port (set by the shell). While so, no pairing code is shown: the extension would be
    /// talking to that program, not to Folio (audit O7).
    pub fn set_capture_port_taken(&self, taken: bool) {
        self.capture_port_taken
            .store(taken, std::sync::atomic::Ordering::SeqCst);
    }

    pub fn capture_port_taken(&self) -> bool {
        self.capture_port_taken.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The port the capture receiver is listening on now, if it is.
    pub fn capture_port(&self) -> Option<u16> {
        match self.capture_listening.load(std::sync::atomic::Ordering::SeqCst) {
            0 => None,
            p => u16::try_from(p).ok(),
        }
    }

    /// Show a new one-time pairing code (replaces any earlier one). Only while capture is on.
    pub fn capture_pairing_code(&self) -> Result<Value, ErrorEnvelope> {
        if !self.capture_enabled() {
            return Err(bad("Turn on Folio Capture first."));
        }
        if self.capture_port_taken() {
            return Err(bad(PORT_TAKEN));
        }
        let b = random_bytes::<4>()?;
        let code = format!("{:06}", u32::from_le_bytes(b) % 1_000_000);
        let expires = Instant::now() + PAIRING_TTL;
        *self.capture_pairing.lock().map_err(|_| stopped())? = Some((code.clone(), expires));
        self.capture_wrong_codes
            .store(0, std::sync::atomic::Ordering::SeqCst);
        Ok(json!({ "code": code, "expires_in_ms": PAIRING_TTL.as_millis() as u64 }))
    }

    /// Exchange the code for a token. The code works once; only the token's hash is kept.
    pub fn capture_pair(&self, code: &str, label: &str) -> Result<(String, Vec<EventDelivery>), String> {
        if !self.capture_enabled() {
            return Err("Folio Capture is turned off in Folio.".into());
        }
        {
            let mut slot = self
                .capture_pairing
                .lock()
                .map_err(|_| "Folio is busy.".to_string())?;
            match slot.as_ref() {
                Some((c, until)) if Instant::now() < *until && same(c, code.trim()) => {
                    *slot = None;
                }
                Some((_, until)) if Instant::now() >= *until => {
                    *slot = None;
                    return Err("That code has expired. Show a new one in Folio.".into());
                }
                Some(_) => {
                    // A few wrong tries end the code: guessing six digits gets nowhere.
                    let tries = self
                        .capture_wrong_codes
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                        + 1;
                    if tries >= MAX_WRONG_CODES {
                        *slot = None;
                        return Err(
                            "Too many wrong codes, so Folio stopped accepting that one. Show a new code in Folio."
                                .into(),
                        );
                    }
                    return Err("That code is not the one Folio is showing.".into());
                }
                None => {
                    return Err(
                        "Folio is not showing a pairing code. Choose Show pairing code in Folio.".into(),
                    )
                }
            }
        }
        let token = hex::encode(random_bytes::<32>().map_err(|e| e.summary)?);
        let label: String = label.chars().filter(|c| !c.is_control()).take(80).collect();
        let cmd = CommandEnvelope::new(
            capture::PAIRED,
            None,
            json!({ "token_hash": capture::token_hash(&token), "label": label }),
        );
        let (_, events) = self.run_system(&cmd).map_err(|e| e.summary)?;
        Ok((token, events))
    }

    /// Is this token paired, unrevoked, and is capture on?
    pub fn capture_authorized(&self, token: &str) -> bool {
        self.core.lock().ok().is_some_and(|c| {
            let app = c.app_db().conn();
            capture::enabled(app).unwrap_or(false) && capture::token_valid(app, token).unwrap_or(false)
        })
    }

    /// Folio's proof for the extension's `/hello` (audit O7); `None` for an unknown id or
    /// while capture is off.
    pub fn capture_prove(&self, token_id: &str, nonce: &str) -> Option<String> {
        let c = self.core.lock().ok()?;
        let app = c.app_db().conn();
        if !capture::enabled(app).unwrap_or(false) {
            return None;
        }
        capture::proof(app, token_id, nonce).ok().flatten()
    }

    /// What the extension may see: whether a project is open, and its name.
    pub fn capture_status(&self) -> Value {
        let Ok(core) = self.core.lock() else {
            return json!({ "project": null });
        };
        let name = core.open_project_id().and_then(|id| {
            domain::project::list(core.app_db().conn(), core.data_root())
                .ok()?
                .into_iter()
                .find(|p| p.id == id)
                .map(|p| p.name)
        });
        json!({ "project": name, "app": "Folio", "review": self.in_review() })
    }

    /// Could a capture be kept now? Refused (with the reason the extension shows) when no
    /// project is open or the open project is open for review.
    pub fn capture_ready(&self) -> Result<(), ErrorEnvelope> {
        let open = self.core.lock().map_err(|_| stopped())?.open_project_id();
        if open.is_none() {
            return Err(ErrorEnvelope::new(
                ErrorCode::NotFoundProject,
                NO_PROJECT,
                "capture",
            ));
        }
        if self.in_review() {
            return Err(super::review_refusal());
        }
        Ok(())
    }

    /// "Show in Folio" from the extension: the captured source, if it is in the open project.
    /// The shell brings the window forward and tells it which source to open.
    pub fn capture_show(&self, source_id: &str) -> Result<Value, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core
            .project_db()
            .ok_or_else(|| ErrorEnvelope::new(ErrorCode::NotFoundProject, NO_PROJECT, "capture"))?;
        let row = capture::list(db.conn())
            .map_err(|_| internal("Could not read the captures."))?
            .into_iter()
            .find(|c| c.source_id.as_deref() == Some(source_id));
        let Some(c) = row else {
            return Err(ErrorEnvelope::new(
                ErrorCode::NotFoundRecord,
                "That capture is not in the project open in Folio.",
                "capture",
            ));
        };
        Ok(json!({ "source_id": source_id, "asset_id": c.asset_id }))
    }

    /// Run a command as Folio itself (the system actor), then deliver its events.
    pub(super) fn run_system(
        &self,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let r = core.execute(&Session::new(Actor::System), cmd)?.result;
        let events = self.drain_locked(&mut core);
        drop(core);
        self.poke();
        Ok((r, events))
    }

    /// Run a project command for the student (the receiver only acts because the student paired
    /// the extension and asked for this capture).
    fn run_project(
        &self,
        ty: &str,
        payload: Value,
        target: Option<(String, u64)>,
        as_system: bool,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let pid = self
            .core
            .lock()
            .map_err(|_| stopped())?
            .open_project_id()
            .ok_or_else(no_project)?;
        let mut cmd = CommandEnvelope::new(ty, Some(pid), payload);
        cmd.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(csm::Revision(r)),
        });
        if as_system {
            self.run_system(&cmd)
        } else {
            self.run(&cmd)
        }
    }

    /// Bring one capture into the open project. Returns what was made and the events to emit.
    pub fn capture_ingest(&self, body: &[u8]) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        // Where it would go is checked first: nothing is decoded or built for a capture that
        // cannot be kept.
        let project = self
            .core
            .lock()
            .map_err(|_| stopped())?
            .open_project_id()
            .ok_or_else(|| ErrorEnvelope::new(ErrorCode::NotFoundProject, NO_PROJECT, "capture"))?;
        if self.in_review() {
            return Err(super::review_refusal());
        }
        let p: capture::CapturePayload = serde_json::from_slice(body)
            .map_err(|_| bad("The capture was not understood. Update the extension and try again."))?;
        let pages = p.check().map_err(|e| bad(&e))?;
        let info = capture::SnapshotInfo {
            url: p.url.clone(),
            title: p.title.clone(),
            captured_at: p.captured_at,
        };
        let pdf = capture::snapshot_pdf(&pages, &info).map_err(|e| bad(&e))?;
        let sha = hex::encode(Sha256::digest(&pdf));

        // The import pipeline takes a path, as for any file the student brings in.
        let dir = self.dirs.data.join("captures");
        std::fs::create_dir_all(&dir).map_err(|_| internal("Could not prepare the capture."))?;
        let file = dir.join(file_name(&p, &sha));
        std::fs::write(&file, &pdf).map_err(|_| internal("Could not prepare the capture."))?;
        let mut events = Vec::new();
        let imported = self.import_paths(vec![file.clone()]);
        let outcome = imported.and_then(|(_, ev)| {
            events.extend(ev);
            self.finish_capture(&p, &sha, &pages, project, &mut events)
        });
        let _ = std::fs::remove_file(&file);
        outcome.map(|v| (v, events))
    }

    fn finish_capture(
        &self,
        p: &capture::CapturePayload,
        sha: &str,
        snapshot: &[capture::SnapshotPage],
        project: csm::Id<csm::kinds::Project>,
        events: &mut Vec<EventDelivery>,
    ) -> Result<Value, ErrorEnvelope> {
        // Wait for the snapshot to be stored and read (needed to locate a selected passage).
        let deadline = Instant::now() + EXTRACT_WAIT;
        let asset = loop {
            let found = {
                let core = self.core.lock().map_err(|_| stopped())?;
                if core.open_project_id() != Some(project) {
                    return Err(bad("The project was closed while the capture was being saved."));
                }
                let db = core.project_db().ok_or_else(no_project)?;
                assets::list(db.conn())
                    .map_err(|_| internal("Could not read the sources."))?
                    .into_iter()
                    .find(|a| a.sha256 == sha)
            };
            match found {
                Some(a)
                    if !matches!(
                        a.extraction,
                        csm::ExtractionState::Pending | csm::ExtractionState::Running
                    ) =>
                {
                    break a
                }
                Some(a) if Instant::now() > deadline => break a,
                None if Instant::now() > deadline => {
                    return Err(internal("The snapshot was not stored. Nothing else was changed."))
                }
                _ => {
                    self.poke();
                    events.extend(self.drain());
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        };

        // The same snapshot sent twice is one source.
        let existing = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            capture::list(db.conn())
                .map_err(|_| internal("Could not read the captures."))?
                .into_iter()
                .find(|c| c.asset_id == asset.id.to_string())
        };
        let pages = snapshot.len() as u32;
        let project_name = self.capture_status()["project"].clone();
        if let Some(c) = existing {
            return Ok(
                json!({ "asset_id": asset.id, "source_id": c.source_id, "duplicate": true,
                "project": project_name, "pages": c.pages }),
            );
        }
        // Where each visible line sits, matched to the snapshot's text (for quote regions).
        let words = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            assets::text(db.conn(), asset.id)
                .ok()
                .flatten()
                .map(|t| capture::word_positions(&t.text, &t.segments, snapshot))
                .unwrap_or_default()
        };

        let (src, ev) = self.run_project(
            research::SOURCE_CREATE,
            json!({ "kind": "web_page", "asset_id": asset.id }),
            None,
            false,
        )?;
        events.extend(ev);
        let sid = src["id"]
            .as_str()
            .ok_or_else(|| internal("The source was not created."))?
            .to_string();
        let revision = src["revision"].as_u64().unwrap_or(1);
        let fields = capture::detected_fields(&p.metadata, &p.url, p.captured_at);
        let (_, ev) = self.run_project(
            research::SOURCE_DETECTED,
            json!({ "origin": "fetched", "fields": fields }),
            Some((sid.clone(), revision)),
            true,
        )?;
        events.extend(ev);
        let (rec, ev) = self.run_project(
            capture::RECORD,
            json!({ "asset_id": asset.id, "source_id": sid, "url": p.url, "title": p.title, "mode": p.mode,
                "captured_at": p.captured_at, "fingerprint": asset.sha256, "pages": pages, "words": words,
                // Captured by the person at this computer (ADR-0060), not by Folio.
                "requested_by": self.session.actor().person_id() }),
            None,
            true,
        )?;
        events.extend(ev);

        let mut evidence = Value::Null;
        let (mut evidence_page, mut evidence_region) = (Value::Null, Value::Null);
        if let Some(sel) = p.selection.as_deref().filter(|s| !s.trim().is_empty()) {
            if asset.extraction == csm::ExtractionState::Extracted {
                match self.run_project(
                    research::EVIDENCE_PROPOSE,
                    json!({ "asset_id": asset.id, "kind": "quote", "text": sel }),
                    None,
                    true,
                ) {
                    // Only a passage Folio found in the snapshot is reported as placed.
                    Ok((e, ev)) => {
                        events.extend(ev);
                        evidence = e["id"].clone();
                        let at = e["locator"].clone();
                        if e["quote_check"] == json!("found") {
                            if let (Some(page), Some(a), Some(b)) = (
                                at["page"].as_u64(),
                                at["char_start"].as_u64(),
                                at["char_end"].as_u64(),
                            ) {
                                evidence_page = json!(page);
                                let on_page = words.iter().find(|w| w.page == Some(page as u32));
                                if let Some(r) = on_page.and_then(|w| {
                                    domain::ocrwords::bbox_of_range(&w.words, a as u32, b as u32)
                                }) {
                                    evidence_region = json!(r);
                                }
                            }
                        }
                    }
                    Err(e) => tracing::warn!(error = %e.summary, "selection not proposed"),
                }
            }
        }
        Ok(
            json!({ "asset_id": asset.id, "source_id": sid, "capture_id": rec["id"], "evidence_id": evidence,
            "evidence_page": evidence_page, "evidence_region": evidence_region,
            "duplicate": false, "project": project_name, "pages": pages, "title": p.title }),
        )
    }
}

/// A readable file name: the page title (or host) and the date, plus a short fingerprint.
fn file_name(p: &capture::CapturePayload, sha: &str) -> PathBuf {
    let base = p
        .title
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or(&p.url);
    let safe: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let safe: String = safe.chars().take(60).collect();
    let safe = if safe.is_empty() {
        "Web page".to_string()
    } else {
        safe
    };
    PathBuf::from(format!(
        "{safe} (captured {}) {}.pdf",
        capture::utc_date(p.captured_at),
        &sha[..8]
    ))
}

#[cfg(test)]
mod tests {
    use super::super::{CoreHost, DataDirs};
    use serde_json::{json, Value};

    fn cmd(t: &str, payload: Value, n: u8) -> Value {
        json!({ "contract_version": "1.0", "command_id": format!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7d{n:02x}"),
            "command_type": t, "project_id": null, "target": null, "idempotency_key": null,
            "correlation_id": format!("c{n}"), "payload": payload })
    }

    #[test]
    fn pairing_needs_the_switch_the_shown_code_once_and_then_the_token() {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");

        // Off by default: no code, no pairing, no token works.
        assert!(!h.capture_enabled());
        assert!(h.capture_pairing_code().is_err());
        assert!(h.capture_pair("000000", "Chrome").is_err());
        // The window cannot flip the switch through the general command path.
        let e = h
            .execute(cmd("capture.enable", json!({ "enabled": true }), 1))
            .expect_err("host only");
        assert_eq!(e.code, csm::ErrorCode::AuthDenied);

        h.capture_set_enabled(true).expect("on");
        let code = h.capture_pairing_code().expect("code")["code"]
            .as_str()
            .expect("code")
            .to_string();
        assert_eq!(code.len(), 6);
        let wrong = if code == "111111" { "222222" } else { "111111" };
        assert!(h.capture_pair(wrong, "Chrome").is_err());
        let (token, _) = h.capture_pair(&code, "Chrome").expect("paired");
        assert_eq!(token.len(), 64);
        assert!(h.capture_authorized(&token));
        assert!(!h.capture_authorized(&"0".repeat(64)));
        assert!(h.capture_pair(&code, "Chrome").is_err(), "a code works once");
        let st = h.query("capture.status", &Value::Null).expect("status");
        assert_eq!(
            (st["enabled"].clone(), st["paired"].clone()),
            (json!(true), json!(1))
        );

        // Folio proves itself to the paired extension (audit O7): only for its token's id.
        let hash = domain::capture::token_hash(&token);
        let nonce = "c3".repeat(16);
        assert_eq!(
            h.capture_prove(&hash[..16], &nonce),
            domain::capture::proof_for(&hash, &nonce)
        );
        assert!(h.capture_prove("0000000000000000", &nonce).is_none());

        // Another program holding the port: said in the status, and no code is shown.
        h.set_capture_port_taken(true);
        let e = h
            .capture_pairing_code()
            .expect_err("no code while the port is taken");
        assert!(e.summary.contains("Another program"), "{}", e.summary);
        assert_eq!(
            h.query("capture.status", &Value::Null).expect("status")["port_taken"],
            json!(true)
        );
        h.set_capture_port_taken(false);
        assert!(h.capture_pairing_code().is_ok());

        // Off means every token stops working; revoke-all ends them for good.
        h.capture_set_enabled(false).expect("off");
        assert!(!h.capture_authorized(&token));
        h.capture_set_enabled(true).expect("on");
        assert!(h.capture_authorized(&token));
        h.execute(cmd("capture.revoke_all", json!({}), 2))
            .expect("revoke");
        assert!(!h.capture_authorized(&token));

        // Without an open project a capture is refused with a reason, and nothing is written.
        let e = h.capture_ingest(b"{\"mode\":\"page\"}").expect_err("bad");
        assert_eq!(e.code, csm::ErrorCode::NotFoundProject);
        assert_eq!(e.summary, super::NO_PROJECT);
        assert_eq!(
            h.capture_ready().expect_err("no project").code,
            csm::ErrorCode::NotFoundProject
        );
        assert!(h.capture_show("src_x").is_err());

        // Five wrong codes end the code being shown, even if the right one comes next.
        let code = h.capture_pairing_code().expect("code")["code"]
            .as_str()
            .expect("code")
            .to_string();
        let wrong = if code == "111111" { "222222" } else { "111111" };
        for _ in 0..super::MAX_WRONG_CODES - 1 {
            assert!(h
                .capture_pair(wrong, "Chrome")
                .expect_err("wrong")
                .contains("not the one"));
        }
        assert!(h
            .capture_pair(wrong, "Chrome")
            .expect_err("ended")
            .contains("Too many wrong codes"));
        assert!(
            h.capture_pair(&code, "Chrome").is_err(),
            "the code no longer works"
        );
        // A new code starts the count again.
        let code = h.capture_pairing_code().expect("code")["code"]
            .as_str()
            .expect("code")
            .to_string();
        assert!(h.capture_pair(wrong, "Chrome").is_err());
        assert!(h.capture_pair(&code, "Chrome").is_ok());
    }

    #[test]
    fn a_capture_from_the_receiver_becomes_a_source_a_record_and_a_proposed_passage() {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        let lib = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources/pdfium")
            .join(if cfg!(windows) {
                "pdfium.dll"
            } else if cfg!(target_os = "macos") {
                "libpdfium.dylib"
            } else {
                "libpdfium.so"
            });
        assert!(lib.is_file(), "PDFium missing at {}", lib.display());
        let ex: domain::assets::Extractor =
            std::sync::Arc::new(move |path: &std::path::Path, media: &str| {
                let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                let (text, segs) = extractor::extract_with(media, &bytes, Some(&lib))?;
                Ok(domain::assets::Extracted {
                    text,
                    segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                    ..Default::default()
                })
            });
        h.start_background(std::sync::Arc::new(|| {}), ex).expect("bg");
        let (p, _) = h
            .execute(cmd("project.create", json!({ "name": "Paper" }), 3))
            .expect("create");
        let mut open = cmd("project.open", json!({}), 4);
        open["target"] = json!({ "record_id": p["id"], "expected_revision": null });
        h.execute(open).expect("open");

        let jpeg = include_bytes!("../../../crates/domain/tests/fixtures/tiny.jpg");
        let body = json!({
            "mode": "selection",
            "url": "https://journal.example.org/a/1#top",
            "title": "Designing responsibility",
            "captured_at": 1_764_590_400_000_i64,
            "selection": "who sets the threshold",
            "pages": [{ "width": 800, "height": 1035, "jpeg_base64": super::super::base64(jpeg),
                "text": [{ "t": "The engineer who sets the threshold has made the decision.", "x": 40, "y": 60, "w": 600, "h": 20 }] }],
            "metadata": { "authors": ["Rivera, Ana"], "issued": "2024-03-05", "doi": "10.1080/0140.2024.1" }
        });
        let bytes = serde_json::to_vec(&body).expect("json");
        // Open for review (read-only): refused before anything is decoded, and the extension
        // can say so before the student captures.
        h.review.store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            h.capture_ready().expect_err("review").code,
            csm::ErrorCode::AuthDenied
        );
        assert_eq!(
            h.capture_ingest(&bytes).expect_err("review").code,
            csm::ErrorCode::AuthDenied
        );
        assert_eq!(h.capture_status()["review"], json!(true));
        h.review.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(h
            .query("captures.list", &Value::Null)
            .expect("c")
            .as_array()
            .expect("l")
            .is_empty());
        assert!(h.capture_ready().is_ok());
        let (made, _) = h.capture_ingest(&bytes).expect("ingested");
        assert_eq!(made["duplicate"], json!(false));
        assert!(made["evidence_id"].is_string(), "{made}");
        // The extension is told where it went and where the quote sits.
        assert_eq!(
            (made["project"].clone(), made["pages"].clone()),
            (json!("Paper"), json!(1))
        );
        assert_eq!(made["evidence_page"], json!(1), "{made}");
        let region = made["evidence_region"].as_array().expect("region");
        assert_eq!(region.len(), 4);
        let y = region[1].as_f64().expect("y");
        assert!(
            y < 60.0 / 1035.0 && y + region[3].as_f64().expect("h") > 80.0 / 1035.0,
            "{made}"
        );
        // "Show in Folio" names the captured source and its snapshot.
        let sid = made["source_id"].as_str().expect("sid").to_string();
        let shown = h.capture_show(&sid).expect("shown");
        assert_eq!(shown["asset_id"], made["asset_id"]);
        assert_eq!(
            h.capture_show("src_00000000000000000000000000000000")
                .expect_err("unknown")
                .code,
            csm::ErrorCode::NotFoundRecord
        );

        let sources = h.query("sources.list", &Value::Null).expect("sources");
        let s = &sources.as_array().expect("list")[0];
        assert_eq!(s["fields"]["doi"], json!("10.1080/0140.2024.1"));
        assert_eq!(s["fields"]["retrieved"], json!("2025-12-01"));
        let caps = h.query("captures.list", &Value::Null).expect("captures");
        assert_eq!(caps[0]["url"], json!("https://journal.example.org/a/1#top"));
        let ev = h
            .query("evidence.list", &json!({ "state": "proposed" }))
            .expect("evidence");
        assert_eq!(ev[0]["author"], json!({ "type": "capture" }), "{ev}");
        assert_eq!(ev[0]["locator"]["page"], json!(1));
        // The snapshot keeps where each visible line sat (the quote's region is cut from it in
        // the extractor child; the end-to-end test does that through the screens bridge).
        let inside = h
            .query(
                "ocr.region_words",
                &json!({ "asset_id": made["asset_id"], "page": 1, "region": [0.0, 0.0, 1.0, 1.0] }),
            )
            .expect("words");
        assert_eq!(
            (inside["kept"].clone(), inside["words"].clone()),
            (json!(true), json!(1)),
            "{inside}"
        );
        assert!(
            inside["text"]
                .as_str()
                .is_some_and(|t| t.contains("sets the threshold")),
            "{inside}"
        );
        // No temporary copy is left behind; the stored snapshot is the original.
        assert_eq!(
            std::fs::read_dir(d.path().join("captures")).expect("dir").count(),
            0
        );

        // The capture is recorded under the person at this computer, not Folio (ADR-0060).
        let me = h.me().expect("me").id.to_string();
        let people = h.query("people.contributions", &Value::Null).expect("people");
        let mine = people
            .as_array()
            .expect("list")
            .iter()
            .find(|p| p["contributor"]["person_id"] == json!(me))
            .expect("the person's row");
        let sources = mine["areas"]
            .as_array()
            .expect("areas")
            .iter()
            .find(|a| a["area"] == "sources")
            .and_then(|a| a["events"].as_u64())
            .unwrap_or(0);
        let conn = rusqlite::Connection::open(
            d.path()
                .join("projects")
                .join(p["id"].as_str().expect("pid"))
                .join("project.sqlite"),
        )
        .expect("db");
        let payload: String = conn
            .query_row(
                "SELECT payload FROM audit WHERE event_type = 'capture.recorded'",
                [],
                |r| r.get(0),
            )
            .expect("capture event");
        assert!(payload.contains(&me), "{payload}");
        assert!(sources >= 1, "{people}");
        let attributed = domain::people::attributed(&conn, 0).expect("attributed");
        let capture = attributed
            .iter()
            .find(|e| e.event_type == "capture.recorded")
            .expect("capture");
        assert_eq!(
            capture.contributor,
            csm::Contributor::Person {
                person_id: me.parse().expect("id")
            }
        );

        // Sent twice, it is still one source.
        let (again, _) = h.capture_ingest(&bytes).expect("again");
        assert_eq!(again["duplicate"], json!(true));
        // The capture, its source and its proposed passage agree with the record.
        let check = h.query("record.check", &Value::Null).expect("check");
        assert_eq!(check["agrees"], true, "{check}");
        assert_eq!(
            h.query("sources.list", &Value::Null)
                .expect("s")
                .as_array()
                .expect("l")
                .len(),
            1
        );
        h.stop_background();
    }
}

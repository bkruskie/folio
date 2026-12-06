//! # Folio desktop shell (Tauri 2)
//!
//! Hosts the UI in the system web view (WebView2 on Windows) and the trusted core in-process.
//! The window can call exactly these commands (see `capabilities/main.json`):
//!
//! * `execute_command`: every state change, through the core's pipeline;
//! * `query`: named read-only queries;
//! * `import_dialog`: opens the native file picker; the chosen paths go straight to the core and
//!   never through the window (drag-and-drop is handled the same way, in Rust);
//! * `add_model_dialog`: the same for a GGUF model file (registered, never copied);
//! * `insert_picture_dialog`: the same for one picture placed in the paper (ADR-0072);
//! * `capture_set_enabled`, `capture_pairing_code`: Folio Capture's switch and pairing code
//!   (the receiver itself is in `capture_server`, loopback only, off by default);
//! * `assistant_ask`, `test_model_role`: a question streamed as it is answered, and a role's
//!   model tested (both run off the window's thread);
//! * `app_ready`: the UI finished its first render, so the window is shown (no blank flash);
//! * `smoke_report`: used only by the start-up self-test (`--smoke-test <report.json>`).
//!
//! Nothing else from Tauri (file system, shell, HTTP, …) is enabled.

pub mod capture_server;
pub mod extract;
pub mod feedback_dialogs;
use feedback_dialogs::*;
pub mod host;
pub mod models;
pub mod ocr;
pub mod picture_dialog;
use picture_dialog::insert_picture_dialog;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::{Emitter, Manager};

use csm::ErrorEnvelope;
use host::{CoreHost, DataDirs};

/// Event name the UI listens on for core events (`EventDelivery`).
pub const CORE_EVENT: &str = "core://event";

/// Present only when started with `--smoke-test <report path>`.
/// Present only when started with `--journeys <data folder>` (the end-to-end journeys, T7.3):
/// the app keeps its data in that folder (so a restart finds it again) and may import files
/// from its `fixtures` subfolder by name, standing in for the file dialog a script cannot drive.
pub struct JourneyMode {
    pub data_root: PathBuf,
}

pub struct SmokeMode {
    pub report: PathBuf,
    pub data_root: PathBuf,
    finished: AtomicBool,
}

#[tauri::command]
fn execute_command(
    app: tauri::AppHandle,
    host: tauri::State<'_, CoreHost>,
    command: Value,
) -> Result<Value, ErrorEnvelope> {
    let (result, events) = host.execute(command)?;
    // Emitting is best-effort: a missed event shows up as a sequence gap in the UI, which then
    // re-queries (ADR-0008).
    emit_all(&app, events);
    Ok(result)
}

/// Event the window listens on for an answer as it arrives (`AssistDelta`). Not a record.
pub const ASSIST_DELTA: &str = "assistant://delta";

/// Ask the assistant and stream its answer (`assistant://delta`) while it is written. Runs off
/// the window's thread, so Stop (`assistant.stop` through `execute_command`) is heard at once.
#[tauri::command]
async fn assistant_ask(app: tauri::AppHandle, command: Value) -> Result<Value, ErrorEnvelope> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let host = handle.state::<CoreHost>();
        let session_id = command["payload"]["session_id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // Pieces are passed on in small batches (about ten a second), not one event per token.
        let mut pending = String::new();
        let mut last = std::time::Instant::now();
        let emitter = handle.clone();
        let send = |text: &str| {
            let _ = emitter.emit(
                ASSIST_DELTA,
                csm::AssistDelta {
                    session_id: session_id.parse().unwrap_or_default(),
                    text: text.to_string(),
                },
            );
        };
        let out = host.ask_command(command.clone(), &mut |t| {
            pending.push_str(t);
            if last.elapsed() >= Duration::from_millis(100) {
                send(&std::mem::take(&mut pending));
                last = std::time::Instant::now();
            }
        });
        if !pending.is_empty() {
            send(&pending);
        }
        let (result, events) = out?;
        emit_all(&handle, events);
        Ok(result)
    })
    .await
    .map_err(|_| {
        ErrorEnvelope::new(
            csm::ErrorCode::InternalInvariant,
            "The question could not be run.",
            "assistant",
        )
    })?
}

/// Run a code block or check a Lean block (ADR-0049), off the window's thread so Stop
/// (`code.stop` through `execute_command`) is heard while it runs.
#[tauri::command]
async fn code_run(app: tauri::AppHandle, command: Value) -> Result<Value, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || {
        let host = app.state::<CoreHost>();
        let cmd: csm::CommandEnvelope = serde_json::from_value(command).map_err(|_| {
            ErrorEnvelope::new(
                csm::ErrorCode::ValidationPayload,
                "The request was not a valid command.",
                "compute",
            )
        })?;
        if cmd.command_type != host::CODE_RUN {
            return Err(ErrorEnvelope::new(
                csm::ErrorCode::AuthDenied,
                "Only code runs go here.",
                "compute",
            ));
        }
        let (result, events) = host.run_code(&cmd, None)?;
        emit_all(&app, events);
        Ok(result)
    })
    .await
    .map_err(|_| {
        ErrorEnvelope::new(
            csm::ErrorCode::InternalInvariant,
            "The run could not be started.",
            "compute",
        )
    })?
}

/// Choose the open project's Lake project in the native folder dialog (`clear`: forget it).
/// The path never comes from the window.
#[tauri::command]
fn choose_lake_project(app: tauri::AppHandle, clear: bool) {
    use tauri_plugin_dialog::DialogExt;
    let done = |handle: &tauri::AppHandle, r: Result<(Value, Vec<csm::EventDelivery>), ErrorEnvelope>| match r
    {
        Ok((_, events)) => emit_all(handle, events),
        Err(e) => {
            let _ = handle.emit("compute://refused", &e);
        }
    };
    if clear {
        let r = app.state::<CoreHost>().set_lake_project(None);
        done(&app, r);
        return;
    }
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Choose a Lake project (a folder with lakefile.lean or lakefile.toml)")
        .pick_folder(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            let r = host.set_lake_project(Some(&path));
            done(&handle, r);
        });
}

/// Where each page begins as the PDF export lays out the editor's paper (ADR-0055), off the
/// window's thread. `body` is the paper as it is now in the editor (saved or not).
#[tauri::command]
async fn document_pages(
    app: tauri::AppHandle,
    document_id: String,
    body: Option<Value>,
) -> Result<csm::PageLayout, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || app.state::<CoreHost>().document_pages(&document_id, body))
        .await
        .map_err(|_| {
            ErrorEnvelope::new(
                csm::ErrorCode::InternalInvariant,
                "The pages could not be laid out.",
                "pages",
            )
        })?
}

/// Check the paper's writing (Folio's deterministic checker, ADR-0046) off the window's thread.
#[tauri::command]
async fn writing_check(
    app: tauri::AppHandle,
    request: csm::WritingCheckRequest,
) -> Result<csm::WritingReport, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || app.state::<CoreHost>().writing_check(request))
        .await
        .map_err(|_| {
            ErrorEnvelope::new(
                csm::ErrorCode::InternalInvariant,
                "The check could not be run.",
                "writing",
            )
        })?
}

/// Test the model assigned to a role with a tiny request (off the window's thread).
#[tauri::command]
async fn test_model_role(app: tauri::AppHandle, role: String) -> Result<csm::ModelTestReport, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || app.state::<CoreHost>().test_role(&role))
        .await
        .map_err(|_| {
            ErrorEnvelope::new(
                csm::ErrorCode::InternalInvariant,
                "The test could not be run.",
                "models",
            )
        })?
}

/// Folio Capture's receiver, while the student has it on.
static CAPTURE: std::sync::Mutex<Option<capture_server::Server>> = std::sync::Mutex::new(None);

/// What the receiver asks of Folio, answered by the host; events go to the window as usual.
struct AppBackend(tauri::AppHandle);
impl capture_server::Backend for AppBackend {
    fn pair(&self, code: &str, label: &str) -> Result<String, String> {
        let h = self.0.try_state::<CoreHost>().ok_or("Folio is starting.")?;
        let (token, events) = h.capture_pair(code, label)?;
        emit_all(&self.0, events);
        Ok(token)
    }
    fn authorized(&self, token: &str) -> bool {
        self.0
            .try_state::<CoreHost>()
            .is_some_and(|h| h.capture_authorized(token))
    }
    fn prove(&self, token_id: &str, nonce: &str) -> Option<String> {
        self.0
            .try_state::<CoreHost>()
            .and_then(|h| h.capture_prove(token_id, nonce))
    }
    fn ready(&self) -> Result<(), capture_server::Refusal> {
        let h = self
            .0
            .try_state::<CoreHost>()
            .ok_or((503, "Folio is starting.".to_string()))?;
        h.capture_ready().map_err(|e| capture_server::status_for(&e))
    }
    fn ingest(&self, body: &[u8]) -> Result<Value, capture_server::Refusal> {
        let h = self
            .0
            .try_state::<CoreHost>()
            .ok_or((503, "Folio is starting.".to_string()))?;
        let r = h.capture_ingest(body);
        emit_all(&self.0, h.drain());
        let (v, events) = r.map_err(|e| capture_server::status_for(&e))?;
        emit_all(&self.0, events);
        Ok(v)
    }
    fn status(&self) -> Value {
        self.0
            .try_state::<CoreHost>()
            .map(|h| h.capture_status())
            .unwrap_or(Value::Null)
    }
    fn show(&self, source_id: &str) -> Result<Value, capture_server::Refusal> {
        let h = self
            .0
            .try_state::<CoreHost>()
            .ok_or((503, "Folio is starting.".to_string()))?;
        let v = h
            .capture_show(source_id)
            .map_err(|e| capture_server::status_for(&e))?;
        if let Some(w) = self.0.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
        let _ = self.0.emit(CAPTURE_SHOW, v.clone());
        Ok(json!({ "shown": true }))
    }
}

/// "Show in Folio" from the extension: the window opens this captured source.
pub const CAPTURE_SHOW: &str = "capture://show";

/// Open or close the receiver to match the switch.
fn capture_listen(app: &tauri::AppHandle, on: bool) {
    let Ok(mut slot) = CAPTURE.lock() else { return };
    let mut taken = false;
    if on && slot.is_none() {
        match capture_server::start(capture_server::PORT, std::sync::Arc::new(AppBackend(app.clone()))) {
            Ok(s) => *slot = Some(s),
            Err(e) => {
                // Another program holds the port: say so, and show no pairing code (audit O7).
                taken = e.kind() == std::io::ErrorKind::AddrInUse;
                tracing::warn!(error = %e, "Folio Capture could not listen on its local port");
            }
        }
    } else if !on {
        if let Some(s) = slot.take() {
            s.stop();
        }
    }
    if let Some(h) = app.try_state::<CoreHost>() {
        h.set_capture_listening(slot.as_ref().map(|s| s.port()));
        h.set_capture_port_taken(taken);
    }
}

/// The student's Folio Capture switch (only from Folio's own window, never the extension).
#[tauri::command]
fn capture_set_enabled(
    app: tauri::AppHandle,
    host: tauri::State<'_, CoreHost>,
    enabled: bool,
) -> Result<Value, ErrorEnvelope> {
    let (result, events) = host.capture_set_enabled(enabled)?;
    emit_all(&app, events);
    capture_listen(&app, enabled);
    Ok(result)
}

/// A fresh one-time pairing code to type into the extension.
#[tauri::command]
fn capture_pairing_code(host: tauri::State<'_, CoreHost>) -> Result<Value, ErrorEnvelope> {
    host.capture_pairing_code()
}

#[tauri::command]
fn query(
    host: tauri::State<'_, CoreHost>,
    name: String,
    args: Option<Value>,
) -> Result<Value, ErrorEnvelope> {
    host.query(&name, &args.unwrap_or(Value::Null))
}

/// Event the window listens on for drag-over feedback. Carries no paths.
pub const DROP_HOVER: &str = "import://hover";

#[tauri::command]
fn import_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Import files into this project")
        // Made from the one list of importable types (`assets::IMPORTABLE`).
        .add_filter(
            "Papers, pages, pictures and reference files",
            &domain::assets::importable_extensions(),
        )
        .pick_files(move |picked| {
            let paths: Vec<std::path::PathBuf> = picked
                .unwrap_or_default()
                .into_iter()
                .filter_map(|p| p.into_path().ok())
                .collect();
            if !paths.is_empty() {
                import(&handle, paths);
            }
        });
}

/// Event the window listens on when a file chosen for identification has been read:
/// `{ ok: true, identity }` (a `FileIdentity`; the name only, never the folder) or
/// `{ ok: false, summary }`.
pub const FILE_IDENTIFIED: &str = "intake://identified";

/// Opens the system's open dialog and says what the chosen file is, from its bytes (ADR-0026).
/// The file is read once and nothing else: it is not imported, opened, unpacked or run, and
/// the window never learns where it is.
#[tauri::command]
fn identify_file_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("What is this file?")
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.identify_file(&path) {
                    Ok(identity) => json!({ "ok": true, "identity": identity }),
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                };
                let _ = handle.emit(FILE_IDENTIFIED, said);
            });
        });
}

/// Event the window hears after "Check a submitted file": `{ ok: true, check }` (the file's name,
/// size, SHA-256 and every recorded export with those bytes) or `{ ok: false, summary }`.
pub const SUBMITTED_CHECKED: &str = "review://submitted-checked";

/// Review mode, "Check a submitted file" (audit O4): the system's open dialog; the chosen file
/// is hashed and compared with the exports the open project recorded. Nothing is imported,
/// opened, run or recorded, and the window never learns where the file is.
#[tauri::command]
fn check_submitted_file_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Check a submitted file against this project's exports")
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.check_submitted_file(&path) {
                    Ok(check) => json!({ "ok": true, "check": check }),
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                };
                let _ = handle.emit(SUBMITTED_CHECKED, said);
            });
        });
}

/// Event the window listens on when a source JSON export ends: `{ ok: true, file_name, bytes }`
/// or `{ ok: false, summary }`. Carries the file's name only, never its folder.
pub const SOURCE_EXPORTED: &str = "source://exported";

/// Opens the system's save dialog and writes one source's extracted content as structured JSON
/// (every passage with its page, lines and exact characters) where the user chose. The window
/// never supplies a path. Closing the dialog exports nothing and says nothing.
#[tauri::command]
fn export_source_json_dialog(app: tauri::AppHandle, asset_id: String) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Save this source as JSON")
        .set_file_name("source.json")
        .add_filter("JSON", &["json"])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let said = match host.export_source_json(&asset_id, &path) {
                Ok(bytes) => json!({ "ok": true, "file_name": name, "bytes": bytes }),
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            let _ = handle.emit(SOURCE_EXPORTED, said);
        });
}

/// Event the window listens on when a reference-file export ends: `{ ok: true, file_name, bytes }`
/// or `{ ok: false, summary }`. Carries the file's name only, never its folder.
pub const SOURCES_EXPORTED: &str = "sources://exported";

/// Opens the system's save dialog and writes the project's sources (all, or the ones named) as a
/// BibTeX, RIS or CSL-JSON file, or the formatted reference list, where the user chose (ADR-0067).
/// The window never supplies a path. Closing the dialog exports nothing and says nothing.
#[tauri::command]
fn export_sources_dialog(
    app: tauri::AppHandle,
    format: String,
    style: Option<String>,
    ids: Option<Vec<String>>,
) {
    use tauri_plugin_dialog::DialogExt;
    let Ok(fmt) = serde_json::from_value::<csm::SourceExportFormat>(json!(format)) else {
        return;
    };
    let (name, filter, ext) = match fmt {
        csm::SourceExportFormat::Bibtex => ("sources.bib", "BibTeX", "bib"),
        csm::SourceExportFormat::Ris => ("sources.ris", "RIS", "ris"),
        csm::SourceExportFormat::CslJson => ("sources.json", "CSL-JSON", "json"),
        csm::SourceExportFormat::ReferenceList => ("references.txt", "Text", "txt"),
    };
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Export sources")
        .set_file_name(name)
        .add_filter(filter, &[ext])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let ids: Option<Vec<Value>> = ids.map(|v| v.into_iter().map(Value::String).collect());
            let said = match host.export_sources(fmt, style.as_deref(), ids.as_ref(), &path) {
                Ok(bytes) => json!({ "ok": true, "file_name": file_name, "bytes": bytes }),
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            let _ = handle.emit(SOURCES_EXPORTED, said);
        });
}

/// Events for `.folio` packages and backups (ADR-0030).
pub const PACKAGE_EXPORTED: &str = "package://exported";
pub const PACKAGE_IMPORTED: &str = "package://imported";
pub const BACKUP_DONE: &str = "backup://done";

/// A package picked in the open dialog that needs a password before it can be brought in. Only
/// a random token goes to the window; the path stays here.
#[derive(Default)]
struct PendingPackage(std::sync::Mutex<Option<(String, std::path::PathBuf, bool)>>);

fn file_label(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn package_failure(e: &csm::ErrorEnvelope) -> Value {
    let password = e
        .field_errors
        .iter()
        .find(|f| f.field == "password")
        .map(|f| f.message.clone());
    json!({ "ok": false, "summary": e.summary, "password": password })
}

/// Save the whole project as one `.folio` file at a place chosen in the system's save dialog.
/// An optional password seals it; the password is used here and dropped (zeroized), never stored.
#[tauri::command]
fn export_package_dialog(app: tauri::AppHandle, project_id: String, password: Option<String>) {
    use tauri_plugin_dialog::DialogExt;
    let password = password.filter(|p| !p.is_empty()).map(zeroize::Zeroizing::new);
    let Some(host) = app.try_state::<CoreHost>() else {
        return;
    };
    let Ok(id) = project_id.parse::<csm::Id<csm::kinds::Project>>() else {
        let _ = app.emit(
            PACKAGE_EXPORTED,
            json!({ "ok": false, "summary": "Which project?" }),
        );
        return;
    };
    let suggested = host
        .query("projects.list", &json!({}))
        .ok()
        .and_then(|v| v.as_array().cloned())
        .and_then(|l| l.into_iter().find(|p| p["id"] == json!(project_id)))
        .and_then(|p| p["name"].as_str().map(str::to_string))
        .map(|n| {
            n.chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == ' ' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        })
        .unwrap_or_else(|| "project".into());
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Save this project as a Folio file")
        .set_file_name(format!("{suggested}.folio"))
        .add_filter("Folio project", &[domain::archive::EXTENSION])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            // Sealing takes a moment (the password is stretched on purpose): off the UI thread.
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.export_package(id, &path, password.as_deref().map(String::as_str)) {
                    Ok((info, events)) => {
                        emit_all(&handle, events);
                        json!({ "ok": true, "file_name": file_label(&path), "package": info })
                    }
                    Err(e) => package_failure(&e),
                };
                let _ = handle.emit(PACKAGE_EXPORTED, said);
            });
        });
}

/// Bring a `.folio` file in as a new project, or (`review`) open it for review only without
/// bringing it in (ADR-0055).
fn bring_in(handle: &tauri::AppHandle, path: std::path::PathBuf, password: Option<&str>, review: bool) {
    let Some(host) = handle.try_state::<CoreHost>() else {
        return;
    };
    let done = if review {
        host.review_package(&path, password)
    } else {
        host.import_package(&path, password)
    };
    let said = match done {
        Ok((result, events)) => {
            emit_all(handle, events);
            if let Some(p) = handle.try_state::<PendingPackage>() {
                if let Ok(mut g) = p.0.lock() {
                    g.take();
                }
            }
            json!({ "ok": true, "file_name": file_label(&path), "project": result["project"], "review": review })
        }
        Err(e) => {
            let mut v = package_failure(&e);
            if v["password"].is_string() {
                // Keep the file waiting for a (new) password; the window gets a token only.
                let token = csm::Id::<csm::kinds::Project>::new().to_string();
                if let Some(p) = handle.try_state::<PendingPackage>() {
                    if let Ok(mut g) = p.0.lock() {
                        *g = Some((token.clone(), path.clone(), review));
                    }
                }
                v["token"] = json!(token);
                v["file_name"] = json!(file_label(&path));
            }
            v["review"] = json!(review);
            v
        }
    };
    let _ = handle.emit(PACKAGE_IMPORTED, said);
}

/// Bring in a `.folio` file chosen in the system's open dialog, as a new project. If it is sealed,
/// the window is asked for the password (see [`import_package_unlock`]).
#[tauri::command]
fn import_package_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Open a Folio project file")
        .add_filter("Folio project", &[domain::archive::EXTENSION])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || bring_in(&handle, path, None, false));
        });
}

/// Open a `.folio` file chosen in the system's open dialog **for review only**: verified,
/// read-only, nothing added to the library (ADR-0055). Sealed files ask for the password as
/// when bringing one in.
#[tauri::command]
fn review_package_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Review a Folio project file (read-only)")
        .add_filter("Folio project", &[domain::archive::EXTENSION])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || bring_in(&handle, path, None, true));
        });
}

/// Events of the class review (ADR-0071): progress after each submission read
/// (`{ running, done, total }`), and the result of matching a folder of submitted files
/// (`{ ok, files, matched }` or `{ ok: false, summary }`). File names only, never folders.
pub const CLASS_PROGRESS: &str = "class://progress";
pub const CLASS_SUBMITTED: &str = "class://submitted";

/// "Review several…": the system's folder dialog; every `.folio` file in the chosen folder is
/// read in the background (each verified, unpacked into its own temporary copy, read, removed).
/// Nothing is brought into the library and nothing is written back.
#[tauri::command]
fn class_review_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Review several Folio project files (read-only): choose their folder")
        .pick_folder(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            let h = handle.clone();
            let notify: host::InsightNotify = std::sync::Arc::new(move |v| {
                let _ = h.emit(CLASS_PROGRESS, v);
            });
            let said = match host.class_review_start(&path, notify) {
                Ok(v) => v,
                Err(e) => json!({ "running": false, "done": 0, "total": 0, "summary": e.summary }),
            };
            let _ = handle.emit(CLASS_PROGRESS, said);
        });
}

/// Stop reading the class's folder (the rows read so far stay).
#[tauri::command]
fn class_review_cancel(app: tauri::AppHandle) {
    if let Some(host) = app.try_state::<CoreHost>() {
        host.class_review_cancel();
    }
}

/// Close the class list.
#[tauri::command]
fn class_review_close(app: tauri::AppHandle) {
    if let Some(host) = app.try_state::<CoreHost>() {
        host.class_review_clear();
    }
}

/// The folder of files the students submitted (the system's dialog): each is hashed and matched
/// to the recorded exports of the submissions in the class list.
#[tauri::command]
fn class_submitted_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Choose the folder of submitted papers to match")
        .pick_folder(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.class_review_submitted(&path) {
                    Ok(v) => json!({ "ok": true, "files": v["files"], "matched": v["matched"] }),
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                };
                let _ = handle.emit(CLASS_SUBMITTED, said);
            });
        });
}

/// Open one submission of the class list for review (read-only, as "Review a .folio file").
#[tauri::command]
fn class_review_open(app: tauri::AppHandle, index: u32) {
    let Some(host) = app.try_state::<CoreHost>() else {
        return;
    };
    match host.class_review_path(index) {
        Ok(path) => {
            let handle = app.clone();
            std::thread::spawn(move || bring_in(&handle, path, None, true));
        }
        Err(e) => {
            let _ = app.emit(
                PACKAGE_IMPORTED,
                json!({ "ok": false, "summary": e.summary, "review": true }),
            );
        }
    }
}

/// The password for the sealed file picked last. Wrong: the window is asked again.
#[tauri::command]
fn import_package_unlock(app: tauri::AppHandle, token: String, password: String) {
    let password = zeroize::Zeroizing::new(password);
    let pending = app.try_state::<PendingPackage>().and_then(|p| {
        p.0.lock().ok().and_then(|g| {
            g.as_ref()
                .filter(|(t, _, _)| *t == token)
                .map(|(_, p, r)| (p.clone(), *r))
        })
    });
    let Some((path, review)) = pending else {
        let _ = app.emit(
            PACKAGE_IMPORTED,
            json!({ "ok": false, "summary": "Pick the file again. Nothing was changed." }),
        );
        return;
    };
    let handle = app.clone();
    std::thread::spawn(move || bring_in(&handle, path, Some(password.as_str()), review));
}

/// Forget a sealed file that was waiting for its password.
#[tauri::command]
fn import_package_cancel(app: tauri::AppHandle) {
    if let Some(p) = app.try_state::<PendingPackage>() {
        if let Ok(mut g) = p.0.lock() {
            g.take();
        }
    }
}

/// Events the window hears about group hand-offs (ADR-0059).
pub const HANDOFF_PASSED: &str = "handoff://passed";
pub const HANDOFF_INSPECTED: &str = "handoff://inspected";
pub const HANDOFF_RECEIVED: &str = "handoff://received";

/// A hand-off file picked in the open dialog that needs a password. Only a token goes to the window.
#[derive(Default)]
struct PendingHandoffFile(std::sync::Mutex<Option<(String, std::path::PathBuf)>>);

/// Pass the open project to a group member: the student's note and the member (or a name for
/// someone new) come from the window; the file's place from the system's save dialog. The
/// hand-off is signed with this computer's key in the core; an optional password seals the file.
#[tauri::command]
fn handoff_pass_dialog(
    app: tauri::AppHandle,
    project_id: String,
    to_person: Option<String>,
    to_name: String,
    note: String,
    password: Option<String>,
) {
    use tauri_plugin_dialog::DialogExt;
    let password = password.filter(|p| !p.is_empty()).map(zeroize::Zeroizing::new);
    let (Ok(id), Ok(to)) = (
        project_id.parse::<csm::Id<csm::kinds::Project>>(),
        to_person
            .filter(|t| !t.is_empty())
            .map(|t| t.parse::<csm::Id<csm::kinds::Person>>())
            .transpose(),
    ) else {
        let _ = app.emit(
            HANDOFF_PASSED,
            json!({ "ok": false, "summary": "Which project, and for whom?" }),
        );
        return;
    };
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Pass this project to a group member")
        .set_file_name("project for the group.folio")
        .add_filter("Folio project", &[domain::archive::EXTENSION])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.pass_handoff(
                    id,
                    &path,
                    to,
                    &to_name,
                    &note,
                    password.as_deref().map(String::as_str),
                ) {
                    Ok((passed, events)) => {
                        emit_all(&handle, events);
                        json!({ "ok": true, "passed": passed })
                    }
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                };
                let _ = handle.emit(HANDOFF_PASSED, said);
            });
        });
}

fn inspect_handoff_file(handle: &tauri::AppHandle, path: std::path::PathBuf, password: Option<&str>) {
    let Some(host) = handle.try_state::<CoreHost>() else {
        return;
    };
    let said = match host.inspect_handoff(&path, password) {
        Ok(inspection) => {
            if let Some(p) = handle.try_state::<PendingHandoffFile>() {
                if let Ok(mut g) = p.0.lock() {
                    g.take();
                }
            }
            json!({ "ok": true, "inspection": inspection })
        }
        Err(e) => {
            let mut v = package_failure(&e);
            if v["password"].is_string() {
                let token = csm::Id::<csm::kinds::Project>::new().to_string();
                if let Some(p) = handle.try_state::<PendingHandoffFile>() {
                    if let Ok(mut g) = p.0.lock() {
                        *g = Some((token.clone(), path.clone()));
                    }
                }
                v["token"] = json!(token);
                v["file_name"] = json!(file_label(&path));
            }
            v
        }
    };
    let _ = handle.emit(HANDOFF_INSPECTED, said);
}

/// Receive a project a group member passed on: pick the file, and see who held it and what
/// changed before deciding (nothing is added until then).
#[tauri::command]
fn handoff_receive_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Receive a project from a group member")
        .add_filter("Folio project", &[domain::archive::EXTENSION])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || inspect_handoff_file(&handle, path, None));
        });
}

/// The password for the sealed hand-off file picked last.
#[tauri::command]
fn handoff_receive_unlock(app: tauri::AppHandle, token: String, password: String) {
    let password = zeroize::Zeroizing::new(password);
    let path = app.try_state::<PendingHandoffFile>().and_then(|p| {
        p.0.lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|(t, _)| *t == token).map(|(_, p)| p.clone()))
    });
    let Some(path) = path else {
        let _ = app.emit(
            HANDOFF_INSPECTED,
            json!({ "ok": false, "summary": "Pick the file again. Nothing was changed." }),
        );
        return;
    };
    let handle = app.clone();
    std::thread::spawn(move || inspect_handoff_file(&handle, path, Some(password.as_str())));
}

/// The student's decision on the inspected file: continue from it, or open it as a separate copy.
#[tauri::command]
fn handoff_decide(app: tauri::AppHandle, token: String, separate: bool) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let Some(host) = handle.try_state::<CoreHost>() else {
            return;
        };
        let said = match host.accept_handoff(&token, separate) {
            Ok((result, events)) => {
                emit_all(&handle, events);
                json!({ "ok": true, "separate": separate, "result": result })
            }
            Err(e) => json!({ "ok": false, "summary": e.summary }),
        };
        let _ = handle.emit(HANDOFF_RECEIVED, said);
    });
}

fn blocking_failed() -> ErrorEnvelope {
    ErrorEnvelope::new(
        csm::ErrorCode::InternalInvariant,
        "Folio could not finish that. Nothing was changed.",
        "group",
    )
}

/// Make a new key for this computer's person (ADR-0060): the old one is kept to sign the change.
#[tauri::command]
async fn person_new_key(app: tauri::AppHandle) -> Result<Value, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || {
        let (me, events) = app.state::<CoreHost>().new_key()?;
        emit_all(&app, events);
        serde_json::to_value(me).map_err(|_| blocking_failed())
    })
    .await
    .map_err(|_| blocking_failed())?
}

/// Record that this computer's person continues a member whose key was lost (signed with this
/// computer's key; shown as not confirmed until another member confirms it in person).
#[tauri::command]
async fn member_replace_key(app: tauri::AppHandle, person_id: String) -> Result<Value, ErrorEnvelope> {
    let member: csm::Id<csm::kinds::Person> = person_id
        .parse()
        .map_err(|_| ErrorEnvelope::new(csm::ErrorCode::ValidationPayload, "Which member?", "group"))?;
    tauri::async_runtime::spawn_blocking(move || {
        let (r, events) = app.state::<CoreHost>().replace_lost_key(member)?;
        emit_all(&app, events);
        Ok(r)
    })
    .await
    .map_err(|_| blocking_failed())?
}

/// One Group dialog action (ADR-0069): add an instructor from their key card, continue a member
/// under a new key with a visible break, or sign a confirmation of a replaced key as text.
#[tauri::command]
async fn group_act(app: tauri::AppHandle, action: String, args: Value) -> Result<Value, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || {
        let (r, events) = app.state::<CoreHost>().group_act(&action, &args)?;
        emit_all(&app, events);
        Ok(r)
    })
    .await
    .map_err(|_| blocking_failed())?
}

/// What combining the inspected hand-off file with this copy would do (nothing changes yet).
#[tauri::command]
async fn handoff_merge_plan(app: tauri::AppHandle, token: String) -> Result<csm::MergePlan, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || app.state::<CoreHost>().merge_plan(&token))
        .await
        .map_err(|_| blocking_failed())?
}

/// Combine the inspected hand-off file with this copy, with the student's decision for every
/// passage and item changed in both.
#[tauri::command]
async fn handoff_merge(
    app: tauri::AppHandle,
    token: String,
    decisions: Vec<csm::MergeDecision>,
) -> Result<Value, ErrorEnvelope> {
    tauri::async_runtime::spawn_blocking(move || {
        let (r, events) = app.state::<CoreHost>().merge_decide(&token, decisions)?;
        emit_all(&app, events);
        Ok(r)
    })
    .await
    .map_err(|_| blocking_failed())?
}

/// Forget an inspected hand-off file (its unpacked copy is removed).
#[tauri::command]
fn handoff_cancel(app: tauri::AppHandle) {
    if let Some(host) = app.try_state::<CoreHost>() {
        host.cancel_handoff();
    }
    if let Some(p) = app.try_state::<PendingHandoffFile>() {
        if let Ok(mut g) = p.0.lock() {
            g.take();
        }
    }
}

/// Make a backup of a project now (into Folio's own backups folder).
#[tauri::command]
fn back_up_now(app: tauri::AppHandle, project_id: String) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let Some(host) = handle.try_state::<CoreHost>() else {
            return;
        };
        let said = match project_id.parse() {
            Ok(id) => match host.back_up_now(&host.user_session(), id) {
                Ok((entry, events)) => {
                    emit_all(&handle, events);
                    json!({ "ok": true, "action": "backup", "backup": entry })
                }
                Err(e) => json!({ "ok": false, "action": "backup", "summary": e.summary }),
            },
            Err(_) => json!({ "ok": false, "action": "backup", "summary": "Which project?" }),
        };
        let _ = handle.emit(BACKUP_DONE, said);
    });
}

/// Restore a backup (by its file name in Folio's backups folder) as a new project.
#[tauri::command]
fn restore_backup(app: tauri::AppHandle, project_id: String, file: String) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let Some(host) = handle.try_state::<CoreHost>() else {
            return;
        };
        let said = match project_id.parse() {
            Ok(id) => match host.restore_backup(id, &file) {
                Ok((result, events)) => {
                    emit_all(&handle, events);
                    json!({ "ok": true, "action": "restore", "project": result["project"] })
                }
                Err(e) => json!({ "ok": false, "action": "restore", "summary": e.summary }),
            },
            Err(_) => json!({ "ok": false, "action": "restore", "summary": "Which project?" }),
        };
        let _ = handle.emit(BACKUP_DONE, said);
    });
}

/// Event the window hears after a paper export: `{ ok: true, file_name, bytes, format }` or
/// `{ ok: false, summary }`. Carries the file's name only, never its folder.
pub const DOCUMENT_EXPORTED: &str = "document://exported";

/// Opens the system's save dialog and writes a paper as DOCX, PDF, HTML, Markdown or plain text
/// where the user chose. The window names the document and the format, never a path. If the
/// editor has not created the document yet, says "No document yet" without opening a dialog.
#[tauri::command]
fn export_document_dialog(
    app: tauri::AppHandle,
    host: tauri::State<'_, CoreHost>,
    document_id: String,
    format: String,
    lang: Option<String>,
    comments: Option<String>,
) -> Result<(), String> {
    use tauri_plugin_dialog::DialogExt;
    // With the paper's comments (ADR-0066), coloured by "author" or "kind"; otherwise clean.
    let comments = comments.filter(|c| c == "author" || c == "kind");
    // The language of Folio's own words in an instructor report (ADR-0063); the paper never changes.
    let lang = csm::ReportLang::from_tag(lang.as_deref().unwrap_or("en"));
    // "instructor": the instructor report, one PDF (paper, citation check, AI use, process).
    let instructor = format == "instructor";
    let Some(fmt) = (if instructor {
        Some(export::Format::Pdf)
    } else {
        export::Format::parse(&format)
    }) else {
        return Err("Folio cannot export to that format.".into());
    };
    // Check there is something to export before asking where to put it.
    let (name, _) = if instructor {
        host.export_instructor_report_in(&document_id, lang)
    } else {
        host.export_document_with(&document_id, fmt, comments.as_deref())
    }
    .map_err(|e| e.summary)?;
    let name = if instructor {
        format!("{name} - instructor report")
    } else {
        name
    };
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe = if safe.trim().is_empty() {
        "Paper".to_string()
    } else {
        safe.trim().to_string()
    };
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title(if instructor { "Save the instructor report" } else { "Export your paper" })
        .set_file_name(format!("{safe}.{}", fmt.extension()))
        .add_filter(fmt.label(), &[fmt.extension()])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let written = if instructor {
                host.export_instructor_report_to_in(&document_id, &path, lang)
            } else {
                host.export_document_to_with(&document_id, fmt, &path, comments.as_deref())
            };
            let said = match written {
                Ok(bytes) => {
                    json!({ "ok": true, "file_name": file_name, "bytes": bytes, "format": if instructor { "instructor" } else { fmt.extension() } })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            // The export is in the record (`document.exported`): its event goes to the window.
            emit_all(&handle, host.drain());
            let _ = handle.emit(DOCUMENT_EXPORTED, said);
        });
    Ok(())
}

/// Event the window listens on for model runtime state (`RuntimeStatus`).
pub const RUNTIME_EVENT: &str = "runtime://status";

/// Opens the native file picker for a GGUF model; the chosen path goes straight to the core.
#[tauri::command]
fn add_model_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Add a model (GGUF file)")
        .add_filter("GGUF model", &["gguf"])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let _ = adopt_and_register(&handle, &path);
            });
        });
}

/// Copy a chosen or dropped model into the models folder (reporting progress to the window as
/// `model://copy`), then register the copy. Returns the registered model's id.
fn adopt_and_register(app: &tauri::AppHandle, path: &std::path::Path) -> Option<String> {
    let host = app.try_state::<CoreHost>()?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    let mut report = |done: u64, total: u64| {
        if last.elapsed() >= std::time::Duration::from_millis(250) || done == total {
            last = std::time::Instant::now();
            let _ = app.emit(
                "model://copy",
                json!({ "name": name, "done": done, "total": total }),
            );
        }
    };
    let refused = |e: csm::ErrorEnvelope| {
        let _ = app.emit("model://copy", json!({ "name": name, "finished": true }));
        if let Err(err) = app.emit("model://refused", &e) {
            tracing::warn!(error = %err, "could not report a refused model");
        }
        None
    };
    let dest = match host.adopt_model_file(path, &mut report) {
        Ok(d) => d,
        Err(e) => return refused(e),
    };
    let _ = app.emit("model://copy", json!({ "name": name, "finished": true }));
    match host.register_model_path(&dest) {
        Ok((r, events)) => {
            emit_all(app, events);
            r["id"].as_str().map(str::to_string)
        }
        Err(e) => refused(e),
    }
}

/// Open Folio's models folder in the system file manager. The path is Folio's own; the
/// window cannot choose what is opened.
#[tauri::command]
fn open_models_folder(host: tauri::State<'_, CoreHost>) -> Result<(), String> {
    let dir = host.models_folder();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let opener = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open the folder: {e}"))
}

/// Event the window listens on while a reference pack is checked and installed:
/// `{ name, state: "checking" | "installed" | "refused", summary? }` (the file name only).
pub const REFERENCE_PACK: &str = "reference://pack";

/// Choose a dictionary pack (`.folio-dict`) or an encyclopedia (`.zim`) in the native file
/// picker; Folio verifies it off the window's thread and records it. The path never comes from
/// the window.
#[tauri::command]
fn pick_reference_pack(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Install a reference pack")
        .add_filter("Folio dictionary pack or Kiwix ZIM file", &["folio-dict", "zim"])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let _ = handle.emit(REFERENCE_PACK, json!({ "name": name, "state": "checking" }));
            let h = handle.clone();
            std::thread::spawn(move || {
                let Some(host) = h.try_state::<CoreHost>() else {
                    return;
                };
                match host.install_pack(&path) {
                    Ok((_, events)) => {
                        emit_all(&h, events);
                        let _ = h.emit(REFERENCE_PACK, json!({ "name": name, "state": "installed" }));
                    }
                    Err(e) => {
                        let _ = h.emit(
                            REFERENCE_PACK,
                            json!({ "name": name, "state": "refused", "summary": e.summary }),
                        );
                    }
                }
            });
        });
}

/// Keep a dictionary or encyclopedia entry as a source in the open project (a text copy of
/// what Folio showed, imported like any file). Runs off the window's thread.
#[tauri::command]
async fn reference_cite(app: tauri::AppHandle, entry: Value) -> Result<Value, ErrorEnvelope> {
    let handle = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let host = handle.state::<CoreHost>();
        let cmd = csm::CommandEnvelope::new(host::REFERENCE_CITE, None, json!({ "entry": entry }));
        let (result, events) = host.execute(serde_json::to_value(&cmd).unwrap_or_default())?;
        emit_all(&handle, events);
        Ok(result)
    })
    .await
    .map_err(|_| {
        ErrorEnvelope::new(
            csm::ErrorCode::InternalInvariant,
            "Keeping the entry stopped.",
            "reference",
        )
    })?
}

/// Choose a label picture for a model in the native file picker.
#[tauri::command]
fn pick_label_image(app: tauri::AppHandle, model_id: String) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Choose a label picture")
        .add_filter("Picture (PNG, JPEG, WebP)", &["png", "jpg", "jpeg", "webp"])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            match host.set_label_image(&model_id, &path) {
                Ok((_, events)) => emit_all(&handle, events),
                Err(e) => {
                    let _ = handle.emit("model://refused", &e);
                }
            }
        });
}

/// Opens the native file picker for a vision model's projector (mmproj GGUF) and pairs it with
/// a registered model (Glass Screen). The path never comes from the window.
#[tauri::command]
fn pick_projector_dialog(app: tauri::AppHandle, model_id: String) {
    use tauri_plugin_dialog::DialogExt;
    let Ok(model) = model_id.parse::<csm::Id<csm::kinds::ModelProfile>>() else {
        return;
    };
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Choose the vision projector (mmproj GGUF) for this model")
        .add_filter("Vision projector (GGUF)", &["gguf"])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            let Some(host) = handle.try_state::<CoreHost>() else {
                return;
            };
            match host.set_projector_path(model, &path) {
                Ok((_, events)) => emit_all(&handle, events),
                Err(e) => {
                    let _ = handle.emit("model://refused", &e);
                }
            }
        });
}

/// GGUF files dropped on the window are models: copy them into the models folder and register
/// them (trusted path, from Rust), then tell the window which, so Model Center can put a single
/// dropped model in the bay.
fn register_dropped_models(app: &tauri::AppHandle, paths: Vec<std::path::PathBuf>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let ids: Vec<String> = paths.iter().filter_map(|p| adopt_and_register(&app, p)).collect();
        let _ = app.emit("model://dropped", json!({ "ids": ids }));
    });
}

/// Hand files to the core (trusted path: dialog or drop) and tell the window what happened.
fn import(app: &tauri::AppHandle, paths: Vec<std::path::PathBuf>) {
    let Some(host) = app.try_state::<CoreHost>() else {
        return;
    };
    match host.import_paths(paths) {
        Ok((_, events)) => emit_all(app, events),
        Err(e) => {
            if let Err(err) = app.emit("import://refused", &e) {
                tracing::warn!(error = %err, "could not report a refused import");
            }
        }
    }
}

pub(crate) fn emit_all(app: &tauri::AppHandle, events: Vec<csm::EventDelivery>) {
    for d in events {
        if let Err(e) = app.emit(CORE_EVENT, &d) {
            tracing::warn!(error = %e, "could not emit core event");
        }
    }
}

#[tauri::command]
fn app_ready(app: tauri::AppHandle) -> Value {
    if let Some(w) = app.get_webview_window("main") {
        if let Err(e) = w.show().and_then(|_| w.set_focus()) {
            tracing::warn!(error = %e, "could not show the main window");
        }
    }
    json!({ "smoke": app.try_state::<SmokeMode>().is_some() })
}

/// Self-test only: import a fixture the shell wrote itself, through the trusted import path.
#[tauri::command]
fn smoke_import_fixture(app: tauri::AppHandle) -> Result<(), String> {
    let Some(smoke) = app.try_state::<SmokeMode>() else {
        return Err("not in self-test mode".into());
    };
    let fixture = smoke.data_root.join("fixture").join("field-notes.md");
    std::fs::create_dir_all(fixture.parent().ok_or("fixture")?).map_err(|e| e.to_string())?;
    std::fs::write(
        &fixture,
        "# Field notes\n\nSamples were taken at dawn.\n\nThe river sediment showed layered deposits, ünïcode ✓.\n",
    )
    .map_err(|e| e.to_string())?;
    let pdf = smoke.data_root.join("fixture").join("permit.pdf");
    std::fs::write(
        &pdf,
        extractor::sample_pdf(&[
            &["Sampling permit, page one."],
            &["Conditions: the permit allows coring at three stations."],
        ]),
    )
    .map_err(|e| e.to_string())?;
    import(&app, vec![fixture, pdf]);
    Ok(())
}

/// Journeys only: import files by name from `<journey folder>/fixtures`, through the same trusted
/// import path a dialog or a drop uses. Names are plain file names; nothing outside that folder.
#[tauri::command]
fn journey_import(app: tauri::AppHandle, names: Vec<String>) -> Result<(), String> {
    let Some(j) = app.try_state::<JourneyMode>() else {
        return Err("not in journey mode".into());
    };
    let paths = fixture_paths(&j.data_root, &names)?;
    import(&app, paths);
    Ok(())
}

/// `<root>/fixtures/<name>` for each plain file name; anything with a path in it is refused.
pub fn fixture_paths(root: &std::path::Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    names
        .iter()
        .map(|n| {
            let plain = !n.is_empty()
                && std::path::Path::new(n).file_name().and_then(|f| f.to_str()) == Some(n.as_str())
                && !n.contains(['/', '\\', ':']);
            if plain {
                Ok(root.join("fixtures").join(n))
            } else {
                Err(format!("not a plain file name: {n}"))
            }
        })
        .collect()
}

/// The UI's half of the self-test. The core re-checks what the UI claims before passing.
#[tauri::command]
fn smoke_report(app: tauri::AppHandle, host: tauri::State<'_, CoreHost>, ui: Value) -> Result<(), String> {
    let Some(smoke) = app.try_state::<SmokeMode>() else {
        return Err("not in self-test mode".into());
    };
    let core_view = host
        .query("settings.appearance", &Value::Null)
        .map_err(|e| e.summary)?;
    let ui_ok = ui["ok"].as_bool() == Some(true);
    let agrees =
        ui["after"]["revision"] == core_view["revision"] && ui["after"]["theme"] == core_view["theme"];
    // The core's own view of the project lifecycle the UI just ran.
    let projects = host.query("projects.list", &Value::Null).map_err(|e| e.summary)?;
    let deleted = host
        .query("projects.deleted", &Value::Null)
        .map_err(|e| e.summary)?;
    let restored_present = projects.as_array().is_some_and(|l| {
        l.iter()
            .any(|p| p["name"] == "Self-test project" && p["folder_present"] == true)
    });
    let backup_kept = deleted.as_array().is_some_and(|l| l.len() == 1);
    let passed =
        ui_ok && agrees && core_view["revision"].as_u64() == Some(1) && restored_present && backup_kept;
    finish(
        &app,
        &smoke,
        passed,
        json!({
            "ui": ui,
            "core_settings": core_view,
            "core_agrees_with_ui": agrees,
            "core_projects": { "restored_project_present": restored_present, "backup_kept": backup_kept },
        }),
    );
    Ok(())
}

fn finish(app: &tauri::AppHandle, smoke: &SmokeMode, passed: bool, detail: Value) {
    if smoke.finished.swap(true, Ordering::SeqCst) {
        return;
    }
    write_report(&smoke.report, passed, detail);
    app.exit(if passed { 0 } else { 1 });
}

fn write_report(path: &PathBuf, passed: bool, detail: Value) {
    let report = json!({
        "passed": passed,
        "platform": std::env::consts::OS,
        "webview_version": tauri::webview_version().ok(),
        "detail": detail,
    });
    let text = serde_json::to_string_pretty(&report).unwrap_or_default();
    if let Err(e) = std::fs::write(path, text) {
        eprintln!("could not write self-test report: {e}");
    }
}

/// The app's context. In journey mode (`--journeys <dir> --debug-port <n>`) the window's WebView2
/// gets its own data folder inside the journey folder and opens its debugging port on loopback,
/// so the end-to-end journeys can drive it. Never in normal use.
fn context(journey_root: Option<&std::path::Path>) -> tauri::Context<tauri::Wry> {
    let mut ctx = tauri::generate_context!();
    let port = arg_value("--debug-port").and_then(|p| p.to_str()?.parse::<u16>().ok());
    if let (Some(root), Some(port)) = (journey_root, port) {
        for w in &mut ctx.config_mut().app.windows {
            // Wry's own defaults, which giving any arguments replaces, plus the debugging port.
            w.additional_browser_args = Some(format!(
                "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --remote-debugging-port={port}"
            ));
            w.data_directory = Some(root.join("webview"));
        }
    }
    ctx
}

fn parse_smoke_args() -> Option<PathBuf> {
    arg_value("--smoke-test")
}

fn arg_value(flag: &str) -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == flag {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

fn init_logging(dirs: &DataDirs) {
    match obs::RotatingFile::open(&dirs.logs, "folio", 10 * 1024 * 1024, 10) {
        Ok(file) => {
            if tracing::subscriber::set_global_default(obs::subscriber(file)).is_err() {
                eprintln!("logging was already initialised");
            }
        }
        Err(e) => eprintln!("could not open the log file; continuing without logs: {e}"),
    }
}

/// Start Folio.
pub fn run() {
    let smoke_report_path = parse_smoke_args();
    let journey_root = arg_value("--journeys");
    let ctx = context(journey_root.as_deref());
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            execute_command,
            query,
            import_dialog,
            add_model_dialog,
            export_source_json_dialog,
            export_sources_dialog,
            export_document_dialog,
            export_package_dialog,
            import_package_dialog,
            review_package_dialog,
            document_pages,
            import_package_unlock,
            import_package_cancel,
            back_up_now,
            restore_backup,
            identify_file_dialog,
            check_submitted_file_dialog,
            open_models_folder,
            pick_label_image,
            pick_projector_dialog,
            smoke_import_fixture,
            journey_import,
            capture_set_enabled,
            capture_pairing_code,
            app_ready,
            smoke_report,
            assistant_ask,
            test_model_role,
            code_run,
            choose_lake_project,
            writing_check,
            pick_reference_pack,
            reference_cite,
            handoff_pass_dialog,
            handoff_receive_dialog,
            handoff_receive_unlock,
            handoff_decide,
            handoff_cancel,
            person_new_key,
            member_replace_key,
            handoff_merge_plan,
            handoff_merge,
            feedback_export_dialog,
            feedback_pdf_dialog,
            feedback_open_dialog,
            insert_picture_dialog,
            feedback_open_unlock,
            feedback_open_cancel,
            class_review_dialog,
            class_review_cancel,
            class_review_close,
            class_submitted_dialog,
            class_review_open,
            group_act
        ])
        .on_window_event(|window, event| {
            // Files dropped on the window go to the core from here; the window only learns that
            // a drop is happening (for feedback), never the paths.
            if let tauri::WindowEvent::DragDrop(drop) = event {
                let app = window.app_handle();
                match drop {
                    tauri::DragDropEvent::Enter { paths, .. } => {
                        let _ = app.emit(DROP_HOVER, json!({ "active": true, "count": paths.len() }));
                    }
                    tauri::DragDropEvent::Leave => {
                        let _ = app.emit(DROP_HOVER, json!({ "active": false }));
                    }
                    tauri::DragDropEvent::Drop { paths, .. } => {
                        let _ = app.emit(DROP_HOVER, json!({ "active": false }));
                        let all_models = !paths.is_empty()
                            && paths
                                .iter()
                                .all(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf")));
                        if all_models {
                            register_dropped_models(app, paths.clone());
                        } else {
                            import(app, paths.clone());
                        }
                    }
                    _ => {}
                }
            }
        })
        .setup(move |app| {
            // Load the writing checker's dictionary and grammar models in the background.
            let _ = std::thread::Builder::new()
                .name("writing-warm".into())
                .spawn(prose::Checker::warm);
            // And the built-in dictionary and thesaurus (WordNet), read once.
            let _ = std::thread::Builder::new()
                .name("reference-warm".into())
                .spawn(reference::wordnet::warm);
            // The self-test never touches the user's real data.
            let root = match &smoke_report_path {
                Some(report) => {
                    let root = std::env::temp_dir().join(format!("folio-smoke-{}", std::process::id()));
                    let _ = std::fs::remove_dir_all(&root);
                    app.manage(SmokeMode {
                        report: report.clone(),
                        data_root: root.clone(),
                        finished: AtomicBool::new(false),
                    });
                    root
                }
                None => match &journey_root {
                    Some(dir) => {
                        app.manage(JourneyMode {
                            data_root: dir.clone(),
                        });
                        dir.clone()
                    }
                    None => app.path().app_data_dir()?,
                },
            };
            let dirs = DataDirs::under(&root);
            std::fs::create_dir_all(&dirs.logs)?;
            init_logging(&dirs);
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "Folio starting");
            let llama_dir = models::locate_server(app.path().resource_dir().ok().as_deref());
            let manifest = models::built_manifest();
            if llama_dir.is_none() || manifest.is_none() {
                tracing::warn!("the local model server is not part of this build");
            }
            let rt = models::ModelRuntime::new(llama_dir, manifest, dirs.logs.clone());
            let handle = app.handle().clone();
            rt.set_sink(std::sync::Arc::new(move |s: &csm::RuntimeStatus| {
                if let Err(e) = handle.emit(RUNTIME_EVENT, s) {
                    tracing::warn!(error = %e, "could not emit runtime status");
                }
            }));
            let host = CoreHost::open(&dirs)
                .map_err(|e| {
                    tracing::error!(error = %e, "could not open the app database");
                    Box::new(e) as Box<dyn std::error::Error>
                })?
                .with_runtime(rt);
            // Journeys: a slower model, so a run can be paused or redirected part-way.
            app.manage(host);
            app.manage(PendingPackage::default());
            app.manage(PendingHandoffFile::default());
            app.manage(feedback_dialogs::PendingFeedback::default());
            // Background work: recover interrupted tasks, then start the scheduler. Every change
            // it makes is delivered to the window as it happens.
            let handle = app.handle().clone();
            let notify: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(move || {
                if let Some(h) = handle.try_state::<CoreHost>() {
                    emit_all(&handle, h.drain());
                }
            });
            let pdfium = extract::locate_pdfium(app.path().resource_dir().ok().as_deref());
            host::set_pdfium(pdfium.clone());
            if let Err(why) = &pdfium {
                tracing::warn!(reason = %why, "PDF text extraction is unavailable");
            }
            match app.state::<CoreHost>().start_background_with(
                notify,
                extract::process_extractor(pdfium.clone()),
                Some(extract::process_detector(pdfium)),
            ) {
                Ok(0) => {}
                Ok(n) => tracing::warn!(
                    interrupted = n,
                    "tasks left running by the last session were interrupted"
                ),
                Err(e) => tracing::error!(error = %e, "background work could not start"),
            }
            // Automatic backups on their own schedule (user settings decide whether and how often).
            let handle = app.handle().clone();
            app.state::<CoreHost>()
                .start_backups(std::sync::Arc::new(move || {
                    if let Some(h) = handle.try_state::<CoreHost>() {
                        emit_all(&handle, h.run_due_backups());
                    }
                }));

            // Folio Capture listens only if the student turned it on (never in the self-test).
            if smoke_report_path.is_none() && app.state::<CoreHost>().capture_enabled() {
                capture_listen(app.handle(), true);
            }

            if smoke_report_path.is_some() {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(90));
                    if let Some(smoke) = handle.try_state::<SmokeMode>() {
                        finish(
                            &handle,
                            &smoke,
                            false,
                            json!({ "error": "timed out waiting for the UI" }),
                        );
                    }
                });
            }
            Ok(())
        })
        .build(ctx)
        .map(|app| {
            app.run(|handle, event| {
                if let tauri::RunEvent::Exit = event {
                    if let Some(host) = handle.try_state::<CoreHost>() {
                        host.stop_background();
                        host.stop_backups();
                        host.runtime().unload();
                    }
                    if let Some(smoke) = handle.try_state::<SmokeMode>() {
                        let _ = std::fs::remove_dir_all(&smoke.data_root);
                    }
                }
            })
        })
        .unwrap_or_else(|e| {
            eprintln!("Folio could not start: {e}");
            std::process::exit(1);
        });
}

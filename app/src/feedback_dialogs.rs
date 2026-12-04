//! The instructor feedback layer's system dialogs (ADR-0069): saving a signed `.folio-feedback`
//! file and the feedback PDF (the instructor), and opening a feedback file into a project (the
//! student; a sealed file asks for its password with a token, as `.folio` packages do). Paths
//! come from the system's dialogs only; the window learns file names.

use serde_json::{json, Value};
use tauri::{Emitter, Manager};

use crate::host::CoreHost;
use domain::feedback::file;

/// A feedback file or PDF was saved (or not): `{ ok, kind: "file"|"pdf", file_name, … }`.
pub const FEEDBACK_SAVED: &str = "feedback://saved";
/// A feedback file was opened into the project (or not; `password: needed|wrong` with a token).
pub const FEEDBACK_IMPORTED: &str = "feedback://imported";

/// A sealed feedback file waiting for its password: (token, path).
#[derive(Default)]
pub struct PendingFeedback(std::sync::Mutex<Option<(String, std::path::PathBuf)>>);

fn label(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn safe(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let s = s.trim().to_string();
    if s.is_empty() {
        "feedback".into()
    } else {
        s
    }
}

fn failure(e: &csm::ErrorEnvelope) -> Value {
    let password = e
        .field_errors
        .iter()
        .find(|f| f.field == "password")
        .map(|f| f.message.clone());
    json!({ "ok": false, "summary": e.summary, "password": password })
}

/// Save the feedback on the submission under review as a signed `.folio-feedback` file (sealed
/// when a password is given; the password is dropped after use).
#[tauri::command]
pub fn feedback_export_dialog(app: tauri::AppHandle, password: Option<String>) {
    use tauri_plugin_dialog::DialogExt;
    let password = password.filter(|p| !p.is_empty()).map(zeroize::Zeroizing::new);
    let Some(host) = app.try_state::<CoreHost>() else {
        return;
    };
    let title = host
        .query("feedback.current", &Value::Null)
        .ok()
        .and_then(|v| v["submission"]["title"].as_str().map(str::to_string))
        .unwrap_or_default();
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Save the feedback for the student")
        .set_file_name(format!("{} - feedback.{}", safe(&title), file::EXTENSION))
        .add_filter("Folio feedback", &[file::EXTENSION])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.export_feedback_to(&path, password.as_deref().map(String::as_str)) {
                    Ok((w, events)) => {
                        crate::emit_all(&handle, events);
                        json!({ "ok": true, "kind": "file", "file_name": w.file_name, "sha256": w.sha256, "sealed": w.sealed, "instructor_fingerprint": w.instructor_fingerprint })
                    }
                    Err(e) => failure(&e),
                };
                let _ = handle.emit(FEEDBACK_SAVED, said);
            });
        });
}

/// Save the feedback PDF for the grade book.
#[tauri::command]
pub fn feedback_pdf_dialog(app: tauri::AppHandle, document_id: String, lang: Option<String>) {
    use tauri_plugin_dialog::DialogExt;
    let lang = csm::ReportLang::from_tag(lang.as_deref().unwrap_or("en"));
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Save the feedback PDF")
        .set_file_name("feedback.pdf")
        .add_filter("PDF", &["pdf"])
        .save_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.export_feedback_pdf_to_in(&document_id, &path, lang) {
                    Ok(bytes) => {
                        json!({ "ok": true, "kind": "pdf", "file_name": label(&path), "bytes": bytes })
                    }
                    Err(e) => failure(&e),
                };
                let _ = handle.emit(FEEDBACK_SAVED, said);
            });
        });
}

fn bring_in(handle: &tauri::AppHandle, path: std::path::PathBuf, password: Option<&str>) {
    let Some(host) = handle.try_state::<CoreHost>() else {
        return;
    };
    let said = match host.import_feedback(&path, password) {
        Ok((result, events)) => {
            crate::emit_all(handle, events);
            if let Some(p) = handle.try_state::<PendingFeedback>() {
                if let Ok(mut g) = p.0.lock() {
                    g.take();
                }
            }
            json!({ "ok": true, "file_name": label(&path), "import": result })
        }
        Err(e) => {
            let mut v = failure(&e);
            if v["password"].is_string() {
                let token = csm::Id::<csm::kinds::FeedbackImport>::new().to_string();
                if let Some(p) = handle.try_state::<PendingFeedback>() {
                    if let Ok(mut g) = p.0.lock() {
                        *g = Some((token.clone(), path.clone()));
                    }
                }
                v["token"] = json!(token);
                v["file_name"] = json!(label(&path));
            }
            v
        }
    };
    let _ = handle.emit(FEEDBACK_IMPORTED, said);
}

/// Open a `.folio-feedback` file into the open project (the student).
#[tauri::command]
pub fn feedback_open_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Open feedback from your instructor")
        .add_filter("Folio feedback", &[file::EXTENSION])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                return;
            };
            std::thread::spawn(move || bring_in(&handle, path, None));
        });
}

/// The password for the sealed feedback file picked last.
#[tauri::command]
pub fn feedback_open_unlock(app: tauri::AppHandle, token: String, password: String) {
    let password = zeroize::Zeroizing::new(password);
    let pending = app.try_state::<PendingFeedback>().and_then(|p| {
        p.0.lock()
            .ok()
            .and_then(|g| g.as_ref().filter(|(t, _)| *t == token).map(|(_, p)| p.clone()))
    });
    let Some(path) = pending else {
        let _ = app.emit(
            FEEDBACK_IMPORTED,
            json!({ "ok": false, "summary": "Pick the file again. Nothing was changed." }),
        );
        return;
    };
    let handle = app.clone();
    std::thread::spawn(move || bring_in(&handle, path, Some(password.as_str())));
}

/// Forget a sealed feedback file that was waiting for its password.
#[tauri::command]
pub fn feedback_open_cancel(app: tauri::AppHandle) {
    if let Some(p) = app.try_state::<PendingFeedback>() {
        if let Ok(mut g) = p.0.lock() {
            g.take();
        }
    }
}

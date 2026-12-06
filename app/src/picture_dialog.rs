//! Insert › Picture › From a file (ADR-0074): the system's open dialog, for pictures only. The
//! chosen file goes straight to the core's trusted import (never through the window); when the
//! import has finished the window hears `paper://picture` with the file it became, and places it
//! in the paper as a figure (the student confirms the title, alt text and credit first).

use serde_json::json;
use tauri::{Emitter, Manager};

use crate::host::CoreHost;

/// `{ ok: true, asset }` (an `AssetSummary`), `{ ok: false, summary }`, or
/// `{ ok: false, cancelled: true }` when the dialog was closed without a choice.
pub const PICTURE_IMPORTED: &str = "paper://picture";

#[tauri::command]
pub fn insert_picture_dialog(app: tauri::AppHandle) {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    app.dialog()
        .file()
        .set_title("Insert a picture from a file")
        .add_filter("Pictures", &["png", "jpg", "jpeg", "webp"])
        .pick_file(move |picked| {
            let Some(path) = picked.and_then(|p| p.into_path().ok()) else {
                let _ = handle.emit(PICTURE_IMPORTED, json!({ "ok": false, "cancelled": true }));
                return;
            };
            std::thread::spawn(move || {
                let Some(host) = handle.try_state::<CoreHost>() else {
                    return;
                };
                let said = match host.import_picture(path) {
                    Ok((task, events)) => {
                        crate::emit_all(&handle, events);
                        match host.picture_imported(task) {
                            Ok(asset) => json!({ "ok": true, "asset": asset }),
                            Err(e) => json!({ "ok": false, "summary": e.summary }),
                        }
                    }
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                };
                let _ = handle.emit(PICTURE_IMPORTED, said);
            });
        });
}

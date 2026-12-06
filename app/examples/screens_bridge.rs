//! Screens bridge (development and Linux CI only; never shipped).
//!
//! Runs the real core (the same `CoreHost`, background work, extractor child process and model
//! runtime the desktop app runs) and serves the built UI on 127.0.0.1, so the real UI and core
//! can be driven in a plain browser on machines without WebView2. The page talks to it through
//! `ui/e2e/tauri-shim.js`, which stands in for the Tauri IPC: `POST /invoke` for the four calls the
//! app's commands make, `GET /events?after=n` for the events the app would emit. Folio Capture's
//! switch starts the same loopback receiver the app starts, so the real browser extension can be
//! tested against it (`ui/e2e/capture/extension.mjs`).
//!
//! The glue below mirrors `app/src/lib.rs` line for line where it matters (execute, query,
//! fixture import).
//!
//! Usage: cargo run -p folio --example screens_bridge -- <data folder> <ui dist> <port file>

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

use folio_app::host::{CoreHost, DataDirs};
use folio_app::{capture_server, extract, fixture_paths, models, CORE_EVENT};
use serde_json::{json, Value};

struct Events {
    list: Mutex<Vec<Value>>,
    cv: Condvar,
}

static HOST: OnceLock<Arc<CoreHost>> = OnceLock::new();
static EVENTS: OnceLock<Events> = OnceLock::new();

fn events() -> &'static Events {
    EVENTS.get_or_init(|| Events {
        list: Mutex::new(Vec::new()),
        cv: Condvar::new(),
    })
}

fn emit(event: &str, payload: Value) {
    let e = events();
    let mut l = e.list.lock().expect("events");
    let seq = l.len();
    l.push(json!({ "seq": seq, "event": event, "payload": payload }));
    e.cv.notify_all();
}

fn emit_all(ds: Vec<csm::EventDelivery>) {
    for d in ds {
        emit(CORE_EVENT, serde_json::to_value(&d).unwrap_or(Value::Null));
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some(extract::EXTRACT_ARG) {
        let code = if std::env::args().nth(2).as_deref() == Some(extractor::FILE_ARG) {
            match extractor::stdin_file() {
                Ok(f) => extractor::serve_file(
                    &std::env::args().nth(3).unwrap_or_default(),
                    f,
                    std::io::stdout().lock(),
                ),
                Err(_) => 2,
            }
        } else {
            extractor::serve(std::io::stdin().lock(), std::io::stdout().lock())
        };
        std::process::exit(code);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [root, dist, port_file] = &args[..] else {
        eprintln!("usage: screens_bridge <data folder> <ui dist> <port file>");
        std::process::exit(2);
    };
    let root = PathBuf::from(root);
    let dist = PathBuf::from(dist);
    let dirs = DataDirs::under(&root);
    std::fs::create_dir_all(&dirs.logs).expect("logs");
    let rt = models::ModelRuntime::new(
        models::locate_server(None),
        models::built_manifest(),
        dirs.logs.clone(),
    );
    rt.set_sink(Arc::new(|s: &csm::RuntimeStatus| {
        emit(
            folio_app::RUNTIME_EVENT,
            serde_json::to_value(s).unwrap_or(Value::Null),
        )
    }));
    let host = Arc::new(
        CoreHost::open(&dirs)
            .expect("open the app database")
            .with_runtime(rt),
    );
    let _ = HOST.set(host.clone());
    let notify: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {
        if let Some(h) = HOST.get() {
            emit_all(h.drain());
        }
    });
    host.start_background_with(
        notify,
        extract::process_extractor(extract::locate_pdfium(None)),
        Some(extract::process_detector(extract::locate_pdfium(None))),
    )
    .expect("background");

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().expect("addr").port();
    std::fs::write(port_file, port.to_string()).expect("port file");
    eprintln!("screens bridge on http://127.0.0.1:{port}");
    for stream in listener.incoming().flatten() {
        let dist = dist.clone();
        let root = root.clone();
        std::thread::spawn(move || {
            if let Err(e) = serve(stream, &dist, &root) {
                eprintln!("request failed: {e}");
            }
        });
    }
}

fn serve(mut s: TcpStream, dist: &Path, root: &Path) -> std::io::Result<()> {
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (
        parts.next().unwrap_or(""),
        parts.next().unwrap_or("/").to_string(),
    );
    let mut len = 0usize;
    loop {
        let mut h = String::new();
        r.read_line(&mut h)?;
        if h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                len = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    match (method, path) {
        ("POST", "/invoke") => {
            let req: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let out = match invoke(req["cmd"].as_str().unwrap_or(""), &req["args"], root) {
                Ok(v) => json!({ "ok": v }),
                Err(e) => json!({ "err": e }),
            };
            reply(&mut s, "200 OK", "application/json", out.to_string().as_bytes())
        }
        ("GET", "/events") => {
            let after: usize = query
                .strip_prefix("after=")
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            let e = events();
            let l = e.list.lock().expect("events");
            let (l, _) =
                e.cv.wait_timeout_while(l, Duration::from_secs(20), |l| l.len() <= after)
                    .expect("events");
            let out = Value::Array(l.iter().skip(after).cloned().collect());
            drop(l);
            reply(&mut s, "200 OK", "application/json", out.to_string().as_bytes())
        }
        ("GET", p) => {
            let rel = p.trim_start_matches('/');
            let rel = if rel.is_empty() { "index.html" } else { rel };
            if rel.split('/').any(|c| c == ".." || c.is_empty()) {
                return reply(&mut s, "404 Not Found", "text/plain", b"");
            }
            let file = dist.join(rel);
            match std::fs::read(&file) {
                Ok(b) => reply(&mut s, "200 OK", mime(&file), &b),
                Err(_) => reply(&mut s, "404 Not Found", "text/plain", b""),
            }
        }
        _ => reply(&mut s, "405 Method Not Allowed", "text/plain", b""),
    }
}

/// The app's commands (app/src/lib.rs), minus the native dialogs a script cannot drive.
fn invoke(cmd: &str, args: &Value, root: &Path) -> Result<Value, Value> {
    let host = HOST.get().ok_or(Value::Null)?;
    let env = |e: csm::ErrorEnvelope| serde_json::to_value(e).unwrap_or(Value::Null);
    match cmd {
        "execute_command" => {
            let (result, evs) = host.execute(args["command"].clone()).map_err(env)?;
            emit_all(evs);
            Ok(result)
        }
        "query" => host
            .query(args["name"].as_str().unwrap_or(""), &args["args"])
            .map_err(env),
        "app_ready" => Ok(json!({ "smoke": false })),
        "journey_import" => {
            let names: Vec<String> =
                serde_json::from_value(args["names"].clone()).map_err(|e| json!(e.to_string()))?;
            let paths = fixture_paths(root, &names).map_err(|e| json!(e))?;
            match host.import_paths(paths) {
                Ok((_, evs)) => emit_all(evs),
                Err(e) => emit("import://refused", env(e)),
            }
            Ok(Value::Null)
        }
        // As the app's `assistant_ask`: the answer's pieces go out as `assistant://delta` events
        // while it is written (this request blocks; Stop arrives on another connection).
        "assistant_ask" => {
            let command = args["command"].clone();
            let session_id = command["payload"]["session_id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let (result, evs) = host
                .ask_command(command, &mut |t| {
                    emit(
                        folio_app::ASSIST_DELTA,
                        json!({ "session_id": session_id, "text": t }),
                    )
                })
                .map_err(env)?;
            emit_all(evs);
            Ok(result)
        }
        "test_model_role" => host
            .test_role(args["role"].as_str().unwrap_or(""))
            .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
            .map_err(env),
        // The save dialog cannot be driven by a script: the bridge saves where the student would
        // have picked, `<data folder>/exports/<name>.<ext>`, through the same host call, and tells
        // the window as the app does (`document://exported`).
        "export_document_dialog" => {
            let id = args["documentId"].as_str().unwrap_or("").to_string();
            // "instructor": the instructor report, one PDF (as the app's dialog).
            let instructor = args["format"].as_str() == Some("instructor");
            let lang = csm::ReportLang::from_tag(args["lang"].as_str().unwrap_or("en"));
            let comments = args["comments"]
                .as_str()
                .filter(|c| *c == "author" || *c == "kind");
            let fmt = if instructor {
                export::Format::Pdf
            } else {
                export::Format::parse(args["format"].as_str().unwrap_or(""))
                    .ok_or_else(|| json!("Folio cannot export to that format."))?
            };
            let (name, _) = if instructor {
                host.export_instructor_report_in(&id, lang)
            } else {
                host.export_document_with(&id, fmt, comments)
            }
            .map_err(|e| json!(e.summary))?;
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
            let dir = root.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| json!(e.to_string()))?;
            let file_name = format!("{}.{}", safe.trim(), fmt.extension());
            let path = dir.join(&file_name);
            let written = if instructor {
                host.export_instructor_report_to_in(&id, &path, lang)
            } else {
                host.export_document_to_with(&id, fmt, &path, comments)
            };
            let said = match written {
                Ok(bytes) => {
                    json!({ "ok": true, "file_name": file_name, "bytes": bytes, "format": if instructor { "instructor" } else { fmt.extension() } })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit_all(host.drain());
            emit(folio_app::DOCUMENT_EXPORTED, said);
            Ok(Value::Null)
        }
        // As the app's `code_run`: only `code.run` commands, run and recorded by the host.
        "code_run" => {
            let cmd: csm::CommandEnvelope = serde_json::from_value(args["command"].clone())
                .map_err(|_| json!("The request was not a valid command."))?;
            if cmd.command_type != folio_app::host::CODE_RUN {
                return Err(json!("Only code runs go here."));
            }
            let (result, evs) = host.run_code(&cmd, None).map_err(env)?;
            emit_all(evs);
            Ok(result)
        }
        // As the app's `writing_check`.
        "document_pages" => host
            .document_pages(
                args["documentId"].as_str().unwrap_or(""),
                args.get("body").cloned(),
            )
            .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
            .map_err(env),
        "writing_check" => {
            let req: csm::WritingCheckRequest =
                serde_json::from_value(args["request"].clone()).map_err(|e| json!(e.to_string()))?;
            host.writing_check(req)
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
                .map_err(env)
        }
        // The model picker cannot be driven by a script: the bridge takes the one GGUF file in
        // `<data folder>/fixtures` (where the student would have picked) and adopts and registers
        // it through the same host calls as the app's `add_model_dialog`.
        "add_model_dialog" => {
            let dir = root.join("fixtures");
            let picked = std::fs::read_dir(&dir)
                .map_err(|e| json!(e.to_string()))?
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "gguf"));
            let Some(path) = picked else {
                return Ok(Value::Null);
            };
            match host
                .adopt_model_file(&path, &mut |_, _| {})
                .and_then(|dest| host.register_model_path(&dest))
            {
                Ok((_, evs)) => emit_all(evs),
                Err(e) => emit("model://refused", env(e)),
            }
            Ok(Value::Null)
        }
        // Project files (ADR-0030), as the app's dialogs: the bridge saves a package to
        // `<data folder>/exports/<project name>.folio` and opens the newest `.folio` file in
        // `<data folder>/fixtures` (where the student would have picked it), through the same
        // host calls, and tells the window with the app's events. The use-case scenarios move a
        // project between two "computers" this way.
        "export_package_dialog" => {
            let id: csm::Id<csm::kinds::Project> = args["projectId"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| json!("Which project?"))?;
            let password = args["password"].as_str().filter(|p| !p.is_empty());
            let name = host
                .query("projects.list", &json!({}))
                .ok()
                .and_then(|v| v.as_array().cloned())
                .and_then(|l| l.into_iter().find(|p| p["id"] == args["projectId"]))
                .and_then(|p| p["name"].as_str().map(safe_name))
                .unwrap_or_else(|| "project".into());
            let dir = root.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| json!(e.to_string()))?;
            let path = dir.join(format!("{name}.folio"));
            let said = match host.export_package(id, &path, password) {
                Ok((info, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "file_name": format!("{name}.folio"), "package": info })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::PACKAGE_EXPORTED, said);
            Ok(Value::Null)
        }
        "import_package_dialog" | "import_package_unlock" | "review_package_dialog" => {
            let review = cmd == "review_package_dialog";
            let newest = std::fs::read_dir(root.join("fixtures"))
                .map_err(|e| json!(e.to_string()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "folio"))
                .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
            let Some(path) = newest else {
                return Ok(Value::Null);
            };
            let password = args["password"].as_str();
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let done = if review {
                host.review_package(&path, password)
            } else {
                host.import_package(&path, password)
            };
            let said = match done {
                Ok((result, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "file_name": file_name, "project": result["project"], "review": review })
                }
                Err(e) => {
                    let pw = e
                        .field_errors
                        .iter()
                        .find(|f| f.field == "password")
                        .map(|f| f.message.clone());
                    let mut v = json!({ "ok": false, "summary": e.summary, "password": pw });
                    if pw.is_some() {
                        v["token"] = json!("bridge");
                        v["file_name"] = json!(file_name);
                    }
                    v
                }
            };
            emit(folio_app::PACKAGE_IMPORTED, said);
            Ok(Value::Null)
        }
        "import_package_cancel" => Ok(Value::Null),
        // Instructor feedback (ADR-0070), as the app's dialogs: a feedback file or PDF goes to
        // `exports/`; opening takes the newest `.folio-feedback` in `fixtures/`.
        "feedback_export_dialog" => {
            let dir = root.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| json!(e.to_string()))?;
            let file = args["fileName"]
                .as_str()
                .map(safe_name)
                .unwrap_or_else(|| "feedback".into());
            let path = dir.join(format!("{file}.{}", domain::feedback::file::EXTENSION));
            let password = args["password"].as_str().filter(|p| !p.is_empty());
            let said = match host.export_feedback_to(&path, password) {
                Ok((w, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "kind": "file", "file_name": w.file_name, "sha256": w.sha256, "sealed": w.sealed, "instructor_fingerprint": w.instructor_fingerprint })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::feedback_dialogs::FEEDBACK_SAVED, said.clone());
            Ok(said)
        }
        "feedback_pdf_dialog" => {
            let dir = root.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| json!(e.to_string()))?;
            let lang = csm::ReportLang::from_tag(args["lang"].as_str().unwrap_or("en"));
            let path = dir.join("feedback.pdf");
            let said = match host.export_feedback_pdf_to_in(
                args["documentId"].as_str().unwrap_or(""),
                &path,
                lang,
            ) {
                Ok(bytes) => {
                    json!({ "ok": true, "kind": "pdf", "file_name": "feedback.pdf", "bytes": bytes })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::feedback_dialogs::FEEDBACK_SAVED, said.clone());
            Ok(said)
        }
        "feedback_open_dialog" | "feedback_open_unlock" => {
            let newest = std::fs::read_dir(root.join("fixtures"))
                .map_err(|e| json!(e.to_string()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .is_some_and(|x| x == domain::feedback::file::EXTENSION)
                })
                .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
            let Some(path) = newest else {
                return Ok(Value::Null);
            };
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let said = match host.import_feedback(&path, args["password"].as_str()) {
                Ok((result, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "file_name": file_name, "import": result })
                }
                Err(e) => {
                    let pw = e
                        .field_errors
                        .iter()
                        .find(|f| f.field == "password")
                        .map(|f| f.message.clone());
                    let mut v = json!({ "ok": false, "summary": e.summary, "password": pw });
                    if pw.is_some() {
                        v["token"] = json!("bridge");
                        v["file_name"] = json!(file_name);
                    }
                    v
                }
            };
            emit(folio_app::feedback_dialogs::FEEDBACK_IMPORTED, said.clone());
            Ok(said)
        }
        "feedback_open_cancel" => Ok(Value::Null),
        // Insert › Picture › From a file (ADR-0072), as the app's command: the newest picture in
        // `fixtures/` stands in for the dialog's choice; none there is a closed dialog.
        "insert_picture_dialog" => {
            let newest = std::fs::read_dir(root.join("fixtures"))
                .map_err(|e| json!(e.to_string()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "webp"))
                })
                .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
            let said = match newest {
                None => json!({ "ok": false, "cancelled": true }),
                Some(path) => match host.import_picture(path) {
                    Ok((task, evs)) => {
                        emit_all(evs);
                        match host.picture_imported(task) {
                            Ok(asset) => json!({ "ok": true, "asset": asset }),
                            Err(e) => json!({ "ok": false, "summary": e.summary }),
                        }
                    }
                    Err(e) => json!({ "ok": false, "summary": e.summary }),
                },
            };
            emit(folio_app::picture_dialog::PICTURE_IMPORTED, said.clone());
            Ok(said)
        }
        // Group hand-offs (ADR-0059), as the app's commands: the file goes to `exports/` (pass)
        // or is the newest `.folio` in `fixtures/` (receive).
        "handoff_pass_dialog" => {
            let id: csm::Id<csm::kinds::Project> = args["projectId"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| json!("Which project?"))?;
            let to = args["toPerson"]
                .as_str()
                .filter(|s| !s.is_empty())
                .and_then(|s| s.parse().ok());
            let dir = root.join("exports");
            std::fs::create_dir_all(&dir).map_err(|e| json!(e.to_string()))?;
            let file = args["fileName"]
                .as_str()
                .map(safe_name)
                .unwrap_or_else(|| "handoff".into());
            let path = dir.join(format!("{file}.folio"));
            let password = args["password"].as_str().filter(|p| !p.is_empty());
            let said = match host.pass_handoff(
                id,
                &path,
                to,
                args["toName"].as_str().unwrap_or(""),
                args["note"].as_str().unwrap_or(""),
                password,
            ) {
                Ok((passed, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "passed": passed })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::HANDOFF_PASSED, said.clone());
            Ok(said)
        }
        "handoff_receive_dialog" | "handoff_receive_unlock" => {
            let newest = std::fs::read_dir(root.join("fixtures"))
                .map_err(|e| json!(e.to_string()))?
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "folio"))
                .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
            let Some(path) = newest else {
                return Ok(Value::Null);
            };
            let said = match host.inspect_handoff(&path, args["password"].as_str()) {
                Ok(inspection) => json!({ "ok": true, "inspection": inspection }),
                Err(e) => {
                    let pw = e
                        .field_errors
                        .iter()
                        .find(|f| f.field == "password")
                        .map(|f| f.message.clone());
                    let mut v = json!({ "ok": false, "summary": e.summary, "password": pw });
                    if pw.is_some() {
                        v["token"] = json!("bridge");
                    }
                    v
                }
            };
            emit(folio_app::HANDOFF_INSPECTED, said.clone());
            Ok(said)
        }
        "handoff_decide" => {
            let separate = args["separate"].as_bool().unwrap_or(false);
            let said = match host.accept_handoff(args["token"].as_str().unwrap_or(""), separate) {
                Ok((result, evs)) => {
                    emit_all(evs);
                    json!({ "ok": true, "separate": separate, "result": result })
                }
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::HANDOFF_RECEIVED, said.clone());
            Ok(said)
        }
        "handoff_cancel" => {
            host.cancel_handoff();
            Ok(Value::Null)
        }
        // Group keys and combining copies (ADR-0060), as the app's commands.
        "person_new_key" => {
            let (me, evs) = host.new_key().map_err(env)?;
            emit_all(evs);
            Ok(serde_json::to_value(me).unwrap_or(Value::Null))
        }
        "member_replace_key" => {
            let member = args["personId"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| json!("Which member?"))?;
            let (r, evs) = host.replace_lost_key(member).map_err(env)?;
            emit_all(evs);
            Ok(r)
        }
        // The Group dialog's actions (ADR-0069), as the app's command.
        "group_act" => {
            let (r, evs) = host
                .group_act(args["action"].as_str().unwrap_or(""), &args["args"])
                .map_err(env)?;
            emit_all(evs);
            Ok(r)
        }
        "handoff_merge_plan" => host
            .merge_plan(args["token"].as_str().unwrap_or(""))
            .map(|p| serde_json::to_value(p).unwrap_or(Value::Null))
            .map_err(env),
        "handoff_merge" => {
            let decisions: Vec<csm::MergeDecision> =
                serde_json::from_value(args["decisions"].clone()).map_err(|e| json!(e.to_string()))?;
            let (r, evs) = host
                .merge_decide(args["token"].as_str().unwrap_or(""), decisions)
                .map_err(env)?;
            emit_all(evs);
            Ok(r)
        }
        // Backups (ADR-0030), as the app's commands (which answer with `backup://done`).
        "back_up_now" | "restore_backup" => {
            let id: csm::Id<csm::kinds::Project> = args["projectId"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| json!("Which project?"))?;
            let said = if cmd == "back_up_now" {
                match host.back_up_now(&host.user_session(), id) {
                    Ok((entry, evs)) => {
                        emit_all(evs);
                        json!({ "ok": true, "action": "backup", "backup": entry })
                    }
                    Err(e) => json!({ "ok": false, "action": "backup", "summary": e.summary }),
                }
            } else {
                match host.restore_backup(id, args["file"].as_str().unwrap_or("")) {
                    Ok((result, evs)) => {
                        emit_all(evs);
                        json!({ "ok": true, "action": "restore", "project": result["project"] })
                    }
                    Err(e) => json!({ "ok": false, "action": "restore", "summary": e.summary }),
                }
            };
            emit(folio_app::BACKUP_DONE, said.clone());
            Ok(said)
        }
        // Folio Capture (ADR-0029): the same switch and the same loopback receiver as the app's
        // commands, so the real browser extension can be paired and send captures here.
        // `FOLIO_CAPTURE_PORT` moves it off the fixed port (the extension test does not).
        "capture_set_enabled" => {
            let on = args["enabled"].as_bool().unwrap_or(false);
            let (result, evs) = host.capture_set_enabled(on).map_err(env)?;
            emit_all(evs);
            capture_listen(host, on);
            Ok(result)
        }
        "capture_pairing_code" => host.capture_pairing_code().map_err(env),
        // Review mode, "Check a submitted file": the open dialog cannot be driven by a script;
        // the bridge takes the file the instructor would have picked from `<data>/fixtures`
        // (`name`), and tells the window as the app does (`review://submitted-checked`).
        "check_submitted_file_dialog" => {
            let name = args["name"].as_str().unwrap_or("");
            let path = fixture_paths(root, &[name.to_string()])
                .map_err(|e| json!(e))?
                .into_iter()
                .next()
                .ok_or_else(|| json!("no file"))?;
            let said = match host.check_submitted_file(&path) {
                Ok(check) => json!({ "ok": true, "check": check }),
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::SUBMITTED_CHECKED, said.clone());
            Ok(said)
        }
        // The class review (ADR-0071), as the app's dialogs: the folder the instructor would
        // have picked is `<data>/fixtures/<name>` (`name`, default `class`); submitted papers
        // `<data>/fixtures/<name>` (default `submitted`). Progress goes out as `class://progress`.
        "class_review_dialog" => {
            let name = args["name"].as_str().unwrap_or("class");
            if name.contains('/') || name.contains("..") {
                return Err(json!("bad folder"));
            }
            let folder = root.join("fixtures").join(name);
            let notify: folio_app::host::InsightNotify =
                std::sync::Arc::new(|v| emit(folio_app::CLASS_PROGRESS, v));
            let said = host
                .class_review_start(&folder, notify)
                .unwrap_or_else(|e| json!({ "running": false, "done": 0, "total": 0, "summary": e.summary }));
            emit(folio_app::CLASS_PROGRESS, said.clone());
            Ok(said)
        }
        "class_review_cancel" => {
            host.class_review_cancel();
            Ok(Value::Null)
        }
        "class_review_close" => {
            host.class_review_clear();
            Ok(Value::Null)
        }
        "class_submitted_dialog" => {
            let name = args["name"].as_str().unwrap_or("submitted");
            if name.contains('/') || name.contains("..") {
                return Err(json!("bad folder"));
            }
            let said = match host.class_review_submitted(&root.join("fixtures").join(name)) {
                Ok(v) => json!({ "ok": true, "files": v["files"], "matched": v["matched"] }),
                Err(e) => json!({ "ok": false, "summary": e.summary }),
            };
            emit(folio_app::CLASS_SUBMITTED, said.clone());
            Ok(said)
        }
        "class_review_open" => {
            let index = args["index"].as_u64().unwrap_or(u64::MAX) as u32;
            let said = match host.class_review_path(index) {
                Ok(path) => {
                    let file_name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    match host.review_package(&path, None) {
                        Ok((result, evs)) => {
                            emit_all(evs);
                            json!({ "ok": true, "file_name": file_name, "project": result["project"], "review": true })
                        }
                        Err(e) => json!({ "ok": false, "summary": e.summary, "review": true }),
                    }
                }
                Err(e) => json!({ "ok": false, "summary": e.summary, "review": true }),
            };
            emit(folio_app::PACKAGE_IMPORTED, said);
            Ok(Value::Null)
        }
        // Native dialogs and the file manager: nothing to drive in a script.
        "import_dialog"
        | "export_source_json_dialog"
        | "open_models_folder"
        | "choose_lake_project"
        | "pick_label_image" => Ok(Value::Null),
        other => Err(json!(format!("the screens bridge has no command {other}"))),
    }
}

/// Folio Capture's receiver while the switch is on (as the app's `CAPTURE`).
static CAPTURE: Mutex<Option<capture_server::Server>> = Mutex::new(None);

/// What the receiver asks of Folio, answered by the host (as the app's `AppBackend`).
struct BridgeCapture;
impl capture_server::Backend for BridgeCapture {
    fn pair(&self, code: &str, label: &str) -> Result<String, String> {
        let h = HOST.get().ok_or("Folio is starting.")?;
        let (token, evs) = h.capture_pair(code, label)?;
        emit_all(evs);
        Ok(token)
    }
    fn authorized(&self, token: &str) -> bool {
        HOST.get().is_some_and(|h| h.capture_authorized(token))
    }
    fn ready(&self) -> Result<(), capture_server::Refusal> {
        let h = HOST.get().ok_or((503, "Folio is starting.".to_string()))?;
        h.capture_ready().map_err(|e| capture_server::status_for(&e))
    }
    fn ingest(&self, body: &[u8]) -> Result<Value, capture_server::Refusal> {
        let h = HOST.get().ok_or((503, "Folio is starting.".to_string()))?;
        let r = h.capture_ingest(body);
        emit_all(h.drain());
        let (v, evs) = r.map_err(|e| capture_server::status_for(&e))?;
        emit_all(evs);
        Ok(v)
    }
    fn status(&self) -> Value {
        HOST.get().map(|h| h.capture_status()).unwrap_or(Value::Null)
    }
    fn prove(&self, token_id: &str, nonce: &str) -> Option<String> {
        HOST.get().and_then(|h| h.capture_prove(token_id, nonce))
    }
    fn show(&self, source_id: &str) -> Result<Value, capture_server::Refusal> {
        let h = HOST.get().ok_or((503, "Folio is starting.".to_string()))?;
        let v = h
            .capture_show(source_id)
            .map_err(|e| capture_server::status_for(&e))?;
        emit(folio_app::CAPTURE_SHOW, v);
        Ok(json!({ "shown": true }))
    }
}

fn capture_listen(host: &CoreHost, on: bool) {
    let Ok(mut slot) = CAPTURE.lock() else { return };
    if on && slot.is_none() {
        let port = std::env::var("FOLIO_CAPTURE_PORT")
            .ok()
            .and_then(|p| p.parse().ok())
            .unwrap_or(capture_server::PORT);
        let mut taken = false;
        match capture_server::start(port, Arc::new(BridgeCapture)) {
            Ok(s) => *slot = Some(s),
            Err(e) => {
                taken = e.kind() == std::io::ErrorKind::AddrInUse;
                eprintln!("Folio Capture could not listen on 127.0.0.1:{port}: {e}");
            }
        }
        host.set_capture_port_taken(taken);
    } else if !on {
        if let Some(s) = slot.take() {
            s.stop();
        }
    }
    host.set_capture_listening(slot.as_ref().map(|s| s.port()));
}

/// A project name made safe as a file name (as the app's save dialog suggests it).
fn safe_name(n: &str) -> String {
    n.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn reply(s: &mut TcpStream, status: &str, ty: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {ty}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body)
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "json" => "application/json",
        "ogg" => "audio/ogg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

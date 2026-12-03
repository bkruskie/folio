//! Glass Screen in the host: pictures and pages drawn in the limited extractor child, OCR of a
//! saved figure recorded by Folio itself, and "Ask Glass Screen": a local vision model's reading
//! recorded for the assistant as a suggestion. Nothing here leaves the computer: the model server
//! is reached on 127.0.0.1 only, and Tesseract runs as a local child process.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use csm::{kinds, Actor, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, FigureView, Id, Target};
use domain::{project, vision, Session};
use serde_json::{json, Value};

use super::{encode, internal, no_project, stopped, CoreHost};
use crate::extract::{locate_pdfium, Child};

/// Ask Glass Screen (window → host): read a saved figure with the loaded vision model.
pub const READ_FIGURE: &str = "vision.read_figure";

static PDFIUM: OnceLock<Result<PathBuf, String>> = OnceLock::new();

/// The shell says where the bundled PDFium is (the same one extraction uses).
pub fn set_pdfium(p: Result<PathBuf, String>) {
    let _ = PDFIUM.set(p);
}

static CHILD: OnceLock<Child> = OnceLock::new();

/// Use this extractor child instead of this program with `--extract` (tests: the built app).
pub fn set_child(c: Child) {
    let _ = CHILD.set(c);
}

pub(super) fn child() -> Result<Child, String> {
    CHILD.get().cloned().map_or_else(Child::current, Ok)
}

fn pdfium() -> Result<PathBuf, String> {
    PDFIUM.get().cloned().unwrap_or_else(|| locate_pdfium(None))
}

/// What a vision model is asked. It must say only what is visible and mark uncertainty; whatever
/// it says is still recorded as a suggestion, never as fact.
const PROMPT: &str = "Describe this figure from a research source for a student. Say what kind of figure it is, \
then what is visibly written or drawn in it: titles, axis labels, legends, and any numbers exactly as printed. \
Do not guess values that are not printed. If something is unclear, say it is unclear.";

const SYSTEM: &str = "You read figures for a student. Report only what is visible.";
const MAX_TOKENS: u32 = 400;
const TEMPERATURE: f32 = 0.1;

fn refuse(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "vision")
}

impl CoreHost {
    /// The stored original of a source file, with its media type.
    fn original(&self, asset: Id<kinds::SourceAsset>) -> Result<(Vec<u8>, String), ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let a = domain::assets::get(db.conn(), asset)
            .map_err(|_| internal("Could not read the source."))?
            .ok_or_else(|| {
                ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That source does not exist.", "vision")
            })?;
        let (root, id) = (
            core.data_root().ok_or_else(no_project)?,
            core.open_project_id().ok_or_else(no_project)?,
        );
        let bytes = storage::BlobStore::open(&project::project_dir(root, id).join("blobs"))
            .and_then(|b| b.read(&a.sha256))
            .map_err(|_| internal("The stored copy of this file is missing or was changed outside Folio."))?;
        Ok((bytes, a.media_type))
    }

    /// Cut a figure's region out of its picture or page, in the child.
    fn figure_png(&self, f: &FigureView, max_px: u32) -> Result<Vec<u8>, ErrorEnvelope> {
        let (bytes, media) = self.original(f.asset_id)?;
        let lib = if media == "application/pdf" {
            Some(pdfium().map_err(|e| refuse(&e))?)
        } else {
            None
        };
        let a = f.area;
        child()
            .and_then(|c| {
                c.region_png(
                    &media,
                    &bytes,
                    lib.as_deref(),
                    a.page,
                    [a.x, a.y, a.w, a.h],
                    max_px,
                )
            })
            .map_err(|e| refuse(&e))
    }

    fn figure(&self, id: Id<kinds::Evidence>) -> Result<FigureView, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        vision::figure(db.conn(), id)
            .map_err(|_| internal("Could not read the figure."))?
            .ok_or_else(|| {
                ErrorEnvelope::new(ErrorCode::NotFoundRecord, "That figure does not exist.", "vision")
            })
    }

    /// A saved figure decoded for a paper export: its region cut and decoded in the child, as
    /// RGBA no larger than 2,000 px a side.
    pub(super) fn figure_export_picture(&self, evidence_id: &str) -> Result<export::Picture, ErrorEnvelope> {
        let id: Id<kinds::Evidence> = evidence_id.parse().map_err(|_| refuse("That is not a figure."))?;
        let f = self.figure(id)?;
        let (bytes, media) = self.original(f.asset_id)?;
        let lib = if media == "application/pdf" {
            Some(pdfium().map_err(|e| refuse(&e))?)
        } else {
            None
        };
        let a = f.area;
        child()
            .and_then(|c| {
                c.picture(
                    &media,
                    &bytes,
                    lib.as_deref(),
                    a.page,
                    Some([a.x, a.y, a.w, a.h]),
                    extractor::MAX_EXPORT_PX,
                )
            })
            .map_err(|e| refuse(&e))
    }

    /// Run a command as Folio itself or as the assistant (never reachable from the window).
    fn run_as(
        &self,
        session: &Session,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let r = core.execute(session, cmd)?.result;
        let events = self.drain_locked(&mut core);
        Ok((r, events))
    }

    fn figure_cmd(
        &self,
        command: &str,
        f: &FigureView,
        payload: Value,
        with_revision: bool,
    ) -> CommandEnvelope {
        let project = self.core.lock().ok().and_then(|c| c.open_project_id());
        let mut c = CommandEnvelope::new(command, project, payload);
        c.target = Some(Target {
            record_id: f.evidence_id.to_string(),
            expected_revision: with_revision.then_some(f.revision),
        });
        c
    }

    /// Read what is visibly written in a figure (OCR of its region) and record it as observed.
    pub fn read_visible(
        &self,
        id: Id<kinds::Evidence>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let f = self.figure(id)?;
        let (text, note) = match crate::ocr::locate() {
            Err(why) => (None, Some(why)),
            Ok(tess) => match self
                .figure_png(&f, 2400)
                .and_then(|png| crate::ocr::read_png(&tess, &png).map_err(|e| refuse(&e)))
            {
                Ok(t) if t.trim().is_empty() => (
                    None,
                    Some("Text recognition found no words in this figure.".to_string()),
                ),
                Ok(t) => (Some(t), None),
                Err(e) => (None, Some(e.summary)),
            },
        };
        let cmd = self.figure_cmd(vision::VISIBLE, &f, json!({ "text": text, "note": note }), false);
        self.run_as(&Session::new(Actor::System), &cmd)
    }

    /// Window commands Glass Screen handles itself. None: not ours.
    pub(super) fn vision_command(
        &self,
        cmd: &CommandEnvelope,
    ) -> Option<Result<(Value, Vec<EventDelivery>), ErrorEnvelope>> {
        match cmd.command_type.as_str() {
            vision::CAPTURE => Some((|| {
                let (r, mut events) = self.run(cmd)?;
                let f: FigureView =
                    serde_json::from_value(r.clone()).map_err(|_| internal("Could not read the figure."))?;
                // OCR failing never undoes the capture: the figure says why it has no visible text.
                match self.read_visible(f.evidence_id) {
                    Ok((after, more)) => {
                        events.extend(more);
                        Ok((after, events))
                    }
                    Err(e) => {
                        tracing::warn!(error = %e.summary, "figure OCR could not be recorded");
                        Ok((r, events))
                    }
                }
            })()),
            READ_FIGURE => Some(self.read_figure(cmd)),
            vision::VISIBLE | vision::READ => Some(Err(ErrorEnvelope::new(
                ErrorCode::AuthDenied,
                "This is recorded by Folio itself, never from the window. Nothing was changed.",
                &cmd.correlation_id,
            ))),
            _ => None,
        }
    }

    /// Why Glass Screen cannot read a figure right now, or the loaded vision model's name.
    fn vision_ready(&self) -> Result<(Id<kinds::ModelProfile>, String), String> {
        let core = self
            .core
            .lock()
            .map_err(|_| "Folio stopped after an earlier error.".to_string())?;
        let app = core.app_db().conn();
        let with_projector = vision::projectors(app).unwrap_or_default();
        if with_projector.is_empty() {
            return Err("No vision model is set. Add a vision model and its projector (mmproj) file in Models to use Glass Screen.".into());
        }
        match self.models.loaded_vision() {
            Some(id) => {
                let name = domain::models::get(app, id)
                    .ok()
                    .flatten()
                    .map(|m| m.summary.name)
                    .unwrap_or_else(|| "vision model".into());
                Ok((id, name))
            }
            None => Err("Load a vision model (one with a projector) in Models to use Glass Screen.".into()),
        }
    }

    fn read_figure(&self, cmd: &CommandEnvelope) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let id: Id<kinds::Evidence> = cmd
            .target
            .as_ref()
            .and_then(|t| t.record_id.parse().ok())
            .ok_or_else(|| refuse("Say which figure to read."))?;
        let f = self.figure(id)?;
        let (_, model) = self.vision_ready().map_err(|e| refuse(&e))?;
        let ep = self
            .models
            .server()
            .and_then(|s| s.endpoint())
            .ok_or_else(|| refuse("The vision model is still starting. Try again in a moment."))?;
        let png = self.figure_png(&f, 1280)?;
        let (project, context) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            (
                core.open_project_id().ok_or_else(no_project)?,
                self.models.status().context,
            )
        };
        let mut req = inference::adapter::ChatRequest::new(vec![
            inference::adapter::Message::system(SYSTEM),
            inference::adapter::Message::user(PROMPT),
        ]);
        req.images = vec![png];
        req.max_tokens = MAX_TOKENS;
        req.temperature = TEMPERATURE;
        let started = std::time::Instant::now();
        let outcome = inference::adapter::chat(&ep, &req, &inference::http::Cancel::new(), |_| {});
        let elapsed_ms = started.elapsed().as_millis() as u64;
        let (raw, usage, error) = match &outcome {
            Ok(done) => (
                done.text.trim().to_string(),
                csm::Usage {
                    prompt_tokens: done.timings.as_ref().map(|t| t.prompt_tokens),
                    completion_tokens: done.timings.as_ref().map(|t| t.predicted_tokens),
                    elapsed_ms: (done.elapsed.as_millis() as u64).max(elapsed_ms),
                },
                None,
            ),
            Err(e) => (
                String::new(),
                csm::Usage {
                    prompt_tokens: None,
                    completion_tokens: None,
                    elapsed_ms,
                },
                Some(format!("Glass Screen could not read the figure: {e}")),
            ),
        };
        // The exchange is an assistant session of its own (mode "vision"), recorded by Folio
        // with the model and the tokens as the runtime reported them — failures included.
        let used = domain::assistant::model_used(
            csm::BackendKind::BuiltIn,
            &model,
            TEMPERATURE,
            MAX_TOKENS,
            context,
            None,
        );
        let record = CommandEnvelope::new(
            domain::assistant::VISION_RECORD,
            Some(project),
            json!({ "model": used, "evidence_id": id, "prompt": format!("{SYSTEM}\n{PROMPT}"),
                    "raw": raw, "usage": usage, "error": error,
                    "requested_by": self.session.actor().person_id() }),
        );
        let (recorded, mut events) = self.run_as(&Session::new(Actor::System), &record)?;
        if let Some(e) = error {
            return Err(refuse(&e));
        }
        if raw.is_empty() {
            return Err(refuse("The vision model returned nothing for this figure."));
        }
        let session_id: Id<kinds::AiSession> =
            recorded["session_id"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| internal("The reading's session was not recorded."))?;
        // The reading itself goes to the figure's own layer, as the assistant inside that session.
        let latest = self.figure(id)?;
        let c = self.figure_cmd(
            vision::READ,
            &latest,
            json!({ "text": raw, "model": model }),
            false,
        );
        let (r, more) = self.run_as(&Session::new(Actor::Assistant { session_id }), &c)?;
        events.extend(more);
        Ok((r, events))
    }

    /// Read-only Glass Screen queries. None: not ours.
    pub(super) fn vision_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        let asset = || -> Result<Id<kinds::SourceAsset>, ErrorEnvelope> {
            args["asset_id"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| refuse("Which source?"))
        };
        Some(match name {
            "asset.visual" => (|| {
                let id = asset()?;
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(vision::visual(db.conn(), id).map_err(|_| internal("Could not read the source."))?)
            })(),
            // A picture source, as stored (for the viewer). Only pictures, never other files.
            "asset.image" => (|| {
                let (bytes, media) = self.original(asset()?)?;
                if !vision::is_image(&media) {
                    return Err(refuse("Only pictures can be shown here."));
                }
                encode(json!({ "data_url": format!("data:{media};base64,{}", super::base64(&bytes)) }))
            })(),
            // One PDF page drawn in the child, for the viewer.
            "asset.page_image" => (|| {
                let (bytes, media) = self.original(asset()?)?;
                if media != "application/pdf" {
                    return Err(refuse("Only PDF pages can be drawn."));
                }
                let page = args["page"].as_u64().filter(|p| *p > 0).unwrap_or(1) as u32;
                let px = args["max_px"].as_u64().unwrap_or(1400).clamp(200, 2400) as u32;
                let lib = pdfium().map_err(|e| refuse(&e))?;
                let png = child()
                    .and_then(|c| c.page_png(&bytes, &lib, page, px))
                    .map_err(|e| refuse(&e))?;
                encode(json!({ "data_url": format!("data:image/png;base64,{}", super::base64(&png)) }))
            })(),
            // A saved figure's region, drawn in the child, for the paper editor.
            "figure.image" => (|| {
                let id = args["evidence_id"]
                    .as_str()
                    .ok_or_else(|| refuse("Which figure?"))?;
                let id: Id<kinds::Evidence> = id.parse().map_err(|_| refuse("That is not a figure."))?;
                let png = self.figure_png(&self.figure(id)?, 2000)?;
                encode(json!({ "data_url": format!("data:image/png;base64,{}", super::base64(&png)) }))
            })(),
            // The exact line(s) of an OCR quotation, cut out of its picture or page in the
            // child from Tesseract's word boxes (ADR-0055). No boxes kept (read before Folio
            // kept them): said, with no crop.
            "evidence.ocr_crop" => (|| {
                let id: Id<kinds::Evidence> = args["evidence_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| refuse("Which quotation?"))?;
                let (asset, locator, words) = {
                    let core = self.core.lock().map_err(|_| stopped())?;
                    let db = core.project_db().ok_or_else(no_project)?;
                    let e = domain::research::evidence_item(db.conn(), id)
                        .map_err(|_| internal("Could not read the quotation."))?
                        .ok_or_else(|| refuse("That quotation does not exist."))?;
                    let (Some(asset), Some(l)) = (e.asset_id, e.locator) else {
                        return Err(refuse("That evidence has no place in a file."));
                    };
                    let words = domain::ocrwords::words(db.conn(), asset, l.page)
                        .map_err(|_| internal("Could not read the word positions."))?;
                    (asset, l, words)
                };
                let Some(region) =
                    domain::ocrwords::bbox_of_range(&words, locator.char_start, locator.char_end)
                else {
                    return encode(json!({
                        "data_url": null,
                        "reason": if words.is_empty() {
                            "Folio did not keep where OCR found each word in this file (it was read before Folio kept them). Use Look again on the source to read it again."
                        } else {
                            "OCR's word positions do not cover these words."
                        },
                    }));
                };
                let (bytes, media) = self.original(asset)?;
                let lib = if media == "application/pdf" {
                    Some(pdfium().map_err(|e| refuse(&e))?)
                } else {
                    None
                };
                let png = child()
                    .and_then(|c| c.region_png(&media, &bytes, lib.as_deref(), locator.page, region, 1600))
                    .map_err(|e| refuse(&e))?;
                encode(json!({
                    "data_url": format!("data:image/png;base64,{}", super::base64(&png)),
                    "region": region,
                    "page": locator.page,
                }))
            })(),
            // The words of the source's OCR text inside a region of its picture or page (Glass
            // Screen): which characters of the text the region covers.
            "ocr.region_words" => (|| {
                let id = asset()?;
                let region: [f32; 4] =
                    serde_json::from_value(args["region"].clone()).map_err(|_| refuse("Which region?"))?;
                if region.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0) {
                    return Err(refuse("That region is not on the picture."));
                }
                let page = args["page"].as_u64().map(|p| p as u32);
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                let words = domain::ocrwords::words(db.conn(), id, page)
                    .map_err(|_| internal("Could not read the word positions."))?;
                let (inside, span) = domain::ocrwords::in_region(&words, region);
                let text = match span {
                    Some((a, b)) => domain::assets::text(db.conn(), id).ok().flatten().map(|t| {
                        t.text
                            .chars()
                            .skip(a as usize)
                            .take((b - a) as usize)
                            .collect::<String>()
                    }),
                    None => None,
                };
                encode(json!({
                    "kept": !words.is_empty(),
                    "words": inside.len(),
                    "char_start": span.map(|s| s.0),
                    "char_end": span.map(|s| s.1),
                    "text": text,
                }))
            })(),
            "figures.list" => (|| {
                let a = match args["asset_id"].as_str() {
                    Some(s) => Some(s.parse().map_err(|_| refuse("Which source?"))?),
                    None => None,
                };
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(vision::figures(db.conn(), a).map_err(|_| internal("Could not read the figures."))?)
            })(),
            "figure.readings" => (|| {
                let id: Id<kinds::Evidence> = args["evidence_id"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .ok_or_else(|| refuse("Which figure?"))?;
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(vision::readings(db.conn(), id).map_err(|_| internal("Could not read the figure."))?)
            })(),
            "vision.status" => (|| {
                let ocr = crate::ocr::locate();
                let ready = self.vision_ready();
                let projectors = {
                    let core = self.core.lock().map_err(|_| stopped())?;
                    vision::projectors(core.app_db().conn()).unwrap_or_default()
                };
                encode(json!({
                    "ocr": { "available": ocr.is_ok(), "reason": ocr.err() },
                    "vision": {
                        "ready": ready.is_ok(),
                        "model": ready.as_ref().ok().map(|(_, n)| n.clone()),
                        "reason": ready.err(),
                    },
                    "projectors": projectors.iter().map(|p| json!({
                        "model_id": p.model_id,
                        "projector_type": p.projector_type,
                    })).collect::<Vec<_>>(),
                }))
            })(),
            _ => return None,
        })
    }

    /// Pair a registered model with a projector file chosen in the native dialog (trusted callers
    /// only): the header is read here, in bounded code, then recorded through the pipeline.
    pub fn set_projector_path(
        &self,
        model: Id<kinds::ModelProfile>,
        path: &Path,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let info = inference::gguf::read_projector(path)
            .map_err(|e| refuse(&format!("{e}. Nothing was changed.")))?;
        let meta =
            std::fs::metadata(path).map_err(|_| refuse("Could not read the file. Nothing was changed."))?;
        let payload = json!({
            "model_id": model,
            "path": path.to_string_lossy(),
            "file_size": info.file_size,
            "file_mtime_ms": domain::models::mtime_ms(&meta),
            "projector_type": info.projector_type,
        });
        self.run(&CommandEnvelope::new(vision::PROJECTOR_SET, None, payload))
    }

    /// The projector to start a model with, when it has one whose file is still as registered.
    pub(super) fn projector_for(
        &self,
        app: &rusqlite::Connection,
        model: Id<kinds::ModelProfile>,
    ) -> Option<PathBuf> {
        let p = vision::projector(app, model).ok().flatten()?;
        let path = PathBuf::from(&p.path);
        match std::fs::metadata(&path) {
            Ok(m) if m.len() == p.file_size && domain::models::mtime_ms(&m) == p.file_mtime_ms => Some(path),
            _ => {
                tracing::warn!("the vision projector file is missing or changed; loading without pictures");
                None
            }
        }
    }
}

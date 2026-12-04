//! The instructor feedback layer in the host (ADR-0070).
//!
//! * In review mode the instructor's feedback actions run as app-scope commands: they write only
//!   to the instructor's app database, never to the project under review or its record (tested
//!   byte for byte). The host reads the submission itself — the reviewed project's id, its
//!   record's fingerprint and length — and the words a comment is on, from the reviewed paper,
//!   so neither is the window's say-so.
//! * `.folio-feedback` files are written from the instructor's store and signed with this
//!   computer's key; reading one checks it before anything is added, and the project's own
//!   `feedback.import` handler checks it again inside the project's transaction.
//! * The feedback PDF: the paper with the instructor's comments in the margin, the rubric, the
//!   questions and an overview of the record and the document's health.

use std::path::Path;

use csm::{kinds, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id, ReportLang};
use domain::feedback::{self, file, import, questions, rubric};
use domain::people;
use serde_json::{json, Value};

use super::{author_colour, encode, internal, kind_label, no_project, stopped, CoreHost};

/// Open (or make) the feedback for the submission under review (a session action).
pub const OPEN: &str = "feedback.open";

fn refuse(s: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, s, "feedback")
}

fn file_error(e: file::FileError) -> ErrorEnvelope {
    let mut env = ErrorEnvelope::new(
        match e {
            file::FileError::Refused(_) => ErrorCode::ValidationPayload,
            _ => ErrorCode::AuthDenied,
        },
        e.summary(),
        "feedback",
    );
    match e {
        file::FileError::NeedsPassword => env.field_errors.push(csm::FieldError {
            field: "password".into(),
            message: "needed".into(),
        }),
        file::FileError::WrongPassword => env.field_errors.push(csm::FieldError {
            field: "password".into(),
            message: "wrong".into(),
        }),
        file::FileError::Refused(_) => {}
    }
    env
}

/// What a written feedback file was.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FeedbackWritten {
    pub file_name: String,
    pub sha256: String,
    pub sealed: bool,
    pub bytes: u64,
    pub instructor_fingerprint: String,
}

/// The submission under review: project id, record fingerprint, events, project name.
struct Facts {
    project: Id<kinds::Project>,
    fingerprint: String,
    events: u64,
    title: String,
}

fn chars(s: &str, start: usize, end: usize) -> String {
    s.chars().skip(start).take(end.saturating_sub(start)).collect()
}

const ES: &[(&str, &str)] = &[
    ("Rubric", "Rúbrica"),
    ("Criterion", "Criterio"),
    ("Level chosen", "Nivel elegido"),
    ("Points", "Puntos"),
    ("Comment", "Comentario"),
    ("Not assessed", "Sin evaluar"),
    ("Field", "Campo"),
    ("Value", "Valor"),
    ("Yes", "Sí"),
    ("No", "No"),
    (
        "Total of the levels chosen: {} of {}. Adjustments: {}. Total: {}.",
        "Suma de los niveles elegidos: {} de {}. Ajustes: {}. Total: {}.",
    ),
    (
        "The instructor chose every level and typed every value; Folio only added up the points chosen.",
        "El profesor eligió cada nivel y escribió cada valor; Folio solo sumó los puntos elegidos.",
    ),
    (
        "Where the paper addresses “{}”: {}",
        "Dónde aborda el trabajo «{}»: {}",
    ),
    ("Questions for the student", "Preguntas para el estudiante"),
    ("Overview", "Resumen"),
    ("Record: intact, {} events.", "Registro: íntegro, {} eventos."),
    (
        "Record: altered at event {} of {}.",
        "Registro: alterado en el evento {} de {}.",
    ),
    (
        "Record fingerprint of the submission: {}.",
        "Huella del registro de la entrega: {}.",
    ),
    (
        "The project's data agrees with its record.",
        "Los datos del proyecto coinciden con su registro.",
    ),
    (
        "The project's data does not agree with its record in {} places.",
        "Los datos del proyecto no coinciden con su registro en {} puntos.",
    ),
    (
        "Citations: {} checked, {} with every step done, {} findings to look at.",
        "Citas: {} revisadas, {} con todos los pasos completos, {} observaciones por revisar.",
    ),
    (
        "Paper: {} words; {} sources in the project; {} AI sessions recorded.",
        "Trabajo: {} palabras; {} fuentes en el proyecto; {} sesiones de IA registradas.",
    ),
    (
        "Feedback: {} comments, {} highlights, {} questions.",
        "Comentarios: {} comentarios, {} resaltados, {} preguntas.",
    ),
    ("No rubric was used.", "No se usó rúbrica."),
    ("Document health (open issues): {}.", "Estado del documento (problemas abiertos): {}."),
    ("citation check {}", "comprobación de citas {}"),
    ("writing check {}", "revisión de escritura {}"),
    ("originality {}", "originalidad {}"),
    ("accessibility {}", "accesibilidad {}"),
    ("not run", "sin ejecutar"),
    ("AI: {} sessions; {} suggestions accepted, {} changed, {} rejected.", "IA: {} sesiones; {} sugerencias aceptadas, {} modificadas, {} rechazadas."),
    ("Key break: {} continued under a new key on {} (fingerprint {} replaced by {}); nobody else could confirm it. {}", "Ruptura de clave: {} continuó con una clave nueva el {} (huella {} sustituida por {}); nadie más pudo confirmarla. {}"),
];

fn tr(l: ReportLang, en: &'static str) -> &'static str {
    match l {
        ReportLang::Es => ES.iter().find(|(k, _)| *k == en).map(|(_, v)| *v).unwrap_or(en),
        ReportLang::En => en,
    }
}

fn fill(l: ReportLang, en: &'static str, values: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = tr(l, en);
    let mut i = 0;
    while let Some(at) = rest.find("{}") {
        out.push_str(&rest[..at]);
        out.push_str(values.get(i).copied().unwrap_or(""));
        i += 1;
        rest = &rest[at + 2..];
    }
    out.push_str(rest);
    out
}

fn num(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{x:.0}")
    } else {
        format!("{x:.2}").trim_end_matches('0').to_string()
    }
}

impl CoreHost {
    fn feedback_facts(&self, core: &domain::Core) -> Result<Facts, ErrorEnvelope> {
        let project = core.open_project_id().ok_or_else(no_project)?;
        let db = core.project_db().ok_or_else(no_project)?;
        let c = domain::audit::verify_chain(db.conn()).map_err(|_| internal("Could not read the record."))?;
        let title = domain::project::list(core.app_db().conn(), core.data_root())
            .ok()
            .and_then(|l| l.into_iter().find(|p| p.id == project).map(|p| p.name))
            .or_else(|| {
                self.review_package
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|p| p.name.clone()))
            })
            .unwrap_or_default();
        Ok(Facts {
            project,
            fingerprint: c.head,
            events: c.rows,
            title,
        })
    }

    /// The submission under review, if the instructor has feedback on it.
    fn current_submission(&self, core: &domain::Core) -> Result<Option<String>, ErrorEnvelope> {
        let f = self.feedback_facts(core)?;
        feedback::find_submission(core.app_db().conn(), &f.project.to_string(), &f.fingerprint)
            .map_err(|_| internal("Could not read the feedback."))
    }

    pub(super) fn feedback_command(
        &self,
        cmd: &CommandEnvelope,
    ) -> Option<Result<(Value, Vec<EventDelivery>), ErrorEnvelope>> {
        match cmd.command_type.as_str() {
            OPEN => Some(self.feedback_open()),
            feedback::COMMENT_ADD | feedback::HIGHLIGHT_ADD => Some(self.feedback_place(cmd)),
            _ => None,
        }
    }

    /// Open the feedback for the reviewed submission (made the first time; kept per project id
    /// and record fingerprint, so closing and reopening finds it).
    pub fn feedback_open(&self) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let f = {
            let core = self.core.lock().map_err(|_| stopped())?;
            self.feedback_facts(&core)?
        };
        if f.fingerprint.is_empty() {
            return Err(refuse(
                "This project has no record yet, so there is nothing to give feedback on.",
            ));
        }
        self.run(&CommandEnvelope::new(
            feedback::SUBMISSION_OPEN,
            None,
            json!({ "project_id": f.project, "fingerprint": f.fingerprint, "events": f.events, "title": f.title }),
        ))
    }

    /// A comment or highlight on words of the reviewed paper: the host reads the words itself.
    fn feedback_place(&self, cmd: &CommandEnvelope) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let mut c = cmd.clone();
        {
            let core = self.core.lock().map_err(|_| stopped())?;
            let f = self.feedback_facts(&core)?;
            let sub = c.payload["submission_id"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let owner: Option<(String, String)> = core
                .app_db()
                .conn()
                .query_row(
                    "SELECT project_id, fingerprint FROM feedback_submissions WHERE id = ?1",
                    [&sub],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .ok();
            if owner != Some((f.project.to_string(), f.fingerprint.clone())) {
                return Err(refuse(
                    "This feedback is for another submission than the one open. Nothing was changed.",
                ));
            }
            let db = core.project_db().ok_or_else(no_project)?;
            let doc: Id<kinds::Document> = c.payload["document_id"]
                .as_str()
                .and_then(|s| s.parse().ok())
                .ok_or_else(|| refuse("Which paper?"))?;
            let body = domain::documents::get(db.conn(), doc)
                .map_err(|_| internal("Could not read the paper."))?
                .ok_or_else(|| refuse("That paper is not in this project."))?
                .body;
            let seg = c.payload["segment_id"].as_str().unwrap_or_default();
            let text = domain::documents::text_segments(&body)
                .into_iter()
                .find(|(s, _)| s == seg)
                .map(|(_, t)| t)
                .ok_or_else(|| refuse("Those words are not in the paper. Nothing was changed."))?;
            let start = c.payload["start"].as_u64().unwrap_or(0) as usize;
            let end = c.payload["end"].as_u64().unwrap_or(0) as usize;
            if end <= start || end > text.chars().count() {
                return Err(refuse(
                    "Select some words of the paper first. Nothing was changed.",
                ));
            }
            c.payload["quote"] = json!(chars(&text, start, end));
        }
        self.run(&c)
    }

    pub(super) fn feedback_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        if !name.starts_with("feedback.") {
            return None;
        }
        Some((|| {
            let core = self.core.lock().map_err(|_| stopped())?;
            let app = core.app_db().conn();
            let fail = |_| internal("Could not read the feedback.");
            match name {
                // The instructor's feedback on the submission under review (none yet: null), and
                // who they are (their name and key fingerprint, as the file will carry them).
                "feedback.current" => {
                    let f = self.feedback_facts(&core)?;
                    let sub = match feedback::find_submission(app, &f.project.to_string(), &f.fingerprint)
                        .map_err(fail)?
                    {
                        Some(id) => feedback::submission(app, &id).map_err(fail)?,
                        None => None,
                    };
                    let me = people::local_person(app)?;
                    encode(json!({
                        "submission": sub,
                        "project_id": f.project,
                        "fingerprint": f.fingerprint,
                        "events": f.events,
                        "instructor": me.map(|p| json!({ "person_id": p.id, "name": p.display_name, "fingerprint": p.fingerprint })),
                    }))
                }
                "feedback.meanings" => encode(feedback::meanings(app).map_err(fail)?),
                "feedback.templates" => encode(feedback::templates(app).map_err(fail)?),
                // A draft rubric from the assignment's instructions (deterministic; to edit).
                "feedback.rubric_draft" => {
                    let db = core.project_db().ok_or_else(no_project)?;
                    let a = domain::assignment::get(db.conn()).map_err(fail)?;
                    let text = args["instructions"]
                        .as_str()
                        .map(str::to_string)
                        .unwrap_or(a.details.instructions);
                    encode(
                        json!({ "rubric": rubric::draft(&text), "from_instructions": !text.trim().is_empty() }),
                    )
                }
                "feedback.questions" => {
                    let db = core.project_db().ok_or_else(no_project)?;
                    encode(questions::suggest(db.conn()).map_err(fail)?)
                }
                // The student's side: feedback files opened into this project.
                "feedback.imports" => {
                    let db = core.project_db().ok_or_else(no_project)?;
                    encode(import::list(db.conn()).map_err(fail)?)
                }
                _ => Err(ErrorEnvelope::new(
                    ErrorCode::NotFoundRecord,
                    "Unknown query.",
                    "query",
                )),
            }
        })())
    }

    /// The signed bytes of a feedback file for the submission under review.
    pub fn feedback_file(
        &self,
        password: Option<&str>,
    ) -> Result<(String, Vec<u8>, String, String), ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let sub = self
            .current_submission(&core)?
            .ok_or_else(|| refuse("There is no feedback on this submission yet. Nothing was written."))?;
        let app = core.app_db().conn();
        let me = people::local_person(app)?.ok_or_else(|| internal("No person on this computer."))?;
        if me.display_name.trim().is_empty() {
            return Err(refuse(
                "Give your name first (File › Info › Your name), so the student can see who the feedback is from. Nothing was written.",
            ));
        }
        let instructor = file::Instructor {
            person_id: me.id.to_string(),
            name: me.display_name.clone(),
            public_key: me.public_key.clone(),
        };
        let content = feedback::content(app, &sub, instructor, csm::now_ms())
            .map_err(|_| internal("Could not read the feedback."))?
            .ok_or_else(|| internal("Could not read the feedback."))?;
        let text = serde_json::to_string(&content).map_err(|_| internal("Could not write the feedback."))?;
        let signature = people::sign(app, &file::message(&text))?;
        let bytes = file::write(
            &file::Signed {
                content: text,
                signature,
            },
            password,
        )
        .map_err(file_error)?;
        Ok((content.title, bytes, sub, me.fingerprint))
    }

    /// Write the feedback file at a path the instructor chose (beside, then renamed), and record
    /// it in the instructor's own record.
    pub fn export_feedback_to(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<(FeedbackWritten, Vec<EventDelivery>), ErrorEnvelope> {
        let (_, bytes, sub, fp) = self.feedback_file(password)?;
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("{}.{}.part", file::EXTENSION, std::process::id()));
        std::fs::write(&part, &bytes).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        let sha = file::sha256(&bytes);
        let (_, events) = self.run(&CommandEnvelope::new(
            feedback::FILE_WRITTEN,
            None,
            json!({ "submission_id": sub, "sha256": sha, "sealed": password.is_some(), "instructor_fingerprint": fp }),
        ))?;
        Ok((
            FeedbackWritten {
                file_name: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                sha256: sha,
                sealed: password.is_some(),
                bytes: bytes.len() as u64,
                instructor_fingerprint: fp,
            },
            events,
        ))
    }

    /// Open a feedback file into the open project (the student's side). A sealed file without its
    /// password is refused with `password: needed`.
    pub fn import_feedback(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(super::review_refusal());
        }
        let meta = std::fs::metadata(path)
            .map_err(|_| refuse("That file could not be read. Nothing was changed."))?;
        if meta.len() as usize > file::MAX_FILE {
            return Err(refuse(
                "This file is too large to be a Folio feedback file. Nothing was changed.",
            ));
        }
        let bytes =
            std::fs::read(path).map_err(|_| refuse("That file could not be read. Nothing was changed."))?;
        let signed = file::read(&bytes, password).map_err(file_error)?;
        // Checked here for a quick, plain answer; the project's handler checks it all again.
        file::verify(&signed).map_err(file_error)?;
        let project = {
            let core = self.core.lock().map_err(|_| stopped())?;
            core.open_project_id().ok_or_else(no_project)?
        };
        self.run(&CommandEnvelope::new(
            feedback::IMPORT,
            Some(project),
            json!({ "file_sha256": file::sha256(&bytes), "signed": signed }),
        ))
    }

    /// The feedback PDF for the grade book (the paper under review with the instructor's
    /// comments in the margin, the rubric, the questions and an overview).
    pub fn export_feedback_pdf_in(
        &self,
        document_id: &str,
        lang: ReportLang,
    ) -> Result<(String, Vec<u8>), ErrorEnvelope> {
        let mut p = self.paper_for_export(document_id)?;
        let l = lang;
        let (facts, notes, sections) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let f = self.feedback_facts(&core)?;
            let app = core.app_db().conn();
            let fail = |_| internal("Could not read the feedback.");
            let sub_id = feedback::find_submission(app, &f.project.to_string(), &f.fingerprint)
                .map_err(fail)?
                .ok_or_else(|| {
                    refuse("There is no feedback on this submission yet. Nothing was exported.")
                })?;
            let sub = feedback::submission(app, &sub_id)
                .map_err(fail)?
                .ok_or_else(|| internal("Could not read the feedback."))?;
            let me = people::local_person(app)?.ok_or_else(|| internal("No person on this computer."))?;
            let meanings = feedback::meanings(app).map_err(fail)?.meanings;
            // Comments and highlights on this paper, numbered in reading order.
            let order: Vec<String> = {
                let db = core.project_db().ok_or_else(no_project)?;
                let doc: Id<kinds::Document> = document_id.parse().map_err(|_| refuse("Which paper?"))?;
                domain::documents::get(db.conn(), doc)
                    .map_err(|_| internal("Could not read the paper."))?
                    .map(|d| {
                        domain::documents::text_segments(&d.body)
                            .into_iter()
                            .map(|(s, _)| s)
                            .collect()
                    })
                    .unwrap_or_default()
            };
            let mut items: Vec<&feedback::ItemView> = sub
                .comments
                .iter()
                .chain(sub.highlights.iter())
                .filter(|i| i.document_id.as_deref() == Some(document_id))
                .collect();
            items.sort_by_key(|i| {
                (
                    i.segment_id
                        .as_ref()
                        .and_then(|s| order.iter().position(|x| x == s))
                        .unwrap_or(usize::MAX),
                    i.start.unwrap_or(0),
                )
            });
            let colour = author_colour(&me.id.to_string());
            let mut marks = Vec::new();
            let mut notes = Vec::new();
            for (n, i) in items.iter().enumerate() {
                let number = n as u32 + 1;
                marks.push((
                    number,
                    i.segment_id.clone().unwrap_or_default(),
                    i.start.unwrap_or(0),
                    i.end.unwrap_or(0),
                ));
                let (kind, text) = if i.kind == "highlight" {
                    let m = meanings.iter().find(|m| Some(&m.id) == i.meaning.as_ref());
                    let label = m.map(|m| m.label.clone()).unwrap_or_default();
                    let text = if i.text.is_empty() {
                        label.clone()
                    } else {
                        format!("{label} — {}", i.text)
                    };
                    (m.map(|m| kind_label(&m.tone).to_string()), text)
                } else {
                    (
                        i.comment_kind.as_deref().map(|k| kind_label(k).to_string()),
                        i.text.clone(),
                    )
                };
                notes.push(export::CommentNote {
                    number,
                    author: me.display_name.clone(),
                    initials: super::initials(&me.display_name),
                    at_ms: i.created_at,
                    kind,
                    text,
                    resolved: false,
                    color: colour,
                    replies: Vec::new(),
                });
            }
            p.body = domain::comments::mark_body(&p.body, &marks);
            let mut sections: Vec<Vec<export::ReportBlock>> = Vec::new();
            // The rubric.
            let mut rb = vec![export::ReportBlock::Heading {
                level: 1,
                text: tr(l, "Rubric").into(),
            }];
            match &sub.rubric {
                Some(r) => {
                    if !r.title.is_empty() {
                        rb.push(export::ReportBlock::Paragraph {
                            text: r.title.clone(),
                        });
                    }
                    let rows = r
                        .criteria
                        .iter()
                        .map(|c| {
                            let chosen = c
                                .chosen
                                .as_ref()
                                .and_then(|id| c.levels.iter().find(|x| &x.id == id));
                            let max = c.levels.iter().map(|x| x.points).fold(0.0_f64, f64::max);
                            vec![
                                c.name.clone(),
                                chosen
                                    .map(|x| x.label.clone())
                                    .unwrap_or_else(|| tr(l, "Not assessed").into()),
                                format!(
                                    "{} / {}",
                                    chosen.map(|x| num(x.points)).unwrap_or_else(|| "–".into()),
                                    num(max)
                                ),
                                c.comment.clone(),
                            ]
                        })
                        .collect();
                    rb.push(export::ReportBlock::Table {
                        header: vec![
                            tr(l, "Criterion").into(),
                            tr(l, "Level chosen").into(),
                            tr(l, "Points").into(),
                            tr(l, "Comment").into(),
                        ],
                        rows,
                    });
                    let t = r.total();
                    rb.push(export::ReportBlock::Paragraph {
                        text: fill(
                            l,
                            "Total of the levels chosen: {} of {}. Adjustments: {}. Total: {}.",
                            &[
                                &num(t.chosen),
                                &num(t.possible),
                                &num(t.adjustments),
                                &num(t.total),
                            ],
                        ),
                    });
                    rb.push(export::ReportBlock::Paragraph {
                        text: tr(l, "The instructor chose every level and typed every value; Folio only added up the points chosen.").into(),
                    });
                    let linked: Vec<String> = r
                        .criteria
                        .iter()
                        .filter(|c| !c.passages.is_empty())
                        .map(|c| {
                            let q: Vec<String> =
                                c.passages.iter().map(|p| format!("“{}”", p.quote)).collect();
                            fill(l, "Where the paper addresses “{}”: {}", &[&c.name, &q.join("; ")])
                        })
                        .collect();
                    if !linked.is_empty() {
                        rb.push(export::ReportBlock::Bullets { items: linked });
                    }
                    if !r.fields.is_empty() {
                        let rows = r
                            .fields
                            .iter()
                            .map(|f| {
                                let v = match &f.value {
                                    Value::Null => "–".to_string(),
                                    Value::Bool(b) => tr(l, if *b { "Yes" } else { "No" }).to_string(),
                                    Value::Number(n) => num(n.as_f64().unwrap_or(0.0)),
                                    Value::String(s) => s.clone(),
                                    other => other.to_string(),
                                };
                                vec![f.label.clone(), v]
                            })
                            .collect();
                        rb.push(export::ReportBlock::Table {
                            header: vec![tr(l, "Field").into(), tr(l, "Value").into()],
                            rows,
                        });
                    }
                }
                None => rb.push(export::ReportBlock::Paragraph {
                    text: tr(l, "No rubric was used.").into(),
                }),
            }
            sections.push(rb);
            if !sub.questions.is_empty() {
                sections.push(vec![
                    export::ReportBlock::Heading {
                        level: 1,
                        text: tr(l, "Questions for the student").into(),
                    },
                    export::ReportBlock::Bullets {
                        items: sub.questions.iter().map(|q| q.text.clone()).collect(),
                    },
                ]);
            }
            // The overview: the record and the document's health, as counts.
            let db = core.project_db().ok_or_else(no_project)?;
            let conn = db.conn();
            let chain =
                domain::audit::verify_chain(conn).map_err(|_| internal("Could not read the record."))?;
            let data = domain::integrity::check(conn, domain::migrations::PROJECT)
                .map_err(|_| internal("Could not compare the project with its record."))?;
            let check = domain::citecheck::check(conn, p.settings.citation_style())
                .map_err(|_| internal("Could not check the citations."))?;
            let sources = domain::research::sources(conn).map(|s| s.len()).unwrap_or(0);
            let ai: i64 = conn
                .query_row("SELECT COUNT(*) FROM ai_sessions", [], |r| r.get(0))
                .unwrap_or(0);
            let words = domain::documents::word_count(&p.body);
            let mut ov = vec![export::ReportBlock::Heading {
                level: 1,
                text: tr(l, "Overview").into(),
            }];
            let mut ov_lines: Vec<String> = Vec::new();
            ov.push(export::ReportBlock::Paragraph {
                text: match chain.broken_at {
                    None => fill(l, "Record: intact, {} events.", &[&chain.rows.to_string()]),
                    Some(b) => fill(
                        l,
                        "Record: altered at event {} of {}.",
                        &[&b.to_string(), &chain.rows.to_string()],
                    ),
                },
            });
            ov.push(export::ReportBlock::Paragraph {
                text: fill(l, "Record fingerprint of the submission: {}.", &[&f.fingerprint]),
            });
            // The instructor's overview (ADR-0071), as counts: document health and AI use.
            if let Ok(ov) = domain::insight::overview::overview(conn, &f.project.to_string()) {
                let health: Vec<String> = ov
                    .checks
                    .iter()
                    .map(|c| {
                        let n = if c.ran {
                            c.open.to_string()
                        } else {
                            tr(l, "not run").to_string()
                        };
                        match c.check.as_str() {
                            "citations" => fill(l, "citation check {}", &[&n]),
                            "writing" => fill(l, "writing check {}", &[&n]),
                            "originality" => fill(l, "originality {}", &[&n]),
                            "accessibility" => fill(l, "accessibility {}", &[&n]),
                            other => format!("{other} {n}"),
                        }
                    })
                    .collect();
                ov_lines.push(fill(
                    l,
                    "Document health (open issues): {}.",
                    &[&health.join(", ")],
                ));
                ov_lines.push(fill(
                    l,
                    "AI: {} sessions; {} suggestions accepted, {} changed, {} rejected.",
                    &[
                        &ov.ai.sessions.to_string(),
                        &(ov.ai.accepted + ov.ai.partly_accepted).to_string(),
                        &ov.ai.modified.to_string(),
                        &ov.ai.rejected.to_string(),
                    ],
                ));
            }
            // Key breaks (ADR-0069) are part of the record's status: never hidden.
            let breaks = domain::roles::key_breaks(conn);
            if !breaks.is_empty() {
                ov.push(export::ReportBlock::Bullets {
                    items: breaks
                        .iter()
                        .map(|b| {
                            fill(
                                l,
                                "Key break: {} continued under a new key on {} (fingerprint {} replaced by {}); nobody else could confirm it. {}",
                                &[&b.name, &domain::provreport::when(b.at), &b.old_fingerprint, &b.new_fingerprint, &b.reason],
                            )
                        })
                        .collect(),
                });
            }
            ov.push(export::ReportBlock::Paragraph {
                text: if data.agrees() {
                    tr(l, "The project's data agrees with its record.").into()
                } else {
                    fill(
                        l,
                        "The project's data does not agree with its record in {} places.",
                        &[&data.problem_count.to_string()],
                    )
                },
            });
            ov.push(export::ReportBlock::Bullets {
                items: vec![
                    fill(
                        l,
                        "Citations: {} checked, {} with every step done, {} findings to look at.",
                        &[
                            &check.units.len().to_string(),
                            &check.fully_checked.to_string(),
                            &check.findings.len().to_string(),
                        ],
                    ),
                    fill(
                        l,
                        "Paper: {} words; {} sources in the project; {} AI sessions recorded.",
                        &[&words.to_string(), &sources.to_string(), &ai.to_string()],
                    ),
                    fill(
                        l,
                        "Feedback: {} comments, {} highlights, {} questions.",
                        &[
                            &sub.comments.len().to_string(),
                            &sub.highlights.len().to_string(),
                            &sub.questions.len().to_string(),
                        ],
                    ),
                ]
                .into_iter()
                .chain(ov_lines)
                .collect(),
            });
            sections.push(ov);
            (
                export::FeedbackFacts {
                    paper: p.name.clone(),
                    project: f.title,
                    instructor: me.display_name.clone(),
                    instructor_key: me.fingerprint.clone(),
                    made: domain::provreport::when(csm::now_ms()),
                    fingerprint: f.fingerprint,
                },
                notes,
                sections,
            )
        };
        let bytes = export::feedback_pdf(
            &p.body,
            &p.settings,
            &p.sources,
            &p.files,
            &facts,
            &notes,
            &sections,
            lang,
        )
        .map_err(|e| {
            ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                format!("{e} Nothing was exported."),
                "export",
            )
        })?;
        Ok((p.name, bytes))
    }

    /// Write the feedback PDF at a path the instructor chose (nothing is recorded in the
    /// project under review).
    pub fn export_feedback_pdf_to_in(
        &self,
        document_id: &str,
        path: &Path,
        lang: ReportLang,
    ) -> Result<u64, ErrorEnvelope> {
        let (_, bytes) = self.export_feedback_pdf_in(document_id, lang)?;
        let fail = |_| internal("The file could not be saved there. Nothing was changed.");
        let part = path.with_extension(format!("pdf.{}.part", std::process::id()));
        std::fs::write(&part, &bytes).map_err(fail)?;
        if let Err(e) = std::fs::rename(&part, path) {
            let _ = std::fs::remove_file(&part);
            return Err(fail(e));
        }
        Ok(bytes.len() as u64)
    }
}

#[cfg(test)]
#[path = "feedback_tests.rs"]
mod tests;

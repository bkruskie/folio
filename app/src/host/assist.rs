//! The assistant in the host: one question from start to record, streamed, stoppable.
//!
//! 1. Under the core lock: the session, the chat model for its mode, the embedding model (if one
//!    is assigned) and, for Review, the saved paper.
//! 2. Without the lock: passages chosen by words and meaning (`domain::retrieval`), with any
//!    missing passage vectors computed by the embedding model and cached in the project; when
//!    no embedding model is assigned, or it cannot be used, by words only, and the exchange says
//!    so.
//! 3. Without the lock: the model's answer, passed on as it arrives; Stop (`assistant.stop`)
//!    closes the connection at once.
//! 4. Under the lock: the exchange recorded by Folio as the system actor. A stopped answer is
//!    recorded as cancelled, what arrived kept as partial and never checked; only a complete
//!    answer is checked.
//!
//! Every runtime is reached on 127.0.0.1 only (`inference::http`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{
    kinds, Actor, BackendKind, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, ExchangeOutcome, Id,
    ModelTestReport, Passage, RetrievalMethod, RetrievalNote, RoleModel,
};
use domain::{assistant, models, retrieval, settings, Core, Session};
use inference::adapter::{ChatRequest, InferError, Message};
use inference::backends::{self, ChatBackend};
use inference::http::{Cancel, HttpError};
use serde_json::{json, Value};

use super::{internal, no_project, review_refusal, stopped, CoreHost, ASSIST_ASK, DEFAULT_PASSAGE_BUDGET};

/// Stop the answer being written in a session (window → host). Payload: `StopAssist`.
pub const ASSIST_STOP: &str = "assistant.stop";
/// Test the model assigned to a role (query; args `{ role }`).
pub const MODELS_TEST: &str = "models.test";

/// Passages embedded at most per question (the rest are embedded on later questions).
const MAX_EMBED_PER_ASK: usize = 256;
/// Characters of the paper given to Review.
const PAPER_BUDGET: usize = 16_000;

fn refuse(s: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, s, "assistant")
}

/// The embedding model a role names, ready to use.
pub(super) enum Embedder {
    BuiltIn {
        endpoint: inference::Endpoint,
        name: String,
        key: String,
        context: u64,
    },
    Ollama {
        port: u16,
        model: String,
        digest: Option<String>,
    },
    OpenAi {
        port: u16,
        model: String,
    },
}

impl Embedder {
    /// What the vectors are keyed by: runtime, name and version (or the file's identity).
    pub(super) fn key(&self) -> String {
        match self {
            Self::BuiltIn { key, .. } => key.clone(),
            Self::Ollama { model, digest, .. } => {
                format!("ollama:{model}@{}", digest.as_deref().unwrap_or("unversioned"))
            }
            Self::OpenAi { model, .. } => format!("lm_studio:{model}"),
        }
    }
    /// In words, for the answer's footer.
    pub(super) fn label(&self) -> String {
        match self {
            Self::BuiltIn { name, .. } => format!("{name} (Folio)"),
            Self::Ollama { model, .. } => format!("{model} (Ollama)"),
            Self::OpenAi { model, .. } => format!("{model} (LM Studio)"),
        }
    }
    pub(super) fn embed(&self, texts: &[String], cancel: &Cancel) -> Result<Vec<Vec<f32>>, String> {
        let r = match self {
            Self::BuiltIn { endpoint, .. } => inference::embed::embed(endpoint, texts, Some(cancel)),
            Self::Ollama { port, model, .. } => {
                inference::embed::embed_ollama(*port, model, texts, Some(cancel))
            }
            Self::OpenAi { port, model } => inference::embed::embed_openai(*port, model, texts, Some(cancel)),
        };
        r.map_err(|e| e.to_string())
    }
    fn backend(&self) -> BackendKind {
        match self {
            Self::BuiltIn { .. } => BackendKind::BuiltIn,
            Self::Ollama { .. } => BackendKind::Ollama,
            Self::OpenAi { .. } => BackendKind::LmStudio,
        }
    }
}

fn external(r: &RoleModel) -> Result<(backends::Kind, u16), String> {
    let kind = if r.backend == BackendKind::Ollama {
        backends::Kind::Ollama
    } else {
        backends::Kind::LmStudio
    };
    let port = r
        .port
        .or_else(|| backends::default_port(kind))
        .ok_or("Say which port the runtime listens on.")?;
    Ok((kind, backends::loopback_port(&format!("127.0.0.1:{port}"))?))
}

/// What one ask needs from under the lock.
struct Prepared {
    project: Id<kinds::Project>,
    session: csm::AiSessionView,
    backend: Arc<dyn ChatBackend>,
    embedding: Option<RoleModel>,
    paper: Option<csm::PaperContext>,
    budget: usize,
}

/// Removes the session's Stop handle when the ask ends, however it ends.
struct Asking<'a> {
    host: &'a CoreHost,
    session: Id<kinds::AiSession>,
}
impl Drop for Asking<'_> {
    fn drop(&mut self) {
        if let Ok(mut a) = self.host.asking.lock() {
            a.remove(&self.session);
        }
    }
}

impl CoreHost {
    /// The embeddings role as assigned (None: not assigned).
    pub(super) fn embedding_role(core: &Core) -> Result<Option<RoleModel>, ErrorEnvelope> {
        Ok(settings::model_roles(core.app_db().conn())?.roles.embeddings)
    }

    /// Get the assigned embedding model ready (outside the core lock: the built-in one may have
    /// to start). Err says why it cannot be used.
    pub(super) fn embedder(&self, role: &RoleModel) -> Result<Embedder, String> {
        match role.backend {
            BackendKind::BuiltIn => {
                let id: Id<kinds::ModelProfile> = role.model.trim().parse().map_err(|_| {
                    "choose which registered embedding model Folio should run, in Models".to_string()
                })?;
                let record = {
                    let core = self.core.lock().map_err(|_| "the core stopped".to_string())?;
                    models::get(core.app_db().conn(), id)
                        .map_err(|_| "could not read the model list".to_string())?
                        .ok_or("that embedding model is no longer registered")?
                };
                let (endpoint, context) = self
                    .models
                    .embedding_endpoint(
                        &record,
                        runtime::hardware::memory_available(),
                        runtime::hardware::inference_threads(),
                    )
                    .map_err(|e| e.summary)?;
                Ok(Embedder::BuiltIn {
                    endpoint,
                    key: format!(
                        "built_in:{}:{}:{}",
                        record.summary.id, record.summary.file_size, record.file_mtime_ms
                    ),
                    name: record.summary.name,
                    context,
                })
            }
            BackendKind::Ollama => {
                let (_, port) = external(role)?;
                if role.model.trim().is_empty() {
                    return Err("name the embedding model in Models".into());
                }
                Ok(Embedder::Ollama {
                    port,
                    digest: backends::ollama_digest(port, &role.model),
                    model: role.model.clone(),
                })
            }
            BackendKind::LmStudio => {
                let (_, port) = external(role)?;
                if role.model.trim().is_empty() {
                    return Err("name the embedding model in Models".into());
                }
                Ok(Embedder::OpenAi {
                    port,
                    model: role.model.clone(),
                })
            }
        }
    }

    /// The passages for one question and how they were found.
    fn choose_passages(
        &self,
        project: Id<kinds::Project>,
        question: &str,
        scope: &[Id<kinds::SourceAsset>],
        budget: usize,
        role: Option<&RoleModel>,
        cancel: &Cancel,
    ) -> Result<(Vec<Passage>, RetrievalNote), ErrorEnvelope> {
        let conn = self.project_conn(project)?;
        let failed = |_| internal("Could not search your sources.");
        let words_only = |note: String| -> Result<(Vec<Passage>, RetrievalNote), ErrorEnvelope> {
            let c = retrieval::choose(&conn, question, None, scope, budget).map_err(failed)?;
            Ok((
                c.passages,
                RetrievalNote {
                    method: RetrievalMethod::Words,
                    embedding_model: None,
                    note: Some(note),
                    unembedded: 0,
                },
            ))
        };
        let Some(role) = role else {
            return words_only(
                "No embedding model is assigned in Models, so passages were chosen by word matching only."
                    .into(),
            );
        };
        let unusable = |why: String| {
            words_only(format!(
                "The embedding model could not be used ({why}), so passages were chosen by word matching only."
            ))
        };
        let e = match self.embedder(role) {
            Ok(e) => e,
            Err(why) => return unusable(why),
        };
        let key = e.key();
        // Vectors for passages that have none yet under this model (a changed model is a new key).
        let (todo, _) = retrieval::missing(&conn, &key, scope, MAX_EMBED_PER_ASK).map_err(failed)?;
        for chunk in todo.chunks(inference::embed::MAX_BATCH) {
            let texts: Vec<String> = chunk.iter().map(|(_, t)| t.clone()).collect();
            match e.embed(&texts, cancel) {
                Ok(vs) => {
                    let items: Vec<(String, Vec<f32>)> =
                        chunk.iter().map(|(d, _)| d.clone()).zip(vs).collect();
                    retrieval::store(&conn, &key, &items).map_err(failed)?;
                }
                Err(why) => return unusable(why),
            }
        }
        let qv = match e.embed(&[question.to_string()], cancel) {
            Ok(mut v) if v.len() == 1 => v.remove(0),
            Ok(_) => return unusable("it did not return one vector for the question".into()),
            Err(why) => return unusable(why),
        };
        let c = retrieval::choose(
            &conn,
            question,
            Some(retrieval::QueryVector {
                model_key: &key,
                vector: &qv,
            }),
            scope,
            budget,
        )
        .map_err(failed)?;
        let note = (c.unembedded > 0).then(|| {
            format!(
                "{} passages have no embedding yet and were ranked by words only; more are embedded with each question.",
                c.unembedded
            )
        });
        Ok((
            c.passages,
            RetrievalNote {
                method: RetrievalMethod::Hybrid,
                embedding_model: Some(e.label()),
                note,
                unembedded: c.unembedded,
            },
        ))
    }

    /// `assistant.ask` without streaming (the window's `execute_command`).
    pub(super) fn ask(&self, cmd: &CommandEnvelope) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        self.ask_streaming(cmd, &mut |_| {})
    }

    /// `assistant.ask` from the window's streaming command: `raw` must be that command.
    pub fn ask_command(
        &self,
        raw: Value,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(review_refusal());
        }
        let cmd: CommandEnvelope = serde_json::from_value(raw)
            .map_err(|_| refuse("The request was not a valid command. Nothing was changed."))?;
        if cmd.command_type != ASSIST_ASK {
            return Err(refuse("Only a question can be streamed. Nothing was changed."));
        }
        self.ask_streaming(&cmd, on_text)
    }

    /// One question: passages found, the model's answer passed to `on_text` as it arrives, and
    /// the exchange recorded by Folio with exactly what was sent and what came back.
    pub fn ask_streaming(
        &self,
        cmd: &CommandEnvelope,
        on_text: &mut dyn FnMut(&str),
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let p: csm::AskAssist = serde_json::from_value(cmd.payload.clone()).map_err(|_| {
            ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "The question was not understood.",
                &cmd.correlation_id,
            )
        })?;
        let prep = self.prepare(cmd, &p)?;
        let cancel = Cancel::new();
        {
            let mut a = self.asking.lock().map_err(|_| stopped())?;
            if a.contains_key(&p.session_id) {
                return Err(refuse(
                    "The assistant is still answering in this session. Stop it or wait.",
                ));
            }
            a.insert(p.session_id, cancel.clone());
        }
        let _asking = Asking {
            host: self,
            session: p.session_id,
        };
        let started = Instant::now();
        let retrieval_question = match prep.paper.as_ref().and_then(|pc| pc.instructions.as_deref()) {
            Some(i) => format!("{} {i}", p.question),
            None => p.question.clone(),
        };
        let (passages, note) = self.choose_passages(
            prep.project,
            &retrieval_question,
            &p.scope,
            prep.budget,
            prep.embedding.as_ref(),
            &cancel,
        )?;
        let mode = prep.session.mode;
        let (system, user) = assistant::prompt_for(mode, &passages, &p.question, prep.paper.as_ref());
        let mut req = ChatRequest::new(vec![Message::system(&system), Message::user(&user)]);
        req.schema = Some(assistant::answer_schema_for(mode));
        req.max_tokens = prep.session.model.max_tokens;
        req.temperature = prep.session.model.temperature;
        // Timing is per request: from sending to the model to its last byte (or the stop).
        let mut arrived = String::new();
        let sent = Instant::now();
        let outcome = if cancel.is_cancelled() {
            Err(InferError::Cancelled)
        } else {
            prep.backend.stream(&req, &cancel, &mut |t| {
                arrived.push_str(t);
                on_text(t);
            })
        };
        let elapsed_ms = sent.elapsed().as_millis() as u64;
        let unreported = csm::Usage {
            prompt_tokens: None,
            completion_tokens: None,
            elapsed_ms,
        };
        let (raw, usage, error, ended) = match outcome {
            Ok(a) => (
                a.text,
                csm::Usage {
                    prompt_tokens: a.reported.prompt_tokens,
                    completion_tokens: a.reported.completion_tokens,
                    elapsed_ms: (a.elapsed.as_millis() as u64).max(elapsed_ms),
                },
                None,
                None,
            ),
            Err(InferError::Cancelled) => (arrived, unreported, None, Some(ExchangeOutcome::Cancelled)),
            // Not in the required form: kept as written, and shown as unreadable.
            Err(InferError::Invalid { raw, .. }) => (raw, unreported, None, None),
            Err(InferError::Truncated { raw }) => (
                raw,
                unreported,
                Some("The answer was cut off before it finished.".to_string()),
                None,
            ),
            Err(e) => (
                String::new(),
                unreported,
                Some(failure_words(&e, prep.session.model.backend)),
                None,
            ),
        };
        tracing::info!(
            mode = mode.as_str(),
            elapsed_ms,
            total_ms = started.elapsed().as_millis() as u64,
            cancelled = ended.is_some(),
            "assistant answer"
        );
        let mut core = self.core.lock().map_err(|_| stopped())?;
        if core.open_project_id() != Some(prep.project) {
            return Err(ErrorEnvelope::new(
                ErrorCode::ValidationPayload,
                "The project was closed while the model was answering. Nothing was recorded.",
                &cmd.correlation_id,
            ));
        }
        let record = CommandEnvelope::new(
            assistant::EXCHANGE_RECORD,
            Some(prep.project),
            json!({ "session_id": p.session_id, "question": p.question, "passages": passages,
                    "raw": raw, "usage": usage, "error": error, "outcome": ended,
                    "retrieval": note, "paper": prep.paper }),
        );
        let result = core.execute(&Session::new(Actor::System), &record)?.result;
        let events = self.drain_locked(&mut core);
        Ok((result, events))
    }

    fn prepare(&self, cmd: &CommandEnvelope, p: &csm::AskAssist) -> Result<Prepared, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let project = core.open_project_id().ok_or_else(no_project)?;
        let db = core.project_db().ok_or_else(no_project)?;
        let session = assistant::session(db.conn(), p.session_id)
            .map_err(|_| internal("Could not read the session."))?
            .filter(|s| s.deleted_at.is_none() && s.ended_at.is_none())
            .ok_or_else(|| {
                ErrorEnvelope::new(
                    ErrorCode::NotFoundRecord,
                    "That session is not open.",
                    &cmd.correlation_id,
                )
            })?;
        let budget = session
            .model
            .context_window
            .map(|c| (c as usize).saturating_mul(2).min(24_000))
            .unwrap_or(DEFAULT_PASSAGE_BUDGET);
        let paper = if session.mode == csm::AssistMode::Review {
            if p.instructions.as_ref().is_some_and(|i| i.chars().count() > 8_000) {
                return Err(refuse(
                    "The assignment instructions are too long (at most 8,000 characters).",
                ));
            }
            Some(
                assistant::paper_context(db.conn(), p.document_id, p.instructions.as_deref(), PAPER_BUDGET)
                    .map_err(|_| internal("Could not read your paper."))?
                    .ok_or_else(|| {
                        refuse("Review reads your paper: write or open one in the Paper tab first.")
                    })?,
            )
        } else {
            None
        };
        let (backend, _) = self.assistant_backend(&core, session.mode)?;
        let embedding = Self::embedding_role(&core)?;
        Ok(Prepared {
            project,
            session,
            backend,
            embedding,
            paper,
            budget,
        })
    }

    /// `assistant.review_comments`: the student asks for some Review findings to become
    /// comments on the paper. Each is proposed by the assistant of that session
    /// (`comment.propose` with the exchange and the finding's index); Folio reads the finding,
    /// its paragraph and its label from the record. They stay suggestions until the student
    /// keeps them. Returns the comments proposed and, per finding, why one was not.
    pub(super) fn review_comments(
        &self,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Ask {
            session_id: Id<kinds::AiSession>,
            message_id: String,
            findings: Vec<u32>,
        }
        let p: Ask = serde_json::from_value(cmd.payload.clone())
            .map_err(|_| refuse("Say which review findings to turn into comments."))?;
        if p.findings.is_empty() || p.findings.len() > 100 {
            return Err(refuse("Choose between 1 and 100 findings."));
        }
        let project = {
            let core = self.core.lock().map_err(|_| stopped())?;
            core.open_project_id().ok_or_else(no_project)?
        };
        let mut proposed = Vec::new();
        let mut refused = Vec::new();
        let mut events = Vec::new();
        for f in p.findings {
            let c = CommandEnvelope::new(
                domain::comments::PROPOSE,
                Some(project),
                json!({ "message_id": p.message_id, "finding": f }),
            );
            match self.run_as_assistant(p.session_id, &c) {
                Ok((v, ev)) => {
                    proposed.push(v);
                    events.extend(ev);
                }
                Err(e) => refused.push(json!({ "finding": f, "reason": e.summary })),
            }
        }
        Ok((json!({ "proposed": proposed, "refused": refused }), events))
    }

    /// `assistant.propose_connections`: the student asks for statements of a recorded answer to
    /// become connections the assistant suggests (`learning.connection.propose` as the assistant
    /// of that session). Folio reads each statement and the files of its passages from the record.
    /// They stay suggestions until the student accepts them.
    pub(super) fn propose_connections(
        &self,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Ask {
            session_id: Id<kinds::AiSession>,
            message_id: String,
            statements: Vec<u32>,
            #[serde(default)]
            concept_id: Option<String>,
        }
        let p: Ask = serde_json::from_value(cmd.payload.clone())
            .map_err(|_| refuse("Say which statements to suggest as connections."))?;
        if p.statements.is_empty() || p.statements.len() > 50 {
            return Err(refuse("Choose between 1 and 50 statements."));
        }
        let project = {
            let core = self.core.lock().map_err(|_| stopped())?;
            core.open_project_id().ok_or_else(no_project)?
        };
        let mut proposed = Vec::new();
        let mut refused = Vec::new();
        let mut events = Vec::new();
        for i in p.statements {
            let mut payload = json!({ "message_id": p.message_id, "statement": i });
            if let Some(c) = &p.concept_id {
                payload["concept_id"] = json!(c);
            }
            let c = CommandEnvelope::new(domain::learning::PROPOSE_CONNECTION, Some(project), payload);
            match self.run_as_assistant(p.session_id, &c) {
                Ok((v, ev)) => {
                    proposed.push(v);
                    events.extend(ev);
                }
                Err(e) => refused.push(json!({ "statement": i, "reason": e.summary })),
            }
        }
        Ok((json!({ "proposed": proposed, "refused": refused }), events))
    }

    /// `assistant.propose_concept_links`: the student asks for statements of a recorded answer
    /// to become links between the concepts they name (`learning.link.propose` as the assistant
    /// of that session). They stay suggestions until the student accepts them (ADR-0062).
    pub(super) fn propose_concept_links(
        &self,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Ask {
            session_id: Id<kinds::AiSession>,
            message_id: String,
            statements: Vec<u32>,
        }
        let p: Ask = serde_json::from_value(cmd.payload.clone())
            .map_err(|_| refuse("Say which statements to look at for links between your concepts."))?;
        if p.statements.is_empty() || p.statements.len() > 50 {
            return Err(refuse("Choose between 1 and 50 statements."));
        }
        let project = {
            let core = self.core.lock().map_err(|_| stopped())?;
            core.open_project_id().ok_or_else(no_project)?
        };
        let mut proposed = Vec::new();
        let mut refused = Vec::new();
        let mut events = Vec::new();
        for i in p.statements {
            let c = CommandEnvelope::new(
                domain::learning::PROPOSE_LINKS,
                Some(project),
                json!({ "message_id": p.message_id, "statement": i }),
            );
            match self.run_as_assistant(p.session_id, &c) {
                Ok((v, ev)) => {
                    proposed.push(v);
                    events.extend(ev);
                }
                Err(e) => refused.push(json!({ "statement": i, "reason": e.summary })),
            }
        }
        Ok((json!({ "proposed": proposed, "refused": refused }), events))
    }

    /// `assistant.stop`: close the connection of the answer being written in that session.
    pub(super) fn stop_answer(
        &self,
        cmd: &CommandEnvelope,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let p: csm::StopAssist =
            serde_json::from_value(cmd.payload.clone()).map_err(|_| refuse("Say which session to stop."))?;
        let cancel = self
            .asking
            .lock()
            .map_err(|_| stopped())?
            .get(&p.session_id)
            .cloned();
        let stopped_now = cancel.is_some();
        if let Some(c) = cancel {
            c.cancel();
        }
        Ok((json!({ "stopped": stopped_now }), Vec::new()))
    }

    /// Test the model assigned to `role` (writing, reasoning, vision, embeddings) with a tiny
    /// request. Every figure is as the runtime reports it; a failure is a report, not an error.
    pub fn test_role(&self, role: &str) -> Result<ModelTestReport, ErrorEnvelope> {
        let mut r = ModelTestReport {
            role: role.to_string(),
            ok: false,
            backend: None,
            model: None,
            latency_ms: None,
            context: None,
            context_note: "not reported".into(),
            prompt_tokens: None,
            completion_tokens: None,
            dimensions: None,
            reply: None,
            problem: None,
        };
        let roles = {
            let core = self.core.lock().map_err(|_| stopped())?;
            settings::model_roles(core.app_db().conn())?.roles
        };
        if role == "embeddings" {
            let Some(rm) = roles.embeddings else {
                r.problem = Some(
                    "No embedding model is assigned. The assistant chooses passages by word matching only."
                        .into(),
                );
                return Ok(r);
            };
            r.backend = Some(rm.backend);
            let e = match self.embedder(&rm) {
                Ok(e) => e,
                Err(why) => {
                    r.problem = Some(format!("The embedding model could not be used: {why}."));
                    return Ok(r);
                }
            };
            r.backend = Some(e.backend());
            r.model = Some(e.label());
            let t = Instant::now();
            match e.embed(&["Folio test".to_string()], &Cancel::new()) {
                Ok(v) => {
                    r.latency_ms = Some(t.elapsed().as_millis() as u64);
                    r.dimensions = v.first().map(|x| x.len() as u32);
                    r.ok = true;
                }
                Err(why) => r.problem = Some(format!("It did not answer: {why}.")),
            }
            match &e {
                Embedder::BuiltIn { context, .. } => {
                    r.context = Some(*context);
                    r.context_note = "the context Folio started the embedding model with".into();
                }
                Embedder::Ollama { port, model, .. } => {
                    set_context(&mut r, backends::Kind::Ollama, *port, model)
                }
                Embedder::OpenAi { port, model } => {
                    set_context(&mut r, backends::Kind::LmStudio, *port, model)
                }
            }
            return Ok(r);
        }
        let assigned = match role {
            "writing" => roles.writing,
            "reasoning" => roles.reasoning.or(roles.writing),
            "vision" => roles.vision,
            _ => return Err(refuse("Which role? writing, reasoning, vision or embeddings.")),
        };
        let chosen = {
            let core = self.core.lock().map_err(|_| stopped())?;
            match self.assist_backend.lock().ok().and_then(|b| b.clone()) {
                Some(b) => Ok((
                    b.clone(),
                    assistant::model_used(BackendKind::BuiltIn, &b.model(), 0.0, 8, None, None),
                )),
                None => self.chat_backend_for(&core, assigned.clone()),
            }
        };
        let (backend, used) = match chosen {
            Ok(x) => x,
            Err(e) => {
                r.problem = Some(e.summary);
                return Ok(r);
            }
        };
        r.backend = Some(used.backend);
        r.model = Some(used.model.clone());
        let mut req = ChatRequest::new(vec![
            Message::system("You are being tested. Reply with the single word: ready"),
            Message::user("Are you ready?"),
        ]);
        req.max_tokens = 8;
        req.temperature = 0.0;
        req.stall_timeout = Duration::from_secs(180);
        let t = Instant::now();
        match backend.complete(&req, &Cancel::new()) {
            Ok(a) => {
                r.latency_ms = Some(t.elapsed().as_millis() as u64);
                r.prompt_tokens = a.reported.prompt_tokens;
                r.completion_tokens = a.reported.completion_tokens;
                r.reply = Some(a.text.trim().chars().take(80).collect());
                r.ok = true;
            }
            Err(e) => r.problem = Some(format!("It did not answer. {}", failure_words(&e, used.backend))),
        }
        match (used.backend, &assigned) {
            (BackendKind::BuiltIn, _) => {
                if let Some(c) = used.context_window {
                    r.context = Some(c);
                    r.context_note = "the context Folio loaded the model with".into();
                }
            }
            (_, Some(rm)) => {
                if let Ok((kind, port)) = external(rm) {
                    set_context(&mut r, kind, port, &rm.model);
                }
            }
            _ => {}
        }
        Ok(r)
    }
}

fn set_context(r: &mut ModelTestReport, kind: backends::Kind, port: u16, model: &str) {
    if let Some(c) = backends::context_length(kind, port, model) {
        r.context = Some(c.tokens);
        r.context_note = c.what;
    }
}

/// Why a request got no answer, in words that say what to do. A model server that is not
/// running is the common case (use case: Ollama assigned but not started); the runtime's own
/// words stay at the end for anyone who needs them.
pub fn failure_words(e: &InferError, backend: BackendKind) -> String {
    match e {
        InferError::Http(HttpError::Connect(why)) => {
            let what = match backend {
                BackendKind::Ollama => "Ollama is not running on this computer. Start Ollama",
                BackendKind::LmStudio => "LM Studio's server is not running on this computer. Start its local server",
                BackendKind::BuiltIn => "Folio's model server is not running. Load the model in Models",
            };
            format!("{what}, then ask again. Nothing was sent anywhere else. ({why})")
        }
        InferError::Http(HttpError::TimedOut) => {
            "The model did not answer in time. It may still be loading or the computer may be busy: try again, or choose a smaller model in Models.".into()
        }
        e => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_server_that_is_not_running_is_named_with_what_to_do() {
        let refused = InferError::Http(HttpError::Connect("Connection refused (os error 111)".into()));
        let w = failure_words(&refused, BackendKind::Ollama);
        assert!(
            w.starts_with("Ollama is not running on this computer. Start Ollama, then ask again."),
            "{w}"
        );
        assert!(w.ends_with("(Connection refused (os error 111))"), "{w}");
        assert!(
            failure_words(&refused, BackendKind::LmStudio).starts_with("LM Studio's server is not running")
        );
        assert!(failure_words(&refused, BackendKind::BuiltIn).contains("Load the model in Models"));
        let slow = failure_words(&InferError::Http(HttpError::TimedOut), BackendKind::Ollama);
        assert!(slow.starts_with("The model did not answer in time."), "{slow}");
        assert_eq!(
            failure_words(&InferError::Cancelled, BackendKind::Ollama),
            "the request was cancelled"
        );
    }
}

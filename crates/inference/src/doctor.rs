//! `models.doctor`: is a registered model ready to use, and for what — in plain words.
//!
//! Everything here is read from files on this computer: the model's GGUF header (read again, not
//! taken from the registration), its paired vision projector's header, and the bundled runtime's
//! build record and files. Nothing is loaded or run. Each check says what Folio looked at, what it
//! found, and whether it is fine (`ok`), worth knowing (`warn`), a blocker (`fail`) or something
//! the file does not say (`unknown`). Unknown is never reported as fine.

use csm::ModelFileState;
use serde::Serialize;

use crate::gguf::{estimate, GgufError, GgufInfo, ProjectorInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Warn,
    Fail,
    Unknown,
}

/// One thing the doctor checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Check {
    /// `file`, `header`, `architecture`, `context`, `memory`, `chat_template`, `projector`,
    /// `runtime`.
    pub id: &'static str,
    pub status: Status,
    pub title: String,
    pub detail: String,
}

/// The whole answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub checks: Vec<Check>,
    /// What will work with this model, as things are now.
    pub works: Vec<String>,
    /// What will not, each with the reason.
    pub wont: Vec<String>,
    /// One sentence for the top of the panel.
    pub summary: String,
}

/// The bundled runtime as the build recorded it and as its files are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeFacts {
    /// `None`: this build of Folio has no model runtime.
    pub commit: Option<String>,
    pub source: Option<String>,
    pub files: usize,
    /// The files checked against the build record: `Err` with the reason.
    pub verified: Result<(), String>,
}

/// The paired vision projector, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectorFacts {
    pub file_state: ModelFileState,
    pub header: Result<ProjectorInfo, GgufError>,
}

pub struct Input {
    pub file_state: ModelFileState,
    /// The model's header, read again now.
    pub header: Result<GgufInfo, GgufError>,
    pub projector: Option<ProjectorFacts>,
    pub runtime: RuntimeFacts,
    /// The context Folio would load the model with (its default, capped by the trained size).
    pub default_context: u64,
    /// Memory free right now, in bytes (0 when unknown).
    pub memory_available: u64,
}

/// Architectures that make embeddings (search by meaning), not chat answers.
const EMBEDDING_ARCHS: &[&str] = &[
    "bert",
    "nomic-bert",
    "nomic-bert-moe",
    "neo-bert",
    "jina-bert-v2",
    "t5encoder",
    "modern-bert",
];

/// Chat architectures the pinned llama.cpp build is known to run. Not exhaustive: an
/// architecture outside this list is reported as unknown, not as unsupported.
const KNOWN_ARCHS: &[&str] = &[
    "llama",
    "llama4",
    "deci",
    "falcon",
    "gpt2",
    "gptj",
    "gptneox",
    "mpt",
    "baichuan",
    "starcoder",
    "refact",
    "bloom",
    "stablelm",
    "qwen",
    "qwen2",
    "qwen2moe",
    "qwen2vl",
    "qwen3",
    "qwen3moe",
    "phi2",
    "phi3",
    "phimoe",
    "plamo",
    "codeshell",
    "orion",
    "internlm2",
    "minicpm",
    "minicpm3",
    "gemma",
    "gemma2",
    "gemma3",
    "starcoder2",
    "mamba",
    "xverse",
    "command-r",
    "cohere2",
    "dbrx",
    "olmo",
    "olmo2",
    "olmoe",
    "openelm",
    "arctic",
    "deepseek",
    "deepseek2",
    "chatglm",
    "glm4",
    "bitnet",
    "t5",
    "jais",
    "nemotron",
    "exaone",
    "rwkv6",
    "rwkv7",
    "granite",
    "granitemoe",
    "chameleon",
    "bailingmoe",
    "plm",
    "mistral3",
];

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1_000_000_000.0)
}

fn check(id: &'static str, status: Status, title: impl Into<String>, detail: impl Into<String>) -> Check {
    Check {
        id,
        status,
        title: title.into(),
        detail: detail.into(),
    }
}

/// Examine one model.
pub fn examine(input: &Input) -> Report {
    let mut checks = Vec::new();
    let mut works = Vec::new();
    let mut wont = Vec::new();

    // The file itself.
    let file_ok = match input.file_state {
        ModelFileState::Present => {
            checks.push(check(
                "file",
                Status::Ok,
                "Model file",
                "The file is where it was registered and has not changed.",
            ));
            true
        }
        ModelFileState::Changed => {
            checks.push(check(
                "file",
                Status::Fail,
                "Model file",
                "The file has changed since it was registered (its size or date differs). Register it again so Folio reads it afresh.",
            ));
            false
        }
        ModelFileState::Missing => {
            checks.push(check(
                "file",
                Status::Fail,
                "Model file",
                "The file is no longer where it was registered. Put it back or register it from its new place.",
            ));
            false
        }
    };

    // The runtime.
    let runtime_ok = match (&input.runtime.commit, &input.runtime.verified) {
        (None, _) => {
            checks.push(check(
                "runtime",
                Status::Fail,
                "Model runtime",
                "This copy of Folio has no model runtime installed, so no local model can run here.",
            ));
            false
        }
        (Some(c), Ok(())) => {
            checks.push(check(
                "runtime",
                Status::Ok,
                format!("Model runtime: llama.cpp build {c}"),
                format!(
                    "Built from {}; all {} of its files match what was built.",
                    input.runtime.source.as_deref().unwrap_or("the pinned source"),
                    input.runtime.files
                ),
            ));
            true
        }
        (Some(c), Err(why)) => {
            checks.push(check(
                "runtime",
                Status::Fail,
                format!("Model runtime: llama.cpp build {c}"),
                format!("{why}. Folio will not start it; reinstall Folio."),
            ));
            false
        }
    };

    // The header.
    let info = match &input.header {
        Ok(i) => {
            checks.push(check(
                "header",
                Status::Ok,
                "Model header",
                format!(
                    "A GGUF version {} file{}{}, {} weights in {} tensors.",
                    i.version,
                    i.name
                        .as_deref()
                        .map(|n| format!(" named \u{201c}{n}\u{201d}"))
                        .unwrap_or_default(),
                    i.file_type
                        .as_deref()
                        .map(|q| format!(" ({q})"))
                        .unwrap_or_default(),
                    i.parameters,
                    i.tensor_count
                ),
            ));
            Some(i)
        }
        Err(e) => {
            checks.push(check(
                "header",
                Status::Fail,
                "Model header",
                format!("Folio could not read the header: {e}. The runtime would not load it either."),
            ));
            None
        }
    };

    let Some(info) = info else {
        wont.push("Nothing: the model file's header cannot be read.".into());
        return finish(checks, works, wont);
    };

    let embedding_model = EMBEDDING_ARCHS.contains(&info.architecture.as_str());
    let arch = &info.architecture;
    if embedding_model {
        checks.push(check(
            "architecture",
            Status::Ok,
            format!("Architecture: {arch}"),
            "An embedding model: it turns passages into vectors for search by meaning. It does not write answers.",
        ));
    } else if KNOWN_ARCHS.contains(&arch.as_str()) {
        checks.push(check(
            "architecture",
            Status::Ok,
            format!("Architecture: {arch}"),
            "The bundled runtime runs this kind of model.",
        ));
    } else {
        checks.push(check(
            "architecture",
            Status::Unknown,
            format!("Architecture: {arch}"),
            "Folio does not know whether the bundled runtime supports this architecture. Loading the model will tell; if it fails, the runtime does not.",
        ));
    }

    // Context length.
    let context = info
        .trained_context
        .map_or(input.default_context, |t| t.min(input.default_context));
    match info.trained_context {
        Some(t) if t < 2048 => checks.push(check(
            "context",
            Status::Warn,
            format!("Context: {t} tokens"),
            "The model was trained on short texts. Long passages and whole sources will not fit in one question.",
        )),
        Some(t) => checks.push(check(
            "context",
            Status::Ok,
            format!("Context: {t} tokens"),
            format!("Folio loads it with {context} tokens (you can choose more, up to {t}, if memory allows)."),
        )),
        None => checks.push(check(
            "context",
            Status::Unknown,
            "Context: not stated",
            format!("The file does not say how long a text it was trained on. Folio loads it with {context} tokens; answers past what it was trained on may degrade."),
        )),
    }

    // Memory at that context.
    let est = estimate(info, context);
    let fits = input.memory_available == 0 || est.total_bytes <= input.memory_available;
    checks.push(check(
        "memory",
        if input.memory_available == 0 {
            Status::Unknown
        } else if fits {
            Status::Ok
        } else {
            Status::Warn
        },
        format!("Memory: about {} at {context} tokens", gb(est.total_bytes)),
        if input.memory_available == 0 {
            "Folio could not tell how much memory is free right now (an estimate, not a measurement)."
                .to_string()
        } else if fits {
            format!(
                "{} is free now. (An estimate; a benchmark measures it.)",
                gb(input.memory_available)
            )
        } else {
            format!(
                "Only {} is free now. Close other programs or choose a smaller context or a smaller model.",
                gb(input.memory_available)
            )
        },
    ));

    // Chat template.
    let template_ok = info.has_chat_template;
    if embedding_model {
        // Not needed.
    } else if info.has_chat_template {
        checks.push(check(
            "chat_template",
            Status::Ok,
            "Chat template",
            match &info.chat_template_family {
                Some(f) => format!("The file carries its chat template ({f}); the runtime uses it to separate your words from the model's."),
                None => "The file carries its chat template; the runtime uses it to separate your words from the model's. (Folio does not recognise its family, which does not matter.)".to_string(),
            },
        ));
    } else {
        checks.push(check(
            "chat_template",
            Status::Fail,
            "Chat template",
            "The file has no chat template, so the runtime cannot tell where your words end and the model's begin. Answers would be unreliable. Use a chat (\u{201c}instruct\u{201d}) version of this model.",
        ));
    }

    let ready = file_ok && runtime_ok;
    let can_chat = ready && !embedding_model && template_ok;

    // Vision projector.
    let mut can_see = false;
    match &input.projector {
        None if embedding_model => {}
        None => checks.push(check(
            "projector",
            Status::Warn,
            "Vision projector",
            "None is paired with this model, so it cannot read pictures. Pair its \u{201c}mmproj\u{201d} file to use it with Glass Screen.",
        )),
        Some(p) => {
            let (status, detail) = match (&p.file_state, &p.header) {
                (ModelFileState::Missing, _) => (
                    Status::Fail,
                    "The paired projector file is no longer where it was. Pair it again.".to_string(),
                ),
                (ModelFileState::Changed, _) => (
                    Status::Fail,
                    "The paired projector file has changed since it was paired. Pair it again.".to_string(),
                ),
                (_, Err(e)) => (Status::Fail, format!("Folio could not read the projector's header: {e}.")),
                (_, Ok(h)) => match h.projection_dim {
                    Some(d) if d == info.embedding => (
                        Status::Ok,
                        format!(
                            "A vision projector{} whose output width ({d}) matches this model.",
                            h.projector_type.as_deref().map(|t| format!(" ({t})")).unwrap_or_default()
                        ),
                    ),
                    Some(d) => (
                        Status::Fail,
                        format!(
                            "The projector hands over {d}-wide vectors but this model takes {}-wide ones: they were not made for each other, and pictures would fail to load. Pair the projector made for this model.",
                            info.embedding
                        ),
                    ),
                    None => (
                        Status::Unknown,
                        "A vision projector, but its file does not say its output width, so Folio cannot check it belongs to this model. Loading it will tell.".to_string(),
                    ),
                },
            };
            can_see = can_chat && matches!(status, Status::Ok | Status::Unknown);
            checks.push(check("projector", status, "Vision projector", detail));
        }
    }

    // What works.
    if !ready {
        wont.push(if file_ok {
            "Nothing yet: the model runtime cannot start (see above).".to_string()
        } else {
            "Nothing yet: the model file must be put back or registered again.".to_string()
        });
        return finish(checks, works, wont);
    }
    if embedding_model {
        works.push("Search by meaning (assign it as the embeddings model).".into());
        wont.push("Writing help, Learning and Review: an embedding model does not write answers.".into());
        wont.push("Glass Screen: an embedding model cannot read pictures.".into());
        return finish(checks, works, wont);
    }
    if can_chat {
        works.push("Writing help, Learning and Review in the assistant.".into());
        if context >= 8192 {
            works.push("Long passages in one question.".into());
        } else {
            wont.push(format!(
                "Very long passages in one question: Folio loads it with {context} tokens, so the assistant picks the most relevant passages instead."
            ));
        }
    } else {
        wont.push("Writing help, Learning and Review: the file has no chat template.".into());
    }
    if can_see {
        works.push("Glass Screen: reading figures (always shown as a suggestion, never a fact).".into());
    } else if input.projector.is_none() {
        wont.push("Glass Screen: no vision projector is paired.".into());
    } else {
        wont.push("Glass Screen: the vision projector cannot be used (see above).".into());
    }
    if !fits {
        wont.push("Loading right now at that context: not enough free memory.".into());
    }
    finish(checks, works, wont)
}

fn finish(checks: Vec<Check>, works: Vec<String>, wont: Vec<String>) -> Report {
    let fails = checks.iter().filter(|c| c.status == Status::Fail).count();
    let summary = if works.is_empty() {
        "Not ready: see what needs fixing below.".to_string()
    } else if fails == 0 {
        format!("Ready for {}.", lower_first(&works[0]).trim_end_matches('.'))
    } else {
        format!(
            "Ready for {}, but {fails} thing{} need{} fixing for the rest.",
            lower_first(&works[0]).trim_end_matches('.'),
            if fails == 1 { "" } else { "s" },
            if fails == 1 { "s" } else { "" }
        )
    };
    Report {
        checks,
        works,
        wont,
        summary,
    }
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        // Keep proper names ("Glass Screen") as they are.
        Some(f) if s.starts_with("Writing") || s.starts_with("Search") || s.starts_with("Long") => {
            f.to_lowercase().chain(c).collect()
        }
        _ => s.to_string(),
    }
}

//! The local AI assistant's records: sessions, every exchange (prompt, the exact context supplied,
//! the full answer, usage as reported), the grounding check Folio runs on each answer, and the
//! lifecycle of every suggestion.
//!
//! The model never records anything itself. Folio records what it sent and what came back, then
//! checks the answer: quoted words must be in the passages supplied, statements may only cite
//! passages that were supplied, and an answer with nothing behind it says "not found in your
//! sources". Figures a runtime does not report are `None` ("not reported"), never estimated.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TextLocator, TimestampMs};

/// What the student is using the assistant for in this session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum AssistMode {
    Research,
    Reasoning,
    Writing,
    Citation,
    Learning,
    Review,
    /// Glass Screen reading a figure with a local vision model. Opened by Folio itself, one
    /// session per reading; never started from the Assistant panel.
    Vision,
}

impl AssistMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Research => "research",
            Self::Reasoning => "reasoning",
            Self::Writing => "writing",
            Self::Citation => "citation",
            Self::Learning => "learning",
            Self::Review => "review",
            Self::Vision => "vision",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "research" => Self::Research,
            "reasoning" => Self::Reasoning,
            "writing" => Self::Writing,
            "citation" => Self::Citation,
            "learning" => Self::Learning,
            "review" => Self::Review,
            "vision" => Self::Vision,
            _ => return None,
        })
    }
}

/// Which local runtime answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum BackendKind {
    /// Folio's own pinned llama.cpp server.
    BuiltIn,
    /// Ollama on this computer (127.0.0.1).
    Ollama,
    /// LM Studio (or another OpenAI-compatible server) on this computer (127.0.0.1).
    LmStudio,
}

/// The model that answered, as the runtime named it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelUsed {
    pub backend: BackendKind,
    pub model: String,
    /// The model's version or digest when the runtime reports one.
    pub version: Option<String>,
    pub temperature: f32,
    pub max_tokens: u32,
    /// The context window the runtime was started with, when known.
    #[ts(type = "number | null")]
    pub context_window: Option<u64>,
}

/// Usage as the runtime reported it. `None` means "not reported", never zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Usage {
    #[ts(type = "number | null")]
    pub prompt_tokens: Option<u64>,
    #[ts(type = "number | null")]
    pub completion_tokens: Option<u64>,
    /// Inference time measured by Folio around the request (always known).
    #[ts(type = "number")]
    pub elapsed_ms: u64,
}

/// How a statement in an answer relates to the sources, as the model labelled it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StatementLabel {
    Documented,
    Interpretation,
    Synthesis,
    Inference,
    Hypothesis,
    Unverified,
}

/// One source passage supplied to the model, numbered as data (never as instructions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Passage {
    /// The number the model sees (1-based).
    pub n: u32,
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub asset_name: String,
    pub seq: u32,
    pub locator: TextLocator,
    pub text: String,
    /// SHA-256 of `text`, checked against the stored passage when the exchange is recorded.
    pub digest: String,
}

/// A statement after Folio checked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckedStatement {
    pub text: String,
    pub label: StatementLabel,
    /// Passage numbers it cites that were really supplied.
    pub passages: Vec<u32>,
    /// Words the model says it quotes.
    pub quote: Option<String>,
    /// Whether those words are in a cited passage, word for word (whitespace aside).
    pub quote_found: Option<bool>,
    /// False when it cites nothing supplied (or a documented statement cites nothing at all).
    pub supported: bool,
    /// What Folio found wrong, in words.
    pub problems: Vec<String>,
}

/// The whole answer after the check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckedAnswer {
    pub statements: Vec<CheckedStatement>,
    /// True when nothing in the supplied passages supports the answer.
    pub not_found: bool,
    /// The model's answer could not be read as the required form; `raw` keeps what it wrote.
    pub unreadable: bool,
    /// Suggested wording (writing mode), always a suggestion until the student accepts it.
    pub suggestion: Option<String>,
}

/// One message in a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AiMessageView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Message>,
    pub seq: u32,
    /// "student" or "assistant".
    pub role: String,
    /// Removed (None) when the student deleted the session.
    pub content: Option<String>,
    /// The passages supplied with this question (assistant messages).
    pub context: Vec<Passage>,
    pub answer: Option<CheckedAnswer>,
    pub usage: Option<Usage>,
    pub error: Option<String>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// A recorded session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AiSessionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::AiSession>,
    pub mode: AssistMode,
    pub model: ModelUsed,
    #[ts(type = "number")]
    pub started_at: TimestampMs,
    #[ts(type = "number | null")]
    pub ended_at: Option<TimestampMs>,
    /// When the student deleted it: contents are gone, the fact stays.
    #[ts(type = "number | null")]
    pub deleted_at: Option<TimestampMs>,
    pub exchanges: u32,
    #[ts(type = "number | null")]
    pub prompt_tokens: Option<u64>,
    #[ts(type = "number | null")]
    pub completion_tokens: Option<u64>,
    #[ts(type = "number")]
    pub inference_ms: u64,
    pub messages: Vec<AiMessageView>,
    pub revision: Revision,
}

/// Where a suggestion is in its life. Each step is its own audited event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SuggestionState {
    Generated,
    Viewed,
    Accepted,
    PartiallyAccepted,
    Modified,
    Rejected,
    Incorporated,
}

impl SuggestionState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generated => "generated",
            Self::Viewed => "viewed",
            Self::Accepted => "accepted",
            Self::PartiallyAccepted => "partially_accepted",
            Self::Modified => "modified",
            Self::Rejected => "rejected",
            Self::Incorporated => "incorporated",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "generated" => Self::Generated,
            "viewed" => Self::Viewed,
            "accepted" => Self::Accepted,
            "partially_accepted" => Self::PartiallyAccepted,
            "modified" => Self::Modified,
            "rejected" => Self::Rejected,
            "incorporated" => Self::Incorporated,
            _ => return None,
        })
    }
}

/// A suggestion the assistant made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SuggestionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::AiSuggestion>,
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    /// The suggested text (None after the session was deleted).
    pub text: Option<String>,
    pub state: SuggestionState,
    /// The part the student kept, as character offsets into `text` (partial acceptance).
    pub accepted_span: Option<(u32, u32)>,
    /// The student's own version after modifying it.
    pub modified_text: Option<String>,
    /// The document segment it went into, once incorporated.
    pub segment_id: Option<String>,
    pub reason: Option<String>,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `assistant.start` (window → host): open a session in this mode with the model assigned to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StartAssist {
    pub mode: AssistMode,
}

/// `assistant.ask` (window → host): ask within a session. The host finds the passages, calls the
/// local model, and records the exchange.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AskAssist {
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    pub question: String,
    /// Limit retrieval to these files (empty: the whole project).
    #[serde(default)]
    #[ts(as = "Vec<String>")]
    pub scope: Vec<crate::Id<crate::kinds::SourceAsset>>,
}

/// `ai.suggestion.*` (student; target: the suggestion).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SuggestionStep {
    /// For `partially_accepted`: the kept span in `text`.
    #[serde(default)]
    pub span: Option<(u32, u32)>,
    /// For `modified`: your version.
    #[serde(default)]
    pub text: Option<String>,
    /// For `incorporated`: the document segment.
    #[serde(default)]
    pub segment_id: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Which model does which job. Stored in app settings; the student sets it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ModelRoles {
    #[serde(default)]
    pub writing: Option<RoleModel>,
    #[serde(default)]
    pub reasoning: Option<RoleModel>,
    #[serde(default)]
    pub vision: Option<RoleModel>,
    #[serde(default)]
    pub embeddings: Option<RoleModel>,
}

/// One role's model: the built-in runtime's loaded model, or a named model on a local runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RoleModel {
    pub backend: BackendKind,
    /// Model name as the runtime knows it (ignored for the built-in runtime: the loaded model).
    #[serde(default)]
    pub model: String,
    /// Port on 127.0.0.1 (Ollama 11434, LM Studio 1234 by default). Other hosts are refused.
    #[serde(default)]
    pub port: Option<u16>,
}

/// `models.roles` answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelRolesView {
    pub roles: ModelRoles,
    pub revision: Revision,
}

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
    /// Why it was chosen: by its words, its meaning (embeddings), or both, with its ranks.
    /// Absent on exchanges recorded before ranking was recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub why: Option<PassageWhy>,
}

/// Which ranking chose a passage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RankSource {
    /// The word search (full-text index) found it.
    Words,
    /// Its embedding was close to the question's.
    Meaning,
    /// Both.
    Both,
}

/// How a passage ranked, as computed by Folio (deterministic for the same index and vectors).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageWhy {
    pub source: RankSource,
    /// 1-based rank in the word search, when it found it.
    pub words_rank: Option<u32>,
    /// 1-based rank by meaning, when embeddings were used and it ranked.
    pub meaning_rank: Option<u32>,
    /// Cosine similarity to the question in thousandths (-1000..1000), when embeddings were used.
    pub similarity_milli: Option<i32>,
}

/// How the passages for one question were found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum RetrievalMethod {
    /// Word search and embeddings, ranks fused.
    Hybrid,
    /// Word search only.
    Words,
}

/// What retrieval did for one question, recorded with the exchange and shown under the answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RetrievalNote {
    pub method: RetrievalMethod,
    /// The embedding model used (`backend:name[@version]`), when one was.
    pub embedding_model: Option<String>,
    /// Why only words were used, in words (no model assigned, model unreachable…).
    pub note: Option<String>,
    /// Passages in scope that had no vector yet and so were ranked by words only.
    pub unembedded: u32,
}

/// How an exchange ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExchangeOutcome {
    /// The model finished; Folio checked the answer.
    Complete,
    /// The student stopped it: what arrived is kept, marked partial, and never checked.
    Cancelled,
    /// The runtime failed or refused (`error` says why).
    Failed,
}

/// One paragraph of the student's paper given to Review, numbered as data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PaperParagraph {
    pub n: u32,
    pub segment_id: String,
    pub text: String,
}

/// The paper (and assignment instructions) a Review exchange read, exactly as sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PaperContext {
    #[ts(type = "string")]
    pub document_id: crate::Id<crate::kinds::Document>,
    pub document_name: String,
    /// The saved version that was read.
    #[ts(type = "number")]
    pub revision: u64,
    pub paragraphs: Vec<PaperParagraph>,
    /// Paragraphs left out because the paper was longer than the model's budget.
    pub omitted: u32,
    /// The assignment instructions the student gave, when any.
    pub instructions: Option<String>,
    /// Where those instructions came from: the project's stored assignment details, or typed
    /// for this question (an override). Absent on exchanges recorded before it was kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub instructions_from: Option<InstructionsFrom>,
}

/// Where Review's assignment instructions came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InstructionsFrom {
    /// The project's assignment details, as stored when the question was asked.
    Project,
    /// Typed for this question, in place of the stored ones.
    Question,
}

/// What a Review finding is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewKind {
    Requirement,
    Argument,
    Evidence,
    Citation,
    Organisation,
    Clarity,
}

/// How much a finding matters, as the model rated it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewSeverity {
    Problem,
    Concern,
    Strength,
}

/// A Review finding after Folio checked where it points. Never a rewrite of the paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviewFinding {
    pub kind: ReviewKind,
    pub severity: ReviewSeverity,
    /// The paper paragraph it is about (None: the paper as a whole).
    pub paragraph: Option<u32>,
    pub segment_id: Option<String>,
    pub text: String,
    /// Source passages it cites that were really supplied.
    pub passages: Vec<u32>,
    pub quote: Option<String>,
    /// Whether the quoted words are in that paragraph or a cited passage, word for word.
    pub quote_found: Option<bool>,
    pub problems: Vec<String>,
}

/// What kind of question Learning mode asks the student.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QuestionKind {
    /// Checks understanding of what was explained.
    Check,
    /// Asks the student to think about their own position.
    Reflect,
    /// Asks them to apply it to their topic.
    Apply,
}

/// A question for the student (Learning mode).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LearningQuestion {
    pub text: String,
    pub kind: QuestionKind,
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
    /// Learning mode: questions for the student (an answer there is explanation plus questions).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<LearningQuestion>>", optional)]
    pub questions: Vec<LearningQuestion>,
    /// Review mode: labelled findings about the paper (never a rewrite).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<ReviewFinding>>", optional)]
    pub findings: Vec<ReviewFinding>,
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
    /// How the exchange ended (assistant messages recorded since streaming; absent before).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub outcome: Option<ExchangeOutcome>,
    /// How its passages were found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub retrieval: Option<RetrievalNote>,
    /// Review mode: the paper as it was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub paper: Option<PaperContext>,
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
    /// Review mode: the paper to review (default: the most recently saved active paper).
    #[serde(default)]
    #[ts(optional, type = "string | null")]
    pub document_id: Option<crate::Id<crate::kinds::Document>>,
    /// Review mode: the assignment instructions to review against, as the student gives them.
    #[serde(default)]
    #[ts(optional)]
    pub instructions: Option<String>,
}

/// `assistant.stop` (window → host): stop the answer being written in this session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct StopAssist {
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
}

/// One piece of an answer as it arrives (`assistant://delta`). Not a record: the exchange is
/// recorded when it ends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssistDelta {
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    /// Text that arrived since the last piece.
    pub text: String,
}

/// `models.test` answer: a role's model loaded or pinged with a tiny prompt. Every figure is
/// as the runtime reported it; `None` is "not reported".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ModelTestReport {
    pub role: String,
    pub ok: bool,
    pub backend: Option<BackendKind>,
    pub model: Option<String>,
    /// Time Folio measured from sending the request to the whole answer.
    #[ts(type = "number | null")]
    pub latency_ms: Option<u64>,
    #[ts(type = "number | null")]
    pub context: Option<u64>,
    /// What the context figure is, in words, or why there is none.
    pub context_note: String,
    #[ts(type = "number | null")]
    pub prompt_tokens: Option<u64>,
    #[ts(type = "number | null")]
    pub completion_tokens: Option<u64>,
    /// Embeddings: the vector length.
    pub dimensions: Option<u32>,
    /// The model's reply to the tiny prompt (cut short).
    pub reply: Option<String>,
    pub problem: Option<String>,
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

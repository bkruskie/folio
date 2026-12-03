//! Provenance: how the work was done (work sessions, recording pauses, milestones, research
//! activity), how the student's understanding developed (learning records), and the timeline,
//! trace and reports built from them.
//!
//! What Folio records here is observable activity *inside Folio*: the kind of activity, never its
//! content, and never anything outside the app. Time is a record of activity, not a measure of
//! effort. Every figure in a report comes from a recorded event; what was not recorded is shown as
//! unknown.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{ActivityEntry, Basis, TimestampMs};

/// The kind of activity the window reports in a heartbeat. Kind only: no text, no keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ActivityKind {
    Writing,
    Reading,
    Research,
    Ai,
    Citations,
    Other,
}

impl ActivityKind {
    pub const ALL: [ActivityKind; 6] = [
        Self::Writing,
        Self::Reading,
        Self::Research,
        Self::Ai,
        Self::Citations,
        Self::Other,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Writing => "writing",
            Self::Reading => "reading",
            Self::Research => "research",
            Self::Ai => "ai",
            Self::Citations => "citations",
            Self::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// `activity.heartbeat` (student's window): "I am active doing this kind of thing now".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct Heartbeat {
    pub kind: ActivityKind,
}

/// Active time spent on one kind of activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KindTime {
    pub kind: ActivityKind,
    #[ts(type = "number")]
    pub active_ms: i64,
}

/// A work session: a run of activity with no gap longer than the idle threshold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkSessionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Session>,
    #[ts(type = "number")]
    pub started_at: TimestampMs,
    /// The last activity seen in the session.
    #[ts(type = "number")]
    pub last_at: TimestampMs,
    /// Set once the session is over (a gap longer than the threshold, or a pause).
    #[ts(type = "number | null")]
    pub ended_at: Option<TimestampMs>,
    /// Time between activity reports no longer than the threshold. Never "window open" time.
    #[ts(type = "number")]
    pub active_ms: i64,
    /// From first to last activity.
    #[ts(type = "number")]
    pub elapsed_ms: i64,
    pub by_kind: Vec<KindTime>,
}

/// A recording pause: disclosed with its length; nothing about activity during it is recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PauseView {
    #[ts(type = "number")]
    pub started_at: TimestampMs,
    #[ts(type = "number | null")]
    pub ended_at: Option<TimestampMs>,
    pub reason: Option<String>,
}

/// Work-process summary for a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WorkSummary {
    #[ts(type = "number")]
    pub idle_threshold_ms: i64,
    pub recording_paused: bool,
    pub sessions: Vec<WorkSessionView>,
    #[ts(type = "number")]
    pub active_ms: i64,
    pub by_kind: Vec<KindTime>,
    /// From the first recorded activity in the project to the last.
    #[ts(type = "number | null")]
    pub first_activity_at: Option<TimestampMs>,
    #[ts(type = "number | null")]
    pub last_activity_at: Option<TimestampMs>,
    pub pauses: Vec<PauseView>,
    #[ts(type = "number")]
    pub paused_ms: i64,
}

/// `recording.pause` (student): stop activity and research tracking until resumed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct PauseRecording {
    #[serde(default)]
    pub reason: Option<String>,
}

/// `work.settings.set` (student): the idle threshold, 30 s to 30 min.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetIdleThreshold {
    #[ts(type = "number")]
    pub idle_threshold_ms: i64,
}

/// The milestones a project goes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MilestoneKind {
    ResearchStarted,
    ResearchComplete,
    OutlineEstablished,
    FirstDraft,
    EvidenceReview,
    MajorRevision,
    FinalReview,
    SubmissionCopy,
    // Observed only: derived from the record, never marked by hand.
    FirstSourceImported,
    FirstEvidenceSaved,
    FirstClaim,
    FirstWriting,
    FirstAiSession,
    FirstExport,
}

impl MilestoneKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ResearchStarted => "research_started",
            Self::ResearchComplete => "research_complete",
            Self::OutlineEstablished => "outline_established",
            Self::FirstDraft => "first_draft",
            Self::EvidenceReview => "evidence_review",
            Self::MajorRevision => "major_revision",
            Self::FinalReview => "final_review",
            Self::SubmissionCopy => "submission_copy",
            Self::FirstSourceImported => "first_source_imported",
            Self::FirstEvidenceSaved => "first_evidence_saved",
            Self::FirstClaim => "first_claim",
            Self::FirstWriting => "first_writing",
            Self::FirstAiSession => "first_ai_session",
            Self::FirstExport => "first_export",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::ResearchStarted,
            Self::ResearchComplete,
            Self::OutlineEstablished,
            Self::FirstDraft,
            Self::EvidenceReview,
            Self::MajorRevision,
            Self::FinalReview,
            Self::SubmissionCopy,
            Self::FirstSourceImported,
            Self::FirstEvidenceSaved,
            Self::FirstClaim,
            Self::FirstWriting,
            Self::FirstAiSession,
            Self::FirstExport,
        ]
        .into_iter()
        .find(|k| k.as_str() == s)
    }
    /// Milestones the student marks; the rest are observed from the record.
    pub fn markable(self) -> bool {
        matches!(
            self,
            Self::ResearchStarted
                | Self::ResearchComplete
                | Self::OutlineEstablished
                | Self::FirstDraft
                | Self::EvidenceReview
                | Self::MajorRevision
                | Self::FinalReview
                | Self::SubmissionCopy
        )
    }
}

/// A milestone: marked by the student (declared) or found in the record (observed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MilestoneView {
    pub kind: MilestoneKind,
    pub basis: Basis,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub note: Option<String>,
}

/// `milestone.mark` (student).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MarkMilestone {
    pub kind: MilestoneKind,
    #[serde(default)]
    pub note: Option<String>,
}

/// What the student did with a source while researching (observable activity, not content).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export)]
pub enum ResearchActivity {
    SourceOpened {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
    },
    PageViewed {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
        page: u32,
    },
    /// A highlight without saving evidence: where, not what.
    PassageHighlighted {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
        char_start: u32,
        char_end: u32,
    },
    SourceSetAside {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
        /// `irrelevant`, `unreliable`, `duplicate`, `later` or the student's own word.
        reason: String,
    },
    SourceRestored {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
    },
    SourcesCompared {
        #[ts(as = "Vec<String>")]
        asset_ids: Vec<crate::Id<crate::kinds::SourceAsset>>,
        #[serde(default)]
        note: Option<String>,
    },
}

/// How a source was used while researching, summed from research activity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceUse {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub name: String,
    pub opened: u32,
    pub pages_viewed: u32,
    pub highlights: u32,
    pub evidence: u32,
    pub claims: u32,
    /// Set aside with this reason (latest), if it is set aside now.
    pub set_aside: Option<String>,
}

// ---------------------------------------------------------------------------------------------
// Learning

/// What kind of learning entry this is. Every one is the student's own record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LearningKind {
    /// "What I think now": a snapshot of the student's position.
    Position,
    Reflection,
    /// What the student used to think, and what they think now.
    Misconception,
    /// The student explains something in their own words. A self-check, never a grade.
    SelfCheck,
}

impl LearningKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::Reflection => "reflection",
            Self::Misconception => "misconception",
            Self::SelfCheck => "self_check",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "position" => Self::Position,
            "reflection" => Self::Reflection,
            "misconception" => Self::Misconception,
            "self_check" => Self::SelfCheck,
            _ => return None,
        })
    }
}

/// One learning entry. Entries are never edited; a new one records a change of mind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LearningEntryView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Reflection>,
    pub kind: LearningKind,
    pub text: String,
    /// For a misconception: what the student used to think. For a self-check: the prompt.
    pub before: Option<String>,
    #[ts(type = "string | null")]
    pub concept_id: Option<crate::Id<crate::kinds::Concept>>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `learning.record` (student).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RecordLearning {
    pub kind: LearningKind,
    pub text: String,
    #[serde(default)]
    pub before: Option<String>,
    #[serde(default)]
    #[ts(type = "string | null")]
    pub concept_id: Option<crate::Id<crate::kinds::Concept>>,
}

/// A concept: a term and the student's own definition, with the sources it came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConceptView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Concept>,
    pub term: String,
    pub definition: String,
    #[ts(as = "Vec<String>")]
    pub source_ids: Vec<crate::Id<crate::kinds::Source>>,
    /// Earlier definitions, oldest first.
    pub earlier: Vec<String>,
    /// Where the student met the term: a passage of a source or the paper, an assistant's
    /// answer, a lecture, or their own idea.
    pub origin: Option<crate::ConceptOrigin>,
    /// How Folio knows the origin (`observed`: in a record Folio checked; `declared`: the
    /// student said so).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_basis: Option<crate::Basis>,
    /// Where it was met, in words ("page 4 of Smith 2020", "the assistant's answer", "a lecture:
    /// Week 3"), with the marked words when Folio has them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_words: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub origin_excerpt: Option<String>,
    /// The Reference panel entry the student linked (dictionary, pack entry or article).
    pub reference: Option<crate::CiteEntry>,
    /// Links to source passages (definitions), sources, claims, other concepts and questions.
    pub links: Vec<crate::LearningLinkView>,
    pub revision: crate::Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `learning.concept.add` (student) and `learning.concept.update` (target: concept, revision).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ConceptInput {
    pub term: String,
    pub definition: String,
    #[serde(default)]
    #[ts(as = "Vec<String>")]
    pub source_ids: Vec<crate::Id<crate::kinds::Source>>,
    /// Where the term was marked (add only; kept as first marked).
    #[serde(default)]
    #[ts(optional)]
    pub origin: Option<crate::ConceptOrigin>,
    /// The Reference panel entry to link (`null` removes the link on update).
    #[serde(default)]
    #[ts(optional)]
    pub reference: Option<crate::CiteEntry>,
    /// Update only: the earlier definition was a misunderstanding. Folio records a corrected
    /// misconception (before: the earlier definition; now: the new one) with this note.
    #[serde(default)]
    #[ts(optional)]
    pub corrects_misconception: Option<bool>,
    #[serde(default)]
    #[ts(optional)]
    pub why_changed: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QuestionStatus {
    Open,
    Answered,
    Dropped,
}

impl QuestionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Answered => "answered",
            Self::Dropped => "dropped",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "open" => Self::Open,
            "answered" => Self::Answered,
            "dropped" => Self::Dropped,
            _ => return None,
        })
    }
}

/// An open question the student is pursuing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct QuestionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Question>,
    pub text: String,
    pub status: QuestionStatus,
    pub note: Option<String>,
    /// A question to answer, or something the student is still unsure about.
    pub kind: crate::InquiryKind,
    /// What it is about: concepts, claims, sources, evidence.
    pub links: Vec<crate::LearningLinkView>,
    pub revision: crate::Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `learning.question.set_status` (student; target: the question and revision).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetQuestionStatus {
    pub status: QuestionStatus,
    #[serde(default)]
    pub note: Option<String>,
}

/// The assistant noticed something that *may* show a change of position. Only a suggestion: the
/// student says whether it is right and what it means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PositionSuggestionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Reflection>,
    pub note: String,
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    /// Waiting, or the student's answer.
    pub decided: Option<bool>,
    pub student_note: Option<String>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// Everything the Learning view shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LearningView {
    pub entries: Vec<LearningEntryView>,
    pub concepts: Vec<ConceptView>,
    pub questions: Vec<QuestionView>,
    pub suggestions: Vec<PositionSuggestionView>,
    /// Connections the assistant suggested (and the student's answers).
    pub connections: Vec<crate::ConnectionSuggestionView>,
    /// The student chose to include the learning review in the reports.
    pub review_shared: bool,
}

// ---------------------------------------------------------------------------------------------
// Timeline, trace, reports

/// Which strand of the work an event belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Strand {
    Research,
    Writing,
    Ai,
    Claims,
    Learning,
    Work,
    Project,
}

/// One event on the project timeline (from the hash-chained record).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TimelineEntry {
    pub strand: Strand,
    pub entry: ActivityEntry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Timeline {
    pub entries: Vec<TimelineEntry>,
    pub truncated: bool,
}

/// A node in a trace: a record and how Folio knows the link to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TraceNode {
    /// `source`, `file`, `evidence`, `claim`, `segment`, `ai_session`, `ai_suggestion`.
    pub kind: String,
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TraceEdge {
    pub from: String,
    pub to: String,
    /// `from_file`, `cites`, `supports`, `challenges`, `qualifies`, `rests_on`, `quoted_in`,
    /// `revision_of`, `suggested_by`, …
    pub relation: String,
    pub basis: Basis,
}

/// A record and everything it connects to, with the events that touched them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Trace {
    pub root: String,
    pub nodes: Vec<TraceNode>,
    pub edges: Vec<TraceEdge>,
    pub events: Vec<ActivityEntry>,
    /// Parts of the record this trace could not look at yet (e.g. the editor's history is not in
    /// this project), said plainly.
    pub not_available: Vec<String>,
}

/// A rendered report: Markdown and HTML of the same content, from recorded events only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RenderedReport {
    pub title: String,
    pub markdown: String,
    pub html: String,
    /// The record's fingerprint (last hash of the chain) when the report was made.
    pub fingerprint: String,
    pub record_intact: bool,
}

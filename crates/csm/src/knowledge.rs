//! Knowledge development (spec §11–12): concepts marked in sources or the paper, their links to
//! passages, sources, claims and questions; connections Folio computes between sources; the
//! assistant's suggested connections; and the learning review.
//!
//! Everything here is either the student's own record (declared), counted by Folio from stored
//! records by a stated rule (observed), or the assistant's suggestion (suggested) that counts for
//! nothing until the student accepts it. Nothing here is a score, a grade or a measure of mastery.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Basis, ClaimKind, StatementLabel, TimestampMs};

/// Where the student marked a term as a concept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
#[ts(export)]
pub enum ConceptOrigin {
    /// Words in a source's text (characters, as the evidence locators count them).
    Source {
        #[ts(type = "string")]
        asset_id: crate::Id<crate::kinds::SourceAsset>,
        char_start: u32,
        char_end: u32,
        #[serde(default)]
        page: Option<u32>,
    },
    /// Words in a passage of the paper.
    Paper {
        #[ts(type = "string")]
        document_id: crate::Id<crate::kinds::Document>,
        segment_id: String,
    },
    /// An explanation the assistant gave in a recorded answer (the term must be in it; checked).
    Assistant {
        #[ts(type = "string")]
        session_id: crate::Id<crate::kinds::AiSession>,
        message_id: String,
    },
    /// A lecture or class, in the student's words ("Week 3 lecture on deterrence").
    Lecture { note: String },
    /// The student's own idea: they met it first in their own thinking.
    OwnIdea {
        #[serde(default)]
        note: Option<String>,
    },
}

impl ConceptOrigin {
    /// How Folio knows where the concept was met: `observed` when the words are in a stored
    /// record Folio checked (a source's text, the saved paper, a recorded answer), `declared`
    /// when the student said so (a lecture, their own idea).
    pub fn basis(&self) -> Basis {
        match self {
            Self::Source { .. } | Self::Paper { .. } | Self::Assistant { .. } => Basis::Observed,
            Self::Lecture { .. } | Self::OwnIdea { .. } => Basis::Declared,
        }
    }
}

/// How one concept relates to another (the student's typed link; `related_to` when untyped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConceptRelation {
    RelatedTo,
    KindOf,
    PartOf,
    ExampleOf,
    Causes,
    DependsOn,
    ContrastsWith,
}

impl ConceptRelation {
    pub const ALL: [Self; 7] = [
        Self::RelatedTo,
        Self::KindOf,
        Self::PartOf,
        Self::ExampleOf,
        Self::Causes,
        Self::DependsOn,
        Self::ContrastsWith,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RelatedTo => "related_to",
            Self::KindOf => "kind_of",
            Self::PartOf => "part_of",
            Self::ExampleOf => "example_of",
            Self::Causes => "causes",
            Self::DependsOn => "depends_on",
            Self::ContrastsWith => "contrasts_with",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == s)
    }
    /// How the link reads from its first concept: "A is a kind of B".
    pub fn words(self) -> &'static str {
        match self {
            Self::RelatedTo => "is related to",
            Self::KindOf => "is a kind of",
            Self::PartOf => "is part of",
            Self::ExampleOf => "is an example of",
            Self::Causes => "causes",
            Self::DependsOn => "depends on",
            Self::ContrastsWith => "contrasts with",
        }
    }
}

/// A question to answer, or a remaining uncertainty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InquiryKind {
    Question,
    Uncertainty,
}

impl InquiryKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Uncertainty => "uncertainty",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "question" => Self::Question,
            "uncertainty" => Self::Uncertainty,
            _ => return None,
        })
    }
}

/// What a learning link points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LearningTargetKind {
    Evidence,
    Claim,
    Source,
    Concept,
    Question,
}

impl LearningTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Evidence => "evidence",
            Self::Claim => "claim",
            Self::Source => "source",
            Self::Concept => "concept",
            Self::Question => "question",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "evidence" => Self::Evidence,
            "claim" => Self::Claim,
            "source" => Self::Source,
            "concept" => Self::Concept,
            "question" => Self::Question,
            _ => return None,
        })
    }
}

/// How a concept or question relates to what it links to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum LearningLinkRole {
    /// A source passage (evidence) that defines the concept: a definition from a source.
    Defines,
    /// A question or uncertainty about the target.
    About,
    /// Related, in the student's judgement.
    Related,
}

impl LearningLinkRole {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Defines => "defines",
            Self::About => "about",
            Self::Related => "related",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "defines" => Self::Defines,
            "about" => Self::About,
            "related" => Self::Related,
            _ => return None,
        })
    }
}

/// One link from a concept or question (the student's, or an accepted suggestion).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LearningLinkView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Relationship>,
    /// The concept (`cpt_…`) or question (`qst_…`) the link belongs to.
    pub from_id: String,
    pub target_kind: LearningTargetKind,
    pub target_id: String,
    pub role: LearningLinkRole,
    pub note: Option<String>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    /// Removed links are kept with the reason.
    #[ts(type = "number | null")]
    pub removed_at: Option<TimestampMs>,
    pub removed_reason: Option<String>,
    /// Concept to concept: how they relate (absent: untyped, "related to").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub relation: Option<ConceptRelation>,
    /// `accepted` (the student's, or a suggestion they accepted), `proposed` (the assistant's
    /// suggestion, counting for nothing) or `rejected` (kept, not shown).
    pub state: crate::EvidenceState,
    /// The assistant session that first suggested it, kept after the student accepts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "string", optional)]
    pub suggested_by: Option<crate::Id<crate::kinds::AiSession>>,
    /// The link this one replaced when the student relabelled it (both are kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "string", optional)]
    pub replaces: Option<crate::Id<crate::kinds::Relationship>>,
}

impl LearningLinkView {
    /// Counts in the record: not removed, and the student's (or accepted).
    pub fn counts(&self) -> bool {
        self.removed_at.is_none() && self.state == crate::EvidenceState::Accepted
    }
}

/// `learning.link.relabel` (student; target: the link): a concept-to-concept link gets another
/// relation. The old link is removed with a reason and a new one replaces it; both are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RelabelLearningLink {
    pub relation: ConceptRelation,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `learning.link.decide` (student; target: a link the assistant suggested).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecideLearningLink {
    pub accept: bool,
    #[serde(default)]
    pub note: Option<String>,
}

/// `learning.link.add` (student).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AddLearningLink {
    pub from_id: String,
    pub target_kind: LearningTargetKind,
    pub target_id: String,
    pub role: LearningLinkRole,
    #[serde(default)]
    pub note: Option<String>,
    /// Concept to concept only: how they relate.
    #[serde(default)]
    #[ts(optional)]
    pub relation: Option<ConceptRelation>,
}

/// A connection the assistant suggested from a statement of a recorded answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConnectionSuggestionView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Reflection>,
    #[ts(type = "string")]
    pub session_id: crate::Id<crate::kinds::AiSession>,
    pub message_id: String,
    /// Index of the statement in the recorded answer.
    pub statement: u32,
    /// The statement's words, as recorded.
    pub text: String,
    pub label: StatementLabel,
    /// The files (`ast_…`) of the passages the statement cites.
    pub asset_ids: Vec<String>,
    #[ts(type = "string | null")]
    pub concept_id: Option<crate::Id<crate::kinds::Concept>>,
    /// Waiting, or the student's answer.
    pub decided: Option<bool>,
    pub student_note: Option<String>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

// ---------------------------------------------------------------------------------------------
// Connections

/// Which rule found a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ConnectionKind {
    /// A word or phrase that recurs across sources (TF-IDF over the project's sources).
    RecurringTerm,
    /// Sources that support the same claims, or are cited together in the paper.
    CoCitation,
    /// Sources linked to the same concept of the student's.
    SharedConcept,
    /// Sources on two sides of a challenge in the claims.
    Disagreement,
    /// The assistant's suggestion (from a recorded answer).
    Suggested,
}

/// One source or file at one end of a connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ConnectionEnd {
    /// `src_…` when the file has a source entry, else `ast_…`.
    pub id: String,
    pub label: String,
    #[ts(type = "string | null")]
    pub asset_id: Option<String>,
    /// For recurring terms: how many times the term occurs in this source.
    pub count: u32,
    /// For recurring terms: where it first occurs (character in the source's text).
    pub char_start: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KnowledgeConnection {
    pub kind: ConnectionKind,
    /// `observed` when Folio computed it, `declared` when it rests on links the student made or
    /// a suggestion the student accepted, `suggested` while a suggestion waits.
    pub basis: Basis,
    /// Short title in words.
    pub title: String,
    /// Why Folio shows it: the rule and the counts, in words.
    pub why: String,
    pub sources: Vec<ConnectionEnd>,
    /// Claims involved (`clm_…`).
    pub claim_ids: Vec<String>,
    #[ts(type = "string | null")]
    pub concept_id: Option<String>,
    /// For recurring terms: the term; whether the student has a concept with that term.
    pub term: Option<String>,
    pub is_concept: bool,
    #[ts(type = "string | null")]
    pub suggestion_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KnowledgeConnections {
    pub items: Vec<KnowledgeConnection>,
    /// Sources whose text was read for the term counts.
    pub sources_read: u32,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------------------------
// Learning review

/// The spec's learning-review questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewTopic {
    Learned,
    Concepts,
    Conclusions,
    Assumptions,
    Independent,
    Open,
    FurtherStudy,
    /// Concepts whose term is in the paper, and where each was met.
    ConceptsUsed,
    /// Concepts met but not (yet) in the paper.
    ConceptsUnused,
    /// Links on the maps the student drew themselves.
    OwnLinks,
}

/// What a review item stands for, so the window can open it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ReviewItemKind {
    Concept,
    Claim,
    Question,
    Source,
    Entry,
    /// A link (`rel_…`): `opens` names the claim or concept to show.
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviewItem {
    pub kind: ReviewItemKind,
    /// The record's id.
    pub id: String,
    /// The record's own words.
    pub text: String,
    /// What the record says about it, in words (never a score).
    pub detail: Option<String>,
    pub claim_kind: Option<ClaimKind>,
    #[ts(type = "string | null")]
    pub asset_id: Option<String>,
    /// Where in the paper (the first passage that uses it), when the item is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub document_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub segment_id: Option<String>,
    /// For links: the claim or concept to open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub opens: Option<String>,
}

impl ReviewItem {
    pub fn new(kind: ReviewItemKind, id: String, text: String, detail: Option<String>) -> Self {
        Self {
            kind,
            id,
            text,
            detail,
            claim_kind: None,
            asset_id: None,
            document_id: None,
            segment_id: None,
            opens: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReviewSection {
    pub topic: ReviewTopic,
    /// The question, as the student would ask it.
    pub question: String,
    /// One or two sentences of counts from the record.
    pub summary: String,
    /// How Folio answered it (the rule), in words.
    pub rule: String,
    pub items: Vec<ReviewItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LearningReview {
    pub sections: Vec<ReviewSection>,
    /// The student's reflections, newest last.
    pub reflections: Vec<crate::LearningEntryView>,
    pub shared_in_reports: bool,
    /// In a group project: whose learning this review shows (absent: everyone's) (ADR-0059).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub person: Option<crate::TimelinePerson>,
    /// The people whose learning can be reviewed one by one (absent without members).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<crate::TimelinePerson>>", optional)]
    pub people: Vec<crate::TimelinePerson>,
}

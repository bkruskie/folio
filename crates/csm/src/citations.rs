//! Citations: formatted references, the six-step citation integrity check, and its findings.
//!
//! Formatting itself lives in the pure `cite` crate; these are the shapes that cross the boundary.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A citation style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CitationStyle {
    Apa7,
    Mla9,
    Chicago17AuthorDate,
    Chicago17Notes,
    Ieee,
}

impl CitationStyle {
    pub const ALL: [CitationStyle; 5] = [
        Self::Apa7,
        Self::Mla9,
        Self::Chicago17AuthorDate,
        Self::Chicago17Notes,
        Self::Ieee,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Apa7 => "apa7",
            Self::Mla9 => "mla9",
            Self::Chicago17AuthorDate => "chicago17_author_date",
            Self::Chicago17Notes => "chicago17_notes",
            Self::Ieee => "ieee",
        }
    }
    /// Accepts the document-settings names too (`chicago17` means author-date).
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "apa7" => Self::Apa7,
            "mla9" => Self::Mla9,
            "chicago17" | "chicago17_author_date" => Self::Chicago17AuthorDate,
            "chicago17_notes" => Self::Chicago17Notes,
            "ieee" => Self::Ieee,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Apa7 => "APA 7",
            Self::Mla9 => "MLA 9",
            Self::Chicago17AuthorDate => "Chicago 17 (author-date)",
            Self::Chicago17Notes => "Chicago 17 (notes and bibliography)",
            Self::Ieee => "IEEE",
        }
    }
}

/// A run of text; `italic` marks titles the style sets in italics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextRun {
    pub text: String,
    pub italic: bool,
}

/// One entry of a reference list, formatted in a style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceEntry {
    #[ts(type = "string")]
    pub source_id: crate::Id<crate::kinds::Source>,
    /// IEEE's bracket number; `None` for author-date and author-page styles.
    pub number: Option<u32>,
    pub runs: Vec<TextRun>,
    /// The same entry as plain text.
    pub text: String,
    /// The parenthetical in-text citation (APA, MLA, Chicago author-date, IEEE) or the short
    /// note (Chicago notes), without a locator.
    pub in_text: String,
    /// Fields the style needs that are missing, in words. Empty means complete.
    pub missing: Vec<String>,
    /// False when the style keeps this kind of source out of the list (APA personal
    /// communications are cited in the text only).
    pub listed: bool,
    /// Cautions on the source (user-generated, contested), shown beside the entry.
    #[serde(default)]
    #[ts(as = "Option<Vec<crate::SourceMark>>", optional)]
    pub marks: Vec<crate::SourceMark>,
}

/// The state of one step of the check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum StepStatus {
    /// Done.
    Done,
    /// Done by Folio's checks but something needs attention.
    Attention,
    /// Waiting for the student's decision.
    Waiting,
    /// A problem that must be fixed.
    Problem,
}

/// One of the six steps, with its state and a reason in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckStep {
    /// 1–6.
    pub step: u8,
    pub name: String,
    pub status: StepStatus,
    /// True for the step only the student can complete (relevance).
    pub yours: bool,
    pub detail: String,
}

/// The student's decision on whether a piece of evidence really supports a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Relevance {
    Supports,
    DoesNotSupport,
}

/// One citation checked: a claim resting on evidence from a source (or a citation in a
/// document, or a source never used).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CitationUnit {
    #[ts(type = "string | null")]
    pub claim_id: Option<crate::Id<crate::kinds::Claim>>,
    pub claim_text: Option<String>,
    #[ts(type = "string | null")]
    pub evidence_id: Option<crate::Id<crate::kinds::Evidence>>,
    pub evidence_text: Option<String>,
    #[ts(type = "string | null")]
    pub source_id: Option<crate::Id<crate::kinds::Source>>,
    /// The in-text citation in the chosen style, with the evidence's page when known.
    pub in_text: Option<String>,
    /// Where the citation sits: "claim", or "document" when read from a paper's citation node.
    pub origin: String,
    pub steps: Vec<CheckStep>,
    /// The student's relevance decision, if made.
    pub relevance: Option<Relevance>,
    /// The assistant's suggestion, shown as a suggestion only.
    pub relevance_suggested: Option<Relevance>,
}

/// How serious a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FindingSeverity {
    Problem,
    Attention,
}

/// Something the check found, with what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CheckFinding {
    /// Stable key: `missing_page`, `doi_format`, `never_cited`, `cited_not_listed`,
    /// `quotation_not_word_for_word` (a quotation in a paper, from the originality check),
    /// `inconsistent_style`, `claim_without_evidence`, `incomplete_reference`.
    pub kind: String,
    pub severity: FindingSeverity,
    pub message: String,
    pub fix: String,
    /// The record it is about (source, claim, evidence or document id).
    pub record_id: Option<String>,
}

/// Answer to `citations.check`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CitationCheck {
    pub style: CitationStyle,
    pub units: Vec<CitationUnit>,
    pub findings: Vec<CheckFinding>,
    /// Units with every step done.
    pub fully_checked: u32,
    /// Units waiting for the student's relevance decision.
    pub waiting_for_you: u32,
}

/// `citation.relevance.decide` (student) and `citation.relevance.suggest` (assistant):
/// does this evidence support this claim?
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecideRelevance {
    #[ts(type = "string")]
    pub claim_id: crate::Id<crate::kinds::Claim>,
    #[ts(type = "string")]
    pub evidence_id: crate::Id<crate::kinds::Evidence>,
    pub relevance: Relevance,
    #[serde(default)]
    pub note: Option<String>,
}

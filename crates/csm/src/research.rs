//! Folio's research store: sources and the evidence taken from them.
//!
//! Each project keeps its own. Two rules shape every type here:
//!
//! * **Never invent.** A source field is either known, with where it came from (the file itself,
//!   fetched online, typed by the student, or suggested by the assistant), or it is missing and
//!   says so. Only the student can mark a field verified.
//! * **The text comes from the source.** Evidence the student captures is cut from the stored
//!   text by position, so a quotation is exact by construction. Evidence the assistant proposes
//!   is searched for word for word; if it is not there it is marked "not found" and can never be
//!   accepted as a quotation.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TextLocator, TimestampMs};

/// What kind of work a source is. Decides which fields a citation style needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SourceKind {
    JournalArticle,
    Book,
    BookChapter,
    Report,
    WebPage,
    Image,
    /// The student's own notes, interviews or observations.
    Personal,
    Other,
}

impl SourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::JournalArticle => "journal_article",
            Self::Book => "book",
            Self::BookChapter => "book_chapter",
            Self::Report => "report",
            Self::WebPage => "web_page",
            Self::Image => "image",
            Self::Personal => "personal",
            Self::Other => "other",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "journal_article" => Self::JournalArticle,
            "book" => Self::Book,
            "book_chapter" => Self::BookChapter,
            "report" => Self::Report,
            "web_page" => Self::WebPage,
            "image" => Self::Image,
            "personal" => Self::Personal,
            "other" => Self::Other,
            _ => return None,
        })
    }
}

/// Where a source field's value came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum FieldOrigin {
    /// Read from the file itself (its metadata or its pages). Set by Folio, never by the window.
    File,
    /// Fetched online at the student's request (a DOI or ISBN lookup, a page capture).
    Fetched,
    /// Typed by the student.
    Typed,
    /// Suggested by the assistant. Never counts as verified until the student checks it.
    Assistant,
}

/// One author or organisation. `given` is absent for organisations and single names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Author {
    pub family: String,
    #[serde(default)]
    pub given: Option<String>,
}

/// A source's bibliographic fields. Absent means unknown, never guessed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SourceFields {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub authors: Vec<Author>,
    /// Publication date as written: `2024`, `2024-03` or `2024-03-07`.
    #[serde(default)]
    pub issued: Option<String>,
    /// Journal, book (for a chapter) or website name.
    #[serde(default)]
    pub container_title: Option<String>,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub volume: Option<String>,
    #[serde(default)]
    pub issue: Option<String>,
    /// Page range of the work within its container, e.g. `112-138`.
    #[serde(default)]
    pub pages: Option<String>,
    #[serde(default)]
    pub doi: Option<String>,
    #[serde(default)]
    pub isbn: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// When a web source was retrieved or captured (`YYYY-MM-DD`).
    #[serde(default)]
    pub retrieved: Option<String>,
}

/// Where one field came from and whether the student has checked it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldState {
    pub field: String,
    pub origin: FieldOrigin,
    pub verified: bool,
}

/// A source in the project's registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Source>,
    pub kind: SourceKind,
    pub fields: SourceFields,
    /// One entry per field that has a value.
    pub field_states: Vec<FieldState>,
    /// The original file this source was imported from, if any.
    #[ts(type = "string | null")]
    pub asset_id: Option<crate::Id<crate::kinds::SourceAsset>>,
    /// Fields a citation of this kind needs that are missing, in words a student understands.
    pub missing: Vec<String>,
    /// Fields that have a value the student has not verified yet.
    pub unverified: Vec<String>,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    #[ts(type = "number")]
    pub updated_at: TimestampMs,
}

/// `source.create` (student): a new source, typed in or for an imported file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateSource {
    pub kind: SourceKind,
    #[serde(default)]
    pub fields: SourceFields,
    #[serde(default)]
    #[ts(type = "string | null")]
    pub asset_id: Option<crate::Id<crate::kinds::SourceAsset>>,
}

/// `source.update` (student; target: the source and the revision you saw). The fields given
/// replace the current ones. A field whose value changes becomes "typed" and unverified; a field
/// left as it was keeps its origin and its check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct UpdateSource {
    pub kind: SourceKind,
    pub fields: SourceFields,
}

/// `source.detected` (Folio itself, never the window): values read from a file or fetched
/// online. Only fills fields that are empty; never overwrites what the student typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DetectedFields {
    pub origin: FieldOrigin,
    pub fields: SourceFields,
}

/// `source.verify` (student; target: the source and the revision you saw): mark fields checked,
/// or unchecked again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct VerifyFields {
    pub fields: Vec<String>,
    pub verified: bool,
}

/// What a piece of evidence is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EvidenceKind {
    /// Words used exactly as written. Must be found word for word.
    Quote,
    /// A passage the student will put in their own words; the passage itself is kept exactly.
    Paraphrase,
    Statistic,
    Figure,
    /// The student's own observation; rests on no source text.
    Observation,
}

impl EvidenceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quote => "quote",
            Self::Paraphrase => "paraphrase",
            Self::Statistic => "statistic",
            Self::Figure => "figure",
            Self::Observation => "observation",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "quote" => Self::Quote,
            "paraphrase" => Self::Paraphrase,
            "statistic" => Self::Statistic,
            "figure" => Self::Figure,
            "observation" => Self::Observation,
            _ => return None,
        })
    }
}

/// Who put a piece of evidence forward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum EvidenceAuthor {
    Student,
    Assistant {
        #[ts(type = "string")]
        session_id: crate::Id<crate::kinds::AiSession>,
    },
}

/// Proposed evidence waits for the student; accepted evidence can be cited; rejected is kept
/// with its reason, never deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EvidenceState {
    Proposed,
    Accepted,
    Rejected,
}

impl EvidenceState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "proposed" => Self::Proposed,
            "accepted" => Self::Accepted,
            "rejected" => Self::Rejected,
            _ => return None,
        })
    }
}

/// Whether the words were found in the stored text of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum QuoteCheck {
    /// Found word for word (runs of whitespace aside), at `locator`.
    Found,
    /// Not in the source. Cannot be accepted as a quotation.
    NotFound,
}

/// A piece of evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EvidenceView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Evidence>,
    pub kind: EvidenceKind,
    /// The words, exactly as they stand in the source (or the student's observation).
    pub text: String,
    #[ts(type = "string | null")]
    pub asset_id: Option<crate::Id<crate::kinds::SourceAsset>>,
    #[ts(type = "string | null")]
    pub source_id: Option<crate::Id<crate::kinds::Source>>,
    /// Where the words are in the original: page, lines and characters.
    pub locator: Option<TextLocator>,
    /// `None` for observations, which quote nothing.
    pub quote_check: Option<QuoteCheck>,
    pub note: Option<String>,
    pub author: EvidenceAuthor,
    pub state: EvidenceState,
    /// The student's reason when they rejected it.
    pub reason: Option<String>,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `evidence.capture` (student): save a passage of an imported file as evidence, by position.
/// The words are cut from the stored text, so nothing typed can differ from the original.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CaptureEvidence {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    /// Character range in the asset's extracted text (end exclusive).
    pub char_start: u32,
    pub char_end: u32,
    pub kind: EvidenceKind,
    #[serde(default)]
    pub note: Option<String>,
}

/// `evidence.observe` (student): an observation of their own, resting on no source text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AddObservation {
    pub text: String,
    #[serde(default)]
    pub note: Option<String>,
}

/// `evidence.propose` (assistant): words the assistant says are in a source. Folio searches for
/// them itself; the assistant's claim about where they are is not trusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ProposeEvidence {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub text: String,
    pub kind: EvidenceKind,
    #[serde(default)]
    pub note: Option<String>,
}

/// `evidence.decide` (student; target: the evidence and the revision you saw).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecideEvidence {
    pub accept: bool,
    /// Required when rejecting.
    #[serde(default)]
    pub reason: Option<String>,
}

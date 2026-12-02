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
    /// An entry in a dictionary or thesaurus (print, online or a data pack), slang dictionaries included.
    DictionaryEntry,
    /// An article in an encyclopedia (Wikipedia and others, online or as a snapshot).
    EncyclopediaEntry,
    /// A post on a social-media platform (platform, account handle, post date, address,
    /// capture). Always user-generated.
    SocialPost,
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
            Self::DictionaryEntry => "dictionary_entry",
            Self::EncyclopediaEntry => "encyclopedia_entry",
            Self::SocialPost => "social_post",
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
            "dictionary_entry" => Self::DictionaryEntry,
            "encyclopedia_entry" => Self::EncyclopediaEntry,
            "social_post" => Self::SocialPost,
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
    /// Edition, version or revision of the work ("11th ed.", "3.1", "revision of 2026-11-01").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub edition: Option<String>,
    /// A social-media account's handle (`@name`), for posts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub handle: Option<String>,
}

/// A caution the student (or the kind of source) puts on a source, shown wherever the source is:
/// references, the citation check, maps and the reports. Never set by the assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SourceMark {
    /// Written by users of a site (a crowd-written dictionary, a forum, a social post): data
    /// about what people say, not an authority.
    UserGenerated,
    /// Its claims are disputed; cite it as one side.
    Contested,
}

impl SourceMark {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserGenerated => "user_generated",
            Self::Contested => "contested",
        }
    }
    pub fn words(self) -> &'static str {
        match self {
            Self::UserGenerated => "user-generated",
            Self::Contested => "contested",
        }
    }
}

/// `source.mark` (student; target: the source and the revision you saw): set the source's
/// cautions (replacing them) and a short reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MarkSource {
    pub marks: Vec<SourceMark>,
    #[serde(default)]
    pub note: Option<String>,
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
    /// Cautions on this source (a social post is always user-generated).
    #[serde(default)]
    #[ts(as = "Option<Vec<SourceMark>>", optional)]
    pub marks: Vec<SourceMark>,
    /// Why the student marked it, in their words.
    #[serde(default)]
    #[ts(optional)]
    pub mark_note: Option<String>,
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
    /// Fields whose values the student took from Folio's detection in the file (`source.detect`).
    /// The core detects them again and records them as from the file only if they match exactly.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub from_file: Vec<String>,
    /// An entry of an imported reference file (BibTeX, RIS, CSL-JSON) the student is adding as
    /// a source. The core reads the entry again; fields given exactly as the entry gives them
    /// are recorded as from the file (unverified), anything else as typed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_reference: Option<FromReference>,
}

/// Which entry of which reference file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct FromReference {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    /// 1-based entry number, as listed by `source.detect`.
    pub index: u32,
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
    /// As in [`CreateSource::from_file`], for the source's own file.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub from_file: Vec<String>,
}

/// How much a detected value can be relied on, by where it was found (never by guessing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DetectConfidence {
    /// Written for citation (publisher tags, PRISM, a reference entry) or an identifier whose form
    /// or check digit is right.
    High,
    /// General properties, often right and often not (document properties, OpenGraph, EXIF).
    Medium,
    /// A guess by a stated rule (a page title, a byline, a labelled line in the text).
    Low,
}

/// One value Folio found in a file, offered to the student as a suggestion. It is not part of
/// the source until the student uses it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DetectedValue {
    /// A source field (`title`, `authors`, `issued`, `container_title`, `publisher`, `volume`,
    /// `issue`, `pages`, `doi`, `isbn`, `url`, `retrieved`), or one Folio has no field for
    /// (`issn`, `arxiv`, `pmid`, `pmcid`, `rights`, `credit`, `created`, `received`, `accepted`,
    /// `keywords`, `subject`, `description`, `language`, `company`), shown for information.
    pub field: String,
    /// The value as Folio read it (dates as `YYYY[-MM[-DD]]`; for authors, the file's words).
    pub value: String,
    /// The value exactly as written, when Folio's reading differs (a date's written form).
    #[serde(default)]
    pub raw: Option<String>,
    /// For `authors`: the names as Folio reads them (family, given), which the student checks.
    pub authors: Vec<Author>,
    /// Where it was found, in words ("the PDF's XMP metadata (prism:doi)", "page 1 of the text").
    pub found_in: String,
    /// The page it was found on, when it was found in the text.
    #[serde(default)]
    pub page: Option<u32>,
    pub confidence: DetectConfidence,
    /// True when it can fill a source field (and would be accepted as typed).
    pub usable: bool,
}

/// A field for which places in the file disagree. All their values are listed; Folio never
/// picks one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DetectConflict {
    pub field: String,
    pub values: Vec<String>,
}

/// One entry of an imported reference file (BibTeX, RIS, CSL-JSON): a source the student may add.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DetectedReference {
    /// 1-based, in the file's order.
    pub index: u32,
    pub kind: SourceKind,
    /// The entry's fields that would be accepted as typed (others are listed in `skipped`).
    pub fields: SourceFields,
    /// The entry's key or type as written.
    pub label: String,
    pub found_in: String,
    /// What the entry has that Folio could not use, in words.
    pub skipped: Vec<String>,
    /// A source already in the project with the same DOI, ISBN or title.
    #[ts(type = "string | null")]
    pub already: Option<crate::Id<crate::kinds::Source>>,
}

/// `source.detect {asset_id}`: what Folio can read about a file's source from the file itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FileDetection {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub values: Vec<DetectedValue>,
    /// Fields for which the file gives different values in different places.
    pub conflicts: Vec<DetectConflict>,
    /// Entries of a reference file.
    pub references: Vec<DetectedReference>,
    /// Why there is less than one might expect (file read before detection existed…).
    pub notes: Vec<String>,
    /// When Folio last read the file for its details; `None` when it has not yet.
    #[ts(type = "number | null")]
    pub detected_at: Option<TimestampMs>,
    /// True while a look at the file is waiting or running.
    pub looking: bool,
}

/// One recorded change to a source, read from the record (`source.history`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceChange {
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// `source.created`, `source.updated`, `source.verified`, `source.detected`.
    pub event: String,
    /// Who: `user`, `system` or `assistant`.
    pub actor: String,
    pub changes: Vec<FieldChange>,
    pub kind_before: Option<SourceKind>,
    pub kind_after: Option<SourceKind>,
}

/// One field in one change: its value and its check before and after.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FieldChange {
    pub field: String,
    pub before: Option<String>,
    pub after: Option<String>,
    pub verified_before: bool,
    pub verified_after: bool,
    pub origin_after: Option<FieldOrigin>,
}

/// `reference.preview {style, kind, fields}`: how a source would read in a reference list,
/// without saving anything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferencePreview {
    pub runs: Vec<crate::TextRun>,
    pub text: String,
    /// The in-text citation (or short note), without a locator.
    pub in_text: String,
    /// What this style needs that is missing, in words.
    pub missing: Vec<String>,
    /// What a source of this kind needs (Folio's core elements), missing, in words.
    pub required_missing: Vec<String>,
    /// False when the style keeps this kind out of the list (APA personal communications).
    pub listed: bool,
    /// A value that would be refused on saving, in words (no preview is drawn then).
    pub problem: Option<String>,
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
    /// Folio Capture: a passage the student selected in their browser, proposed by Folio for the
    /// student to accept. Never accepted on its own.
    Capture,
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
    /// For words cut from text that OCR read off a picture or a scanned page: whether the student
    /// has compared them with the picture. `None` when the text was not read by OCR.
    #[serde(default)]
    #[ts(optional)]
    pub ocr: Option<OcrCheck>,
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

// ---------------------------------------------------------------------------------------------
// Claims: what the paper asserts, what kind of statement each one is, and what bears on it.

/// What kind of statement a claim is. Declared by the student; the assistant may only suggest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClaimKind {
    /// The source's exact words. Must be found word for word in the evidence it cites.
    Quotation,
    /// One source's idea in the student's words.
    Paraphrase,
    /// A condensed account of a source.
    Summary,
    /// A figure taken from a source.
    Statistic,
    /// Combines two or more sources.
    Synthesis,
    /// The student's reading of what a source means.
    Interpretation,
    /// Follows from cited evidence or claims; says what it rests on.
    Inference,
    /// Taken as given, and labelled so.
    Assumption,
    /// Tentative by definition: a hypothesis or conjecture to be tested.
    Hypothesis,
    /// The student's own position.
    Argument,
    /// The student's own observation (interview, experiment, field note).
    Observation,
}

impl ClaimKind {
    pub const ALL: [ClaimKind; 11] = [
        Self::Quotation,
        Self::Paraphrase,
        Self::Summary,
        Self::Statistic,
        Self::Synthesis,
        Self::Interpretation,
        Self::Inference,
        Self::Assumption,
        Self::Hypothesis,
        Self::Argument,
        Self::Observation,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Quotation => "quotation",
            Self::Paraphrase => "paraphrase",
            Self::Summary => "summary",
            Self::Statistic => "statistic",
            Self::Synthesis => "synthesis",
            Self::Interpretation => "interpretation",
            Self::Inference => "inference",
            Self::Assumption => "assumption",
            Self::Hypothesis => "hypothesis",
            Self::Argument => "argument",
            Self::Observation => "observation",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
    /// Kinds that must rest on evidence from a source.
    pub fn needs_source(self) -> bool {
        matches!(
            self,
            Self::Quotation
                | Self::Paraphrase
                | Self::Summary
                | Self::Statistic
                | Self::Synthesis
                | Self::Interpretation
        )
    }
    /// Kinds that are tentative whatever supports them.
    pub fn tentative(self) -> bool {
        matches!(self, Self::Assumption | Self::Hypothesis)
    }
}

/// How Folio knows a label or a link: it saw it happen, the student said so, or the assistant
/// suggested it and the student has not confirmed it yet. Reports never present a suggestion as
/// fact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Basis {
    Observed,
    Declared,
    Suggested,
}

/// How one thing bears on a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ClaimRelation {
    /// The evidence or claim supports this claim.
    Supports,
    /// The evidence or claim challenges this claim. A claim with an accepted challenge is contested.
    Challenges,
    /// The evidence or claim limits or adds a condition to this claim.
    Qualifies,
    /// This claim follows from the evidence or claim (inferences say what they rest on).
    RestsOn,
}

impl ClaimRelation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Supports => "supports",
            Self::Challenges => "challenges",
            Self::Qualifies => "qualifies",
            Self::RestsOn => "rests_on",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "supports" => Self::Supports,
            "challenges" => Self::Challenges,
            "qualifies" => Self::Qualifies,
            "rests_on" => Self::RestsOn,
            _ => return None,
        })
    }
}

/// What a link points at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum LinkTarget {
    Evidence {
        #[ts(type = "string")]
        id: crate::Id<crate::kinds::Evidence>,
    },
    Claim {
        #[ts(type = "string")]
        id: crate::Id<crate::kinds::Claim>,
    },
}

/// A link between a claim and something that bears on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClaimLinkView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Relationship>,
    pub relation: ClaimRelation,
    pub target: LinkTarget,
    /// Declared (the student made it or accepted it) or suggested (waiting for the student).
    pub basis: Basis,
    /// Set when the assistant first proposed it, even after the student accepted it.
    #[ts(type = "string | null")]
    pub suggested_by: Option<crate::Id<crate::kinds::AiSession>>,
    pub state: EvidenceState,
    pub reason: Option<String>,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// A link the student withdrew: kept, with why and when, and the link that replaced it if the
/// student changed how it bears.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct WithdrawnLinkView {
    pub link: ClaimLinkView,
    pub withdraw_reason: String,
    #[ts(type = "number")]
    pub withdrawn_at: TimestampMs,
    #[ts(type = "string | null")]
    pub replaced_by: Option<crate::Id<crate::kinds::Relationship>>,
}

/// `claim.withdraw_link` (student; target: the link): take one link back, with a reason. With
/// `replace_with`, a new link to the same thing with that relation is made at the same time —
/// changing a relation is a withdrawal plus a new link, and both stay in the history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct WithdrawLink {
    pub reason: String,
    #[serde(default)]
    pub replace_with: Option<ClaimRelation>,
}

/// Where a claim stands, computed from its links each time it is read, by stated rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClaimStanding {
    /// Accepted evidence that supports it or that it rests on.
    pub evidence: u32,
    /// Of those, quotations found word for word in their source.
    pub found_word_for_word: u32,
    /// Distinct sources among the supporting evidence.
    pub sources: u32,
    /// True when an accepted link challenges it. Challenges are listed, never folded in.
    pub contested: bool,
    /// Challenges no accepted claim answers (a reply is a claim that challenges the challenger).
    pub unanswered_challenges: u32,
    /// Hypotheses and assumptions are tentative whatever supports them.
    pub tentative: bool,
    /// What this claim still needs, in words. Empty is said as "nothing missing found".
    pub gaps: Vec<String>,
}

/// A claim in the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ClaimView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Claim>,
    pub text: String,
    pub kind: ClaimKind,
    /// Declared by the student, or only suggested by the assistant (then `kind` is the suggestion
    /// and the student has not confirmed it).
    pub kind_basis: Basis,
    /// The assistant's suggested kind, when it differs from what the student declared.
    pub suggested_kind: Option<ClaimKind>,
    pub withdrawn: bool,
    /// Live links (accepted, proposed or rejected); withdrawn ones are in `withdrawn_links`.
    pub links: Vec<ClaimLinkView>,
    /// Links the student withdrew, kept with their reasons.
    #[serde(default)]
    pub withdrawn_links: Vec<WithdrawnLinkView>,
    pub standing: ClaimStanding,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// `claim.create` (student): a claim, its kind, and the evidence it rests on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateClaim {
    pub text: String,
    pub kind: ClaimKind,
    /// Accepted evidence that supports it (or that an inference rests on).
    #[serde(default)]
    #[ts(as = "Vec<String>")]
    pub evidence: Vec<crate::Id<crate::kinds::Evidence>>,
}

/// `claim.link` (student) or `claim.propose_link` (assistant; target: the claim).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LinkClaim {
    pub relation: ClaimRelation,
    pub to: LinkTarget,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `claim.suggest_kind` (assistant; target: the claim): a suggested kind, shown as a suggestion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SuggestKind {
    pub kind: ClaimKind,
}

/// `claim.set_kind` (student; target: the claim and revision): declare or confirm its kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetKind {
    pub kind: ClaimKind,
}

/// `claim.decide_link` (student; target: the link): accept or reject an assistant's link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DecideLink {
    pub accept: bool,
    #[serde(default)]
    pub reason: Option<String>,
}

/// A quotation's words as OCR read them, checked by the student against the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum OcrCheck {
    /// Found in the OCR text; not yet compared with the picture.
    Unconfirmed,
    /// The student compared it with the picture: the words match.
    Matches,
    /// The student compared it with the picture: OCR misread something.
    Differs,
}

/// `evidence.confirm_ocr` (student; target: the evidence and the revision you saw): after
/// comparing OCR'd words with the picture, say whether they match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ConfirmOcr {
    pub matches: bool,
    #[serde(default)]
    pub note: Option<String>,
}

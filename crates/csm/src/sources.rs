//! The Source Manager, the citation-style change preview, and reading made visible (ADR-0067).
//!
//! * **Source Manager**: every source in one table with its six-step state, where it is used,
//!   its evidence and when it was last read; likely duplicates (same DOI, same ISBN, or a very
//!   similar title by the same first author) are *offered*, never merged by Folio; a merge is the
//!   student's, keeps both records and their history, and re-points what used the merged one.
//! * **Style change preview**: before a paper's citation style changes, every in-text citation
//!   and reference as it reads now and as it will read, what the new style needs that the sources
//!   lack, citations typed by hand that are not linked to a source, and what the style changes in
//!   the paper's layout. Nothing is invented: a missing field is reported, not filled.
//! * **Reading made visible**: highlight colours with meanings the student names, a reading
//!   summary per source and a research timeline. Every number is a count of recorded actions with
//!   their dates; time with a source open is never presented as time spent reading.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    CheckStep, CitationStyle, DocumentStyle, EvidenceKind, HighlightColour, Revision, SourceView, TextRun,
    TimestampMs,
};

// ---------------------------------------------------------------------------------------------
// Source Manager

/// One place in a paper where a source is used (a citation, or a figure credited to it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceUsePlace {
    pub document_id: String,
    pub document_name: String,
    /// The paragraph (or caption) it sits in.
    pub segment_id: Option<String>,
    /// `citation` or `figure`.
    pub kind: String,
    pub citation_id: Option<String>,
    /// The paragraph's first words (up to 120 characters), so the place can be recognised.
    pub snippet: String,
}

/// A source as the Source Manager lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ManagedSource {
    pub source: SourceView,
    /// The publication year as the source gives it, or none.
    pub year: Option<String>,
    /// The six steps of the citation check (ADR-0032) for this source, each the least finished
    /// state over its citations; steps 3–5 wait while it is not cited.
    pub steps: Vec<CheckStep>,
    /// Where the paper uses it, in order.
    pub used: Vec<SourceUsePlace>,
    /// Accepted evidence taken from it.
    pub evidence: u32,
    /// The latest recorded reading action (opened, page viewed, highlighted, note) — a date of an
    /// action, not a measure of time spent.
    #[ts(type = "number | null")]
    pub last_read: Option<TimestampMs>,
    /// The name of its file, if it has one.
    pub file_name: Option<String>,
}

/// Two sources that look like the same work, with the reasons in words. Only offered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LikelyDuplicate {
    #[ts(type = "string")]
    pub a: crate::Id<crate::kinds::Source>,
    #[ts(type = "string")]
    pub b: crate::Id<crate::kinds::Source>,
    /// Stable keys: `same_doi`, `same_isbn`, `similar_title_same_author`, `same_title`.
    pub reasons: Vec<String>,
    /// Title words the two share and the words in the longer title (shown as "9 of 10 words").
    pub shared_words: u32,
    pub title_words: u32,
}

/// A source the student merged into another; kept, with when and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergedSource {
    #[ts(type = "string")]
    pub merged_id: crate::Id<crate::kinds::Source>,
    #[ts(type = "string")]
    pub into_id: crate::Id<crate::kinds::Source>,
    pub title: Option<String>,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub reason: Option<String>,
    /// What was re-pointed: evidence, citations in papers, figures and concepts (capture records
    /// stay as they were sealed).
    pub moved: MergeCounts,
}

/// What a merge re-pointed from the merged source to the kept one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeCounts {
    pub evidence: u32,
    pub citations: u32,
    pub figures: u32,
    pub concepts: u32,
    /// Papers that got a new version because a citation in them now names the kept source.
    pub papers: u32,
    /// Fields copied into the kept source (unverified, with their origin).
    pub fields: Vec<String>,
}

/// `sources.manager {style?}`: everything the Source Manager shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceManagerView {
    pub style: CitationStyle,
    pub sources: Vec<ManagedSource>,
    pub duplicates: Vec<LikelyDuplicate>,
    pub merged: Vec<MergedSource>,
}

/// `source.merge` (student): merge one source into another. Both revisions must be the ones the
/// student saw. Nothing is deleted: the merged source is kept, marked as merged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MergeSources {
    #[ts(type = "string")]
    pub keep: crate::Id<crate::kinds::Source>,
    pub keep_revision: Revision,
    #[ts(type = "string")]
    pub merge: crate::Id<crate::kinds::Source>,
    pub merge_revision: Revision,
    /// Fields the kept source lacks that the student chose to take from the merged one.
    #[serde(default)]
    pub take_fields: Vec<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Reference-file formats the Source Manager writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SourceExportFormat {
    Bibtex,
    Ris,
    CslJson,
    /// The formatted reference list in a style, as plain text.
    ReferenceList,
}

// ---------------------------------------------------------------------------------------------
// Highlight meanings, reading summary, research timeline

/// What a highlight colour means in this project (the student names it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HighlightMeaning {
    pub colour: HighlightColour,
    /// The student's name for it; empty when they kept Folio's default (the window shows the
    /// default in the interface language, from `default_key`).
    pub name: String,
    /// `key_point`, `agree`, `disagree`, `question`, `definition`.
    pub default_key: String,
}

/// `highlight.meanings.set` (student): name what each colour means (an empty name goes back to
/// the default).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetHighlightMeanings {
    pub meanings: Vec<MeaningName>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MeaningName {
    pub colour: HighlightColour,
    pub name: String,
}

/// Highlights of one colour in a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MeaningCount {
    pub colour: HighlightColour,
    pub count: u32,
}

/// Evidence of one kind taken from a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KindCount {
    pub kind: EvidenceKind,
    pub count: u32,
}

/// `source.reading {source_id}`: what was recorded while reading one source. Counts and dates of
/// recorded actions only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReadingSummary {
    #[ts(type = "string")]
    pub source_id: crate::Id<crate::kinds::Source>,
    pub has_file: bool,
    /// Times the source was opened (recorded).
    pub opened: u32,
    /// The pages the student was recorded viewing, in page order.
    pub pages_viewed: Vec<u32>,
    pub pages_total: Option<u32>,
    /// Highlights kept (removed ones not counted), by colour.
    pub highlights: Vec<MeaningCount>,
    pub notes: u32,
    pub evidence: Vec<KindCount>,
    /// Claims resting on evidence from it.
    pub claims: u32,
    pub used: Vec<SourceUsePlace>,
    #[ts(type = "number | null")]
    pub first_at: Option<TimestampMs>,
    #[ts(type = "number | null")]
    pub last_at: Option<TimestampMs>,
    /// True when recording was paused at some time in this project (so some reading may not be
    /// in the record).
    pub paused_ever: bool,
}

/// Something a reading action fed: a claim, a concept or a paragraph of the paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FedItem {
    /// `claim`, `concept` or `paragraph`.
    pub kind: String,
    pub id: String,
    /// The claim's or concept's words, or the paragraph's first words.
    pub label: String,
    /// For a paragraph: its paper.
    pub document_id: Option<String>,
}

/// One recorded reading action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResearchMoment {
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// `opened`, `pages_viewed` (one per source per day, pages listed), `highlighted`, `noted`,
    /// `evidence_taken`.
    pub action: String,
    pub asset_id: Option<String>,
    pub source_id: Option<String>,
    /// The source's title, or its file's name.
    pub label: String,
    pub pages: Vec<u32>,
    pub colour: Option<HighlightColour>,
    pub evidence_kind: Option<EvidenceKind>,
    /// What it fed (for highlights made evidence and evidence taken).
    pub fed: Vec<FedItem>,
}

/// `research.timeline {source_id?}`: when what was read and highlighted, and what it fed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ResearchTimeline {
    pub moments: Vec<ResearchMoment>,
    /// True when the list was cut at its limit (the oldest are left out).
    pub truncated: bool,
    pub paused_ever: bool,
}

// ---------------------------------------------------------------------------------------------
// Style change preview

/// One in-text citation now and in the new style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CitationChange {
    pub citation_id: Option<String>,
    pub segment_id: Option<String>,
    pub before: String,
    pub after: String,
    pub changed: bool,
    /// The paragraph's first words.
    pub snippet: String,
}

/// One reference-list entry now and in the new style.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReferenceChange {
    pub source_id: String,
    pub before: Vec<TextRun>,
    pub after: Vec<TextRun>,
    pub changed: bool,
}

/// Something the new style needs that a source or a citation lacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StyleNeed {
    /// `field` (a source lacks a field the style needs) or `page` (a quotation cited without a
    /// page, which the style requires).
    pub kind: String,
    pub source_id: Option<String>,
    /// The source's title (or "[no title]").
    pub title: String,
    /// For `field`: the missing field in words, as the formatting engine names it.
    pub what: String,
    pub segment_id: Option<String>,
}

/// A citation typed by hand in the paper's text, not linked to any source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TypedCitation {
    pub segment_id: String,
    /// Exactly as typed ("(Lindqvist, 2024, p. 3)" or "Lindqvist (2024)").
    pub text: String,
    /// Which occurrence of these words in the paragraph (0 = first).
    pub occurrence: u32,
    /// True for "Author (Year)", false for "(Author, Year)".
    pub narrative: bool,
    pub names: String,
    pub year: String,
    pub page: Option<String>,
    /// Sources whose first author and year match (by family name, accents ignored).
    pub candidates: Vec<String>,
    /// The paragraph's first words.
    pub snippet: String,
}

/// A change the new style brings to the paper's layout, by key (the window says it in words).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LayoutChange {
    /// `reference_heading`, `title_page`, `citation_form`, `headings`, `running_head`.
    pub key: String,
    /// Codes for `title_page` (`apa_title_page`, `mla_heading`, `chicago_title_page`,
    /// `ieee_title_block`), `citation_form` (`author_date`, `author_page`, `numbered`) and
    /// `headings`/`running_head` (`apa`, `mla`, `chicago`, `ieee`); the heading words themselves
    /// for `reference_heading` ("References", "Works Cited").
    pub before: String,
    pub after: String,
}

/// `citations.style_preview {document_id, style}`: what changing the paper's style would change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct StylePreview {
    pub document_id: String,
    pub revision: Revision,
    pub from: DocumentStyle,
    pub to: DocumentStyle,
    pub citations: Vec<CitationChange>,
    pub references: Vec<ReferenceChange>,
    /// Citations and references whose words change.
    pub changed: u32,
    pub needs: Vec<StyleNeed>,
    pub typed: Vec<TypedCitation>,
    pub layout: Vec<LayoutChange>,
    /// Chicago notes and bibliography is not a paper style; Folio writes it on export.
    pub notes_on_export: bool,
}

/// `document.change_style` (student; target: the document and the revision seen): switch the
/// paper's citation style, recorded with the style it had, so it can be switched back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct ChangeStyle {
    pub style: DocumentStyle,
    /// The places the preview said would change (recorded as the student saw them).
    #[serde(default)]
    pub changed: u32,
}

/// `document.link_typed_citation` (student; target: the document and the revision seen): turn a
/// citation typed by hand into a citation of a source, at exactly that place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct LinkTypedCitation {
    pub segment_id: String,
    pub text: String,
    #[serde(default)]
    pub occurrence: u32,
    #[ts(type = "string")]
    pub source_id: crate::Id<crate::kinds::Source>,
    /// The page typed with it, kept as the citation's locator.
    #[serde(default)]
    pub locator: Option<String>,
}

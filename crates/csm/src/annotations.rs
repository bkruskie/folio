//! Highlights and notes in a source (the source viewer's own marks).
//!
//! A highlight is the student marking a passage while reading: its place is exact (characters and
//! page in the stored text, like evidence) and its words are cut by the core, never typed. A
//! highlight is **not** evidence; the student can turn one into evidence in one step, keeping the
//! exact place. Notes belong to a highlight or to a page. Nothing here is ever deleted: removing a
//! highlight or a note hides it and records that it was removed.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{EvidenceKind, Revision, TimestampMs};

/// A highlight colour, named by role. The window draws each with its own design token
/// (`--fo-mark-<role>`), never a raw colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum HighlightColour {
    Gold,
    Sage,
    Sky,
    Rose,
    /// The fifth colour (ADR-0066 highlight meanings: by default "definition").
    Lilac,
}

impl HighlightColour {
    pub const ALL: [Self; 5] = [Self::Gold, Self::Sage, Self::Sky, Self::Rose, Self::Lilac];
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Gold => "gold",
            Self::Sage => "sage",
            Self::Sky => "sky",
            Self::Rose => "rose",
            Self::Lilac => "lilac",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.as_str() == s)
    }
}

/// `highlight.add` (student): mark a passage by its character positions in the stored text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AddHighlight {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    /// Character range in the asset's extracted text (end exclusive), within one passage.
    pub char_start: u32,
    pub char_end: u32,
    pub colour: HighlightColour,
}

/// `highlight.recolour` (student; target = the highlight and the revision seen).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RecolourHighlight {
    pub colour: HighlightColour,
}

/// `highlight.make_evidence` (student; target = the highlight): save the highlighted passage as
/// evidence at exactly the same place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct HighlightToEvidence {
    pub kind: EvidenceKind,
    #[serde(default)]
    pub note: Option<String>,
}

/// `source_note.add` (student): a note on a highlight, on a page, or on the whole source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AddSourceNote {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    #[serde(default)]
    #[ts(type = "string | null")]
    pub highlight_id: Option<crate::Id<crate::kinds::Highlight>>,
    /// The page the note is about (ignored when it belongs to a highlight: the highlight's page).
    #[serde(default)]
    pub page: Option<u32>,
    pub text: String,
}

/// `highlight.remove` / `source_note.remove` (student; target = the record): hide it. Nothing is
/// deleted; the record keeps that it existed and when it was removed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RemoveAnnotation {}

/// A highlight as the viewer shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HighlightView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Highlight>,
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    pub page: Option<u32>,
    pub line_start: u32,
    pub line_end: u32,
    pub char_start: u32,
    pub char_end: u32,
    /// The words at that place, cut from the stored text by Folio.
    pub text: String,
    pub colour: HighlightColour,
    /// Set when the student turned this highlight into evidence.
    #[ts(type = "string | null")]
    pub evidence_id: Option<crate::Id<crate::kinds::Evidence>>,
    /// Removed by the student (kept, hidden).
    pub removed: bool,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
}

/// A note in a source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceNoteView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Note>,
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    #[ts(type = "string | null")]
    pub highlight_id: Option<crate::Id<crate::kinds::Highlight>>,
    pub page: Option<u32>,
    pub text: String,
    pub removed: bool,
    pub revision: Revision,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    /// Earlier wordings of this note, oldest first, each kept when the student changed it.
    #[serde(default)]
    pub earlier: Vec<NoteEarlier>,
}

/// One earlier wording of a note, and when it was replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct NoteEarlier {
    pub text: String,
    #[ts(type = "number")]
    pub replaced_at: TimestampMs,
}

/// `source_note.edit` (student; target = the note and the revision seen): new wording. The
/// earlier wording is kept in the note's history; nothing is lost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct EditSourceNote {
    pub text: String,
}

/// Everything the student marked in one source (`annotations.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SourceAnnotations {
    #[ts(type = "string")]
    pub asset_id: crate::Id<crate::kinds::SourceAsset>,
    /// In reading order; removed ones included and marked.
    pub highlights: Vec<HighlightView>,
    pub notes: Vec<SourceNoteView>,
}

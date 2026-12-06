//! Documents: the student's paper(s) and the writing provenance behind them.
//!
//! The body is TipTap/ProseMirror JSON (the shared document contract): every block node carries
//! a persistent `attrs.segmentId`. The core diffs each saved body against the previous one and
//! records what happened to every text segment (created, edited, moved, split, merged, deleted),
//! with the origin the window *declared* for the change (typed, pasted from inside Folio, pasted
//! from outside, inserted from an AI suggestion, restored). Folio never invents an origin: a
//! change the window did not report is recorded as "origin not reported".

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

/// Citation style of a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DocumentStyle {
    #[default]
    Apa7,
    Mla9,
    Chicago17,
    Ieee,
}

/// Document settings: style and title-page fields. Empty fields stay empty (never invented).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DocumentSettings {
    #[serde(default)]
    pub style: DocumentStyle,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub course: String,
    #[serde(default)]
    pub instructor: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub running_head: Option<String>,
    /// Page setup and named styles (ADR-0047); absent on papers that never changed them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub layout: Option<crate::layout::PaperLayout>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DocumentStatus {
    Active,
    Archived,
}

/// A document as listed in the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DocumentSummary {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Document>,
    pub name: String,
    pub status: DocumentStatus,
    pub revision: Revision,
    pub words: u32,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    #[ts(type = "number")]
    pub updated_at: TimestampMs,
}

/// A document with its settings and current body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DocumentView {
    pub summary: DocumentSummary,
    pub settings: DocumentSettings,
    /// ProseMirror JSON (`{"type":"doc","content":[…]}`).
    #[ts(type = "unknown")]
    pub body: serde_json::Value,
}

/// `document.create` (student).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct CreateDocument {
    pub name: String,
    #[serde(default)]
    pub settings: Option<DocumentSettings>,
}

/// `document.rename` (student; target: the document and the revision you saw).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RenameDocument {
    pub name: String,
}

/// `document.settings.set` (student; target: the document and the revision you saw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetDocumentSettings {
    pub settings: DocumentSettings,
}

/// Where a change to a segment came from, as the window declared it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum ChangeOrigin {
    /// Typed in the editor.
    Typed,
    /// Pasted from inside Folio: a piece of evidence or another place in a document.
    PastedInternal {
        from: InternalPasteSource,
        /// The evidence or segment it came from, when known.
        #[serde(default)]
        ref_id: Option<String>,
    },
    /// Pasted from outside Folio. `url` only when the browser supplied one with the paste.
    PastedExternal {
        #[serde(default)]
        url: Option<String>,
        /// The project source captured from that address, as Folio matched it when the save was
        /// recorded (`capture::source_for_url`). Set by the core only; absent when none matches.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        source_id: Option<String>,
    },
    /// Inserted from an AI suggestion the student accepted.
    AiInserted { suggestion_id: String },
    /// A writing-check suggestion (Folio's deterministic checker, not AI) that the student
    /// applied with a click; `rule` names the rule that suggested it.
    WritingCheck {
        rule: String,
        /// The words the fix replaced and what replaced them (ADR-0073: every fix of an "apply
        /// all" is recorded on its own). Absent in older records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        flagged: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        fix: Option<String>,
        /// Where in the passage (character offset when checked), so two fixes of the same words
        /// in one passage stay two records.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        at: Option<u32>,
    },
    /// A thesaurus synonym (Folio's built-in dictionary, not AI) that the student chose with a
    /// click: the word replaced, what replaced it and the meaning it was offered for.
    Thesaurus {
        word: String,
        replacement: String,
        sense: String,
    },
    /// The output of a recorded code run (ADR-0049) put into the paper as ordinary text with a
    /// click (ADR-0075): which run, and which of its outputs. The core checks the run exists.
    RunOutput {
        run_id: String,
        #[ts(type = "number")]
        output: u32,
    },
    /// Brought back by restoring an earlier version (recorded by the core, never the window).
    Restored {
        #[ts(type = "number")]
        from_revision: u64,
        /// Set when the text came back from the draft journal (words typed after the last save
        /// and before Folio closed): when that journal entry was written. `from_revision` is then
        /// the version the typing started from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "number", optional)]
        draft_at: Option<TimestampMs>,
    },
    /// A picture file the student imported from their computer and put in the paper (Insert ›
    /// Picture › From a file, ADR-0074). Only a picture (`image` node) whose `assetId` is
    /// `asset_id` may carry it; the core checks the file is in the project.
    Imported { asset_id: String },
    /// Taken in when two copies of a group project were combined (ADR-0060; recorded by the core,
    /// never the window): from the other copy (`theirs`), kept from this one (`ours`) or written
    /// by the student while choosing (`edited`). `from_person` names who last changed it there.
    Combined {
        merge_id: String,
        side: CombinedSide,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        from_person: Option<String>,
    },
}

/// Which copy a combined passage came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CombinedSide {
    Ours,
    Theirs,
    Edited,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum InternalPasteSource {
    Evidence,
    Document,
}

/// One declared origin for one segment in a save. A segment may have several (typed, then
/// pasted into); all are kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SegmentOriginReport {
    pub segment_id: String,
    pub origin: ChangeOrigin,
}

/// `document.save` (student; target: the document and the revision you saw).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SaveDocument {
    #[ts(type = "unknown")]
    pub body: serde_json::Value,
    #[serde(default)]
    pub origins: Vec<SegmentOriginReport>,
}

/// `document.restore` (student; target: the document and the revision you saw): make an earlier
/// version current again. A new version is written; nothing is deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RestoreDocument {
    #[ts(type = "number")]
    pub revision: u64,
}

/// `document.restore_passage` (student; target: the document and the revision you saw): bring
/// one passage back as it was in an earlier version (track changes: reject a change). The
/// passage's text in `revision` replaces its current text; a passage removed since is put back
/// where it stood; a passage added since is taken out. A new version is written with origin
/// `restored`; history is never rewritten.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct RestorePassage {
    #[ts(type = "number")]
    pub revision: u64,
    pub segment_id: String,
}

/// The assignment a project is for, as the student wrote it (project information). Empty
/// stays empty; nothing is filled in by Folio or the assistant.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct AssignmentDetails {
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub research_question: String,
    #[serde(default)]
    pub discipline: String,
    /// The citation style the assignment requires (new papers start in it); none if not said.
    #[serde(default)]
    pub citation_style: Option<DocumentStyle>,
    #[serde(default)]
    pub formatting: String,
}

/// The project's assignment details with their revision (0: never set).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AssignmentView {
    pub details: AssignmentDetails,
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number | null")]
    pub updated_at: Option<TimestampMs>,
}

/// `assignment.set` (student): replace the project's assignment details. `expected_revision`
/// is the revision the student saw (0 when never set); a stale one is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct SetAssignment {
    pub details: AssignmentDetails,
    #[ts(type = "number")]
    pub expected_revision: u64,
}

/// What happened to a segment in one version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SegmentChange {
    Created,
    Edited,
    Moved,
    /// Created by splitting another segment (`related` is the segment it was split from).
    Split,
    /// Joined into another segment (`related` is the segment that now holds its text).
    Merged,
    Deleted,
}

impl SegmentChange {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Created => "created",
            Self::Edited => "edited",
            Self::Moved => "moved",
            Self::Split => "split",
            Self::Merged => "merged",
            Self::Deleted => "deleted",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "created" => Self::Created,
            "edited" => Self::Edited,
            "moved" => Self::Moved,
            "split" => Self::Split,
            "merged" => Self::Merged,
            "deleted" => Self::Deleted,
            _ => return None,
        })
    }
}

/// One entry in a segment's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SegmentVersion {
    /// The document revision this happened in.
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub change: SegmentChange,
    /// The segment's text after the change (before it, for a deletion).
    pub text: String,
    /// The text before the change (edits only).
    pub previous_text: Option<String>,
    /// Position among the document's text segments after the change (none once deleted).
    pub position: Option<u32>,
    /// The segment it was split from or merged into.
    pub related: Option<String>,
    /// Origins the window declared for this change; empty means "origin not reported".
    pub origins: Vec<ChangeOrigin>,
    /// In a group project: the member whose Folio recorded this change (ADR-0059). Absent in a
    /// project without members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub by: Option<String>,
}

/// `segment.history`: a segment's whole life.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct SegmentHistory {
    pub segment_id: String,
    #[ts(type = "string")]
    pub document_id: crate::Id<crate::kinds::Document>,
    pub versions: Vec<SegmentVersion>,
}

/// One saved version of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DocumentVersionSummary {
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub words: u32,
    /// True when this version is stored whole (others are rebuilt from the nearest snapshot).
    pub snapshot: bool,
    /// Segment changes in this version, by kind.
    pub created: u32,
    pub edited: u32,
    pub moved: u32,
    pub deleted: u32,
    /// Set when this version restored an earlier one.
    #[ts(type = "number | null")]
    pub restored_from: Option<u64>,
}

/// An earlier version, rebuilt exactly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DocumentVersionView {
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    #[ts(type = "unknown")]
    pub body: serde_json::Value,
}

/// `draft.journal` (window, a session action, not a record): the paper as it is in the editor
/// now, as the blocks that differ from the version it started from. Written to the project's
/// draft journal within a fraction of a second of typing, so a crash loses almost nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct DraftJournalWrite {
    #[ts(type = "string")]
    pub document_id: crate::Id<crate::kinds::Document>,
    /// The saved version the editor's text is based on.
    #[ts(type = "number")]
    pub base_revision: u64,
    /// Increases with every write from one editor; `draft.clear` names the last one saved.
    #[ts(type = "number")]
    pub seq: u64,
    /// The order of the top-level blocks (segment ids) when it differs from the base version.
    #[serde(default)]
    pub order: Option<Vec<String>>,
    /// Top-level blocks that differ from the base version (new or changed), whole.
    #[serde(default)]
    #[ts(type = "unknown[]")]
    pub blocks: Vec<serde_json::Value>,
    /// Where the unsaved changes came from, as the editor declared them (as in a save).
    #[serde(default)]
    pub origins: Vec<SegmentOriginReport>,
}

/// Words typed before Folio closed that the last save does not have (`draft.pending`). Offered
/// to the student; never applied without them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DraftOffer {
    #[ts(type = "string")]
    pub document_id: crate::Id<crate::kinds::Document>,
    /// The saved version the journaled text started from.
    #[ts(type = "number")]
    pub base_revision: u64,
    /// When the last journal entry was written.
    #[ts(type = "number")]
    pub journaled_at: TimestampMs,
    /// Words the journal has that the saved paper does not (counted per passage).
    pub words_added: u32,
    /// Words the saved paper has that the journal no longer has.
    pub words_removed: u32,
    /// Passages that differ.
    pub passages: u32,
    /// The first changed passage as the journal has it (shortened), to show what comes back.
    pub preview: String,
}

/// `document_pages`: where each page begins when the PDF export lays out the paper as it is
/// now in the editor (ADR-0055, live pagination in print layout).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PageLayout {
    pub pages: Vec<PageStartView>,
    /// How long the layout took (ms), so the editor can wait longer on long papers.
    pub elapsed_ms: u32,
}

/// One printed page's beginning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PageStartView {
    /// Its number as printed ("3", "iv").
    pub number: String,
    /// The passage it begins in, when it begins in one of the paper's passages (a title page
    /// does not).
    pub segment_id: Option<String>,
    /// How far into that passage's printed text it begins (0 = its start).
    pub at: f32,
    /// It begins after that passage (with a picture, an equation or a list of contents).
    pub after: bool,
    pub columns: u8,
}

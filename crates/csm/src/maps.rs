//! Research maps (Phase 5): the project's records drawn as graphs and a timeline.
//!
//! These are *views* of records that already exist: claims and their links, evidence and where it
//! came from, sources, the citations in the paper, the writing history, AI sessions, milestones and
//! work sessions. Nothing here is a new fact. Every node names the record it stands for, so the
//! window can open it, and every edge says how Folio knows it (`observed`, `declared` or
//! `suggested`); a suggested edge is never drawn or described as established.
//!
//! The JSON is deterministic: the same project gives the same nodes and edges in the same order.
//! Layout is the window's job.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Basis, ClaimKind, SegmentChange, TextLocator, TimestampMs};

/// What a node stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MapNodeKind {
    Claim,
    Evidence,
    /// A source in the registry (`src_…`).
    Source,
    /// An imported file with no source registered for it (`ast_…`).
    File,
    /// A paper (`doc_…`).
    Document,
    /// A part of a paper: the text under one heading (id: the heading's `seg_…`), or the text
    /// before the first heading (id: `<doc id>#start`).
    Section,
    /// A concept of the student's (`cpt_…`), knowledge map.
    Concept,
    /// The student's own definition of a concept (id: `<cpt id>#definition`), knowledge map.
    Definition,
    /// A question or remaining uncertainty (`qst_…`), knowledge map.
    Question,
}

/// Plain facts about a node, each computed by a stated rule from the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MapFlag {
    /// A claim with an accepted challenge.
    Contested,
    /// A claim with a challenge nobody has answered.
    UnansweredChallenge,
    /// A hypothesis or assumption.
    Tentative,
    /// A claim whose standing lists gaps (see `gaps`).
    Gap,
    /// A claim whose kind is only the assistant's suggestion.
    KindSuggested,
    /// A claim that challenges another claim (it is drawn as a counterargument).
    Counterargument,
    /// Evidence the assistant or Capture proposed that the student has not accepted.
    Proposed,
    /// Evidence found word for word in its stored original.
    QuoteFound,
    /// Evidence whose words were not found in its original.
    QuoteNotFound,
    /// The student's own observation: no source behind it.
    OwnObservation,
    /// Evidence no claim uses yet.
    Unused,
    /// A source or file the paper never cites.
    NotCited,
    /// A source marked user-generated (a social post, a crowd-written definition).
    UserGenerated,
    /// A source marked contested.
    SourceContested,
    /// A file the student set aside (with a reason).
    SetAside,
    /// A claim withdrawn by the student (kept, drawn only where something still points at it).
    Withdrawn,
    /// A question still open.
    OpenQuestion,
    /// Something the student marked as still uncertain.
    Uncertainty,
    /// A question the student answered or dropped.
    Settled,
    /// A concept whose definition the student revised (earlier ones kept).
    Revised,
    /// A concept linked to no source yet.
    NoSource,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapNode {
    /// The record's own id (`clm_…`, `evd_…`, `src_…`, `ast_…`, `doc_…`, `seg_…`).
    pub id: String,
    pub kind: MapNodeKind,
    /// The record's own words, shortened: a claim's text, evidence's words, a source's title, a
    /// heading. Never written by a model.
    pub label: String,
    /// A second line from the record (author and year, evidence kind and place…), when there is one.
    pub detail: Option<String>,
    /// For claims: their kind (the student's, or the assistant's suggestion when `basis` is suggested).
    pub claim_kind: Option<ClaimKind>,
    /// How Folio knows this node: a claim's kind basis; evidence observed (cut from the original),
    /// declared (the student's observation, or accepted) or suggested (proposed, not accepted).
    pub basis: Option<Basis>,
    pub flags: Vec<MapFlag>,
    /// For claims: the gaps their standing lists, in words.
    pub gaps: Vec<String>,
    /// The imported file to open for this node, when there is one.
    #[ts(type = "string | null")]
    pub asset_id: Option<String>,
    /// For evidence: where its words are in the original.
    pub locator: Option<TextLocator>,
    /// For documents and sections: the paper to open.
    #[ts(type = "string | null")]
    pub document_id: Option<String>,
    /// For sections: the segment to scroll to (the heading, or the first block).
    pub segment_id: Option<String>,
    /// For sections: heading level (1–3), 0 for the text before the first heading.
    pub level: Option<u8>,
}

/// How one node bears on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MapRelation {
    /// `from` supports the claim `to`.
    Supports,
    /// `from` challenges the claim `to`.
    Challenges,
    /// `from` limits or adds a condition to the claim `to`.
    Qualifies,
    /// The claim `to` rests on `from`.
    RestsOn,
    /// The evidence `from` was taken from the source or file `to`.
    TakenFrom,
    /// The section `from` cites the source or file `to` (`count` citations).
    Cites,
    /// The document `from` contains the section `to`.
    Contains,
    /// The definition or source passage `from` defines the concept `to`.
    Defines,
    /// The concept `from` is related to `to` (the student linked them).
    Related,
    /// The question `from` is about `to`.
    About,
    /// The concept's term occurs in the source `to` (`count` times; counted by Folio).
    Mentions,
    /// A connection between sources or concepts: accepted (declared) or waiting (suggested).
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapEdge {
    /// The claim link's id (`rel_…`) where the edge is one; otherwise derived from its ends.
    pub id: String,
    pub from: String,
    pub to: String,
    pub relation: MapRelation,
    /// `suggested` edges are the assistant's proposals: they count for nothing until accepted.
    pub basis: Basis,
    /// The reason recorded with the link, when there is one.
    pub reason: Option<String>,
    /// For `cites`: how many citations; 1 otherwise.
    pub count: u32,
    /// For `cites`: how the citation reaches the source (`direct`, `evidence`, `claim`).
    pub via: Option<String>,
    /// For accepted `challenges`: nobody has answered this challenge yet.
    pub unanswered: bool,
    /// Who drew it, as the record has it (absent where the edge is not a link anyone drew).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub drawn_by: Option<EdgeAuthor>,
    /// Which record the edge is, when the student can change it from the map (then `id` is the
    /// link's `rel_…`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub link_kind: Option<MapLinkKind>,
    /// Concept to concept: the typed relation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub concept_relation: Option<crate::ConceptRelation>,
}

/// Who drew a link on a map.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum EdgeAuthor {
    /// The student drew it.
    Student,
    /// The assistant suggested it and the student accepted it.
    AssistantAccepted,
    /// The assistant suggested it; it waits for the student.
    Assistant,
    /// Folio computed it from the records by a stated rule.
    Folio,
}

/// The record behind an editable edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MapLinkKind {
    /// A claim link (`claim.link`, `claim.withdraw_link`, `claim.decide_link`); `to` is the claim.
    Claim,
    /// A learning link (`learning.link.*`); `from` is the concept or question.
    Learning,
}

/// One map: nodes and edges in a fixed order, and plain notes about what the map cannot show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapGraph {
    pub nodes: Vec<MapNode>,
    pub edges: Vec<MapEdge>,
    pub notes: Vec<String>,
}

/// A lane of the contribution timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MapLane {
    Writing,
    Sources,
    Evidence,
    Ai,
    Milestones,
    Work,
}

/// Where a writing change came from, as the record has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WritingOrigin {
    Typed,
    PastedInternal,
    PastedExternal,
    AiSuggestion,
    /// A writing-check suggestion the student applied (Folio's checker, not AI).
    WritingCheck,
    /// A thesaurus synonym the student chose (Folio's dictionary, not AI).
    Thesaurus,
    /// The output of a recorded code run, put into the text (ADR-0075).
    RunOutput,
    Restored,
    /// Taken in when two copies of a group project were combined (ADR-0060).
    Combined,
    /// A picture file imported from the student's computer into the paper (ADR-0074).
    Imported,
    /// The window did not report where it came from (undo, drop…); never guessed.
    NotReported,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapTimelineItem {
    pub lane: MapLane,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// For spans (work sessions, AI sessions): when it ended, if it has.
    #[ts(type = "number | null")]
    pub end_at: Option<TimestampMs>,
    /// The record's own words, shortened.
    pub label: String,
    /// For writing: the change and every origin reported for it (empty = not reported).
    pub change: Option<SegmentChange>,
    pub origins: Vec<WritingOrigin>,
    pub basis: Option<Basis>,
    /// The record to open: `seg_…`, `ast_…`, `src_…`, `evd_…`, `ais_…`, `wss_…`.
    pub record_id: Option<String>,
    #[ts(type = "string | null")]
    pub document_id: Option<String>,
    #[ts(type = "string | null")]
    pub asset_id: Option<String>,
    /// Who it belongs to, from the record: a person id, `owner` or `folio` (ADR-0059). Absent
    /// when the project has no members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub person: Option<String>,
}

/// A person who appears in the contribution timeline (for its filter).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TimelinePerson {
    /// A person id, `owner` or `folio`.
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct OriginCount {
    pub origin: WritingOrigin,
    pub changes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MapTimeline {
    /// Oldest first; ties broken by lane, then record id.
    pub items: Vec<MapTimelineItem>,
    #[ts(type = "number | null")]
    pub start: Option<TimestampMs>,
    #[ts(type = "number | null")]
    pub end: Option<TimestampMs>,
    /// Writing changes by origin (a change with two reported origins counts under both).
    pub writing: Vec<OriginCount>,
    /// Recorded active time in work sessions, in milliseconds.
    #[ts(type = "number")]
    pub active_ms: i64,
    /// True when older writing changes were left out to keep the map readable (`notes` says how many).
    pub truncated: bool,
    pub notes: Vec<String>,
    /// Everyone the items belong to (absent when the project has no members).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<TimelinePerson>>", optional)]
    pub people: Vec<TimelinePerson>,
}

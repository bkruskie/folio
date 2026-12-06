//! Group dialog, instructor role, key breaks and replay (ADR-0069).
//!
//! * **Key history**: every key a member held, how it changed, which key signed the change and
//!   who confirmed it, read from the record.
//! * **Problems and fixes**: refused hand-offs and imports kept on this computer (the app
//!   database, never the project record), each with the reason in plain words and a next step.
//! * **Key breaks**: a student who lost their key and has no one to confirm the new one continues
//!   under the new key; the break is recorded and shown everywhere, never hidden.
//! * **Replay**: the paper's versions in order with markers for what happened between them, and
//!   the story of one passage (who wrote it, what it cites, AI suggestions and what became of them).

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::TimestampMs;

/// What happened to a member's key, one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KeyEventKind {
    /// The key a member joined with (made on their computer).
    Joined,
    /// The key the owner recorded when adding an instructor.
    InstructorAdded,
    /// A new key signed with the old one and the new one.
    Rotated,
    /// A new key recorded without the old one (lost); a claim until confirmed.
    Replaced,
    /// Someone confirmed a replaced key after comparing fingerprints in person.
    Confirmed,
    /// The student continued under a new key with no one to confirm it: a visible break.
    Break,
}

/// One step of a member's key history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KeyEvent {
    pub kind: KeyEventKind,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// The key this step is about (the new key for a change).
    pub fingerprint: String,
    /// The key before, for a change.
    pub previous_fingerprint: Option<String>,
    /// Which keys signed this step, in words' order: fingerprints.
    pub signed_by: Vec<String>,
    /// Plain words for who signed: `old_and_new`, `new_only`, `confirmer`, `none` (recorded under
    /// the actor in the hash chain, not separately signed).
    pub signature: String,
    /// Who recorded it (a name as the record gives it).
    pub recorded_by: String,
    /// For a replacement: who confirmed it and when (None: not confirmed).
    pub confirmed_by: Option<String>,
    #[ts(type = "number | null")]
    pub confirmed_at: Option<TimestampMs>,
    /// The reason the student gave (key break), or the note.
    pub note: String,
    /// The record id of the step (change, replacement or break id), when it has one.
    pub id: Option<String>,
}

/// A member's whole key history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemberKeyHistory {
    #[ts(type = "string")]
    pub person_id: crate::Id<crate::kinds::Person>,
    pub name: String,
    pub role: crate::MemberRole,
    pub current_fingerprint: String,
    pub events: Vec<KeyEvent>,
    /// False when a change in the record does not verify (the record was altered).
    pub verified: bool,
}

/// A recorded break: someone continued a member under a new key with no one to confirm it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KeyBreakView {
    pub id: String,
    /// The member continued.
    #[ts(type = "string")]
    pub person_id: crate::Id<crate::kinds::Person>,
    pub name: String,
    /// The person on the new computer.
    #[ts(type = "string")]
    pub new_person_id: crate::Id<crate::kinds::Person>,
    pub old_fingerprint: String,
    pub new_fingerprint: String,
    pub reason: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// Events in the record before the break (where it sits in the chain).
    #[ts(type = "number")]
    pub events_before: u64,
    /// The break in words, as reports print it.
    pub words: String,
}

/// What a refused attempt was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProblemKind {
    /// Receiving a hand-off file.
    Receive,
    /// Passing the project on.
    Pass,
    /// Importing a `.folio` package.
    Import,
    /// Combining two copies.
    Combine,
    /// A key change, confirmation or break.
    Key,
}

/// The next step offered for a refused attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum NextStep {
    /// Compare the fingerprints aloud with the person.
    CompareFingerprints,
    /// Open the file as a separate copy (nothing merged).
    OpenSeparate,
    /// Combine the two copies.
    Combine,
    /// Ask the owner (or another member) to confirm a key.
    AskConfirm,
    /// Ask the instructor to confirm a key.
    AskInstructor,
    /// Write your name first.
    WriteName,
    /// Type the password again / choose the file again.
    TryAgain,
    /// Ask a student member to pass it on (an instructor cannot).
    AskStudent,
    /// Nothing to do here: read the reason.
    None,
}

/// One refused attempt, kept on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct GroupProblem {
    pub id: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub kind: ProblemKind,
    /// The project it was about (when known).
    pub project_id: Option<String>,
    pub project_name: String,
    /// The file's name (never its path).
    pub file_name: String,
    /// Who it came from or was meant for, when known.
    pub other_name: String,
    /// Why it was refused, in plain words.
    pub reason: String,
    pub next_step: NextStep,
    /// Fingerprints to compare, when the reason is about a key: (whose, fingerprint).
    pub fingerprints: Vec<(String, String)>,
    /// When the student marked it as dealt with, or when the suggested fix succeeded.
    #[ts(type = "number | null")]
    pub resolved_at: Option<TimestampMs>,
    /// The fix that succeeded and resolved it by itself (ADR-0073); none when the student marked
    /// it dealt with (or it is still open).
    #[serde(default)]
    pub fixed_by: Option<ProblemFix>,
}

/// A suggested fix that succeeded, resolving the problems it answers (ADR-0073).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ProblemFix {
    /// The two copies were combined.
    Combined,
    /// The file was opened as a separate copy.
    OpenedSeparate,
    /// A hand-off of this project was received.
    Received,
    /// The key was confirmed (in person or with a signed confirmation).
    KeyConfirmed,
    /// The student wrote their name.
    NameWritten,
    /// The project was passed on.
    Passed,
    /// The file was imported.
    Imported,
}

/// What a replay marker stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MarkerKind {
    Research,
    Ai,
    Handoff,
    Checkpoint,
    CodeRun,
    Key,
}

/// Something that happened between two versions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayMarker {
    pub kind: MarkerKind,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// The event type as recorded (`ai.session.started`…).
    pub event_type: String,
    /// The version that was current when it happened (0: before the first version).
    #[ts(type = "number")]
    pub after_revision: u64,
    /// Who it belongs to (a name as the record gives it).
    pub by: String,
    /// A short label from the record (a source title, a model name, a hand-off receiver).
    pub label: String,
}

/// One version of the paper, for replay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayVersion {
    #[ts(type = "number")]
    pub revision: u64,
    #[ts(type = "number")]
    pub at: TimestampMs,
    #[ts(type = "number")]
    pub words: u64,
    pub created: u32,
    pub edited: u32,
    pub moved: u32,
    pub deleted: u32,
    /// Who saved it (a name, in a group project; empty otherwise).
    pub by: String,
    pub restored_from: Option<u64>,
}

/// A paper's history to play back version by version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct ReplayTimeline {
    pub document_id: String,
    pub name: String,
    /// Oldest first; the last one is the final (current) version.
    pub versions: Vec<ReplayVersion>,
    /// In time order.
    pub markers: Vec<ReplayMarker>,
    /// Key breaks in the record (shown on the timeline, never hidden).
    pub key_breaks: Vec<KeyBreakView>,
}

/// A source behind a passage (cited in it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageSource {
    pub source_id: String,
    pub title: String,
    pub locator: Option<String>,
}

/// Evidence behind a passage (cited in it).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageEvidence {
    pub evidence_id: String,
    /// The words taken from the source, as recorded (None: not text, or deleted).
    pub excerpt: Option<String>,
    pub source_title: String,
    pub page: Option<u32>,
}

/// An AI suggestion that went into (or was offered for) a passage, and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageSuggestion {
    pub suggestion_id: String,
    pub model: String,
    /// The suggestion's state as recorded (`accepted`, `modified`, `rejected`…).
    pub state: String,
    pub text: Option<String>,
    /// The student's own version, when they changed it.
    pub modified_text: Option<String>,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// Edits recorded on the passage after it went in.
    pub later_edits: u32,
}

/// One passage of the final paper, told from the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageStory {
    pub segment_id: String,
    pub history: crate::SegmentHistory,
    /// Who changed it, in order of their first change (names as the record gives them).
    pub writers: Vec<String>,
    pub sources: Vec<PassageSource>,
    pub evidence: Vec<PassageEvidence>,
    pub suggestions: Vec<PassageSuggestion>,
    /// Instructor comments are not authorship; how many comments sit on it.
    pub comments: u32,
}

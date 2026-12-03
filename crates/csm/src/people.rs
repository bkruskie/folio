//! People and hand-offs between group members (ADR-0059).
//!
//! Each Folio install has one local person: a display name and an Ed25519 key pair made on this
//! computer and never sent anywhere. A project records its members (name and public key, in the
//! hash-chained record) and every hand-off from one member to the next, signed by the sender.
//! Contributions are read from the record: who did what is what the record says, never guessed.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Revision, TimestampMs};

/// This computer's person (the secret key never leaves the core).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct LocalPerson {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Person>,
    /// Empty until the student gives one.
    pub display_name: String,
    /// The public key, 64 hex characters.
    pub public_key: String,
    /// A short form of the key to compare aloud or on paper: `ab12-cd34-ef56-7890`.
    pub fingerprint: String,
    #[ts(type = "number")]
    pub created_at: TimestampMs,
    pub revision: Revision,
}

/// `person.rename` payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct RenamePerson {
    pub display_name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MemberRole {
    /// The first member recorded; records made before people were recorded are theirs.
    Owner,
    Member,
}

/// A member of a project, as its record says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MemberView {
    #[ts(type = "string")]
    pub person_id: crate::Id<crate::kinds::Person>,
    pub display_name: String,
    pub public_key: String,
    pub fingerprint: String,
    pub role: MemberRole,
    #[ts(type = "number")]
    pub joined_at: TimestampMs,
    /// True for this computer's person.
    pub is_you: bool,
    /// The last hand-off this member sent or received, if any.
    pub last_handoff: Option<HandoffView>,
}

/// One hand-off, as recorded in the project's record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandoffView {
    #[ts(type = "string")]
    pub id: crate::Id<crate::kinds::Handoff>,
    #[ts(type = "string")]
    pub from_person: crate::Id<crate::kinds::Person>,
    pub from_name: String,
    /// The member it was meant for, when the sender chose one.
    #[ts(type = "string | null")]
    pub to_person: Option<crate::Id<crate::kinds::Person>>,
    /// The name the sender wrote for the receiver (for someone not yet a member).
    pub to_name: String,
    pub note: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// Events in the record before the hand-off: the place in the chain it signs.
    #[ts(type = "number")]
    pub events_before: u64,
    /// Who received it and when (empty until someone continues from it).
    pub received: Vec<HandoffReceipt>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandoffReceipt {
    #[ts(type = "string")]
    pub person_id: crate::Id<crate::kinds::Person>,
    pub name: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
}

/// Where a person's contributions are counted. Every count is of recorded events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ContributionArea {
    Paper,
    Sources,
    Evidence,
    Claims,
    Comments,
    Ai,
    CodeRuns,
    Learning,
    Reading,
    /// Work sessions (recorded activity) and pauses of the recording.
    Work,
    Group,
    Other,
}

impl ContributionArea {
    pub fn label(self) -> &'static str {
        match self {
            ContributionArea::Paper => "Paper (passages and saves)",
            ContributionArea::Sources => "Sources and files",
            ContributionArea::Evidence => "Evidence",
            ContributionArea::Claims => "Claims",
            ContributionArea::Comments => "Comments",
            ContributionArea::Ai => "AI sessions and decisions on suggestions",
            ContributionArea::CodeRuns => "Code runs and checks",
            ContributionArea::Learning => "Learning record",
            ContributionArea::Reading => "Reading (highlights and notes)",
            ContributionArea::Work => "Work sessions",
            ContributionArea::Group => "Members and hand-offs",
            ContributionArea::Other => "Other",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct AreaCount {
    pub area: ContributionArea,
    pub events: u32,
}

/// Who a recorded event belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Contributor {
    /// A member, by their person id.
    Person {
        #[ts(type = "string")]
        person_id: crate::Id<crate::kinds::Person>,
    },
    /// Recorded before people were recorded: the project's owner.
    Owner,
    /// Folio itself (checks, extraction, backups).
    Folio,
}

/// One person's contributions, counted from the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PersonContribution {
    pub contributor: Contributor,
    /// The member's name as recorded (or "The project's owner", "Folio").
    pub name: String,
    pub fingerprint: Option<String>,
    pub areas: Vec<AreaCount>,
    /// Passages of the paper this person created or changed (segment ids, oldest first).
    pub passages: Vec<String>,
    /// Assistant sessions this person started (and events the assistant recorded in them).
    pub ai_sessions: u32,
    pub code_runs: u32,
    #[ts(type = "number | null")]
    pub first_at: Option<TimestampMs>,
    #[ts(type = "number | null")]
    pub last_at: Option<TimestampMs>,
    pub events: u32,
}

/// One passage that changed since the receiver last had the project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageChange {
    pub segment_id: String,
    #[ts(type = "string")]
    pub document_id: String,
    pub document_title: String,
    /// The recorded changes in order (`created`, `edited`, `moved`, `split`, `merged`, `deleted`)
    /// with who made each.
    pub changes: Vec<PassageStep>,
    /// The passage's words when the receiver last had it (absent: it is new to them).
    pub before: Option<String>,
    /// Its words now (absent: it was deleted).
    pub now: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct PassageStep {
    pub change: String,
    pub contributor: Contributor,
    pub name: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
}

/// How a received package continues the receiver's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum Continuity {
    /// The receiver never had this project.
    New,
    /// The package's record continues the receiver's last copy event for event.
    Continues,
    /// The receiver already has everything in it.
    AlreadyHave,
    /// Both copies were changed after they parted: refused (merging comes later).
    Concurrent,
}

/// What the receiver sees before continuing from a hand-off package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandoffInspection {
    /// A one-time token for the waiting package (the path stays in the core).
    pub token: String,
    pub file_name: String,
    #[ts(type = "string")]
    pub project_id: crate::Id<crate::kinds::Project>,
    pub project_name: String,
    pub handoff: HandoffView,
    /// The sender's key fingerprint, to compare with them.
    pub sender_fingerprint: String,
    /// True when this computer had never seen the sender's key before.
    pub first_contact: bool,
    /// The signature over the record up to the hand-off verified with the sender's key.
    pub signature_verified: bool,
    pub continuity: Continuity,
    /// Plain explanation of the continuity (and what to do when refused).
    pub explanation: String,
    /// Events new to the receiver, and from which event of the record they start.
    #[ts(type = "number")]
    pub events_new: u64,
    #[ts(type = "number")]
    pub since_event: u64,
    /// When the receiver last had it (their last hand-off or receipt), if ever.
    #[ts(type = "number | null")]
    pub you_last_had_it: Option<TimestampMs>,
    /// Everyone who held it since, in order (hand-offs between the receiver's copy and now).
    pub held_by: Vec<HandoffView>,
    /// Contributions per person in the new part of the record.
    pub by_person: Vec<PersonContribution>,
    /// Passages that changed in the new part, with who changed them.
    pub passages: Vec<PassageChange>,
    /// True when the receiver may continue from it (new or continuing, signature verified).
    pub can_continue: bool,
}

/// `handoff.pass` result for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HandoffPassed {
    pub handoff: HandoffView,
    pub file_name: String,
    pub package: crate::PackageInfo,
}

/// The local state of a project on this computer with respect to hand-offs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct HoldingState {
    #[ts(type = "string")]
    pub project_id: crate::Id<crate::kinds::Project>,
    /// `holding` (you work in it), `passed` (you passed it on: your copy opens read-only).
    pub state: String,
    pub other_name: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
}

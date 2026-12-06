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
    /// Added by the owner with the instructor's own key (ADR-0069): reviews, comments and
    /// confirms keys; not an author, and never passes the project on.
    Instructor,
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
    /// Every change of this member's key, oldest first (ADR-0060): a new key signed with the old
    /// one, or a key replaced without the old one (this member's or the one this member continues).
    pub key_changes: Vec<KeyChangeView>,
    /// When the owner recorded that this member left or was removed (their earlier work stays theirs).
    pub departed: Option<DepartureView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum KeyChangeKind {
    /// A new key, signed with the old one (the old key was still on their computer).
    Rotated,
    /// A new key without the old one (lost with a computer): recorded by the person with the new
    /// key, and to be confirmed by another member who compared the fingerprint with them in person.
    Replaced,
}

/// A change of a member's key, as the record gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct KeyChangeView {
    pub id: String,
    pub kind: KeyChangeKind,
    /// The member whose key changed.
    #[ts(type = "string")]
    pub person_id: crate::Id<crate::kinds::Person>,
    pub name: String,
    /// For a replaced key: the person (on the new computer) who now holds the new key.
    #[ts(type = "string | null")]
    pub new_person_id: Option<crate::Id<crate::kinds::Person>>,
    pub old_fingerprint: String,
    pub new_fingerprint: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// True when the old key signed the change.
    pub signed_by_old_key: bool,
    /// For a replaced key: who confirmed it after comparing fingerprints in person, and when.
    pub confirmed_by: Option<String>,
    #[ts(type = "number | null")]
    pub confirmed_at: Option<TimestampMs>,
}

/// A member who left or was removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct DepartureView {
    /// `left` or `removed`.
    pub how: String,
    #[ts(type = "number")]
    pub at: TimestampMs,
    pub by_name: String,
    pub note: String,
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
    /// Both copies were changed after they parted: never taken as it is; they can be combined
    /// passage by passage with the student's decisions (ADR-0060) or opened as a separate copy.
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
    /// Key changes recorded in the new part (or new to this computer), to show clearly.
    pub key_changes: Vec<KeyChangeView>,
    /// True when both copies changed and Folio can combine them with the student's decisions.
    pub can_merge: bool,
    /// Why the two copies cannot be combined (when they changed on both sides), in plain words.
    pub merge_refusal: Option<String>,
}

/// What a passage of the paper does when two copies are combined.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MergeOutcome {
    /// Changed only in this copy: kept.
    Ours,
    /// Changed only in the other copy: taken from it.
    Theirs,
    /// Written only in this copy: kept.
    AddedOurs,
    /// Written only in the other copy: taken in.
    AddedTheirs,
    /// Deleted in this copy, untouched in the other: stays deleted.
    DeletedOurs,
    /// Deleted in the other copy, untouched here: deleted.
    DeletedTheirs,
    /// Changed in both copies differently (or changed in one and deleted in the other): the
    /// student chooses.
    Conflict,
}

/// One passage (a top-level block of the paper) in a combination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergePassage {
    /// The decision key (`p:<document>:<segment>`).
    pub key: String,
    pub segment_id: String,
    pub outcome: MergeOutcome,
    /// Words when the copies parted, in this copy, and in the other (absent: not there).
    pub base: Option<String>,
    pub ours: Option<String>,
    pub theirs: Option<String>,
    /// Who changed it on each side since the copies parted (names as recorded).
    pub ours_by: Vec<String>,
    pub theirs_by: Vec<String>,
    /// True when the student may write their own version (a paragraph or heading without
    /// citations or notes; otherwise they choose one of the two).
    pub editable: bool,
}

/// One paper in a combination.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeDocument {
    pub document_id: String,
    pub title: String,
    /// The paper exists only in the other copy: taken in whole.
    pub new_from_theirs: bool,
    /// Passages that differ between the copies, in the order of the combined paper.
    pub passages: Vec<MergePassage>,
}

/// Items (sources, evidence, claims, comments…) taken in or changed when combining.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeItemCount {
    pub kind: String,
    /// A stable name for the kind (`sources`, `ai_sessions`, `concepts`…), for the window's
    /// translation; `kind` is the English words the record keeps.
    #[serde(default)]
    pub kind_key: String,
    /// Only in the other copy: added.
    pub added: u32,
    /// Changed only in the other copy: taken from it.
    pub taken: u32,
    /// Different in the other copy but kept as they are here (records that never change once
    /// written, a file already here, a removal that is final): listed in `kept`.
    #[serde(default)]
    pub kept: u32,
    /// Who made the items added from the other copy (names as recorded, from the actors of the
    /// other copy's own events: nothing is attributed again).
    #[serde(default)]
    pub authors: Vec<String>,
}

/// Something of the other copy kept as it is here, and why (ADR-0079).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeKept {
    pub kind: String,
    #[serde(default)]
    pub kind_key: String,
    /// What it is (a title, a term, the first words).
    pub label: String,
    /// Why it stays as it is here, and what the student can do about it, in plain words.
    pub why: String,
}

/// An item changed differently in both copies: the student chooses.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeItemConflict {
    /// The decision key (`i:<table>:<id>` or `name:<document>` / `settings:<document>`).
    pub key: String,
    pub kind: String,
    #[serde(default)]
    pub kind_key: String,
    pub label: String,
    pub ours: String,
    pub theirs: String,
    /// `ours` / `theirs` when one of the two versions removed the item (the other changed it):
    /// the choice is then between keeping it and removing it.
    #[serde(default)]
    pub removed_in: Option<String>,
}

/// What combining a received copy with this one would do, before anything is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergePlan {
    pub token: String,
    pub project_name: String,
    pub from_name: String,
    /// Events both copies share, and the events each added since.
    #[ts(type = "number")]
    pub base_events: u64,
    #[ts(type = "number")]
    pub ours_new: u64,
    #[ts(type = "number")]
    pub theirs_new: u64,
    pub documents: Vec<MergeDocument>,
    pub items: Vec<MergeItemCount>,
    pub item_conflicts: Vec<MergeItemConflict>,
    /// Decisions needed before combining (passages and items changed on both sides).
    pub decisions_needed: u32,
    /// Plain explanation of what combining keeps and what it asks.
    pub explanation: String,
    /// Layers the other copy carries that are kept apart, intact, and shown (ADR-0073): key
    /// breaks and instructor feedback. Never mixed into the student's work, never hidden.
    #[serde(default)]
    pub carried: Vec<MergeCarried>,
    /// What the other copy holds differently that stays as it is here, each with why (ADR-0079).
    #[serde(default)]
    pub kept: Vec<MergeKept>,
}

/// What kind of layer a combination carries across unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MergeCarriedKind {
    /// A member continued under a new key with no one to confirm it (ADR-0069 §5).
    KeyBreak,
    /// A signed instructor feedback file opened in the other copy (ADR-0070).
    Feedback,
}

/// One key break or instructor feedback file the other copy carries (ADR-0073).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct MergeCarried {
    pub kind: MergeCarriedKind,
    /// The key break's or the feedback import's id in the other copy.
    pub id: String,
    /// Whose key broke, or which instructor wrote the feedback.
    pub name: String,
    /// The new key's fingerprint (key break) or the instructor's key fingerprint (feedback).
    pub fingerprint: String,
    /// When the break was signed, or the feedback file made.
    #[ts(type = "number")]
    pub at: TimestampMs,
    /// The reason given for a key break (empty for feedback).
    pub reason: String,
    /// Instructor comments and highlights the feedback placed on the paper (0 for a key break).
    pub comments: u32,
    /// The same feedback file was opened in this copy too: it is kept once, and replies made on
    /// either side stay on the one comment.
    pub already_here: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum MergeChoice {
    Ours,
    Theirs,
    /// The student's own words (passages only).
    Edited,
}

/// The student's decision for one passage or item changed on both sides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
#[ts(export)]
pub struct MergeDecision {
    pub key: String,
    pub choice: MergeChoice,
    /// The student's words, for `edited`.
    #[serde(default)]
    pub text: Option<String>,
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

//! Command and event envelopes, actors and revisions (G4.1 doc 38, Stage 1 boundary section).
//!
//! The actor is deliberately **not** part of the command envelope: the trusted core derives it
//! from session state, so the UI cannot claim to be someone else.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::id::{kinds, Id};
use crate::TimestampMs;

/// Version of the boundary contract. Commands with any other version are rejected.
pub const CONTRACT_VERSION: &str = "1.0";

/// Monotonic revision of a mutable record. Writes state the revision they expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export, type = "number")] // JSON numbers; revisions stay far below 2^53
pub struct Revision(pub u64);

/// Who performed an action. Every canonical record and event carries one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
#[ts(export)]
pub enum Actor {
    /// A person using Folio on this computer (the student). Since group hand-offs (ADR-0059)
    /// the person is named by their local identity; events recorded before people were recorded
    /// carry none and belong to the project's owner. Absent from the JSON when unknown, so older
    /// records keep their exact bytes (and their place in the hash chain).
    User {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(type = "string", optional)]
        person: Option<Id<kinds::Person>>,
    },
    /// Folio itself (migrations, recovery, projections, deterministic checks).
    System,
    /// The local AI assistant, acting inside one recorded session. It may propose and suggest;
    /// it is never allowed to accept, decide or change the paper (only the student can).
    Assistant {
        #[ts(type = "string")]
        session_id: Id<kinds::AiSession>,
    },
}

impl Actor {
    /// The user with no recorded person (older records, tests, single-person use).
    pub const fn user() -> Self {
        Actor::User { person: None }
    }
    /// The user, named by their local person identity.
    pub const fn person(person: Id<kinds::Person>) -> Self {
        Actor::User { person: Some(person) }
    }
    pub fn is_user(&self) -> bool {
        matches!(self, Actor::User { .. })
    }
    /// The person who acted, when one was recorded.
    pub fn person_id(&self) -> Option<Id<kinds::Person>> {
        match self {
            Actor::User { person } => *person,
            _ => None,
        }
    }
}

/// The record a command acts on and the revision the caller last saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Target {
    pub record_id: String,
    pub expected_revision: Option<Revision>,
}

/// A request for a state change, sent by the UI to the core.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct CommandEnvelope {
    pub contract_version: String,
    #[ts(type = "string")]
    pub command_id: Id<kinds::Command>,
    pub command_type: String,
    #[ts(type = "string | null")]
    pub project_id: Option<Id<kinds::Project>>,
    pub target: Option<Target>,
    /// Retriable mutations carry one; scoped to actor + command type + project.
    pub idempotency_key: Option<String>,
    pub correlation_id: String,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

impl CommandEnvelope {
    /// Convenience constructor used by the UI client and tests.
    pub fn new(
        command_type: &str,
        project_id: Option<Id<kinds::Project>>,
        payload: serde_json::Value,
    ) -> Self {
        Self {
            contract_version: CONTRACT_VERSION.to_string(),
            command_id: Id::new(),
            command_type: command_type.to_string(),
            project_id,
            target: None,
            idempotency_key: None,
            correlation_id: Id::<kinds::Command>::new().to_string(),
            payload,
        }
    }
}

/// A fact that has already happened, published from the transactional outbox.
/// Consumers must tolerate duplicates (dedupe by `event_id`) and re-query on gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EventEnvelope {
    #[ts(type = "string")]
    pub event_id: Id<kinds::Event>,
    pub event_type: String,
    pub schema_version: u32,
    #[ts(type = "number")]
    pub occurred_at: TimestampMs,
    #[ts(type = "string | null")]
    pub project_id: Option<Id<kinds::Project>>,
    pub record_id: Option<String>,
    pub revision: Option<Revision>,
    pub actor: Actor,
    pub correlation_id: String,
    /// The command that caused this event.
    pub causation_id: Option<String>,
    /// Minimal facts only; never secrets or file contents.
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

/// An event as delivered to the UI: tagged with its stream ("app" or a project ID) and the
/// stream's monotonic sequence number, so the client can drop duplicates and detect gaps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct EventDelivery {
    pub stream: String,
    #[ts(type = "number")]
    pub sequence: u64,
    pub event: EventEnvelope,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actor_serializes_with_type_tag() {
        let json = serde_json::to_value(Actor::user()).expect("serialize");
        assert_eq!(json, serde_json::json!({"type": "user"}));
        // An older record without a person reads back as the user with none.
        let old: Actor = serde_json::from_str(r#"{"type":"user"}"#).expect("old");
        assert_eq!(old, Actor::user());
        let p = Actor::person(Id::new());
        let back: Actor = serde_json::from_value(serde_json::to_value(&p).expect("ser")).expect("de");
        assert_eq!(back, p);
        assert!(back.is_user() && back.person_id().is_some());
        let run = Actor::Assistant {
            session_id: Id::new(),
        };
        let back: Actor = serde_json::from_value(serde_json::to_value(&run).expect("ser")).expect("de");
        assert_eq!(back, run);
        assert!(!run.is_user());
    }

    #[test]
    fn command_envelope_has_no_actor_field() {
        let cmd = CommandEnvelope::new("project.create", None, serde_json::json!({"name": "x"}));
        let json = serde_json::to_value(&cmd).expect("serialize");
        assert!(json.get("actor").is_none());
        assert_eq!(json["contract_version"], CONTRACT_VERSION);
    }

    #[test]
    fn command_envelope_rejects_wrong_project_prefix() {
        let mut v =
            serde_json::to_value(CommandEnvelope::new("x", None, serde_json::json!({}))).expect("ser");
        v["project_id"] = serde_json::json!(Id::<kinds::Evidence>::new().to_string());
        assert!(serde_json::from_value::<CommandEnvelope>(v).is_err());
    }
}

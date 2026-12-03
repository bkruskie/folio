//! Authorization: deny by default (Stage 1 "Authority and approval binding").
//!
//! A command is permitted only if its type has an explicit grant for the actor's class. The
//! assistant can be granted proposals and suggestions; accepting, deciding and editing the paper
//! are granted to the user alone.

use std::collections::{HashMap, HashSet};

use csm::{Actor, ErrorCode, ErrorEnvelope};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActorClass {
    User,
    System,
    /// The local AI assistant inside a recorded session. Never granted decisions.
    Assistant,
}

impl From<&Actor> for ActorClass {
    fn from(a: &Actor) -> Self {
        match a {
            Actor::User { .. } => ActorClass::User,
            Actor::System => ActorClass::System,
            Actor::Assistant { .. } => ActorClass::Assistant,
        }
    }
}

/// Explicit grants. Anything not granted is denied.
#[derive(Debug, Default, Clone)]
pub struct Policy {
    grants: HashMap<String, HashSet<ActorClass>>,
}

impl Policy {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn grant(&mut self, command_type: &str, classes: &[ActorClass]) -> &mut Self {
        self.grants
            .entry(command_type.to_string())
            .or_default()
            .extend(classes.iter().copied());
        self
    }

    pub fn check(
        &self,
        actor: &Actor,
        command_type: &str,
        correlation_id: &str,
    ) -> Result<(), ErrorEnvelope> {
        let class = ActorClass::from(actor);
        if self.grants.get(command_type).is_some_and(|g| g.contains(&class)) {
            Ok(())
        } else {
            Err(ErrorEnvelope::new(
                ErrorCode::AuthDenied,
                "This action is not permitted. Nothing was changed.",
                correlation_id,
            ))
        }
    }
}

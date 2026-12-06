//! The Group dialog's work on the host (ADR-0069): instructors added by the owner, a lost key
//! continued with a visible break, confirmations of a replaced key signed by the confirmer and
//! carried as text, refused attempts kept in the app database, and the queries for key history,
//! problems, replay and passage stories.
//!
//! Secret keys are read only here (through `people::sign`), to sign; they never leave the core.

use std::path::Path;

use csm::{
    kinds, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id, NextStep, ProblemFix, ProblemKind,
};
use domain::{people, problems, roles, Session};
use serde_json::{json, Value};

use super::{encode, internal, no_project, stopped, CoreHost};

fn refuse(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "group")
}

/// What a refused attempt was about, for the problems list.
pub(crate) struct Attempt {
    pub kind: ProblemKind,
    pub project_id: Option<String>,
    pub project_name: String,
    pub file_name: String,
    pub other_name: String,
}

impl CoreHost {
    /// Keep a refused attempt on this computer (the app database; never the project record).
    /// Never fails the caller: a problem that cannot be kept is logged.
    pub(crate) fn note_problem(&self, a: Attempt, reason: &str, fingerprints: Vec<(String, String)>) {
        let mut next = problems::next_step_for(a.kind, reason);
        if next == NextStep::TryAgain && !fingerprints.is_empty() {
            next = NextStep::CompareFingerprints;
        }
        let payload = problems::NewProblem {
            kind: a.kind,
            project_id: a.project_id,
            project_name: a.project_name,
            file_name: a.file_name,
            other_name: a.other_name,
            reason: reason.to_string(),
            next_step: next,
            fingerprints,
        };
        let Ok(value) = serde_json::to_value(&payload) else {
            return;
        };
        let out = self.core.lock().map_err(|_| stopped()).and_then(|mut core| {
            core.execute(
                &Session::new(csm::Actor::System),
                &CommandEnvelope::new(problems::RECORD, None, value),
            )
        });
        if let Err(e) = out {
            tracing::warn!(error = %e.summary, "a refused attempt could not be kept");
        }
    }

    /// A suggested fix succeeded: resolve every open problem it answers (ADR-0073). Called right
    /// after the successful action (never by polling); never fails the caller.
    pub(crate) fn problems_fixed(
        &self,
        fix: ProblemFix,
        project_id: Option<String>,
        file_name: Option<String>,
    ) -> Vec<EventDelivery> {
        let payload = problems::Fixed {
            fix,
            project_id,
            file_name,
        };
        let Ok(value) = serde_json::to_value(&payload) else {
            return Vec::new();
        };
        let Ok(mut core) = self.core.lock() else {
            return Vec::new();
        };
        if let Err(e) = core.execute(
            &Session::new(csm::Actor::System),
            &CommandEnvelope::new(problems::FIXED, None, value),
        ) {
            tracing::warn!(error = %e.summary, "problems answered by a fix could not be resolved");
        }
        self.drain_locked(&mut core)
    }

    /// Members whose key in a file differs from the one this computer knows: (name, fingerprint
    /// here, fingerprint in the file), for "compare fingerprints".
    pub(crate) fn key_mismatches(&self, staged: &Path) -> Vec<(String, String)> {
        let Ok(conn) = rusqlite::Connection::open_with_flags(
            staged.join(domain::project::DB_FILE),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        ) else {
            return Vec::new();
        };
        if storage::harden(&conn).is_err() {
            return Vec::new();
        }
        let Ok(core) = self.core.lock() else {
            return Vec::new();
        };
        let app = core.app_db().conn();
        let mut out = Vec::new();
        for m in people::members(&conn, None).unwrap_or_default() {
            if let Ok(Some(seen)) = people::known_key(app, &m.person_id.to_string()) {
                if seen != m.public_key {
                    let n = if m.display_name.is_empty() {
                        "A member".to_string()
                    } else {
                        m.display_name.clone()
                    };
                    out.push((format!("{n} (this computer)"), people::fingerprint(&seen)));
                    out.push((format!("{n} (in the file)"), m.fingerprint.clone()));
                }
            }
        }
        out
    }

    /// The key card this computer's person gives an owner who adds them as an instructor.
    pub fn key_card(&self) -> Result<String, ErrorEnvelope> {
        let me = self.me()?;
        Ok(roles::key_card(
            &me.id.to_string(),
            &me.public_key,
            &me.display_name,
        ))
    }

    /// The owner adds an instructor from their key card (a role change: host-only).
    pub fn add_instructor(&self, card: &str) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(super::review_refusal());
        }
        let (person, key, name) = roles::parse_key_card(card).ok_or_else(|| {
            refuse("That is not a key card. Ask the instructor to copy theirs from Folio (Group › Copy my key card) and paste all of it. Nothing was changed.")
        })?;
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let pid = core.open_project_id().ok_or_else(no_project)?;
        self.join_open_project(&mut core)?;
        let out = core.execute(
            &self.session,
            &CommandEnvelope::new(
                roles::ADD_INSTRUCTOR,
                Some(pid),
                json!({ "person_id": person, "public_key": key, "display_name": name }),
            ),
        )?;
        let events = self.drain_locked(&mut core);
        Ok((out.result, events))
    }

    /// Continue `member` (whose key was lost) under this computer's key with no one to confirm
    /// it: a key break, signed with this computer's key and shown everywhere.
    pub fn key_break(
        &self,
        member: Id<kinds::Person>,
        reason: &str,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(super::review_refusal());
        }
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let pid = core.open_project_id().ok_or_else(no_project)?;
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        self.join_open_project(&mut core)?;
        let reason = reason.trim().to_string();
        for _ in 0..5 {
            let (before, prev) = {
                let db = core.project_db().ok_or_else(no_project)?;
                people::chain_state(db.conn()).map_err(|_| internal("Could not read the record."))?
            };
            let break_id = roles::new_break_id();
            let at = csm::now_ms();
            let message = roles::break_message(
                &break_id,
                &member.to_string(),
                &me.id.to_string(),
                &me.public_key,
                &reason,
                at,
                &prev,
                before,
            );
            let payload = roles::BreakPayload {
                break_id,
                person_id: member.to_string(),
                reason: reason.clone(),
                at,
                prev_hash: prev,
                events_before: before,
                signature: people::sign(core.app_db().conn(), &message)?,
            };
            let cmd = CommandEnvelope::new(
                roles::KEY_BREAK,
                Some(pid),
                serde_json::to_value(&payload).map_err(|_| internal("encode"))?,
            );
            match core.execute(&self.session, &cmd) {
                Ok(out) => {
                    let events = self.drain_locked(&mut core);
                    return Ok((out.result, events));
                }
                Err(e) if e.code == ErrorCode::ConflictStaleRevision => continue,
                Err(e) => return Err(e),
            }
        }
        Err(refuse(
            "Folio kept adding to the record while signing. Wait a moment and try again.",
        ))
    }

    /// A confirmation of a replaced key, signed with this computer's key, as text to give the
    /// student (works in review too: nothing is written to the project here).
    pub fn confirmation_code(&self, replacement_id: &str) -> Result<String, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        let pid = core.open_project_id().ok_or_else(no_project)?;
        let db = core.project_db().ok_or_else(no_project)?;
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        let (member, new_person, new_key) =
            roles::open_replacement(db.conn(), replacement_id).ok_or_else(|| {
                refuse("That key replacement is not waiting for a confirmation in this project.")
            })?;
        let mine = me.id.to_string();
        if let Some(why) = roles::confirm_refusal(db.conn(), &mine, &member, &new_person) {
            return Err(refuse(&format!("{why} Nothing was signed.")));
        }
        // Signed only with the key the record gives for this person: otherwise it would not verify.
        let in_record = people::member_key_in_record(db.conn(), &mine)
            .map_err(|_| internal("Could not read the record."))?;
        if in_record.as_deref() != Some(me.public_key.as_str()) {
            return Err(refuse(
                "Your key on this computer is not the one this project's record gives for you, so a confirmation signed with it would not be accepted. Nothing was signed.",
            ));
        }
        let mut c = roles::Confirmation {
            project_id: pid.to_string(),
            replacement_id: replacement_id.to_string(),
            person_id: member,
            new_person_id: new_person,
            new_key,
            confirmed_by: mine,
            at: csm::now_ms(),
            signature: String::new(),
        };
        c.signature = people::sign(core.app_db().conn(), &c.message())?;
        Ok(c.encode())
    }

    /// Queries for the Group dialog and replay. `None` when the name is not one of these.
    pub(super) fn groupwork_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        Some(match name {
            "people.key_card" => self.key_card().and_then(|c| encode(json!({ "card": c }))),
            "group.problems" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                let pid = args["all"]
                    .as_bool()
                    .filter(|a| *a)
                    .map_or_else(|| core.open_project_id().map(|p| p.to_string()), |_| None);
                encode(
                    problems::list(core.app_db().conn(), pid.as_deref())
                        .map_err(|_| internal("Could not read the problems."))?,
                )
            })(),
            "group.key_history" | "group.key_breaks" | "group.lost_key_options" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                match name {
                    "group.key_history" => encode(roles::key_histories(db.conn()).map_err(|e| refuse(&e))?),
                    "group.key_breaks" => encode(roles::key_breaks(db.conn())),
                    _ => {
                        let me = people::local_person(core.app_db().conn())?
                            .map(|p| p.id.to_string())
                            .unwrap_or_default();
                        let member = args["member"].as_str().unwrap_or("");
                        let (students, instructors) = roles::confirmers(db.conn(), member, &me);
                        encode(json!({ "students": students, "instructors": instructors }))
                    }
                }
            })(),
            "replay.timeline" | "passage.story" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                let doc: Id<kinds::Document> = args["document_id"]
                    .as_str()
                    .and_then(|d| d.parse().ok())
                    .ok_or_else(|| refuse("Which paper?"))?;
                let read = |_| internal("Could not read the paper's history.");
                if name == "replay.timeline" {
                    encode(
                        domain::replay::timeline(db.conn(), doc)
                            .map_err(read)?
                            .ok_or_else(|| refuse("That paper is not in this project."))?,
                    )
                } else {
                    let seg = args["segment_id"]
                        .as_str()
                        .ok_or_else(|| refuse("Which passage?"))?;
                    encode(
                        domain::replay::passage_story(db.conn(), doc, seg)
                            .map_err(read)?
                            .ok_or_else(|| refuse("That paper is not in this project."))?,
                    )
                }
            })(),
            _ => return None,
        })
    }

    /// One Group dialog action from the window (`add_instructor`, `key_break`, `confirm_code`).
    pub fn group_act(
        &self,
        action: &str,
        args: &Value,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        match action {
            "add_instructor" => self.add_instructor(args["card"].as_str().unwrap_or("")),
            "key_break" => {
                let member: Id<kinds::Person> = args["member"]
                    .as_str()
                    .and_then(|m| m.parse().ok())
                    .ok_or_else(|| refuse("Which member?"))?;
                self.key_break(member, args["reason"].as_str().unwrap_or(""))
                    .inspect_err(|e| self.note_key_problem(&e.summary))
            }
            "confirm_code" => {
                let id = args["replacement_id"].as_str().unwrap_or("");
                self.confirmation_code(id)
                    .map(|code| (json!({ "code": code }), Vec::new()))
            }
            _ => Err(refuse("That action is not known.")),
        }
    }

    fn note_key_problem(&self, reason: &str) {
        let pid = match self.core.lock() {
            Ok(core) => core.open_project_id(),
            Err(_) => return,
        };
        let name = pid.and_then(|p| self.project_name(p).ok()).unwrap_or_default();
        self.note_problem(
            Attempt {
                kind: ProblemKind::Key,
                project_id: pid.map(|p| p.to_string()),
                project_name: name,
                file_name: String::new(),
                other_name: String::new(),
            },
            reason,
            Vec::new(),
        );
    }
}

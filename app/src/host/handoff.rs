//! Group hand-offs for the shell (ADR-0059): this computer's person, membership of the open
//! project, passing the project to a group member as a signed `.folio` file, and receiving one.
//!
//! * The secret key is read from the app database only to sign, here, and never leaves the core.
//! * File paths come only from the system's dialogs (or Folio's own data folder); the window gets
//!   a one-time token for a package waiting to be received.
//! * Receiving never overwrites work: a package is taken only when its record continues this
//!   computer's copy event for event (the copy before is kept as a backup), or as a separate copy.

use std::path::{Path, PathBuf};

use csm::{
    kinds, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, HandoffInspection, HandoffPassed, Id,
    LocalPerson, PackageInfo,
};
use domain::archive;
use domain::people::{self, LocalCopy, PassPayload};
use domain::{project, Core, Session};
use serde_json::{json, Value};

use super::{encode, internal, no_project, stopped, CoreHost};

/// A received package waiting for the student's decision.
pub(crate) struct PendingHandoff {
    pub(super) token: String,
    pub(super) staging: PathBuf,
    pub(super) package: PackageInfo,
    pub(super) inspection: HandoffInspection,
}

fn refuse(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "handoff")
}

/// This computer's person, made on first use (Folio's own act, recorded in the app record).
pub(super) fn ensure_person(core: &mut Core) -> Result<LocalPerson, ErrorEnvelope> {
    let out = core.execute(
        &Session::new(csm::Actor::System),
        &CommandEnvelope::new(people::ENSURE, None, json!({})),
    )?;
    serde_json::from_value(out.result).map_err(|_| internal("Could not read this computer's person."))
}

impl CoreHost {
    /// This computer's person.
    pub fn me(&self) -> Result<LocalPerson, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person on this computer."))
    }

    /// The session this computer's person acts in (for trusted shell code).
    pub fn user_session(&self) -> Session {
        self.session.clone()
    }

    /// After a project is opened normally: make sure this computer's person is one of its members
    /// (the first to join is its owner), and keep their name current. Recorded in the project.
    pub(super) fn join_open_project(&self, core: &mut Core) -> Result<(), ErrorEnvelope> {
        let Some(pid) = core.open_project_id() else {
            return Ok(());
        };
        // A new key made since this project was last open here is recorded first (ADR-0060).
        self.record_key_change(core)?;
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        let cmd = CommandEnvelope::new(
            people::JOIN,
            Some(pid),
            json!({ "display_name": me.display_name, "public_key": me.public_key }),
        );
        core.execute(&self.session, &cmd).map(|_| ())
    }

    /// True when this computer passed `id` on and has not received it back: its copy opens
    /// read-only, so two people never work on two copies by accident.
    pub(super) fn passed_on(&self, core: &Core, id: Id<kinds::Project>) -> bool {
        people::holding(core.app_db().conn(), id)
            .ok()
            .flatten()
            .is_some_and(|h| h.state == "passed")
    }

    /// Pass the open project to a group member: record a hand-off signed with this computer's key
    /// (with the student's note), write the project as a `.folio` file at `dest` (chosen in the
    /// system's save dialog), optionally sealed with `password`, and make this copy read-only.
    pub fn pass_handoff(
        &self,
        id: Id<kinds::Project>,
        dest: &Path,
        to_person: Option<Id<kinds::Person>>,
        to_name: &str,
        note: &str,
        password: Option<&str>,
    ) -> Result<(HandoffPassed, Vec<EventDelivery>), ErrorEnvelope> {
        self.pass_handoff_inner(id, dest, to_person, to_name, note, password)
            .inspect_err(|e| {
                // Refused passes are kept on this computer with a next step (ADR-0069).
                let name = self.project_name(id).unwrap_or_default();
                let file = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                self.note_problem(
                    super::groupwork::Attempt {
                        kind: csm::ProblemKind::Pass,
                        project_id: Some(id.to_string()),
                        project_name: name,
                        file_name: file,
                        other_name: to_name.trim().chars().take(people::NAME_MAX).collect(),
                    },
                    &e.summary,
                    Vec::new(),
                );
            })
            .map(|(passed, mut events)| {
                events.extend(self.problems_fixed(csm::ProblemFix::Passed, Some(id.to_string()), None));
                (passed, events)
            })
    }

    fn pass_handoff_inner(
        &self,
        id: Id<kinds::Project>,
        dest: &Path,
        to_person: Option<Id<kinds::Person>>,
        to_name: &str,
        note: &str,
        password: Option<&str>,
    ) -> Result<(HandoffPassed, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(refuse(
                "This copy is read-only, so it cannot be passed on. Nothing was changed.",
            ));
        }
        let name = self.project_name(id)?;
        let mut events = Vec::new();
        let (handoff, events_after, head_after, to_label) = {
            let mut core = self.core.lock().map_err(|_| stopped())?;
            if core.open_project_id() != Some(id) {
                return Err(refuse("Open the project before passing it on."));
            }
            let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
            if me.display_name.trim().is_empty() {
                return Err(refuse(
                    "Write your name in Members first, so the others know who passed it on. Nothing was changed.",
                ));
            }
            self.join_open_project(&mut core)?;
            let to_name = to_name.trim().chars().take(people::NAME_MAX).collect::<String>();
            let note: String = note.trim().to_string();
            let mut passed = None;
            // Folio's own background work (reading a file) can add to the record between reading
            // its end and signing; then sign again.
            for _ in 0..5 {
                let (before, prev) = {
                    let db = core.project_db().ok_or_else(no_project)?;
                    people::chain_state(db.conn()).map_err(|_| internal("Could not read the record."))?
                };
                let handoff_id: Id<kinds::Handoff> = Id::new();
                let at = csm::now_ms();
                let message = people::handoff_message(
                    &id.to_string(),
                    &handoff_id.to_string(),
                    &me.id.to_string(),
                    to_person.map(|t| t.to_string()).as_deref(),
                    &to_name,
                    &note,
                    at,
                    &prev,
                    before,
                );
                let signature = people::sign(core.app_db().conn(), &message)?;
                let payload = PassPayload {
                    handoff_id,
                    to_person,
                    to_name: to_name.clone(),
                    note: note.clone(),
                    at,
                    prev_hash: prev,
                    events_before: before,
                    signature,
                };
                let cmd = CommandEnvelope::new(
                    people::PASS,
                    Some(id),
                    serde_json::to_value(&payload).map_err(|_| internal("encode"))?,
                );
                match core.execute(&self.session, &cmd) {
                    Ok(_) => {
                        passed = Some(handoff_id);
                        break;
                    }
                    Err(e) if e.code == ErrorCode::ConflictStaleRevision => continue,
                    Err(e) => return Err(e),
                }
            }
            let handoff_id = passed.ok_or_else(|| {
                refuse("Folio kept adding to the record while signing. Wait a moment and try again.")
            })?;
            events.extend(self.drain_locked(&mut core));
            let db = core.project_db().ok_or_else(no_project)?;
            let view = people::handoffs(db.conn())?
                .into_iter()
                .find(|h| h.id == handoff_id)
                .ok_or_else(|| internal("The hand-off was not recorded."))?;
            let (n, head) =
                people::chain_state(db.conn()).map_err(|_| internal("Could not read the record."))?;
            let label = match to_person {
                Some(p) => people::members(db.conn(), None)?
                    .into_iter()
                    .find(|m| m.person_id == p)
                    .map(|m| m.display_name)
                    .unwrap_or_default(),
                None => to_name.clone(),
            };
            // From now on this copy is read-only, before anything else can be added to it.
            self.review.store(true, std::sync::atomic::Ordering::SeqCst);
            people::set_holding(core.app_db().conn(), id, "passed", n, &head, &label)?;
            (view, n, head, label)
        };
        let info = archive::export(&self.dirs.data, id, &name, dest, password)
            .map_err(|e| ErrorEnvelope::new(ErrorCode::StorageIo, e.summary(), "handoff"))?;
        if info.events != events_after || info.fingerprint != head_after {
            return Err(refuse(
                "Something was added to the record while the file was written, so it would not show what you handed over. Pass it on again.",
            ));
        }
        let file_name = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        events.extend(self.record_package(&self.session, &info, "export", &file_name)?);
        tracing::info!(to = %to_label, "project passed on");
        Ok((
            HandoffPassed {
                handoff,
                file_name,
                package: info,
            },
            events,
        ))
    }

    /// Look at a hand-off file (chosen in the system's open dialog) before continuing from it:
    /// verified as a package, then its closing hand-off's signature, the members' keys against the
    /// ones this computer saw before, and whether it continues this computer's copy. Nothing is
    /// added to the library yet; the window gets the inspection and a token.
    pub fn inspect_handoff(
        &self,
        path: &Path,
        password: Option<&str>,
    ) -> Result<HandoffInspection, ErrorEnvelope> {
        self.cancel_handoff();
        let staging = project::new_staging(&self.dirs.data);
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let attempt = |pid: Option<String>, project: &str, other: &str| super::groupwork::Attempt {
            kind: csm::ProblemKind::Receive,
            project_id: pid,
            project_name: project.to_string(),
            file_name: file_name.clone(),
            other_name: other.to_string(),
        };
        let info = match archive::unpack(path, password, &staging) {
            Ok(i) => i,
            Err(e) => {
                let _ = project::remove_tree(&staging);
                let e = super::packages::package_error(e);
                // A password asked for is not a refusal: the window asks for it.
                if e.code != ErrorCode::AuthDenied {
                    self.note_problem(attempt(None, "", ""), &e.summary, Vec::new());
                }
                return Err(e);
            }
        };
        let token = Id::<kinds::Command>::new().to_string();
        match self.inspect_staged(&staging, &info, token.clone(), file_name.clone()) {
            Ok(inspection) => {
                // Refused as it is (both changed, a member who left…): kept with a next step.
                if !inspection.can_continue && inspection.continuity != csm::Continuity::AlreadyHave {
                    self.note_problem(
                        attempt(
                            Some(info.project_id.to_string()),
                            &inspection.project_name,
                            &inspection.handoff.from_name,
                        ),
                        &inspection.explanation,
                        Vec::new(),
                    );
                }
                if let Ok(mut g) = self.pending_handoff.lock() {
                    *g = Some(PendingHandoff {
                        token,
                        staging,
                        package: info,
                        inspection: inspection.clone(),
                    });
                }
                Ok(inspection)
            }
            Err(e) => {
                let fps = self.key_mismatches(&staging);
                let _ = project::remove_tree(&staging);
                self.note_problem(
                    attempt(Some(info.project_id.to_string()), &info.name, ""),
                    &e.summary,
                    fps,
                );
                Err(e)
            }
        }
    }

    pub(super) fn inspect_staged(
        &self,
        staging: &Path,
        info: &PackageInfo,
        token: String,
        file_name: String,
    ) -> Result<HandoffInspection, ErrorEnvelope> {
        let staged = rusqlite::Connection::open_with_flags(
            staging.join(project::DB_FILE),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| internal("Could not read the unpacked project."))?;
        // Another person's database (audit O9).
        storage::harden(&staged).map_err(|_| internal("Could not read the unpacked project."))?;
        let core = self.core.lock().map_err(|_| stopped())?;
        let app = core.app_db().conn();
        let registered = project::list(app, None)?
            .into_iter()
            .find(|p| p.id == info.project_id);
        let holding = people::holding(app, info.project_id)?;
        let local_conn = match &registered {
            Some(_) => Some(self.project_conn(info.project_id)?),
            None => None,
        };
        let position = match &local_conn {
            Some(c) => Some(people::chain_state(c).map_err(|_| internal("Could not read your copy."))?),
            None => holding.as_ref().map(|h| (h.events, h.head.clone())),
        };
        let local = LocalCopy {
            position,
            conn: local_conn.as_ref(),
            last_had_at: holding.as_ref().map(|h| h.at),
        };
        let name = registered.map(|p| p.name).unwrap_or_else(|| info.name.clone());
        let mut i = people::inspect(&staged, app, info.project_id, &name, &local, token, file_name)
            .map_err(|e| refuse(&e))?;
        // A copy passed on is read-only here: nothing is combined into it until it comes back.
        if i.can_merge && holding.as_ref().is_some_and(|h| h.state == "passed") {
            let other = holding
                .as_ref()
                .map(|h| h.other_name.clone())
                .filter(|n| !n.is_empty());
            let why = format!(
                "You passed this project to {}, so your copy is read-only until it comes back; combine the copies once you hold it again, or open this file as a separate copy.",
                other.as_deref().unwrap_or("a group member")
            );
            i.explanation = format!(
                "Your copy and this file were both changed after they parted (they share the first {} events), so taking it as it is would lose work. {why}",
                i.since_event
            );
            i.can_merge = false;
            i.merge_refusal = Some(why);
        }
        Ok(i)
    }

    /// Forget a hand-off file waiting for a decision (its unpacked copy is removed).
    pub fn cancel_handoff(&self) {
        let gone = self.pending_handoff.lock().ok().and_then(|mut g| g.take());
        if let Some(p) = gone {
            let _ = project::remove_tree(&p.staging);
        }
    }

    /// The student's decision on a waiting hand-off file: continue from it (`separate` false), or
    /// open it as a separate copy beside theirs. Returns the project and the recorded events.
    pub fn accept_handoff(
        &self,
        token: &str,
        separate: bool,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let project = self.pending_handoff.lock().ok().and_then(|g| {
            g.as_ref()
                .filter(|p| p.token == token)
                .map(|p| p.package.project_id)
        });
        let (out, mut events) = self.accept_handoff_inner(token, separate)?;
        // The problems this answers resolve by themselves (ADR-0073).
        let fix = if separate {
            csm::ProblemFix::OpenedSeparate
        } else {
            csm::ProblemFix::Received
        };
        events.extend(self.problems_fixed(fix, project.map(|p| p.to_string()), None));
        Ok((out, events))
    }

    fn accept_handoff_inner(
        &self,
        token: &str,
        separate: bool,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let pending = self
            .pending_handoff
            .lock()
            .map_err(|_| stopped())?
            .take()
            .filter(|p| p.token == token)
            .ok_or_else(|| refuse("Choose the file again. Nothing was changed."))?;
        let staging_name = pending
            .staging
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let sender = pending.inspection.handoff.from_name.clone();
        if separate {
            let name = format!(
                "{} (from {})",
                pending.inspection.project_name,
                if sender.is_empty() { "a member" } else { &sender }
            );
            let name: String = name.chars().take(70).collect();
            let out = self.run(&CommandEnvelope::new(
                project::IMPORT_UNPACKED,
                None,
                json!({ "staging": staging_name, "project_id": pending.package.project_id, "name": name,
                        "from": "copy", "fingerprint": pending.package.fingerprint }),
            ));
            if out.is_err() {
                let _ = project::remove_tree(&pending.staging);
            }
            return out;
        }
        // Look again: this computer's copy may have changed since the file was inspected.
        let fresh = match self.inspect_staged(
            &pending.staging,
            &pending.package,
            pending.token.clone(),
            pending.inspection.file_name.clone(),
        ) {
            Ok(i) => i,
            Err(e) => {
                let _ = project::remove_tree(&pending.staging);
                return Err(e);
            }
        };
        if !fresh.can_continue {
            let _ = project::remove_tree(&pending.staging);
            return Err(refuse(&format!("{} Nothing was changed.", fresh.explanation)));
        }
        let pid = pending.package.project_id;
        let mut events = Vec::new();
        let registered = {
            let core = self.core.lock().map_err(|_| stopped())?;
            project::list(core.app_db().conn(), None)?
                .into_iter()
                .any(|p| p.id == pid)
        };
        if registered {
            // Keep this computer's copy as a backup, then put the continued record in its place.
            {
                let mut core = self.core.lock().map_err(|_| stopped())?;
                if core.open_project_id() == Some(pid) {
                    project::close(&mut core);
                    self.review.store(false, std::sync::atomic::Ordering::SeqCst);
                    if let Ok(mut p) = self.projection.lock() {
                        *p = None;
                    }
                }
            }
            match self.back_up_now(&Session::new(csm::Actor::System), pid) {
                Ok((_, evs)) => events.extend(evs),
                Err(e) => {
                    let _ = project::remove_tree(&pending.staging);
                    return Err(ErrorEnvelope::new(
                        ErrorCode::StorageIo,
                        format!(
                            "Your copy could not be backed up first ({}), so nothing was changed.",
                            e.summary
                        ),
                        "handoff",
                    ));
                }
            }
            let dir = project::project_dir(&self.dirs.data, pid);
            let aside = project::projects_dir(&self.dirs.data)
                .join(".trash")
                .join(format!("{pid}-{}", csm::now_ms()));
            let moved = std::fs::create_dir_all(aside.parent().unwrap_or(&aside))
                .and_then(|_| std::fs::rename(&dir, &aside))
                .and_then(|_| {
                    std::fs::rename(&pending.staging, &dir).inspect_err(|_| {
                        let _ = std::fs::rename(&aside, &dir);
                    })
                });
            if moved.is_err() {
                let _ = project::remove_tree(&pending.staging);
                return Err(ErrorEnvelope::new(
                    ErrorCode::StorageIo,
                    "Folio could not put the received project in place. Your copy is unchanged.",
                    "handoff",
                ));
            }
            let _ = project::remove_tree(&aside);
        } else {
            let (_, evs) = self
                .run(&CommandEnvelope::new(
                    project::IMPORT_UNPACKED,
                    None,
                    json!({ "staging": staging_name, "project_id": pid, "name": pending.inspection.project_name,
                            "from": "handoff", "fingerprint": pending.package.fingerprint }),
                ))
                .inspect_err(|_| {
                    let _ = project::remove_tree(&pending.staging);
                })?;
            events.extend(evs);
        }
        // This computer holds it now; remember the members' keys.
        {
            let core = self.core.lock().map_err(|_| stopped())?;
            let staged = self.project_conn(pid)?;
            let (n, head) =
                people::chain_state(&staged).map_err(|_| internal("Could not read the record."))?;
            people::set_holding(core.app_db().conn(), pid, "holding", n, &head, &sender)?;
            people::remember_members(core.app_db().conn(), &people::members(&staged, None)?)?;
        }
        let (opened, evs) = self.run(&CommandEnvelope {
            target: Some(csm::Target {
                record_id: pid.to_string(),
                expected_revision: None,
            }),
            ..CommandEnvelope::new(project::OPEN, None, json!({}))
        })?;
        events.extend(evs);
        let (_, evs) = self.run(&CommandEnvelope::new(
            people::RECEIVE,
            Some(pid),
            json!({ "handoff_id": fresh.handoff.id, "first_contact": fresh.first_contact }),
        ))?;
        events.extend(evs);
        Ok((
            json!({ "project": opened, "handoff": fresh.handoff, "continuity": fresh.continuity }),
            events,
        ))
    }

    /// Queries for people and hand-offs. `None` when the name is not one of these.
    pub(super) fn people_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        Some(match name {
            "people.me" => self.me().and_then(encode),
            "people.members" | "people.contributions" | "handoff.list" | "handoff.state" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                let pid = core.open_project_id().ok_or_else(no_project)?;
                let db = core.project_db().ok_or_else(no_project)?;
                let me = people::local_person(core.app_db().conn())?.map(|p| p.id);
                match name {
                    "people.members" => encode(people::members(db.conn(), me)?),
                    "people.contributions" => encode(
                        people::contributions(db.conn(), args["since_event"].as_u64().unwrap_or(0))
                            .map_err(|_| internal("Could not count contributions."))?,
                    ),
                    "handoff.list" => encode(people::handoffs(db.conn())?),
                    _ => {
                        let h = people::holding(core.app_db().conn(), pid)?;
                        encode(json!({
                            "project_id": pid,
                            "state": h.as_ref().map(|h| h.state.clone()).unwrap_or_else(|| "holding".into()),
                            "other_name": h.as_ref().map(|h| h.other_name.clone()),
                            "at": h.as_ref().map(|h| h.at),
                        }))
                    }
                }
            })(),
            "learning.review.person" => (|| {
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    people::learning_review(db.conn(), args["person"].as_str())
                        .map_err(|_| internal("Could not read the learning review."))?,
                )
            })(),
            "handoff.pending" => {
                let p = self
                    .pending_handoff
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|p| p.inspection.clone()));
                encode(p)
            }
            _ => return None,
        })
    }
}

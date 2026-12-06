//! Group projects on the host, continued (ADR-0060): a new key for this computer's person, a
//! lost key replaced, and combining a received copy with this one when both changed.
//!
//! * Secret keys are read only here, to sign; they never leave the core.
//! * Combining reads the received file (already verified as a signed hand-off) and this copy,
//!   shows the student what would happen, and changes nothing until every passage and item
//!   changed on both sides has a decision. This copy is backed up first; the combination is one
//!   signed command, refused whole if anything does not check.

use csm::{
    kinds, CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, Id, LocalPerson, MergeDecision,
    MergePlan,
};
use domain::{group, merge, people, project, Session};
use serde_json::{json, Value};

use super::{internal, no_project, stopped, CoreHost};

fn refuse(why: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, why, "handoff")
}

impl CoreHost {
    /// Record in the open project any key change this computer's person made since it was last
    /// open here: signed with the old key (kept aside for this) and the new one.
    pub(super) fn record_key_change(&self, core: &mut domain::Core) -> Result<(), ErrorEnvelope> {
        let Some(pid) = core.open_project_id() else {
            return Ok(());
        };
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        for _ in 0..5 {
            let (recorded, before, prev) = {
                let db = core.project_db().ok_or_else(no_project)?;
                let k = group::current_key(db.conn(), &me.id.to_string()).map_err(|e| refuse(&e))?;
                let (n, h) =
                    people::chain_state(db.conn()).map_err(|_| internal("Could not read the record."))?;
                (k, n, h)
            };
            let Some(old) = recorded.filter(|k| *k != me.public_key) else {
                return Ok(());
            };
            if !group::is_retired(core.app_db().conn(), &old) {
                // Not a key this computer ever held: nothing can be signed for it.
                return Ok(());
            }
            let change_id = group::new_change_id();
            let at = csm::now_ms();
            let message = group::key_message(
                &change_id,
                &me.id.to_string(),
                &old,
                &me.public_key,
                at,
                &prev,
                before,
            );
            let payload = group::RekeyPayload {
                change_id,
                old_signature: group::sign_with(core.app_db().conn(), &old, &message)?,
                new_signature: people::sign(core.app_db().conn(), &message)?,
                previous_key: old,
                public_key: me.public_key.clone(),
                at,
                prev_hash: prev,
                events_before: before,
            };
            let cmd = CommandEnvelope::new(
                group::REKEY,
                Some(pid),
                serde_json::to_value(&payload).map_err(|_| internal("encode"))?,
            );
            match core.execute(&self.session, &cmd) {
                Ok(_) => continue,
                Err(e) if e.code == ErrorCode::ConflictStaleRevision => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    /// Make a new key for this computer's person (the old one is kept to sign the change in each
    /// project the next time it opens; the open project records it now).
    pub fn new_key(&self) -> Result<(LocalPerson, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(refuse(
                "This copy is read-only. Open a project you hold, or close this one, to make a new key.",
            ));
        }
        let mut core = self.core.lock().map_err(|_| stopped())?;
        core.execute(
            &self.session,
            &CommandEnvelope::new(group::PERSON_REKEY, None, json!({})),
        )?;
        if core.open_project_id().is_some() {
            self.record_key_change(&mut core)?;
        }
        let events = self.drain_locked(&mut core);
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        Ok((me, events))
    }

    /// Record that this computer's person continues `member`, whose key was lost: signed with
    /// this computer's key, and shown as not confirmed until another member confirms it in person.
    pub fn replace_lost_key(
        &self,
        member: Id<kinds::Person>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        if self.in_review() {
            return Err(refuse("This copy is read-only. Nothing was changed."));
        }
        let mut core = self.core.lock().map_err(|_| stopped())?;
        let pid = core.open_project_id().ok_or_else(no_project)?;
        let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
        self.join_open_project(&mut core)?;
        for _ in 0..5 {
            let (before, prev) = {
                let db = core.project_db().ok_or_else(no_project)?;
                people::chain_state(db.conn()).map_err(|_| internal("Could not read the record."))?
            };
            let replacement_id = group::new_change_id();
            let at = csm::now_ms();
            let message = group::replace_message(
                &replacement_id,
                &member.to_string(),
                &me.id.to_string(),
                &me.public_key,
                at,
                &prev,
                before,
            );
            let payload = group::ReplacePayload {
                replacement_id,
                person_id: member.to_string(),
                at,
                prev_hash: prev,
                events_before: before,
                signature: people::sign(core.app_db().conn(), &message)?,
            };
            let cmd = CommandEnvelope::new(
                group::REPLACE_KEY,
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

    /// The waiting hand-off file, if `token` names it: (staging folder, package, inspection).
    fn pending_for(
        &self,
        token: &str,
    ) -> Result<(std::path::PathBuf, csm::PackageInfo, csm::HandoffInspection), ErrorEnvelope> {
        let g = self.pending_handoff.lock().map_err(|_| stopped())?;
        g.as_ref()
            .filter(|p| p.token == token)
            .map(|p| (p.staging.clone(), p.package.clone(), p.inspection.clone()))
            .ok_or_else(|| refuse("Choose the file again. Nothing was changed."))
    }

    /// Why this copy cannot take a combination now (passed on, or open read-only).
    fn merge_blocked(&self, pid: Id<kinds::Project>) -> Result<Option<String>, ErrorEnvelope> {
        let core = self.core.lock().map_err(|_| stopped())?;
        if self.passed_on(&core, pid) {
            let other = people::holding(core.app_db().conn(), pid)?
                .map(|h| h.other_name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "a group member".into());
            return Ok(Some(format!(
                "You passed this project to {other}, so your copy is read-only until it comes back. Combine the copies once you hold it again, or open this file as a separate copy."
            )));
        }
        Ok(None)
    }

    /// What combining the waiting file with this copy would do, before anything changes: every
    /// passage that differs (taken from one side, or a decision), items added or taken, and the
    /// items changed on both sides.
    pub fn merge_plan(&self, token: &str) -> Result<MergePlan, ErrorEnvelope> {
        let (staging, info, inspection) = self.pending_for(token)?;
        if !inspection.can_merge {
            return Err(refuse(
                inspection
                    .merge_refusal
                    .as_deref()
                    .unwrap_or("These copies do not need combining."),
            ));
        }
        if let Some(why) = self.merge_blocked(info.project_id)? {
            return Err(refuse(&why));
        }
        let staged = open_staged(&staging)?;
        let local = self.project_conn(info.project_id)?;
        let since = inspection.since_event;
        let read = |e: rusqlite::Error| internal(&format!("Could not read the copies ({e})."));
        let ours_after = domain::audit::rows_after(&local, since).map_err(read)?;
        let theirs_after = domain::audit::rows_after(&staged, since).map_err(read)?;
        let side = merge::read_side(&staged).map_err(read)?;
        let from_words = if inspection.handoff.from_name.is_empty() {
            "the other member".to_string()
        } else {
            inspection.handoff.from_name.clone()
        };
        let prepared = merge::prepare(
            &local,
            &info.project_id.to_string(),
            &side,
            &theirs_after,
            &from_words,
        )
        .map_err(|e| refuse(&e))?;
        let c = merge::compute(
            &local,
            since,
            &ours_after,
            &prepared.side,
            &theirs_after,
            &from_words,
        )
        .map_err(|e| refuse(&e))?;
        // Every file new to this copy must be in the received file, whole (ADR-0079).
        check_files(&staging, &prepared.side, &from_words, false, None)?;
        let ours_by = passage_people(&local, since).map_err(read)?;
        let theirs_by = passage_people(&staged, since).map_err(read)?;
        let documents = merge::passages(&c, &ours_by, &theirs_by);
        let needed = merge::needed(&c).len() as u32;
        let from = if inspection.handoff.from_name.is_empty() {
            "the other member".to_string()
        } else {
            inspection.handoff.from_name.clone()
        };
        Ok(MergePlan {
            token: token.to_string(),
            project_name: inspection.project_name.clone(),
            from_name: from.clone(),
            base_events: since,
            ours_new: ours_after.len() as u64,
            theirs_new: theirs_after.len() as u64,
            documents,
            items: c.items.clone(),
            item_conflicts: c.item_conflicts.clone(),
            decisions_needed: needed,
            explanation: format!(
                "Both records are kept whole; the combination is one new signed event in yours. Passages changed only in your copy stay; passages changed only in {from}'s are taken from it. {} Nothing is combined until you choose{}.",
                if needed == 0 {
                    "Nothing was changed in both copies, so there is nothing to choose.".to_string()
                } else {
                    format!("{needed} passage(s) or item(s) changed in both: choose one version of each, or write your own words for a passage.")
                },
                if needed == 0 { " “Combine the copies”" } else { "" }
            ),
            carried: prepared.carried,
            kept: c.kept.iter().chain(prepared.kept.iter()).cloned().collect(),
        })
    }

    /// Combine the waiting file with this copy, with the student's decisions: this copy is backed
    /// up, then one signed command keeps the other record whole, joins the items and saves the
    /// combined paper. The hand-off is recorded as received.
    pub fn merge_decide(
        &self,
        token: &str,
        decisions: Vec<MergeDecision>,
    ) -> Result<(Value, Vec<EventDelivery>), ErrorEnvelope> {
        let (staging, info, _) = self.pending_for(token)?;
        // Look again: this copy may have changed since the file was inspected.
        let fresh = self.inspect_staged(&staging, &info, token.to_string(), String::new())?;
        if !fresh.can_merge {
            return Err(refuse(&format!("{} Nothing was changed.", fresh.explanation)));
        }
        let pid = info.project_id;
        if let Some(why) = self.merge_blocked(pid)? {
            return Err(refuse(&why));
        }
        let mut events = Vec::new();
        // Work in this copy, open normally.
        let open_here = self.core.lock().map_err(|_| stopped())?.open_project_id() == Some(pid);
        if !open_here || self.in_review() {
            let (_, evs) = self.run(&CommandEnvelope {
                target: Some(csm::Target {
                    record_id: pid.to_string(),
                    expected_revision: None,
                }),
                ..CommandEnvelope::new(project::OPEN, None, json!({}))
            })?;
            events.extend(evs);
        }
        if self.in_review() {
            return Err(refuse("This copy is read-only. Nothing was changed."));
        }
        let (_, evs) = self
            .back_up_now(&Session::new(csm::Actor::System), pid)
            .map_err(|e| {
                ErrorEnvelope::new(
                    ErrorCode::StorageIo,
                    format!(
                        "Your copy could not be backed up first ({}), so nothing was changed.",
                        e.summary
                    ),
                    "handoff",
                )
            })?;
        events.extend(evs);
        let staged = open_staged(&staging)?;
        let since = fresh.since_event;
        let read = |e: rusqlite::Error| internal(&format!("Could not read the copies ({e})."));
        let branch = domain::audit::rows_after(&staged, since).map_err(read)?;
        let theirs = merge::read_side(&staged).map_err(read)?;
        let (theirs_events, theirs_head) = people::chain_state(&staged).map_err(read)?;
        let decisions_value = serde_json::to_value(&decisions).map_err(|_| internal("encode"))?;
        // Files new to this copy go into its store first, each checked against its fingerprint
        // while it is copied (content-addressed: a file already there is never overwritten, and
        // one that is not used after all is only an unused copy).
        {
            let local = self.project_conn(pid)?;
            let theirs_after = &branch;
            let prepared = merge::prepare(
                &local,
                &pid.to_string(),
                &theirs,
                theirs_after,
                &fresh.handoff.from_name,
            )
            .map_err(|e| refuse(&e))?;
            let store = project::project_dir(&self.dirs.data, pid).join("blobs");
            check_files(
                &staging,
                &prepared.side,
                &fresh.handoff.from_name,
                true,
                Some(&store),
            )?;
        }
        let mut done = None;
        {
            let mut core = self.core.lock().map_err(|_| stopped())?;
            if core.open_project_id() != Some(pid) {
                return Err(refuse("Open the project before combining. Nothing was changed."));
            }
            self.join_open_project(&mut core)?;
            let me = people::local_person(core.app_db().conn())?.ok_or_else(|| internal("No person."))?;
            for _ in 0..5 {
                let (ours_events, ours_head, base_hash) = {
                    let db = core.project_db().ok_or_else(no_project)?;
                    let (n, h) = people::chain_state(db.conn()).map_err(read)?;
                    let b = people::hash_at(db.conn(), since).map_err(read)?.ok_or_else(|| {
                        refuse("Your copy no longer holds the shared part. Nothing was changed.")
                    })?;
                    (n, h, b)
                };
                let merge_id = Id::<kinds::Merge>::new().to_string();
                let at = csm::now_ms();
                let message = merge::merge_message(
                    &merge_id,
                    &me.id.to_string(),
                    &fresh.handoff.from_person.to_string(),
                    &fresh.handoff.id.to_string(),
                    since,
                    &base_hash,
                    ours_events,
                    &ours_head,
                    theirs_events,
                    &theirs_head,
                    &decisions_value,
                    at,
                );
                let payload = merge::ApplyPayload {
                    merge_id,
                    handoff_id: fresh.handoff.id.to_string(),
                    from_person: fresh.handoff.from_person.to_string(),
                    base_events: since,
                    base_hash,
                    ours_events,
                    ours_head,
                    theirs_events,
                    theirs_head: theirs_head.clone(),
                    branch: branch.clone(),
                    theirs: theirs.clone(),
                    decisions: decisions.clone(),
                    at,
                    signature: people::sign(core.app_db().conn(), &message)?,
                };
                let cmd = CommandEnvelope::new(
                    merge::APPLY,
                    Some(pid),
                    serde_json::to_value(&payload).map_err(|_| internal("encode"))?,
                );
                match core.execute(&self.session, &cmd) {
                    Ok(out) => {
                        done = Some(out.result);
                        break;
                    }
                    Err(e) if e.code == ErrorCode::ConflictStaleRevision => continue,
                    Err(e) => return Err(e),
                }
            }
            events.extend(self.drain_locked(&mut core));
        }
        let result =
            done.ok_or_else(|| refuse("Folio kept adding to the record while combining. Try again."))?;
        // The sender's hand-off is now in this copy: received, and their keys remembered.
        let (_, evs) = self.run(&CommandEnvelope::new(
            people::RECEIVE,
            Some(pid),
            json!({ "handoff_id": fresh.handoff.id, "first_contact": fresh.first_contact }),
        ))?;
        events.extend(evs);
        {
            let core = self.core.lock().map_err(|_| stopped())?;
            let db = core.project_db().ok_or_else(no_project)?;
            let (n, head) = people::chain_state(db.conn()).map_err(read)?;
            people::set_holding(
                core.app_db().conn(),
                pid,
                "holding",
                n,
                &head,
                &fresh.handoff.from_name,
            )?;
            people::remember_members(core.app_db().conn(), &people::members(db.conn(), None)?)?;
        }
        self.cancel_handoff();
        events.extend(self.problems_fixed(csm::ProblemFix::Combined, Some(pid.to_string()), None));
        Ok((json!({ "project_id": pid, "merge": result }), events))
    }
}

/// Check (and with `copy`, store here) every file of the other copy that is new to this one:
/// the received file must hold it, and its contents must match its fingerprint.
fn check_files(
    staging: &std::path::Path,
    side: &merge::Side,
    from: &str,
    copy: bool,
    store: Option<&std::path::Path>,
) -> Result<(), ErrorEnvelope> {
    let from = if from.is_empty() { "the other member" } else { from };
    let theirs = storage::BlobStore::open(&staging.join("blobs"))
        .map_err(|_| internal("Could not read the received files."))?;
    let ours = match (copy, store) {
        (true, Some(s)) => {
            Some(storage::BlobStore::open(s).map_err(|_| internal("Could not open this project's files."))?)
        }
        _ => None,
    };
    for a in side.rows.get("assets").into_iter().flatten() {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        if s("retention") != "kept" {
            continue;
        }
        let (sha, name) = (s("sha256"), s("name"));
        let missing = || {
            refuse(&format!(
                "The file “{name}” from {from}'s copy is missing from the received file, or its contents do not match its fingerprint. Nothing was combined. Ask {from} to pass the project again."
            ))
        };
        let path = theirs.path_for(&sha).map_err(|_| missing())?;
        if !path.is_file() {
            return Err(missing());
        }
        if let Some(ours) = &ours {
            if ours.exists(&sha).unwrap_or(false) {
                continue;
            }
            // Hashed while copied: what is stored is what the fingerprint names, or nothing.
            let stored = ours.put_file(&path).map_err(|_| missing())?;
            if stored.sha256 != sha {
                return Err(missing());
            }
        } else {
            let mut f = std::fs::File::open(&path).map_err(|_| missing())?;
            let mut h = <sha2::Sha256 as sha2::Digest>::new();
            std::io::copy(&mut f, &mut h).map_err(|_| missing())?;
            if hex::encode(sha2::Digest::finalize(h)) != sha {
                return Err(missing());
            }
        }
    }
    Ok(())
}

fn open_staged(staging: &std::path::Path) -> Result<rusqlite::Connection, ErrorEnvelope> {
    rusqlite::Connection::open_with_flags(
        staging.join(project::DB_FILE),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .map_err(|_| internal("Could not read the unpacked project."))
}

/// Who changed each passage after the first `skip` events (names as that copy records them).
fn passage_people(
    conn: &rusqlite::Connection,
    skip: u64,
) -> rusqlite::Result<std::collections::HashMap<String, Vec<String>>> {
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    for p in people::passages_since(conn, skip, None)? {
        let list = out.entry(p.segment_id.clone()).or_default();
        for s in p.changes {
            if !list.contains(&s.name) {
                list.push(s.name);
            }
        }
    }
    Ok(out)
}

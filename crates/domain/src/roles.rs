//! Instructors, key history and key breaks (ADR-0069).
//!
//! * **Instructor.** The owner adds an instructor with the instructor's own key (from the key card
//!   the instructor's Folio shows: person id, public key, name; the fingerprint is compared aloud).
//!   An instructor is a member of kind `instructor`: they review, comment and confirm keys; they
//!   are **not an author** (their actions are never counted in contributions or statistics) and
//!   they **cannot pass the project on** (refused when they try, and a hand-off file closed by an
//!   instructor is refused on receipt).
//! * **Confirming a key from afar.** An instructor (or another member) who compared a replaced
//!   key's fingerprint with the student in person signs a short confirmation with their own key;
//!   the student pastes it, Folio checks the signature against the confirmer's key *as the record
//!   gives it*, and records `member.key_confirmed` — the same confirmation as in person, carried as
//!   text because an instructor's copy never travels back.
//! * **A key break.** A student who lost their key and has no other student member and no
//!   instructor to confirm the new one continues under the new key: `member.key_break`, signed
//!   with the new key, recorded in the chain, and shown in the key history, every report, the
//!   overview and the replay — never hidden. Their later work counts under the member's name with
//!   the break named next to it.

use std::collections::HashMap;

use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::{
    kinds, ErrorCode, ErrorEnvelope, Id, KeyBreakView, KeyEvent, KeyEventKind, MemberKeyHistory, MemberRole,
    TimestampMs,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::group::{current_key, effective, group_events, key_message};
use crate::people::{chain_state, clean_name, fingerprint, signature_valid, NOTE_MAX};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// The owner adds an instructor with their key (host-only: a role change). Payload:
/// `{ person_id, display_name, public_key }`.
pub const ADD_INSTRUCTOR: &str = "member.add_instructor";
/// Continue a member under a new key with no one to confirm it (host-only: the host signs with
/// this computer's key). Payload: [`BreakPayload`].
pub const KEY_BREAK: &str = "member.key_break";
/// Record a confirmation of a replaced key signed by the confirmer's own key (window: the
/// signature is checked against the record). Payload: `{ code }`.
pub const CONFIRM_SIGNED: &str = "member.key_confirm_signed";

const BREAK_CONTEXT: &str = "folio.key-break/1";
const CONFIRM_CONTEXT: &str = "folio.key-confirm/1";
const CARD_PREFIX: &str = "folio-key/1";
const CODE_PREFIX: &str = "folio-confirm/1.";

/// Project migration: members may be instructors; key breaks are kept for good.
pub const ROLES_PROJECT_V1: Migration = Migration {
    version: 39,
    name: "instructors_and_key_breaks",
    sql: "
        ALTER TABLE members RENAME TO members_before_instructors;
        CREATE TABLE members (
            person_id    TEXT PRIMARY KEY,
            display_name TEXT NOT NULL,
            public_key   TEXT NOT NULL,
            role         TEXT NOT NULL CHECK (role IN ('owner', 'member', 'instructor')),
            joined_at    INTEGER NOT NULL
        );
        INSERT INTO members (person_id, display_name, public_key, role, joined_at)
            SELECT person_id, display_name, public_key, role, joined_at FROM members_before_instructors;
        DROP TABLE members_before_instructors;
        CREATE TRIGGER members_kept BEFORE DELETE ON members
            BEGIN SELECT RAISE(ABORT, 'members are kept'); END;
        CREATE TRIGGER members_key_fixed BEFORE UPDATE OF person_id, role ON members
            BEGIN SELECT RAISE(ABORT, 'a member''s key and role are fixed'); END;
        CREATE TRIGGER members_key_rotated BEFORE UPDATE OF public_key ON members
            WHEN NOT EXISTS (SELECT 1 FROM member_keys WHERE person_id = OLD.person_id
                             AND previous_key = OLD.public_key AND public_key = NEW.public_key)
            BEGIN SELECT RAISE(ABORT, 'a member''s key changes only with a signed key change'); END;
        CREATE TABLE key_breaks (
            id            TEXT PRIMARY KEY,
            person_id     TEXT NOT NULL,
            new_person_id TEXT NOT NULL UNIQUE,
            new_key       TEXT NOT NULL,
            reason        TEXT NOT NULL,
            at            INTEGER NOT NULL,
            events_before INTEGER NOT NULL,
            prev_hash     TEXT NOT NULL,
            signature     TEXT NOT NULL
        );
        CREATE TRIGGER key_breaks_fixed BEFORE UPDATE ON key_breaks
            BEGIN SELECT RAISE(ABORT, 'a key break is kept as recorded'); END;
        CREATE TRIGGER key_breaks_kept BEFORE DELETE ON key_breaks
            BEGIN SELECT RAISE(ABORT, 'a key break is kept as recorded'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [ADD_INSTRUCTOR, KEY_BREAK, CONFIRM_SIGNED] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let spec = |command_type, handler| CommandSpec {
        command_type,
        scope: Scope::Project,
        handler,
    };
    core.register(spec(ADD_INSTRUCTOR, add_instructor))
        .register(spec(KEY_BREAK, key_break))
        .register(spec(CONFIRM_SIGNED, confirm_signed));
}

fn read_err() -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read the members.", "people")
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn parts(items: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in items {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Roles

/// A member's role as the table gives it (`owner`, `member`, `instructor`).
pub fn role_of(conn: &Connection, person: &str) -> Option<String> {
    conn.query_row("SELECT role FROM members WHERE person_id = ?1", [person], |r| {
        r.get(0)
    })
    .optional()
    .ok()
    .flatten()
}

/// True when `person` is an instructor in this project (by the table and by the record: the
/// owner's `member.instructor_added`).
pub fn is_instructor(conn: &Connection, person: &str) -> bool {
    role_of(conn, person).as_deref() == Some("instructor")
}

/// Every instructor's person id.
pub fn instructors(conn: &Connection) -> Vec<String> {
    conn.prepare("SELECT person_id FROM members WHERE role = 'instructor'")
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default()
}

/// The role for a members row.
pub fn member_role(role: &str) -> MemberRole {
    match role {
        "owner" => MemberRole::Owner,
        "instructor" => MemberRole::Instructor,
        _ => MemberRole::Member,
    }
}

/// Why an instructor cannot pass the project on, in words.
pub fn instructor_pass_words(name: &str) -> String {
    format!(
        "{} is the group's instructor. An instructor reviews, comments and confirms keys, but does not pass the project on: the students hand it to each other. Nothing was passed on.",
        if name.is_empty() { "This person" } else { name }
    )
}

/// Refuse a received hand-off whose sender is an instructor in the file's record.
pub fn refuse_instructor_handoff(
    staged: &Connection,
    from_person: &str,
    from_name: &str,
) -> Result<(), String> {
    if is_instructor(staged, from_person) {
        return Err(format!(
            "This file was passed on by {}, the group's instructor. An instructor reviews the project but does not pass it on, so Folio does not continue from it. Ask a student in the group to pass it to you.",
            if from_name.is_empty() { "a person" } else { from_name }
        ));
    }
    Ok(())
}

/// A key card: what an instructor gives the owner so the owner can add them (`folio-key/1:` ‖
/// person id ‖ `:` ‖ public key ‖ `:` ‖ name).
pub fn key_card(person: &str, public_key: &str, name: &str) -> String {
    format!("{CARD_PREFIX}:{person}:{public_key}:{name}")
}

/// Read a key card: (person id, public key, name).
pub fn parse_key_card(card: &str) -> Option<(String, String, String)> {
    let mut it = card.trim().splitn(4, ':');
    if it.next()? != CARD_PREFIX {
        return None;
    }
    let person = it.next()?.to_string();
    let key = it.next()?.to_string();
    let name = clean_name(it.next().unwrap_or(""))?;
    person.parse::<Id<kinds::Person>>().ok()?;
    let bytes: [u8; 32] = hex::decode(&key).ok()?.try_into().ok()?;
    ed25519_dalek::VerifyingKey::from_bytes(&bytes).ok()?;
    Some((person, key, name))
}

fn add_instructor(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let me = ctx
        .actor()
        .person_id()
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::AuthDenied,
                "Only the project's owner adds an instructor.",
            )
        })?
        .to_string();
    let owner = crate::people::owner(ctx.tx())
        .map_err(|_| read_err())?
        .map(|o| o.to_string());
    if owner.as_deref() != Some(effective(ctx.tx(), &me).as_str()) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only the project's owner adds an instructor. Nothing was changed.",
        ));
    }
    let person = payload["person_id"]
        .as_str()
        .filter(|p| p.parse::<Id<kinds::Person>>().is_ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Paste the instructor's key card."))?
        .to_string();
    let key = payload["public_key"].as_str().unwrap_or("").to_string();
    let name = payload["display_name"]
        .as_str()
        .and_then(clean_name)
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "The instructor's name is missing."))?;
    if parse_key_card(&key_card(&person, &key, &name)).is_none() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That is not a valid key. Paste the key card from the instructor's Folio. Nothing was changed.",
        ));
    }
    let exists: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM members WHERE person_id = ?1 OR public_key = ?2)",
            params![person, key],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    if exists || person == me {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That person is already a member of this project. Nothing was changed.",
        ));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO members (person_id, display_name, public_key, role, joined_at) VALUES (?1, ?2, ?3, 'instructor', ?4)",
            params![person, name, key, now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not add the instructor."))?;
    ctx.emit(
        "member.instructor_added",
        Some(person.clone()),
        None,
        json!({
            "person_id": person, "display_name": name, "public_key": key,
            "fingerprint": fingerprint(&key), "role": "instructor", "by": me,
        }),
    );
    Ok(json!({ "person_id": person, "fingerprint": fingerprint(&key) }))
}

// ---------------------------------------------------------------------------------------------
// Key breaks

/// The bytes a key break is signed over (by the new key only).
#[allow(clippy::too_many_arguments)]
pub fn break_message(
    break_id: &str,
    person: &str,
    new_person: &str,
    new_key: &str,
    reason: &str,
    at: TimestampMs,
    prev_hash: &str,
    events_before: u64,
) -> Vec<u8> {
    parts(&[
        BREAK_CONTEXT,
        break_id,
        person,
        new_person,
        new_key,
        reason,
        &at.to_string(),
        prev_hash,
        &events_before.to_string(),
    ])
}

/// `member.key_break` payload. Signed with the new key (this computer's person's).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct BreakPayload {
    pub break_id: String,
    pub person_id: String,
    pub reason: String,
    pub at: TimestampMs,
    pub prev_hash: String,
    pub events_before: u64,
    pub signature: String,
}

/// Who could confirm `member`'s new key instead of a break: other student members still in the
/// project (not the claimant, not the member, not departed) and instructors. Names.
pub fn confirmers(conn: &Connection, member: &str, claimant: &str) -> (Vec<String>, Vec<String>) {
    let rows: Vec<(String, String, String)> = conn
        .prepare("SELECT person_id, display_name, role FROM members ORDER BY joined_at")
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect()
        })
        .unwrap_or_default();
    let cont = crate::group::continues(conn);
    let mut students = Vec::new();
    let mut teachers = Vec::new();
    for (p, n, role) in rows {
        if p == member || p == claimant || cont.get(&p).is_some_and(|m| m == member) {
            continue;
        }
        if crate::group::departure(conn, &effective(conn, &p)).is_some() {
            continue;
        }
        // Someone on a new computer whose own claim is unconfirmed confirms nobody.
        if crate::group::unconfirmed_claim(conn, &p).is_some() {
            continue;
        }
        let n = if n.is_empty() { "A member".to_string() } else { n };
        if role == "instructor" {
            teachers.push(n);
        } else {
            students.push(n);
        }
    }
    (students, teachers)
}

fn key_break(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: BreakPayload = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The key break was incomplete."))?;
    let me = ctx
        .actor()
        .person_id()
        .ok_or_else(|| ctx.error(ErrorCode::AuthDenied, "Only a member can do this."))?
        .to_string();
    let my_role = role_of(ctx.tx(), &me).ok_or_else(|| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "You are not yet a member of this project. Nothing was changed.",
        )
    })?;
    if my_role == "instructor" {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "An instructor confirms keys; they do not continue a student's work. Nothing was changed.",
        ));
    }
    if p.person_id == me {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Choose the member whose key was lost (not yourself on this computer).",
        ));
    }
    match role_of(ctx.tx(), &p.person_id).as_deref() {
        None => {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "That person is not a member of this project.",
            ))
        }
        Some("instructor") => {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "An instructor's work is not continued by a student. Nothing was changed.",
            ))
        }
        _ => {}
    }
    if let Some(words) = crate::group::departure_words(ctx.tx(), &p.person_id) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            &format!("{words} Nothing was changed."),
        ));
    }
    let taken: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM key_breaks WHERE new_person_id = ?1 OR new_person_id = ?2 OR person_id = ?2)
                 OR EXISTS (SELECT 1 FROM key_replacements WHERE (new_person_id = ?1 OR person_id = ?1) AND confirmed_by IS NOT NULL)
                 OR EXISTS (SELECT 1 FROM key_replacements WHERE person_id = ?2 AND confirmed_by IS NOT NULL)",
            params![me, p.person_id],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    if taken {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That member's key is already replaced or continued. Nothing was changed.",
        ));
    }
    let (students, teachers) = confirmers(ctx.tx(), &p.person_id, &me);
    if let Some(first) = students.first() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            &format!(
                "{first} can confirm your new key after comparing its fingerprint with you in person, so the record needs no break. Ask them. Nothing was changed."
            ),
        ));
    }
    if let Some(first) = teachers.first() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            &format!(
                "{first}, the instructor, can confirm your new key after comparing its fingerprint with you, so the record needs no break. Ask them for a confirmation. Nothing was changed."
            ),
        ));
    }
    let reason = p.reason.trim().to_string();
    if reason.is_empty() || reason.chars().count() > NOTE_MAX {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Say in a few words what happened to the old key (up to 2,000 characters). Nothing was changed.",
        ));
    }
    if p.break_id.is_empty() || p.break_id.len() > 80 {
        return Err(ctx.error(ErrorCode::ValidationPayload, "The key break was incomplete."));
    }
    let (n, head) = chain_state(ctx.tx()).map_err(|_| read_err())?;
    if n != p.events_before || head != p.prev_hash {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The record changed while this was being signed. Try again. Nothing was changed.",
        ));
    }
    let new_key = current_key(ctx.tx(), &me)
        .map_err(|e| ctx.error(ErrorCode::StorageCorrupt, &e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::ValidationPayload,
                "You are not yet a member of this project.",
            )
        })?;
    let message = break_message(
        &p.break_id,
        &p.person_id,
        &me,
        &new_key,
        &reason,
        p.at,
        &p.prev_hash,
        p.events_before,
    );
    if !signature_valid(&new_key, &message, &p.signature) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "The key break is not signed with your key. Nothing was changed.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO key_breaks (id, person_id, new_person_id, new_key, reason, at, events_before, prev_hash, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                p.break_id,
                p.person_id,
                me,
                new_key,
                reason,
                p.at,
                p.events_before as i64,
                p.prev_hash,
                p.signature
            ],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the key break."))?;
    let old_key: String = ctx
        .tx()
        .query_row(
            "SELECT public_key FROM members WHERE person_id = ?1",
            [&p.person_id],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    ctx.emit(
        "member.key_break",
        Some(p.break_id.clone()),
        None,
        json!({
            "break_id": p.break_id, "person_id": p.person_id, "new_person_id": me, "new_key": new_key,
            "old_fingerprint": fingerprint(&old_key), "new_fingerprint": fingerprint(&new_key),
            "reason": reason, "confirmed": false, "at": p.at, "prev_hash": p.prev_hash,
            "events_before": p.events_before, "signature": p.signature,
        }),
    );
    Ok(json!({ "break_id": p.break_id, "new_fingerprint": fingerprint(&new_key) }))
}

/// Every key break in the record, oldest first.
pub fn key_breaks(conn: &Connection) -> Vec<KeyBreakView> {
    if !table_exists(conn, "key_breaks") {
        return Vec::new();
    }
    type Row = (String, String, String, String, String, i64, i64);
    let rows: Vec<Row> = conn
        .prepare(
            "SELECT id, person_id, new_person_id, new_key, reason, at, events_before FROM key_breaks ORDER BY at, id",
        )
        .and_then(|mut st| {
            st.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })?
            .collect()
        })
        .unwrap_or_default();
    rows.into_iter()
        .filter_map(|(id, p, np, key, reason, at, before)| {
            let (name, old) = conn
                .query_row(
                    "SELECT display_name, public_key FROM members WHERE person_id = ?1",
                    [&p],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .ok()?;
            let name = if name.is_empty() { "A member".to_string() } else { name };
            let words = format!(
                "Key break: on {} {name} continued under a new key ({}) because the old key ({}) was lost, and no other member or instructor could confirm it. Reason given: “{reason}”. Work after this point is counted under {name}, but no one confirmed it is them.",
                crate::provreport::when(at),
                fingerprint(&key),
                fingerprint(&old),
            );
            Some(KeyBreakView {
                id,
                person_id: p.parse().ok()?,
                name,
                new_person_id: np.parse().ok()?,
                old_fingerprint: fingerprint(&old),
                new_fingerprint: fingerprint(&key),
                reason,
                at,
                events_before: before as u64,
                words,
            })
        })
        .collect()
}

/// People who continue a member after a key break: new person → member.
pub fn break_continues(conn: &Connection) -> HashMap<String, String> {
    key_breaks(conn)
        .into_iter()
        .map(|b| (b.new_person_id.to_string(), b.person_id.to_string()))
        .collect()
}

/// The break for a member, if any (for naming them in reports).
pub fn break_for(conn: &Connection, member: &str) -> Option<KeyBreakView> {
    key_breaks(conn)
        .into_iter()
        .find(|b| b.person_id.to_string() == member)
}

/// True when `person` holds a new key after a break (their claim is no longer "unconfirmed":
/// it is a recorded break).
pub fn has_break(conn: &Connection, person: &str) -> bool {
    table_exists(conn, "key_breaks")
        && conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM key_breaks WHERE new_person_id = ?1)",
                [person],
                |r| r.get(0),
            )
            .unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------
// Signed confirmations (carried as text)

/// The bytes a confirmation is signed over (by the confirmer's key).
#[allow(clippy::too_many_arguments)]
pub fn confirm_message(
    project: &str,
    replacement: &str,
    member: &str,
    new_person: &str,
    new_key: &str,
    confirmer: &str,
    at: TimestampMs,
) -> Vec<u8> {
    parts(&[
        CONFIRM_CONTEXT,
        project,
        replacement,
        member,
        new_person,
        new_key,
        confirmer,
        &at.to_string(),
    ])
}

/// What a confirmation code carries.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Confirmation {
    pub project_id: String,
    pub replacement_id: String,
    pub person_id: String,
    pub new_person_id: String,
    pub new_key: String,
    pub confirmed_by: String,
    pub at: TimestampMs,
    pub signature: String,
}

impl Confirmation {
    pub fn message(&self) -> Vec<u8> {
        confirm_message(
            &self.project_id,
            &self.replacement_id,
            &self.person_id,
            &self.new_person_id,
            &self.new_key,
            &self.confirmed_by,
            self.at,
        )
    }
    pub fn encode(&self) -> String {
        let json = serde_json::to_vec(self).unwrap_or_default();
        format!(
            "{CODE_PREFIX}{}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json)
        )
    }
    pub fn decode(code: &str) -> Option<Self> {
        let body: String = code.split_whitespace().collect();
        let b = body.strip_prefix(CODE_PREFIX)?;
        if b.len() > 8_000 {
            return None;
        }
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(b).ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

/// The replaced key a confirmation would be about: (member, new person, new key), unconfirmed.
pub fn open_replacement(conn: &Connection, replacement: &str) -> Option<(String, String, String)> {
    conn.query_row(
        "SELECT person_id, new_person_id, new_key FROM key_replacements WHERE id = ?1 AND confirmed_by IS NULL",
        [replacement],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )
    .optional()
    .ok()
    .flatten()
}

/// Why `confirmer` may not confirm this replacement (None: they may).
pub fn confirm_refusal(conn: &Connection, confirmer: &str, member: &str, new_person: &str) -> Option<String> {
    if role_of(conn, confirmer).is_none() {
        return Some("The person confirming is not a member or instructor of this project.".into());
    }
    if confirmer == new_person || effective(conn, confirmer) == member || confirmer == member {
        return Some(
            "Another member or the instructor confirms a replaced key, after comparing its fingerprint with the person in person."
                .into(),
        );
    }
    if crate::group::departure(conn, &effective(conn, confirmer)).is_some() {
        return Some("A member who left cannot confirm keys.".into());
    }
    None
}

fn confirm_signed(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let code = payload["code"].as_str().unwrap_or("");
    let c = Confirmation::decode(code).ok_or_else(|| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "That is not a key confirmation from Folio. Paste the whole text you were given. Nothing was changed.",
        )
    })?;
    let project = ctx
        .project_id()
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundProject, "No project is open."))?;
    if c.project_id != project.to_string() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That confirmation is for another project. Nothing was changed.",
        ));
    }
    let Some((member, new_person, new_key)) = open_replacement(ctx.tx(), &c.replacement_id) else {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That key replacement is not waiting for a confirmation in this project (it may be confirmed already). Nothing was changed.",
        ));
    };
    if member != c.person_id || new_person != c.new_person_id || new_key != c.new_key {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That confirmation is about a different key from the one recorded here. Compare the fingerprints again. Nothing was changed.",
        ));
    }
    if let Some(why) = confirm_refusal(ctx.tx(), &c.confirmed_by, &member, &new_person) {
        return Err(ctx.error(ErrorCode::AuthDenied, &format!("{why} Nothing was changed.")));
    }
    let key = current_key(ctx.tx(), &c.confirmed_by)
        .map_err(|e| ctx.error(ErrorCode::StorageCorrupt, &e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::ValidationPayload,
                "The person confirming has no key in this record.",
            )
        })?;
    if !signature_valid(&key, &c.message(), &c.signature) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "That confirmation is not signed with the key this project's record gives for the person confirming. Nothing was changed.",
        ));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE key_replacements SET confirmed_by = ?2, confirmed_at = ?3 WHERE id = ?1",
            params![c.replacement_id, c.confirmed_by, c.at.min(now)],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the confirmation."))?;
    ctx.emit(
        "member.key_confirmed",
        Some(c.replacement_id.clone()),
        None,
        json!({
            "replacement_id": c.replacement_id, "person_id": member, "new_person_id": new_person,
            "new_fingerprint": fingerprint(&new_key), "confirmed_by": c.confirmed_by, "compared": "in_person",
            "signed_by_confirmer": true, "confirmer_fingerprint": fingerprint(&key), "signed_at": c.at,
            "signature": c.signature,
        }),
    );
    Ok(json!({ "replacement_id": c.replacement_id, "confirmed": true }))
}

// ---------------------------------------------------------------------------------------------
// Key history

fn name(conn: &Connection, person: &str) -> String {
    conn.query_row(
        "SELECT display_name FROM members WHERE person_id = ?1",
        [person],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| "A member".into())
}

fn actor_name(conn: &Connection, actor: &str) -> String {
    match serde_json::from_str::<csm::Actor>(actor) {
        Ok(csm::Actor::User { person: Some(p) }) => name(conn, &p.to_string()),
        Ok(csm::Actor::User { person: None }) => "The project's owner".into(),
        _ => "Folio".into(),
    }
}

/// Every member's key history, read from the record (and the other copies' records it carries).
pub fn key_histories(conn: &Connection) -> Result<Vec<MemberKeyHistory>, String> {
    let evs = group_events(
        conn,
        &[
            "member.joined",
            "member.instructor_added",
            "member.key_rotated",
            "member.key_replaced",
            "member.key_confirmed",
            "member.key_break",
        ],
        None,
    )
    .map_err(|e| e.to_string())?;
    // A step carried in two records (a combination) is shown once.
    let mut seen = std::collections::HashSet::new();
    let evs: Vec<_> = evs
        .into_iter()
        .filter(|e| seen.insert((e.event_type.clone(), e.payload.to_string())))
        .collect();
    let rows: Vec<(String, String, String, String)> = conn
        .prepare(
            "SELECT person_id, display_name, public_key, role FROM members
             ORDER BY CASE role WHEN 'owner' THEN 0 WHEN 'member' THEN 1 ELSE 2 END, joined_at, person_id",
        )
        .and_then(|mut st| {
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect()
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (person, display, key, role) in rows {
        let verified = crate::group::key_history(conn, &person).is_ok();
        let s = |v: &Value, k: &str| v[k].as_str().unwrap_or("").to_string();
        let mut events = Vec::new();
        for e in &evs {
            let p = &e.payload;
            let about = s(p, "person_id") == person || s(p, "new_person_id") == person;
            if !about {
                continue;
            }
            let by = actor_name(conn, &e.actor);
            let step = match e.event_type.as_str() {
                "member.joined" if s(p, "person_id") == person => KeyEvent {
                    kind: KeyEventKind::Joined,
                    at: e.at,
                    fingerprint: fingerprint(&s(p, "public_key")),
                    previous_fingerprint: None,
                    signed_by: Vec::new(),
                    signature: "none".into(),
                    recorded_by: by,
                    confirmed_by: None,
                    confirmed_at: None,
                    note: String::new(),
                    id: None,
                },
                "member.instructor_added" if s(p, "person_id") == person => KeyEvent {
                    kind: KeyEventKind::InstructorAdded,
                    at: e.at,
                    fingerprint: fingerprint(&s(p, "public_key")),
                    previous_fingerprint: None,
                    signed_by: Vec::new(),
                    signature: "none".into(),
                    recorded_by: by,
                    confirmed_by: None,
                    confirmed_at: None,
                    note: String::new(),
                    id: None,
                },
                "member.key_rotated" if s(p, "person_id") == person => {
                    // Shown as signed only when it verifies (checked again here).
                    let msg = key_message(
                        &s(p, "change_id"),
                        &person,
                        &s(p, "previous_key"),
                        &s(p, "public_key"),
                        p["at"].as_i64().unwrap_or(0),
                        &s(p, "prev_hash"),
                        p["events_before"].as_u64().unwrap_or(u64::MAX),
                    );
                    let ok = signature_valid(&s(p, "previous_key"), &msg, &s(p, "old_signature"))
                        && signature_valid(&s(p, "public_key"), &msg, &s(p, "new_signature"));
                    KeyEvent {
                        kind: KeyEventKind::Rotated,
                        at: e.at,
                        fingerprint: fingerprint(&s(p, "public_key")),
                        previous_fingerprint: Some(fingerprint(&s(p, "previous_key"))),
                        signed_by: if ok {
                            vec![
                                fingerprint(&s(p, "previous_key")),
                                fingerprint(&s(p, "public_key")),
                            ]
                        } else {
                            Vec::new()
                        },
                        signature: if ok {
                            "old_and_new".into()
                        } else {
                            "invalid".into()
                        },
                        recorded_by: by,
                        confirmed_by: None,
                        confirmed_at: None,
                        note: String::new(),
                        id: Some(s(p, "change_id")),
                    }
                }
                "member.key_replaced" => {
                    let rid = s(p, "replacement_id");
                    let (cb, cat): (Option<String>, Option<i64>) = conn
                        .query_row(
                            "SELECT confirmed_by, confirmed_at FROM key_replacements WHERE id = ?1",
                            [&rid],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .unwrap_or((None, None));
                    KeyEvent {
                        kind: KeyEventKind::Replaced,
                        at: e.at,
                        fingerprint: s(p, "new_fingerprint"),
                        previous_fingerprint: Some(s(p, "old_fingerprint")),
                        signed_by: vec![s(p, "new_fingerprint")],
                        signature: "new_only".into(),
                        recorded_by: by,
                        confirmed_by: cb.map(|c| name(conn, &c)),
                        confirmed_at: cat,
                        note: String::new(),
                        id: Some(rid),
                    }
                }
                "member.key_confirmed" => {
                    let signed = p["signed_by_confirmer"].as_bool().unwrap_or(false);
                    KeyEvent {
                        kind: KeyEventKind::Confirmed,
                        at: e.at,
                        fingerprint: s(p, "new_fingerprint"),
                        previous_fingerprint: None,
                        signed_by: if signed {
                            vec![s(p, "confirmer_fingerprint")]
                        } else {
                            Vec::new()
                        },
                        signature: if signed { "confirmer".into() } else { "none".into() },
                        recorded_by: by,
                        confirmed_by: Some(name(conn, &s(p, "confirmed_by"))),
                        confirmed_at: Some(e.at),
                        note: String::new(),
                        id: Some(s(p, "replacement_id")),
                    }
                }
                "member.key_break" => KeyEvent {
                    kind: KeyEventKind::Break,
                    at: e.at,
                    fingerprint: s(p, "new_fingerprint"),
                    previous_fingerprint: Some(s(p, "old_fingerprint")),
                    signed_by: vec![s(p, "new_fingerprint")],
                    signature: "new_only".into(),
                    recorded_by: by,
                    confirmed_by: None,
                    confirmed_at: None,
                    note: s(p, "reason"),
                    id: Some(s(p, "break_id")),
                },
                _ => continue,
            };
            events.push(step);
        }
        out.push(MemberKeyHistory {
            person_id: person
                .parse()
                .map_err(|_| "A member's id in the record is not valid.".to_string())?,
            name: if display.is_empty() {
                "Unnamed member".into()
            } else {
                display
            },
            role: member_role(&role),
            current_fingerprint: fingerprint(&key),
            events,
            verified,
        });
    }
    Ok(out)
}

/// A new id for a key break.
pub fn new_break_id() -> String {
    Id::<kinds::KeyChange>::new().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn key_cards_round_trip_and_reject_junk() {
        let k = SigningKey::from_bytes(&[3u8; 32]);
        let public = hex::encode(k.verifying_key().to_bytes());
        let person = Id::<kinds::Person>::new().to_string();
        let card = key_card(&person, &public, "Dr. Rosa: Reyes");
        assert_eq!(
            parse_key_card(&card),
            Some((person.clone(), public.clone(), "Dr. Rosa: Reyes".into()))
        );
        assert!(parse_key_card("folio-key/1:psn_x:abcd:Name").is_none());
        assert!(parse_key_card(&card.replace("folio-key/1", "folio-key/2")).is_none());
        assert!(parse_key_card(&format!("folio-key/1:{person}:{public}:")).is_none());
    }

    #[test]
    fn confirmation_codes_round_trip_and_only_verify_with_the_confirmers_key() {
        let k = SigningKey::from_bytes(&[5u8; 32]);
        let public = hex::encode(k.verifying_key().to_bytes());
        let mut c = Confirmation {
            project_id: "prj_a".into(),
            replacement_id: "kch_b".into(),
            person_id: "psn_c".into(),
            new_person_id: "psn_d".into(),
            new_key: "ee".into(),
            confirmed_by: "psn_e".into(),
            at: 9,
            signature: String::new(),
        };
        c.signature = hex::encode(k.sign(&c.message()).to_bytes());
        let code = c.encode();
        assert!(code.starts_with("folio-confirm/1."));
        let back = Confirmation::decode(&format!("  {code}\n")).expect("decode");
        assert_eq!(back, c);
        assert!(signature_valid(&public, &back.message(), &back.signature));
        let mut changed = back.clone();
        changed.new_key = "ff".into();
        assert!(!signature_valid(&public, &changed.message(), &changed.signature));
        assert!(Confirmation::decode("folio-confirm/1.@@@").is_none());
    }

    #[test]
    fn break_messages_cover_the_reason() {
        let a = break_message("kch_1", "psn_a", "psn_b", "k", "laptop stolen", 1, "h", 2);
        let b = break_message("kch_1", "psn_a", "psn_b", "k", "laptop lost", 1, "h", 2);
        assert_ne!(a, b);
    }
}

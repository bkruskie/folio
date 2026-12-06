//! `people`: the local person, project members, hand-offs between group members and
//! contributions per person, all read from or written to the record (ADR-0059).
//!
//! * **The local person.** One per Folio install, made on first use: an id, a display name the
//!   student gives, and an Ed25519 key pair generated on this computer. The secret key stays in
//!   the app database and never enters a command payload, an event, a package or a log line.
//! * **Members.** A project's record says who its members are (`member.joined`, with the public
//!   key). The first member to join is the owner: events recorded before people were recorded
//!   (older single-person projects) are theirs.
//! * **Hand-offs.** `handoff.passed` is an event in the project's hash chain whose payload carries
//!   an Ed25519 signature, by the sender, over the project, the hand-off and the hash of the chain
//!   just before it — so it vouches for the whole record up to that point. The receiver checks the
//!   signature with the key the record gives for the sender (and the key their own computer saw
//!   before, if any), that nothing follows the hand-off, and that the record continues their own
//!   last copy event for event. Two copies changed after they parted are refused (merging comes
//!   later); the receiver may open the package as a separate copy instead.
//! * **Contributions** are counted from the audit record: each event's actor names its person
//!   (an assistant event belongs to the person who started that session; Folio's own runs made at
//!   a person's request carry `requested_by`). Counts of recorded events — never percentages,
//!   never a judgement of who wrote what.

use std::collections::{BTreeMap, HashMap};

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use csm::{
    kinds, Actor, AreaCount, Continuity, ContributionArea, Contributor, DepartureView, ErrorCode,
    ErrorEnvelope, HandoffInspection, HandoffReceipt, HandoffView, Id, LocalPerson, MemberRole, MemberView,
    PassageChange, PassageStep, PersonContribution, Revision, TimestampMs,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Make this computer's person if there is none (Folio, at start-up). Payload: `{}`.
pub const ENSURE: &str = "person.ensure";
/// Change the display name. Payload: `RenamePerson`.
pub const RENAME: &str = "person.rename";
/// Record this computer's person as a member of the open project (host-only: the host fills in
/// the name and key from the app database). Payload: `{ display_name, public_key }`.
pub const JOIN: &str = "member.join";
/// Record a signed hand-off (host-only: the host signs). Payload: see [`PassPayload`].
pub const PASS: &str = "handoff.pass";
/// Record that this computer's person continued from a hand-off (host-only). Payload:
/// `{ handoff_id, first_contact }`.
pub const RECEIVE: &str = "handoff.receive";

/// Longest display name and hand-off note kept.
pub const NAME_MAX: usize = 60;
pub const NOTE_MAX: usize = 2_000;
/// What the signature is over, so a signature for anything else never verifies as a hand-off.
const SIGNED_CONTEXT: &str = "folio.handoff/1";

/// App-database migration: this computer's person, keys seen from others, and where each project
/// stood when this computer last passed it on or received it.
pub const PEOPLE_APP_V1: Migration = Migration {
    version: 13,
    name: "people",
    sql: "
        CREATE TABLE local_person (
            id           TEXT PRIMARY KEY,
            one          INTEGER NOT NULL UNIQUE DEFAULT 1 CHECK (one = 1),
            display_name TEXT NOT NULL,
            public_key   TEXT NOT NULL,
            secret_key   TEXT NOT NULL,
            created_at   INTEGER NOT NULL,
            revision     INTEGER NOT NULL CHECK (revision > 0)
        );
        CREATE TABLE known_people (
            person_id     TEXT PRIMARY KEY,
            public_key    TEXT NOT NULL,
            display_name  TEXT NOT NULL,
            first_seen_at INTEGER NOT NULL
        );
        CREATE TRIGGER known_people_key_fixed BEFORE UPDATE OF public_key ON known_people
            BEGIN SELECT RAISE(ABORT, 'a person''s key is fixed'); END;
        CREATE TABLE holdings (
            project_id TEXT PRIMARY KEY,
            state      TEXT NOT NULL CHECK (state IN ('holding', 'passed')),
            events     INTEGER NOT NULL,
            head       TEXT NOT NULL,
            other_name TEXT NOT NULL,
            at         INTEGER NOT NULL
        );
    ",
};

/// Project-database migration: members and hand-offs (both kept for good).
pub const PEOPLE_PROJECT_V1: Migration = Migration {
    version: 32,
    name: "members_and_handoffs",
    sql: "
        CREATE TABLE members (
            person_id    TEXT PRIMARY KEY,
            display_name TEXT NOT NULL,
            public_key   TEXT NOT NULL,
            role         TEXT NOT NULL CHECK (role IN ('owner', 'member')),
            joined_at    INTEGER NOT NULL
        );
        CREATE TRIGGER members_kept BEFORE DELETE ON members
            BEGIN SELECT RAISE(ABORT, 'members are kept'); END;
        CREATE TRIGGER members_key_fixed BEFORE UPDATE OF person_id, public_key, role ON members
            BEGIN SELECT RAISE(ABORT, 'a member''s key and role are fixed'); END;
        CREATE TABLE handoffs (
            id            TEXT PRIMARY KEY,
            from_person   TEXT NOT NULL,
            to_person     TEXT,
            to_name       TEXT NOT NULL,
            note          TEXT NOT NULL,
            at            INTEGER NOT NULL,
            prev_hash     TEXT NOT NULL,
            events_before INTEGER NOT NULL,
            signature     TEXT NOT NULL
        );
        CREATE TRIGGER handoffs_no_update BEFORE UPDATE ON handoffs
            BEGIN SELECT RAISE(ABORT, 'hand-offs are kept as recorded'); END;
        CREATE TRIGGER handoffs_no_delete BEFORE DELETE ON handoffs
            BEGIN SELECT RAISE(ABORT, 'hand-offs are kept as recorded'); END;
        CREATE TABLE handoff_receipts (
            handoff_id TEXT NOT NULL,
            person_id  TEXT NOT NULL,
            at         INTEGER NOT NULL,
            PRIMARY KEY (handoff_id, person_id)
        );
        CREATE TRIGGER handoff_receipts_no_update BEFORE UPDATE ON handoff_receipts
            BEGIN SELECT RAISE(ABORT, 'receipts are kept as recorded'); END;
        CREATE TRIGGER handoff_receipts_no_delete BEFORE DELETE ON handoff_receipts
            BEGIN SELECT RAISE(ABORT, 'receipts are kept as recorded'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(ENSURE, &[ActorClass::System]);
    for c in [RENAME, JOIN, PASS, RECEIVE] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let spec = |command_type, scope, handler| CommandSpec {
        command_type,
        scope,
        handler,
    };
    core.register(spec(ENSURE, Scope::App, ensure))
        .register(spec(RENAME, Scope::App, rename))
        .register(spec(JOIN, Scope::Project, join))
        .register(spec(PASS, Scope::Project, pass))
        .register(spec(RECEIVE, Scope::Project, receive));
}

// ---------------------------------------------------------------------------------------------
// Keys

/// A short form of a public key to compare aloud: the first 8 bytes of its SHA-256, in four groups.
pub fn fingerprint(public_key_hex: &str) -> String {
    let bytes = hex::decode(public_key_hex).unwrap_or_default();
    let d = Sha256::digest(&bytes);
    let h = hex::encode(&d[..8]);
    format!("{}-{}-{}-{}", &h[0..4], &h[4..8], &h[8..12], &h[12..16])
}

fn verifying_key(public_key_hex: &str) -> Option<VerifyingKey> {
    let b: [u8; 32] = hex::decode(public_key_hex).ok()?.try_into().ok()?;
    VerifyingKey::from_bytes(&b).ok()
}

/// The bytes a hand-off signature is over: every field length-prefixed, so no two different
/// hand-offs give the same bytes.
#[allow(clippy::too_many_arguments)]
pub fn handoff_message(
    project_id: &str,
    handoff_id: &str,
    from_person: &str,
    to_person: Option<&str>,
    to_name: &str,
    note: &str,
    at: TimestampMs,
    prev_hash: &str,
    events_before: u64,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut part = |s: &str| {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    };
    part(SIGNED_CONTEXT);
    part(project_id);
    part(handoff_id);
    part(from_person);
    part(to_person.unwrap_or("\u{0}none"));
    part(to_name);
    part(note);
    part(&at.to_string());
    part(prev_hash);
    part(&events_before.to_string());
    out
}

/// Check a hand-off signature (hex) over `message` with a public key (hex).
pub fn signature_valid(public_key_hex: &str, message: &[u8], signature_hex: &str) -> bool {
    let Some(key) = verifying_key(public_key_hex) else {
        return false;
    };
    let Some(sig) = hex::decode(signature_hex)
        .ok()
        .and_then(|b| <[u8; 64]>::try_from(b).ok())
    else {
        return false;
    };
    key.verify_strict(message, &Signature::from_bytes(&sig)).is_ok()
        && key.verify(message, &Signature::from_bytes(&sig)).is_ok()
}

/// Sign `message` with this computer's secret key (trusted host code only).
pub fn sign(app: &Connection, message: &[u8]) -> Result<String, ErrorEnvelope> {
    let secret: Zeroizing<String> = Zeroizing::new(
        app.query_row("SELECT secret_key FROM local_person", [], |r| r.get(0))
            .optional()
            .map_err(|_| read_err())?
            .ok_or_else(no_person)?,
    );
    let bytes = Zeroizing::new(hex::decode(secret.as_str()).map_err(|_| broken_key())?);
    let seed: Zeroizing<[u8; 32]> = Zeroizing::new(bytes.as_slice().try_into().map_err(|_| broken_key())?);
    let key = SigningKey::from_bytes(&seed);
    Ok(hex::encode(key.sign(message).to_bytes()))
}

fn broken_key() -> ErrorEnvelope {
    ErrorEnvelope::new(
        ErrorCode::StorageCorrupt,
        "This computer's signing key could not be read. Nothing was signed.",
        "people",
    )
}
fn no_person() -> ErrorEnvelope {
    ErrorEnvelope::new(
        ErrorCode::NotFoundRecord,
        "This computer has no person yet. Restart Folio.",
        "people",
    )
}
fn read_err() -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::StorageIo, "Could not read the members.", "people")
}

// ---------------------------------------------------------------------------------------------
// The local person (app database)

pub fn local_person(app: &Connection) -> Result<Option<LocalPerson>, ErrorEnvelope> {
    app.query_row(
        "SELECT id, display_name, public_key, created_at, revision FROM local_person",
        [],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        },
    )
    .optional()
    .map_err(|_| read_err())?
    .map(|(id, name, key, at, rev)| {
        Ok(LocalPerson {
            id: id.parse().map_err(|_| broken_key())?,
            display_name: name,
            fingerprint: fingerprint(&key),
            public_key: key,
            created_at: at,
            revision: Revision(rev as u64),
        })
    })
    .transpose()
}

fn ensure(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    if let Some(p) = local_person(ctx.tx())? {
        return to_value(&p);
    }
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| {
        ctx.error(
            ErrorCode::InternalInvariant,
            "No secure random numbers are available to make a key.",
        )
    })?;
    let key = SigningKey::from_bytes(&seed);
    let public = hex::encode(key.verifying_key().to_bytes());
    let secret = Zeroizing::new(hex::encode(seed.as_ref()));
    let id: Id<kinds::Person> = Id::new();
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO local_person (id, display_name, public_key, secret_key, created_at, revision)
             VALUES (?1, '', ?2, ?3, ?4, 1)",
            params![id.to_string(), public, secret.as_str(), now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save this computer's person."))?;
    // The public key only; the secret never leaves the table above.
    ctx.emit(
        "person.created",
        Some(id.to_string()),
        Some(Revision(1)),
        json!({ "person_id": id, "public_key": public, "fingerprint": fingerprint(&public) }),
    );
    let p = local_person(ctx.tx())?.ok_or_else(no_person)?;
    to_value(&p)
}

fn to_value<T: serde::Serialize>(v: &T) -> Result<Value, ErrorEnvelope> {
    serde_json::to_value(v).map_err(|_| ErrorEnvelope::new(ErrorCode::InternalInvariant, "encode", "people"))
}

/// A display name: trimmed, no control characters, 1–60 characters.
pub fn clean_name(s: &str) -> Option<String> {
    let t: String = s
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    (!t.is_empty() && t.chars().count() <= NAME_MAX).then_some(t)
}

fn rename(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: csm::RenamePerson = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "Write your name."))?;
    let name = clean_name(&p.display_name).ok_or_else(|| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Write your name (1 to 60 characters). Nothing was changed.",
        )
    })?;
    let me = local_person(ctx.tx())?.ok_or_else(no_person)?;
    if ctx.actor().person_id() != Some(me.id) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only this computer's person can change their name.",
        ));
    }
    if let Some(t) = ctx.target() {
        if t.expected_revision.is_some_and(|r| r != me.revision) {
            return Err(ctx.error(
                ErrorCode::ConflictStaleRevision,
                "Your name was changed elsewhere. Look again. Nothing was changed.",
            ));
        }
    }
    let rev = me.revision.0 + 1;
    ctx.tx()
        .execute(
            "UPDATE local_person SET display_name = ?1, revision = ?2",
            params![name, rev as i64],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save your name."))?;
    ctx.emit(
        "person.renamed",
        Some(me.id.to_string()),
        Some(Revision(rev)),
        json!({ "person_id": me.id, "display_name": name }),
    );
    let p = local_person(ctx.tx())?.ok_or_else(no_person)?;
    to_value(&p)
}

/// The key this computer saw before for `person`, if any.
pub fn known_key(app: &Connection, person: &str) -> Result<Option<String>, ErrorEnvelope> {
    app.query_row(
        "SELECT public_key FROM known_people WHERE person_id = ?1",
        [person],
        |r| r.get(0),
    )
    .optional()
    .map_err(|_| read_err())
}

/// Remember the keys of a project's members (trust on first use). A different key for a person
/// already known is refused by the caller before this runs; the table refuses it too.
pub fn remember_members(app: &Connection, members: &[MemberView]) -> Result<(), ErrorEnvelope> {
    for m in members {
        // A new key the record reaches by signed changes from the one known here (checked when
        // the file was inspected, ADR-0060).
        if let Some(old) = known_key(app, &m.person_id.to_string())? {
            if old != m.public_key {
                crate::group::remember_key_change(app, &m.person_id.to_string(), &old, &m.public_key)?;
            }
        }
        app.execute(
            "INSERT INTO known_people (person_id, public_key, display_name, first_seen_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (person_id) DO UPDATE SET display_name = excluded.display_name",
            params![
                m.person_id.to_string(),
                m.public_key,
                m.display_name,
                csm::now_ms()
            ],
        )
        .map_err(|_| {
            ErrorEnvelope::new(
                ErrorCode::StorageIo,
                "Could not remember the members' keys.",
                "people",
            )
        })?;
    }
    Ok(())
}

/// Where a project stood on this computer when it was last passed on or received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holding {
    /// `holding` (this computer works in it) or `passed` (passed on; this copy is read-only).
    pub state: String,
    pub events: u64,
    pub head: String,
    /// Who it was passed to or received from.
    pub other_name: String,
    pub at: TimestampMs,
}

pub fn holding(app: &Connection, project: Id<kinds::Project>) -> Result<Option<Holding>, ErrorEnvelope> {
    app.query_row(
        "SELECT state, events, head, other_name, at FROM holdings WHERE project_id = ?1",
        [project.to_string()],
        |r| {
            Ok(Holding {
                state: r.get(0)?,
                events: r.get::<_, i64>(1)? as u64,
                head: r.get(2)?,
                other_name: r.get(3)?,
                at: r.get(4)?,
            })
        },
    )
    .optional()
    .map_err(|_| read_err())
}

pub fn set_holding(
    app: &Connection,
    project: Id<kinds::Project>,
    state: &str,
    events: u64,
    head: &str,
    other: &str,
) -> Result<(), ErrorEnvelope> {
    app.execute(
        "INSERT INTO holdings (project_id, state, events, head, other_name, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (project_id) DO UPDATE SET state = excluded.state, events = excluded.events,
             head = excluded.head, other_name = excluded.other_name, at = excluded.at",
        params![project.to_string(), state, events as i64, head, other, csm::now_ms()],
    )
    .map_err(|_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not record the hand-off here.", "people"))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The record's chain

/// (events, head hash) of a project's record.
pub fn chain_state(conn: &Connection) -> rusqlite::Result<(u64, String)> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))?;
    let head: Option<String> = conn
        .query_row("SELECT hash FROM audit ORDER BY seq DESC LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?;
    Ok((
        n as u64,
        head.unwrap_or_else(|| crate::audit::GENESIS.to_string()),
    ))
}

/// The hash of the `n`th event (1-based); the genesis hash for 0.
pub fn hash_at(conn: &Connection, n: u64) -> rusqlite::Result<Option<String>> {
    if n == 0 {
        return Ok(Some(crate::audit::GENESIS.to_string()));
    }
    conn.query_row(
        "SELECT hash FROM audit ORDER BY seq LIMIT 1 OFFSET ?1",
        [(n - 1) as i64],
        |r| r.get(0),
    )
    .optional()
}

// ---------------------------------------------------------------------------------------------
// Members (project database)

fn member_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<(String, String, String, String, i64)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

/// The project's members, owner first, then by when they joined.
pub fn members(conn: &Connection, me: Option<Id<kinds::Person>>) -> Result<Vec<MemberView>, ErrorEnvelope> {
    let mut st = conn
        .prepare(
            "SELECT person_id, display_name, public_key, role, joined_at FROM members
             ORDER BY CASE role WHEN 'owner' THEN 0 WHEN 'member' THEN 1 ELSE 2 END, joined_at, person_id",
        )
        .map_err(|_| read_err())?;
    let rows: Vec<_> = st
        .query_map([], member_row)
        .map_err(|_| read_err())?
        .collect::<Result<_, _>>()
        .map_err(|_| read_err())?;
    let all = handoffs(conn)?;
    let changes = crate::group::key_changes(conn, None);
    rows.into_iter()
        .map(|(id, name, key, role, at)| {
            let person_id: Id<kinds::Person> = id.parse().map_err(|_| read_err())?;
            let key_changes = changes
                .iter()
                .filter(|k| k.person_id == person_id || k.new_person_id == Some(person_id))
                .cloned()
                .collect();
            let departed = crate::group::departure(conn, &id).map(|(how, at, by, note)| DepartureView {
                how,
                at,
                by_name: member_name(conn, &by)
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "A member".into()),
                note,
            });
            let last_handoff = all
                .iter()
                .rev()
                .find(|h| h.from_person == person_id || h.received.iter().any(|r| r.person_id == person_id))
                .cloned();
            Ok(MemberView {
                person_id,
                display_name: name,
                fingerprint: fingerprint(&key),
                public_key: key,
                role: crate::roles::member_role(&role),
                joined_at: at,
                is_you: me == Some(person_id),
                last_handoff,
                key_changes,
                departed,
            })
        })
        .collect()
}

fn member_name(conn: &Connection, person: &str) -> Option<String> {
    conn.query_row(
        "SELECT display_name FROM members WHERE person_id = ?1",
        [person],
        |r| r.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// A member's public key as the **record** gives it (the `member.joined` event, which is in the
/// hash chain), not the table (which an outside tool could change without breaking the chain).
///
/// After a key change (ADR-0060) this is the newest key, reached through changes each signed by
/// the key before it; a change that does not verify gives no key (the record was altered).
pub fn member_key_in_record(conn: &Connection, person: &str) -> rusqlite::Result<Option<String>> {
    Ok(crate::group::current_key(conn, person).ok().flatten())
}

fn join(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let person = ctx.actor().person_id().ok_or_else(|| {
        ctx.error(
            ErrorCode::AuthDenied,
            "Only a person on this computer can join a project.",
        )
    })?;
    let key = payload["public_key"]
        .as_str()
        .filter(|k| verifying_key(k).is_some())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "A member needs a valid key."))?
        .to_string();
    let name = payload["display_name"]
        .as_str()
        .and_then(clean_name)
        .unwrap_or_default();
    let existing: Option<(String, String)> = ctx
        .tx()
        .query_row(
            "SELECT display_name, public_key FROM members WHERE person_id = ?1",
            [person.to_string()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(|_| read_err())?;
    if let Some((old_name, old_key)) = existing {
        if old_key != key {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "This person is a member with a different key. Nothing was changed.",
            ));
        }
        if old_name != name && !name.is_empty() {
            ctx.tx()
                .execute(
                    "UPDATE members SET display_name = ?1 WHERE person_id = ?2",
                    params![name, person.to_string()],
                )
                .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save the name."))?;
            ctx.emit(
                "member.renamed",
                Some(person.to_string()),
                None,
                json!({ "person_id": person, "display_name": name, "previous_name": old_name }),
            );
        }
        return Ok(json!({ "joined": false, "person_id": person }));
    }
    let any: i64 = ctx
        .tx()
        .query_row("SELECT COUNT(*) FROM members", [], |r| r.get(0))
        .map_err(|_| read_err())?;
    let role = if any == 0 { "owner" } else { "member" };
    let (events_before, _) = chain_state(ctx.tx()).map_err(|_| read_err())?;
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO members (person_id, display_name, public_key, role, joined_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![person.to_string(), name, key, role, now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not add the member."))?;
    ctx.emit(
        "member.joined",
        Some(person.to_string()),
        None,
        json!({
            "person_id": person, "display_name": name, "public_key": key,
            "fingerprint": fingerprint(&key), "role": role,
            // For the owner: the events recorded before people were recorded are theirs.
            "events_before": events_before,
        }),
    );
    Ok(json!({ "joined": true, "person_id": person, "role": role }))
}

// ---------------------------------------------------------------------------------------------
// Hand-offs

/// `handoff.pass` payload: everything signed, and the signature. The host fills it in.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PassPayload {
    pub handoff_id: Id<kinds::Handoff>,
    pub to_person: Option<Id<kinds::Person>>,
    pub to_name: String,
    pub note: String,
    pub at: TimestampMs,
    pub prev_hash: String,
    pub events_before: u64,
    pub signature: String,
}

fn pass(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: PassPayload = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The hand-off was incomplete."))?;
    let project = ctx
        .project_id()
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundProject, "No project is open."))?;
    let from = ctx
        .actor()
        .person_id()
        .ok_or_else(|| ctx.error(ErrorCode::AuthDenied, "Only a member can pass the project on."))?;
    let key = member_key_in_record(ctx.tx(), &from.to_string())
        .map_err(|_| read_err())?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::ValidationPayload,
                "You are not yet a member of this project. Nothing was passed on.",
            )
        })?;
    if let Some(words) =
        crate::group::departure_words(ctx.tx(), &crate::group::effective(ctx.tx(), &from.to_string()))
    {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            &format!("{words} A member who left cannot pass the project on. Nothing was passed on."),
        ));
    }
    if crate::roles::is_instructor(ctx.tx(), &from.to_string()) {
        let name = member_name(ctx.tx(), &from.to_string()).unwrap_or_default();
        return Err(ctx.error(ErrorCode::AuthDenied, &crate::roles::instructor_pass_words(&name)));
    }
    if p.note.chars().count() > NOTE_MAX {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Keep the note under 2,000 characters.",
        ));
    }
    if p.to_name.chars().count() > NAME_MAX {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That name is too long."));
    }
    if let Some(to) = p.to_person {
        if to == from || member_name(ctx.tx(), &to.to_string()).is_none() {
            return Err(ctx.error(
                ErrorCode::ValidationPayload,
                "Pass it to another member of the project, or write the name of someone new.",
            ));
        }
    }
    let (events, head) = chain_state(ctx.tx()).map_err(|_| read_err())?;
    if events != p.events_before || head != p.prev_hash {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The record changed while the hand-off was being signed. Try again. Nothing was passed on.",
        ));
    }
    let message = handoff_message(
        &project.to_string(),
        &p.handoff_id.to_string(),
        &from.to_string(),
        p.to_person.map(|t| t.to_string()).as_deref(),
        &p.to_name,
        &p.note,
        p.at,
        &p.prev_hash,
        p.events_before,
    );
    if !signature_valid(&key, &message, &p.signature) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "The hand-off's signature does not match your key. Nothing was passed on.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO handoffs (id, from_person, to_person, to_name, note, at, prev_hash, events_before, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                p.handoff_id.to_string(),
                from.to_string(),
                p.to_person.map(|t| t.to_string()),
                p.to_name,
                p.note,
                p.at,
                p.prev_hash,
                p.events_before as i64,
                p.signature
            ],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the hand-off."))?;
    ctx.emit(
        "handoff.passed",
        Some(p.handoff_id.to_string()),
        None,
        json!({
            "handoff_id": p.handoff_id, "from_person": from, "to_person": p.to_person,
            "to_name": p.to_name, "note": p.note, "at": p.at, "prev_hash": p.prev_hash,
            "events_before": p.events_before, "signature": p.signature,
            "key_fingerprint": fingerprint(&key),
        }),
    );
    Ok(json!({ "handoff_id": p.handoff_id }))
}

fn receive(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let person = ctx
        .actor()
        .person_id()
        .ok_or_else(|| ctx.error(ErrorCode::AuthDenied, "Only a member can receive the project."))?;
    let id = payload["handoff_id"]
        .as_str()
        .and_then(|s| s.parse::<Id<kinds::Handoff>>().ok())
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Which hand-off?"))?;
    let from: String = ctx
        .tx()
        .query_row(
            "SELECT from_person FROM handoffs WHERE id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| read_err())?
        .ok_or_else(|| ctx.error(ErrorCode::NotFoundRecord, "That hand-off is not in this project."))?;
    if member_name(ctx.tx(), &person.to_string()).is_none() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Join the project before receiving it.",
        ));
    }
    let (events, _) = chain_state(ctx.tx()).map_err(|_| read_err())?;
    let now = csm::now_ms();
    let added = ctx
        .tx()
        .execute(
            "INSERT OR IGNORE INTO handoff_receipts (handoff_id, person_id, at) VALUES (?1, ?2, ?3)",
            params![id.to_string(), person.to_string(), now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the receipt."))?;
    if added == 1 {
        ctx.emit(
            "handoff.received",
            Some(id.to_string()),
            None,
            json!({
                "handoff_id": id, "from_person": from, "person_id": person,
                "first_contact": payload["first_contact"].as_bool().unwrap_or(false),
                "signature_verified": true, "events_at_receipt": events,
            }),
        );
    }
    Ok(json!({ "handoff_id": id, "received": added == 1 }))
}

/// Every hand-off in the project, oldest first, with receipts.
pub fn handoffs(conn: &Connection) -> Result<Vec<HandoffView>, ErrorEnvelope> {
    let mut st = conn
        .prepare(
            "SELECT h.id, h.from_person, COALESCE(m.display_name, ''), h.to_person, h.to_name, h.note, h.at, h.events_before
             FROM handoffs h LEFT JOIN members m ON m.person_id = h.from_person ORDER BY h.events_before, h.at",
        )
        .map_err(|_| read_err())?;
    type Row = (String, String, String, Option<String>, String, String, i64, i64);
    let rows: Vec<Row> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
            ))
        })
        .map_err(|_| read_err())?
        .collect::<Result<_, _>>()
        .map_err(|_| read_err())?;
    let mut rs = conn
        .prepare(
            "SELECT r.handoff_id, r.person_id, COALESCE(m.display_name, ''), r.at FROM handoff_receipts r
             LEFT JOIN members m ON m.person_id = r.person_id ORDER BY r.at",
        )
        .map_err(|_| read_err())?;
    let receipts: Vec<(String, String, String, i64)> = rs
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .map_err(|_| read_err())?
        .collect::<Result<_, _>>()
        .map_err(|_| read_err())?;
    rows.into_iter()
        .map(|(id, from, from_name, to, to_name, note, at, before)| {
            Ok(HandoffView {
                received: receipts
                    .iter()
                    .filter(|r| r.0 == id)
                    .filter_map(|r| {
                        Some(HandoffReceipt {
                            person_id: r.1.parse().ok()?,
                            name: r.2.clone(),
                            at: r.3,
                        })
                    })
                    .collect(),
                id: id.parse().map_err(|_| read_err())?,
                from_person: from.parse().map_err(|_| read_err())?,
                from_name,
                to_person: to.and_then(|t| t.parse().ok()),
                to_name,
                note,
                at,
                events_before: before as u64,
            })
        })
        .collect()
}

/// The hand-off a package ends with, checked against the record: it is the last event, its
/// place in the chain is the one it signs, and its signature verifies with the sender's key as
/// the record gives it. Returns the hand-off and the sender's key (hex).
pub fn closing_handoff(conn: &Connection, project_id: &str) -> Result<(HandoffView, String), String> {
    let not_handoff = || {
        "This file is not a hand-off from a group member (it does not end with a signed hand-off). Open it with “Open a .folio file” instead. Nothing was changed.".to_string()
    };
    let (events, _) = chain_state(conn).map_err(|e| e.to_string())?;
    let last: Option<(i64, String, String, String, String)> = conn
        .query_row(
            "SELECT seq, event_type, payload, prev_hash, actor FROM audit ORDER BY seq DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let Some((_, event_type, payload, prev_hash, actor)) = last else {
        return Err(not_handoff());
    };
    if event_type != "handoff.passed" {
        let earlier: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE event_type = 'handoff.passed'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        return Err(if earlier > 0 {
            "Events were added to this project's record after its last hand-off was signed, so the file does not show what was handed over. Ask the sender to pass it on again. Nothing was changed.".into()
        } else {
            not_handoff()
        });
    }
    let p: Value = serde_json::from_str(&payload).map_err(|_| not_handoff())?;
    let refused = |why: &str| format!("{why} Nothing was changed.");
    let field = |k: &str| p[k].as_str().unwrap_or("").to_string();
    let from = field("from_person");
    let actor: Actor = serde_json::from_str(&actor).map_err(|_| not_handoff())?;
    if actor.person_id().map(|a| a.to_string()) != Some(from.clone()) {
        return Err(refused(
            "The hand-off was not recorded by the person it names as the sender.",
        ));
    }
    let before = p["events_before"].as_u64().unwrap_or(u64::MAX);
    if p["prev_hash"].as_str() != Some(prev_hash.as_str()) || before + 1 != events {
        return Err(refused(
            "The hand-off does not sign the record it sits in (the record was changed after it was signed).",
        ));
    }
    let key = member_key_in_record(conn, &from)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| refused("The sender is not a member in this project's record."))?;
    let to_person = p["to_person"].as_str().map(str::to_string);
    let message = handoff_message(
        project_id,
        &field("handoff_id"),
        &from,
        to_person.as_deref(),
        &field("to_name"),
        &field("note"),
        p["at"].as_i64().unwrap_or(0),
        &prev_hash,
        before,
    );
    if !signature_valid(&key, &message, &field("signature")) {
        return Err(refused(
            "The hand-off's signature does not verify with the sender's key: the file was changed after it was signed, or it was not signed by them.",
        ));
    }
    // The table must agree with the record it was written with.
    let view = handoffs(conn)
        .map_err(|e| e.summary)?
        .into_iter()
        .find(|h| h.id.to_string() == field("handoff_id"))
        .ok_or_else(|| refused("The hand-off is missing from the project's tables."))?;
    if view.note != field("note") || view.events_before != before {
        return Err(refused("The project's hand-off table does not match its record."));
    }
    Ok((view, key))
}

// ---------------------------------------------------------------------------------------------
// Contributions, from the record

/// Which part of the work an event belongs to.
pub fn area_of(event_type: &str) -> ContributionArea {
    let head = event_type.split('.').next().unwrap_or("");
    match head {
        "segment" | "document" | "writing" => ContributionArea::Paper,
        "source" | "asset" | "capture" => ContributionArea::Sources,
        "evidence" | "figure" => ContributionArea::Evidence,
        "claim" | "citation" => ContributionArea::Claims,
        "comment" => ContributionArea::Comments,
        "ai" => ContributionArea::Ai,
        "code" | "proof" | "compute" => ContributionArea::CodeRuns,
        "learning" | "milestone" => ContributionArea::Learning,
        "research" | "highlight" => ContributionArea::Reading,
        "work" | "recording" => ContributionArea::Work,
        "member" | "handoff" => ContributionArea::Group,
        _ => ContributionArea::Other,
    }
}

/// One audit row, read for attribution.
#[derive(Debug, Clone)]
pub struct Attributed {
    pub seq: i64,
    pub at: TimestampMs,
    pub event_type: String,
    pub record_id: Option<String>,
    pub payload: Value,
    pub contributor: Contributor,
}

/// Every event after the first `skip` events, with who it belongs to. An assistant's event
/// belongs to the person who started its session; Folio's own events made at someone's request
/// (`requested_by` in the payload) to that person; other Folio events to Folio; events with no
/// person (recorded before people were) to the project's owner.
pub fn attributed(conn: &Connection, skip: u64) -> rusqlite::Result<Vec<Attributed>> {
    attributed_excluding(conn, skip, None)
}

/// As [`attributed`], with the events of other copies combined into this one after `skip`
/// (ADR-0060: each under its own person), except the copy combined by `exclude`.
pub fn attributed_excluding(
    conn: &Connection,
    skip: u64,
    exclude: Option<&str>,
) -> rusqlite::Result<Vec<Attributed>> {
    let mut st = conn.prepare(
        "SELECT seq, at, actor, event_type, record_id, payload FROM audit ORDER BY seq LIMIT -1 OFFSET ?1",
    )?;
    let mut rows: Vec<(i64, i64, String, String, Option<String>, String)> = st
        .query_map([skip as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    let has_merged: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'merged_events')",
        [],
        |r| r.get(0),
    )?;
    if has_merged {
        // Combinations after `skip`, and the ones carried inside their records.
        let mut queue: Vec<(String, i64)> = rows
            .iter()
            .filter(|r| r.3 == "merge.recorded")
            .filter_map(|r| r.4.clone().map(|id| (id, r.0)))
            .collect();
        let mut seen = std::collections::HashSet::new();
        let mut carried = Vec::new();
        while let Some((id, at_seq)) = queue.pop() {
            if !seen.insert(id.clone()) || exclude == Some(id.as_str()) {
                continue;
            }
            let mut m = conn.prepare(
                "SELECT at, actor, event_type, record_id, payload FROM merged_events WHERE merge_id = ?1 ORDER BY n",
            )?;
            let got: Vec<(i64, String, String, Option<String>, String)> = m
                .query_map([&id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })?
                .collect::<Result<_, _>>()?;
            for (at, actor, ty, rid, payload) in got {
                if ty == "merge.recorded" {
                    if let Some(r) = &rid {
                        queue.push((r.clone(), at_seq));
                    }
                }
                carried.push((at_seq, at, actor, ty, rid, payload));
            }
        }
        rows.extend(carried);
        rows.sort_by_key(|r| (r.0, r.1));
    }
    // Who started each assistant session (read from the whole record: a session may have begun
    // before `skip`).
    let mut starters: HashMap<String, Contributor> = HashMap::new();
    {
        let mut s = conn.prepare(
            "SELECT record_id, actor, payload FROM audit WHERE event_type = 'ai.session.started' ORDER BY seq",
        )?;
        let it = s.query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in it {
            let (rid, actor, payload) = row?;
            if let Some(rid) = rid {
                let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
                starters.insert(rid, direct(&actor, &payload));
            }
        }
    }
    Ok(rows
        .into_iter()
        .map(|(seq, at, actor, event_type, record_id, payload)| {
            let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
            let parsed: Option<Actor> = serde_json::from_str(&actor).ok();
            let contributor = match parsed {
                Some(Actor::Assistant { session_id }) => starters
                    .get(&session_id.to_string())
                    .cloned()
                    .unwrap_or(Contributor::Owner),
                _ => direct(&actor, &payload),
            };
            Attributed {
                seq,
                at,
                event_type,
                record_id,
                payload,
                contributor,
            }
        })
        .collect())
}

fn direct(actor: &str, payload: &Value) -> Contributor {
    match serde_json::from_str::<Actor>(actor) {
        Ok(Actor::User { person: Some(p) }) => Contributor::Person { person_id: p },
        Ok(Actor::User { person: None }) => Contributor::Owner,
        Ok(Actor::System) => payload["requested_by"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .map(|p| Contributor::Person { person_id: p })
            .unwrap_or(Contributor::Folio),
        // An assistant session started by an assistant does not exist; never guess.
        _ => Contributor::Owner,
    }
}

/// The owner's person id, when one is recorded.
pub fn owner(conn: &Connection) -> rusqlite::Result<Option<Id<kinds::Person>>> {
    let id: Option<String> = conn
        .query_row(
            "SELECT person_id FROM members WHERE role = 'owner' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    Ok(id.and_then(|s| s.parse().ok()))
}

/// The owner's events are their person's: one contributor for "the owner" and "the owner's
/// person", so a report never lists the same student twice.
/// A person who continues a member whose key was lost (confirmed in person, ADR-0060) is that
/// member: their work is counted under the member's name.
pub(crate) fn normalise(
    c: Contributor,
    owner: Option<Id<kinds::Person>>,
    cont: &HashMap<String, String>,
) -> Contributor {
    match (c, owner) {
        (Contributor::Owner, Some(p)) => Contributor::Person { person_id: p },
        (Contributor::Person { person_id }, _) => {
            match cont.get(&person_id.to_string()).and_then(|x| x.parse().ok()) {
                Some(p) => Contributor::Person { person_id: p },
                None => Contributor::Person { person_id },
            }
        }
        (c, _) => c,
    }
}

/// True for a passage change that only carried words from one copy into another (ADR-0060):
/// not the combiner's writing.
fn carried_over(payload: &Value) -> bool {
    payload["origins"].as_array().is_some_and(|os| {
        os.iter()
            .any(|o| o["type"] == "combined" && o["side"] != "edited")
    })
}

/// A contributor's name as the record gives it.
pub fn name_of(conn: &Connection, c: &Contributor) -> (String, Option<String>) {
    match c {
        Contributor::Person { person_id } => {
            let row: Option<(String, String)> = conn
                .query_row(
                    "SELECT display_name, public_key FROM members WHERE person_id = ?1",
                    [person_id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .ok()
                .flatten();
            if let Some((_, member)) = crate::group::unconfirmed_claim(conn, &person_id.to_string()) {
                let k = row.as_ref().map(|r| fingerprint(&r.1));
                let n = row
                    .as_ref()
                    .map(|r| r.0.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "A person".into());
                let member = if member.is_empty() {
                    "a member".to_string()
                } else {
                    member
                };
                return (format!("{n} (new key, not yet confirmed as {member})"), k);
            }
            // A member continued after a key break: the break is named with them (ADR-0069).
            if let (Some(b), Some((n, k))) = (
                crate::roles::break_for(conn, &person_id.to_string()),
                row.as_ref(),
            ) {
                let n = if n.is_empty() { "A member" } else { n.as_str() };
                return (
                    format!(
                        "{n} (continued under a new key on {} after a key break; no one confirmed it)",
                        crate::provreport::when(b.at)
                    ),
                    Some(fingerprint(k)),
                );
            }
            match row {
                Some((n, k)) if !n.is_empty() => (n, Some(fingerprint(&k))),
                Some((_, k)) => (
                    format!("Unnamed member ({})", fingerprint(&k)),
                    Some(fingerprint(&k)),
                ),
                None => ("A person not recorded as a member".into(), None),
            }
        }
        Contributor::Owner => ("The project's owner".into(), None),
        Contributor::Folio => ("Folio (its own checks and housekeeping)".into(), None),
    }
}

/// Contributions per person in the events after the first `skip`, people in order of their first
/// event, Folio last.
pub fn contributions(conn: &Connection, skip: u64) -> rusqlite::Result<Vec<PersonContribution>> {
    contributions_excluding(conn, skip, None)
}

/// As [`contributions`], leaving out the events of the copy combined by `exclude` (the
/// receiver's own work, when a received file combined it).
pub fn contributions_excluding(
    conn: &Connection,
    skip: u64,
    exclude: Option<&str>,
) -> rusqlite::Result<Vec<PersonContribution>> {
    let owner = owner(conn)?;
    let cont = crate::group::continues(conn);
    let mut order: Vec<Contributor> = Vec::new();
    let mut by: HashMap<Contributor, PersonContribution> = HashMap::new();
    let mut areas: HashMap<Contributor, BTreeMap<ContributionArea, u32>> = HashMap::new();
    // Instructors review; they are not authors, so their actions are not counted (ADR-0069).
    let instructors = crate::roles::instructors(conn);
    for e in attributed_excluding(conn, skip, exclude)? {
        let c = normalise(e.contributor.clone(), owner, &cont);
        if matches!(&c, Contributor::Person { person_id } if instructors.contains(&person_id.to_string())) {
            continue;
        }
        let entry = by.entry(c.clone()).or_insert_with(|| {
            order.push(c.clone());
            let (name, fingerprint) = name_of(conn, &c);
            PersonContribution {
                contributor: c.clone(),
                name,
                fingerprint,
                areas: Vec::new(),
                passages: Vec::new(),
                ai_sessions: 0,
                code_runs: 0,
                first_at: None,
                last_at: None,
                events: 0,
            }
        });
        entry.events += 1;
        entry.first_at = Some(entry.first_at.map_or(e.at, |f| f.min(e.at)));
        entry.last_at = Some(entry.last_at.map_or(e.at, |l| l.max(e.at)));
        let carried = e.event_type.starts_with("segment.") && carried_over(&e.payload);
        if e.event_type.starts_with("segment.") && !carried {
            if let Some(seg) = &e.record_id {
                if !entry.passages.contains(seg) {
                    entry.passages.push(seg.clone());
                }
            }
        }
        if e.event_type == "ai.session.started" {
            entry.ai_sessions += 1;
        }
        if e.event_type == "code.run.recorded" || e.event_type == "proof.check.recorded" {
            entry.code_runs += 1;
        }
        let area = if carried || e.event_type.starts_with("merge.") {
            ContributionArea::Group
        } else {
            area_of(&e.event_type)
        };
        *areas.entry(c).or_default().entry(area).or_default() += 1;
    }
    order.sort_by_key(|c| matches!(c, Contributor::Folio));
    Ok(order
        .into_iter()
        .filter_map(|c| {
            let mut p = by.remove(&c)?;
            p.areas = areas
                .remove(&c)
                .unwrap_or_default()
                .into_iter()
                .map(|(area, events)| AreaCount { area, events })
                .collect();
            Some(p)
        })
        .collect())
}

/// The person (or owner, or Folio) behind each record id's first event, and behind each segment
/// change at a revision (`seg_…@revision`). For the contribution timeline.
pub fn record_people(conn: &Connection) -> rusqlite::Result<HashMap<String, Contributor>> {
    let owner = owner(conn)?;
    let cont = crate::group::continues(conn);
    let mut out = HashMap::new();
    for e in attributed(conn, 0)? {
        let c = normalise(e.contributor, owner, &cont);
        if let Some(r) = e.record_id {
            if e.event_type.starts_with("segment.") {
                if let Some(rev) = e.payload["revision"].as_u64() {
                    out.entry(format!("{r}@{rev}")).or_insert_with(|| c.clone());
                }
            }
            out.entry(r).or_insert(c);
        }
    }
    Ok(out)
}

/// Who recorded each change of one passage, by document revision (names as the record gives
/// them). Empty when the project has no members.
pub fn segment_people(conn: &Connection, segment: &str) -> rusqlite::Result<HashMap<u64, String>> {
    let mut out = HashMap::new();
    let has_members: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'members')
               AND EXISTS (SELECT 1 FROM members)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_members {
        return Ok(out);
    }
    let owner = owner(conn)?;
    let cont = crate::group::continues(conn);
    let mut st = conn.prepare(
        "SELECT actor, payload FROM audit WHERE record_id = ?1 AND event_type LIKE 'segment.%' ORDER BY seq",
    )?;
    let rows: Vec<(String, String)> = st
        .query_map([segment], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    for (actor, payload) in rows {
        let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        if let Some(rev) = payload["revision"].as_u64() {
            let c = normalise(direct(&actor, &payload), owner, &cont);
            // Words carried from another copy when two were combined: who wrote them there,
            // and who combined them.
            let from = payload["origins"].as_array().and_then(|os| {
                os.iter().find_map(|o| {
                    (o["type"] == "combined" && o["side"] == "theirs")
                        .then(|| o["from_person"].as_str().and_then(|p| p.parse().ok()))
                        .flatten()
                })
            });
            let name = match from {
                Some(p) => format!(
                    "{} (combined by {})",
                    name_of(
                        conn,
                        &normalise(Contributor::Person { person_id: p }, owner, &cont)
                    )
                    .0,
                    name_of(conn, &c).0
                ),
                None => name_of(conn, &c).0,
            };
            out.entry(rev).or_insert(name);
        }
    }
    Ok(out)
}

/// The learning review, for one person (`person` = a person id or `owner`) or for everyone
/// (`None`). One person's review keeps only the items whose record that person's Folio made, and
/// says so in each section's summary; the counts are of what is shown, never a comparison.
pub fn learning_review(conn: &Connection, person: Option<&str>) -> rusqlite::Result<csm::LearningReview> {
    let mut r = crate::knowledge::review(conn)?;
    let has_members: bool = conn
        .query_row("SELECT EXISTS (SELECT 1 FROM members)", [], |r| r.get(0))
        .unwrap_or(false);
    if !has_members {
        return Ok(r);
    }
    let who = record_people(conn)?;
    let mut people: Vec<Contributor> = Vec::new();
    let owner = owner(conn)?;
    for c in who.values() {
        if !matches!(c, Contributor::Folio) && !people.contains(c) {
            people.push(c.clone());
        }
    }
    if let Some(o) = owner {
        let o = Contributor::Person { person_id: o };
        if !people.contains(&o) {
            people.push(o);
        }
    }
    people.sort_by_key(|c| name_of(conn, c).0);
    r.people = people
        .iter()
        .map(|c| csm::TimelinePerson {
            key: contributor_key(c),
            name: name_of(conn, c).0,
        })
        .collect();
    let Some(key) = person else {
        return Ok(r);
    };
    let Some(chosen) = people.iter().find(|c| contributor_key(c) == key).cloned() else {
        return Ok(r);
    };
    let name = name_of(conn, &chosen).0;
    let mine = |id: &str| who.get(id).is_some_and(|c| *c == chosen);
    for s in &mut r.sections {
        s.items.retain(|i| mine(&i.id));
        s.summary = format!(
            "Showing {name}'s part: {} item(s) recorded by their Folio. Choose “Everyone” for the whole group's review.",
            s.items.len()
        );
    }
    r.reflections.retain(|e| mine(&e.id.to_string()));
    r.person = Some(csm::TimelinePerson {
        key: key.to_string(),
        name,
    });
    Ok(r)
}

/// A short key for a contributor (the person id, `owner` or `folio`), for filters in the window.
pub fn contributor_key(c: &Contributor) -> String {
    match c {
        Contributor::Person { person_id } => person_id.to_string(),
        Contributor::Owner => "owner".into(),
        Contributor::Folio => "folio".into(),
    }
}

/// Text of every passage in a project's papers: segment id → (document id, title, words).
pub fn passage_texts(conn: &Connection) -> rusqlite::Result<HashMap<String, (String, String, String)>> {
    let mut out = HashMap::new();
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'documents')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(out);
    }
    let mut st = conn.prepare("SELECT id, name, body FROM documents")?;
    let rows: Vec<(String, String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name, body) in rows {
        let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        collect_passages(&body, &mut |seg, text| {
            out.insert(seg.to_string(), (id.clone(), name.clone(), text));
        });
    }
    Ok(out)
}

fn collect_passages(node: &Value, f: &mut dyn FnMut(&str, String)) {
    if let Some(seg) = node["attrs"]["segmentId"].as_str() {
        let mut text = String::new();
        own_text(node, &mut text);
        f(seg, text);
    }
    if let Some(kids) = node["content"].as_array() {
        for k in kids {
            collect_passages(k, f);
        }
    }
}

/// A block's own words: its text, not that of nested blocks with their own segment id.
fn own_text(node: &Value, out: &mut String) {
    if let Some(kids) = node["content"].as_array() {
        for k in kids {
            if k["attrs"]["segmentId"].is_string() {
                continue;
            }
            if let Some(t) = k["text"].as_str() {
                out.push_str(t);
            }
            own_text(k, out);
        }
    }
}

/// Passages changed in the events after the first `skip`, with who changed each, the words now
/// (from `conn`) and the words the receiver last had (from `before`, their own copy, if any).
pub fn passages_since(
    conn: &Connection,
    skip: u64,
    before: Option<&Connection>,
) -> rusqlite::Result<Vec<PassageChange>> {
    let owner = owner(conn)?;
    let cont = crate::group::continues(conn);
    let now = passage_texts(conn)?;
    let then = match before {
        Some(b) => passage_texts(b)?,
        None => HashMap::new(),
    };
    let mut order: Vec<String> = Vec::new();
    let mut by: HashMap<String, PassageChange> = HashMap::new();
    for e in attributed(conn, skip)? {
        let Some(change) = e.event_type.strip_prefix("segment.") else {
            continue;
        };
        let Some(seg) = e.record_id.clone() else {
            continue;
        };
        let c = normalise(e.contributor, owner, &cont);
        let (name, _) = name_of(conn, &c);
        let doc = e.payload["document_id"].as_str().unwrap_or("").to_string();
        let entry = by.entry(seg.clone()).or_insert_with(|| {
            order.push(seg.clone());
            let title = now
                .get(&seg)
                .map(|n| n.1.clone())
                .or_else(|| then.get(&seg).map(|t| t.1.clone()))
                .unwrap_or_default();
            PassageChange {
                segment_id: seg.clone(),
                document_id: doc.clone(),
                document_title: title,
                changes: Vec::new(),
                before: if before.is_some() {
                    then.get(&seg).map(|t| t.2.clone())
                } else {
                    None
                },
                now: now.get(&seg).map(|n| n.2.clone()),
            }
        });
        entry.changes.push(PassageStep {
            change: change.to_string(),
            contributor: c,
            name,
            at: e.at,
        });
    }
    Ok(order.into_iter().filter_map(|s| by.remove(&s)).collect())
}

// ---------------------------------------------------------------------------------------------
// Inspecting a received package

/// What this computer knows of the project before a package arrives.
pub struct LocalCopy<'a> {
    /// (events, head) of this computer's copy (the project itself, or the remembered place).
    pub position: Option<(u64, String)>,
    /// The project's own database, when it is still here (for "the words you last had").
    pub conn: Option<&'a Connection>,
    pub last_had_at: Option<TimestampMs>,
}

/// Inspect an unpacked hand-off package (`staged`, already verified as a `.folio` package):
/// the closing hand-off and its signature, the sender's key against the one this computer saw
/// before, continuity with this computer's copy, and what changed since.
pub fn inspect(
    staged: &Connection,
    app: &Connection,
    project_id: Id<kinds::Project>,
    project_name: &str,
    local: &LocalCopy<'_>,
    token: String,
    file_name: String,
) -> Result<HandoffInspection, String> {
    let (handoff, key) = closing_handoff(staged, &project_id.to_string())?;
    // An instructor never passes the project on (ADR-0069).
    crate::roles::refuse_instructor_handoff(staged, &handoff.from_person.to_string(), &handoff.from_name)?;
    // Combinations of two copies in the record must check (ADR-0060).
    crate::merge::verify(staged, &project_id.to_string())?;
    let members_now = members(staged, None).map_err(|e| e.summary)?;
    let mut key_changes = Vec::new();
    // Every member's key in the table must be the one the record gives.
    for m in &members_now {
        let history = crate::group::key_history(staged, &m.person_id.to_string())?;
        let in_record = history.last().map(|k| k.key.clone());
        if in_record.as_deref() != Some(m.public_key.as_str()) {
            return Err(format!(
                "The key listed for {} does not match the project's record. Nothing was changed.",
                if m.display_name.is_empty() {
                    "a member"
                } else {
                    &m.display_name
                }
            ));
        }
        if let Some(seen) = known_key(app, &m.person_id.to_string()).map_err(|e| e.summary)? {
            // A key this computer knew, followed by changes each signed by the key before it.
            let known_earlier = history.iter().any(|k| k.key == seen);
            if seen != m.public_key && known_earlier {
                key_changes.extend(
                    crate::group::key_changes(staged, Some(&m.person_id.to_string()))
                        .into_iter()
                        .filter(|c| c.kind == csm::KeyChangeKind::Rotated),
                );
            } else if seen != m.public_key {
                return Err(format!(
                    "{} is signed in this file with a different key from the one this computer knows for them. It may not come from them. Nothing was changed.",
                    if m.display_name.is_empty() { "A member" } else { &m.display_name }
                ));
            }
        }
    }
    let first_contact = known_key(app, &handoff.from_person.to_string())
        .map_err(|e| e.summary)?
        .is_none();
    let (n_new, head_new) = chain_state(staged).map_err(|e| e.to_string())?;
    let (continuity, since) = match &local.position {
        None => (Continuity::New, 0),
        Some((n, h)) => {
            if *n <= n_new && hash_at(staged, *n).map_err(|e| e.to_string())?.as_deref() == Some(h.as_str()) {
                if *n == n_new {
                    (Continuity::AlreadyHave, *n)
                } else {
                    (Continuity::Continues, *n)
                }
            } else if *n > n_new
                && local
                    .conn
                    .map(|c| hash_at(c, n_new))
                    .transpose()
                    .map_err(|e| e.to_string())?
                    .flatten()
                    .as_deref()
                    == Some(head_new.as_str())
            {
                (Continuity::AlreadyHave, n_new)
            } else if let Some((_, base)) = crate::merge::merge_including(staged, *n, h) {
                // Your copy, whole, was combined into this one: it continues it.
                (Continuity::Continues, base)
            } else {
                // Where the two copies parted: the last event they share.
                (
                    Continuity::Concurrent,
                    common_prefix(staged, local.conn, *n, n_new)?,
                )
            }
        }
    };
    let through_merge = local
        .position
        .as_ref()
        .and_then(|(n, h)| crate::merge::merge_including(staged, *n, h))
        .map(|(id, _)| id);
    // A member recorded as gone (in the file or in this copy) passes nothing on after that.
    let from = handoff.from_person.to_string();
    let departed =
        crate::group::departure_words(staged, &crate::group::effective(staged, &from)).or_else(|| {
            local
                .conn
                .and_then(|c| crate::group::departure_words(c, &crate::group::effective(c, &from)))
        });
    // Lost keys replaced: shown with whether someone confirmed them in person.
    key_changes.extend(
        crate::group::key_changes(staged, None)
            .into_iter()
            .filter(|c| c.kind == csm::KeyChangeKind::Replaced),
    );
    key_changes.sort_by_key(|k| k.at);
    let mut merge_refusal = None;
    if continuity == Continuity::Concurrent {
        let theirs_after = crate::audit::rows_after(staged, since).map_err(|e| e.to_string())?;
        merge_refusal = match local.conn {
            None => Some("Your copy is not on this computer any more, so there is nothing to combine it with. Open it as a separate copy.".to_string()),
            Some(ours) => crate::merge::refusal(&theirs_after, or_unnamed(&handoff.from_name)).or_else(|| {
                // Key breaks and instructor feedback it carries must check (ADR-0073).
                let side = crate::merge::read_side(staged).map_err(|e| e.to_string()).ok()?;
                crate::merge::prepare(
                    ours,
                    &project_id.to_string(),
                    &side,
                    &theirs_after,
                    or_unnamed(&handoff.from_name),
                )
                .err()
            }),
        };
    }
    if let Some(words) = &departed {
        merge_refusal = Some(format!(
            "{words} Folio does not take in work passed on after that. You can open it as a separate copy to look at it."
        ));
    }
    let explanation = match continuity {
        Continuity::New => format!(
            "You have not had this project before. {} passed it on; you will join as a member.",
            or_unnamed(&handoff.from_name)
        ),
        Continuity::Continues if through_merge.is_some() => format!(
            "This file combined your copy with another one: every event of yours is kept in it unchanged, and the {} events from where the copies parted are new to you.",
            n_new - since
        ),
        Continuity::Continues => format!(
            "This continues your copy exactly: the first {since} events are the ones you had, and {} are new.",
            n_new - since
        ),
        Continuity::AlreadyHave => {
            "You already have everything in this file (it is your own copy or an older one). Nothing needs to change.".into()
        }
        Continuity::Concurrent => match &merge_refusal {
            None => format!(
                "Your copy and this file were both changed after they parted (they share the first {since} events), so taking it as it is would lose work. You can combine them: Folio takes what changed on one side only, shows you each passage and item changed on both sides to choose, and keeps both records whole. Or open it as a separate copy beside yours."
            ),
            Some(why) => format!(
                "Your copy and this file were both changed after they parted (they share the first {since} events), so taking it as it is would lose work. {why}"
            ),
        },
    };
    let explanation = match (&departed, continuity) {
        (Some(words), Continuity::New | Continuity::Continues) => format!(
            "{words} Folio does not take in work passed on after that. You can open it as a separate copy to look at it."
        ),
        _ => explanation,
    };
    let held_by = handoffs(staged)
        .map_err(|e| e.summary)?
        .into_iter()
        .filter(|h| h.events_before >= since)
        .collect();
    let by_person =
        contributions_excluding(staged, since, through_merge.as_deref()).map_err(|e| e.to_string())?;
    let passages = passages_since(staged, since, local.conn).map_err(|e| e.to_string())?;
    Ok(HandoffInspection {
        token,
        file_name,
        project_id,
        project_name: project_name.to_string(),
        sender_fingerprint: fingerprint(&key),
        handoff,
        first_contact,
        signature_verified: true,
        can_continue: matches!(continuity, Continuity::New | Continuity::Continues) && departed.is_none(),
        can_merge: continuity == Continuity::Concurrent && merge_refusal.is_none(),
        merge_refusal,
        key_changes,
        continuity,
        explanation,
        events_new: n_new.saturating_sub(since),
        since_event: since,
        you_last_had_it: local.last_had_at,
        held_by,
        by_person,
        passages,
    })
}

fn or_unnamed(n: &str) -> &str {
    if n.is_empty() {
        "A member"
    } else {
        n
    }
}

/// The number of leading events two records share (by hash).
fn common_prefix(a: &Connection, b: Option<&Connection>, n_b: u64, n_a: u64) -> Result<u64, String> {
    let Some(b) = b else {
        return Ok(0);
    };
    let mut shared = 0;
    for i in 1..=n_a.min(n_b) {
        let x = hash_at(a, i).map_err(|e| e.to_string())?;
        let y = hash_at(b, i).map_err(|e| e.to_string())?;
        if x.is_none() || x != y {
            break;
        }
        shared = i;
    }
    Ok(shared)
}

/// Report blocks: contributions per person, for the provenance report and the AI statement.
/// Only when the project has members (a single-person project's reports stay as they were).
pub fn report_blocks(conn: &Connection, ai_only: bool) -> rusqlite::Result<Vec<crate::provreport::Block>> {
    use crate::provreport::{when, Block};
    let has_members: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'members')
               AND EXISTS (SELECT 1 FROM members)",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_members {
        return Ok(Vec::new());
    }
    let people = contributions(conn, 0)?;
    let mut b = vec![Block::H(
        2,
        if ai_only {
            "AI use by person".into()
        } else {
            "Contributions by person".into()
        },
    )];
    b.push(Block::P(
        "Counted from the record: each recorded event belongs to the person whose Folio recorded it (an assistant's events to the person who started that session). These are counts of recorded actions, not shares of the work or of the thinking, and not a judgement of who wrote what.".into(),
    ));
    let mut rows = Vec::new();
    for p in &people {
        if ai_only {
            let ai = p
                .areas
                .iter()
                .find(|a| a.area == ContributionArea::Ai)
                .map_or(0, |a| a.events);
            rows.push(vec![
                p.name.clone(),
                p.fingerprint.clone().unwrap_or_else(|| "—".into()),
                p.ai_sessions.to_string(),
                ai.to_string(),
            ]);
        } else {
            let areas = p
                .areas
                .iter()
                .map(|a| format!("{}: {}", a.area.label(), a.events))
                .collect::<Vec<_>>()
                .join("; ");
            rows.push(vec![
                p.name.clone(),
                p.fingerprint.clone().unwrap_or_else(|| "—".into()),
                p.passages.len().to_string(),
                p.ai_sessions.to_string(),
                p.code_runs.to_string(),
                areas,
                match (p.first_at, p.last_at) {
                    (Some(a), Some(z)) => format!("{} – {}", when(a), when(z)),
                    _ => "—".into(),
                },
            ]);
        }
    }
    b.push(Block::Table(
        if ai_only {
            vec![
                "Person".into(),
                "Key".into(),
                "AI sessions started".into(),
                "AI events in their sessions and decisions".into(),
            ]
        } else {
            vec![
                "Person".into(),
                "Key".into(),
                "Passages written or changed".into(),
                "AI sessions".into(),
                "Code runs".into(),
                "Recorded events by area".into(),
                "First and last".into(),
            ]
        },
        rows,
    ));
    if !ai_only {
        let hs = handoffs(conn).map_err(|_| rusqlite::Error::InvalidQuery)?;
        b.push(Block::H(3, "Hand-offs".into()));
        b.push(if hs.is_empty() {
            Block::P("The project was not passed between members.".into())
        } else {
            Block::Bullets(
                hs.iter()
                    .map(|h| {
                        let to = h
                            .received
                            .iter()
                            .map(|r| or_unnamed(&r.name).to_string())
                            .collect::<Vec<_>>();
                        format!(
                            "{} — {} passed it on{}{} (signed; {} events before)",
                            when(h.at),
                            or_unnamed(&h.from_name),
                            if to.is_empty() {
                                if h.to_name.is_empty() {
                                    String::new()
                                } else {
                                    format!(" for {}", h.to_name)
                                }
                            } else {
                                format!(" to {}", to.join(", "))
                            },
                            if h.note.is_empty() {
                                String::new()
                            } else {
                                format!(": “{}”", h.note)
                            },
                            h.events_before
                        )
                    })
                    .collect(),
            )
        });
        b.extend(group_blocks(conn));
    }
    Ok(b)
}

/// Key changes, members who left and combined copies, for the provenance report (ADR-0060).
fn group_blocks(conn: &Connection) -> Vec<crate::provreport::Block> {
    use crate::provreport::{when, Block};
    let mut b = Vec::new();
    // Key breaks first, never hidden (ADR-0069).
    let breaks = crate::roles::key_breaks(conn);
    if !breaks.is_empty() {
        b.push(Block::H(3, "Key breaks".into()));
        b.push(Block::P(
            "A student lost their key and no other member or instructor could confirm the new one, so they continued under a new key. The record before and after is intact; what is missing is anyone vouching that the new key is the same person.".into(),
        ));
        b.push(Block::Bullets(breaks.iter().map(|k| k.words.clone()).collect()));
    }
    let teachers: Vec<String> = members(conn, None)
        .unwrap_or_default()
        .iter()
        .filter(|m| m.role == MemberRole::Instructor)
        .map(|m| {
            format!(
                "{} (key {}), added on {}",
                or_unnamed(&m.display_name),
                m.fingerprint,
                when(m.joined_at)
            )
        })
        .collect();
    if !teachers.is_empty() {
        b.push(Block::H(3, "Instructors".into()));
        b.push(Block::P(
            "Instructors review, comment and confirm keys. They are not authors: their actions are not counted in the contributions above, and they cannot pass the project on.".into(),
        ));
        b.push(Block::Bullets(teachers));
    }
    let changes = crate::group::key_changes(conn, None);
    if !changes.is_empty() {
        b.push(Block::H(3, "Key changes".into()));
        b.push(Block::Bullets(
            changes
                .iter()
                .map(|k| match k.kind {
                    csm::KeyChangeKind::Rotated => format!(
                        "{} — {} made a new key ({} → {}), signed with the old key",
                        when(k.at),
                        k.name,
                        k.old_fingerprint,
                        k.new_fingerprint
                    ),
                    csm::KeyChangeKind::Replaced => format!(
                        "{} — {}'s key was replaced without the old one (new key {}); {}",
                        when(k.at),
                        k.name,
                        k.new_fingerprint,
                        match (&k.confirmed_by, k.confirmed_at) {
                            (Some(by), Some(at)) => format!("confirmed in person by {by} on {}", when(at)),
                            _ => "not confirmed by another member: the work recorded with the new key is shown apart".into(),
                        }
                    ),
                })
                .collect(),
        ));
    }
    let gone: Vec<String> = members(conn, None)
        .unwrap_or_default()
        .iter()
        .filter_map(|m| crate::group::departure_words(conn, &m.person_id.to_string()))
        .collect();
    if !gone.is_empty() {
        b.push(Block::H(3, "Members who left".into()));
        b.push(Block::P(
            "Their recorded work stays under their name; hand-offs they make afterwards are refused.".into(),
        ));
        b.push(Block::Bullets(gone));
    }
    let merges: Vec<(i64, String, String, i64, i64, String, String)> = conn
        .prepare(
            "SELECT m.at, COALESCE(a.display_name, ''), COALESCE(f.display_name, ''), m.ours_events - m.base_events,
                    m.theirs_events - m.base_events, m.decisions, m.id
             FROM merges m LEFT JOIN members a ON a.person_id = m.by_person LEFT JOIN members f ON f.person_id = m.from_person
             ORDER BY m.at",
        )
        .and_then(|mut st| {
            st.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
            })?
            .collect()
        })
        .unwrap_or_default();
    if !merges.is_empty() {
        b.push(Block::H(3, "Combined copies".into()));
        b.push(Block::P(
            "Two copies changed at the same time were combined: both records are kept whole, and the student chose each passage changed in both.".into(),
        ));
        b.push(Block::Bullets(
            merges
                .into_iter()
                .map(|(at, by, from, o, t, d, id)| {
                    let n = serde_json::from_str::<Value>(&d)
                        .ok()
                        .and_then(|v| v.as_array().map(Vec::len))
                        .unwrap_or(0);
                    format!(
                        "{} — {} combined {}'s copy ({t} events) with their own ({o} events); {n} decision{} on passages or items changed in both (signed){}",
                        when(at),
                        or_unnamed(&by),
                        or_unnamed(&from),
                        if n == 1 { "" } else { "s" },
                        merge_kinds_words(conn, &id)
                    )
                })
                .collect(),
        ));
    }
    b
}

/// What one combination took in, kind by kind, as its signed event records it (ADR-0079).
fn merge_kinds_words(conn: &Connection, merge_id: &str) -> String {
    let payload: Option<String> = conn
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'merge.recorded' AND record_id = ?1",
            [merge_id],
            |r| r.get(0),
        )
        .ok();
    let Some(p) = payload.and_then(|p| serde_json::from_str::<Value>(&p).ok()) else {
        return String::new();
    };
    let mut parts: Vec<String> = Vec::new();
    for k in p["items"].as_array().into_iter().flatten() {
        let n = |f: &str| k[f].as_u64().unwrap_or(0);
        let mut bits = Vec::new();
        if n("added") > 0 {
            bits.push(format!("{} added", n("added")));
        }
        if n("taken") > 0 {
            bits.push(format!("{} taken", n("taken")));
        }
        if n("kept") > 0 {
            bits.push(format!("{} kept as they were", n("kept")));
        }
        if bits.is_empty() {
            continue;
        }
        let authors: Vec<&str> = k["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        parts.push(format!(
            "{} {}{}",
            k["kind"].as_str().unwrap_or(""),
            bits.join(", "),
            if authors.is_empty() {
                String::new()
            } else {
                format!(" (made by {})", authors.join(", "))
            }
        ));
    }
    let files = p["files"].as_array().map_or(0, Vec::len);
    if files > 0 {
        parts.push(format!(
            "{files} file{} held by both stored once",
            if files == 1 { "" } else { "s" }
        ));
    }
    let moved = p["reanchored"].as_array().map_or(0, Vec::len);
    if moved > 0 {
        parts.push(format!(
            "{moved} highlight{} or evidence placed again on the same words",
            if moved == 1 { "" } else { "s" }
        ));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!(". Taken in: {}", parts.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_cover_every_field_and_only_verify_with_the_right_key() {
        let seed = [7u8; 32];
        let k = SigningKey::from_bytes(&seed);
        let public = hex::encode(k.verifying_key().to_bytes());
        let m = handoff_message("prj_x", "hof_y", "psn_a", None, "Bo", "over to you", 5, "ab", 3);
        let sig = hex::encode(k.sign(&m).to_bytes());
        assert!(signature_valid(&public, &m, &sig));
        let changed = handoff_message("prj_x", "hof_y", "psn_a", None, "Bo", "over to you!", 5, "ab", 3);
        assert!(!signature_valid(&public, &changed, &sig));
        let other = hex::encode(SigningKey::from_bytes(&[8u8; 32]).verifying_key().to_bytes());
        assert!(!signature_valid(&other, &m, &sig));
        assert!(!signature_valid(&public, &m, "00"));
        assert_eq!(fingerprint(&public).len(), 19);
    }

    #[test]
    fn names_are_cleaned_and_bounded() {
        assert_eq!(clean_name("  Ana \n  Lima "), Some("Ana Lima".into()));
        assert_eq!(clean_name("   "), None);
        assert_eq!(clean_name(&"x".repeat(61)), None);
    }

    #[test]
    fn events_fall_into_areas() {
        assert_eq!(area_of("segment.edited"), ContributionArea::Paper);
        assert_eq!(area_of("ai.session.started"), ContributionArea::Ai);
        assert_eq!(area_of("code.run.recorded"), ContributionArea::CodeRuns);
        assert_eq!(area_of("handoff.passed"), ContributionArea::Group);
        assert_eq!(area_of("whatever"), ContributionArea::Other);
    }
}

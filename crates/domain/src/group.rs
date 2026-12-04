//! Group projects, continued (ADR-0060): new keys, lost keys, members who leave, and the record
//! of combined copies.
//!
//! * **A new key** (`person.rekey`, this computer): the old key pair is kept aside (it signs the
//!   change in each project the next time it is opened, `member.rekey`), so every member's key
//!   history in a record is a chain: the key they joined with, then each new key **signed by the
//!   one before it** and by itself. Receivers follow that chain from the key their computer knew;
//!   a key that does not chain is refused as before.
//! * **A lost key** (`member.replace_key`): a person on a new computer (a new person, with a new
//!   key) records that they continue a member whose key is lost. Nothing signs that with the old
//!   key, so it is recorded as such and shown as **not confirmed** until another member records,
//!   after comparing the new fingerprint with them in person, that it is them
//!   (`member.key_confirm`). Only then are the new person's actions counted under the member's
//!   name; before, they are shown apart, with the claim.
//! * **Leaving** (`member.depart`, the owner): a member left or was removed. Their recorded work
//!   stays theirs; hand-offs they make afterwards are refused with an explanation.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use csm::{kinds, ErrorCode, ErrorEnvelope, Id, KeyChangeKind, KeyChangeView, Revision, TimestampMs};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::people::{chain_state, clean_name, fingerprint, signature_valid, NOTE_MAX};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Make a new key pair for this computer's person (host-only). Payload: `{}`.
pub const PERSON_REKEY: &str = "person.rekey";
/// Record in the open project that this computer's person has a new key, signed with the old one
/// and the new one (host-only: the host signs). Payload: [`RekeyPayload`].
pub const REKEY: &str = "member.rekey";
/// Record that this computer's person continues a member whose key is lost (host-only: signed
/// with this person's key). Payload: [`ReplacePayload`].
pub const REPLACE_KEY: &str = "member.replace_key";
/// Confirm a replaced key after comparing its fingerprint in person. Payload: `{ replacement_id }`.
pub const CONFIRM_KEY: &str = "member.key_confirm";
/// The owner records that a member left or was removed. Payload: `{ person_id, how, note }`.
pub const DEPART: &str = "member.depart";

const KEY_CONTEXT: &str = "folio.key/1";
const REPLACE_CONTEXT: &str = "folio.key-replaced/1";

/// App-database migration: keys this computer's person used before (kept to sign the change in
/// projects not yet opened since), and changes of other people's keys this computer accepted.
pub const GROUP_APP_V2: Migration = Migration {
    version: 14,
    name: "people_keys",
    sql: "
        CREATE TABLE retired_keys (
            public_key TEXT PRIMARY KEY,
            secret_key TEXT NOT NULL,
            retired_at INTEGER NOT NULL
        );
        CREATE TABLE known_key_changes (
            person_id TEXT NOT NULL,
            old_key   TEXT NOT NULL,
            new_key   TEXT NOT NULL,
            at        INTEGER NOT NULL,
            PRIMARY KEY (person_id, old_key, new_key)
        );
        CREATE TRIGGER known_key_changes_kept BEFORE DELETE ON known_key_changes
            BEGIN SELECT RAISE(ABORT, 'key changes are kept'); END;
        DROP TRIGGER known_people_key_fixed;
        CREATE TRIGGER known_people_key_fixed BEFORE UPDATE OF public_key ON known_people
            WHEN NOT EXISTS (SELECT 1 FROM known_key_changes WHERE person_id = OLD.person_id
                             AND old_key = OLD.public_key AND new_key = NEW.public_key)
            BEGIN SELECT RAISE(ABORT, 'a person''s key changes only with a signed key change'); END;
    ",
};

/// Project-database migration: key changes, members who left, and combined copies.
pub const GROUP_PROJECT_V2: Migration = Migration {
    version: 33,
    name: "group_keys_departures_merges",
    sql: "
        CREATE TABLE member_keys (
            id           TEXT PRIMARY KEY,
            person_id    TEXT NOT NULL,
            previous_key TEXT NOT NULL,
            public_key   TEXT NOT NULL,
            at           INTEGER NOT NULL,
            UNIQUE (person_id, previous_key)
        );
        CREATE TRIGGER member_keys_fixed BEFORE UPDATE ON member_keys
            BEGIN SELECT RAISE(ABORT, 'key changes are kept as recorded'); END;
        CREATE TRIGGER member_keys_kept BEFORE DELETE ON member_keys
            BEGIN SELECT RAISE(ABORT, 'key changes are kept as recorded'); END;
        DROP TRIGGER members_key_fixed;
        CREATE TRIGGER members_key_fixed BEFORE UPDATE OF person_id, role ON members
            BEGIN SELECT RAISE(ABORT, 'a member''s key and role are fixed'); END;
        CREATE TRIGGER members_key_rotated BEFORE UPDATE OF public_key ON members
            WHEN NOT EXISTS (SELECT 1 FROM member_keys WHERE person_id = OLD.person_id
                             AND previous_key = OLD.public_key AND public_key = NEW.public_key)
            BEGIN SELECT RAISE(ABORT, 'a member''s key changes only with a signed key change'); END;
        CREATE TABLE key_replacements (
            id            TEXT PRIMARY KEY,
            person_id     TEXT NOT NULL,
            new_person_id TEXT NOT NULL UNIQUE,
            new_key       TEXT NOT NULL,
            at            INTEGER NOT NULL,
            signature     TEXT NOT NULL,
            confirmed_by  TEXT,
            confirmed_at  INTEGER
        );
        CREATE TRIGGER key_replacements_fixed BEFORE UPDATE OF id, person_id, new_person_id, new_key, at, signature
            ON key_replacements
            BEGIN SELECT RAISE(ABORT, 'a key replacement is kept as recorded'); END;
        CREATE TRIGGER key_replacements_confirmed_once BEFORE UPDATE OF confirmed_by, confirmed_at ON key_replacements
            WHEN OLD.confirmed_by IS NOT NULL
            BEGIN SELECT RAISE(ABORT, 'a confirmation is kept as recorded'); END;
        CREATE TRIGGER key_replacements_kept BEFORE DELETE ON key_replacements
            BEGIN SELECT RAISE(ABORT, 'key replacements are kept'); END;
        CREATE TABLE member_departures (
            person_id TEXT PRIMARY KEY,
            how       TEXT NOT NULL CHECK (how IN ('left', 'removed')),
            at        INTEGER NOT NULL,
            by_person TEXT NOT NULL,
            note      TEXT NOT NULL
        );
        CREATE TRIGGER member_departures_fixed BEFORE UPDATE ON member_departures
            BEGIN SELECT RAISE(ABORT, 'departures are kept as recorded'); END;
        CREATE TRIGGER member_departures_kept BEFORE DELETE ON member_departures
            BEGIN SELECT RAISE(ABORT, 'departures are kept as recorded'); END;
        CREATE TABLE merges (
            id            TEXT PRIMARY KEY,
            by_person     TEXT NOT NULL,
            from_person   TEXT NOT NULL,
            handoff_id    TEXT NOT NULL,
            base_events   INTEGER NOT NULL,
            base_hash     TEXT NOT NULL,
            ours_events   INTEGER NOT NULL,
            ours_head     TEXT NOT NULL,
            theirs_events INTEGER NOT NULL,
            theirs_head   TEXT NOT NULL,
            decisions     TEXT NOT NULL,
            at            INTEGER NOT NULL,
            signature     TEXT NOT NULL
        );
        CREATE TRIGGER merges_fixed BEFORE UPDATE ON merges
            BEGIN SELECT RAISE(ABORT, 'combined copies are kept as recorded'); END;
        CREATE TRIGGER merges_kept BEFORE DELETE ON merges
            BEGIN SELECT RAISE(ABORT, 'combined copies are kept as recorded'); END;
        CREATE TABLE merged_events (
            merge_id       TEXT NOT NULL,
            n              INTEGER NOT NULL,
            seq            INTEGER NOT NULL,
            at             INTEGER NOT NULL,
            actor          TEXT NOT NULL,
            command_type   TEXT NOT NULL,
            event_type     TEXT NOT NULL,
            record_id      TEXT,
            revision       INTEGER,
            correlation_id TEXT NOT NULL,
            payload        TEXT NOT NULL,
            prev_hash      TEXT NOT NULL,
            hash           TEXT NOT NULL,
            PRIMARY KEY (merge_id, n)
        );
        CREATE INDEX merged_events_record ON merged_events (record_id);
        CREATE TRIGGER merged_events_fixed BEFORE UPDATE ON merged_events
            BEGIN SELECT RAISE(ABORT, 'the other copy''s record is kept as it was'); END;
        CREATE TRIGGER merged_events_kept BEFORE DELETE ON merged_events
            BEGIN SELECT RAISE(ABORT, 'the other copy''s record is kept as it was'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [PERSON_REKEY, REKEY, REPLACE_KEY, CONFIRM_KEY, DEPART] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let spec = |command_type, scope, handler| CommandSpec {
        command_type,
        scope,
        handler,
    };
    core.register(spec(PERSON_REKEY, Scope::App, person_rekey))
        .register(spec(REKEY, Scope::Project, rekey))
        .register(spec(REPLACE_KEY, Scope::Project, replace_key))
        .register(spec(CONFIRM_KEY, Scope::Project, confirm_key))
        .register(spec(DEPART, Scope::Project, depart));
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

// ---------------------------------------------------------------------------------------------
// Messages

fn parts(items: &[&str]) -> Vec<u8> {
    let mut out = Vec::new();
    for s in items {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

/// The bytes a key change is signed over (by the old key and by the new one).
#[allow(clippy::too_many_arguments)]
pub fn key_message(
    change_id: &str,
    person: &str,
    previous_key: &str,
    public_key: &str,
    at: TimestampMs,
    prev_hash: &str,
    events_before: u64,
) -> Vec<u8> {
    parts(&[
        KEY_CONTEXT,
        change_id,
        person,
        previous_key,
        public_key,
        &at.to_string(),
        prev_hash,
        &events_before.to_string(),
    ])
}

/// The bytes a lost-key replacement is signed over (by the new key only: the old one is lost).
#[allow(clippy::too_many_arguments)]
pub fn replace_message(
    replacement_id: &str,
    person: &str,
    new_person: &str,
    new_key: &str,
    at: TimestampMs,
    prev_hash: &str,
    events_before: u64,
) -> Vec<u8> {
    parts(&[
        REPLACE_CONTEXT,
        replacement_id,
        person,
        new_person,
        new_key,
        &at.to_string(),
        prev_hash,
        &events_before.to_string(),
    ])
}

// ---------------------------------------------------------------------------------------------
// This computer's keys (app database)

fn person_rekey(ctx: &mut HandlerCtx<'_>, _payload: &Value) -> Result<Value, ErrorEnvelope> {
    let me = crate::people::local_person(ctx.tx())?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "This computer has no person yet. Restart Folio.",
        )
    })?;
    if ctx.actor().person_id() != Some(me.id) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only this computer's person can make a new key.",
        ));
    }
    let old_secret: Zeroizing<String> = Zeroizing::new(
        ctx.tx()
            .query_row("SELECT secret_key FROM local_person", [], |r| r.get(0))
            .map_err(|_| read_err())?,
    );
    let mut seed = Zeroizing::new([0u8; 32]);
    getrandom::fill(seed.as_mut()).map_err(|_| {
        ctx.error(
            ErrorCode::InternalInvariant,
            "No secure random numbers are available to make a key.",
        )
    })?;
    let key = ed25519_dalek::SigningKey::from_bytes(&seed);
    let public = hex::encode(key.verifying_key().to_bytes());
    let secret = Zeroizing::new(hex::encode(seed.as_ref()));
    let now = csm::now_ms();
    // The old pair is kept aside: it signs the change in each project the next time it opens.
    ctx.tx()
        .execute(
            "INSERT OR IGNORE INTO retired_keys (public_key, secret_key, retired_at) VALUES (?1, ?2, ?3)",
            params![me.public_key, old_secret.as_str(), now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not keep the old key."))?;
    let rev = me.revision.0 + 1;
    ctx.tx()
        .execute(
            "UPDATE local_person SET public_key = ?1, secret_key = ?2, revision = ?3",
            params![public, secret.as_str(), rev as i64],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not save the new key."))?;
    ctx.emit(
        "person.key_rotated",
        Some(me.id.to_string()),
        Some(Revision(rev)),
        json!({ "person_id": me.id, "previous_key": me.public_key, "public_key": public,
                "old_fingerprint": fingerprint(&me.public_key), "new_fingerprint": fingerprint(&public) }),
    );
    let p = crate::people::local_person(ctx.tx())?.ok_or_else(read_err)?;
    serde_json::to_value(&p).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

/// True when `public_key` is one this computer's person used before (its secret is kept).
pub fn is_retired(app: &Connection, public_key: &str) -> bool {
    app.query_row(
        "SELECT EXISTS (SELECT 1 FROM retired_keys WHERE public_key = ?1)",
        [public_key],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

/// Sign with the key pair whose public key is `public_key`: this computer's current key or one
/// it used before (trusted host code only).
pub fn sign_with(app: &Connection, public_key: &str, message: &[u8]) -> Result<String, ErrorEnvelope> {
    let current: Option<String> = app
        .query_row("SELECT public_key FROM local_person", [], |r| r.get(0))
        .optional()
        .map_err(|_| read_err())?;
    if current.as_deref() == Some(public_key) {
        return crate::people::sign(app, message);
    }
    let secret: Zeroizing<String> = Zeroizing::new(
        app.query_row(
            "SELECT secret_key FROM retired_keys WHERE public_key = ?1",
            [public_key],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| read_err())?
        .ok_or_else(|| {
            ErrorEnvelope::new(
                ErrorCode::NotFoundRecord,
                "That key is not on this computer, so nothing was signed.",
                "people",
            )
        })?,
    );
    let bytes = Zeroizing::new(hex::decode(secret.as_str()).map_err(|_| read_err())?);
    let seed: Zeroizing<[u8; 32]> = Zeroizing::new(bytes.as_slice().try_into().map_err(|_| read_err())?);
    let key = ed25519_dalek::SigningKey::from_bytes(&seed);
    use ed25519_dalek::Signer;
    Ok(hex::encode(key.sign(message).to_bytes()))
}

/// Accept another person's new key on this computer (after the record's signed chain from the
/// key it knew was verified): the change is kept, then the key updated.
pub fn remember_key_change(
    app: &Connection,
    person: &str,
    old: &str,
    new: &str,
) -> Result<(), ErrorEnvelope> {
    app.execute(
        "INSERT OR IGNORE INTO known_key_changes (person_id, old_key, new_key, at) VALUES (?1, ?2, ?3, ?4)",
        params![person, old, new, csm::now_ms()],
    )
    .and_then(|_| {
        app.execute(
            "UPDATE known_people SET public_key = ?3 WHERE person_id = ?1 AND public_key = ?2",
            params![person, old, new],
        )
    })
    .map_err(|_| ErrorEnvelope::new(ErrorCode::StorageIo, "Could not remember the new key.", "people"))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// The record: events in this copy's chain and in the other copies' records kept with it

/// One event read for the group record (from the chain, or from another copy's record carried
/// whole by a combination).
#[derive(Debug, Clone)]
pub struct GroupEvent {
    pub at: TimestampMs,
    pub event_type: String,
    pub actor: String,
    pub prev_hash: String,
    pub payload: Value,
    /// The merge whose other-copy record holds it (None: this copy's chain).
    pub merge_id: Option<String>,
}

/// Events of `types` for `record_id` (or all, when None), from the chain and every carried record.
pub fn group_events(
    conn: &Connection,
    types: &[&str],
    record_id: Option<&str>,
) -> rusqlite::Result<Vec<GroupEvent>> {
    let marks = vec!["?"; types.len()].join(", ");
    let mut out = Vec::new();
    let mut sources = vec![("audit", "NULL", "seq")];
    if table_exists(conn, "merged_events") {
        sources.push(("merged_events", "merge_id", "merge_id, n"));
    }
    for (table, merge_col, order) in sources {
        let sql = format!(
            "SELECT at, event_type, actor, prev_hash, payload, {merge_col} FROM {table}
             WHERE event_type IN ({marks}) AND (?{n} IS NULL OR record_id = ?{n}) ORDER BY {order}",
            n = types.len() + 1
        );
        let mut st = conn.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = types.iter().map(|t| t as &dyn rusqlite::ToSql).collect();
        args.push(&record_id);
        let rows = st.query_map(args.as_slice(), |r| {
            Ok(GroupEvent {
                at: r.get(0)?,
                event_type: r.get(1)?,
                actor: r.get(2)?,
                prev_hash: r.get(3)?,
                payload: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
                merge_id: r.get(5)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    out.sort_by_key(|e| e.at);
    Ok(out)
}

/// One key a member held, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyStep {
    pub key: String,
    pub at: TimestampMs,
    /// The change that brought it (None: the key they joined with).
    pub change_id: Option<String>,
}

/// A member's keys as the record gives them: the key they joined with, then each new key whose
/// change is signed by the key before it and by itself. A change that does not verify is an
/// error (the record was altered), never skipped.
pub fn key_history(conn: &Connection, person: &str) -> Result<Vec<KeyStep>, String> {
    let evs = group_events(
        conn,
        &["member.joined", "member.instructor_added", "member.key_rotated"],
        Some(person),
    )
    .map_err(|e| e.to_string())?;
    // An instructor's first key is the one the owner recorded (ADR-0069).
    let Some(joined) = evs
        .iter()
        .find(|e| e.event_type == "member.joined" || e.event_type == "member.instructor_added")
    else {
        return Ok(Vec::new());
    };
    let Some(first) = joined.payload["public_key"].as_str() else {
        return Ok(Vec::new());
    };
    let mut steps = vec![KeyStep {
        key: first.to_string(),
        at: joined.at,
        change_id: None,
    }];
    let mut rotations: Vec<&GroupEvent> = evs
        .iter()
        .filter(|e| e.event_type == "member.key_rotated")
        .collect();
    let mut seen = std::collections::HashSet::new();
    rotations.retain(|e| seen.insert(e.payload["change_id"].as_str().unwrap_or("").to_string()));
    loop {
        let current = steps.last().map(|s| s.key.clone()).unwrap_or_default();
        let Some(next) = rotations
            .iter()
            .find(|e| e.payload["previous_key"].as_str() == Some(current.as_str()))
        else {
            break;
        };
        let p = &next.payload;
        let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
        let message = key_message(
            &s("change_id"),
            person,
            &current,
            &s("public_key"),
            p["at"].as_i64().unwrap_or(0),
            &s("prev_hash"),
            p["events_before"].as_u64().unwrap_or(u64::MAX),
        );
        if s("prev_hash") != next.prev_hash
            || !signature_valid(&current, &message, &s("old_signature"))
            || !signature_valid(&s("public_key"), &message, &s("new_signature"))
        {
            return Err(
                "A member's key change in this record is not signed by their earlier key (the record was changed). Nothing was changed."
                    .into(),
            );
        }
        steps.push(KeyStep {
            key: s("public_key"),
            at: next.at,
            change_id: Some(s("change_id")),
        });
        if steps.len() > 1_000 {
            break;
        }
    }
    Ok(steps)
}

/// A member's current key, as the record gives it (following signed key changes).
pub fn current_key(conn: &Connection, person: &str) -> Result<Option<String>, String> {
    Ok(key_history(conn, person)?.pop().map(|s| s.key))
}

/// A confirmed replacement: the member a person continues (for counting their work under the
/// member's name). Unconfirmed claims are not followed.
pub fn continues(conn: &Connection) -> HashMap<String, String> {
    // A recorded key break continues the member too, shown as a break everywhere (ADR-0069).
    let mut out = crate::roles::break_continues(conn);
    if !table_exists(conn, "key_replacements") {
        return out;
    }
    if let Ok(mut st) =
        conn.prepare("SELECT new_person_id, person_id FROM key_replacements WHERE confirmed_by IS NOT NULL")
    {
        if let Ok(rows) = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (n, p) in rows.flatten() {
                out.insert(n, p);
            }
        }
    }
    out
}

/// The member a person acts as: themselves, or the member they continue (confirmed).
pub fn effective(conn: &Connection, person: &str) -> String {
    continues(conn)
        .get(person)
        .cloned()
        .unwrap_or_else(|| person.to_string())
}

/// An unconfirmed claim by `person` to continue a member: (member, member's name).
pub fn unconfirmed_claim(conn: &Connection, person: &str) -> Option<(String, String)> {
    if !table_exists(conn, "key_replacements") || crate::roles::has_break(conn, person) {
        return None;
    }
    conn.query_row(
        "SELECT r.person_id, COALESCE(m.display_name, '') FROM key_replacements r
         LEFT JOIN members m ON m.person_id = r.person_id
         WHERE r.new_person_id = ?1 AND r.confirmed_by IS NULL",
        [person],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .ok()
    .flatten()
}

/// When a member left or was removed: (how, at, by person, note).
pub fn departure(conn: &Connection, person: &str) -> Option<(String, TimestampMs, String, String)> {
    if !table_exists(conn, "member_departures") {
        return None;
    }
    conn.query_row(
        "SELECT how, at, by_person, note FROM member_departures WHERE person_id = ?1",
        [person],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )
    .optional()
    .ok()
    .flatten()
}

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

/// Plain words for a departure ("Ben Okafor left the project on … (recorded by Ana Lima)").
pub fn departure_words(conn: &Connection, person: &str) -> Option<String> {
    let (how, at, by, note) = departure(conn, person)?;
    let who = name(conn, person);
    let when = crate::provreport::when(at);
    let by = name(conn, &by);
    Some(format!(
        "{who} {} on {when} (recorded by {by}){}.",
        if how == "left" {
            "left the project"
        } else {
            "was removed from the project"
        },
        if note.is_empty() {
            String::new()
        } else {
            format!(": “{note}”")
        }
    ))
}

/// Every key change in the record (or those about `person`), oldest first.
pub fn key_changes(conn: &Connection, person: Option<&str>) -> Vec<KeyChangeView> {
    let mut out = Vec::new();
    let members: Vec<String> = conn
        .prepare("SELECT person_id FROM members ORDER BY joined_at")
        .and_then(|mut st| st.query_map([], |r| r.get::<_, String>(0))?.collect())
        .unwrap_or_default();
    for m in &members {
        if person.is_some_and(|p| p != m) {
            continue;
        }
        let Ok(history) = key_history(conn, m) else {
            continue;
        };
        for w in history.windows(2) {
            out.push(KeyChangeView {
                id: w[1].change_id.clone().unwrap_or_default(),
                kind: KeyChangeKind::Rotated,
                person_id: match m.parse() {
                    Ok(p) => p,
                    Err(_) => continue,
                },
                name: name(conn, m),
                new_person_id: None,
                old_fingerprint: fingerprint(&w[0].key),
                new_fingerprint: fingerprint(&w[1].key),
                at: w[1].at,
                signed_by_old_key: true,
                confirmed_by: None,
                confirmed_at: None,
            });
        }
    }
    if table_exists(conn, "key_replacements") {
        type Row = (String, String, String, String, i64, Option<String>, Option<i64>);
        let rows: Vec<Row> = conn
            .prepare(
                "SELECT id, person_id, new_person_id, new_key, at, confirmed_by, confirmed_at FROM key_replacements ORDER BY at",
            )
            .and_then(|mut st| {
                st.query_map([], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
                })?
                .collect()
            })
            .unwrap_or_default();
        for (id, p, np, key, at, by, cat) in rows {
            if person.is_some_and(|x| x != p && x != np) {
                continue;
            }
            let old = conn
                .query_row("SELECT public_key FROM members WHERE person_id = ?1", [&p], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap_or_default();
            let (Ok(pid), Ok(npid)) = (p.parse(), np.parse()) else {
                continue;
            };
            out.push(KeyChangeView {
                id,
                kind: KeyChangeKind::Replaced,
                person_id: pid,
                name: name(conn, &p),
                new_person_id: Some(npid),
                old_fingerprint: fingerprint(&old),
                new_fingerprint: fingerprint(&key),
                at,
                signed_by_old_key: false,
                confirmed_by: by.map(|b| name(conn, &b)),
                confirmed_at: cat,
            });
        }
    }
    out.sort_by_key(|k| k.at);
    out
}

// ---------------------------------------------------------------------------------------------
// Handlers (project)

fn actor_member(ctx: &HandlerCtx<'_>) -> Result<String, ErrorEnvelope> {
    let p = ctx
        .actor()
        .person_id()
        .ok_or_else(|| ctx.error(ErrorCode::AuthDenied, "Only a member can do this."))?
        .to_string();
    let is_member: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM members WHERE person_id = ?1)",
            [&p],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    if !is_member {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "You are not yet a member of this project. Nothing was changed.",
        ));
    }
    if let Some(words) = departure_words(ctx.tx(), &effective(ctx.tx(), &p)) {
        return Err(ctx.error(ErrorCode::AuthDenied, &format!("{words} Nothing was changed.")));
    }
    Ok(p)
}

fn chain_matches(ctx: &HandlerCtx<'_>, events_before: u64, prev_hash: &str) -> Result<(), ErrorEnvelope> {
    let (n, head) = chain_state(ctx.tx()).map_err(|_| read_err())?;
    if n != events_before || head != prev_hash {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The record changed while this was being signed. Try again. Nothing was changed.",
        ));
    }
    Ok(())
}

/// `member.rekey` payload. The host signs it with the old key and the new one.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RekeyPayload {
    pub change_id: String,
    pub previous_key: String,
    pub public_key: String,
    pub at: TimestampMs,
    pub prev_hash: String,
    pub events_before: u64,
    pub old_signature: String,
    pub new_signature: String,
}

fn rekey(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RekeyPayload = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The key change was incomplete."))?;
    let person = actor_member(ctx)?;
    let current = current_key(ctx.tx(), &person)
        .map_err(|e| ctx.error(ErrorCode::StorageCorrupt, &e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::ValidationPayload,
                "You are not yet a member of this project.",
            )
        })?;
    if current != p.previous_key {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Your key in this project is not the one this change starts from. Nothing was changed.",
        ));
    }
    if p.public_key == p.previous_key || p.change_id.is_empty() || p.change_id.len() > 80 {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That is not a new key."));
    }
    chain_matches(ctx, p.events_before, &p.prev_hash)?;
    let message = key_message(
        &p.change_id,
        &person,
        &p.previous_key,
        &p.public_key,
        p.at,
        &p.prev_hash,
        p.events_before,
    );
    if !signature_valid(&p.previous_key, &message, &p.old_signature)
        || !signature_valid(&p.public_key, &message, &p.new_signature)
    {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "The key change is not signed by both keys. Nothing was changed.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO member_keys (id, person_id, previous_key, public_key, at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![p.change_id, person, p.previous_key, p.public_key, p.at],
        )
        .and_then(|_| {
            ctx.tx().execute(
                "UPDATE members SET public_key = ?2 WHERE person_id = ?1",
                params![person, p.public_key],
            )
        })
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the new key."))?;
    ctx.emit(
        "member.key_rotated",
        Some(person.clone()),
        None,
        json!({
            "change_id": p.change_id, "person_id": person, "previous_key": p.previous_key,
            "public_key": p.public_key, "old_fingerprint": fingerprint(&p.previous_key),
            "new_fingerprint": fingerprint(&p.public_key), "at": p.at, "prev_hash": p.prev_hash,
            "events_before": p.events_before, "old_signature": p.old_signature, "new_signature": p.new_signature,
        }),
    );
    Ok(json!({ "change_id": p.change_id, "fingerprint": fingerprint(&p.public_key) }))
}

/// `member.replace_key` payload. Signed with the new key (this computer's person's).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ReplacePayload {
    pub replacement_id: String,
    pub person_id: String,
    pub at: TimestampMs,
    pub prev_hash: String,
    pub events_before: u64,
    pub signature: String,
}

fn replace_key(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ReplacePayload = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "The key replacement was incomplete.",
        )
    })?;
    let me = actor_member(ctx)?;
    if p.person_id == me {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Choose the member whose key was lost (not yourself on this computer).",
        ));
    }
    if crate::roles::is_instructor(ctx.tx(), &me) || crate::roles::is_instructor(ctx.tx(), &p.person_id) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "An instructor confirms keys; a key is not carried between an instructor and a student. Nothing was changed.",
        ));
    }
    let old_member: Option<String> = ctx
        .tx()
        .query_row(
            "SELECT person_id FROM members WHERE person_id = ?1",
            [&p.person_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|_| read_err())?;
    if old_member.is_none() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That person is not a member of this project.",
        ));
    }
    if let Some(words) = departure_words(ctx.tx(), &p.person_id) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            &format!("{words} Nothing was changed."),
        ));
    }
    let taken: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM key_replacements WHERE new_person_id = ?1 OR new_person_id = ?2)",
            params![me, p.person_id],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    if taken {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "A key replacement is already recorded for you or for that member. Nothing was changed.",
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
    if p.replacement_id.is_empty() || p.replacement_id.len() > 80 {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "The key replacement was incomplete.",
        ));
    }
    chain_matches(ctx, p.events_before, &p.prev_hash)?;
    let message = replace_message(
        &p.replacement_id,
        &p.person_id,
        &me,
        &new_key,
        p.at,
        &p.prev_hash,
        p.events_before,
    );
    if !signature_valid(&new_key, &message, &p.signature) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "The replacement is not signed with your key. Nothing was changed.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO key_replacements (id, person_id, new_person_id, new_key, at, signature) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![p.replacement_id, p.person_id, me, new_key, p.at, p.signature],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the key replacement."))?;
    let old_key: String = ctx
        .tx()
        .query_row(
            "SELECT public_key FROM members WHERE person_id = ?1",
            [&p.person_id],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    ctx.emit(
        "member.key_replaced",
        Some(p.replacement_id.clone()),
        None,
        json!({
            "replacement_id": p.replacement_id, "person_id": p.person_id, "new_person_id": me,
            "new_key": new_key, "old_fingerprint": fingerprint(&old_key), "new_fingerprint": fingerprint(&new_key),
            "signed_by_old_key": false, "at": p.at, "prev_hash": p.prev_hash, "events_before": p.events_before,
            "signature": p.signature,
        }),
    );
    Ok(json!({ "replacement_id": p.replacement_id, "confirmed": false }))
}

fn confirm_key(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let me = actor_member(ctx)?;
    let id = payload["replacement_id"]
        .as_str()
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Which key change?"))?
        .to_string();
    let row: Option<(String, String, String, Option<String>)> = ctx
        .tx()
        .query_row(
            "SELECT person_id, new_person_id, new_key, confirmed_by FROM key_replacements WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(|_| read_err())?;
    let Some((person, new_person, new_key, by)) = row else {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That key change is not in this project.",
        ));
    };
    if by.is_some() {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That key change is already confirmed.",
        ));
    }
    let mine = effective(ctx.tx(), &me);
    if me == new_person || mine == person {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Another member confirms a replaced key, after comparing its fingerprint with the person in person.",
        ));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "UPDATE key_replacements SET confirmed_by = ?2, confirmed_at = ?3 WHERE id = ?1",
            params![id, me, now],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record the confirmation."))?;
    ctx.emit(
        "member.key_confirmed",
        Some(id.clone()),
        None,
        json!({ "replacement_id": id, "person_id": person, "new_person_id": new_person,
                "new_fingerprint": fingerprint(&new_key), "confirmed_by": me, "compared": "in_person" }),
    );
    Ok(json!({ "replacement_id": id, "confirmed": true }))
}

fn depart(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let me = actor_member(ctx)?;
    let owner = crate::people::owner(ctx.tx())
        .map_err(|_| read_err())?
        .map(|o| o.to_string());
    if owner.as_deref() != Some(effective(ctx.tx(), &me).as_str()) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "Only the project's owner records that a member left. Nothing was changed.",
        ));
    }
    let person = payload["person_id"]
        .as_str()
        .ok_or_else(|| ctx.error(ErrorCode::ValidationPayload, "Which member?"))?
        .to_string();
    let how = payload["how"].as_str().unwrap_or("");
    if !matches!(how, "left" | "removed") {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Say whether they left or were removed.",
        ));
    }
    let note = payload["note"].as_str().unwrap_or("").trim().to_string();
    if note.chars().count() > NOTE_MAX {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Keep the note under 2,000 characters.",
        ));
    }
    if owner.as_deref() == Some(person.as_str()) || effective(ctx.tx(), &person) == me || person == me {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "The owner stays in the project. Nothing was changed.",
        ));
    }
    let is_member: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM members WHERE person_id = ?1)",
            [&person],
            |r| r.get(0),
        )
        .map_err(|_| read_err())?;
    if !is_member {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That person is not a member of this project.",
        ));
    }
    if departure(ctx.tx(), &person).is_some() {
        return Err(ctx.error(ErrorCode::ValidationPayload, "That is already recorded."));
    }
    let now = csm::now_ms();
    ctx.tx()
        .execute(
            "INSERT INTO member_departures (person_id, how, at, by_person, note) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![person, how, now, me, note],
        )
        .map_err(|_| ctx.error(ErrorCode::StorageIo, "Could not record it."))?;
    let display = clean_name(&name(ctx.tx(), &person)).unwrap_or_default();
    ctx.emit(
        "member.departed",
        Some(person.clone()),
        None,
        json!({ "person_id": person, "how": how, "note": note, "by": me, "display_name": display }),
    );
    Ok(json!({ "person_id": person, "how": how }))
}

/// A new id for a key change.
pub fn new_change_id() -> String {
    Id::<kinds::KeyChange>::new().to_string()
}

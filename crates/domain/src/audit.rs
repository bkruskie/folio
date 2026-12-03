//! `audit` domain module (T2.4): an append-only record of everything that changed.
//!
//! The command pipeline appends one row per committed event, in the same transaction, so no
//! handler can change state without leaving a trace. The table refuses updates and deletes at the
//! database level (triggers), so no code path can rewrite history. This module only reads.
//!
//! The log is also **tamper-evident** outside Folio: each row carries the SHA-256 of the row
//! before it and of its own content, a hash chain. Editing, removing or reordering any row with
//! an outside tool breaks the chain from that row on, and [`verify_chain`] says where.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use csm::{ActivityEntry, Actor, ErrorCode, ErrorEnvelope, Revision, TimestampMs};
use storage::Migration;

const SQL: &str = "
    CREATE TABLE audit (
        seq            INTEGER PRIMARY KEY AUTOINCREMENT,
        at             INTEGER NOT NULL,
        actor          TEXT NOT NULL,
        command_type   TEXT NOT NULL,
        event_type     TEXT NOT NULL,
        record_id      TEXT,
        revision       INTEGER,
        correlation_id TEXT NOT NULL,
        payload        TEXT NOT NULL,
        prev_hash      TEXT NOT NULL,
        hash           TEXT NOT NULL UNIQUE
    );
    CREATE INDEX audit_at ON audit (at);
    CREATE TRIGGER audit_no_update BEFORE UPDATE ON audit
        BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
    CREATE TRIGGER audit_no_delete BEFORE DELETE ON audit
        BEGIN SELECT RAISE(ABORT, 'audit is append-only'); END;
";

/// The audit table. Its version differs per database (app vs project), its content does not.
pub const fn migration(version: u32) -> Migration {
    Migration {
        version,
        name: "audit",
        sql: SQL,
    }
}

/// Append one audit row for an event (used by trusted core code that changes records outside the
/// command pipeline, such as the task scheduler). Call inside the transaction that made the change.
///
/// Called outside a transaction, the row is still appended under the write lock: reading the
/// last hash and inserting the row that links to it must not be split, or another connection's
/// row can slip in between and two rows end up linking to the same predecessor (a broken chain
/// that was never tampered with).
pub fn append(conn: &Connection, command_type: &str, ev: &csm::EventEnvelope) -> rusqlite::Result<()> {
    if conn.is_autocommit() {
        conn.execute_batch("BEGIN IMMEDIATE")?;
        return match append_linked(conn, command_type, ev) {
            Ok(()) => conn.execute_batch("COMMIT"),
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                Err(e)
            }
        };
    }
    append_linked(conn, command_type, ev)
}

fn append_linked(conn: &Connection, command_type: &str, ev: &csm::EventEnvelope) -> rusqlite::Result<()> {
    let actor =
        serde_json::to_string(&ev.actor).map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let prev: String = conn
        .query_row("SELECT hash FROM audit ORDER BY seq DESC LIMIT 1", [], |r| {
            r.get(0)
        })
        .optional()?
        .unwrap_or_else(|| GENESIS.to_string());
    let revision = ev.revision.map(|r| r.0 as i64);
    let payload = ev.payload.to_string();
    let hash = row_hash(
        &prev,
        &RowContent {
            at: ev.occurred_at,
            actor: &actor,
            command_type,
            event_type: &ev.event_type,
            record_id: ev.record_id.as_deref(),
            revision,
            correlation_id: &ev.correlation_id,
            payload: &payload,
        },
    );
    conn.execute(
        "INSERT INTO audit (at, actor, command_type, event_type, record_id, revision, correlation_id, payload, prev_hash, hash)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            ev.occurred_at,
            actor,
            command_type,
            ev.event_type,
            ev.record_id,
            revision,
            ev.correlation_id,
            payload,
            prev,
            hash
        ],
    )?;
    Ok(())
}

/// The `prev_hash` of the first row.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

struct RowContent<'a> {
    at: i64,
    actor: &'a str,
    command_type: &'a str,
    event_type: &'a str,
    record_id: Option<&'a str>,
    revision: Option<i64>,
    correlation_id: &'a str,
    payload: &'a str,
}

/// SHA-256 over the previous hash and every field, each length-prefixed so no two different
/// rows can produce the same input.
fn row_hash(prev: &str, r: &RowContent<'_>) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    let mut part = |s: &str| {
        h.update((s.len() as u64).to_le_bytes());
        h.update(s.as_bytes());
    };
    part(prev);
    part(&r.at.to_string());
    part(r.actor);
    part(r.command_type);
    part(r.event_type);
    part(r.record_id.unwrap_or("\u{0}none"));
    part(&r.revision.map_or("\u{0}none".to_string(), |v| v.to_string()));
    part(r.correlation_id);
    part(r.payload);
    hex::encode(h.finalize())
}

/// One audit row as stored, for records carried whole from another copy (ADR-0060).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StoredRow {
    pub seq: i64,
    pub at: i64,
    pub actor: String,
    pub command_type: String,
    pub event_type: String,
    pub record_id: Option<String>,
    pub revision: Option<i64>,
    pub correlation_id: String,
    pub payload: String,
    pub prev_hash: String,
    pub hash: String,
}

impl StoredRow {
    /// The hash this row's content gives after `prev` (as the chain computes it).
    pub fn expected_hash(&self, prev: &str) -> String {
        row_hash(
            prev,
            &RowContent {
                at: self.at,
                actor: &self.actor,
                command_type: &self.command_type,
                event_type: &self.event_type,
                record_id: self.record_id.as_deref(),
                revision: self.revision,
                correlation_id: &self.correlation_id,
                payload: &self.payload,
            },
        )
    }
}

/// The audit rows after the first `skip`, in order.
pub fn rows_after(conn: &Connection, skip: u64) -> rusqlite::Result<Vec<StoredRow>> {
    let mut st = conn.prepare(
        "SELECT seq, at, actor, command_type, event_type, record_id, revision, correlation_id, payload, prev_hash, hash
         FROM audit ORDER BY seq LIMIT -1 OFFSET ?1",
    )?;
    let rows = st.query_map([skip as i64], |r| {
        Ok(StoredRow {
            seq: r.get(0)?,
            at: r.get(1)?,
            actor: r.get(2)?,
            command_type: r.get(3)?,
            event_type: r.get(4)?,
            record_id: r.get(5)?,
            revision: r.get(6)?,
            correlation_id: r.get(7)?,
            payload: r.get(8)?,
            prev_hash: r.get(9)?,
            hash: r.get(10)?,
        })
    })?;
    rows.collect()
}

/// True when `rows` link one after another from `from` (each `prev_hash` is the hash before it
/// and each `hash` is what its content gives): the last row's hash is then the chain's head.
pub fn rows_link(from: &str, rows: &[StoredRow]) -> bool {
    let mut prev = from.to_string();
    for r in rows {
        if r.prev_hash != prev || r.expected_hash(&prev) != r.hash {
            return false;
        }
        prev = r.hash.clone();
    }
    true
}

/// Where the chain is intact, and the first row where it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChainCheck {
    /// Rows checked.
    pub rows: u64,
    /// The hash of the last row (the log's fingerprint), or [`GENESIS`] for an empty log.
    pub head: String,
    /// The first row whose link or content does not match, if any.
    pub broken_at: Option<i64>,
}

/// Recompute the whole chain. Read-only; safe on any database with an audit table.
pub fn verify_chain(conn: &Connection) -> rusqlite::Result<ChainCheck> {
    let mut st = conn.prepare(
        "SELECT seq, at, actor, command_type, event_type, record_id, revision, correlation_id, payload, prev_hash, hash
         FROM audit ORDER BY seq",
    )?;
    let mut rows = st.query([])?;
    let mut prev = GENESIS.to_string();
    let mut n = 0u64;
    while let Some(r) = rows.next()? {
        n += 1;
        let seq: i64 = r.get(0)?;
        let (actor, command_type, event_type): (String, String, String) = (r.get(2)?, r.get(3)?, r.get(4)?);
        let record_id: Option<String> = r.get(5)?;
        let (correlation_id, payload, stored_prev, stored): (String, String, String, String) =
            (r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?);
        let expect = row_hash(
            &prev,
            &RowContent {
                at: r.get(1)?,
                actor: &actor,
                command_type: &command_type,
                event_type: &event_type,
                record_id: record_id.as_deref(),
                revision: r.get(6)?,
                correlation_id: &correlation_id,
                payload: &payload,
            },
        );
        if stored_prev != prev || stored != expect {
            return Ok(ChainCheck {
                rows: n,
                head: prev,
                broken_at: Some(seq),
            });
        }
        prev = stored;
    }
    Ok(ChainCheck {
        rows: n,
        head: prev,
        broken_at: None,
    })
}

/// Where an earlier fingerprint lies in today's record.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Anchor {
    /// The fingerprint is the hash of this event (1-based count), and the chain verifies up to
    /// and including it: everything up to it is exactly the record that had that fingerprint.
    pub found_at: Option<u64>,
    /// Events in the record today.
    pub events: u64,
    /// The first altered row, if the chain breaks (before or after the anchor).
    pub broken_at: Option<i64>,
}

/// Does today's record contain an earlier fingerprint (a hash written down outside the student's
/// computer: a checkpoint handed in, an instructor's note)? A record rebuilt from scratch, or
/// changed anywhere before that point, cannot contain it, because every hash covers every row
/// before it. Rows after it may be new; they are checked by the chain as usual.
pub fn find_anchor(conn: &Connection, fingerprint: &str) -> rusqlite::Result<Anchor> {
    let want = fingerprint.trim().to_ascii_lowercase();
    let check = verify_chain(conn)?;
    let mut found_at = None;
    if want.len() == 64 && want.bytes().all(|b| b.is_ascii_hexdigit()) {
        let mut st = conn.prepare("SELECT seq, hash FROM audit ORDER BY seq")?;
        let mut rows = st.query([])?;
        let mut n = 0u64;
        while let Some(r) = rows.next()? {
            n += 1;
            let seq: i64 = r.get(0)?;
            if check.broken_at.is_some_and(|b| seq >= b) {
                break;
            }
            if r.get::<_, String>(1)? == want {
                found_at = Some(n);
                break;
            }
        }
    }
    Ok(Anchor {
        found_at,
        events: check.rows,
        broken_at: check.broken_at,
    })
}

/// Entries after log position `seq` (exclusive), oldest first, at most `limit`.
pub fn after_seq(conn: &Connection, seq: i64, limit: u32) -> Result<Vec<ActivityEntry>, ErrorEnvelope> {
    query(conn, "seq > ?1", seq, limit)
}

/// Entries after `since` (exclusive), oldest first, at most `limit`.
/// Used for "since you last opened this project".
pub fn since(conn: &Connection, since: TimestampMs, limit: u32) -> Result<Vec<ActivityEntry>, ErrorEnvelope> {
    query(conn, "at > ?1", since, limit)
}

fn query(
    conn: &Connection,
    condition: &str,
    value: i64,
    limit: u32,
) -> Result<Vec<ActivityEntry>, ErrorEnvelope> {
    let read_err = |_| {
        ErrorEnvelope::new(
            ErrorCode::StorageIo,
            "Could not read the activity history.",
            "audit",
        )
    };
    let mut st = conn
        .prepare(&format!(
            "SELECT seq, at, actor, command_type, event_type, record_id, revision, payload
             FROM audit WHERE {condition} ORDER BY seq LIMIT ?2"
        ))
        .map_err(read_err)?;
    let rows = st
        .query_map(params![value, limit], |r| {
            let actor: String = r.get(2)?;
            let payload: String = r.get(7)?;
            let revision: Option<i64> = r.get(6)?;
            Ok(AuditRow {
                seq: r.get(0)?,
                at: r.get(1)?,
                actor,
                command_type: r.get(3)?,
                event_type: r.get(4)?,
                record_id: r.get(5)?,
                revision: revision.map(|v| Revision(v as u64)),
                payload,
            })
        })
        .map_err(read_err)?;
    let raw = rows.collect::<Result<Vec<_>, _>>().map_err(read_err)?;
    raw.into_iter()
        .map(|a| {
            // A row that no longer parses is reported, never silently skipped: the log is evidence.
            let actor: Actor = serde_json::from_str(&a.actor).map_err(|_| corrupt())?;
            let payload: Value = serde_json::from_str(&a.payload).map_err(|_| corrupt())?;
            Ok(ActivityEntry {
                seq: a.seq,
                at: a.at,
                actor,
                command_type: a.command_type,
                event_type: a.event_type,
                record_id: a.record_id,
                revision: a.revision,
                payload,
            })
        })
        .collect()
}

fn corrupt() -> ErrorEnvelope {
    ErrorEnvelope::new(
        ErrorCode::StorageCorrupt,
        "An activity record could not be read.",
        "audit",
    )
}

struct AuditRow {
    seq: i64,
    at: TimestampMs,
    actor: String,
    command_type: String,
    event_type: String,
    record_id: Option<String>,
    revision: Option<Revision>,
    payload: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use csm::{Actor, EventEnvelope, Id};

    fn event(n: usize) -> EventEnvelope {
        EventEnvelope {
            event_id: Id::new(),
            event_type: "test.appended".into(),
            schema_version: 1,
            occurred_at: csm::now_ms(),
            project_id: None,
            record_id: Some(format!("r{n}")),
            revision: None,
            actor: Actor::System,
            correlation_id: "c".into(),
            causation_id: None,
            payload: serde_json::json!({ "n": n }),
        }
    }

    fn open(path: &std::path::Path) -> Connection {
        let c = Connection::open(path).expect("open");
        c.pragma_update(None, "journal_mode", "WAL").expect("wal");
        c.busy_timeout(std::time::Duration::from_secs(10)).expect("busy");
        c
    }

    /// A background job appending outside a transaction while the pipeline appends inside its
    /// own (two connections, as with extraction during an import) keeps one unbroken chain.
    #[test]
    fn appends_outside_a_transaction_racing_appends_inside_one_keep_the_chain_whole() {
        let d = tempfile::tempdir().expect("tmp");
        let path = d.path().join("p.sqlite");
        open(&path).execute_batch(SQL).expect("schema");
        std::thread::scope(|s| {
            s.spawn(|| {
                let c = open(&path);
                for n in 0..150 {
                    append(&c, "assets", &event(n)).expect("autocommit append");
                }
            });
            s.spawn(|| {
                let mut c = open(&path);
                for n in 0..150 {
                    let tx = c
                        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                        .expect("tx");
                    append(&tx, "pipeline", &event(1000 + n)).expect("tx append");
                    tx.commit().expect("commit");
                }
            });
        });
        let check = verify_chain(&open(&path)).expect("verify");
        assert_eq!(check.rows, 300);
        assert_eq!(
            check.broken_at, None,
            "no two rows may link to the same predecessor"
        );
    }
}

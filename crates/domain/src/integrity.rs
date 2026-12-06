//! Does the project's data agree with its record? (security audit, 2026-12)
//!
//! The hash chain (ADR-0024) proves the **audit rows** were not edited, removed or reordered.
//! But what an instructor reads — the AI usage statement, the paper, where each passage came
//! from — is built from the project's own tables. Someone editing the SQLite file with an
//! outside tool could delete an AI session row, change a passage's declared origin from
//! "AI inserted" to "typed", or swap the paper's text, without touching a single audit row: the
//! chain would still say "intact". This module closes that gap for the facts that matter most,
//! by comparing them with what the chain recorded when they happened:
//!
//! * **structure**: the database holds exactly the tables, indexes and triggers Folio's own
//!   migrations make at its version (a dropped "never changed" trigger, an added trigger or a
//!   table swapped for a view is named);
//! * **AI sessions**: each row has its `ai.session.started` event with the same model and mode,
//!   and each started session still has its row; a deletion is marked only with its event;
//! * **AI answers**: each answer has its `ai.exchange.recorded` event (same session, same token
//!   counts) and the reverse; an answer's text is empty only in a deleted session;
//! * **passage history**: every row of `segment_history` matches its `segment.*` event — the
//!   same change, the same declared origins (typed, pasted, AI inserted …) and the same words;
//! * **the paper itself**: each paper's stored text has the SHA-256 its last save recorded
//!   (saves recorded before this check carry no hash: counted as not covered, never guessed);
//! * **code runs, captures, evidence**: each row has its event, and each recorded run and
//!   capture still has its row.
//!
//! **What this cannot do (stated, not claimed away):** a person with the file and enough care can
//! rebuild the whole record from scratch — tables and a fresh, internally consistent chain —
//! because there is no secret on the student's own computer that Folio could sign with (a key
//! Folio can read, the student can read). Offline, the only defence against that is an
//! **anchor**: a fingerprint written down outside the student's control at an earlier time (a
//! checkpoint submitted to the course, an instructor's note, a package handed in earlier).
//! [`crate::audit::find_anchor`] checks that today's record still contains that earlier
//! fingerprint, unchanged, so everything up to it is the record that existed then.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use storage::Migration;

/// Problems listed at most (the count is always exact).
const MAX_LISTED: usize = 50;

/// One way the data differs from the record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    /// `structure`, `ai_sessions`, `ai_answers`, `passages`, `paper`, `code_runs`, `captures`,
    /// `evidence`.
    pub area: &'static str,
    pub record_id: Option<String>,
    /// In plain words.
    pub detail: String,
}

/// The result of comparing the project's data with its record.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Consistency {
    /// Rows compared with their events.
    pub compared: u64,
    /// How many problems were found (all of them, even beyond those listed).
    pub problem_count: u64,
    /// The first problems found.
    pub problems: Vec<Problem>,
    /// Papers whose last save was recorded before saves carried the text's hash.
    pub papers_not_covered: u64,
}

impl Consistency {
    pub fn agrees(&self) -> bool {
        self.problem_count == 0
    }

    fn add(&mut self, area: &'static str, record_id: Option<&str>, detail: String) {
        self.problem_count += 1;
        if self.problems.len() < MAX_LISTED {
            self.problems.push(Problem {
                area,
                record_id: record_id.map(str::to_string),
                detail,
            });
        }
    }

    /// One sentence for reports.
    pub fn sentence(&self) -> String {
        if self.agrees() {
            let mut s = format!(
                "The project's data agrees with the record ({} rows compared: AI sessions and answers, passage history and origins, the paper's text, code runs, captures, evidence, and the database's structure).",
                self.compared
            );
            if self.papers_not_covered > 0 {
                s.push_str(&format!(
                    " {} paper(s) were last saved before saves recorded the text's fingerprint; their text is not covered by this check.",
                    self.papers_not_covered
                ));
            }
            s
        } else {
            let first: Vec<String> = self.problems.iter().take(3).map(|p| p.detail.clone()).collect();
            format!(
                "The project's data does not agree with its record in {} place(s), so it was changed outside Folio; figures drawn from it cannot be relied on. First: {}",
                self.problem_count,
                first.join(" ")
            )
        }
    }
}

/// The SHA-256 Folio records for a paper's stored text (`documents.body`, exactly as stored).
pub fn body_sha256(body_text: &str) -> String {
    hex::encode(Sha256::digest(body_text.as_bytes()))
}

/// Compare the project's data with its record. `migrations` is the project's migration list
/// (`crate::migrations::PROJECT`); the structure is compared at the database's own version.
pub fn check(conn: &Connection, migrations: &[Migration]) -> rusqlite::Result<Consistency> {
    let mut out = Consistency::default();
    structure(conn, migrations, &mut out)?;
    let events = Events::read(conn)?;
    if table(conn, "ai_sessions")? {
        ai_sessions(conn, &events, &mut out)?;
    }
    if table(conn, "ai_messages")? {
        ai_answers(conn, &events, &mut out)?;
    }
    if table(conn, "segment_history")? {
        passages(conn, &events, &mut out)?;
    }
    if table(conn, "documents")? {
        papers(conn, &events, &mut out)?;
    }
    if table(conn, "code_runs")? {
        both_ways(
            conn,
            &events,
            "code_runs",
            &["code.run.recorded", "proof.check.recorded"],
            &mut out,
        )?;
    }
    if table(conn, "captures")? {
        both_ways(conn, &events, "captures", &["capture.recorded"], &mut out)?;
    }
    if table(conn, "evidence")? {
        let mut st = conn.prepare("SELECT id FROM evidence ORDER BY rowid")?;
        let ids = st.query_map([], |r| r.get::<_, String>(0))?;
        for id in ids {
            let id = id?;
            out.compared += 1;
            if !events.any_for.contains(&id) {
                out.add(
                    "evidence",
                    Some(&id),
                    format!("Evidence {id} is in the project but no event in the record made it."),
                );
            }
        }
    }
    Ok(out)
}

fn table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
}

/// Every schema object but SQLite's own, as (type, name) → SQL.
fn schema_of(conn: &Connection) -> rusqlite::Result<BTreeMap<(String, String), Option<String>>> {
    let mut st = conn.prepare(
        "SELECT type, name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name",
    )?;
    let rows = st.query_map([], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?)))?;
    rows.collect()
}

/// Only the structure: tables, indexes, triggers and views that Folio's migrations do not make at
/// the database's version, or that differ or are missing. Used before a `.folio` package's
/// database is opened for writing (a trigger planted in someone else's project would otherwise
/// run on Folio's own writes).
pub fn structure_problems(conn: &Connection, migrations: &[Migration]) -> rusqlite::Result<Vec<Problem>> {
    let mut out = Consistency::default();
    structure(conn, migrations, &mut out)?;
    Ok(out.problems)
}

fn structure(conn: &Connection, migrations: &[Migration], out: &mut Consistency) -> rusqlite::Result<()> {
    let version: Option<u32> = conn
        .query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get(0))
        .optional()?
        .flatten();
    let Some(version) = version else {
        out.add(
            "structure",
            None,
            "The database has no migration history, so its structure cannot be compared.".into(),
        );
        return Ok(());
    };
    let Some(upto) = migrations.get(..version as usize) else {
        out.add(
            "structure",
            None,
            format!("The database says it is at version {version}, newer than this Folio knows."),
        );
        return Ok(());
    };
    // The migrations that were applied must be Folio's own (their checksums are recorded).
    let fresh = storage::Database::open_in_memory(upto).map_err(|e| {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(e.to_string())))
    })?;
    let expected = schema_of(fresh.conn())?;
    let actual = schema_of(conn)?;
    for ((ty, name), sql) in &expected {
        out.compared += 1;
        match actual.get(&(ty.clone(), name.clone())) {
            None => out.add(
                "structure",
                Some(name),
                format!("The {ty} {name} that Folio makes is missing from the database."),
            ),
            Some(s) if s != sql => out.add(
                "structure",
                Some(name),
                format!("The {ty} {name} was changed outside Folio."),
            ),
            Some(_) => {}
        }
    }
    for (ty, name) in actual.keys() {
        if !expected.contains_key(&(ty.clone(), name.clone())) {
            out.add(
                "structure",
                Some(name),
                format!("The database has a {ty} named {name} that Folio does not make."),
            );
        }
    }
    Ok(())
}

/// (event_type, record_id) → (revision, payload) of each such event, in order.
type ByType = HashMap<(String, String), Vec<(Option<i64>, Value)>>;

/// The record's events, indexed the ways the checks need.
struct Events {
    /// (event_type, record_id) → payloads, in order.
    by_type: ByType,
    /// Every record id the record mentions.
    any_for: HashSet<String>,
    /// `ai.exchange.recorded` by answer id: (session id, payload).
    exchanges: HashMap<String, (String, Value)>,
}

impl Events {
    fn read(conn: &Connection) -> rusqlite::Result<Self> {
        let mut by_type: ByType = HashMap::new();
        let mut any_for = HashSet::new();
        let mut exchanges = HashMap::new();
        let mut st =
            conn.prepare("SELECT event_type, record_id, revision, payload FROM audit ORDER BY seq")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let ty: String = r.get(0)?;
            let Some(id) = r.get::<_, Option<String>>(1)? else {
                continue;
            };
            let rev: Option<i64> = r.get(2)?;
            let payload: Value = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Value::Null);
            if ty == "ai.exchange.recorded" {
                if let Some(m) = payload["message_id"].as_str() {
                    exchanges.insert(m.to_string(), (id.clone(), payload.clone()));
                }
            }
            any_for.insert(id.clone());
            by_type.entry((ty, id)).or_default().push((rev, payload));
        }
        // Another copy's events kept whole when two copies were combined (ADR-0060) made the rows
        // that came with it; their papers and passages are this copy's combined version instead.
        let merged: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'merged_events')",
            [],
            |r| r.get(0),
        )?;
        if merged {
            let mut st = conn.prepare(
                "SELECT event_type, record_id, revision, payload FROM merged_events
                 WHERE event_type NOT LIKE 'segment.%' AND event_type NOT LIKE 'document.%' ORDER BY merge_id, n",
            )?;
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                let ty: String = r.get(0)?;
                let Some(id) = r.get::<_, Option<String>>(1)? else {
                    continue;
                };
                let rev: Option<i64> = r.get(2)?;
                let payload: Value = serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Value::Null);
                // AI answers of the other copy came in with its sessions (ADR-0079).
                if ty == "ai.exchange.recorded" {
                    if let Some(m) = payload["message_id"].as_str() {
                        exchanges
                            .entry(m.to_string())
                            .or_insert_with(|| (id.clone(), payload.clone()));
                    }
                }
                any_for.insert(id.clone());
                by_type.entry((ty, id)).or_default().push((rev, payload));
            }
        }
        Ok(Self {
            by_type,
            any_for,
            exchanges,
        })
    }

    fn of(&self, ty: &str, id: &str) -> &[(Option<i64>, Value)] {
        self.by_type
            .get(&(ty.to_string(), id.to_string()))
            .map_or(&[], Vec::as_slice)
    }

    fn ids_of<'a>(&'a self, ty: &'a str) -> impl Iterator<Item = &'a String> + 'a {
        self.by_type
            .keys()
            .filter(move |(t, _)| t == ty)
            .map(|(_, id)| id)
    }
}

fn ai_sessions(conn: &Connection, ev: &Events, out: &mut Consistency) -> rusqlite::Result<()> {
    let mut st = conn.prepare("SELECT id, mode, model_name, deleted_at FROM ai_sessions ORDER BY rowid")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
        ))
    })?;
    let mut seen = HashSet::new();
    for row in rows {
        let (id, mode, model, deleted) = row?;
        out.compared += 1;
        seen.insert(id.clone());
        let Some((_, started)) = ev.of("ai.session.started", &id).first() else {
            out.add(
                "ai_sessions",
                Some(&id),
                format!("AI session {id} is in the project but the record never started it."),
            );
            continue;
        };
        if started["mode"].as_str() != Some(mode.as_str())
            || started["model"]["model"].as_str() != Some(model.as_str())
        {
            out.add(
                "ai_sessions",
                Some(&id),
                format!("AI session {id} names a different model or mode than the record."),
            );
        }
        let deleted_event = !ev.of("ai.session.deleted", &id).is_empty();
        if deleted.is_some() != deleted_event {
            out.add(
                "ai_sessions",
                Some(&id),
                format!("AI session {id} is marked deleted differently from the record."),
            );
        }
    }
    for id in ev.ids_of("ai.session.started") {
        if !seen.contains(id) {
            out.add(
                "ai_sessions",
                Some(id),
                format!("AI session {id} is in the record but its row was removed from the project."),
            );
        }
    }
    Ok(())
}

fn ai_answers(conn: &Connection, ev: &Events, out: &mut Consistency) -> rusqlite::Result<()> {
    let deleted: HashSet<String> = if table(conn, "ai_sessions")? {
        let mut st = conn.prepare("SELECT id FROM ai_sessions WHERE deleted_at IS NOT NULL")?;
        let rows = st.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<_, _>>()?
    } else {
        HashSet::new()
    };
    let mut st = conn.prepare(
        "SELECT id, session_id, role, content IS NULL, prompt_tokens, completion_tokens
         FROM ai_messages ORDER BY rowid",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, bool>(3)?,
            r.get::<_, Option<i64>>(4)?,
            r.get::<_, Option<i64>>(5)?,
        ))
    })?;
    let mut answers = HashSet::new();
    for row in rows {
        let (id, session, role, empty, prompt, completion) = row?;
        out.compared += 1;
        if empty && !deleted.contains(&session) {
            out.add(
                "ai_answers",
                Some(&id),
                format!("A message of AI session {session} was emptied, but the session was never deleted."),
            );
        }
        if role != "assistant" {
            continue;
        }
        answers.insert(id.clone());
        match ev.exchanges.get(&id) {
            None => out.add(
                "ai_answers",
                Some(&id),
                format!("An AI answer in session {session} is not in the record."),
            ),
            Some((s, p)) => {
                let tokens = |v: &Value| v.as_i64();
                if s != &session
                    || tokens(&p["prompt_tokens"]) != prompt
                    || tokens(&p["completion_tokens"]) != completion
                {
                    out.add(
                        "ai_answers",
                        Some(&id),
                        format!("An AI answer in session {session} differs from the record (session or token counts)."),
                    );
                }
            }
        }
    }
    for (m, (s, _)) in &ev.exchanges {
        if !answers.contains(m) {
            out.add(
                "ai_answers",
                Some(m),
                format!("An AI answer of session {s} is in the record but was removed from the project."),
            );
        }
    }
    Ok(())
}

fn passages(conn: &Connection, ev: &Events, out: &mut Consistency) -> rusqlite::Result<()> {
    let mut st = conn
        .prepare("SELECT segment_id, revision, change, text, origins FROM segment_history ORDER BY rowid")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    let mut rows_per: HashMap<(String, String), usize> = HashMap::new();
    for row in rows {
        let (seg, rev, change, text, origins) = row?;
        out.compared += 1;
        let ty = format!("segment.{change}");
        *rows_per.entry((ty.clone(), seg.clone())).or_default() += 1;
        let origins: Value = serde_json::from_str(&origins).unwrap_or(Value::Null);
        let cut: String = text.chars().take(crate::documents::EVENT_TEXT).collect();
        let matched = ev.of(&ty, &seg).iter().any(|(r, p)| {
            *r == Some(rev) && p["origins"] == origins && p["text"].as_str() == Some(cut.as_str())
        });
        if !matched {
            out.add(
                "passages",
                Some(&seg),
                format!(
                    "Passage {seg} (version {rev}, {change}) differs from the record: its words or where they came from were changed."
                ),
            );
        }
    }
    // A passage change in the record whose row is gone.
    for ((ty, id), list) in &ev.by_type {
        if !ty.starts_with("segment.") {
            continue;
        }
        let have = rows_per.get(&(ty.clone(), id.clone())).copied().unwrap_or(0);
        if have < list.len() {
            out.add(
                "passages",
                Some(id),
                format!("A change to passage {id} is in the record but its history row was removed."),
            );
        }
    }
    Ok(())
}

fn papers(conn: &Connection, ev: &Events, out: &mut Consistency) -> rusqlite::Result<()> {
    let mut st = conn.prepare("SELECT id, body, revision FROM documents ORDER BY rowid")?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
        ))
    })?;
    for row in rows {
        let (id, body, revision) = row?;
        out.compared += 1;
        // The version events carry the paper's revision and, since this check, its hash.
        let mut newest: Option<i64> = None;
        let mut hash_at: Option<String> = None;
        for ((ty, rid), list) in &ev.by_type {
            if rid != &id || !ty.starts_with("document.") {
                continue;
            }
            for (r, p) in list {
                // Only the version events (they carry the paper's summary) say its revision.
                if p.get("summary").is_none() {
                    continue;
                }
                newest = newest.max(*r);
                if *r == Some(revision) {
                    if let Some(h) = p["body_sha256"].as_str() {
                        hash_at = Some(h.to_string());
                    }
                }
            }
        }
        match newest {
            None => out.add(
                "paper",
                Some(&id),
                format!("Paper {id} is in the project but the record never saved it."),
            ),
            Some(n) if n != revision => out.add(
                "paper",
                Some(&id),
                format!("Paper {id} is at version {revision}, but the record's last version is {n}."),
            ),
            Some(_) => match hash_at {
                Some(h) if h != body_sha256(&body) => out.add(
                    "paper",
                    Some(&id),
                    format!("The text of paper {id} is not the text its last recorded save had."),
                ),
                Some(_) => {}
                None => out.papers_not_covered += 1,
            },
        }
    }
    Ok(())
}

/// Rows of `table` (by `id`) ↔ events of `types` (by record id), in both directions.
fn both_ways(
    conn: &Connection,
    ev: &Events,
    table: &'static str,
    types: &[&str],
    out: &mut Consistency,
) -> rusqlite::Result<()> {
    let mut st = conn.prepare(&format!("SELECT id FROM {table} ORDER BY rowid"))?;
    let rows: HashSet<String> = st
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<_, _>>()?;
    let recorded: HashSet<&String> = types.iter().flat_map(|t| ev.ids_of(t)).collect();
    let mut ids: Vec<&String> = rows.iter().collect();
    ids.sort();
    for id in ids {
        out.compared += 1;
        if !recorded.contains(id) {
            out.add(
                table,
                Some(id),
                format!("{} {id} is in the project but not in the record.", noun(table)),
            );
        }
    }
    let mut gone: Vec<&&String> = recorded.iter().filter(|id| !rows.contains(**id)).collect();
    gone.sort();
    for id in gone {
        out.add(
            table,
            Some(id),
            format!(
                "{} {id} is in the record but was removed from the project.",
                noun(table)
            ),
        );
    }
    Ok(())
}

fn noun(table: &str) -> &'static str {
    match table {
        "code_runs" => "Code run",
        "captures" => "Capture",
        _ => "Row",
    }
}

// ---------------------------------------------------------------------------------------------
// Checkpoints (audit O3) and submitted files (audit O4)

/// The student hands a checkpoint to their instructor: the record's fingerprint now.
pub const CHECKPOINT: &str = "record.checkpoint";

pub fn grant(policy: &mut crate::authz::Policy) {
    policy.grant(CHECKPOINT, &[crate::authz::ActorClass::User]);
}

pub fn register(core: &mut crate::pipeline::Core) {
    core.register(crate::pipeline::CommandSpec {
        command_type: CHECKPOINT,
        scope: crate::pipeline::Scope::Project,
        handler: checkpoint,
    });
}

/// Record a checkpoint: the fingerprint of the record **as it stands before this event** (the
/// hash of its last event) and how many events that covers. Shown to the student to hand to
/// their instructor; later `record.anchor` (review mode, the instructor report) checks the
/// project still continues from it. Refused when the chain does not check out: a checkpoint of
/// an altered record would vouch for nothing. An optional note says where it went (≤ 200
/// characters, e.g. "handed in with draft 1").
fn checkpoint(
    ctx: &mut crate::pipeline::HandlerCtx<'_>,
    payload: &Value,
) -> Result<Value, csm::ErrorEnvelope> {
    use csm::ErrorCode;
    let note: String = payload["note"]
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_string();
    let chain = crate::audit::verify_chain(ctx.tx()).map_err(|_| {
        ctx.error(
            ErrorCode::StorageIo,
            "Folio could not read the record. Nothing was recorded.",
        )
    })?;
    if let Some(at) = chain.broken_at {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            &format!(
                "The record does not check out (altered at event {at}), so a checkpoint of it would vouch for nothing. Nothing was recorded."
            ),
        ));
    }
    if chain.rows == 0 {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "The record is empty: there is nothing to checkpoint yet. Nothing was recorded.",
        ));
    }
    let body = serde_json::json!({
        "fingerprint": chain.head,
        "events": chain.rows,
        "note": if note.is_empty() { Value::Null } else { Value::String(note) },
    });
    ctx.emit("record.checkpointed", None, None, body.clone());
    Ok(body)
}

/// A checkpoint the record lists (its `record.checkpointed` events).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Checkpoint {
    /// When it was made (ms since the epoch, the student's clock).
    pub at: i64,
    pub fingerprint: String,
    /// Events the fingerprint covers.
    pub events: u64,
    pub note: Option<String>,
    /// The fingerprint is still the hash of event `events` in today's record, and the chain
    /// checks out up to it. False means the record was changed or rebuilt before that point
    /// (the checkpoint event itself may have been carried over into a rebuilt record).
    pub still_in_record: bool,
}

/// Every checkpoint recorded in this project, oldest first.
pub fn checkpoints(conn: &Connection) -> rusqlite::Result<Vec<Checkpoint>> {
    let chain = crate::audit::verify_chain(conn)?;
    let mut hashes: Vec<(i64, String)> = Vec::new();
    {
        let mut st = conn.prepare("SELECT seq, hash FROM audit ORDER BY seq")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for r in rows {
            hashes.push(r?);
        }
    }
    let mut st =
        conn.prepare("SELECT at, payload FROM audit WHERE event_type = 'record.checkpointed' ORDER BY seq")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        let (at, payload) = r?;
        let v: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        let fingerprint = v["fingerprint"].as_str().unwrap_or("").to_string();
        let events = v["events"].as_u64().unwrap_or(0);
        let still_in_record = usize::try_from(events)
            .ok()
            .and_then(|n| n.checked_sub(1))
            .and_then(|i| hashes.get(i))
            .is_some_and(|(seq, h)| *h == fingerprint && chain.broken_at.is_none_or(|b| *seq < b));
        out.push(Checkpoint {
            at,
            fingerprint,
            events,
            note: v["note"].as_str().map(str::to_string),
            still_in_record,
        });
    }
    Ok(out)
}

/// A recorded export whose file has a given SHA-256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExportMatch {
    /// When it was exported (ms since the epoch, the student's clock).
    pub at: i64,
    pub document_id: String,
    /// The paper's name today (None if the paper is no longer in the project).
    pub paper: Option<String>,
    pub format: String,
    pub file_name: String,
    /// The paper's version that was exported.
    pub revision: Option<u64>,
    pub words: Option<u64>,
    /// The export's event lies before any break in the chain (when the chain is broken,
    /// later events cannot be relied on).
    pub before_any_break: bool,
}

/// What a submitted file's fingerprint says about it: every recorded export
/// (`document.exported`) with exactly these bytes, and how many exports were recorded at all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SubmittedCheck {
    pub sha256: String,
    pub matches: Vec<ExportMatch>,
    pub exports_recorded: u64,
}

/// Compare a file's SHA-256 with the exports this project recorded. Exactly equal bytes only:
/// a file opened and saved again (even unchanged in words) is a different file.
pub fn submitted_file(conn: &Connection, sha256: &str) -> rusqlite::Result<SubmittedCheck> {
    let want = sha256.trim().to_ascii_lowercase();
    let chain = crate::audit::verify_chain(conn)?;
    let mut st = conn
        .prepare("SELECT seq, at, payload FROM audit WHERE event_type = 'document.exported' ORDER BY seq")?;
    let rows = st.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?))
    })?;
    let mut matches = Vec::new();
    let mut recorded = 0u64;
    for r in rows {
        let (seq, at, payload) = r?;
        recorded += 1;
        let v: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        if want.len() != 64 || v["sha256"].as_str() != Some(want.as_str()) {
            continue;
        }
        let document_id = v["document_id"].as_str().unwrap_or("").to_string();
        let paper = document_id
            .parse()
            .ok()
            .and_then(|id| crate::documents::get(conn, id).ok().flatten())
            .map(|d| d.summary.name);
        matches.push(ExportMatch {
            at,
            document_id,
            paper,
            format: v["format"].as_str().unwrap_or("").to_string(),
            file_name: v["file_name"].as_str().unwrap_or("").to_string(),
            revision: v["revision"].as_u64(),
            words: v["words"].as_u64(),
            before_any_break: chain.broken_at.is_none_or(|b| seq < b),
        });
    }
    Ok(SubmittedCheck {
        sha256: want,
        matches,
        exports_recorded: recorded,
    })
}

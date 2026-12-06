//! Combining two copies of a group project that both changed after they parted (ADR-0060).
//!
//! Nothing is mixed silently and no record is rewritten:
//!
//! * **Both records are kept whole.** This copy's chain continues; the other copy's events since
//!   the copies parted are kept verbatim (`merged_events`) and must still link, hash by hash, from
//!   the shared event to the other copy's signed hand-off. The combination itself is one new
//!   event, `merge.recorded`, signed by the student who combined them, naming both heads, the
//!   shared base and every decision.
//! * **The paper is combined passage by passage** (top-level blocks, by segment id, three-way
//!   against the version both copies had when they parted): a passage changed on one side only is
//!   taken from that side; a passage changed on both sides (or changed on one and deleted on the
//!   other) is shown side by side and **nothing is combined until the student chose** one of the
//!   two or wrote their own words. The combined paper is saved as a new version whose passages
//!   say which copy they came from (`ChangeOrigin::Combined`).
//! * **Research items are joined by id**: rows only in the other copy are added; an item changed
//!   only in the other copy (by its record) is taken; an item changed on both sides is a decision.
//!   Only kinds Folio can join properly are taken in (sources, evidence, claims and their links,
//!   comments and replies, the learning record, members and hand-offs, work time); if the other
//!   copy changed anything else (files, AI sessions, code runs, figures, concepts…), combining is
//!   refused with a plain list, and the student can open it as a separate copy instead.
//! * **Contributions stay per person**: the other copy's events count under their own people;
//!   passages the combination took from them are not counted as the combiner's writing.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::types::ValueRef;
use rusqlite::{params_from_iter, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use csm::{
    Actor, ChangeOrigin, CombinedSide, DocumentSettings, ErrorCode, ErrorEnvelope, MergeChoice,
    MergeDecision, MergeDocument, MergeItemConflict, MergeItemCount, MergeOutcome, MergePassage,
};

use crate::audit::{rows_link, StoredRow};
use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Combine the other copy into the open project (host-only: the host reads the other copy and
/// signs). Payload: [`ApplyPayload`].
pub const APPLY: &str = "merge.apply";
const MERGE_CONTEXT: &str = "folio.merge/1";
/// Longest words a student may write for one passage while choosing.
pub const EDIT_MAX: usize = 20_000;

pub fn grant(policy: &mut Policy) {
    policy.grant(APPLY, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    core.register(CommandSpec {
        command_type: APPLY,
        scope: Scope::Project,
        handler: apply,
    });
}

// ---------------------------------------------------------------------------------------------
// What can be taken in

/// Event types from the other copy that combining takes in properly. Anything else in the other
/// copy's new events refuses the combination (named in plain words).
pub fn takes_in(event_type: &str) -> bool {
    const PREFIXES: &[&str] = &["segment.", "comment.", "member.", "handoff.", "merge."];
    if PREFIXES.iter().any(|p| event_type.starts_with(p)) {
        return true;
    }
    matches!(
        event_type,
        "document.created"
            | "document.saved"
            | "document.renamed"
            | "document.settings_changed"
            | "document.layout_changed"
            | "document.formatted"
            | "document.restored"
            | "document.archived"
            | "document.unarchived"
            | "document.passage_restored"
            | "document.combined"
            | "claim.created"
            | "claim.kind_set"
            | "claim.linked"
            | "claim.link_accepted"
            | "claim.link_rejected"
            | "claim.link_withdrawn"
            | "claim.withdrawn"
            | "source.created"
            | "source.updated"
            | "source.verified"
            | "source.marked"
            | "evidence.captured"
            | "evidence.accepted"
            | "evidence.rejected"
            | "learning.reflection_recorded"
            | "learning.position_recorded"
            | "learning.misconception_recorded"
            | "learning.self_check_recorded"
            | "work.session_started"
            | "work.session_ended"
            | "milestone.marked"
            | "recording.paused"
            | "recording.resumed"
            | "research.page_viewed"
            | "research.source_opened"
            | "research.sources_compared"
            | "project.package_written"
            | "project.exported"
            | "project.backed_up"
            | "project.opened"
            | "project.imported"
    )
}

/// Why the other copy's new events cannot be combined (None: they can).
pub fn refusal(theirs_after: &[StoredRow], from_name: &str) -> Option<String> {
    let mut not: BTreeMap<&'static str, u32> = BTreeMap::new();
    for r in theirs_after {
        if !takes_in(&r.event_type) {
            *not.entry(kind_words(&r.event_type)).or_default() += 1;
        }
    }
    if !not.is_empty() {
        let list = not
            .iter()
            .map(|(k, n)| format!("{k} ({n} recorded action{})", if *n == 1 { "" } else { "s" }))
            .collect::<Vec<_>>()
            .join(", ");
        return Some(format!(
            "{from_name}'s copy also changed things Folio cannot combine yet: {list}. Folio combines the paper, sources, evidence, claims, comments, the learning record and members; nothing else is mixed. Open it as a separate copy and carry these across by hand."
        ));
    }
    None
}

fn kind_words(event_type: &str) -> &'static str {
    let head = event_type.split('.').next().unwrap_or("");
    match head {
        "asset" | "figure" | "capture" => "files and figures",
        "ai" => "AI sessions",
        "code" | "proof" | "compute" => "code runs",
        "learning" => "concepts, questions and links in the learning record",
        "highlight" | "source_note" => "highlights and source notes",
        "writing" => "writing-check settings",
        "citation" => "citation checks",
        "assignment" => "the assignment details",
        "originality" => "originality checks",
        "source" | "evidence" | "claim" => "detected source details and suggestions",
        _ => "other project settings",
    }
}

// ---------------------------------------------------------------------------------------------
// The two sides

/// One paper as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocRow {
    pub id: String,
    pub name: String,
    pub status: String,
    /// The settings as stored (JSON text).
    pub settings: String,
    /// The body as stored (JSON text, exactly: its SHA-256 is checked against the record).
    pub body: String,
    pub revision: u64,
}

/// The other copy's papers and rows, as the host read them from the received file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Side {
    pub docs: Vec<DocRow>,
    pub rows: BTreeMap<String, Vec<Map<String, Value>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Rows joined by key; an item changed on both sides is a decision.
    Items,
    /// Rows joined by key; when both copies hold a row with the same key, this copy's is kept
    /// (measurements and records that never change once written).
    KeepOurs,
    /// Rows with a running number: joined by their content.
    Content,
    /// Comment replies: a reply with the same number but other words is added after.
    Replies,
}

struct Spec {
    table: &'static str,
    key: &'static [&'static str],
    kind: &'static str,
    mode: Mode,
    /// Columns whose values are record ids (to tell which side changed a row).
    touch: &'static [&'static str],
    /// Applied after the papers (rows that refer to a paper).
    after_docs: bool,
}

const SPECS: &[Spec] = &[
    Spec {
        table: "member_keys",
        key: &["id"],
        kind: "Key changes",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "members",
        key: &["person_id"],
        kind: "Members",
        mode: Mode::Items,
        touch: &["person_id"],
        after_docs: false,
    },
    Spec {
        table: "key_replacements",
        key: &["id"],
        kind: "Replaced keys",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: false,
    },
    Spec {
        table: "member_departures",
        key: &["person_id"],
        kind: "Members who left",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "handoffs",
        key: &["id"],
        kind: "Hand-offs",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "handoff_receipts",
        key: &["handoff_id", "person_id"],
        kind: "Hand-off receipts",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "merges",
        key: &["id"],
        kind: "Combined copies",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "merged_events",
        key: &["merge_id", "n"],
        kind: "Records of combined copies",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "sources",
        key: &["id"],
        kind: "Sources",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: false,
    },
    Spec {
        table: "source_marks",
        key: &["source_id"],
        kind: "Source marks",
        mode: Mode::Items,
        touch: &["source_id"],
        after_docs: false,
    },
    Spec {
        table: "evidence",
        key: &["id"],
        kind: "Evidence",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: false,
    },
    Spec {
        table: "claims",
        key: &["id"],
        kind: "Claims",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: false,
    },
    Spec {
        table: "claim_links",
        key: &["id"],
        kind: "Claim links",
        mode: Mode::Items,
        touch: &["id", "claim_id"],
        after_docs: false,
    },
    Spec {
        table: "learning_entries",
        key: &["id"],
        kind: "Learning record",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: false,
    },
    Spec {
        table: "milestones",
        key: &["id"],
        kind: "Milestones",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "work_sessions",
        key: &["id"],
        kind: "Work sessions",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "work_activity",
        key: &["session_id", "kind"],
        kind: "Work time",
        mode: Mode::KeepOurs,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "recording_pauses",
        key: &[],
        kind: "Recording pauses",
        mode: Mode::Content,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "research_activity",
        key: &[],
        kind: "Reading activity",
        mode: Mode::Content,
        touch: &[],
        after_docs: false,
    },
    Spec {
        table: "paper_comments",
        key: &["id"],
        kind: "Comments",
        mode: Mode::Items,
        touch: &["id"],
        after_docs: true,
    },
    Spec {
        table: "paper_comment_replies",
        key: &["comment_id", "seq"],
        kind: "Comment replies",
        mode: Mode::Replies,
        touch: &[],
        after_docs: true,
    },
    // Edits a comment's writer made (ADR-0066): kept like replies, joined by comment and order.
    Spec {
        table: "paper_comment_edits",
        key: &["comment_id", "seq"],
        kind: "Comment edits",
        mode: Mode::Replies,
        touch: &[],
        after_docs: true,
    },
];

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

fn columns(conn: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = st.query_map([], |r| r.get::<_, String>(1))?;
    cols.collect()
}

fn read_table(conn: &Connection, table: &str) -> rusqlite::Result<Vec<Map<String, Value>>> {
    if !table_exists(conn, table) {
        return Ok(Vec::new());
    }
    let cols = columns(conn, table)?;
    let list = cols
        .iter()
        .map(|c| format!("\"{c}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut st = conn.prepare(&format!("SELECT {list} FROM {table} ORDER BY rowid"))?;
    let mut rows = st.query([])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let mut m = Map::new();
        for (i, c) in cols.iter().enumerate() {
            let v = match r.get_ref(i)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Real(f) => json!(f),
                ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                ValueRef::Blob(b) => Value::String(hex::encode(b)),
            };
            m.insert(c.clone(), v);
        }
        out.push(m);
    }
    Ok(out)
}

fn read_docs(conn: &Connection) -> rusqlite::Result<Vec<DocRow>> {
    if !table_exists(conn, "documents") {
        return Ok(Vec::new());
    }
    let mut st =
        conn.prepare("SELECT id, name, status, settings, body, revision FROM documents ORDER BY rowid")?;
    let rows = st.query_map([], |r| {
        Ok(DocRow {
            id: r.get(0)?,
            name: r.get(1)?,
            status: r.get(2)?,
            settings: r.get(3)?,
            body: r.get(4)?,
            revision: r.get::<_, i64>(5)? as u64,
        })
    })?;
    rows.collect()
}

/// Read one copy's papers and the rows combining can join.
pub fn read_side(conn: &Connection) -> rusqlite::Result<Side> {
    let mut rows = BTreeMap::new();
    for s in SPECS {
        rows.insert(s.table.to_string(), read_table(conn, s.table)?);
    }
    Ok(Side {
        docs: read_docs(conn)?,
        rows,
    })
}

fn key_of(row: &Map<String, Value>, key: &[&str]) -> String {
    key.iter()
        .map(|k| match &row.get(*k) {
            Some(Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
            None => String::new(),
        })
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

fn content_key(row: &Map<String, Value>) -> String {
    let mut m = row.clone();
    m.remove("seq");
    Value::Object(m).to_string()
}

/// Record ids an event touches (its record and the ids its payload names).
fn touched(rows: &[StoredRow]) -> HashSet<String> {
    let mut out = HashSet::new();
    for r in rows {
        if let Some(id) = &r.record_id {
            out.insert(id.clone());
        }
        if let Ok(p) = serde_json::from_str::<Value>(&r.payload) {
            for k in [
                "claim_id",
                "link_id",
                "source_id",
                "comment_id",
                "evidence_id",
                "person_id",
                "id",
                "document_id",
            ] {
                if let Some(s) = p[k].as_str() {
                    out.insert(s.to_string());
                }
            }
        }
    }
    out
}

fn types_for(rows: &[StoredRow], id: &str) -> HashSet<String> {
    rows.iter()
        .filter(|r| r.record_id.as_deref() == Some(id))
        .map(|r| r.event_type.clone())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The paper, passage by passage

fn blocks(body: &Value) -> (Vec<String>, HashMap<String, Value>) {
    let list = crate::documents::top_blocks(body);
    let order = list.iter().map(|(s, _)| s.clone()).collect();
    (order, list.into_iter().collect())
}

/// Does `block` hold an inline citation or note (then the student chooses a whole side)?
fn has_atoms(node: &Value) -> bool {
    matches!(
        node["type"].as_str(),
        Some("citation" | "footnote" | "indexEntry" | "image" | "table")
    ) || node["content"]
        .as_array()
        .is_some_and(|c| c.iter().any(has_atoms))
}

fn editable(b: Option<&Value>) -> bool {
    b.is_none_or(|b| matches!(b["type"].as_str(), Some("paragraph" | "heading")) && !has_atoms(b))
}

/// One passage's three versions and what combining does with it.
#[derive(Debug, Clone)]
pub struct BlockMerge {
    pub segment_id: String,
    pub outcome: MergeOutcome,
    pub base: Option<Value>,
    pub ours: Option<Value>,
    pub theirs: Option<Value>,
}

/// One paper's combination.
#[derive(Debug, Clone)]
pub struct DocMerge {
    pub id: String,
    pub title: String,
    pub new_from_theirs: bool,
    pub theirs: Option<DocRow>,
    pub ours: Option<DocRow>,
    /// Passages in the combined order (unchanged ones included, as `None` outcome).
    pub order: Vec<(String, Option<BlockMerge>)>,
    pub name_conflict: bool,
    pub take_theirs_name: bool,
    pub settings_conflict: bool,
    pub take_theirs_settings: bool,
    pub take_theirs_status: bool,
}

fn merge_order(base: &[String], ours: &[String], theirs: &[String]) -> Vec<String> {
    let in_b: HashSet<&String> = base.iter().collect();
    let in_o: HashSet<&String> = ours.iter().collect();
    let ob: Vec<&String> = ours.iter().filter(|s| in_b.contains(s)).collect();
    let bo: Vec<&String> = base.iter().filter(|s| in_o.contains(s)).collect();
    // When this copy did not reorder what it kept, the other copy's order is followed.
    let (frame, other) = if ob == bo { (theirs, ours) } else { (ours, theirs) };
    let mut out: Vec<String> = frame.to_vec();
    let mut at_start = 0;
    for (i, s) in other.iter().enumerate() {
        if out.contains(s) {
            continue;
        }
        let pred = other[..i]
            .iter()
            .rev()
            .find_map(|p| out.iter().position(|x| x == p));
        match pred {
            Some(p) => out.insert(p + 1, s.clone()),
            None => {
                out.insert(at_start, s.clone());
                at_start += 1;
            }
        }
    }
    out
}

/// Combine one paper's blocks three ways.
pub fn merge_blocks(base: Option<&Value>, ours: &Value, theirs: &Value) -> Vec<(String, Option<BlockMerge>)> {
    let empty = json!({ "type": "doc", "content": [] });
    let (bo, bm) = blocks(base.unwrap_or(&empty));
    let (oo, om) = blocks(ours);
    let (to, tm) = blocks(theirs);
    let order = merge_order(&bo, &oo, &to);
    let mut out = Vec::new();
    for seg in order {
        let (b, o, t) = (bm.get(&seg), om.get(&seg), tm.get(&seg));
        let outcome = match (b, o, t) {
            (_, Some(o), Some(t)) if o == t => None,
            (Some(b), Some(o), Some(t)) => Some(if o == b {
                MergeOutcome::Theirs
            } else if t == b {
                MergeOutcome::Ours
            } else {
                MergeOutcome::Conflict
            }),
            (Some(b), None, Some(t)) => Some(if t == b {
                MergeOutcome::DeletedOurs
            } else {
                MergeOutcome::Conflict
            }),
            (Some(b), Some(o), None) => Some(if o == b {
                MergeOutcome::DeletedTheirs
            } else {
                MergeOutcome::Conflict
            }),
            (Some(_), None, None) | (None, None, None) => continue,
            (None, Some(_), None) => Some(MergeOutcome::AddedOurs),
            (None, None, Some(_)) => Some(MergeOutcome::AddedTheirs),
            (None, Some(_), Some(_)) => Some(MergeOutcome::Conflict),
        };
        out.push((
            seg.clone(),
            outcome.map(|outcome| BlockMerge {
                segment_id: seg,
                outcome,
                base: b.cloned(),
                ours: o.cloned(),
                theirs: t.cloned(),
            }),
        ));
    }
    out
}

/// The body of the version both copies had when they parted (`None`: the paper is newer).
fn base_body(ours: &Connection, base_events: u64, doc: &str) -> rusqlite::Result<Option<Value>> {
    if base_events == 0 {
        return Ok(None);
    }
    let rev: Option<i64> = ours
        .query_row(
            "SELECT revision FROM audit WHERE record_id = ?1 AND event_type LIKE 'document.%' AND revision IS NOT NULL
               AND seq <= (SELECT seq FROM audit ORDER BY seq LIMIT 1 OFFSET ?2)
             ORDER BY seq DESC LIMIT 1",
            rusqlite::params![doc, (base_events - 1) as i64],
            |r| r.get(0),
        )
        .ok();
    let Some(rev) = rev else {
        return Ok(None);
    };
    let Ok(id) = doc.parse() else {
        return Ok(None);
    };
    Ok(crate::documents::version(ours, id, rev as u64)?.map(|v| v.body))
}

// ---------------------------------------------------------------------------------------------
// Rows

/// What happens to one row.
#[derive(Debug, Clone)]
enum RowOp {
    Insert(&'static str, Map<String, Value>),
    Update(&'static str, Vec<(String, Value)>, Vec<(String, Value)>),
    /// Changed on both sides: (table, key columns and values, their row's differing columns).
    Decide(&'static str, String, Vec<(String, Value)>, Vec<(String, Value)>),
}

fn describe(row: &Map<String, Value>, cols: &[String]) -> String {
    cols.iter()
        .filter_map(|c| {
            let v = row.get(c)?;
            let s = match v {
                Value::String(s) => s.chars().take(160).collect::<String>(),
                Value::Null => "—".into(),
                v => v.to_string(),
            };
            Some(format!("{}: {s}", c.replace('_', " ")))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn label_of(table: &str, row: &Map<String, Value>) -> String {
    let s = |k: &str| row.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let short = |t: String| {
        let t: String = t.chars().take(80).collect();
        format!("“{t}”")
    };
    match table {
        "sources" => serde_json::from_str::<Value>(&s("fields"))
            .ok()
            .and_then(|f| f["title"].as_str().map(|t| short(t.to_string())))
            .unwrap_or_else(|| "A source".into()),
        "evidence" | "claims" | "paper_comments" | "learning_entries" => short(s("text")),
        "members" => s("display_name"),
        _ => s("id"),
    }
}

/// Everything combining two copies does, before the student's decisions.
#[derive(Debug, Clone)]
pub struct Computed {
    pub documents: Vec<DocMerge>,
    pub items: Vec<MergeItemCount>,
    pub item_conflicts: Vec<MergeItemConflict>,
    ops: Vec<(bool, RowOp)>,
}

/// Work out the combination: `ours` is this copy (its database), `theirs` the other copy's
/// papers and rows; `ours_after` / `theirs_after` the events each added since they parted.
pub fn compute(
    ours: &Connection,
    base_events: u64,
    ours_after: &[StoredRow],
    theirs: &Side,
    theirs_after: &[StoredRow],
) -> Result<Computed, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let touched_o = touched(ours_after);
    let touched_t = touched(theirs_after);
    // Papers.
    let our_docs = read_docs(ours).map_err(e)?;
    let mut documents = Vec::new();
    let mut ids: Vec<String> = our_docs.iter().map(|d| d.id.clone()).collect();
    for d in &theirs.docs {
        if !ids.contains(&d.id) {
            ids.push(d.id.clone());
        }
    }
    for id in ids {
        let o = our_docs.iter().find(|d| d.id == id).cloned();
        let t = theirs.docs.iter().find(|d| d.id == id).cloned();
        let parse = |s: &str| serde_json::from_str::<Value>(s).map_err(|e| e.to_string());
        match (&o, &t) {
            (Some(od), Some(td)) => {
                let ob = parse(&od.body)?;
                let tb = parse(&td.body)?;
                let base = base_body(ours, base_events, &id).map_err(e)?;
                let order = if ob == tb {
                    Vec::new()
                } else {
                    merge_blocks(base.as_ref(), &ob, &tb)
                };
                let tt = types_for(theirs_after, &id);
                let ot = types_for(ours_after, &id);
                let name_diff = od.name != td.name;
                let (t_ren, o_ren) = (tt.contains("document.renamed"), ot.contains("document.renamed"));
                let settings_diff = parse(&od.settings)? != parse(&td.settings)?;
                let (t_set, o_set) = (
                    tt.contains("document.settings_changed"),
                    ot.contains("document.settings_changed"),
                );
                let status_theirs = od.status != td.status
                    && (tt.contains("document.archived") || tt.contains("document.unarchived"))
                    && !(ot.contains("document.archived") || ot.contains("document.unarchived"));
                documents.push(DocMerge {
                    id: id.clone(),
                    title: od.name.clone(),
                    new_from_theirs: false,
                    theirs: t.clone(),
                    ours: o.clone(),
                    order,
                    name_conflict: name_diff && t_ren == o_ren,
                    take_theirs_name: name_diff && t_ren && !o_ren,
                    settings_conflict: settings_diff && t_set == o_set,
                    take_theirs_settings: settings_diff && t_set && !o_set,
                    take_theirs_status: status_theirs,
                });
            }
            (None, Some(td)) => {
                let tb = parse(&td.body)?;
                let (order, map) = blocks(&tb);
                documents.push(DocMerge {
                    id: id.clone(),
                    title: td.name.clone(),
                    new_from_theirs: true,
                    theirs: t.clone(),
                    ours: None,
                    order: order
                        .into_iter()
                        .map(|s| {
                            let b = map.get(&s).cloned();
                            (
                                s.clone(),
                                Some(BlockMerge {
                                    segment_id: s,
                                    outcome: MergeOutcome::AddedTheirs,
                                    base: None,
                                    ours: None,
                                    theirs: b,
                                }),
                            )
                        })
                        .collect(),
                    name_conflict: false,
                    take_theirs_name: false,
                    settings_conflict: false,
                    take_theirs_settings: false,
                    take_theirs_status: false,
                });
            }
            _ => {}
        }
    }
    // Rows.
    let mut items: BTreeMap<&'static str, (u32, u32)> = BTreeMap::new();
    let mut item_conflicts = Vec::new();
    let mut ops = Vec::new();
    for spec in SPECS {
        if !table_exists(ours, spec.table) {
            continue;
        }
        let ours_rows = read_table(ours, spec.table).map_err(e)?;
        let Some(their_rows) = theirs.rows.get(spec.table) else {
            continue;
        };
        let cols: HashSet<String> = columns(ours, spec.table).map_err(e)?.into_iter().collect();
        let tally = items.entry(spec.kind).or_default();
        match spec.mode {
            Mode::Content => {
                let have: HashSet<String> = ours_rows.iter().map(content_key).collect();
                for r in their_rows {
                    if !have.contains(&content_key(r)) {
                        let mut r = r.clone();
                        r.remove("seq");
                        r.retain(|k, _| cols.contains(k));
                        ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                        tally.0 += 1;
                    }
                }
            }
            Mode::Replies => {
                let mut by_key: HashMap<String, &Map<String, Value>> = HashMap::new();
                let mut next: HashMap<String, i64> = HashMap::new();
                for r in &ours_rows {
                    by_key.insert(key_of(r, spec.key), r);
                    let c = r
                        .get("comment_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let s = r.get("seq").and_then(Value::as_i64).unwrap_or(0);
                    let n = next.entry(c).or_insert(0);
                    *n = (*n).max(s);
                }
                let texts: HashSet<(String, String)> = ours_rows
                    .iter()
                    .map(|r| {
                        (
                            r.get("comment_id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            r.get("text").and_then(Value::as_str).unwrap_or("").to_string(),
                        )
                    })
                    .collect();
                for r in their_rows {
                    let k = key_of(r, spec.key);
                    let c = r
                        .get("comment_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let text = r.get("text").and_then(Value::as_str).unwrap_or("").to_string();
                    match by_key.get(&k) {
                        Some(o) if *o == r => {}
                        _ if texts.contains(&(c.clone(), text)) => {}
                        Some(_) => {
                            let n = next.entry(c).or_insert(0);
                            *n += 1;
                            let mut r = r.clone();
                            r.insert("seq".into(), json!(*n));
                            ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                            tally.0 += 1;
                        }
                        None => {
                            let n = next.entry(c).or_insert(0);
                            *n = (*n).max(r.get("seq").and_then(Value::as_i64).unwrap_or(0));
                            ops.push((spec.after_docs, RowOp::Insert(spec.table, r.clone())));
                            tally.0 += 1;
                        }
                    }
                }
            }
            Mode::Items | Mode::KeepOurs => {
                let by_key: HashMap<String, &Map<String, Value>> =
                    ours_rows.iter().map(|r| (key_of(r, spec.key), r)).collect();
                for r in their_rows {
                    let k = key_of(r, spec.key);
                    let mut r = r.clone();
                    r.retain(|c, _| cols.contains(c));
                    match by_key.get(&k) {
                        None => {
                            ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                            tally.0 += 1;
                        }
                        Some(o) if **o == r => {}
                        Some(_) if spec.mode == Mode::KeepOurs => {}
                        Some(o) => {
                            let keys: Vec<(String, Value)> = spec
                                .key
                                .iter()
                                .map(|c| (c.to_string(), r.get(*c).cloned().unwrap_or(Value::Null)))
                                .collect();
                            let diff: Vec<(String, Value)> = r
                                .iter()
                                .filter(|(c, v)| o.get(*c) != Some(*v))
                                .map(|(c, v)| (c.clone(), v.clone()))
                                .collect();
                            let ids: Vec<String> = spec
                                .touch
                                .iter()
                                .filter_map(|c| r.get(*c).and_then(Value::as_str).map(str::to_string))
                                .collect();
                            let by_t = ids.iter().any(|i| touched_t.contains(i));
                            let by_o = ids.iter().any(|i| touched_o.contains(i));
                            if by_t && !by_o {
                                ops.push((spec.after_docs, RowOp::Update(spec.table, keys, diff)));
                                tally.1 += 1;
                            } else if by_o && !by_t {
                                // Changed here only: kept.
                            } else {
                                let names: Vec<String> = diff.iter().map(|(c, _)| c.clone()).collect();
                                let key = format!("i:{}:{k}", spec.table);
                                item_conflicts.push(MergeItemConflict {
                                    key: key.clone(),
                                    kind: spec.kind.to_string(),
                                    label: label_of(spec.table, o),
                                    ours: describe(o, &names),
                                    theirs: describe(&r, &names),
                                });
                                ops.push((spec.after_docs, RowOp::Decide(spec.table, key, keys, diff)));
                            }
                        }
                    }
                }
            }
        }
    }
    for d in &documents {
        if d.name_conflict {
            item_conflicts.push(MergeItemConflict {
                key: format!("name:{}", d.id),
                kind: "Paper title".into(),
                label: d.title.clone(),
                ours: d.ours.as_ref().map(|x| x.name.clone()).unwrap_or_default(),
                theirs: d.theirs.as_ref().map(|x| x.name.clone()).unwrap_or_default(),
            });
        }
        if d.settings_conflict {
            item_conflicts.push(MergeItemConflict {
                key: format!("settings:{}", d.id),
                kind: "Paper settings (style, title page, layout)".into(),
                label: d.title.clone(),
                ours: settings_words(d.ours.as_ref()),
                theirs: settings_words(d.theirs.as_ref()),
            });
        }
    }
    Ok(Computed {
        documents,
        items: items
            .into_iter()
            .filter(|(_, (a, t))| a + t > 0)
            .map(|(kind, (added, taken))| MergeItemCount {
                kind: kind.to_string(),
                added,
                taken,
            })
            .collect(),
        item_conflicts,
        ops,
    })
}

fn settings_words(d: Option<&DocRow>) -> String {
    let Some(d) = d else {
        return String::new();
    };
    let s: Value = serde_json::from_str(&d.settings).unwrap_or(Value::Null);
    format!(
        "style {}; title “{}”; author “{}”",
        s["style"].as_str().unwrap_or("—"),
        s["title"].as_str().unwrap_or(""),
        s["author"].as_str().unwrap_or("")
    )
}

/// The passages to show the student: every passage that differs, in the combined order.
pub fn passages(
    c: &Computed,
    ours_by: &HashMap<String, Vec<String>>,
    theirs_by: &HashMap<String, Vec<String>>,
) -> Vec<MergeDocument> {
    let text = |b: &Option<Value>| b.as_ref().map(crate::documents::plain_text);
    c.documents
        .iter()
        .map(|d| MergeDocument {
            document_id: d.id.clone(),
            title: d.title.clone(),
            new_from_theirs: d.new_from_theirs,
            passages: d
                .order
                .iter()
                .filter_map(|(_, m)| m.as_ref())
                .map(|m| {
                    let nested = |b: &Option<Value>| {
                        b.as_ref()
                            .map(|b| {
                                crate::documents::text_segments(&json!({ "type": "doc", "content": [b] }))
                            })
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(s, _)| s)
                            .collect::<Vec<_>>()
                    };
                    let who = |map: &HashMap<String, Vec<String>>, b: &Option<Value>| {
                        let mut names: Vec<String> = Vec::new();
                        for s in std::iter::once(m.segment_id.clone()).chain(nested(b)) {
                            for n in map.get(&s).into_iter().flatten() {
                                if !names.contains(n) {
                                    names.push(n.clone());
                                }
                            }
                        }
                        names
                    };
                    MergePassage {
                        key: format!("p:{}:{}", d.id, m.segment_id),
                        segment_id: m.segment_id.clone(),
                        outcome: m.outcome,
                        base: text(&m.base),
                        ours: text(&m.ours),
                        theirs: text(&m.theirs),
                        ours_by: who(ours_by, &m.ours),
                        theirs_by: who(theirs_by, &m.theirs),
                        editable: m.outcome == MergeOutcome::Conflict
                            && editable(m.ours.as_ref())
                            && editable(m.theirs.as_ref()),
                    }
                })
                .collect(),
        })
        .filter(|d: &MergeDocument| !d.passages.is_empty() || d.new_from_theirs)
        .collect()
}

/// Every key the student must decide.
pub fn needed(c: &Computed) -> Vec<String> {
    let mut out: Vec<String> = c
        .documents
        .iter()
        .flat_map(|d| {
            d.order.iter().filter_map(move |(_, m)| {
                m.as_ref()
                    .filter(|m| m.outcome == MergeOutcome::Conflict)
                    .map(|m| format!("p:{}:{}", d.id, m.segment_id))
            })
        })
        .collect();
    out.extend(c.item_conflicts.iter().map(|i| i.key.clone()));
    out
}

// ---------------------------------------------------------------------------------------------
// Applying the student's decisions

/// `merge.apply` payload: what the host read from the received file, the decisions, and the
/// combining student's signature.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplyPayload {
    pub merge_id: String,
    pub handoff_id: String,
    pub from_person: String,
    pub base_events: u64,
    pub base_hash: String,
    pub ours_events: u64,
    pub ours_head: String,
    pub theirs_events: u64,
    pub theirs_head: String,
    /// The other copy's events since the copies parted, exactly as recorded there.
    pub branch: Vec<StoredRow>,
    pub theirs: Side,
    pub decisions: Vec<MergeDecision>,
    pub at: i64,
    pub signature: String,
}

/// The bytes a combination is signed over.
#[allow(clippy::too_many_arguments)]
pub fn merge_message(
    merge_id: &str,
    by_person: &str,
    from_person: &str,
    handoff_id: &str,
    base_events: u64,
    base_hash: &str,
    ours_events: u64,
    ours_head: &str,
    theirs_events: u64,
    theirs_head: &str,
    decisions: &Value,
    at: i64,
) -> Vec<u8> {
    let sha = hex::encode(Sha256::digest(decisions.to_string().as_bytes()));
    let mut out = Vec::new();
    for s in [
        MERGE_CONTEXT,
        merge_id,
        by_person,
        from_person,
        handoff_id,
        &base_events.to_string(),
        base_hash,
        &ours_events.to_string(),
        ours_head,
        &theirs_events.to_string(),
        theirs_head,
        &sha,
        &at.to_string(),
    ] {
        out.extend_from_slice(&(s.len() as u64).to_le_bytes());
        out.extend_from_slice(s.as_bytes());
    }
    out
}

fn bad(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

/// Who last changed each passage in some events (person ids, from the actors).
fn changers(rows: &[StoredRow]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for r in rows {
        if !r.event_type.starts_with("segment.") {
            continue;
        }
        if let (Some(seg), Ok(Actor::User { person: Some(p) })) =
            (&r.record_id, serde_json::from_str::<Actor>(&r.actor))
        {
            out.insert(seg.clone(), p.to_string());
        }
    }
    out
}

fn sql_value(v: &Value) -> rusqlite::types::Value {
    use rusqlite::types::Value as V;
    match v {
        Value::Null => V::Null,
        Value::Bool(b) => V::Integer(i64::from(*b)),
        Value::Number(n) => n
            .as_i64()
            .map(V::Integer)
            .unwrap_or_else(|| V::Real(n.as_f64().unwrap_or(0.0))),
        Value::String(s) => V::Text(s.clone()),
        v => V::Text(v.to_string()),
    }
}

fn run_op(conn: &Connection, op: &RowOp, choice: Option<MergeChoice>) -> rusqlite::Result<()> {
    match op {
        RowOp::Insert(table, row) => {
            let cols: Vec<&String> = row.keys().collect();
            let names = cols
                .iter()
                .map(|c| format!("\"{c}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let marks = vec!["?"; cols.len()].join(", ");
            conn.execute(
                &format!("INSERT INTO {table} ({names}) VALUES ({marks})"),
                params_from_iter(row.values().map(sql_value)),
            )?;
        }
        RowOp::Update(table, keys, diff) | RowOp::Decide(table, _, keys, diff) => {
            if matches!(op, RowOp::Decide(..)) && choice != Some(MergeChoice::Theirs) {
                return Ok(());
            }
            if diff.is_empty() {
                return Ok(());
            }
            let set = diff
                .iter()
                .map(|(c, _)| format!("\"{c}\" = ?"))
                .collect::<Vec<_>>()
                .join(", ");
            let wh = keys
                .iter()
                .map(|(c, _)| format!("\"{c}\" = ?"))
                .collect::<Vec<_>>()
                .join(" AND ");
            let vals: Vec<rusqlite::types::Value> = diff
                .iter()
                .chain(keys.iter())
                .map(|(_, v)| sql_value(v))
                .collect();
            conn.execute(
                &format!("UPDATE {table} SET {set} WHERE {wh}"),
                params_from_iter(vals),
            )?;
        }
    }
    Ok(())
}

fn apply(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ApplyPayload = serde_json::from_value(payload.clone())
        .map_err(|_| ctx.error(ErrorCode::ValidationPayload, "The combination was incomplete."))?;
    let me = ctx
        .actor()
        .person_id()
        .ok_or_else(|| ctx.error(ErrorCode::AuthDenied, "Only a member combines copies."))?
        .to_string();
    let is_member: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM members WHERE person_id = ?1)",
            [&me],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !is_member {
        return Err(bad(ctx, "You are not a member of this project."));
    }
    if let Some(words) = crate::group::departure_words(ctx.tx(), &crate::group::effective(ctx.tx(), &me)) {
        return Err(bad(ctx, &words));
    }
    if let Some(words) =
        crate::group::departure_words(ctx.tx(), &crate::group::effective(ctx.tx(), &p.from_person))
    {
        return Err(bad(
            ctx,
            &format!("{words} Work passed on after that is not combined."),
        ));
    }
    // Where the two copies stand.
    let (n, head) =
        crate::people::chain_state(ctx.tx()).map_err(|_| bad(ctx, "Could not read the record."))?;
    if n != p.ours_events || head != p.ours_head {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "Your copy changed while the combination was being prepared. Look again. Nothing was changed.",
        ));
    }
    if crate::people::hash_at(ctx.tx(), p.base_events)
        .ok()
        .flatten()
        .as_deref()
        != Some(p.base_hash.as_str())
        || p.base_events >= p.ours_events
        || p.theirs_events <= p.base_events
        || p.branch.len() as u64 != p.theirs_events - p.base_events
    {
        return Err(bad(
            ctx,
            "The two copies do not part where the combination says they do.",
        ));
    }
    if !rows_link(&p.base_hash, &p.branch)
        || p.branch.last().map(|r| r.hash.as_str()) != Some(p.theirs_head.as_str())
    {
        return Err(bad(
            ctx,
            "The other copy's record does not link, event by event, from where the copies parted to its signed hand-off: it was changed.",
        ));
    }
    if let Some(why) = refusal(&p.branch, "The other") {
        return Err(bad(ctx, &why));
    }
    let last = p
        .branch
        .last()
        .ok_or_else(|| bad(ctx, "The other copy has no new events."))?;
    let hp: Value = serde_json::from_str(&last.payload).unwrap_or(Value::Null);
    if last.event_type != "handoff.passed"
        || hp["from_person"].as_str() != Some(p.from_person.as_str())
        || hp["handoff_id"].as_str() != Some(p.handoff_id.as_str())
    {
        return Err(bad(
            ctx,
            "The other copy does not end with the sender's signed hand-off.",
        ));
    }
    // Keep the other copy's record first (so its keys and events can be read with ours).
    for (i, r) in p.branch.iter().enumerate() {
        ctx.tx()
            .execute(
                "INSERT INTO merged_events (merge_id, n, seq, at, actor, command_type, event_type, record_id, revision,
                     correlation_id, payload, prev_hash, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                rusqlite::params![
                    p.merge_id,
                    (i + 1) as i64,
                    r.seq,
                    r.at,
                    r.actor,
                    r.command_type,
                    r.event_type,
                    r.record_id,
                    r.revision,
                    r.correlation_id,
                    r.payload,
                    r.prev_hash,
                    r.hash
                ],
            )
            .map_err(|_| bad(ctx, "Could not keep the other copy's record."))?;
    }
    // The other copy's rows of combined records (and members) come in with the rest below; the
    // sender's key is read from both records together.
    let sender_keys: Vec<String> = keys_with_branch(ctx.tx(), &p.theirs, &p.from_person);
    let message = crate::people::handoff_message(
        &ctx.project_id().map(|x| x.to_string()).unwrap_or_default(),
        &p.handoff_id,
        &p.from_person,
        hp["to_person"].as_str(),
        hp["to_name"].as_str().unwrap_or(""),
        hp["note"].as_str().unwrap_or(""),
        hp["at"].as_i64().unwrap_or(0),
        &last.prev_hash,
        hp["events_before"].as_u64().unwrap_or(u64::MAX),
    );
    let sig = hp["signature"].as_str().unwrap_or("");
    if hp["prev_hash"].as_str() != Some(last.prev_hash.as_str())
        || !sender_keys
            .iter()
            .any(|k| crate::people::signature_valid(k, &message, sig))
    {
        return Err(bad(
            ctx,
            "The other copy's hand-off is not signed by its sender's key.",
        ));
    }
    // The other copy's papers must be the ones its record saved.
    let mut all_rows =
        crate::audit::rows_after(ctx.tx(), 0).map_err(|_| bad(ctx, "Could not read the record."))?;
    all_rows.truncate(p.base_events as usize);
    all_rows.extend(p.branch.iter().cloned());
    for d in &p.theirs.docs {
        let recorded = all_rows
            .iter()
            .rev()
            .filter(|r| {
                r.record_id.as_deref() == Some(d.id.as_str()) && r.event_type.starts_with("document.")
            })
            .filter_map(|r| serde_json::from_str::<Value>(&r.payload).ok())
            .find(|v| v.get("summary").is_some());
        let sha = recorded
            .as_ref()
            .and_then(|v| v["body_sha256"].as_str().map(str::to_string));
        let rev = recorded.as_ref().and_then(|v| v["summary"]["revision"].as_u64());
        if rev != Some(d.revision) || sha.is_some_and(|s| s != crate::integrity::body_sha256(&d.body)) {
            return Err(bad(
                ctx,
                &format!(
                    "The paper “{}” in the other copy is not the one its record saved.",
                    d.name
                ),
            ));
        }
    }
    // Work out the combination and check every decision.
    let ours_after = crate::audit::rows_after(ctx.tx(), p.base_events)
        .map_err(|_| bad(ctx, "Could not read the record."))?;
    let c = compute(ctx.tx(), p.base_events, &ours_after, &p.theirs, &p.branch).map_err(|e| bad(ctx, &e))?;
    let decided: HashMap<&str, &MergeDecision> = p.decisions.iter().map(|d| (d.key.as_str(), d)).collect();
    let need = needed(&c);
    for k in &need {
        if !decided.contains_key(k.as_str()) {
            return Err(bad(
                ctx,
                "Choose for every passage and item changed in both copies before combining them.",
            ));
        }
    }
    if p.decisions.len() != need.len() || p.decisions.iter().any(|d| !need.contains(&d.key)) {
        return Err(bad(ctx, "A decision names something that does not need one."));
    }
    let decisions_value = serde_json::to_value(&p.decisions).map_err(|_| bad(ctx, "encode"))?;
    // Signed by the student combining them, with their key as the record gives it.
    let my_key = crate::group::current_key(ctx.tx(), &me)
        .map_err(|e| bad(ctx, &e))?
        .ok_or_else(|| bad(ctx, "You are not a member of this project."))?;
    let message = merge_message(
        &p.merge_id,
        &me,
        &p.from_person,
        &p.handoff_id,
        p.base_events,
        &p.base_hash,
        p.ours_events,
        &p.ours_head,
        p.theirs_events,
        &p.theirs_head,
        &decisions_value,
        p.at,
    );
    if !crate::people::signature_valid(&my_key, &message, &p.signature) {
        return Err(ctx.error(
            ErrorCode::AuthDenied,
            "The combination is not signed with your key. Nothing was changed.",
        ));
    }
    let (mut theirs_n, mut edited_n, mut kept_n) = (0u32, 0u32, 0u32);
    for d in &p.decisions {
        match d.choice {
            MergeChoice::Theirs => theirs_n += 1,
            MergeChoice::Edited => edited_n += 1,
            MergeChoice::Ours => kept_n += 1,
        }
    }
    ctx.tx()
        .execute(
            "INSERT INTO merges (id, by_person, from_person, handoff_id, base_events, base_hash, ours_events, ours_head,
                 theirs_events, theirs_head, decisions, at, signature)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            rusqlite::params![
                p.merge_id,
                me,
                p.from_person,
                p.handoff_id,
                p.base_events as i64,
                p.base_hash,
                p.ours_events as i64,
                p.ours_head,
                p.theirs_events as i64,
                p.theirs_head,
                decisions_value.to_string(),
                p.at,
                p.signature
            ],
        )
        .map_err(|_| bad(ctx, "Could not record the combination."))?;
    // The combination itself comes first in this copy's record: it follows the head it signs.
    ctx.emit(
        "merge.recorded",
        Some(p.merge_id.clone()),
        None,
        json!({
            "merge_id": p.merge_id, "by_person": me, "from_person": p.from_person, "handoff_id": p.handoff_id,
            "base_events": p.base_events, "base_hash": p.base_hash, "ours_events": p.ours_events,
            "ours_head": p.ours_head, "theirs_events": p.theirs_events, "theirs_head": p.theirs_head,
            "decisions": decisions_value, "at": p.at, "signature": p.signature,
            "passages_chosen": { "theirs": theirs_n, "ours": kept_n, "edited": edited_n },
            "items": c.items,
        }),
    );
    // Rows, papers, then rows that refer to papers.
    for (_, op) in c.ops.iter().filter(|(a, _)| !a) {
        let choice = match op {
            RowOp::Decide(_, k, ..) => decided.get(k.as_str()).map(|d| d.choice),
            _ => None,
        };
        run_op(ctx.tx(), op, choice)
            .map_err(|e| bad(ctx, &format!("Folio could not join one item ({e}).")))?;
    }
    let people = changers(&p.branch);
    let mut papers = 0u32;
    for d in &c.documents {
        papers += apply_doc(ctx, &p, d, &decided, &people)?;
    }
    for (_, op) in c.ops.iter().filter(|(a, _)| *a) {
        let choice = match op {
            RowOp::Decide(_, k, ..) => decided.get(k.as_str()).map(|d| d.choice),
            _ => None,
        };
        run_op(ctx.tx(), op, choice)
            .map_err(|e| bad(ctx, &format!("Folio could not join one item ({e}).")))?;
    }
    Ok(json!({ "merge_id": p.merge_id, "papers": papers, "decisions": p.decisions.len(), "items": c.items }))
}

/// Every key the sender held, from this copy's record and the other copy's rows and record.
fn keys_with_branch(conn: &Connection, theirs: &Side, person: &str) -> Vec<String> {
    let mut keys: Vec<String> = crate::group::key_history(conn, person)
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.key)
        .collect();
    if let Some(m) = theirs.rows.get("members").and_then(|rows| {
        rows.iter()
            .find(|r| r.get("person_id").and_then(Value::as_str) == Some(person))
    }) {
        // Only a key the record also gives (the members table alone is not trusted).
        if let Some(k) = m.get("public_key").and_then(Value::as_str) {
            if keys.iter().any(|x| x == k) {
                keys.push(k.to_string());
            }
        }
    }
    keys
}

fn apply_doc(
    ctx: &mut HandlerCtx<'_>,
    p: &ApplyPayload,
    d: &DocMerge,
    decided: &HashMap<&str, &MergeDecision>,
    people: &HashMap<String, String>,
) -> Result<u32, ErrorEnvelope> {
    let origin = |side: CombinedSide, seg: &str| ChangeOrigin::Combined {
        merge_id: p.merge_id.clone(),
        side,
        from_person: match side {
            CombinedSide::Theirs => people.get(seg).cloned().or_else(|| Some(p.from_person.clone())),
            _ => None,
        },
    };
    let mut content: Vec<Value> = Vec::new();
    let mut origins: HashMap<String, Vec<ChangeOrigin>> = HashMap::new();
    let ours_blocks: HashMap<String, Value> = d
        .ours
        .as_ref()
        .and_then(|o| serde_json::from_str::<Value>(&o.body).ok())
        .map(|b| blocks(&b).1)
        .unwrap_or_default();
    let mark = |block: &Value, side: CombinedSide, origins: &mut HashMap<String, Vec<ChangeOrigin>>| {
        let top = block["attrs"]["segmentId"].as_str().unwrap_or("").to_string();
        for (s, _) in crate::documents::text_segments(&json!({ "type": "doc", "content": [block] })) {
            let who = if people.contains_key(&s) {
                s.clone()
            } else {
                top.clone()
            };
            origins.entry(s).or_default().push(origin(side, &who));
        }
    };
    for (seg, m) in &d.order {
        let Some(m) = m else {
            if let Some(b) = ours_blocks.get(seg) {
                content.push(b.clone());
            }
            continue;
        };
        let pick = match m.outcome {
            MergeOutcome::Ours | MergeOutcome::AddedOurs => m.ours.clone().map(|b| (b, CombinedSide::Ours)),
            MergeOutcome::Theirs | MergeOutcome::AddedTheirs => {
                m.theirs.clone().map(|b| (b, CombinedSide::Theirs))
            }
            MergeOutcome::DeletedOurs | MergeOutcome::DeletedTheirs => None,
            MergeOutcome::Conflict => {
                let key = format!("p:{}:{}", d.id, seg);
                let dec = decided
                    .get(key.as_str())
                    .ok_or_else(|| bad(ctx, "A passage has no decision."))?;
                match dec.choice {
                    MergeChoice::Ours => m.ours.clone().map(|b| (b, CombinedSide::Ours)),
                    MergeChoice::Theirs => m.theirs.clone().map(|b| (b, CombinedSide::Theirs)),
                    MergeChoice::Edited => {
                        if !(editable(m.ours.as_ref()) && editable(m.theirs.as_ref())) {
                            return Err(bad(
                                ctx,
                                "That passage holds citations or notes: choose one of the two versions.",
                            ));
                        }
                        let text = dec.text.as_deref().unwrap_or("").trim().to_string();
                        if text.chars().count() > EDIT_MAX
                            || text.chars().any(|c| c.is_control() && c != '\n')
                        {
                            return Err(bad(ctx, "Those words are too long or hold control characters."));
                        }
                        let template = m.ours.clone().or_else(|| m.theirs.clone()).unwrap_or(Value::Null);
                        let mut block =
                            json!({ "type": template["type"].clone(), "attrs": template["attrs"].clone() });
                        if !text.is_empty() {
                            block["content"] = json!([{ "type": "text", "text": text.replace('\n', " ") }]);
                        }
                        Some((block, CombinedSide::Edited))
                    }
                }
            }
        };
        if let Some((b, side)) = pick {
            if side != CombinedSide::Ours || m.outcome == MergeOutcome::Conflict {
                mark(&b, side, &mut origins);
            }
            content.push(b);
        }
    }
    let body = json!({ "type": "doc", "content": content });
    let name_choice = decided.get(format!("name:{}", d.id).as_str()).map(|x| x.choice);
    let settings_choice = decided
        .get(format!("settings:{}", d.id).as_str())
        .map(|x| x.choice);
    let theirs_doc = d.theirs.as_ref();
    let parse_settings = |s: &str| {
        serde_json::from_str::<DocumentSettings>(s)
            .map_err(|_| bad(ctx, "A paper's settings could not be read."))
    };
    let id = d.id.parse().map_err(|_| bad(ctx, "A paper's id is not valid."))?;
    if d.new_from_theirs {
        let t = theirs_doc.ok_or_else(|| bad(ctx, "A paper is missing."))?;
        let settings = parse_settings(&t.settings)?;
        crate::documents::write_combined(ctx, id, 1, &body, None, &origins, Some(&t.name), Some(&settings))?;
        return Ok(1);
    }
    let Some(o) = d.ours.as_ref() else {
        return Ok(0);
    };
    let ours_body: Value =
        serde_json::from_str(&o.body).map_err(|_| bad(ctx, "A paper could not be read."))?;
    let name = if d.take_theirs_name || name_choice == Some(MergeChoice::Theirs) {
        theirs_doc.map(|t| t.name.clone())
    } else {
        None
    };
    let settings = if d.take_theirs_settings || settings_choice == Some(MergeChoice::Theirs) {
        theirs_doc.map(|t| parse_settings(&t.settings)).transpose()?
    } else {
        None
    };
    let status_change = d.take_theirs_status && theirs_doc.is_some();
    if body == ours_body && name.is_none() && settings.is_none() && !status_change {
        return Ok(0);
    }
    if status_change {
        // Archiving is the other copy's choice; recorded with the combined version.
        let s = theirs_doc.map(|t| t.status.clone()).unwrap_or_default();
        ctx.tx()
            .execute(
                "UPDATE documents SET status = ?2 WHERE id = ?1",
                rusqlite::params![d.id, s],
            )
            .map_err(|_| bad(ctx, "Could not set the paper's status."))?;
    }
    crate::documents::write_combined(
        ctx,
        id,
        o.revision + 1,
        &body,
        Some(&ours_body),
        &origins,
        name.as_deref(),
        settings.as_ref(),
    )?;
    Ok(1)
}

// ---------------------------------------------------------------------------------------------
// Checking combinations in a record

/// Check every combination in a record: the other copy's events link from the shared event to
/// the head the combination names, that copy ended with its sender's signed hand-off, and the
/// combination is signed by the member who made it. Returns how many were checked.
pub fn verify(conn: &Connection, project_id: &str) -> Result<u32, String> {
    if !table_exists(conn, "merged_events") {
        return Ok(0);
    }
    let refused = |why: &str| {
        format!("A combination of two copies in this record does not check: {why} Nothing was changed.")
    };
    let evs = crate::group::group_events(conn, &["merge.recorded"], None).map_err(|e| e.to_string())?;
    let mut checked = 0;
    for e in evs {
        let p = &e.payload;
        let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
        let u = |k: &str| p[k].as_u64().unwrap_or(0);
        let merge_id = s("merge_id");
        let branch: Vec<StoredRow> = {
            let mut st = conn
                .prepare(
                    "SELECT seq, at, actor, command_type, event_type, record_id, revision, correlation_id, payload, prev_hash, hash
                     FROM merged_events WHERE merge_id = ?1 ORDER BY n",
                )
                .map_err(|e| e.to_string())?;
            let rows = st
                .query_map([&merge_id], |r| {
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
                })
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        if branch.len() as u64 != u("theirs_events").saturating_sub(u("base_events"))
            || !rows_link(&s("base_hash"), &branch)
            || branch.last().map(|r| r.hash.clone()) != Some(s("theirs_head"))
        {
            return Err(refused("the other copy's record kept with it was changed."));
        }
        if e.prev_hash != s("ours_head") {
            return Err(refused("it does not follow the head it names."));
        }
        if e.merge_id.is_none() {
            // In this copy's own chain: it sits right after the head it signs, and the shared
            // event is where it says.
            let pos: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM audit WHERE seq < (SELECT seq FROM audit WHERE event_type = 'merge.recorded' AND record_id = ?1)",
                    [&merge_id],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            if pos as u64 != u("ours_events")
                || crate::people::hash_at(conn, u("base_events")).ok().flatten() != Some(s("base_hash"))
            {
                return Err(refused("it is not where it says in the record."));
            }
        }
        let by = s("by_person");
        let keys: Vec<String> = crate::group::key_history(conn, &by)?
            .into_iter()
            .map(|k| k.key)
            .collect();
        let message = merge_message(
            &merge_id,
            &by,
            &s("from_person"),
            &s("handoff_id"),
            u("base_events"),
            &s("base_hash"),
            u("ours_events"),
            &s("ours_head"),
            u("theirs_events"),
            &s("theirs_head"),
            &p["decisions"],
            p["at"].as_i64().unwrap_or(0),
        );
        if !keys
            .iter()
            .any(|k| crate::people::signature_valid(k, &message, &s("signature")))
        {
            return Err(refused("it is not signed by the member who made it."));
        }
        // The other copy ended with its sender's signed hand-off.
        let last = branch
            .last()
            .ok_or_else(|| refused("the other copy's record is empty."))?;
        let hp: Value = serde_json::from_str(&last.payload).unwrap_or(Value::Null);
        let from = s("from_person");
        let hm = crate::people::handoff_message(
            project_id,
            hp["handoff_id"].as_str().unwrap_or(""),
            &from,
            hp["to_person"].as_str(),
            hp["to_name"].as_str().unwrap_or(""),
            hp["note"].as_str().unwrap_or(""),
            hp["at"].as_i64().unwrap_or(0),
            &last.prev_hash,
            hp["events_before"].as_u64().unwrap_or(u64::MAX),
        );
        let sender: Vec<String> = crate::group::key_history(conn, &from)?
            .into_iter()
            .map(|k| k.key)
            .collect();
        if last.event_type != "handoff.passed"
            || hp["from_person"].as_str() != Some(from.as_str())
            || !sender
                .iter()
                .any(|k| crate::people::signature_valid(k, &hm, hp["signature"].as_str().unwrap_or("")))
        {
            return Err(refused("the other copy's hand-off is not signed by its sender."));
        }
        checked += 1;
    }
    Ok(checked)
}

/// The merge (in a received record) whose other copy ends exactly at `head` after `events`
/// events: that copy's work is in the record through the combination.
pub fn merge_including(conn: &Connection, events: u64, head: &str) -> Option<(String, u64)> {
    let evs = crate::group::group_events(conn, &["merge.recorded"], None).ok()?;
    evs.into_iter().find_map(|e| {
        let p = &e.payload;
        (p["theirs_events"].as_u64() == Some(events) && p["theirs_head"].as_str() == Some(head)).then(|| {
            (
                p["merge_id"].as_str().unwrap_or("").to_string(),
                p["base_events"].as_u64().unwrap_or(0),
            )
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(seg: &str, text: &str) -> Value {
        json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": text }] })
    }
    fn doc(blocks: Vec<Value>) -> Value {
        json!({ "type": "doc", "content": blocks })
    }

    #[test]
    fn passages_changed_on_one_side_are_taken_and_on_both_sides_are_conflicts() {
        let base = doc(vec![p("a", "A"), p("b", "B"), p("c", "C"), p("d", "D")]);
        let ours = doc(vec![
            p("a", "A ours"),
            p("b", "B"),
            p("c", "C both ours"),
            p("e", "E ours"),
        ]);
        let theirs = doc(vec![
            p("a", "A"),
            p("b", "B theirs"),
            p("c", "C both theirs"),
            p("d", "D"),
            p("f", "F theirs"),
        ]);
        let m = merge_blocks(Some(&base), &ours, &theirs);
        let out: HashMap<String, MergeOutcome> = m
            .iter()
            .filter_map(|(s, b)| b.as_ref().map(|b| (s.clone(), b.outcome)))
            .collect();
        assert_eq!(out["a"], MergeOutcome::Ours);
        assert_eq!(out["b"], MergeOutcome::Theirs);
        assert_eq!(out["c"], MergeOutcome::Conflict);
        assert_eq!(out["d"], MergeOutcome::DeletedOurs);
        assert_eq!(out["e"], MergeOutcome::AddedOurs);
        assert_eq!(out["f"], MergeOutcome::AddedTheirs);
        let order: Vec<&str> = m.iter().map(|(s, _)| s.as_str()).collect();
        // This copy did not reorder: the other copy's order, with this copy's new passage after
        // the one it follows here.
        assert_eq!(order, ["a", "b", "c", "e", "d", "f"]);
    }

    #[test]
    fn a_passage_deleted_on_one_side_and_changed_on_the_other_is_a_decision() {
        let base = doc(vec![p("a", "A")]);
        let m = merge_blocks(Some(&base), &doc(vec![]), &doc(vec![p("a", "A changed")]));
        assert_eq!(m[0].1.as_ref().map(|b| b.outcome), Some(MergeOutcome::Conflict));
    }

    #[test]
    fn unsupported_changes_are_named() {
        let row = |t: &str| StoredRow {
            seq: 1,
            at: 1,
            actor: "{}".into(),
            command_type: "x".into(),
            event_type: t.into(),
            record_id: None,
            revision: None,
            correlation_id: "c".into(),
            payload: "{}".into(),
            prev_hash: "p".into(),
            hash: "h".into(),
        };
        let none = refusal(
            &[row("segment.created"), row("learning.reflection_recorded")],
            "Ben",
        );
        assert!(none.is_none(), "{none:?}");
        let why = refusal(&[row("asset.imported"), row("ai.session.started")], "Ben").expect("refused");
        assert!(why.contains("files") && why.contains("AI sessions") && why.contains("separate copy"));
    }
}

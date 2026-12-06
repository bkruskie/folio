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
    Actor, ChangeOrigin, CombinedSide, DocumentSettings, ErrorCode, ErrorEnvelope, MergeCarried,
    MergeCarriedKind, MergeChoice, MergeDecision, MergeDocument, MergeItemConflict, MergeItemCount,
    MergeKept, MergeOutcome, MergePassage,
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
/// copy's new events refuses the combination (named in plain words, with what to do).
pub fn takes_in(event_type: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "segment.",
        "comment.",
        "member.",
        "handoff.",
        "merge.",
        // Records only ever added to (ADR-0079): AI sessions, code runs, proof checks.
        "ai.",
        "code.run.",
        "proof.check.",
        "figure.",
        // Background work queued (file imports, readings): bookkeeping, no joined record.
        "task.",
        // Files imported and read (`asset.imported`, `asset.extraction_<state>`).
        "asset.",
    ];
    if PREFIXES.iter().any(|p| event_type.starts_with(p)) {
        return true;
    }
    // The learning record, concepts, questions and connections (not its sharing setting).
    if event_type.starts_with("learning.") && event_type != "learning.review_sharing_set" {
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
            | "document.picture_inserted"
            | "document.exported"
            | "claim.created"
            | "claim.kind_set"
            | "claim.kind_suggested"
            | "claim.linked"
            | "claim.link_proposed"
            | "claim.link_accepted"
            | "claim.link_rejected"
            | "claim.link_withdrawn"
            | "claim.withdrawn"
            | "source.created"
            | "source.updated"
            | "source.verified"
            | "source.marked"
            | "source.detected"
            | "source.details_detected"
            | "source.look_again_requested"
            | "evidence.captured"
            | "evidence.proposed"
            | "evidence.accepted"
            | "evidence.rejected"
            | "evidence.ocr_confirmed"
            | "work.session_started"
            | "work.session_ended"
            | "milestone.marked"
            | "recording.paused"
            | "recording.resumed"
            | "research.page_viewed"
            | "research.source_opened"
            | "research.sources_compared"
            | "research.passage_highlighted"
            | "research.highlight_added"
            | "research.highlight_recoloured"
            | "research.highlight_removed"
            | "research.highlight_made_evidence"
            | "research.note_added"
            | "research.note_edited"
            | "research.note_removed"
            | "project.package_written"
            | "project.exported"
            | "project.backed_up"
            | "project.opened"
            | "project.imported"
            // Instructor feedback opened in the other copy: carried as its own layer, checked
            // against the instructor's signature (ADR-0073).
            | "feedback.imported"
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
            "{from_name}'s copy also changed things Folio cannot combine yet: {list}. Folio combines the paper, files and sources, evidence, claims, highlights and notes, AI sessions, code runs, concepts and connections, comments, the learning record and members; nothing else is mixed. Open it as a separate copy and carry these across by hand."
        ));
    }
    None
}

fn kind_words(event_type: &str) -> &'static str {
    match event_type {
        "source.merged" => return "sources joined into one (Source Manager)",
        "research.source_set_aside" | "research.source_restored" => {
            return "sources set aside or brought back"
        }
        "research.highlight_meanings_set" => return "the meanings of highlight colours",
        "learning.review_sharing_set" => return "the learning review's sharing setting",
        "figures.converted" => return "figures converted in bulk",
        _ => {}
    }
    let head = event_type.split('.').next().unwrap_or("");
    match head {
        "capture" => "Folio Capture pairings and captures",
        "writing" => "writing-check settings",
        "citation" | "citations" => "citation checks and the citation style",
        "assignment" => "the assignment details",
        "originality" => "originality checks",
        "compute" => "code run settings",
        "feedback" => "instructor feedback written in that copy",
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
    /// Rows numbered under a parent (comment replies, a note's earlier words): a row with the
    /// same number but other words is added after.
    Replies,
}

struct Spec {
    table: &'static str,
    key: &'static [&'static str],
    /// English words for the kind (kept in the record); empty: rows that belong to another
    /// kind's item (a file's pages, an AI session's messages) and are not counted apart.
    kind: &'static str,
    /// A stable name for the kind, for the window's translation.
    kind_key: &'static str,
    mode: Mode,
    /// Columns whose values are record ids (to tell which side changed a row).
    touch: &'static [&'static str],
    /// Applied after the papers (rows that refer to a paper).
    after_docs: bool,
    /// `Replies`: the parent column the running number counts under.
    parent: &'static str,
    /// Columns that mark the row removed, for kinds whose removal is final (a removed highlight
    /// stays removed): a removal is never undone by combining.
    removed: &'static [&'static str],
}

#[allow(clippy::too_many_arguments)]
const fn spec(
    table: &'static str,
    key: &'static [&'static str],
    kind_key: &'static str,
    kind: &'static str,
    mode: Mode,
    touch: &'static [&'static str],
    after_docs: bool,
) -> Spec {
    Spec {
        table,
        key,
        kind,
        kind_key,
        mode,
        touch,
        after_docs,
        parent: "",
        removed: &[],
    }
}

const fn removed(mut s: Spec, cols: &'static [&'static str]) -> Spec {
    s.removed = cols;
    s
}

const fn under(mut s: Spec, parent: &'static str) -> Spec {
    s.parent = parent;
    s
}

use Mode::{Content, Items, KeepOurs, Replies};

const SPECS: &[Spec] = &[
    spec(
        "member_keys",
        &["id"],
        "member_keys",
        "Key changes",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "members",
        &["person_id"],
        "members",
        "Members",
        Items,
        &["person_id"],
        false,
    ),
    spec(
        "key_replacements",
        &["id"],
        "key_replacements",
        "Replaced keys",
        Items,
        &["id"],
        false,
    ),
    // Key breaks (ADR-0069 §5) are kept as recorded; `prepare` checked each against its signed
    // event and refused two different breaks for one member (ADR-0073).
    spec(
        "key_breaks",
        &["id"],
        "key_breaks",
        "Key breaks",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "member_departures",
        &["person_id"],
        "member_departures",
        "Members who left",
        KeepOurs,
        &[],
        false,
    ),
    spec("handoffs", &["id"], "handoffs", "Hand-offs", KeepOurs, &[], false),
    spec(
        "handoff_receipts",
        &["handoff_id", "person_id"],
        "handoff_receipts",
        "Hand-off receipts",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "merges",
        &["id"],
        "merges",
        "Combined copies",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "merged_events",
        &["merge_id", "n"],
        "merged_events",
        "Records of combined copies",
        KeepOurs,
        &[],
        false,
    ),
    // Files (ADR-0079): stored once by their contents. `prepare` folded a file both copies hold
    // (the same SHA-256) into this copy's, so the rows here are files new to this copy; what
    // Folio read from a file stays with the file.
    spec("assets", &["id"], "files", "Files", KeepOurs, &["id"], false),
    spec(
        "asset_segments",
        &["asset_id", "seq"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "asset_details",
        &["asset_id", "seq"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "asset_detection",
        &["asset_id"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec("asset_doc_meta", &["asset_id"], "files", "", KeepOurs, &[], false),
    spec(
        "asset_reference_entries",
        &["asset_id", "seq"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec("asset_visual", &["asset_id"], "files", "", KeepOurs, &[], false),
    spec(
        "ocr_words",
        &["asset_id", "page"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "pdf_figures",
        &["asset_id", "seq"],
        "files",
        "",
        KeepOurs,
        &[],
        false,
    ),
    spec("sources", &["id"], "sources", "Sources", Items, &["id"], false),
    spec(
        "source_marks",
        &["source_id"],
        "source_marks",
        "Source marks",
        Items,
        &["source_id"],
        false,
    ),
    spec("evidence", &["id"], "evidence", "Evidence", Items, &["id"], false),
    spec(
        "evidence_ocr",
        &["evidence_id"],
        "evidence",
        "",
        Items,
        &["evidence_id"],
        false,
    ),
    spec(
        "figures",
        &["evidence_id"],
        "figures",
        "Figures",
        Items,
        &["evidence_id"],
        false,
    ),
    spec("figure_readings", &[], "figures", "", Content, &[], false),
    spec("claims", &["id"], "claims", "Claims", Items, &["id"], false),
    removed(
        spec(
            "claim_links",
            &["id"],
            "claim_links",
            "Claim links",
            Items,
            &["id", "claim_id"],
            false,
        ),
        &["withdrawn_at", "withdraw_reason", "replaced_by"],
    ),
    // Highlights and notes on files: joined by id, never moved off their words (`prepare`
    // checked each new one against the file's text here); a removal is final.
    removed(
        spec(
            "highlights",
            &["id"],
            "highlights",
            "Highlights",
            Items,
            &["id"],
            false,
        ),
        &["removed_at"],
    ),
    removed(
        spec(
            "source_notes",
            &["id"],
            "source_notes",
            "Notes on sources",
            Items,
            &["id"],
            false,
        ),
        &["removed_at"],
    ),
    under(
        spec(
            "source_note_versions",
            &["note_id", "seq"],
            "source_notes",
            "",
            Replies,
            &[],
            false,
        ),
        "note_id",
    ),
    // AI sessions: records that are only added to, joined by id with their own times; a
    // session deleted in one copy and continued in the other is refused in `compute`.
    spec(
        "ai_sessions",
        &["id"],
        "ai_sessions",
        "AI sessions",
        Items,
        &["id"],
        false,
    ),
    spec(
        "ai_messages",
        &["id"],
        "ai_sessions",
        "",
        Items,
        &["id", "session_id"],
        false,
    ),
    spec(
        "ai_suggestions",
        &["id"],
        "ai_suggestions",
        "AI suggestions",
        Items,
        &["id", "session_id"],
        false,
    ),
    // Concepts, questions and the links between them (ADR-0057).
    spec("concepts", &["id"], "concepts", "Concepts", Items, &["id"], false),
    spec("concept_history", &[], "concepts", "", Content, &[], false),
    spec(
        "questions",
        &["id"],
        "questions",
        "Questions and uncertainties",
        Items,
        &["id"],
        false,
    ),
    removed(
        spec(
            "learning_links",
            &["id"],
            "learning_links",
            "Connections",
            Items,
            &["id"],
            false,
        ),
        &["removed_at", "removed_reason"],
    ),
    spec(
        "connection_suggestions",
        &["id"],
        "connection_suggestions",
        "Suggested connections",
        Items,
        &["id"],
        false,
    ),
    spec(
        "position_suggestions",
        &["id"],
        "position_suggestions",
        "Suggested position changes",
        Items,
        &["id"],
        false,
    ),
    spec(
        "learning_entries",
        &["id"],
        "learning_entries",
        "Learning record",
        Items,
        &["id"],
        false,
    ),
    spec(
        "milestones",
        &["id"],
        "milestones",
        "Milestones",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "work_sessions",
        &["id"],
        "work_sessions",
        "Work sessions",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "work_activity",
        &["session_id", "kind"],
        "work_activity",
        "Work time",
        KeepOurs,
        &[],
        false,
    ),
    spec(
        "recording_pauses",
        &[],
        "recording_pauses",
        "Recording pauses",
        Content,
        &[],
        false,
    ),
    spec(
        "research_activity",
        &[],
        "research_activity",
        "Reading activity",
        Content,
        &[],
        false,
    ),
    // Code runs and proof checks: written once, kept as recorded (ADR-0049).
    spec(
        "code_runs",
        &["id"],
        "code_runs",
        "Code runs",
        KeepOurs,
        &["id"],
        true,
    ),
    spec(
        "code_outputs",
        &["run_id", "idx"],
        "code_runs",
        "",
        KeepOurs,
        &[],
        true,
    ),
    // Instructor feedback opened in the other copy (ADR-0070), carried whole with its signature;
    // `prepare` checked the signature and folded a file opened in both copies into one.
    spec(
        "feedback_imports",
        &["id"],
        "feedback_imports",
        "Instructor feedback",
        KeepOurs,
        &[],
        true,
    ),
    spec(
        "paper_comments",
        &["id"],
        "paper_comments",
        "Comments",
        Items,
        &["id"],
        true,
    ),
    under(
        spec(
            "paper_comment_replies",
            &["comment_id", "seq"],
            "paper_comment_replies",
            "Comment replies",
            Replies,
            &[],
            true,
        ),
        "comment_id",
    ),
    // Edits a comment's writer made (ADR-0066): kept like replies, joined by comment and order.
    under(
        spec(
            "paper_comment_edits",
            &["comment_id", "seq"],
            "paper_comment_edits",
            "Comment edits",
            Replies,
            &[],
            true,
        ),
        "comment_id",
    ),
    // Edits of replies (ADR-0073), following their reply when it was numbered again.
    spec(
        "paper_comment_reply_edits",
        &["comment_id", "reply_seq", "seq"],
        "paper_comment_reply_edits",
        "Reply edits",
        KeepOurs,
        &[],
        true,
    ),
];

/// How a column's bytes travel in a row (`{"$blob": "<hex>"}`).
const BLOB: &str = "$blob";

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
                // Kept as bytes when the row goes in (thumbnails, code run outputs).
                ValueRef::Blob(b) => json!({ BLOB: hex::encode(b) }),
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

// ---------------------------------------------------------------------------------------------
// Layers carried across whole (ADR-0073): key breaks and instructor feedback

/// The other copy's rows, ready to join, and the layers it carries across unchanged.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub side: Side,
    pub carried: Vec<MergeCarried>,
    /// Files both copies hold (the same contents): stored once, the other copy's id followed to
    /// this copy's everywhere it was named.
    pub files: Vec<FileJoined>,
    /// Highlights and evidence of the other copy placed again on the same words, because Folio
    /// read the file differently in the two copies.
    pub reanchored: Vec<Reanchored>,
    /// What stays as it is here, and why.
    pub kept: Vec<MergeKept>,
    /// The other copy's file ids → this copy's (files held by both).
    pub asset_map: HashMap<String, String>,
}

/// One file both copies hold, stored once (ADR-0079).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileJoined {
    pub theirs_id: String,
    pub ours_id: String,
    pub sha256: String,
    pub theirs_name: String,
    pub ours_name: String,
}

/// A highlight or piece of evidence placed again on the same words in this copy's reading of
/// its file (ADR-0079).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reanchored {
    pub kind: String,
    pub id: String,
    pub asset_id: String,
    pub from: (i64, i64),
    pub to: (i64, i64),
}

fn sv<'a>(row: &'a Map<String, Value>, k: &str) -> &'a str {
    row.get(k).and_then(Value::as_str).unwrap_or("")
}

fn iv(row: &Map<String, Value>, k: &str) -> i64 {
    row.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn rows_of<'a>(side: &'a Side, table: &str) -> &'a [Map<String, Value>] {
    side.rows.get(table).map(Vec::as_slice).unwrap_or(&[])
}

fn member_name(ours: &Connection, theirs: &Side, person: &str) -> String {
    ours.query_row(
        "SELECT display_name FROM members WHERE person_id = ?1",
        [person],
        |r| r.get::<_, String>(0),
    )
    .ok()
    .or_else(|| {
        rows_of(theirs, "members")
            .iter()
            .find(|m| sv(m, "person_id") == person)
            .map(|m| sv(m, "display_name").to_string())
    })
    .filter(|n| !n.is_empty())
    .unwrap_or_else(|| "A member".into())
}

/// Check the key breaks and instructor feedback the other copy carries, and get its rows ready:
///
/// * **Key breaks** are kept as recorded and shown. Each new one must match its signed
///   `member.key_break` event in the other copy's record (same fields, the event placed where the
///   break says) and its signature must verify with the new key it names. Two different breaks
///   (or a break there and a confirmed replacement here) for one member are refused: Folio
///   cannot tell which new key is the member.
/// * **Instructor feedback** stays a separate layer: each new import must carry a file whose
///   instructor signature verifies, written for this project, matching its `feedback.imported`
///   event; an instructor already here with another key is refused; every instructor comment's
///   words must be the words the signed files placed. A file opened in both copies is kept once:
///   the other copy's comments from it become ours (same item of the file), replies follow.
pub fn prepare(
    ours: &Connection,
    project_id: &str,
    theirs: &Side,
    theirs_after: &[StoredRow],
    from_name: &str,
) -> Result<Prepared, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let mut side = theirs.clone();
    let mut carried = Vec::new();
    let events = |t: &str, id: &str| -> Option<(Value, &StoredRow)> {
        theirs_after
            .iter()
            .filter(|r| r.event_type == t && r.record_id.as_deref() == Some(id))
            .find_map(|r| serde_json::from_str::<Value>(&r.payload).ok().map(|v| (v, r)))
    };

    // Key breaks.
    let our_breaks = read_table(ours, "key_breaks").map_err(e)?;
    let our_confirmed: Vec<Map<String, Value>> = read_table(ours, "key_replacements")
        .map_err(e)?
        .into_iter()
        .filter(|r| !r.get("confirmed_by").is_none_or(Value::is_null))
        .collect();
    for b in rows_of(theirs, "key_breaks") {
        let id = sv(b, "id");
        if let Some(o) = our_breaks.iter().find(|o| sv(o, "id") == id) {
            if o != b {
                return Err(format!(
                    "{from_name}'s copy holds a key break that differs from the same break in yours: one of the two was changed. Nothing was combined."
                ));
            }
            continue;
        }
        let person = sv(b, "person_id");
        let name = member_name(ours, theirs, person);
        let Some((ev, row)) = events("member.key_break", id) else {
            return Err(format!(
                "{from_name}'s copy holds a key break for {name} that its record does not show. It was added by hand, so nothing was combined."
            ));
        };
        let same = ev["person_id"].as_str() == Some(person)
            && ev["new_person_id"].as_str() == Some(sv(b, "new_person_id"))
            && ev["new_key"].as_str() == Some(sv(b, "new_key"))
            && ev["reason"].as_str() == Some(sv(b, "reason"))
            && ev["at"].as_i64() == Some(iv(b, "at"))
            && ev["prev_hash"].as_str() == Some(sv(b, "prev_hash"))
            && ev["events_before"].as_i64() == Some(iv(b, "events_before"))
            && ev["signature"].as_str() == Some(sv(b, "signature"))
            && row.prev_hash == sv(b, "prev_hash");
        let message = crate::roles::break_message(
            id,
            person,
            sv(b, "new_person_id"),
            sv(b, "new_key"),
            sv(b, "reason"),
            iv(b, "at"),
            sv(b, "prev_hash"),
            iv(b, "events_before").max(0) as u64,
        );
        if !same || !crate::people::signature_valid(sv(b, "new_key"), &message, sv(b, "signature")) {
            return Err(format!(
                "The key break for {name} in {from_name}'s copy is not signed by the new key it names, or does not match its record. Nothing was combined."
            ));
        }
        if let Some(o) = our_breaks.iter().find(|o| sv(o, "person_id") == person) {
            return Err(format!(
                "Both copies continued {name} under a new key after a key break, with two different keys ({} in yours, {} in {from_name}'s). Folio cannot tell which one is {name}, so nothing was combined. Open the file as a separate copy and ask your instructor to confirm which key is theirs.",
                crate::people::fingerprint(sv(o, "new_key")),
                crate::people::fingerprint(sv(b, "new_key")),
            ));
        }
        if our_confirmed.iter().any(|o| sv(o, "person_id") == person) {
            return Err(format!(
                "In your copy {name}'s lost key was replaced and confirmed in person; in {from_name}'s copy {name} continued under another key after a key break. Folio cannot tell which one is {name}, so nothing was combined. Open the file as a separate copy."
            ));
        }
        carried.push(MergeCarried {
            kind: MergeCarriedKind::KeyBreak,
            id: id.to_string(),
            name,
            fingerprint: crate::people::fingerprint(sv(b, "new_key")),
            at: iv(b, "at"),
            reason: sv(b, "reason").to_string(),
            comments: 0,
            already_here: false,
        });
    }

    // Instructor feedback.
    let our_imports = read_table(ours, "feedback_imports").map_err(e)?;
    let our_members = read_table(ours, "members").map_err(e)?;
    let mut import_map: HashMap<String, String> = HashMap::new();
    let mut comment_map: HashMap<String, String> = HashMap::new();
    // Words each instructor comment may hold: those the signed files placed on it.
    let mut allowed: HashMap<String, HashSet<String>> = HashMap::new();
    let add_allowed = |imp: &Map<String, Value>, allowed: &mut HashMap<String, HashSet<String>>| {
        let placed: Vec<crate::feedback::import::Placed> =
            serde_json::from_str(sv(imp, "placement")).unwrap_or_default();
        for p in placed {
            if let Some(c) = p.comment_id {
                allowed.entry(c).or_default().insert(p.text);
            }
        }
    };
    for imp in &our_imports {
        add_allowed(imp, &mut allowed);
    }
    for imp in rows_of(theirs, "feedback_imports") {
        let id = sv(imp, "id");
        if let Some(o) = our_imports.iter().find(|o| sv(o, "id") == id) {
            if o != imp {
                return Err(format!(
                    "{from_name}'s copy holds instructor feedback that differs from the same feedback in yours: one of the two was changed. Nothing was combined."
                ));
            }
            continue;
        }
        let name = sv(imp, "instructor_name").to_string();
        let forged = || {
            format!(
                "The instructor feedback from {} in {from_name}'s copy does not match {} signature or its record: it was changed after it was opened. Nothing was combined.",
                if name.is_empty() { "an instructor" } else { name.as_str() },
                if name.is_empty() { "the instructor's" } else { "their" },
            )
        };
        let signed = crate::feedback::file::Signed {
            content: sv(imp, "content").to_string(),
            signature: sv(imp, "signature").to_string(),
        };
        let content = crate::feedback::file::verify(&signed).map_err(|_| forged())?;
        let Some((ev, _)) = events("feedback.imported", id) else {
            return Err(forged());
        };
        if content.project_id != project_id
            || content.instructor.public_key != sv(imp, "instructor_key")
            || content.fingerprint != sv(imp, "submission_fingerprint")
            || ev["file_sha256"].as_str() != Some(sv(imp, "file_sha256"))
            || ev["instructor_fingerprint"].as_str()
                != Some(crate::people::fingerprint(sv(imp, "instructor_key")).as_str())
            || ev["instructor_person"].as_str() != Some(sv(imp, "instructor_person"))
        {
            return Err(forged());
        }
        // One instructor, one key: here or in the group.
        let person = sv(imp, "instructor_person");
        let key = sv(imp, "instructor_key");
        let other_key = our_imports
            .iter()
            .find(|o| sv(o, "instructor_person") == person && sv(o, "instructor_key") != key)
            .map(|o| sv(o, "instructor_key").to_string())
            .or_else(|| {
                our_members
                    .iter()
                    .find(|m| sv(m, "person_id") == person && sv(m, "public_key") != key)
                    .map(|m| sv(m, "public_key").to_string())
            });
        if let Some(k) = other_key {
            return Err(format!(
                "The feedback from {name} in {from_name}'s copy is signed with a different key ({}) from the one your copy holds for them ({}). Ask your instructor which key is theirs. Nothing was combined.",
                crate::people::fingerprint(key),
                crate::people::fingerprint(&k),
            ));
        }
        let placed: Vec<crate::feedback::import::Placed> =
            serde_json::from_str(sv(imp, "placement")).map_err(|_| forged())?;
        let n_placed = placed.iter().filter(|p| p.comment_id.is_some()).count() as u32;
        let dup = our_imports
            .iter()
            .find(|o| sv(o, "file_sha256") == sv(imp, "file_sha256"));
        if let Some(o) = dup {
            // The same file, opened in both copies: kept once (ours).
            import_map.insert(id.to_string(), sv(o, "id").to_string());
            let ours_placed: Vec<crate::feedback::import::Placed> =
                serde_json::from_str(sv(o, "placement")).unwrap_or_default();
            for p in &placed {
                let (Some(theirs_c), Some(ours_c)) = (
                    p.comment_id.as_ref(),
                    ours_placed
                        .iter()
                        .find(|q| q.item == p.item)
                        .and_then(|q| q.comment_id.as_ref()),
                ) else {
                    continue;
                };
                comment_map.insert(theirs_c.clone(), ours_c.clone());
            }
        }
        add_allowed(imp, &mut allowed);
        carried.push(MergeCarried {
            kind: MergeCarriedKind::Feedback,
            id: id.to_string(),
            name,
            fingerprint: crate::people::fingerprint(key),
            at: content.made_at,
            reason: String::new(),
            comments: n_placed,
            already_here: dup.is_some(),
        });
    }
    // Every instructor comment of the other copy holds words a signed file placed on it, and is
    // written by the instructor its import names.
    let imports_by_id: HashMap<String, &Map<String, Value>> = rows_of(theirs, "feedback_imports")
        .iter()
        .chain(our_imports.iter())
        .map(|i| (sv(i, "id").to_string(), i))
        .collect();
    let our_comment_ids: HashSet<String> = read_table(ours, "paper_comments")
        .map_err(e)?
        .iter()
        .map(|c| sv(c, "id").to_string())
        .collect();
    let mut instructor_comments: HashMap<String, String> = HashMap::new();
    for c in rows_of(theirs, "paper_comments") {
        if sv(c, "source") != "instructor_feedback" {
            continue;
        }
        let id = sv(c, "id");
        let imp = imports_by_id.get(sv(c, "feedback_import"));
        let ok = imp.is_some_and(|i| sv(i, "instructor_person") == sv(c, "person_id"))
            && allowed.get(id).is_some_and(|t| t.contains(sv(c, "text")));
        if !ok {
            return Err(format!(
                "An instructor comment in {from_name}'s copy is not one the instructor's signed feedback placed (its words or its writer were changed). Nothing was combined."
            ));
        }
        instructor_comments.insert(id.to_string(), sv(c, "person_id").to_string());
    }
    // An instructor comment's later words come only from the instructor (a later signed file).
    for ed in rows_of(theirs, "paper_comment_edits") {
        if let Some(person) = instructor_comments.get(sv(ed, "comment_id")) {
            let ok = sv(ed, "person_id") == person
                && allowed
                    .get(sv(ed, "comment_id"))
                    .is_some_and(|t| t.contains(sv(ed, "text")));
            if !ok {
                return Err(format!(
                    "An instructor comment in {from_name}'s copy was changed by someone other than the instructor. Nothing was combined."
                ));
            }
        }
    }
    // Fold a file opened in both copies into ours.
    if !import_map.is_empty() {
        if let Some(rows) = side.rows.get_mut("feedback_imports") {
            rows.retain(|r| !import_map.contains_key(sv(r, "id")));
        }
        if let Some(rows) = side.rows.get_mut("paper_comments") {
            rows.retain(|r| !comment_map.contains_key(sv(r, "id")) || our_comment_ids.contains(sv(r, "id")));
            for r in rows.iter_mut() {
                if let Some(to) = import_map.get(sv(r, "feedback_import")) {
                    r.insert("feedback_import".into(), Value::String(to.clone()));
                }
            }
        }
        // An instructor comment's edits come only from signed files, which ours holds too.
        if let Some(rows) = side.rows.get_mut("paper_comment_edits") {
            rows.retain(|r| !comment_map.contains_key(sv(r, "comment_id")));
        }
        for table in ["paper_comment_replies", "paper_comment_reply_edits"] {
            if let Some(rows) = side.rows.get_mut(table) {
                for r in rows.iter_mut() {
                    if let Some(to) = comment_map.get(sv(r, "comment_id")) {
                        r.insert("comment_id".into(), Value::String(to.clone()));
                    }
                }
            }
        }
    }
    let (files, reanchored, kept, asset_map) = join_files(ours, theirs, &mut side, from_name)?;
    Ok(Prepared {
        side,
        carried,
        files,
        reanchored,
        kept,
        asset_map,
    })
}

type Joined = (
    Vec<FileJoined>,
    Vec<Reanchored>,
    Vec<MergeKept>,
    HashMap<String, String>,
);

fn valid_sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Columns of the other copy's rows that name files.
const ASSET_COLUMNS: &[&str] = &["asset_id", "merged_asset"];
/// Columns holding a JSON list of file ids.
const ASSET_LIST_COLUMNS: &[&str] = &["asset_ids", "compared"];

/// Files (ADR-0079), content-addressed: a file both copies hold (the same SHA-256) is stored
/// once, as this copy's, and the other copy's id for it is followed to this copy's in every row
/// (and, in `apply_doc`, in pictures of the paper). What Folio read from such a file stays this
/// copy's reading. Each new highlight and piece of evidence of the other copy must point at the
/// same words in this copy's reading of its file: placed again where the words are found once,
/// refused otherwise. One file id with two different contents is refused (one was changed).
fn join_files(ours: &Connection, theirs: &Side, side: &mut Side, from_name: &str) -> Result<Joined, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let our_assets = read_table(ours, "assets").map_err(e)?;
    let our_by_id: HashMap<&str, &Map<String, Value>> = our_assets.iter().map(|a| (sv(a, "id"), a)).collect();
    let our_by_sha: HashMap<&str, &Map<String, Value>> =
        our_assets.iter().map(|a| (sv(a, "sha256"), a)).collect();
    let their_by_id: HashMap<&str, &Map<String, Value>> = rows_of(theirs, "assets")
        .iter()
        .map(|a| (sv(a, "id"), a))
        .collect();
    let mut files = Vec::new();
    let mut kept = Vec::new();
    let mut map: HashMap<String, String> = HashMap::new();
    for a in rows_of(theirs, "assets") {
        let (id, sha, name) = (sv(a, "id"), sv(a, "sha256"), sv(a, "name"));
        if !valid_sha(sha) {
            return Err(format!(
                "A file in {from_name}'s copy (“{name}”) has no valid fingerprint: it was changed by hand. Nothing was combined."
            ));
        }
        if let Some(o) = our_by_id.get(id) {
            if sv(o, "sha256") != sha {
                return Err(format!(
                    "The file “{name}” holds different contents in the two copies under the same record: one of them was changed. Nothing was combined. Open the file as a separate copy."
                ));
            }
            continue;
        }
        if let Some(o) = our_by_sha.get(sha) {
            let ours_name = sv(o, "name").to_string();
            if ours_name != name {
                kept.push(MergeKept {
                    kind: "Files".into(),
                    kind_key: "files".into(),
                    label: format!("“{ours_name}”"),
                    why: format!(
                        "The same file (identical contents) is in both copies, named “{name}” in {from_name}'s. It is stored once, under the name it has in yours; everything {from_name} did with it now points to it."
                    ),
                });
            }
            map.insert(id.to_string(), sv(o, "id").to_string());
            files.push(FileJoined {
                theirs_id: id.to_string(),
                ours_id: sv(o, "id").to_string(),
                sha256: sha.to_string(),
                theirs_name: name.to_string(),
                ours_name,
            });
        }
    }
    // Follow the other copy's ids to this copy's.
    let derived: HashSet<&str> = SPECS
        .iter()
        .filter(|s| s.kind_key == "files" && s.table != "assets")
        .map(|s| s.table)
        .collect();
    for (table, rows) in side.rows.iter_mut() {
        if table == "assets" {
            rows.retain(|r| !map.contains_key(sv(r, "id")));
            continue;
        }
        if derived.contains(table.as_str()) {
            // This copy's reading of a file both hold is the one kept.
            rows.retain(|r| !map.contains_key(sv(r, "asset_id")));
            continue;
        }
        for r in rows.iter_mut() {
            for c in ASSET_COLUMNS {
                if let Some(to) = map.get(sv(r, c)) {
                    r.insert((*c).to_string(), Value::String(to.clone()));
                }
            }
            for c in ASSET_LIST_COLUMNS {
                let Ok(Value::Array(list)) = serde_json::from_str::<Value>(sv(r, c)) else {
                    continue;
                };
                if !list
                    .iter()
                    .any(|v| v.as_str().is_some_and(|s| map.contains_key(s)))
                {
                    continue;
                }
                let list: Vec<Value> = list
                    .into_iter()
                    .map(|v| match v.as_str().and_then(|s| map.get(s)) {
                        Some(to) => Value::String(to.clone()),
                        None => v,
                    })
                    .collect();
                r.insert((*c).to_string(), Value::String(Value::Array(list).to_string()));
            }
        }
    }
    // Anchors: each new highlight and piece of evidence on a file read differently here.
    let back: HashMap<&str, &str> = map.iter().map(|(t, o)| (o.as_str(), t.as_str())).collect();
    let mut reanchored = Vec::new();
    for (table, kind) in [("highlights", "Highlight"), ("evidence", "Evidence")] {
        let ours_ids: HashSet<String> = if table_exists(ours, table) {
            read_table(ours, table)
                .map_err(e)?
                .iter()
                .map(|r| sv(r, "id").to_string())
                .collect()
        } else {
            continue;
        };
        let Some(rows) = side.rows.get_mut(table) else {
            continue;
        };
        for r in rows.iter_mut() {
            if ours_ids.contains(sv(r, "id")) {
                continue;
            }
            let asset = sv(r, "asset_id").to_string();
            let (Some(cs), Some(ce)) = (
                r.get("char_start").and_then(Value::as_i64),
                r.get("char_end").and_then(Value::as_i64),
            ) else {
                continue;
            };
            let Some(o) = our_by_id.get(asset.as_str()) else {
                continue; // a file new to this copy: it comes with its own reading
            };
            let orig = back.get(asset.as_str()).copied().unwrap_or(asset.as_str());
            let our_text = sv(o, "text");
            let their_text = their_by_id.get(orig).map(|a| sv(a, "text")).unwrap_or("");
            if our_text == their_text {
                continue;
            }
            let slice = |t: &str| -> Option<String> {
                let (a, b) = (usize::try_from(cs).ok()?, usize::try_from(ce).ok()?);
                (a < b).then(|| t.chars().skip(a).take(b - a).collect::<String>())
            };
            let words = slice(their_text)
                .filter(|w| !w.is_empty())
                .or_else(|| (table == "highlights").then(|| sv(r, "text").to_string()))
                .unwrap_or_default();
            if words.is_empty() || slice(our_text).as_deref() == Some(words.as_str()) {
                continue;
            }
            let file = sv(o, "name");
            let first: String = words.chars().take(60).collect();
            let found: Vec<usize> = our_text.match_indices(words.as_str()).map(|(i, _)| i).collect();
            if found.len() != 1 {
                return Err(format!(
                    "{kind} “{first}” in {from_name}'s copy points to words of “{file}” that Folio read differently in your copy, and they are {} in yours, so it cannot be placed on the right words. Nothing was combined. Ask Folio to look at the file again (Source details, Look again) in one copy so both read it the same way, then pass it again.",
                    if found.is_empty() { "not found" } else { "found more than once" }
                ));
            }
            let ns = our_text[..found[0]].chars().count() as i64;
            let ne = ns + words.chars().count() as i64;
            let nl = |t: &str, upto: i64| {
                t.chars()
                    .take(upto.max(0) as usize)
                    .filter(|c| *c == '\n')
                    .count() as i64
            };
            for (c, v) in [("char_start", ns), ("char_end", ne)] {
                r.insert(c.into(), json!(v));
            }
            if let Some(ls) = r.get("line_start").and_then(Value::as_i64) {
                let shift = nl(our_text, ns) - nl(their_text, cs);
                let le = r.get("line_end").and_then(Value::as_i64).unwrap_or(ls);
                r.insert("line_start".into(), json!((ls + shift).max(1)));
                r.insert("line_end".into(), json!((le + shift).max(1)));
            }
            reanchored.push(Reanchored {
                kind: kind.to_string(),
                id: sv(r, "id").to_string(),
                asset_id: asset,
                from: (cs, ce),
                to: (ns, ne),
            });
        }
    }
    Ok((files, reanchored, kept, map))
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
                "session_id",
                "asset_id",
                "concept_id",
                "note_id",
                "highlight_id",
                "run_id",
                "from_id",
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
    /// A row new in the other copy that replaces one removed here: added only if the student
    /// takes the other copy's version (table, decision key, row).
    DecideInsert(&'static str, String, Map<String, Value>),
}

fn describe(row: &Map<String, Value>, cols: &[String]) -> String {
    cols.iter()
        .filter_map(|c| {
            let v = row.get(c)?;
            let s = match v {
                Value::String(s) => s.chars().take(160).collect::<String>(),
                Value::Null => "—".into(),
                Value::Object(o) if o.contains_key(BLOB) => "(picture or data)".into(),
                v => v.to_string(),
            };
            Some(format!("{}: {s}", c.replace('_', " ")))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Is this row removed (for kinds whose removal is final)?
fn is_removed(spec: &Spec, row: &Map<String, Value>) -> bool {
    spec.removed
        .first()
        .is_some_and(|c| row.get(*c).is_some_and(|v| !v.is_null()))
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
        "evidence"
        | "claims"
        | "paper_comments"
        | "learning_entries"
        | "highlights"
        | "source_notes"
        | "questions"
        | "ai_suggestions"
        | "connection_suggestions" => short(s("text")),
        "concepts" => short(s("term")),
        "assets" => short(s("name")),
        "ai_sessions" => format!("{} ({})", s("model_name"), s("mode")),
        "code_runs" => format!("{} {}", s("language"), s("id")),
        "learning_links" => format!("{} → {}", s("from_id"), s("target_id")),
        "position_suggestions" => short(s("note")),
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
    /// What the other copy holds differently that stays as it is here.
    pub kept: Vec<MergeKept>,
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
    from_name: &str,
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
    let mut tally = Tally::default();
    let mut item_conflicts = Vec::new();
    let mut kept: Vec<MergeKept> = Vec::new();
    let mut ops = Vec::new();
    // Who made each record in the other copy (its own events' actors: never attributed again).
    // Work Folio did in the background for someone (a file read after they imported it) is
    // theirs through the request it answered (its correlation id names that request or the
    // task the person queued), never the combiner's.
    let user_of = |r: &StoredRow| match serde_json::from_str::<Actor>(&r.actor) {
        Ok(Actor::User { person: Some(p) }) => Some(p.to_string()),
        _ => None,
    };
    let mut by_request: HashMap<&str, String> = HashMap::new();
    for r in theirs_after {
        if let Some(p) = user_of(r) {
            if let Some(task) = r.record_id.as_deref().filter(|_| r.event_type == "task.queued") {
                by_request.entry(task).or_insert_with(|| p.clone());
            }
            by_request.entry(r.correlation_id.as_str()).or_insert(p);
        }
    }
    let mut author_of: HashMap<String, String> = HashMap::new();
    for r in theirs_after {
        let Some(id) = &r.record_id else {
            continue;
        };
        if let Some(p) = user_of(r).or_else(|| by_request.get(r.correlation_id.as_str()).cloned()) {
            author_of.entry(id.clone()).or_insert(p);
        }
    }
    let mut names: HashMap<String, String> = HashMap::new();
    let mut author = |row: &Map<String, Value>, spec: &Spec| -> Option<String> {
        let id = spec
            .touch
            .first()
            .or(spec.key.first())
            .map(|c| sv(row, c).to_string())?;
        let p = author_of.get(&id)?;
        Some(
            names
                .entry(p.clone())
                .or_insert_with(|| member_name(ours, theirs, p))
                .clone(),
        )
    };
    // An AI session deleted in one copy and continued in the other: Folio will neither bring
    // back what was deleted nor delete what was added since.
    if table_exists(ours, "ai_sessions") {
        let ours_s = read_table(ours, "ai_sessions").map_err(e)?;
        for t in rows_of(theirs, "ai_sessions") {
            let id = sv(t, "id");
            let Some(o) = ours_s.iter().find(|o| sv(o, "id") == id) else {
                continue;
            };
            let (td, od) = (
                t.get("deleted_at").is_some_and(|v| !v.is_null()),
                o.get("deleted_at").is_some_and(|v| !v.is_null()),
            );
            let label = label_of("ai_sessions", o);
            if td && !od && touched_o.contains(id) {
                return Err(format!(
                    "{from_name} deleted the AI session {label} in their copy while it went on in yours. Folio will not bring back what they deleted, nor delete what was added in yours, so nothing was combined. Delete that session in your copy too and combine again, or open the file as a separate copy."
                ));
            }
            if od && !td && touched_t.contains(id) {
                return Err(format!(
                    "You deleted the AI session {label} in your copy while it went on in {from_name}'s. Folio will not bring back what you deleted, nor delete what was added in theirs, so nothing was combined. Ask {from_name} to delete it in their copy too and pass it again, or open the file as a separate copy."
                ));
            }
        }
    }
    // Rows new in the other copy that replace one removed here (a connection relabelled there,
    // removed here): the student chooses.
    let mut replacing: HashMap<(&'static str, String), Map<String, Value>> = HashMap::new();
    for (table, col, on_new) in [
        ("learning_links", "replaces", true),
        ("claim_links", "replaced_by", false),
    ] {
        if !table_exists(ours, table) {
            continue;
        }
        let ours_rows = read_table(ours, table).map_err(e)?;
        let spec = SPECS.iter().find(|s| s.table == table).expect("spec");
        let ours_by: HashMap<&str, &Map<String, Value>> =
            ours_rows.iter().map(|r| (sv(r, "id"), r)).collect();
        for r in rows_of(theirs, table) {
            // (the removed row, the new row that replaces it)
            let (old, new) = if on_new {
                (sv(r, col), sv(r, "id"))
            } else {
                (sv(r, "id"), sv(r, col))
            };
            if old.is_empty() || new.is_empty() || ours_by.contains_key(new) {
                continue;
            }
            let Some(o) = ours_by.get(old) else {
                continue;
            };
            let replaced_here = !on_new && sv(o, col) == new;
            if is_removed(spec, o) && touched_o.contains(old) && !replaced_here {
                replacing.insert((table, new.to_string()), (*o).clone());
            }
        }
    }
    // Replies of the other copy numbered again here: (comment, their number) → ours.
    let mut reseq: HashMap<(String, i64), i64> = HashMap::new();
    for spec in SPECS {
        if !table_exists(ours, spec.table) {
            continue;
        }
        let ours_rows = read_table(ours, spec.table).map_err(e)?;
        let Some(their_rows) = theirs.rows.get(spec.table) else {
            continue;
        };
        let cols: HashSet<String> = columns(ours, spec.table).map_err(e)?.into_iter().collect();
        match spec.mode {
            Mode::Content => {
                let have: HashSet<String> = ours_rows.iter().map(content_key).collect();
                for r in their_rows {
                    if !have.contains(&content_key(r)) {
                        let mut r = r.clone();
                        r.remove("seq");
                        r.retain(|k, _| cols.contains(k));
                        ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                        tally.bump(spec, 0, None);
                    }
                }
            }
            Mode::Replies => {
                let parent = spec.parent;
                let mut by_key: HashMap<String, &Map<String, Value>> = HashMap::new();
                let mut next: HashMap<String, i64> = HashMap::new();
                for r in &ours_rows {
                    by_key.insert(key_of(r, spec.key), r);
                    let n = next.entry(sv(r, parent).to_string()).or_insert(0);
                    *n = (*n).max(iv(r, "seq"));
                }
                let texts: HashSet<(String, String)> = ours_rows
                    .iter()
                    .map(|r| (sv(r, parent).to_string(), sv(r, "text").to_string()))
                    .collect();
                let replies = spec.table == "paper_comment_replies";
                for r in their_rows {
                    let k = key_of(r, spec.key);
                    let c = sv(r, parent).to_string();
                    let text = sv(r, "text").to_string();
                    let their_seq = iv(r, "seq");
                    match by_key.get(&k) {
                        Some(o) if *o == r => {}
                        _ if texts.contains(&(c.clone(), text.clone())) => {
                            // The same words are here already: a reply's edits follow ours.
                            if replies {
                                if let Some(o) = ours_rows
                                    .iter()
                                    .find(|o| sv(o, parent) == c && sv(o, "text") == text)
                                {
                                    reseq.insert((c.clone(), their_seq), iv(o, "seq"));
                                }
                            }
                        }
                        Some(_) => {
                            let n = next.entry(c.clone()).or_insert(0);
                            *n += 1;
                            if replies {
                                reseq.insert((c.clone(), their_seq), *n);
                            }
                            let mut r = r.clone();
                            r.insert("seq".into(), json!(*n));
                            r.retain(|k, _| cols.contains(k));
                            ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                            tally.bump(spec, 0, None);
                        }
                        None => {
                            let n = next.entry(c).or_insert(0);
                            *n = (*n).max(their_seq);
                            let mut r = r.clone();
                            r.retain(|k, _| cols.contains(k));
                            ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                            tally.bump(spec, 0, None);
                        }
                    }
                }
            }
            Mode::KeepOurs if spec.table == "paper_comment_reply_edits" => {
                // A reply numbered again here takes its edits with it; an edit of the same reply
                // made on both sides with other words is added after (never dropped).
                let mut next: HashMap<(String, i64), i64> = HashMap::new();
                let mut have: HashSet<(String, i64, String)> = HashSet::new();
                for o in &ours_rows {
                    let c = sv(o, "comment_id").to_string();
                    let rs = iv(o, "reply_seq");
                    let n = next.entry((c.clone(), rs)).or_insert(0);
                    *n = (*n).max(iv(o, "seq"));
                    have.insert((c, rs, sv(o, "text").to_string()));
                }
                for r in their_rows {
                    let mut r = r.clone();
                    r.retain(|c, _| cols.contains(c));
                    let c = sv(&r, "comment_id").to_string();
                    let rs = iv(&r, "reply_seq");
                    let rs = reseq.get(&(c.clone(), rs)).copied().unwrap_or(rs);
                    let t = sv(&r, "text").to_string();
                    if !have.insert((c.clone(), rs, t)) {
                        continue;
                    }
                    let n = next.entry((c, rs)).or_insert(0);
                    *n += 1;
                    r.insert("reply_seq".into(), json!(rs));
                    r.insert("seq".into(), json!(*n));
                    ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                    tally.bump(spec, 0, None);
                }
            }
            Mode::Items | Mode::KeepOurs => {
                let by_key: HashMap<String, &Map<String, Value>> =
                    ours_rows.iter().map(|r| (key_of(r, spec.key), r)).collect();
                for r in their_rows {
                    let k = key_of(r, spec.key);
                    let mut r = r.clone();
                    r.retain(|c, _| cols.contains(c));
                    let Some(o) = by_key.get(&k) else {
                        if let Some(x) = replacing.get(&(spec.table, k.clone())) {
                            let key = format!("i:{}:{k}", spec.table);
                            let shown: Vec<String> = r
                                .keys()
                                .filter(|c| {
                                    !matches!(c.as_str(), "id" | "created_at" | "updated_at" | "revision")
                                })
                                .cloned()
                                .collect();
                            let gone: Vec<String> = spec.removed.iter().map(|c| c.to_string()).collect();
                            item_conflicts.push(MergeItemConflict {
                                key: key.clone(),
                                kind: spec.kind.to_string(),
                                kind_key: spec.kind_key.to_string(),
                                label: label_of(spec.table, x),
                                ours: format!("Removed in your copy ({})", describe(x, &gone)),
                                theirs: describe(&r, &shown),
                                removed_in: Some("ours".into()),
                            });
                            ops.push((spec.after_docs, RowOp::DecideInsert(spec.table, key, r)));
                            continue;
                        }
                        let who = author(&r, spec);
                        ops.push((spec.after_docs, RowOp::Insert(spec.table, r)));
                        tally.bump(spec, 0, who);
                        continue;
                    };
                    if **o == r {
                        continue;
                    }
                    // A connection's decision is made once (the store keeps it): decided
                    // differently in both copies, the decision here stands, and is shown.
                    let decided_here = spec.table == "learning_links"
                        && sv(o, "state") != "proposed"
                        && sv(o, "state") != sv(&r, "state");
                    if spec.mode == Mode::KeepOurs || decided_here {
                        if !spec.kind.is_empty() {
                            tally.bump(spec, 2, None);
                            kept.push(MergeKept {
                                kind: spec.kind.to_string(),
                                kind_key: spec.kind_key.to_string(),
                                label: label_of(spec.table, o),
                                why: if decided_here {
                                    format!("Decided in both copies, differently ({} in yours, {} in {from_name}'s). A decision on a suggested connection is made once, so yours stands; theirs stays in their record, kept whole with this combination.", sv(o, "state"), sv(&r, "state"))
                                } else if spec.table == "assets" {
                                    "Folio read this file differently in the two copies; the reading in your copy is kept. Ask Folio to look at the file again (Source details, Look again) for a fresh reading.".into()
                                } else {
                                    format!("Recorded once and never changed: your copy's version is kept, and {from_name}'s stays in their record, kept whole with this combination.")
                                },
                            });
                        }
                        continue;
                    }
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
                    // What the student compares: the changed words and settings, not the
                    // bookkeeping (when, which revision), which still goes with the choice.
                    let names: Vec<String> = {
                        let all: Vec<String> = diff.iter().map(|(c, _)| c.clone()).collect();
                        let shown: Vec<String> = all
                            .iter()
                            .filter(|c| !matches!(c.as_str(), "updated_at" | "revision"))
                            .cloned()
                            .collect();
                        if shown.is_empty() {
                            all
                        } else {
                            shown
                        }
                    };
                    let key = format!("i:{}:{k}", spec.table);
                    if !spec.removed.is_empty() {
                        let (o_rem, t_rem) = (is_removed(spec, o), is_removed(spec, &r));
                        if o_rem && t_rem {
                            continue;
                        }
                        if o_rem {
                            if by_t {
                                tally.bump(spec, 2, None);
                                kept.push(MergeKept {
                                    kind: spec.kind.to_string(),
                                    kind_key: spec.kind_key.to_string(),
                                    label: label_of(spec.table, o),
                                    why: format!("Removed in your copy and changed in {from_name}'s. A removal is final, so it stays removed; their change stays in their record, kept whole with this combination."),
                                });
                            }
                            continue;
                        }
                        if t_rem {
                            // Only the removal is taken: what this copy changed is kept with it.
                            let gone: Vec<(String, Value)> = diff
                                .iter()
                                .filter(|(c, _)| spec.removed.contains(&c.as_str()) || c == "updated_at")
                                .cloned()
                                .collect();
                            if by_t && !by_o {
                                ops.push((spec.after_docs, RowOp::Update(spec.table, keys, gone)));
                                tally.bump(spec, 1, None);
                            } else {
                                let cols_gone: Vec<String> =
                                    spec.removed.iter().map(|c| c.to_string()).collect();
                                let changed: Vec<String> = names
                                    .iter()
                                    .filter(|c| {
                                        !spec.removed.contains(&c.as_str()) && c.as_str() != "updated_at"
                                    })
                                    .cloned()
                                    .collect();
                                item_conflicts.push(MergeItemConflict {
                                    key: key.clone(),
                                    kind: spec.kind.to_string(),
                                    kind_key: spec.kind_key.to_string(),
                                    label: label_of(spec.table, o),
                                    ours: describe(o, &changed),
                                    theirs: format!("Removed ({})", describe(&r, &cols_gone)),
                                    removed_in: Some("theirs".into()),
                                });
                                ops.push((spec.after_docs, RowOp::Decide(spec.table, key, keys, gone)));
                            }
                            continue;
                        }
                    }
                    if by_t && !by_o {
                        ops.push((spec.after_docs, RowOp::Update(spec.table, keys, diff)));
                        tally.bump(spec, 1, None);
                    } else if by_o && !by_t {
                        // Changed here only: kept.
                    } else {
                        item_conflicts.push(MergeItemConflict {
                            key: key.clone(),
                            kind: spec.kind.to_string(),
                            kind_key: spec.kind_key.to_string(),
                            label: label_of(spec.table, o),
                            ours: describe(o, &names),
                            theirs: describe(&r, &names),
                            removed_in: None,
                        });
                        ops.push((spec.after_docs, RowOp::Decide(spec.table, key, keys, diff)));
                    }
                }
            }
        }
    }
    // A note's new words go in only after its earlier words are kept (the store checks it), so
    // changes to notes run after the notes' earlier wordings came in.
    let (notes, mut rest): (Vec<_>, Vec<_>) = ops.into_iter().partition(|(_, op)| {
        matches!(
            op,
            RowOp::Update("source_notes", ..) | RowOp::Decide("source_notes", ..)
        )
    });
    rest.extend(notes);
    let ops = rest;
    for d in &documents {
        if d.name_conflict {
            item_conflicts.push(MergeItemConflict {
                key: format!("name:{}", d.id),
                kind: "Paper title".into(),
                kind_key: "paper_title".into(),
                label: d.title.clone(),
                ours: d.ours.as_ref().map(|x| x.name.clone()).unwrap_or_default(),
                theirs: d.theirs.as_ref().map(|x| x.name.clone()).unwrap_or_default(),
                removed_in: None,
            });
        }
        if d.settings_conflict {
            item_conflicts.push(MergeItemConflict {
                key: format!("settings:{}", d.id),
                kind: "Paper settings (style, title page, layout)".into(),
                kind_key: "paper_settings".into(),
                label: d.title.clone(),
                ours: settings_words(d.ours.as_ref()),
                theirs: settings_words(d.theirs.as_ref()),
                removed_in: None,
            });
        }
    }
    Ok(Computed {
        documents,
        items: tally.list,
        item_conflicts,
        kept,
        ops,
    })
}

/// Items counted per kind, in the order of `SPECS`.
#[derive(Default)]
struct Tally {
    list: Vec<MergeItemCount>,
}

impl Tally {
    /// Count one row of `spec`'s kind: 0 added, 1 taken, 2 kept as it is here.
    fn bump(&mut self, spec: &Spec, what: u8, author: Option<String>) {
        if spec.kind.is_empty() {
            return;
        }
        let i = match self.list.iter().position(|c| c.kind_key == spec.kind_key) {
            Some(i) => i,
            None => {
                self.list.push(MergeItemCount {
                    kind: spec.kind.to_string(),
                    kind_key: spec.kind_key.to_string(),
                    added: 0,
                    taken: 0,
                    kept: 0,
                    authors: Vec::new(),
                });
                self.list.len() - 1
            }
        };
        let c = &mut self.list[i];
        match what {
            0 => c.added += 1,
            1 => c.taken += 1,
            _ => c.kept += 1,
        }
        if let Some(a) = author {
            if !c.authors.contains(&a) {
                c.authors.push(a);
            }
        }
    }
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
        Value::Object(o) if o.len() == 1 && o.contains_key(BLOB) => {
            match o[BLOB].as_str().and_then(|h| hex::decode(h).ok()) {
                Some(b) => V::Blob(b),
                None => V::Null,
            }
        }
        v => V::Text(v.to_string()),
    }
}

fn run_op(conn: &Connection, op: &RowOp, choice: Option<MergeChoice>) -> rusqlite::Result<()> {
    match op {
        RowOp::DecideInsert(_, _, _) if choice != Some(MergeChoice::Theirs) => {}
        RowOp::Insert(table, row) | RowOp::DecideInsert(table, _, row) => {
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
            if *table == "source_notes" && diff.iter().any(|(c, _)| c == "text") {
                // The words this copy's note had are kept as its latest earlier wording.
                let (id, at) = (
                    keys.iter().find(|(c, _)| c == "id").map(|(_, v)| sql_value(v)),
                    diff.iter()
                        .find(|(c, _)| c == "updated_at")
                        .and_then(|(_, v)| v.as_i64())
                        .unwrap_or_else(csm::now_ms),
                );
                if let Some(id) = id {
                    conn.execute(
                        "INSERT INTO source_note_versions (note_id, seq, text, replaced_at)
                         SELECT n.id, COALESCE((SELECT MAX(seq) FROM source_note_versions WHERE note_id = n.id), 0) + 1, n.text, ?2
                         FROM source_notes n WHERE n.id = ?1 AND n.text IS NOT (
                             SELECT text FROM source_note_versions WHERE note_id = n.id ORDER BY seq DESC LIMIT 1)",
                        rusqlite::params![id, at],
                    )?;
                }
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
    let project = ctx.project_id().map(|x| x.to_string()).unwrap_or_default();
    let prepared =
        prepare(ctx.tx(), &project, &p.theirs, &p.branch, "the other member").map_err(|e| bad(ctx, &e))?;
    let c = compute(
        ctx.tx(),
        p.base_events,
        &ours_after,
        &prepared.side,
        &p.branch,
        "the other member",
    )
    .map_err(|e| bad(ctx, &e))?;
    // Every file new to this copy is in its store already (the host copied it from the received
    // file, checking its contents against its fingerprint): content-addressed, so nothing here
    // is overwritten.
    if let (Some(root), Some(pid)) = (ctx.data_root(), ctx.project_id()) {
        let store = crate::project::project_dir(root, pid).join("blobs");
        for a in rows_of(&prepared.side, "assets") {
            if sv(a, "retention") != "kept" {
                continue;
            }
            let ok = storage::BlobStore::open(&store)
                .and_then(|b| b.path_for(sv(a, "sha256")))
                .map(|path| path.is_file())
                .unwrap_or(false);
            if !ok {
                return Err(bad(
                    ctx,
                    &format!(
                        "The file “{}” from the other copy is not in this project's store.",
                        sv(a, "name")
                    ),
                ));
            }
        }
    }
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
            // Each kind taken in, with what was added, taken, kept as it is here, and who made
            // what was added (ADR-0079).
            "items": c.items,
            // Key breaks and instructor feedback carried across whole, named (ADR-0073).
            "carried": prepared.carried,
            // Files both copies hold, stored once; highlights and evidence placed again on the
            // same words; what stays as it is here and why (ADR-0079).
            "files": prepared.files,
            "reanchored": prepared.reanchored,
            "kept": c.kept.iter().chain(prepared.kept.iter()).collect::<Vec<_>>(),
        }),
    );
    // Rows, papers, then rows that refer to papers.
    for (_, op) in c.ops.iter().filter(|(a, _)| !a) {
        let choice = match op {
            RowOp::Decide(_, k, ..) | RowOp::DecideInsert(_, k, _) => {
                decided.get(k.as_str()).map(|d| d.choice)
            }
            _ => None,
        };
        run_op(ctx.tx(), op, choice)
            .map_err(|e| bad(ctx, &format!("Folio could not join one item ({e}).")))?;
    }
    let people = changers(&p.branch);
    let mut papers = 0u32;
    for d in &c.documents {
        papers += apply_doc(ctx, &p, d, &decided, &people, &prepared.asset_map)?;
    }
    for (_, op) in c.ops.iter().filter(|(a, _)| *a) {
        let choice = match op {
            RowOp::Decide(_, k, ..) | RowOp::DecideInsert(_, k, _) => {
                decided.get(k.as_str()).map(|d| d.choice)
            }
            _ => None,
        };
        run_op(ctx.tx(), op, choice)
            .map_err(|e| bad(ctx, &format!("Folio could not join one item ({e}).")))?;
    }
    Ok(
        json!({ "merge_id": p.merge_id, "papers": papers, "decisions": p.decisions.len(), "items": c.items, "carried": prepared.carried }),
    )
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
    asset_map: &HashMap<String, String>,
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
        if let Some((mut b, side)) = pick {
            if side == CombinedSide::Theirs && !asset_map.is_empty() {
                // A picture of a file both copies hold names this copy's id for it.
                follow_assets(&mut b, asset_map);
            }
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

/// Point pictures in a block at this copy's ids for files both copies hold.
fn follow_assets(node: &mut Value, map: &HashMap<String, String>) {
    if let Some(to) = node["attrs"]["assetId"].as_str().and_then(|a| map.get(a)) {
        node["attrs"]["assetId"] = Value::String(to.clone());
    }
    if let Some(list) = node.get_mut("content").and_then(Value::as_array_mut) {
        for c in list {
            follow_assets(c, map);
        }
    }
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
        // Files, AI sessions, code runs, concepts, highlights and exports are taken in now
        // (ADR-0079).
        for t in [
            "asset.imported",
            "asset.extraction_running",
            "task.queued",
            "ai.session.started",
            "ai.exchange.recorded",
            "code.run.recorded",
            "learning.concept_updated",
            "learning.link_relabelled",
            "research.highlight_added",
            "research.note_edited",
            "document.exported",
            "figure.captured",
        ] {
            assert!(refusal(&[row(t)], "Ben").is_none(), "{t}");
        }
        // What Folio still cannot combine is named, with what to do.
        let why = refusal(&[row("source.merged"), row("writing.dialect.changed")], "Ben").expect("refused");
        assert!(
            why.contains("sources joined into one")
                && why.contains("writing-check settings")
                && why.contains("separate copy"),
            "{why}"
        );
        let why = refusal(&[row("learning.review_sharing_set")], "Ben").expect("refused");
        assert!(why.contains("sharing setting"), "{why}");
    }

    // -----------------------------------------------------------------------------------------
    // Carried layers (ADR-0073): key breaks and instructor feedback, and forged ones refused.

    mod carried {
        use super::super::*;
        use ed25519_dalek::{Signer, SigningKey};

        const PROJECT: &str = "prj_test";

        fn key(n: u8) -> (SigningKey, String) {
            let k = SigningKey::from_bytes(&[n; 32]);
            let p = hex::encode(k.verifying_key().to_bytes());
            (k, p)
        }
        fn sign(k: &SigningKey, m: &[u8]) -> String {
            hex::encode(k.sign(m).to_bytes())
        }
        fn obj(v: Value) -> Map<String, Value> {
            v.as_object().cloned().expect("object")
        }
        fn event(t: &str, id: &str, prev: &str, payload: &Value) -> StoredRow {
            StoredRow {
                seq: 1,
                at: 1,
                actor: "{}".into(),
                command_type: t.into(),
                event_type: t.into(),
                record_id: Some(id.into()),
                revision: None,
                correlation_id: "c".into(),
                payload: payload.to_string(),
                prev_hash: prev.into(),
                hash: "h".into(),
            }
        }
        fn ours() -> Connection {
            let c = Connection::open_in_memory().expect("db");
            c.execute_batch(
                "CREATE TABLE members (person_id TEXT, display_name TEXT, public_key TEXT, role TEXT, joined_at INTEGER);
                 CREATE TABLE key_breaks (id TEXT, person_id TEXT, new_person_id TEXT, new_key TEXT, reason TEXT, at INTEGER,
                     events_before INTEGER, prev_hash TEXT, signature TEXT);
                 CREATE TABLE key_replacements (id TEXT, person_id TEXT, new_person_id TEXT, confirmed_by TEXT);
                 CREATE TABLE feedback_imports (id TEXT, file_sha256 TEXT, instructor_person TEXT, instructor_name TEXT,
                     instructor_key TEXT, instructor_fingerprint TEXT, submission_fingerprint TEXT, submission_events INTEGER,
                     found_at INTEGER, events_at_import INTEGER, made_at INTEGER, imported_at INTEGER, content TEXT,
                     signature TEXT, placement TEXT);
                 CREATE TABLE paper_comments (id TEXT, text TEXT, person_id TEXT, source TEXT, feedback_import TEXT);
                 INSERT INTO members VALUES ('per_ana', 'Ana Lima', 'aa', 'owner', 1);",
            )
            .expect("schema");
            c
        }
        fn side(rows: Vec<(&str, Vec<Map<String, Value>>)>) -> Side {
            Side {
                docs: Vec::new(),
                rows: rows.into_iter().map(|(t, r)| (t.to_string(), r)).collect(),
            }
        }

        /// A key break for Ana signed by `signer` over the given fields, and its event.
        fn a_break(id: &str, new_key_n: u8, signer_n: u8, reason: &str) -> (Map<String, Value>, StoredRow) {
            let (_, new_key) = key(new_key_n);
            let (signer, _) = key(signer_n);
            let m = crate::roles::break_message(id, "per_ana", "per_ana2", &new_key, reason, 5, "prev", 3);
            let sig = sign(&signer, &m);
            let row = json!({ "id": id, "person_id": "per_ana", "new_person_id": "per_ana2", "new_key": new_key,
                "reason": reason, "at": 5, "events_before": 3, "prev_hash": "prev", "signature": sig });
            let ev = event("member.key_break", id, "prev", &row);
            (obj(row), ev)
        }

        #[test]
        fn a_signed_key_break_is_carried_and_named() {
            let (row, ev) = a_break("kbr_1", 2, 2, "Laptop stolen");
            let p = prepare(
                &ours(),
                PROJECT,
                &side(vec![("key_breaks", vec![row])]),
                &[ev],
                "Ben",
            )
            .expect("carried");
            assert_eq!(p.carried.len(), 1);
            assert_eq!(p.carried[0].kind, MergeCarriedKind::KeyBreak);
            assert_eq!(p.carried[0].name, "Ana Lima");
            assert_eq!(p.carried[0].reason, "Laptop stolen");
            assert_eq!(p.carried[0].fingerprint, crate::people::fingerprint(&key(2).1));
        }

        #[test]
        fn forged_key_breaks_are_refused_with_the_reason() {
            // Signed by another key than the new one it names.
            let (row, ev) = a_break("kbr_1", 2, 9, "Laptop stolen");
            let e = prepare(
                &ours(),
                PROJECT,
                &side(vec![("key_breaks", vec![row])]),
                &[ev],
                "Ben",
            )
            .expect_err("forged");
            assert!(e.contains("not signed by the new key"), "{e}");
            // The reason changed in the table after it was recorded.
            let (mut row, ev) = a_break("kbr_1", 2, 2, "Laptop stolen");
            row.insert("reason".into(), json!("I just felt like it"));
            let e = prepare(
                &ours(),
                PROJECT,
                &side(vec![("key_breaks", vec![row])]),
                &[ev],
                "Ben",
            )
            .expect_err("forged");
            assert!(e.contains("does not match its record"), "{e}");
            // A break the record never shows.
            let (row, _) = a_break("kbr_1", 2, 2, "Laptop stolen");
            let e = prepare(
                &ours(),
                PROJECT,
                &side(vec![("key_breaks", vec![row])]),
                &[],
                "Ben",
            )
            .expect_err("forged");
            assert!(e.contains("record does not show"), "{e}");
        }

        #[test]
        fn two_different_breaks_for_one_member_are_refused() {
            let c = ours();
            let (mine, _) = a_break("kbr_mine", 3, 3, "Lost it");
            let cols: Vec<String> = mine.keys().cloned().collect();
            let vals: Vec<rusqlite::types::Value> = mine.values().map(sql_value).collect();
            c.execute(
                &format!(
                    "INSERT INTO key_breaks ({}) VALUES ({})",
                    cols.join(","),
                    vec!["?"; cols.len()].join(",")
                ),
                params_from_iter(vals),
            )
            .expect("ours");
            let (row, ev) = a_break("kbr_theirs", 2, 2, "Stolen");
            let e = prepare(
                &c,
                PROJECT,
                &side(vec![("key_breaks", vec![row.clone()])]),
                std::slice::from_ref(&ev),
                "Ben",
            )
            .expect_err("conflict");
            assert!(
                e.contains("Both copies continued Ana Lima") && e.contains("separate copy"),
                "{e}"
            );
            // A confirmed replacement here and a break there: also refused.
            let c = ours();
            c.execute(
                "INSERT INTO key_replacements VALUES ('krp_1', 'per_ana', 'per_ana3', 'per_ben')",
                [],
            )
            .expect("replacement");
            let e = prepare(&c, PROJECT, &side(vec![("key_breaks", vec![row])]), &[ev], "Ben")
                .expect_err("conflict");
            assert!(e.contains("replaced and confirmed"), "{e}");
        }

        /// A signed feedback file opened in the other copy: the import row, its event, and the
        /// instructor comment it placed.
        fn feedback(
            import: &str,
            comment: &str,
            sha: &str,
            text: &str,
            signer_n: u8,
            project: &str,
        ) -> (Map<String, Value>, StoredRow, Map<String, Value>) {
            let (_, ikey) = key(7);
            let (signer, _) = key(signer_n);
            let content = json!({
                "format": crate::feedback::file::FORMAT, "project_id": project, "fingerprint": "fp", "events": 9,
                "title": "Essay", "instructor": { "person_id": "per_rosa", "name": "Dr Rosa Reyes", "public_key": ikey },
                "made_at": 77, "comments": [{ "id": "fbi_1", "document_id": "doc_1", "segment_id": "seg_1", "start": 0,
                "end": 4, "quote": "Rain", "text": text }], "highlights": [], "rubric": null, "questions": []
            })
            .to_string();
            let sig = sign(&signer, &crate::feedback::file::message(&content));
            let placement =
                json!([{ "item": "fbi_1", "kind": "comment", "how": "exact", "comment_id": comment,
                "quote": "Rain", "text": text }])
                .to_string();
            let row = obj(
                json!({ "id": import, "file_sha256": sha, "instructor_person": "per_rosa",
                "instructor_name": "Dr Rosa Reyes", "instructor_key": ikey, "instructor_fingerprint": crate::people::fingerprint(&ikey),
                "submission_fingerprint": "fp", "submission_events": 9, "found_at": 9, "events_at_import": 9,
                "made_at": 77, "imported_at": 80, "content": content, "signature": sig, "placement": placement }),
            );
            let ev = event(
                "feedback.imported",
                import,
                "x",
                &json!({ "file_sha256": sha, "instructor_person": "per_rosa",
                    "instructor_fingerprint": crate::people::fingerprint(&ikey) }),
            );
            let c = obj(
                json!({ "id": comment, "text": text, "person_id": "per_rosa", "source": "instructor_feedback",
                "feedback_import": import }),
            );
            (row, ev, c)
        }

        #[test]
        fn signed_instructor_feedback_is_carried_as_its_own_layer() {
            let (imp, ev, c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            let p = prepare(
                &ours(),
                PROJECT,
                &side(vec![("feedback_imports", vec![imp]), ("paper_comments", vec![c])]),
                &[ev],
                "Ben",
            )
            .expect("carried");
            assert_eq!(p.carried.len(), 1);
            assert_eq!(p.carried[0].kind, MergeCarriedKind::Feedback);
            assert_eq!(p.carried[0].name, "Dr Rosa Reyes");
            assert_eq!(p.carried[0].comments, 1);
            assert!(!p.carried[0].already_here);
            // Kept whole: the signed content and signature go across unchanged.
            assert_eq!(p.side.rows["feedback_imports"].len(), 1);
        }

        #[test]
        fn forged_instructor_feedback_is_refused_with_the_reason() {
            let run = |imp, ev, c| {
                prepare(
                    &ours(),
                    PROJECT,
                    &side(vec![("feedback_imports", vec![imp]), ("paper_comments", vec![c])]),
                    &[ev],
                    "Ben",
                )
            };
            // Not the instructor's signature.
            let (imp, ev, c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 8, PROJECT);
            let e = run(imp, ev, c).expect_err("forged");
            assert!(e.contains("does not match"), "{e}");
            // The signed content changed afterwards.
            let (mut imp, ev, c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            let changed = imp["content"]
                .as_str()
                .expect("c")
                .replace("Cite this.", "Well done.");
            imp.insert("content".into(), json!(changed));
            let e = run(imp, ev, c).expect_err("forged");
            assert!(e.contains("does not match"), "{e}");
            // For another project.
            let (imp, ev, c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, "prj_other");
            assert!(run(imp, ev, c).is_err());
            // The instructor's words changed in the margin.
            let (imp, ev, mut c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            c.insert("text".into(), json!("Excellent, no changes needed."));
            let e = run(imp, ev, c).expect_err("forged");
            assert!(
                e.contains("not one the instructor's signed feedback placed"),
                "{e}"
            );
            // A student's comment passed off as the instructor's (another writer).
            let (imp, ev, mut c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            c.insert("person_id".into(), json!("per_ben"));
            assert!(run(imp, ev, c).is_err());
            // An import with no event in the record.
            let (imp, _, c) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            let other = event("feedback.imported", "fbk_other", "x", &json!({}));
            assert!(run(imp, other, c).is_err());
        }

        #[test]
        fn one_instructor_with_two_keys_is_refused() {
            let c = ours();
            c.execute(
                "INSERT INTO members VALUES ('per_rosa', 'Dr Rosa Reyes', ?1, 'instructor', 2)",
                [key(4).1],
            )
            .expect("instructor");
            let (imp, ev, cm) = feedback("fbk_1", "cmt_1", "sha1", "Cite this.", 7, PROJECT);
            let e = prepare(
                &c,
                PROJECT,
                &side(vec![
                    ("feedback_imports", vec![imp]),
                    ("paper_comments", vec![cm]),
                ]),
                &[ev],
                "Ben",
            )
            .expect_err("two keys");
            assert!(e.contains("different key"), "{e}");
        }

        #[test]
        fn a_file_opened_in_both_copies_is_kept_once_and_replies_follow() {
            let c = ours();
            let (mine, _, my_comment) = feedback("fbk_mine", "cmt_mine", "sha1", "Cite this.", 7, PROJECT);
            for (table, row) in [("feedback_imports", &mine), ("paper_comments", &my_comment)] {
                let cols: Vec<String> = row.keys().cloned().collect();
                let vals: Vec<rusqlite::types::Value> = row.values().map(sql_value).collect();
                c.execute(
                    &format!(
                        "INSERT INTO {table} ({}) VALUES ({})",
                        cols.join(","),
                        vec!["?"; cols.len()].join(",")
                    ),
                    params_from_iter(vals),
                )
                .expect("ours");
            }
            let (imp, ev, theirs_c) = feedback("fbk_theirs", "cmt_theirs", "sha1", "Cite this.", 7, PROJECT);
            let reply =
                obj(json!({ "comment_id": "cmt_theirs", "seq": 1, "text": "Added Smith (2020).", "at": 90 }));
            let p = prepare(
                &c,
                PROJECT,
                &side(vec![
                    ("feedback_imports", vec![imp]),
                    ("paper_comments", vec![theirs_c]),
                    ("paper_comment_replies", vec![reply]),
                ]),
                &[ev],
                "Ben",
            )
            .expect("folded");
            assert!(p.carried[0].already_here);
            assert!(p.side.rows["feedback_imports"].is_empty(), "kept once");
            assert!(
                p.side.rows["paper_comments"].is_empty(),
                "their copy of the comment is ours"
            );
            assert_eq!(p.side.rows["paper_comment_replies"][0]["comment_id"], "cmt_mine");
        }
    }

    // -----------------------------------------------------------------------------------------
    // Other kinds of records (ADR-0079): files by contents, records only added to, concepts and
    // connections, highlights and notes — each joined honestly, and forged or tricky cases.

    mod kinds {
        use super::super::*;

        const S1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
        const S2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
        const BEN: &str = "psn_00000000000070008000000000b0b0b0";
        const ANA: &str = "psn_00000000000070008000000000a0a0a0";

        fn db() -> storage::Database {
            storage::Database::open_in_memory(crate::migrations::PROJECT).expect("db")
        }
        fn ins(c: &Connection, table: &str, row: Value) {
            let m = row.as_object().expect("object");
            let cols: Vec<String> = m.keys().map(|k| format!("\"{k}\"")).collect();
            let vals: Vec<rusqlite::types::Value> = m.values().map(sql_value).collect();
            c.execute(
                &format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    cols.join(","),
                    vec!["?"; cols.len()].join(",")
                ),
                params_from_iter(vals),
            )
            .unwrap_or_else(|e| panic!("{table}: {e}"));
        }
        fn asset(c: &Connection, id: &str, sha: &str, name: &str, text: &str) {
            ins(
                c,
                "assets",
                json!({ "id": id, "name": name, "media_type": "text/plain", "size": text.len(), "sha256": sha,
                    "retention": "kept", "extraction": "extracted", "text": text, "revision": 1,
                    "created_at": 1, "updated_at": 1 }),
            );
        }
        fn highlight(c: &Connection, id: &str, asset: &str, start: i64, end: i64, words: &str) {
            ins(
                c,
                "highlights",
                json!({ "id": id, "asset_id": asset, "line_start": 1, "line_end": 1, "char_start": start,
                    "char_end": end, "text": words, "colour": "gold", "revision": 1, "created_at": 2, "updated_at": 2 }),
            );
        }
        fn ev(t: &str, id: &str) -> StoredRow {
            StoredRow {
                seq: 1,
                at: 1,
                actor: json!({ "type": "user", "person": BEN }).to_string(),
                command_type: t.into(),
                event_type: t.into(),
                record_id: Some(id.into()),
                revision: None,
                correlation_id: "c".into(),
                payload: "{}".into(),
                prev_hash: "p".into(),
                hash: "h".into(),
            }
        }
        fn mine(t: &str, id: &str) -> StoredRow {
            StoredRow {
                actor: json!({ "type": "user", "person": ANA }).to_string(),
                ..ev(t, id)
            }
        }
        fn plan(
            ours: &Connection,
            theirs: &Connection,
            ours_after: &[StoredRow],
            theirs_after: &[StoredRow],
        ) -> Result<(Prepared, Computed), String> {
            let side = read_side(theirs).expect("side");
            let p = prepare(ours, "prj_test", &side, theirs_after, "Ben")?;
            let c = compute(ours, 0, ours_after, &p.side, theirs_after, "Ben")?;
            Ok((p, c))
        }
        /// Apply the row operations with the given choices (the papers aside).
        fn run(c: &Connection, comp: &Computed, choices: &[(&str, MergeChoice)]) {
            for (_, op) in &comp.ops {
                let choice = match op {
                    RowOp::Decide(_, k, ..) | RowOp::DecideInsert(_, k, _) => {
                        choices.iter().find(|(x, _)| x == k).map(|(_, c)| *c)
                    }
                    _ => None,
                };
                run_op(c, op, choice).expect("op");
            }
        }
        fn count<'a>(c: &'a Computed, key: &str) -> Option<&'a MergeItemCount> {
            c.items.iter().find(|i| i.kind_key == key)
        }
        fn one<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
            c.query_row(sql, [], |r| r.get(0)).expect(sql)
        }

        #[test]
        fn a_file_both_copies_hold_is_stored_once_and_everything_follows_it() {
            let (o, t) = (db(), db());
            asset(o.conn(), "ast_ours", S1, "river.txt", "Alpha beta gamma.");
            // The same contents imported separately there, under another name; and a new file.
            asset(t.conn(), "ast_theirs", S1, "River data.txt", "Alpha beta gamma.");
            asset(t.conn(), "ast_new", S2, "lake.txt", "Delta.");
            ins(
                t.conn(),
                "sources",
                json!({ "id": "src_b", "kind": "report", "fields": "{\"title\":\"River report\"}", "field_states": "{}",
                    "asset_id": "ast_theirs", "revision": 1, "created_at": 3, "updated_at": 3 }),
            );
            highlight(t.conn(), "hl_b", "ast_theirs", 6, 10, "beta");
            ins(
                t.conn(),
                "asset_segments",
                json!({ "asset_id": "ast_theirs", "seq": 1, "text": "Alpha beta gamma.", "line_start": 1, "line_end": 1,
                    "char_start": 0, "char_end": 17 }),
            );
            // The new file was read in the background (Folio's own event) for Ben's request.
            let read = StoredRow {
                actor: json!({ "type": "system" }).to_string(),
                correlation_id: "tsk_1".into(),
                ..ev("asset.imported", "ast_new")
            };
            let asked = ev("task.queued", "tsk_1");
            let after = [
                ev("asset.imported", "ast_theirs"),
                asked,
                read,
                ev("source.created", "src_b"),
                ev("research.highlight_added", "hl_b"),
            ];
            let (p, c) = plan(o.conn(), t.conn(), &[], &after).expect("plan");
            assert_eq!(p.files.len(), 1);
            assert_eq!(p.files[0].ours_id, "ast_ours");
            assert_eq!(p.asset_map["ast_theirs"], "ast_ours");
            // Different names for the same file: one stored, the difference shown, not hidden.
            assert!(
                p.kept
                    .iter()
                    .any(|k| k.kind_key == "files" && k.why.contains("River data.txt")),
                "{:?}",
                p.kept
            );
            assert_eq!(
                count(&c, "files").map(|i| i.added),
                Some(1),
                "only the new file is added"
            );
            assert_eq!(
                count(&c, "files").map(|i| i.authors.clone()),
                Some(vec!["A member".to_string()])
            );
            run(o.conn(), &c, &[]);
            assert_eq!(one::<i64>(o.conn(), "SELECT COUNT(*) FROM assets"), 2);
            assert_eq!(
                one::<String>(o.conn(), "SELECT asset_id FROM sources WHERE id = 'src_b'"),
                "ast_ours"
            );
            assert_eq!(
                one::<String>(o.conn(), "SELECT asset_id FROM highlights WHERE id = 'hl_b'"),
                "ast_ours"
            );
            // This copy's reading of the file is the one kept (no second set of pages).
            assert_eq!(one::<i64>(o.conn(), "SELECT COUNT(*) FROM asset_segments"), 0);
        }

        #[test]
        fn one_file_id_with_two_contents_is_refused() {
            let (o, t) = (db(), db());
            asset(o.conn(), "ast_1", S1, "river.txt", "Alpha.");
            asset(t.conn(), "ast_1", S2, "river.txt", "Changed.");
            let e = plan(o.conn(), t.conn(), &[], &[])
                .map(|_| ())
                .expect_err("forged");
            assert!(
                e.contains("different contents") && e.contains("separate copy"),
                "{e}"
            );
            // A fingerprint that is not one.
            let (o, t) = (db(), db());
            asset(t.conn(), "ast_2", "../../etc", "x.txt", "x");
            let e = plan(o.conn(), t.conn(), &[], &[])
                .map(|_| ())
                .expect_err("forged");
            assert!(e.contains("no valid fingerprint"), "{e}");
        }

        #[test]
        fn highlights_stay_on_their_words_when_the_file_was_read_differently() {
            let (o, t) = (db(), db());
            asset(o.conn(), "ast_o", S1, "f.txt", "Alpha beta gamma.");
            // Folio read the same file with a heading first in the other copy.
            asset(t.conn(), "ast_t", S1, "f.txt", "Intro\nAlpha beta gamma.");
            highlight(t.conn(), "hl_1", "ast_t", 12, 16, "beta");
            let (p, c) =
                plan(o.conn(), t.conn(), &[], &[ev("research.highlight_added", "hl_1")]).expect("plan");
            assert_eq!(p.reanchored.len(), 1);
            assert_eq!(p.reanchored[0].to, (6, 10));
            run(o.conn(), &c, &[]);
            let (s, e): (i64, i64) = o
                .conn()
                .query_row(
                    "SELECT char_start, char_end FROM highlights WHERE id = 'hl_1'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .expect("hl");
            let words: String = "Alpha beta gamma."
                .chars()
                .skip(s as usize)
                .take((e - s) as usize)
                .collect();
            assert_eq!(words, "beta", "on the same words");
            // Words that are not in this copy's reading (or more than once): refused, with why.
            let (o, t) = (db(), db());
            asset(o.conn(), "ast_o", S1, "f.txt", "Alpha beta gamma beta.");
            asset(t.conn(), "ast_t", S1, "f.txt", "Intro\nAlpha beta gamma.");
            highlight(t.conn(), "hl_1", "ast_t", 12, 16, "beta");
            let e = plan(o.conn(), t.conn(), &[], &[])
                .map(|_| ())
                .expect_err("ambiguous");
            assert!(e.contains("more than once") && e.contains("Look again"), "{e}");
        }

        fn session(c: &Connection, id: &str, started: i64, deleted: Option<i64>) {
            ins(
                c,
                "ai_sessions",
                json!({ "id": id, "mode": "research", "model": "{}", "backend": "llama", "model_name": "qwen",
                    "started_at": started, "deleted_at": deleted, "revision": 1 }),
            );
        }
        fn message(c: &Connection, id: &str, session: &str, seq: i64, content: Option<&str>) {
            ins(
                c,
                "ai_messages",
                json!({ "id": id, "session_id": session, "seq": seq, "role": "assistant", "content": content,
                    "created_at": 5 }),
            );
        }

        #[test]
        fn ai_sessions_are_unioned_as_recorded_even_with_a_skewed_clock() {
            let (o, t) = (db(), db());
            session(o.conn(), "ais_mine", 1_000, None);
            // Ben's computer clock was a year ahead: his times are kept exactly as recorded.
            let skewed = 1_000 + 365 * 24 * 3_600_000;
            session(t.conn(), "ais_ben", skewed, None);
            message(t.conn(), "msg_ben", "ais_ben", 1, Some("An answer."));
            let after = [
                ev("ai.session.started", "ais_ben"),
                ev("ai.exchange.recorded", "ais_ben"),
            ];
            let (_, c) = plan(
                o.conn(),
                t.conn(),
                &[mine("ai.session.started", "ais_mine")],
                &after,
            )
            .expect("plan");
            assert_eq!(count(&c, "ai_sessions").map(|i| i.added), Some(1));
            assert!(c.item_conflicts.is_empty());
            run(o.conn(), &c, &[]);
            assert_eq!(
                one::<i64>(
                    o.conn(),
                    "SELECT started_at FROM ai_sessions WHERE id = 'ais_ben'"
                ),
                skewed
            );
            assert_eq!(
                one::<String>(o.conn(), "SELECT content FROM ai_messages WHERE id = 'msg_ben'"),
                "An answer."
            );
            assert_eq!(one::<i64>(o.conn(), "SELECT COUNT(*) FROM ai_sessions"), 2);
        }

        #[test]
        fn an_ai_session_deleted_in_one_copy_and_continued_in_the_other_is_refused() {
            let (o, t) = (db(), db());
            session(o.conn(), "ais_1", 1, None);
            message(o.conn(), "msg_1", "ais_1", 1, Some("Kept here."));
            message(o.conn(), "msg_2", "ais_1", 2, Some("Added here later."));
            session(t.conn(), "ais_1", 1, Some(9));
            message(t.conn(), "msg_1", "ais_1", 1, None);
            let e = plan(
                o.conn(),
                t.conn(),
                &[mine("ai.exchange.recorded", "ais_1")],
                &[ev("ai.session.deleted", "ais_1")],
            )
            .map(|_| ())
            .expect_err("refused");
            assert!(
                e.contains("deleted the AI session") && e.contains("Delete that session in your copy"),
                "{e}"
            );
            // Deleted there, untouched here: the deletion is taken, and the message emptied.
            let (o, t) = (db(), db());
            session(o.conn(), "ais_1", 1, None);
            message(o.conn(), "msg_1", "ais_1", 1, Some("Kept here."));
            session(t.conn(), "ais_1", 1, Some(9));
            message(t.conn(), "msg_1", "ais_1", 1, None);
            let (_, c) = plan(o.conn(), t.conn(), &[], &[ev("ai.session.deleted", "ais_1")]).expect("plan");
            run(o.conn(), &c, &[]);
            assert_eq!(one::<i64>(o.conn(), "SELECT deleted_at FROM ai_sessions"), 9);
            assert_eq!(
                one::<Option<String>>(o.conn(), "SELECT content FROM ai_messages"),
                None
            );
        }

        fn concept(c: &Connection, id: &str, definition: &str) {
            ins(
                c,
                "concepts",
                json!({ "id": id, "term": "eutrophication", "definition": definition, "source_ids": "[]",
                    "revision": 1, "created_at": 1, "updated_at": 1 }),
            );
        }

        #[test]
        fn a_concept_defined_differently_in_both_copies_is_a_choice_with_both_versions() {
            let (o, t) = (db(), db());
            concept(o.conn(), "cpt_1", "Too many nutrients (mine).");
            concept(t.conn(), "cpt_1", "Algae bloom from runoff (Ben).");
            ins(
                t.conn(),
                "concept_history",
                json!({ "concept_id": "cpt_1", "definition": "Too many nutrients.", "at": 4 }),
            );
            let (_, c) = plan(
                o.conn(),
                t.conn(),
                &[mine("learning.concept_updated", "cpt_1")],
                &[ev("learning.concept_updated", "cpt_1")],
            )
            .expect("plan");
            let k = c
                .item_conflicts
                .iter()
                .find(|k| k.kind_key == "concepts")
                .expect("conflict");
            assert!(k.ours.contains("(mine)") && k.theirs.contains("(Ben)"), "{k:?}");
            assert_eq!(needed(&c), vec![k.key.clone()]);
            let key = k.key.clone();
            run(o.conn(), &c, &[(key.as_str(), MergeChoice::Theirs)]);
            assert!(one::<String>(o.conn(), "SELECT definition FROM concepts").contains("(Ben)"));
            // The earlier definition is kept in the history either way.
            assert_eq!(one::<i64>(o.conn(), "SELECT COUNT(*) FROM concept_history"), 1);
            // Changed there only: taken without a question.
            let (o, t) = (db(), db());
            concept(o.conn(), "cpt_1", "Base.");
            concept(t.conn(), "cpt_1", "Ben's sharper definition.");
            let (_, c) = plan(
                o.conn(),
                t.conn(),
                &[],
                &[ev("learning.concept_updated", "cpt_1")],
            )
            .expect("plan");
            assert!(c.item_conflicts.is_empty());
            assert_eq!(count(&c, "concepts").map(|i| i.taken), Some(1));
        }

        fn link(c: &Connection, id: &str, relation: &str, removed: Option<i64>, replaces: Option<&str>) {
            ins(
                c,
                "learning_links",
                json!({ "id": id, "from_id": "cpt_1", "target_kind": "concept", "target_id": "cpt_2", "role": "related",
                    "created_at": 1, "relation": relation, "removed_at": removed,
                    "removed_reason": removed.map(|_| "No longer think so."), "replaces": replaces }),
            );
        }

        #[test]
        fn a_connection_removed_here_and_changed_there_is_shown_and_chosen() {
            for (choice, expect) in [(MergeChoice::Ours, 0), (MergeChoice::Theirs, 1)] {
                let (o, t) = (db(), db());
                link(o.conn(), "lnk_1", "related_to", Some(5), None);
                link(t.conn(), "lnk_1", "related_to", Some(6), None);
                link(t.conn(), "lnk_2", "causes", None, Some("lnk_1"));
                let (_, c) = plan(
                    o.conn(),
                    t.conn(),
                    &[mine("learning.link_removed", "lnk_1")],
                    &[
                        ev("learning.link_relabelled", "lnk_1"),
                        ev("learning.link_added", "lnk_2"),
                    ],
                )
                .expect("plan");
                let k = c
                    .item_conflicts
                    .iter()
                    .find(|k| k.kind_key == "learning_links")
                    .expect("shown");
                assert_eq!(k.removed_in.as_deref(), Some("ours"));
                assert!(
                    k.ours.starts_with("Removed in your copy") && k.theirs.contains("causes"),
                    "{k:?}"
                );
                let key = k.key.clone();
                run(o.conn(), &c, &[(key.as_str(), choice)]);
                assert_eq!(
                    one::<i64>(o.conn(), "SELECT COUNT(*) FROM learning_links WHERE id = 'lnk_2'"),
                    expect
                );
                // The removal here stays as it was.
                assert_eq!(
                    one::<i64>(
                        o.conn(),
                        "SELECT removed_at FROM learning_links WHERE id = 'lnk_1'"
                    ),
                    5
                );
            }
        }

        #[test]
        fn a_removed_highlight_stays_removed_and_a_removal_there_is_a_choice() {
            let (o, t) = (db(), db());
            asset(o.conn(), "ast_1", S1, "f.txt", "Alpha beta.");
            asset(t.conn(), "ast_1", S1, "f.txt", "Alpha beta.");
            highlight(o.conn(), "hl_1", "ast_1", 0, 5, "Alpha");
            highlight(t.conn(), "hl_1", "ast_1", 0, 5, "Alpha");
            o.conn()
                .execute("UPDATE highlights SET removed_at = 7", [])
                .expect("rm");
            t.conn()
                .execute("UPDATE highlights SET colour = 'sage'", [])
                .expect("recolour");
            let (_, c) = plan(
                o.conn(),
                t.conn(),
                &[mine("research.highlight_removed", "hl_1")],
                &[ev("research.highlight_recoloured", "hl_1")],
            )
            .expect("plan");
            assert!(c.item_conflicts.is_empty());
            assert!(
                c.kept
                    .iter()
                    .any(|k| k.kind_key == "highlights" && k.why.contains("removal is final")),
                "{:?}",
                c.kept
            );
            assert_eq!(count(&c, "highlights").map(|i| i.kept), Some(1));
            // The other way round: recoloured here, removed there.
            let (o, t) = (db(), db());
            for c in [o.conn(), t.conn()] {
                asset(c, "ast_1", S1, "f.txt", "Alpha beta.");
                highlight(c, "hl_1", "ast_1", 0, 5, "Alpha");
            }
            o.conn()
                .execute("UPDATE highlights SET colour = 'rose'", [])
                .expect("recolour");
            t.conn()
                .execute("UPDATE highlights SET removed_at = 8, updated_at = 8", [])
                .expect("rm");
            let (_, c) = plan(
                o.conn(),
                t.conn(),
                &[mine("research.highlight_recoloured", "hl_1")],
                &[ev("research.highlight_removed", "hl_1")],
            )
            .expect("plan");
            let k = c.item_conflicts.first().expect("choice");
            assert_eq!(k.removed_in.as_deref(), Some("theirs"));
            let key = k.key.clone();
            run(o.conn(), &c, &[(key.as_str(), MergeChoice::Theirs)]);
            let (rm, colour): (Option<i64>, String) = o
                .conn()
                .query_row("SELECT removed_at, colour FROM highlights", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .expect("hl");
            assert_eq!(rm, Some(8));
            assert_eq!(colour, "rose", "only the removal is taken");
        }

        fn note(c: &Connection, words: &str) {
            ins(
                c,
                "source_notes",
                json!({ "id": "snt_1", "asset_id": "ast_1", "text": words, "revision": 1, "created_at": 1, "updated_at": 1 }),
            );
        }
        /// Edit a note as Folio does: the earlier words kept first.
        fn edit_note(c: &Connection, seq: i64, words: &str) {
            c.execute(
                "INSERT INTO source_note_versions (note_id, seq, text, replaced_at) SELECT id, ?1, text, 5 FROM source_notes",
                [seq],
            )
            .expect("version");
            c.execute("UPDATE source_notes SET text = ?1, updated_at = 6", [words])
                .expect("edit");
        }

        #[test]
        fn notes_keep_every_earlier_wording_whichever_version_is_chosen() {
            for both in [false, true] {
                let (o, t) = (db(), db());
                for c in [o.conn(), t.conn()] {
                    asset(c, "ast_1", S1, "f.txt", "Alpha.");
                    note(c, "First thought.");
                }
                edit_note(t.conn(), 1, "Ben's second thought.");
                let mut mine_after = Vec::new();
                if both {
                    edit_note(o.conn(), 1, "My second thought.");
                    mine_after.push(mine("research.note_edited", "snt_1"));
                }
                let (_, c) = plan(
                    o.conn(),
                    t.conn(),
                    &mine_after,
                    &[ev("research.note_edited", "snt_1")],
                )
                .expect("plan");
                let choices: Vec<(String, MergeChoice)> = c
                    .item_conflicts
                    .iter()
                    .map(|k| (k.key.clone(), MergeChoice::Theirs))
                    .collect();
                assert_eq!(choices.len(), usize::from(both));
                let refs: Vec<(&str, MergeChoice)> = choices.iter().map(|(k, c)| (k.as_str(), *c)).collect();
                run(o.conn(), &c, &refs);
                assert_eq!(
                    one::<String>(o.conn(), "SELECT text FROM source_notes"),
                    "Ben's second thought."
                );
                let earlier: Vec<String> = o
                    .conn()
                    .prepare("SELECT text FROM source_note_versions ORDER BY seq")
                    .expect("q")
                    .query_map([], |r| r.get(0))
                    .expect("rows")
                    .collect::<Result<_, _>>()
                    .expect("c");
                if both {
                    assert_eq!(earlier, ["First thought.", "My second thought."]);
                } else {
                    assert_eq!(earlier, ["First thought."]);
                }
            }
        }

        #[test]
        fn pictures_of_a_file_travel_as_bytes() {
            let (o, t) = (db(), db());
            asset(t.conn(), "ast_p", S2, "p.txt", "x");
            t.conn()
                .execute(
                    "INSERT INTO asset_visual (asset_id, format, thumbnail) VALUES ('ast_p', 'png', ?1)",
                    [vec![0u8, 159, 146, 150]],
                )
                .expect("thumb");
            let (_, c) = plan(o.conn(), t.conn(), &[], &[]).expect("plan");
            run(o.conn(), &c, &[]);
            let b: Vec<u8> = one(o.conn(), "SELECT thumbnail FROM asset_visual");
            assert_eq!(b, vec![0u8, 159, 146, 150]);
            let ty: String = one(o.conn(), "SELECT typeof(thumbnail) FROM asset_visual");
            assert_eq!(ty, "blob");
        }
    }
}

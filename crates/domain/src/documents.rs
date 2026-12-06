//! `documents` domain module: the paper(s) of a project and their writing provenance.
//! The only writer of `documents`, `document_versions` and `segment_history`.
//!
//! * **Body:** TipTap/ProseMirror JSON, validated on every save against the shared document
//!   contract (known nodes and marks only, a unique `segmentId` on every block node, citations
//!   that point at real claims, evidence and sources, size limits).
//! * **Versions:** every revision is recorded. Each version keeps the top-level block order and
//!   the top-level blocks that changed; every [`SNAPSHOT_EVERY`] versions (and the first) the
//!   whole body is kept. Any version is rebuilt exactly from the nearest snapshot ([`version`]).
//!   Restoring writes a new version; history is never deleted (triggers).
//! * **Writing provenance:** each save is diffed against the previous body at the level of text
//!   segments (paragraphs, headings, captions, wherever they sit) and every change is recorded
//!   and audited: created, edited (old and new text), moved, split (from which segment), merged
//!   (into which segment), deleted. Moves, splits and merges are *observed* by comparing ids and
//!   texts. Where a change came from (typed, pasted from inside or outside Folio, inserted from
//!   an AI suggestion) is what the window *declared*; a change it did not report is kept with no
//!   origin ("origin not reported"), never guessed.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Map, Value};

use csm::document::RestorePassage;
use csm::{
    kinds, ChangeOrigin, CreateDocument, DocumentSettings, DocumentStatus, DocumentSummary,
    DocumentVersionSummary, DocumentVersionView, DocumentView, ErrorCode, ErrorEnvelope, Id, RenameDocument,
    RestoreDocument, Revision, SaveDocument, SegmentChange, SegmentHistory, SegmentVersion,
    SetDocumentSettings,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const CREATE: &str = "document.create";
pub const RENAME: &str = "document.rename";
pub const ARCHIVE: &str = "document.archive";
pub const UNARCHIVE: &str = "document.unarchive";
pub const SET_SETTINGS: &str = "document.settings.set";
pub const SAVE: &str = "document.save";
pub const RESTORE: &str = "document.restore";
pub const RESTORE_PASSAGE: &str = "document.restore_passage";
/// Convert older figures (picture + written caption) to figure nodes, as the student confirmed.
pub const CONVERT_FIGURES: &str = "document.convert_figures";
/// Bring back the words the draft journal kept (typed before Folio closed), as a new version.
pub const RECOVER_DRAFT: &str = "document.recover_draft";
/// Set the draft journal aside without applying it (recorded with what it held).
pub const DISCARD_DRAFT: &str = "document.discard_draft";
/// An export was written (host only: Folio wrote the file; the window cannot claim one).
pub const EXPORT_WRITTEN: &str = "document.export_written";

/// A whole body is kept every this many versions (and for the first).
pub const SNAPSHOT_EVERY: u64 = 20;
const MAX_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_NODES: usize = 60_000;
const MAX_DEPTH: usize = 24;
const MAX_NAME: usize = 200;
const MAX_ATTR_TEXT: usize = 4_000;
/// Longest text kept in an audit event payload; the full text is in `segment_history`.
pub(crate) const EVENT_TEXT: usize = 2_000;

/// Project-database migration: documents, their versions and segment history.
pub const DOCUMENTS_V1: Migration = Migration {
    version: 12,
    name: "documents",
    sql: "
        CREATE TABLE documents (
            id         TEXT PRIMARY KEY,
            name       TEXT NOT NULL,
            status     TEXT NOT NULL CHECK (status IN ('active','archived')),
            settings   TEXT NOT NULL,
            body       TEXT NOT NULL,
            words      INTEGER NOT NULL DEFAULT 0,
            revision   INTEGER NOT NULL CHECK (revision > 0),
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE document_versions (
            document_id   TEXT NOT NULL REFERENCES documents (id),
            revision      INTEGER NOT NULL,
            at            INTEGER NOT NULL,
            kind          TEXT NOT NULL,
            block_order   TEXT NOT NULL,
            blocks        TEXT NOT NULL,
            snapshot      TEXT,
            words         INTEGER NOT NULL,
            created       INTEGER NOT NULL DEFAULT 0,
            edited        INTEGER NOT NULL DEFAULT 0,
            moved         INTEGER NOT NULL DEFAULT 0,
            deleted       INTEGER NOT NULL DEFAULT 0,
            restored_from INTEGER,
            PRIMARY KEY (document_id, revision)
        );
        CREATE TABLE segment_history (
            document_id   TEXT NOT NULL REFERENCES documents (id),
            segment_id    TEXT NOT NULL,
            revision      INTEGER NOT NULL,
            at            INTEGER NOT NULL,
            change        TEXT NOT NULL CHECK (change IN ('created','edited','moved','split','merged','deleted')),
            text          TEXT NOT NULL,
            previous_text TEXT,
            position      INTEGER,
            related       TEXT,
            origins       TEXT NOT NULL,
            PRIMARY KEY (document_id, segment_id, revision, change)
        );
        CREATE INDEX segment_history_segment ON segment_history (segment_id);
        CREATE TRIGGER document_versions_fixed BEFORE UPDATE ON document_versions
            BEGIN SELECT RAISE(ABORT, 'versions are never changed'); END;
        CREATE TRIGGER document_versions_kept BEFORE DELETE ON document_versions
            BEGIN SELECT RAISE(ABORT, 'versions are never deleted'); END;
        CREATE TRIGGER segment_history_fixed BEFORE UPDATE ON segment_history
            BEGIN SELECT RAISE(ABORT, 'segment history is never changed'); END;
        CREATE TRIGGER segment_history_kept BEFORE DELETE ON segment_history
            BEGIN SELECT RAISE(ABORT, 'segment history is never deleted'); END;
        CREATE TRIGGER documents_kept BEFORE DELETE ON documents
            BEGIN SELECT RAISE(ABORT, 'documents are archived, never deleted'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [
        CREATE,
        RENAME,
        ARCHIVE,
        UNARCHIVE,
        SET_SETTINGS,
        SAVE,
        RESTORE,
        RESTORE_PASSAGE,
        CONVERT_FIGURES,
        RECOVER_DRAFT,
        DISCARD_DRAFT,
        EXPORT_WRITTEN,
    ] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    let handlers: [(&'static str, crate::Handler); 12] = [
        (CREATE, create),
        (RENAME, rename),
        (ARCHIVE, archive),
        (UNARCHIVE, unarchive),
        (SET_SETTINGS, set_settings),
        (SAVE, save),
        (RESTORE, restore),
        (RESTORE_PASSAGE, restore_passage),
        (CONVERT_FIGURES, convert_figures),
        (RECOVER_DRAFT, recover_draft),
        (DISCARD_DRAFT, discard_draft),
        (EXPORT_WRITTEN, export_written),
    ];
    for (command_type, handler) in handlers {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

pub fn empty_body() -> Value {
    json!({ "type": "doc", "content": [] })
}

// ---------------------------------------------------------------------------------------------
// The document contract: validation

const BLOCKS: &[&str] = &[
    "paragraph",
    "heading",
    "bulletList",
    "orderedList",
    "listItem",
    "blockquote",
    "table",
    "tableRow",
    "tableHeader",
    "tableCell",
    "image",
    "caption",
    "pageBreak",
    // Layout (ADR-0047).
    "horizontalRule",
    "sectionBreak",
    "tableOfContents",
    // Equations, code and computed outputs (ADR-0049, `compute`).
    "mathBlock",
    "codeBlock",
    "computedOutput",
    // Charts from tables (ADR-0075).
    "chart",
    // A bordered text box holding paragraphs (ADR-0074).
    "textBox",
];
const INLINES: &[&str] = &[
    "text",
    "hardBreak",
    "citation",
    "footnote",
    // An index entry (References › Mark Entry): invisible, no text of its own.
    "indexEntry",
    "crossRef",
    "math",
    "eqref",
];
/// Blocks whose content is text: the segments writing provenance follows. A display equation's
/// LaTeX, a code block's code and a computed output's run are followed like text.
const TEXTBLOCKS: &[&str] = &[
    "paragraph",
    "heading",
    "caption",
    "mathBlock",
    "codeBlock",
    "computedOutput",
    "chart",
];
const MARKS: &[&str] = &["bold", "italic", "underline"];

/// What a body refers to, collected while it is validated (checked against the project after).
#[derive(Debug, Default)]
pub struct References {
    pub claims: HashSet<String>,
    pub evidence: HashSet<String>,
    pub sources: HashSet<String>,
    pub assets: HashSet<String>,
    /// Code runs whose outputs the paper shows.
    pub runs: HashSet<String>,
}

struct Walk {
    nodes: usize,
    segments: HashSet<String>,
    citations: HashSet<String>,
    footnotes: HashSet<String>,
    labels: HashSet<String>,
    refs: References,
    /// Passages cross-references point at (each must be in the paper).
    xrefs: Vec<String>,
}

fn id_ok<K: csm::RecordKind>(s: &str) -> bool {
    s.parse::<Id<K>>().is_ok()
}

fn attr_value_ok(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        Value::String(s) => s.chars().count() <= MAX_ATTR_TEXT,
        Value::Array(a) => {
            a.len() <= 200
                && a.iter()
                    .all(|x| matches!(x, Value::Number(_) | Value::String(_) | Value::Null))
        }
        Value::Object(_) => false,
    }
}

fn str_list(v: Option<&Value>, what: &str) -> Result<Vec<String>, String> {
    match v {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(String::from)
                    .ok_or_else(|| format!("A citation's {what} must be ids."))
            })
            .collect(),
        Some(_) => Err(format!("A citation's {what} must be a list.")),
    }
}

fn ty_of(o: &Map<String, Value>) -> Option<&str> {
    o.get("type").and_then(Value::as_str)
}

fn walk(node: &Value, depth: usize, top: bool, w: &mut Walk) -> Result<(), String> {
    w.nodes += 1;
    if w.nodes > MAX_NODES {
        return Err("The document is too large (too many parts).".into());
    }
    if depth > MAX_DEPTH {
        return Err("The document is nested too deeply.".into());
    }
    let o = node
        .as_object()
        .ok_or("A part of the document is not an object.")?;
    for k in o.keys() {
        if !matches!(k.as_str(), "type" | "attrs" | "content" | "text" | "marks") {
            return Err(format!("Unknown field \"{k}\" in the document."));
        }
    }
    let ty = o
        .get("type")
        .and_then(Value::as_str)
        .ok_or("A part of the document has no type.")?;
    let mut attrs = match o.get("attrs") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(a)) => a.clone(),
        Some(_) => return Err("Attributes must be an object.".into()),
    };
    // A section break's page setup is the one object an attribute may hold (checked whole).
    let setup = if ty_of(o) == Some("sectionBreak") {
        attrs.remove("setup")
    } else {
        None
    };
    if !attrs.values().all(attr_value_ok) {
        return Err(format!("A {ty} has an attribute Folio cannot keep."));
    }
    if top {
        if ty != "doc" {
            return Err("The document must start with a doc node.".into());
        }
    } else if !BLOCKS.contains(&ty) && !INLINES.contains(&ty) {
        return Err(format!("\"{ty}\" is not part of Folio's document format."));
    }
    crate::layout::check_attrs(ty, &attrs, setup.as_ref())?;
    if ty == "crossRef" {
        if let Some(t) = attrs.get("targetId").and_then(Value::as_str) {
            w.xrefs.push(t.to_string());
        }
    }
    if BLOCKS.contains(&ty) {
        let seg = attrs
            .get("segmentId")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("A {ty} has no segment id."))?;
        if !id_ok::<kinds::Segment>(seg) {
            return Err(format!("A {ty} has a malformed segment id."));
        }
        if !w.segments.insert(seg.to_string()) {
            return Err("Two parts of the document share a segment id.".into());
        }
    }
    match ty {
        "text" => {
            let t = o
                .get("text")
                .and_then(Value::as_str)
                .ok_or("A text part has no text.")?;
            if t.is_empty() {
                return Err("A text part is empty.".into());
            }
            if let Some(m) = o.get("marks") {
                let marks = m.as_array().ok_or("Marks must be a list.")?;
                for mk in marks {
                    let mt = mk
                        .get("type")
                        .and_then(Value::as_str)
                        .ok_or("A mark has no type.")?;
                    if !MARKS.contains(&mt) && !crate::layout::LAYOUT_MARKS.contains(&mt) {
                        return Err(format!(
                            "The \"{mt}\" format is not part of Folio's document format."
                        ));
                    }
                    crate::layout::check_mark(mk)?;
                }
            }
            if o.contains_key("content") {
                return Err("A text part cannot have content.".into());
            }
            return Ok(());
        }
        "heading" => {
            let level = attrs.get("level").and_then(Value::as_u64).unwrap_or(0);
            if !(1..=6).contains(&level) {
                return Err("Headings go from level 1 to 6.".into());
            }
        }
        "citation" => {
            let cid = attrs
                .get("citationId")
                .and_then(Value::as_str)
                .ok_or("A citation has no id.")?;
            if !id_ok::<kinds::Citation>(cid) || !w.citations.insert(cid.to_string()) {
                return Err("A citation's id is malformed or used twice.".into());
            }
            let claim = match attrs.get("claimId") {
                None | Some(Value::Null) => None,
                Some(Value::String(c)) if id_ok::<kinds::Claim>(c) => Some(c.clone()),
                _ => return Err("A citation's claim id is malformed.".into()),
            };
            let evidence = str_list(attrs.get("evidenceIds"), "evidence")?;
            let sources = str_list(attrs.get("sourceIds"), "sources")?;
            if evidence.iter().any(|e| !id_ok::<kinds::Evidence>(e))
                || sources.iter().any(|s| !id_ok::<kinds::Source>(s))
            {
                return Err("A citation refers to a malformed id.".into());
            }
            if claim.is_none() && evidence.is_empty() && sources.is_empty() {
                return Err("A citation must point at a claim, evidence or a source.".into());
            }
            match attrs.get("locator") {
                None | Some(Value::Null) | Some(Value::String(_)) => {}
                _ => return Err("A citation's locator must be text.".into()),
            }
            w.refs.claims.extend(claim);
            w.refs.evidence.extend(evidence);
            w.refs.sources.extend(sources);
        }
        "footnote" => {
            let id = attrs
                .get("id")
                .and_then(Value::as_str)
                .ok_or("A footnote has no id.")?;
            if id.is_empty() || id.len() > 64 || !w.footnotes.insert(id.to_string()) {
                return Err("A footnote's id is missing or used twice.".into());
            }
            if !attrs.get("text").is_some_and(Value::is_string) {
                return Err("A footnote has no text.".into());
            }
            // A note is a footnote unless it says it is an endnote (References › Insert Endnote).
            match attrs.get("kind") {
                None | Some(Value::Null) => {}
                Some(Value::String(k)) if k == "footnote" || k == "endnote" => {}
                _ => return Err("A note is a footnote or an endnote.".into()),
            }
        }
        "indexEntry" => {
            let term = attrs.get("term").and_then(Value::as_str).unwrap_or("");
            if term.trim().is_empty() || term.chars().count() > 200 {
                return Err("An index entry needs words (up to 200 characters).".into());
            }
            match attrs.get("sub") {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if s.chars().count() <= 200 => {}
                _ => return Err("An index subentry is words, up to 200 characters.".into()),
            }
            if term.contains([':', '"'])
                || attrs
                    .get("sub")
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.contains([':', '"']))
            {
                return Err("An index entry cannot contain a colon or a double quotation mark (Word uses them to separate subentries).".into());
            }
            // A "See" cross-reference names another term (Word's XE \t "See …"; ADR-0076).
            match attrs.get("see") {
                None | Some(Value::Null) => {}
                Some(Value::String(t)) if !t.trim().is_empty() && t.chars().count() <= 200 && !t.contains('"') => {}
                _ => return Err("An index cross-reference names another entry, up to 200 characters, without double quotation marks.".into()),
            }
        }
        "image" => {
            let a = attrs
                .get("assetId")
                .and_then(Value::as_str)
                .ok_or("An image has no file.")?;
            if !id_ok::<kinds::SourceAsset>(a) {
                return Err("An image refers to a malformed file id.".into());
            }
            w.refs.assets.insert(a.to_string());
            // A figure placed from Glass Screen names its evidence and the source it credits.
            match attrs.get("evidenceId") {
                None | Some(Value::Null) => {}
                Some(Value::String(e)) if id_ok::<kinds::Evidence>(e) => {
                    w.refs.evidence.insert(e.clone());
                }
                _ => return Err("An image refers to a malformed figure id.".into()),
            }
            match attrs.get("sourceId") {
                None | Some(Value::Null) => {}
                Some(Value::String(s)) if id_ok::<kinds::Source>(s) => {
                    w.refs.sources.insert(s.clone());
                }
                _ => return Err("An image refers to a malformed source id.".into()),
            }
            // A figure stored as structure: its title and printed page are the student's text.
            if !matches!(
                attrs.get("figure"),
                None | Some(Value::Null) | Some(Value::Bool(_))
            ) {
                return Err("An image's figure mark must be true or false.".into());
            }
            match attrs.get("figureTitle") {
                None | Some(Value::Null) => {}
                Some(Value::String(t)) if t.chars().count() <= 500 => {}
                _ => return Err("A figure's title must be text of up to 500 characters.".into()),
            }
            match attrs.get("figurePage") {
                None | Some(Value::Null) => {}
                Some(Value::String(t)) if t.chars().count() <= 40 => {}
                _ => return Err("A figure's page must be text of up to 40 characters.".into()),
            }
        }
        _ => {
            crate::compute::check_node(ty, &attrs, o, &mut w.labels, &mut w.refs.runs)?;
        }
    }
    if INLINES.contains(&ty) {
        if o.contains_key("content") {
            return Err(format!("A {ty} cannot have content."));
        }
        return Ok(());
    }
    if let Some(c) = o.get("content") {
        let kids = c.as_array().ok_or("Content must be a list.")?;
        for k in kids {
            walk(k, depth + 1, false, w)?;
        }
    }
    Ok(())
}

/// Check a body against the document contract. Returns what it refers to.
pub fn validate(body: &Value) -> Result<References, String> {
    let bytes = serde_json::to_vec(body).map_err(|_| "The document could not be read.".to_string())?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err("The document is larger than 4 MB.".into());
    }
    let mut w = Walk {
        nodes: 0,
        segments: HashSet::new(),
        citations: HashSet::new(),
        footnotes: HashSet::new(),
        labels: HashSet::new(),
        refs: References::default(),
        xrefs: Vec::new(),
    };
    walk(body, 0, true, &mut w)?;
    if w.xrefs.iter().any(|t| !w.segments.contains(t)) {
        return Err("A cross-reference points at a passage that is not in the paper.".into());
    }
    Ok(w.refs)
}

/// Everything a body refers to must exist in this project.
fn check_references(conn: &Connection, r: &References) -> Result<(), String> {
    let exists = |table: &str, id: &str| -> Result<bool, String> {
        conn.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
            [id],
            |x| x.get(0),
        )
        .map_err(|_| "Folio could not check the document's citations.".to_string())
    };
    for (table, ids, what) in [
        ("claims", &r.claims, "claim"),
        ("evidence", &r.evidence, "evidence"),
        ("sources", &r.sources, "source"),
        ("assets", &r.assets, "file"),
    ] {
        for id in ids {
            if !exists(table, id)? {
                return Err(format!(
                    "The document cites a {what} that is not in this project."
                ));
            }
        }
    }
    crate::compute::check_runs(conn, &r.runs)
}

// ---------------------------------------------------------------------------------------------
// Segments and text

/// The plain text of a node: text as written, a line break for `hardBreak`, `[citation]` and
/// `[note]` for the inline atoms.
pub fn plain_text(node: &Value) -> String {
    let mut out = String::new();
    fn go(n: &Value, out: &mut String) {
        match n.get("type").and_then(Value::as_str) {
            Some("text") => out.push_str(n.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("hardBreak") => out.push('\n'),
            Some("citation") => out.push_str("[citation]"),
            Some("footnote") => out.push_str("[note]"),
            Some("math" | "mathBlock" | "eqref" | "computedOutput" | "chart") => {
                out.push_str(&crate::compute::node_text(n).unwrap_or_default())
            }
            _ => {
                if let Some(c) = n.get("content").and_then(Value::as_array) {
                    for k in c {
                        go(k, out);
                    }
                }
            }
        }
    }
    go(node, &mut out);
    out
}

fn seg_of(node: &Value) -> Option<&str> {
    node.get("attrs")?.get("segmentId")?.as_str()
}

/// The text segments of a body in document order: (segment id, text).
pub fn text_segments(body: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    fn go(n: &Value, out: &mut Vec<(String, String)>) {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
        if TEXTBLOCKS.contains(&ty) {
            if let Some(s) = seg_of(n) {
                out.push((s.to_string(), plain_text(n)));
            }
            return;
        }
        if let Some(c) = n.get("content").and_then(Value::as_array) {
            for k in c {
                go(k, out);
            }
        }
    }
    go(body, &mut out);
    out
}

pub fn word_count(body: &Value) -> u32 {
    // Prose only: code, display equations and computed outputs are not words, and an inline
    // equation counts as one.
    fn go(n: &Value, out: &mut u32) {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
        if !crate::compute::counts_words(ty) {
            return;
        }
        if TEXTBLOCKS.contains(&ty) {
            let mut t = String::new();
            for k in n.get("content").and_then(Value::as_array).into_iter().flatten() {
                match k.get("type").and_then(Value::as_str) {
                    Some("math" | "eqref") => t.push_str(" [math] "),
                    _ => t.push_str(&plain_text(k)),
                }
            }
            *out += t
                .split_whitespace()
                .filter(|w| *w != "[citation]" && *w != "[note]")
                .count() as u32;
            return;
        }
        for k in n.get("content").and_then(Value::as_array).into_iter().flatten() {
            go(k, out);
        }
    }
    let mut n = 0;
    go(body, &mut n);
    n
}

pub(crate) fn top_blocks(body: &Value) -> Vec<(String, Value)> {
    body.get("content")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(|b| seg_of(b).map(|s| (s.to_string(), b.clone())))
                .collect()
        })
        .unwrap_or_default()
}

fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// One observed change to one segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub segment: String,
    pub change: SegmentChange,
    pub text: String,
    pub previous: Option<String>,
    pub position: Option<u32>,
    pub related: Option<String>,
}

/// Longest common subsequence of two id lists (the ids that kept their relative order).
fn lcs(a: &[&str], b: &[&str]) -> HashSet<String> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if a[i] == b[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, HashSet::new());
    while i < n && j < m {
        if a[i] == b[j] {
            out.insert(a[i].to_string());
            i += 1;
            j += 1;
        } else if t[i + 1][j] >= t[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn joined(a: &str, b: &str) -> [String; 2] {
    let (a, b) = (squash(a), squash(b));
    [format!("{a}{b}"), format!("{a} {b}").trim().to_string()]
}

/// What happened to every text segment between two bodies. Moves are segments whose relative
/// order changed; a split is a new segment right after one whose old text is the two halves
/// joined; a merge is a removed segment whose text now ends the segment before it.
pub fn diff(old: &[(String, String)], new: &[(String, String)]) -> Vec<Change> {
    let old_text: HashMap<&str, &str> = old.iter().map(|(i, t)| (i.as_str(), t.as_str())).collect();
    let new_text: HashMap<&str, &str> = new.iter().map(|(i, t)| (i.as_str(), t.as_str())).collect();
    let common_old: Vec<&str> = old
        .iter()
        .map(|(i, _)| i.as_str())
        .filter(|i| new_text.contains_key(i))
        .collect();
    let common_new: Vec<&str> = new
        .iter()
        .map(|(i, _)| i.as_str())
        .filter(|i| old_text.contains_key(i))
        .collect();
    let kept_order = lcs(&common_old, &common_new);
    let mut out = Vec::new();
    for (p, (id, text)) in new.iter().enumerate() {
        match old_text.get(id.as_str()) {
            None => {
                // Split: the segment before it existed and its old text is the two halves joined.
                let split_from = p.checked_sub(1).and_then(|q| {
                    let (prev, prev_now) = &new[q];
                    let before = old_text.get(prev.as_str())?;
                    joined(prev_now, text)
                        .contains(&squash(before))
                        .then(|| prev.clone())
                });
                out.push(Change {
                    segment: id.clone(),
                    change: if split_from.is_some() {
                        SegmentChange::Split
                    } else {
                        SegmentChange::Created
                    },
                    text: text.clone(),
                    previous: None,
                    position: Some(p as u32),
                    related: split_from,
                });
            }
            Some(before) => {
                if *before != text.as_str() {
                    out.push(Change {
                        segment: id.clone(),
                        change: SegmentChange::Edited,
                        text: text.clone(),
                        previous: Some(before.to_string()),
                        position: Some(p as u32),
                        related: None,
                    });
                }
                if !kept_order.contains(id.as_str()) {
                    out.push(Change {
                        segment: id.clone(),
                        change: SegmentChange::Moved,
                        text: text.clone(),
                        previous: None,
                        position: Some(p as u32),
                        related: None,
                    });
                }
            }
        }
    }
    for (q, (id, text)) in old.iter().enumerate() {
        if new_text.contains_key(id.as_str()) {
            continue;
        }
        // Merge: the segment before it survives and now holds both texts.
        let into = q.checked_sub(1).and_then(|r| {
            let (prev, prev_before) = &old[r];
            let now = new_text.get(prev.as_str())?;
            joined(prev_before, text)
                .contains(&squash(now))
                .then(|| prev.clone())
        });
        out.push(Change {
            segment: id.clone(),
            change: if into.is_some() {
                SegmentChange::Merged
            } else {
                SegmentChange::Deleted
            },
            text: text.clone(),
            previous: None,
            position: None,
            related: into,
        });
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Reading

const COLS: &str = "id, name, status, words, revision, created_at, updated_at";

fn summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentSummary> {
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let id: String = r.get(0)?;
    let status: String = r.get(2)?;
    Ok(DocumentSummary {
        id: id.parse().map_err(|e: csm::IdError| bad(0, e.to_string()))?,
        name: r.get(1)?,
        status: if status == "archived" {
            DocumentStatus::Archived
        } else {
            DocumentStatus::Active
        },
        words: r.get(3)?,
        revision: Revision(r.get(4)?),
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
    })
}

/// The project's documents: active first, most recently changed first.
pub fn list(conn: &Connection) -> rusqlite::Result<Vec<DocumentSummary>> {
    let mut st = conn.prepare(&format!(
        "SELECT {COLS} FROM documents ORDER BY status = 'archived', updated_at DESC, id"
    ))?;
    let rows = st.query_map([], summary_row)?;
    rows.collect()
}

pub fn get(conn: &Connection, id: Id<kinds::Document>) -> rusqlite::Result<Option<DocumentView>> {
    let row: Option<(DocumentSummary, String, String)> = conn
        .query_row(
            &format!("SELECT {COLS}, settings, body FROM documents WHERE id = ?1"),
            [id.to_string()],
            |r| Ok((summary_row(r)?, r.get(7)?, r.get(8)?)),
        )
        .optional()?;
    let Some((summary, settings, body)) = row else {
        return Ok(None);
    };
    let bad = |i, e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into())
    };
    Ok(Some(DocumentView {
        summary,
        settings: serde_json::from_str(&settings).map_err(|e| bad(7, e))?,
        body: serde_json::from_str(&body).map_err(|e| bad(8, e))?,
    }))
}

/// Every version of a document, newest first.
pub fn versions(conn: &Connection, id: Id<kinds::Document>) -> rusqlite::Result<Vec<DocumentVersionSummary>> {
    let mut st = conn.prepare(
        "SELECT revision, at, words, snapshot IS NOT NULL, created, edited, moved, deleted, restored_from
         FROM document_versions WHERE document_id = ?1 ORDER BY revision DESC",
    )?;
    let rows = st.query_map([id.to_string()], |r| {
        Ok(DocumentVersionSummary {
            revision: r.get(0)?,
            at: r.get(1)?,
            words: r.get(2)?,
            snapshot: r.get(3)?,
            created: r.get(4)?,
            edited: r.get(5)?,
            moved: r.get(6)?,
            deleted: r.get(7)?,
            restored_from: r.get(8)?,
        })
    })?;
    rows.collect()
}

/// Rebuild an earlier version exactly: the nearest whole snapshot at or before it, then each
/// version's changed blocks applied in order, laid out in that version's block order.
pub fn version(
    conn: &Connection,
    id: Id<kinds::Document>,
    revision: u64,
) -> rusqlite::Result<Option<DocumentVersionView>> {
    let start: Option<(u64, String)> = conn
        .query_row(
            "SELECT revision, snapshot FROM document_versions
             WHERE document_id = ?1 AND revision <= ?2 AND snapshot IS NOT NULL ORDER BY revision DESC LIMIT 1",
            params![id.to_string(), revision],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((from, snap)) = start else {
        return Ok(None);
    };
    let bad = |e: serde_json::Error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, e.into())
    };
    let snap: Value = serde_json::from_str(&snap).map_err(bad)?;
    let mut blocks: HashMap<String, Value> = top_blocks(&snap).into_iter().collect();
    let mut st = conn.prepare(
        "SELECT revision, at, block_order, blocks FROM document_versions
         WHERE document_id = ?1 AND revision > ?2 AND revision <= ?3 ORDER BY revision",
    )?;
    let mut rows = st.query(params![id.to_string(), from, revision])?;
    let mut order: Vec<String> = top_blocks(&snap).into_iter().map(|(s, _)| s).collect();
    let mut at: i64 = conn.query_row(
        "SELECT at FROM document_versions WHERE document_id = ?1 AND revision = ?2",
        params![id.to_string(), from],
        |r| r.get(0),
    )?;
    let mut last = from;
    while let Some(r) = rows.next()? {
        last = r.get(0)?;
        at = r.get(1)?;
        let o: String = r.get(2)?;
        let b: String = r.get(3)?;
        order = serde_json::from_str(&o).map_err(bad)?;
        let changed: Map<String, Value> = serde_json::from_str(&b).map_err(bad)?;
        blocks.extend(changed);
    }
    if last != revision {
        return Ok(None);
    }
    let content: Vec<Value> = order.iter().filter_map(|s| blocks.get(s).cloned()).collect();
    Ok(Some(DocumentVersionView {
        revision,
        at,
        body: json!({ "type": "doc", "content": content }),
    }))
}

/// A segment's whole life in one document, oldest first.
pub fn segment_history(
    conn: &Connection,
    id: Id<kinds::Document>,
    segment: &str,
) -> rusqlite::Result<SegmentHistory> {
    let mut st = conn.prepare(
        "SELECT revision, at, change, text, previous_text, position, related, origins FROM segment_history
         WHERE document_id = ?1 AND segment_id = ?2
         ORDER BY revision, CASE change WHEN 'created' THEN 0 WHEN 'split' THEN 0 WHEN 'edited' THEN 1
                                       WHEN 'moved' THEN 2 ELSE 3 END",
    )?;
    let bad =
        |i, e: String| rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, e.into());
    let rows = st.query_map(params![id.to_string(), segment], |r| {
        let change: String = r.get(2)?;
        let origins: String = r.get(7)?;
        Ok(SegmentVersion {
            revision: r.get(0)?,
            at: r.get(1)?,
            change: SegmentChange::parse(&change).ok_or_else(|| bad(2, change.clone()))?,
            text: r.get(3)?,
            previous_text: r.get(4)?,
            position: r.get(5)?,
            related: r.get(6)?,
            origins: serde_json::from_str(&origins).map_err(|e| bad(7, e.to_string()))?,
            by: None,
        })
    })?;
    let mut versions: Vec<SegmentVersion> = rows.collect::<Result<_, _>>()?;
    // In a group project, who recorded each change (ADR-0059).
    let people = crate::people::segment_people(conn, segment)?;
    if !people.is_empty() {
        for v in &mut versions {
            v.by = people.get(&v.revision).cloned();
        }
    }
    Ok(SegmentHistory {
        segment_id: segment.to_string(),
        document_id: id,
        versions,
    })
}

// ---------------------------------------------------------------------------------------------
// Writing

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}
fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "documents write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save the document. Nothing was changed.",
    )
}
fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, v: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(v.clone()).map_err(|_| invalid(ctx, "That request was not understood."))
}
fn name_ok(ctx: &HandlerCtx<'_>, n: &str) -> Result<String, ErrorEnvelope> {
    let n = n.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME || n.chars().any(char::is_control) {
        return Err(invalid(ctx, "Give the document a name of up to 200 characters."));
    }
    Ok(n.to_string())
}
fn settings_ok(ctx: &HandlerCtx<'_>, s: &DocumentSettings) -> Result<(), ErrorEnvelope> {
    let fields = [&s.title, &s.author, &s.course, &s.instructor, &s.date];
    if fields.iter().any(|f| f.chars().count() > 500)
        || s.running_head.as_ref().is_some_and(|r| r.chars().count() > 100)
    {
        return Err(invalid(ctx, "A title-page field is too long."));
    }
    if let Some(l) = &s.layout {
        l.check().map_err(|w| invalid(ctx, &w))?;
    }
    Ok(())
}

/// The document the command targets, at the revision the caller saw.
fn current(ctx: &HandlerCtx<'_>) -> Result<DocumentView, ErrorEnvelope> {
    let t = ctx
        .target()
        .ok_or_else(|| invalid(ctx, "Say which document this is for."))?;
    let id: Id<kinds::Document> = t
        .record_id
        .parse()
        .map_err(|_| invalid(ctx, "That is not a document."))?;
    let d = get(ctx.tx(), id).map_err(|e| storage(ctx, e))?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That document does not exist. Nothing was changed.",
        )
    })?;
    if t.expected_revision != Some(d.summary.revision) {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This document changed since you opened it (perhaps in another window). Nothing was changed; reload to see the latest.",
        ));
    }
    Ok(d)
}

struct NewVersion<'a> {
    kind: &'a str,
    body: &'a Value,
    previous: Option<&'a Value>,
    origins: &'a HashMap<String, Vec<ChangeOrigin>>,
    restored_from: Option<u64>,
    name: Option<&'a str>,
    settings: Option<&'a DocumentSettings>,
    status: Option<&'a str>,
}

/// Write the next revision of a document: the row, the version, the segment history and one
/// audited event per segment change. Returns the new view.
fn write_version(
    ctx: &mut HandlerCtx<'_>,
    id: Id<kinds::Document>,
    revision: u64,
    v: NewVersion<'_>,
) -> Result<Value, ErrorEnvelope> {
    let now = csm::now_ms();
    let words = word_count(v.body);
    let body_text =
        serde_json::to_string(v.body).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    // Version record: top-level order, the top-level blocks that changed, and a whole snapshot
    // on the first version and every SNAPSHOT_EVERY.
    let blocks_now = top_blocks(v.body);
    let before: HashMap<String, Value> = v
        .previous
        .map(top_blocks)
        .unwrap_or_default()
        .into_iter()
        .collect();
    let order: Vec<&String> = blocks_now.iter().map(|(s, _)| s).collect();
    let changed: Map<String, Value> = blocks_now
        .iter()
        .filter(|(s, b)| before.get(s) != Some(b))
        .map(|(s, b)| (s.clone(), b.clone()))
        .collect();
    let snapshot = (revision == 1 || revision.is_multiple_of(SNAPSHOT_EVERY)).then(|| body_text.clone());
    let changes = match v.previous {
        Some(p) => diff(&text_segments(p), &text_segments(v.body)),
        None => text_segments(v.body)
            .into_iter()
            .enumerate()
            .map(|(i, (s, t))| Change {
                segment: s,
                change: SegmentChange::Created,
                text: t,
                previous: None,
                position: Some(i as u32),
                related: None,
            })
            .collect(),
    };
    let count = |k: SegmentChange| changes.iter().filter(|c| c.change == k).count() as i64;
    let n = if revision == 1 {
        ctx.tx().execute(
            "INSERT INTO documents (id, name, status, settings, body, words, revision, created_at, updated_at)
             VALUES (?1, ?2, 'active', ?3, ?4, ?5, 1, ?6, ?6)",
            params![
                id.to_string(),
                v.name.unwrap_or_default(),
                serde_json::to_string(&v.settings.cloned().unwrap_or_default()).unwrap_or_default(),
                body_text,
                words,
                now
            ],
        )
    } else {
        ctx.tx().execute(
            "UPDATE documents SET body = ?2, words = ?3, revision = ?4, updated_at = ?5,
                 name = COALESCE(?6, name), settings = COALESCE(?7, settings), status = COALESCE(?8, status)
             WHERE id = ?1 AND revision = ?4 - 1",
            params![
                id.to_string(),
                body_text,
                words,
                revision,
                now,
                v.name,
                v.settings.map(|s| serde_json::to_string(s).unwrap_or_default()),
                v.status
            ],
        )
    }
    .map_err(|e| storage(ctx, e))?;
    if n != 1 {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "This document changed. Nothing was changed.",
        ));
    }
    ctx.tx()
        .execute(
            "INSERT INTO document_versions (document_id, revision, at, kind, block_order, blocks, snapshot, words,
                 created, edited, moved, deleted, restored_from)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                id.to_string(),
                revision,
                now,
                v.kind,
                serde_json::to_string(&order).unwrap_or_default(),
                Value::Object(changed).to_string(),
                snapshot,
                words,
                count(SegmentChange::Created) + count(SegmentChange::Split),
                count(SegmentChange::Edited),
                count(SegmentChange::Moved),
                count(SegmentChange::Deleted) + count(SegmentChange::Merged),
                v.restored_from
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    // Segment history and one audited event per change.
    for c in &changes {
        let origins: Vec<ChangeOrigin> = match c.change {
            SegmentChange::Deleted | SegmentChange::Merged => Vec::new(),
            _ => v.origins.get(&c.segment).cloned().unwrap_or_default(),
        };
        let origins_json = serde_json::to_string(&origins).unwrap_or_else(|_| "[]".into());
        ctx.tx()
            .execute(
                "INSERT INTO segment_history (document_id, segment_id, revision, at, change, text, previous_text,
                     position, related, origins)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id.to_string(),
                    c.segment,
                    revision,
                    now,
                    c.change.as_str(),
                    c.text,
                    c.previous,
                    c.position,
                    c.related,
                    origins_json
                ],
            )
            .map_err(|e| storage(ctx, e))?;
        let cut = |s: &str| s.chars().take(EVENT_TEXT).collect::<String>();
        ctx.emit(
            &format!("segment.{}", c.change.as_str()),
            Some(c.segment.clone()),
            Some(Revision(revision)),
            json!({
                "document_id": id,
                "segment_id": c.segment,
                "revision": revision,
                "text": cut(&c.text),
                "previous_text": c.previous.as_deref().map(cut),
                "position": c.position,
                "related": c.related,
                "origins": origins,
            }),
        );
    }
    // How the paper looks, apart from its words: recorded as formatting, never as authorship.
    if let Some(f) = v
        .previous
        .and_then(|p| crate::layout::formatting_changes(p, v.body))
    {
        let mut payload = json!({ "document_id": id, "revision": revision });
        if let (Some(o), Some(f)) = (payload.as_object_mut(), f.as_object()) {
            o.extend(f.clone());
        }
        ctx.emit(
            "document.formatted",
            Some(id.to_string()),
            Some(Revision(revision)),
            payload,
        );
    }
    let view = get(ctx.tx(), id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "document vanished"))?;
    let summary =
        serde_json::to_value(&view.summary).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))?;
    ctx.emit(
        &format!("document.{}", v.kind),
        Some(id.to_string()),
        Some(Revision(revision)),
        // The stored text's SHA-256 binds the paper to the record: a paper edited outside Folio
        // no longer matches its last save (`integrity::check`, audit 2026-12).
        json!({ "summary": summary, "changes": changes.len(), "restored_from": v.restored_from,
                "body_sha256": crate::integrity::body_sha256(&body_text) }),
    );
    serde_json::to_value(&view).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

/// Write a document version made by combining two copies of a group project (ADR-0060), in the
/// combining command's transaction: a new document (`previous` None, revision 1) or the next
/// revision of an existing one. The body is validated as any save; `origins` are the core's.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_combined(
    ctx: &mut HandlerCtx<'_>,
    id: Id<kinds::Document>,
    revision: u64,
    body: &Value,
    previous: Option<&Value>,
    origins: &HashMap<String, Vec<ChangeOrigin>>,
    name: Option<&str>,
    settings: Option<&DocumentSettings>,
) -> Result<Value, ErrorEnvelope> {
    body_ok(ctx, body)?;
    write_version(
        ctx,
        id,
        revision,
        NewVersion {
            kind: "combined",
            body,
            previous,
            origins,
            restored_from: None,
            name,
            settings,
            status: None,
        },
    )
}

/// Write the next version of a paper changed by another command on the student's behalf (a
/// source merge re-pointing citations, a typed citation linked to its source; ADR-0067), in that
/// command's transaction. `kind` names the version (`document.<kind>` is emitted); the body is
/// validated as any save. Returns the new revision.
pub(crate) fn write_rewritten(
    ctx: &mut HandlerCtx<'_>,
    id: Id<kinds::Document>,
    kind: &'static str,
    body: &Value,
) -> Result<u64, ErrorEnvelope> {
    let d = get(ctx.tx(), id).map_err(|e| storage(ctx, e))?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That document does not exist. Nothing was changed.",
        )
    })?;
    body_ok(ctx, body)?;
    let revision = d.summary.revision.0 + 1;
    write_version(
        ctx,
        id,
        revision,
        NewVersion {
            kind,
            body,
            previous: Some(&d.body),
            origins: &HashMap::new(),
            restored_from: None,
            name: None,
            settings: None,
            status: None,
        },
    )?;
    Ok(revision)
}

/// Change a paper's settings for another command (the citation-style change, ADR-0067), recorded
/// as `document.settings_changed` like any settings change. Returns the result of the change.
pub(crate) fn set_settings_for(
    ctx: &mut HandlerCtx<'_>,
    settings: &DocumentSettings,
) -> Result<Value, ErrorEnvelope> {
    settings_ok(ctx, settings)?;
    meta_change(ctx, "settings_changed", None, Some(settings), None)
}

/// A thesaurus change names the word, its replacement (letters, spaces, ' and -) and the
/// dictionary meaning it was offered for (`wn31:<n>`).
fn thesaurus_ok(word: &str, replacement: &str, sense: &str) -> bool {
    let words = |w: &str| {
        let n = w.chars().count();
        (1..=100).contains(&n)
            && w.chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '\u{2019}' | '-' | '.'))
    };
    words(word)
        && words(replacement)
        && sense
            .strip_prefix("wn31:")
            .is_some_and(|n| !n.is_empty() && n.len() <= 7 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Origins the window reported, checked: only for segments in the new body; `restored` is the
/// core's alone; values bounded.
fn origins_of(
    ctx: &HandlerCtx<'_>,
    reports: &[csm::SegmentOriginReport],
    body: &Value,
) -> Result<HashMap<String, Vec<ChangeOrigin>>, ErrorEnvelope> {
    if reports.len() > 10_000 {
        return Err(invalid(ctx, "Too many change reports in one save."));
    }
    let present: HashSet<String> = text_segments(body).into_iter().map(|(s, _)| s).collect();
    let mut out: HashMap<String, Vec<ChangeOrigin>> = HashMap::new();
    for r in reports {
        match &r.origin {
            ChangeOrigin::Restored { .. } => return Err(invalid(ctx, "Only Folio records a restore.")),
            ChangeOrigin::Combined { .. } => {
                return Err(invalid(
                    ctx,
                    "Only Folio records passages combined from two copies.",
                ))
            }
            ChangeOrigin::PastedExternal { url: Some(u), .. }
                if u.len() > 2_000 || !(u.starts_with("https://") || u.starts_with("http://")) =>
            {
                return Err(invalid(
                    ctx,
                    "A pasted web address must start with https:// or http://.",
                ))
            }
            ChangeOrigin::PastedInternal { ref_id: Some(x), .. } if x.len() > 100 => {
                return Err(invalid(ctx, "A paste reference is malformed."))
            }
            ChangeOrigin::AiInserted { suggestion_id }
                if suggestion_id.is_empty() || suggestion_id.len() > 100 =>
            {
                return Err(invalid(ctx, "An AI suggestion reference is malformed."))
            }
            ChangeOrigin::WritingCheck {
                rule, flagged, fix, ..
            } if !csm::writing::valid_rule_id(rule)
                || flagged.as_ref().is_some_and(|w| w.chars().count() > 200)
                || fix.as_ref().is_some_and(|w| w.chars().count() > 200) =>
            {
                return Err(invalid(ctx, "A writing-check rule name is malformed."))
            }
            ChangeOrigin::Thesaurus {
                word,
                replacement,
                sense,
            } if !thesaurus_ok(word, replacement, sense) => {
                return Err(invalid(ctx, "A thesaurus change is malformed."))
            }
            ChangeOrigin::RunOutput { run_id, output } => {
                // Only a run Folio recorded in this project, and one of its outputs.
                if run_id.parse::<Id<kinds::CodeRun>>().is_err() {
                    return Err(invalid(ctx, "A run reference is malformed."));
                }
                if !crate::compute::output_exists(ctx.tx(), run_id, *output).map_err(|e| storage(ctx, e))? {
                    return Err(invalid(
                        ctx,
                        "The paper names the output of a run that is not in this project.",
                    ));
                }
            }
            // Only the picture placed from that file is "imported" (ADR-0074); words never are.
            ChangeOrigin::Imported { asset_id }
                if pictures(body)
                    .get(&r.segment_id)
                    .is_none_or(|p| p.asset_id.as_deref() != Some(asset_id.as_str())) =>
            {
                return Err(invalid(
                    ctx,
                    "Only a picture placed from that file can be recorded as imported.",
                ))
            }
            _ => {}
        }
        // A report for a segment no longer in the body changed nothing that remains.
        if !present.contains(&r.segment_id) {
            continue;
        }
        // Text pasted from a web address names the project's source captured from that address,
        // as Folio matches it now (ADR-0029); the window cannot name one itself.
        let origin = match &r.origin {
            ChangeOrigin::PastedExternal { url, .. } => ChangeOrigin::PastedExternal {
                url: url.clone(),
                source_id: match url {
                    Some(u) => crate::capture::source_for_url(ctx.tx(), u)
                        .map_err(|e| storage(ctx, e))?
                        .map(|id| id.to_string()),
                    None => None,
                },
            },
            o => o.clone(),
        };
        let list = out.entry(r.segment_id.clone()).or_default();
        if !list.contains(&origin) {
            list.push(origin);
        }
    }
    Ok(out)
}

fn body_ok(ctx: &HandlerCtx<'_>, body: &Value) -> Result<(), ErrorEnvelope> {
    let refs = validate(body).map_err(|w| invalid(ctx, &w))?;
    check_references(ctx.tx(), &refs).map_err(|w| invalid(ctx, &w))
}

fn create(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: CreateDocument = decode(ctx, payload)?;
    let name = name_ok(ctx, &p.name)?;
    // A new paper starts in the style the assignment requires, when the student gave one.
    let settings = match p.settings {
        Some(s) => s,
        None => DocumentSettings {
            style: crate::assignment::required_style(ctx.tx())
                .map_err(|e| storage(ctx, e))?
                .unwrap_or_default(),
            ..DocumentSettings::default()
        },
    };
    settings_ok(ctx, &settings)?;
    let id: Id<kinds::Document> = Id::new();
    let body = empty_body();
    write_version(
        ctx,
        id,
        1,
        NewVersion {
            kind: "created",
            body: &body,
            previous: None,
            origins: &HashMap::new(),
            restored_from: None,
            name: Some(&name),
            settings: Some(&settings),
            status: None,
        },
    )
}

fn meta_change(
    ctx: &mut HandlerCtx<'_>,
    kind: &str,
    name: Option<&str>,
    settings: Option<&DocumentSettings>,
    status: Option<&str>,
) -> Result<Value, ErrorEnvelope> {
    let d = current(ctx)?;
    write_version(
        ctx,
        d.summary.id,
        d.summary.revision.0 + 1,
        NewVersion {
            kind,
            body: &d.body,
            previous: Some(&d.body),
            origins: &HashMap::new(),
            restored_from: None,
            name,
            settings,
            status,
        },
    )
}

fn rename(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RenameDocument = decode(ctx, payload)?;
    let name = name_ok(ctx, &p.name)?;
    meta_change(ctx, "renamed", Some(&name), None, None)
}

fn set_settings(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetDocumentSettings = decode(ctx, payload)?;
    settings_ok(ctx, &p.settings)?;
    let before = current(ctx)?.settings.layout;
    let out = meta_change(ctx, "settings_changed", None, Some(&p.settings), None)?;
    // A change of page setup or styles is formatting, recorded as such.
    if let Some(parts) = crate::layout::layout_changes(before.as_ref(), p.settings.layout.as_ref()) {
        let id = ctx.target().map(|t| t.record_id.clone()).unwrap_or_default();
        let rev = out
            .pointer("/summary/revision")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        ctx.emit(
            "document.layout_changed",
            Some(id.clone()),
            Some(Revision(rev)),
            json!({ "document_id": id, "revision": rev, "changed": parts, "layout": p.settings.layout }),
        );
    }
    Ok(out)
}

fn archive(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    meta_change(ctx, "archived", None, None, Some("archived"))
}

fn unarchive(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    meta_change(ctx, "unarchived", None, None, Some("active"))
}

fn save(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SaveDocument = decode(ctx, payload)?;
    let d = current(ctx)?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(
            ctx,
            "This document is archived; restore it from the archive to edit it.",
        ));
    }
    body_ok(ctx, &p.body)?;
    let origins = origins_of(ctx, &p.origins, &p.body)?;
    let revision = d.summary.revision.0 + 1;
    let view = write_version(
        ctx,
        d.summary.id,
        revision,
        NewVersion {
            kind: "saved",
            body: &p.body,
            previous: Some(&d.body),
            origins: &origins,
            restored_from: None,
            name: None,
            settings: None,
            status: None,
        },
    )?;
    incorporate_suggestions(ctx, d.summary.id, revision)?;
    record_pictures(ctx, d.summary.id, revision, &d.body, &p.body, &p.origins);
    Ok(view)
}

/// A picture in a paper body, by its passage id (ADR-0074).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PictureInBody {
    pub asset_id: Option<String>,
    pub evidence_id: Option<String>,
    pub source_id: Option<String>,
}

/// Every picture (`image` node) in a body, by segment id.
pub fn pictures(body: &Value) -> HashMap<String, PictureInBody> {
    fn go(n: &Value, out: &mut HashMap<String, PictureInBody>) {
        if n.get("type").and_then(Value::as_str) == Some("image") {
            if let Some(seg) = seg_of(n) {
                let a = |k: &str| {
                    n.pointer(&format!("/attrs/{k}"))
                        .and_then(Value::as_str)
                        .map(String::from)
                };
                out.insert(
                    seg.to_string(),
                    PictureInBody {
                        asset_id: a("assetId"),
                        evidence_id: a("evidenceId"),
                        source_id: a("sourceId"),
                    },
                );
            }
            return;
        }
        for k in n.get("content").and_then(Value::as_array).into_iter().flatten() {
            go(k, out);
        }
    }
    let mut out = HashMap::new();
    go(body, &mut out);
    out
}

/// One `document.picture_inserted` event for each picture this save put in the paper, saying
/// where it came from as far as the record shows: `imported` (a file from the student's computer,
/// declared by the window and checked above), `figure` (a saved figure from Glass Screen) or
/// `not_reported` (a picture source placed from the library, or anything unseen). Never guessed.
fn record_pictures(
    ctx: &mut HandlerCtx<'_>,
    id: Id<kinds::Document>,
    revision: u64,
    old: &Value,
    new: &Value,
    reports: &[csm::SegmentOriginReport],
) {
    let before = pictures(old);
    let mut added: Vec<(String, PictureInBody)> = pictures(new)
        .into_iter()
        .filter(|(seg, _)| !before.contains_key(seg))
        .collect();
    added.sort_by(|a, b| a.0.cmp(&b.0));
    for (seg, p) in added {
        let imported = reports.iter().any(|r| {
            r.segment_id == seg && matches!(&r.origin, ChangeOrigin::Imported { asset_id } if Some(asset_id) == p.asset_id.as_ref())
        });
        let origin = if imported {
            "imported"
        } else if p.evidence_id.is_some() {
            "figure"
        } else {
            "not_reported"
        };
        ctx.emit(
            "document.picture_inserted",
            Some(seg.clone()),
            Some(Revision(revision)),
            json!({
                "document_id": id,
                "segment_id": seg,
                "revision": revision,
                "asset_id": p.asset_id,
                "evidence_id": p.evidence_id,
                "source_id": p.source_id,
                "origin": origin,
            }),
        );
    }
}

/// Passages this save recorded as taking in an accepted AI suggestion: the suggestion is now
/// incorporated, with the real segment id (in the same transaction, so a refusal changes nothing).
fn incorporate_suggestions(
    ctx: &mut HandlerCtx<'_>,
    id: Id<kinds::Document>,
    revision: u64,
) -> Result<(), ErrorEnvelope> {
    let rows: Vec<(String, String, String)> = {
        let mut st = ctx
            .tx()
            .prepare(
                "SELECT segment_id, text, origins FROM segment_history
                 WHERE document_id = ?1 AND revision = ?2 AND origins LIKE '%ai_inserted%' ORDER BY rowid",
            )
            .map_err(|e| storage(ctx, e))?;
        let rows = st
            .query_map(params![id.to_string(), revision], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .and_then(|r| r.collect::<rusqlite::Result<Vec<_>>>());
        rows.map_err(|e| storage(ctx, e))?
    };
    for (segment, text, origins) in rows {
        let origins: Vec<ChangeOrigin> = serde_json::from_str(&origins).unwrap_or_default();
        for o in origins {
            if let ChangeOrigin::AiInserted { suggestion_id } = o {
                crate::assistant::incorporate_from_save(
                    ctx,
                    &suggestion_id,
                    &segment,
                    &id.to_string(),
                    &text,
                )?;
            }
        }
    }
    Ok(())
}

fn restore(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RestoreDocument = decode(ctx, payload)?;
    let d = current(ctx)?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(
            ctx,
            "This document is archived; restore it from the archive first.",
        ));
    }
    if p.revision >= d.summary.revision.0 {
        return Err(invalid(ctx, "Choose an earlier version to restore."));
    }
    let old = version(ctx.tx(), d.summary.id, p.revision)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That version does not exist. Nothing was changed.",
            )
        })?;
    // What it cites must still exist; withdrawn claims and rejected evidence still exist.
    body_ok(ctx, &old.body)?;
    let origins: HashMap<String, Vec<ChangeOrigin>> = text_segments(&old.body)
        .into_iter()
        .map(|(s, _)| {
            (
                s,
                vec![ChangeOrigin::Restored {
                    from_revision: p.revision,
                    draft_at: None,
                }],
            )
        })
        .collect();
    write_version(
        ctx,
        d.summary.id,
        d.summary.revision.0 + 1,
        NewVersion {
            kind: "restored",
            body: &old.body,
            previous: Some(&d.body),
            origins: &origins,
            restored_from: Some(p.revision),
            name: None,
            settings: None,
            status: None,
        },
    )
}

// ---------------------------------------------------------------------------------------------
// Restoring one passage (track changes: reject a change)

/// What restoring a passage did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassageRestore {
    /// Its text (and inline citations and notes) as in the older version.
    Text,
    /// It had been removed since; it is back where it stood.
    PutBack,
    /// It was added since; it is taken out.
    TakenOut,
}

impl PassageRestore {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::PutBack => "put_back",
            Self::TakenOut => "taken_out",
        }
    }
}

/// Path (content indices) of the text block with this segment id.
fn path_of(node: &Value, seg: &str) -> Option<Vec<usize>> {
    fn go(n: &Value, seg: &str, path: &mut Vec<usize>) -> bool {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
        if TEXTBLOCKS.contains(&ty) {
            return seg_of(n) == Some(seg);
        }
        if let Some(c) = n.get("content").and_then(Value::as_array) {
            for (i, k) in c.iter().enumerate() {
                path.push(i);
                if go(k, seg, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }
    let mut path = Vec::new();
    go(node, seg, &mut path).then_some(path)
}

fn at_path<'a>(node: &'a Value, path: &[usize]) -> Option<&'a Value> {
    path.iter()
        .try_fold(node, |n, &i| n.get("content")?.as_array()?.get(i))
}

fn content_mut<'a>(node: &'a mut Value, path: &[usize]) -> Option<&'a mut Vec<Value>> {
    let mut n = node;
    for &i in path {
        n = n.get_mut("content")?.as_array_mut()?.get_mut(i)?;
    }
    n.as_object_mut()?
        .entry("content")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
}

/// Ids of citations and notes in a node (to keep them unique when a passage comes back).
fn inline_ids(node: &Value, cites: &mut HashSet<String>, notes: &mut HashSet<String>) {
    match node.get("type").and_then(Value::as_str) {
        Some("citation") => {
            if let Some(c) = node.pointer("/attrs/citationId").and_then(Value::as_str) {
                cites.insert(c.to_string());
            }
        }
        Some("footnote") => {
            if let Some(c) = node.pointer("/attrs/id").and_then(Value::as_str) {
                notes.insert(c.to_string());
            }
        }
        _ => {}
    }
    for k in node
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        inline_ids(k, cites, notes);
    }
}

/// A citation or note in the passage coming back whose id the paper now uses elsewhere gets a
/// new id (the paper's ids must stay unique; what it points at is unchanged).
fn renumber_clashes(passage: &mut Value, paper: &Value) {
    let (mut cites, mut notes) = (HashSet::new(), HashSet::new());
    inline_ids(paper, &mut cites, &mut notes);
    fn go(n: &mut Value, cites: &HashSet<String>, notes: &HashSet<String>) {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("").to_string();
        if let Some(a) = n.get_mut("attrs").and_then(Value::as_object_mut) {
            if ty == "citation"
                && a.get("citationId")
                    .and_then(Value::as_str)
                    .is_some_and(|c| cites.contains(c))
            {
                a.insert(
                    "citationId".into(),
                    json!(Id::<kinds::Citation>::new().to_string()),
                );
            }
            if ty == "footnote"
                && a.get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|c| notes.contains(c))
            {
                let fresh = Id::<kinds::Segment>::new().to_string().replacen("seg_", "fn_", 1);
                a.insert("id".into(), json!(fresh));
            }
        }
        for k in n
            .get_mut("content")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            go(k, cites, notes);
        }
    }
    go(passage, &cites, &notes);
}

/// The current body with one passage as it was in an older body. Pure; `Err` in words.
pub fn restore_passage_in(old: &Value, cur: &Value, seg: &str) -> Result<(Value, PassageRestore), String> {
    let mut out = cur.clone();
    match (path_of(old, seg), path_of(cur, seg)) {
        (Some(op), Some(cp)) => {
            let mut passage = at_path(old, &op)
                .cloned()
                .ok_or("Folio could not read that version.")?;
            let (last, parent) = cp.split_last().ok_or("Folio could not read the paper.")?;
            // The ids elsewhere in the paper (this passage's own are being replaced).
            let mut rest = cur.clone();
            if let Some(c) = content_mut(&mut rest, parent) {
                c[*last] = json!({ "type": "paragraph", "attrs": { "segmentId": seg } });
            }
            renumber_clashes(&mut passage, &rest);
            if at_path(cur, &cp) == at_path(old, &op) {
                return Err("This passage is already as it was in that version.".into());
            }
            let c = content_mut(&mut out, parent).ok_or("Folio could not read the paper.")?;
            c[*last] = passage;
            Ok((out, PassageRestore::Text))
        }
        (Some(op), None) => {
            let mut passage = at_path(old, &op)
                .cloned()
                .ok_or("Folio could not read that version.")?;
            renumber_clashes(&mut passage, cur);
            let (idx, parent) = op.split_last().ok_or("Folio could not read that version.")?;
            // The container it was in: the paper itself, or a block that is still there.
            let container_path: Vec<usize> = if parent.is_empty() {
                Vec::new()
            } else {
                let container = at_path(old, parent).ok_or("Folio could not read that version.")?;
                let cseg = seg_of(container).ok_or("Folio could not read that version.")?;
                find_block(cur, cseg).ok_or(
                    "The list, quotation or table this passage was in has been removed since; restore the whole version to bring it back.",
                )?
            };
            let siblings_old = at_path(old, parent)
                .and_then(|n| n.get("content"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let c = content_mut(&mut out, &container_path).ok_or("Folio could not read the paper.")?;
            // After the nearest block that stood before it and is still in the same container.
            let mut at = 0;
            for prev in siblings_old[..*idx].iter().rev() {
                if let Some(ps) = seg_of(prev) {
                    if let Some(i) = c.iter().position(|b| seg_of(b) == Some(ps)) {
                        at = i + 1;
                        break;
                    }
                }
            }
            c.insert(at, passage);
            Ok((out, PassageRestore::PutBack))
        }
        (None, Some(cp)) => {
            // Take it out; a list item or quotation left empty goes with it (never a table cell).
            let mut path = cp;
            loop {
                let (last, parent) = path.split_last().ok_or("Folio could not read the paper.")?;
                let parent_ty = at_path(&out, parent)
                    .and_then(|n| n.get("type"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let len = at_path(&out, parent)
                    .and_then(|n| n.get("content"))
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                if matches!(parent_ty.as_str(), "tableCell" | "tableHeader") && len <= 1 {
                    return Err(
                        "A table cell cannot be left empty; edit the table in the paper instead.".into(),
                    );
                }
                if parent_ty == "listItem" && *last == 0 && len > 1 {
                    return Err("This passage starts a list item that holds more; edit the list in the paper instead.".into());
                }
                let empties = matches!(
                    parent_ty.as_str(),
                    "listItem" | "bulletList" | "orderedList" | "blockquote"
                );
                if empties && len <= 1 && !parent.is_empty() {
                    path = parent.to_vec();
                    continue;
                }
                let (last, parent) = (*last, parent.to_vec());
                content_mut(&mut out, &parent)
                    .ok_or("Folio could not read the paper.")?
                    .remove(last);
                break;
            }
            Ok((out, PassageRestore::TakenOut))
        }
        (None, None) => Err("That passage is in neither version.".into()),
    }
}

/// Path of any block with this segment id.
fn find_block(node: &Value, seg: &str) -> Option<Vec<usize>> {
    fn go(n: &Value, seg: &str, path: &mut Vec<usize>) -> bool {
        if !path.is_empty() && seg_of(n) == Some(seg) {
            return true;
        }
        if let Some(c) = n.get("content").and_then(Value::as_array) {
            for (i, k) in c.iter().enumerate() {
                path.push(i);
                if go(k, seg, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }
    let mut path = Vec::new();
    go(node, seg, &mut path).then_some(path)
}

fn restore_passage(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RestorePassage = decode(ctx, payload)?;
    let d = current(ctx)?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(
            ctx,
            "This document is archived; restore it from the archive first.",
        ));
    }
    if p.revision >= d.summary.revision.0 {
        return Err(invalid(ctx, "Choose an earlier version to restore from."));
    }
    let old = version(ctx.tx(), d.summary.id, p.revision)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "That version does not exist. Nothing was changed.",
            )
        })?;
    let (body, what) = restore_passage_in(&old.body, &d.body, &p.segment_id).map_err(|w| invalid(ctx, &w))?;
    body_ok(ctx, &body)?;
    let origins: HashMap<String, Vec<ChangeOrigin>> = if what == PassageRestore::TakenOut {
        HashMap::new()
    } else {
        HashMap::from([(
            p.segment_id.clone(),
            vec![ChangeOrigin::Restored {
                from_revision: p.revision,
                draft_at: None,
            }],
        )])
    };
    let revision = d.summary.revision.0 + 1;
    let view = write_version(
        ctx,
        d.summary.id,
        revision,
        NewVersion {
            kind: "passage_restored",
            body: &body,
            previous: Some(&d.body),
            origins: &origins,
            restored_from: None,
            name: None,
            settings: None,
            status: None,
        },
    )?;
    ctx.emit(
        "passage.restored",
        Some(p.segment_id.clone()),
        Some(Revision(revision)),
        json!({
            "document_id": d.summary.id,
            "segment_id": p.segment_id,
            "from_revision": p.revision,
            "revision": revision,
            "action": what.as_str(),
        }),
    );
    Ok(view)
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ConvertFigures {
    /// The pictures (passage ids) the student saw in the preview and confirmed.
    segment_ids: Vec<String>,
}

/// `document.convert_figures {segment_ids}` (student; target = the paper at the revision seen):
/// each named older figure (picture + written caption, from before ADR-0042) becomes one figure
/// node; caption words that differ from Folio's label and credit are kept as its title. Written
/// as a new version (`document.figures_converted`) plus `figures.converted` listing each figure
/// with its caption as written and the title kept. Nothing earlier changes.
fn convert_figures(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: ConvertFigures = decode(ctx, payload)?;
    let d = current(ctx)?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(
            ctx,
            "This document is archived; restore it from the archive first.",
        ));
    }
    if p.segment_ids.is_empty() {
        return Err(invalid(ctx, "Choose at least one figure to convert."));
    }
    let (body, done) =
        crate::paperfigures::convert_old(ctx.tx(), &d.body, &p.segment_ids).map_err(|w| invalid(ctx, &w))?;
    body_ok(ctx, &body)?;
    let revision = d.summary.revision.0 + 1;
    let view = write_version(
        ctx,
        d.summary.id,
        revision,
        NewVersion {
            kind: "figures_converted",
            body: &body,
            previous: Some(&d.body),
            origins: &HashMap::new(),
            restored_from: None,
            name: None,
            settings: None,
            status: None,
        },
    )?;
    ctx.emit(
        "figures.converted",
        Some(d.summary.id.to_string()),
        Some(Revision(revision)),
        json!({
            "document_id": d.summary.id,
            "revision": revision,
            "figures": done.iter().map(|f| json!({
                "segment_id": f.segment_id,
                "caption_segments": f.caption_segments,
                "caption_as_written": f.caption_text,
                "title_kept": f.title,
                "page": f.page,
            })).collect::<Vec<_>>(),
        }),
    );
    Ok(view)
}

// ---------------------------------------------------------------------------------------------
// Draft journal (ADR-0053) and exports

fn draft_dir(ctx: &HandlerCtx<'_>) -> Result<std::path::PathBuf, ErrorEnvelope> {
    match (ctx.data_root(), ctx.open_project()) {
        (Some(root), Some(pid)) => Ok(crate::project::project_dir(root, pid)),
        _ => Err(ctx.error(
            ErrorCode::NotFoundProject,
            "Open the project first. Nothing was changed.",
        )),
    }
}

fn draft_of(
    ctx: &HandlerCtx<'_>,
    d: &DocumentView,
) -> Result<(csm::DraftOffer, Value, crate::drafts::Entry, std::path::PathBuf), ErrorEnvelope> {
    let dir = draft_dir(ctx)?;
    let path = crate::drafts::journal_path(&dir, d.summary.id);
    let (offer, body, entry) = crate::drafts::offer(ctx.tx(), &dir, d.summary.id)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| {
            ctx.error(
                ErrorCode::NotFoundRecord,
                "There are no unsaved words to bring back for this paper. Nothing was changed.",
            )
        })?;
    Ok((offer, body, entry, path))
}

/// The journal's text becomes a new version. Every passage it changed carries the origin
/// `restored` (from the journal, with its time), beside the origins the editor had declared.
fn recover_draft(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let d = current(ctx)?;
    if d.summary.status == DocumentStatus::Archived {
        return Err(invalid(ctx, "This document is archived; bring it back first."));
    }
    let (offer, body, entry, path) = draft_of(ctx, &d)?;
    body_ok(ctx, &body)?;
    let mut origins = origins_of(ctx, &entry.origins, &body)?;
    let before: HashMap<String, String> = text_segments(&d.body).into_iter().collect();
    let restored = ChangeOrigin::Restored {
        from_revision: entry.base_revision,
        draft_at: Some(entry.at),
    };
    for (seg, text) in text_segments(&body) {
        if before.get(&seg) != Some(&text) {
            let list = origins.entry(seg).or_default();
            if !list.contains(&restored) {
                list.push(restored.clone());
            }
        }
    }
    let revision = d.summary.revision.0 + 1;
    let view = write_version(
        ctx,
        d.summary.id,
        revision,
        NewVersion {
            kind: "recovered",
            body: &body,
            previous: Some(&d.body),
            origins: &origins,
            restored_from: None,
            name: None,
            settings: None,
            status: None,
        },
    )?;
    ctx.emit(
        "document.draft_recovered",
        Some(d.summary.id.to_string()),
        Some(Revision(revision)),
        json!({
            "document_id": d.summary.id, "revision": revision, "base_revision": entry.base_revision,
            "journaled_at": entry.at, "words_added": offer.words_added, "words_removed": offer.words_removed,
            "passages": offer.passages,
        }),
    );
    ctx.after_commit(move || {
        let _ = std::fs::remove_file(path);
    });
    Ok(view)
}

/// The student chose not to bring the journal back: recorded with what it held, then removed.
fn discard_draft(ctx: &mut HandlerCtx<'_>, _p: &Value) -> Result<Value, ErrorEnvelope> {
    let d = current(ctx)?;
    let (offer, _, entry, path) = draft_of(ctx, &d)?;
    let body = json!({
        "document_id": d.summary.id, "revision": d.summary.revision.0, "base_revision": entry.base_revision,
        "journaled_at": entry.at, "words_added": offer.words_added, "words_removed": offer.words_removed,
        "passages": offer.passages,
    });
    ctx.emit(
        "document.draft_discarded",
        Some(d.summary.id.to_string()),
        Some(d.summary.revision),
        body.clone(),
    );
    ctx.after_commit(move || {
        let _ = std::fs::remove_file(path);
    });
    Ok(body)
}

/// Formats an export can be written in (`instructor`: the instructor report PDF).
pub const EXPORT_FORMATS: &[&str] = &["docx", "pdf", "html", "md", "txt", "instructor"];

/// Record that Folio wrote an export of a paper: the format, the version exported, the file's
/// name (never its folder), size and SHA-256. Host only: the host wrote the file.
fn export_written(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let id: Id<kinds::Document> = payload["document_id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid(ctx, "Say which paper was exported."))?;
    let format = payload["format"].as_str().unwrap_or("");
    if !EXPORT_FORMATS.contains(&format) {
        return Err(invalid(ctx, "That is not an export format."));
    }
    let sha = payload["sha256"].as_str().unwrap_or("");
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid(ctx, "The file's fingerprint is malformed."));
    }
    // The name only: anything that looks like a folder is cut off.
    let file_name: String = payload["file_name"]
        .as_str()
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect();
    let bytes = payload["bytes"].as_u64().unwrap_or(0);
    let d = get(ctx.tx(), id).map_err(|e| storage(ctx, e))?.ok_or_else(|| {
        ctx.error(
            ErrorCode::NotFoundRecord,
            "That document does not exist. Nothing was recorded.",
        )
    })?;
    let body = json!({
        "document_id": id, "revision": d.summary.revision.0, "format": format, "file_name": file_name,
        "bytes": bytes, "sha256": sha.to_ascii_lowercase(), "words": d.summary.words,
    });
    ctx.emit(
        "document.exported",
        Some(id.to_string()),
        Some(d.summary.revision),
        body.clone(),
    );
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str, t: &str) -> (String, String) {
        (id.to_string(), t.to_string())
    }

    fn p(id: &str, t: &str) -> Value {
        json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": t }] })
    }
    fn li(id: &str, kids: Vec<Value>) -> Value {
        json!({ "type": "listItem", "attrs": { "segmentId": id }, "content": kids })
    }
    fn ul(id: &str, kids: Vec<Value>) -> Value {
        json!({ "type": "bulletList", "attrs": { "segmentId": id }, "content": kids })
    }
    fn body(kids: Vec<Value>) -> Value {
        json!({ "type": "doc", "content": kids })
    }

    #[test]
    fn a_passage_in_a_list_is_restored_in_place_and_an_emptied_list_goes_with_it() {
        // Put back inside a list item that is still there, after its old neighbour.
        let old = body(vec![ul(
            "l",
            vec![
                li("i1", vec![p("a", "One")]),
                li("i2", vec![p("b", "Two"), p("c", "Two more")]),
            ],
        )]);
        let cur = body(vec![ul(
            "l",
            vec![li("i1", vec![p("a", "One")]), li("i2", vec![p("b", "Two")])],
        )]);
        let (out, what) = restore_passage_in(&old, &cur, "c").expect("put back");
        assert_eq!(what, PassageRestore::PutBack);
        assert_eq!(out, old);
        // Its list was removed since: say so instead of guessing a place.
        let gone = body(vec![p("z", "Other")]);
        assert!(restore_passage_in(&old, &gone, "c")
            .expect_err("no list")
            .contains("removed since"));
        // Taking out the only passage of the only item removes the item and the list.
        let older = body(vec![p("z", "Other")]);
        let cur = body(vec![
            p("z", "Other"),
            ul("l", vec![li("i1", vec![p("a", "One")])]),
        ]);
        let (out, what) = restore_passage_in(&older, &cur, "a").expect("taken out");
        assert_eq!(what, PassageRestore::TakenOut);
        assert_eq!(out, older);
        // A table cell is never left empty.
        let cell = json!({ "type": "table", "attrs": { "segmentId": "t" }, "content": [
            { "type": "tableRow", "attrs": { "segmentId": "r" }, "content": [
                { "type": "tableCell", "attrs": { "segmentId": "tc" }, "content": [p("q", "Cell")] }]}]});
        assert!(restore_passage_in(&body(vec![]), &body(vec![cell]), "q").is_err());
        assert!(restore_passage_in(&body(vec![]), &body(vec![]), "q").is_err());
    }

    #[test]
    fn a_restored_passage_gets_new_ids_for_citations_the_paper_now_uses_elsewhere() {
        let cite = json!({ "type": "citation", "attrs": { "citationId": "cit_1", "claimId": null, "evidenceIds": [], "sourceIds": ["s"], "locator": null } });
        let old = body(vec![
            json!({ "type": "paragraph", "attrs": { "segmentId": "a" }, "content": [{ "type": "text", "text": "Was " }, cite.clone()] }),
        ]);
        let cur = body(vec![
            p("a", "Now"),
            json!({ "type": "paragraph", "attrs": { "segmentId": "b" }, "content": [cite] }),
        ]);
        let (out, _) = restore_passage_in(&old, &cur, "a").expect("restored");
        let restored = out["content"][0]["content"][1]["attrs"]["citationId"]
            .as_str()
            .expect("id");
        assert_ne!(restored, "cit_1");
        assert_eq!(out["content"][1]["content"][0]["attrs"]["citationId"], "cit_1");
    }

    #[test]
    fn edits_moves_splits_merges_and_deletions_are_told_apart() {
        let old = vec![
            s("a", "One two."),
            s("b", "Three four."),
            s("c", "Five six."),
            s("d", "Seven."),
        ];
        let new = vec![
            s("c", "Five six."),
            s("a", "One"),
            s("x", "two."),
            s("b", "Three four. Seven."),
            s("y", "Brand new."),
        ];
        let ch = diff(&old, &new);
        let find = |id: &str, k: SegmentChange| ch.iter().find(|c| c.segment == id && c.change == k);
        assert!(find("c", SegmentChange::Moved).is_some(), "{ch:#?}");
        assert!(find("a", SegmentChange::Moved).is_none());
        assert_eq!(
            find("x", SegmentChange::Split)
                .and_then(|c| c.related.clone())
                .as_deref(),
            Some("a")
        );
        assert!(find("a", SegmentChange::Edited).is_some());
        assert!(find("y", SegmentChange::Created).is_some());
        // "d" was not right after "b" in the old order, so it is a deletion, not a merge.
        assert!(find("d", SegmentChange::Deleted).is_some());
        let ch2 = diff(&[s("p", "Alpha."), s("q", "Beta.")], &[s("p", "Alpha. Beta.")]);
        assert_eq!(
            ch2.iter()
                .find(|c| c.segment == "q")
                .map(|c| (c.change, c.related.clone())),
            Some((SegmentChange::Merged, Some("p".into())))
        );
    }

    #[test]
    fn endnotes_index_entries_and_hyphenation_settings_are_checked() {
        let seg = || Id::<kinds::Segment>::new().to_string();
        let para = |inline: Value, attrs: Value| {
            let mut a = json!({ "segmentId": seg() });
            a.as_object_mut()
                .expect("o")
                .extend(attrs.as_object().cloned().unwrap_or_default());
            json!({"type":"doc","content":[{"type":"paragraph","attrs":a,"content":[{"type":"text","text":"Hi"}, inline]}]})
        };
        let note = |kind: Value| json!({ "type": "footnote", "attrs": { "id": "fn_1", "text": "A note.", "kind": kind } });
        let entry =
            |term: &str, sub: Value| json!({ "type": "indexEntry", "attrs": { "term": term, "sub": sub } });
        for ok in [
            para(note(json!("endnote")), json!({})),
            para(note(json!("footnote")), json!({})),
            para(note(Value::Null), json!({})),
            para(entry("Photosynthesis", Value::Null), json!({ "noHyphen": true })),
            para(entry("Photosynthesis", json!("light reactions")), json!({})),
        ] {
            assert!(validate(&ok).is_ok(), "{ok}");
        }
        for bad in [
            para(note(json!("sidenote")), json!({})),
            para(entry("  ", Value::Null), json!({})),
            para(entry("A: B", Value::Null), json!({})),
            para(entry("A", json!("x\"y")), json!({})),
            para(entry(&"x".repeat(201), Value::Null), json!({})),
            para(entry("A", Value::Null), json!({ "noHyphen": "yes" })),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
        let index = json!({"type":"doc","content":[{"type":"tableOfContents","attrs":{"segmentId":seg(),"kind":"index","levels":3,"title":null}}]});
        assert!(validate(&index).is_ok());
        // An index entry has no text of its own: comments and provenance read around it.
        assert_eq!(plain_text(&para(entry("Term", Value::Null), json!({}))), "Hi");
    }

    #[test]
    fn index_columns_letters_and_see_references_are_checked() {
        let seg = || Id::<kinds::Segment>::new().to_string();
        let index = |cols: Value, letters: Value| json!({"type":"doc","content":[{"type":"tableOfContents","attrs":{"segmentId":seg(),"kind":"index","levels":3,"title":null,"columns":cols,"letters":letters}}]});
        assert!(validate(&index(json!(2), json!(true))).is_ok());
        assert!(validate(&index(json!(1), json!(false))).is_ok());
        assert!(validate(&index(Value::Null, Value::Null)).is_ok());
        assert!(validate(&index(json!(3), json!(true))).is_err());
        assert!(validate(&index(json!(2), json!("yes"))).is_err());
        let see = |s: Value| json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":seg()},"content":[{"type":"text","text":"Hi"},{"type":"indexEntry","attrs":{"term":"Energy","sub":null,"see":s}}]}]});
        assert!(validate(&see(json!("Power"))).is_ok());
        assert!(validate(&see(Value::Null)).is_ok());
        assert!(validate(&see(json!("  "))).is_err());
        assert!(validate(&see(json!("a\"b"))).is_err());
        assert!(validate(&see(json!("x".repeat(201)))).is_err());
    }

    #[test]
    fn the_contract_is_enforced() {
        let seg = || Id::<kinds::Segment>::new().to_string();
        let ok = json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":seg()},"content":[{"type":"text","text":"Hi","marks":[{"type":"bold"}]}]}]});
        assert!(validate(&ok).is_ok());
        let dup = seg();
        for bad in [
            json!({"type":"doc","content":[{"type":"paragraph","content":[]}]}),
            json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":dup},"content":[]},{"type":"paragraph","attrs":{"segmentId":dup},"content":[]}]}),
            json!({"type":"doc","content":[{"type":"codeBlock","attrs":{"segmentId":seg(),"language":"cobol"}}]}),
            json!({"type":"doc","content":[{"type":"marquee","attrs":{"segmentId":seg()}}]}),
            json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":seg()},"content":[{"type":"text","text":"x","marks":[{"type":"link"}]}]}]}),
            json!({"type":"doc","content":[{"type":"heading","attrs":{"segmentId":seg(),"level":7}}]}),
            json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":seg()},"content":[{"type":"citation","attrs":{"citationId":Id::<kinds::Citation>::new().to_string()}}]}]}),
            json!({"type":"doc","content":[],"script":"x"}),
        ] {
            assert!(validate(&bad).is_err(), "{bad}");
        }
    }
}

//! `compute`: code that ran and proofs that were checked, as first-class records — and the parts
//! of the paper they appear in (code blocks, computed outputs). The only writer of `code_runs`,
//! `code_outputs` and `compute_settings`.
//!
//! * **A run is a provenance record.** Folio (the system actor, never the window) records each
//!   run of a code block and each Lean check: the exact code and its SHA-256, the interpreter
//!   (path and version as it reported itself), when it started and ended, how it ended, which
//!   limits applied, whether the run was cut off from the network, what it printed, the files it
//!   produced (figures, tables, text) with their SHA-256, and where the code came from (the
//!   origins the editor declared for that block, e.g. typed or inserted from an AI suggestion).
//!   "This figure was produced by this code at this time" is a row here. Rows are never changed
//!   or deleted (triggers).
//! * **Only saved code runs.** The core checks that the code recorded is exactly the text of
//!   that code block in the saved paper; a run of anything else is refused.
//! * **Re-running says whether results changed**: each run names the previous run of the same
//!   block and whether its outputs' digest (and its code) differ.
//! * **Lean**: the result (proof complete, `sorry` used, errors, failed to run) is decided by
//!   Folio from Lean's own recorded messages ([`parse_lean`]), never from a model.
//! * Settings: limits for runs (student) and the local Lake project a project uses for Lean
//!   (chosen in a native folder dialog only, read, never written).

use std::collections::HashSet;

use base64::Engine;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use csm::{kinds, ErrorCode, ErrorEnvelope, Id, TimestampMs};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

/// Folio records a finished run or check (system only).
pub const RECORD: &str = "code.run.record";
/// The student sets the limits runs get.
pub const LIMITS_SET: &str = "compute.limits.set";
/// The Lake project Lean checks use (host only: the path comes from the native folder dialog).
pub const LAKE_SET: &str = "compute.lake.set";

/// Languages a code block may be written in. Only some can be run.
pub const LANGUAGES: &[&str] = &[
    "plain",
    "python",
    "r",
    "julia",
    "javascript",
    "lean",
    "bash",
    "c",
    "cpp",
    "java",
    "rust",
    "sql",
    "matlab",
    "latex",
    "json",
    "html",
    "css",
    "typescript",
    "haskell",
    "go",
];
/// Languages Folio can run (with an interpreter found on this computer) or check (Lean).
pub const RUNNABLE: &[&str] = &["python", "r", "julia", "javascript", "lean"];

const MAX_CODE: usize = 100_000;
const MAX_STREAM: usize = 1024 * 1024;
const MAX_OUTPUTS: usize = 16;
const MAX_OUTPUT_BYTES: usize = 8 * 1024 * 1024;
const MAX_LABEL: usize = 64;

/// Project-database migration: runs, their outputs, and compute settings.
pub const COMPUTE_V1: Migration = Migration {
    version: 27,
    name: "code_runs_and_proof_checks",
    sql: "
        CREATE TABLE code_runs (
            id                  TEXT PRIMARY KEY,
            kind                TEXT NOT NULL CHECK (kind IN ('run','proof')),
            document_id         TEXT NOT NULL REFERENCES documents (id),
            segment_id          TEXT NOT NULL,
            document_revision   INTEGER NOT NULL,
            language            TEXT NOT NULL,
            code                TEXT NOT NULL,
            code_sha256         TEXT NOT NULL,
            code_origins        TEXT NOT NULL,
            interpreter         TEXT NOT NULL,
            interpreter_version TEXT NOT NULL,
            started_at          INTEGER NOT NULL,
            finished_at         INTEGER NOT NULL,
            ended               TEXT NOT NULL,
            exit_code           INTEGER,
            isolation           TEXT NOT NULL,
            limits              TEXT NOT NULL,
            stdout              TEXT NOT NULL,
            stderr              TEXT NOT NULL,
            truncated           INTEGER NOT NULL DEFAULT 0,
            outputs_sha256      TEXT NOT NULL,
            previous_run_id     TEXT,
            outputs_changed     INTEGER,
            code_changed        INTEGER,
            result              TEXT,
            messages            TEXT,
            lake_project        TEXT
        );
        CREATE INDEX code_runs_block ON code_runs (document_id, segment_id, started_at);
        CREATE TABLE code_outputs (
            run_id     TEXT NOT NULL REFERENCES code_runs (id),
            idx        INTEGER NOT NULL,
            kind       TEXT NOT NULL CHECK (kind IN ('text','image','table')),
            name       TEXT NOT NULL,
            media_type TEXT NOT NULL,
            sha256     TEXT NOT NULL,
            size       INTEGER NOT NULL,
            data       BLOB NOT NULL,
            PRIMARY KEY (run_id, idx)
        );
        CREATE TABLE compute_settings (
            id            INTEGER PRIMARY KEY CHECK (id = 1),
            time_limit_s  INTEGER NOT NULL,
            memory_mb     INTEGER NOT NULL,
            lake_project  TEXT,
            revision      INTEGER NOT NULL,
            updated_at    INTEGER NOT NULL
        );
        CREATE TRIGGER code_runs_fixed BEFORE UPDATE ON code_runs
            BEGIN SELECT RAISE(ABORT, 'runs are never changed'); END;
        CREATE TRIGGER code_runs_kept BEFORE DELETE ON code_runs
            BEGIN SELECT RAISE(ABORT, 'runs are never deleted'); END;
        CREATE TRIGGER code_outputs_fixed BEFORE UPDATE ON code_outputs
            BEGIN SELECT RAISE(ABORT, 'outputs are never changed'); END;
        CREATE TRIGGER code_outputs_kept BEFORE DELETE ON code_outputs
            BEGIN SELECT RAISE(ABORT, 'outputs are never deleted'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    policy.grant(RECORD, &[ActorClass::System]);
    policy.grant(LIMITS_SET, &[ActorClass::User]);
    policy.grant(LAKE_SET, &[ActorClass::User]);
}

pub fn register(core: &mut Core) {
    for (command_type, handler) in [
        (RECORD, record as crate::Handler),
        (LIMITS_SET, set_limits),
        (LAKE_SET, set_lake),
    ] {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

// ---------------------------------------------------------------------------------------------
// The document contract for equations, code blocks and computed outputs

fn label_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_LABEL
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '_' | '-' | '.'))
}

/// Check one node of the kinds this module owns. `Ok(false)` when the node is not one of them.
/// `labels` collects equation labels (unique per document); `runs` collects the runs outputs
/// come from (checked against the project afterwards).
pub fn check_node(
    ty: &str,
    attrs: &Map<String, Value>,
    node: &Map<String, Value>,
    labels: &mut HashSet<String>,
    runs: &mut HashSet<String>,
) -> Result<bool, String> {
    let text = |k: &str| attrs.get(k).and_then(Value::as_str);
    match ty {
        "math" | "mathBlock" => {
            let latex = text("latex").ok_or("An equation has no LaTeX.")?;
            if latex.chars().count() > 4_000 {
                return Err("An equation can be up to 4,000 characters of LaTeX.".into());
            }
            if ty == "mathBlock" {
                match attrs.get("label") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(l)) if label_ok(l) => {
                        if !labels.insert(l.clone()) {
                            return Err(format!("Two equations share the label \"{l}\"."));
                        }
                    }
                    _ => return Err("An equation label uses letters, digits and : _ - . (up to 64).".into()),
                }
                if !matches!(attrs.get("numbered"), None | Some(Value::Null | Value::Bool(_))) {
                    return Err("An equation's numbering must be true or false.".into());
                }
                if node.contains_key("content") {
                    return Err("A display equation has no content of its own.".into());
                }
            }
            Ok(true)
        }
        "eqref" => {
            match text("label") {
                Some(l) if label_ok(l) => {}
                _ => return Err("A reference to an equation names its label.".into()),
            }
            Ok(true)
        }
        "codeBlock" => {
            let lang = text("language").unwrap_or("plain");
            if !LANGUAGES.contains(&lang) {
                return Err(format!("\"{lang}\" is not a code language Folio knows."));
            }
            match attrs.get("caption") {
                None | Some(Value::Null) => {}
                Some(Value::String(c)) if c.chars().count() <= 500 => {}
                _ => return Err("A listing caption is text of up to 500 characters.".into()),
            }
            if !matches!(
                attrs.get("lineNumbers"),
                None | Some(Value::Null | Value::Bool(_))
            ) {
                return Err("A code block's line numbering must be true or false.".into());
            }
            for k in node
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if k.get("type").and_then(Value::as_str) != Some("text") || k.get("marks").is_some() {
                    return Err("A code block holds plain text only.".into());
                }
            }
            Ok(true)
        }
        "chart" => {
            if !matches!(
                text("kind"),
                Some("bar" | "line" | "scatter" | "pie" | "stackedColumn" | "stackedBar")
            ) {
                return Err(
                    "A chart is a bar, stacked column, stacked bar, line, scatter or pie chart.".into(),
                );
            }
            // ADR-0077: a data table for screen readers, and patterns for black and white.
            for k in ["dataTable", "patterns"] {
                if !matches!(attrs.get(k), None | Some(Value::Null | Value::Bool(_))) {
                    return Err(format!("A chart's {k} is true or false."));
                }
            }
            match text("table") {
                Some(t) if t.parse::<Id<kinds::Segment>>().is_ok() => {}
                _ => return Err("A chart names the table its numbers come from.".into()),
            }
            for (k, max) in [
                ("figureTitle", 500),
                ("xLabel", 200),
                ("yLabel", 200),
                ("alt", 1000),
            ] {
                match attrs.get(k) {
                    None | Some(Value::Null) => {}
                    Some(Value::String(s)) if s.chars().count() <= max => {}
                    _ => return Err(format!("A chart's {k} is text of up to {max} characters.")),
                }
            }
            match attrs.get("xColumn") {
                None | Some(Value::Null) => {}
                Some(v) if v.as_u64().is_some_and(|n| n < 64) => {}
                _ => return Err("A chart's category column is a column number.".into()),
            }
            match attrs.get("series") {
                None | Some(Value::Null) => {}
                Some(Value::Array(a))
                    if a.len() <= 8 && a.iter().all(|v| v.as_u64().is_some_and(|n| n < 64)) => {}
                _ => return Err("A chart's series are up to eight column numbers.".into()),
            }
            if node.contains_key("content") {
                return Err("A chart has no content of its own.".into());
            }
            Ok(true)
        }
        "computedOutput" => {
            let run = text("runId").ok_or("A computed output names its run.")?;
            if run.parse::<Id<kinds::CodeRun>>().is_err() {
                return Err("A computed output names a malformed run.".into());
            }
            if !attrs.get("output").is_some_and(Value::is_u64) {
                return Err("A computed output names which output of its run it shows.".into());
            }
            if node.contains_key("content") {
                return Err("A computed output has no content of its own.".into());
            }
            runs.insert(run.to_string());
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// Every run a paper shows must exist in this project.
pub fn check_runs(conn: &Connection, runs: &HashSet<String>) -> Result<(), String> {
    for r in runs {
        let found: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM code_runs WHERE id = ?1)",
                [r],
                |x| x.get(0),
            )
            .map_err(|_| "Folio could not check the paper's computed outputs.".to_string())?;
        if !found {
            return Err("The paper shows a computed output whose run is not in this project.".into());
        }
    }
    Ok(())
}

/// Whether a recorded run has output `idx` (an origin naming a run's output is checked with it).
pub fn output_exists(conn: &Connection, run_id: &str, idx: u32) -> Result<bool, rusqlite::Error> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM code_outputs WHERE run_id = ?1 AND idx = ?2)",
        params![run_id, idx as i64],
        |x| x.get(0),
    )
}

/// Plain text of the nodes this module owns, for segment history and search.
pub fn node_text(n: &Value) -> Option<String> {
    let a = |k: &str| {
        n.pointer(&format!("/attrs/{k}"))
            .and_then(Value::as_str)
            .unwrap_or("")
    };
    Some(match n.get("type").and_then(Value::as_str)? {
        "math" => format!("${}$", a("latex")),
        "mathBlock" => format!("$${}$$", a("latex")),
        "eqref" => format!("({})", a("label")),
        "computedOutput" => format!("[computed output of {}]", a("runId")),
        // A chart names the table its numbers come from (its data origin) and its title, the
        // student's words. Its kind, columns, axis titles and alt text are how it is drawn:
        // changing them is formatting (ADR-0077), recorded as `document.formatted`.
        "chart" => format!("[chart of table {}: {}]", a("table"), a("figureTitle")),
        _ => return None,
    })
}

/// Whether a block is prose (counted in the word count) or code, an equation or an output.
pub fn counts_words(ty: &str) -> bool {
    !matches!(ty, "codeBlock" | "mathBlock" | "computedOutput" | "chart")
}

/// Find a block by its segment id.
pub fn find_block<'a>(body: &'a Value, seg: &str) -> Option<&'a Value> {
    if body.pointer("/attrs/segmentId").and_then(Value::as_str) == Some(seg) {
        return Some(body);
    }
    body.get("content")
        .and_then(Value::as_array)?
        .iter()
        .find_map(|k| find_block(k, seg))
}

/// The code of a code block, exactly as saved.
pub fn block_code(block: &Value) -> String {
    block
        .get("content")
        .and_then(Value::as_array)
        .map(|c| {
            c.iter()
                .filter_map(|t| t.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default()
}

pub fn sha256_hex(b: &[u8]) -> String {
    hex::encode(Sha256::digest(b))
}

// ---------------------------------------------------------------------------------------------
// Lean output

/// One message from Lean.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeanMessage {
    /// `error`, `warning` or `info`.
    pub severity: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
    pub text: String,
    /// The goal state, when the message shows one (`⊢ …`).
    pub goals: Option<String>,
}

/// What a Lean check found, decided from Lean's messages and exit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeanResult {
    /// `complete`, `sorry`, `errors` or `failed`.
    pub result: String,
    pub messages: Vec<LeanMessage>,
}

fn goals_of(text: &str) -> Option<String> {
    if !text.contains('⊢') {
        return None;
    }
    let body = text
        .strip_prefix("unsolved goals")
        .map(|r| r.trim_start_matches('\n'))
        .unwrap_or(text);
    Some(body.trim().to_string())
}

fn severity_word(s: &str) -> String {
    match s {
        "information" | "info" => "info".into(),
        "warning" => "warning".into(),
        _ => "error".into(),
    }
}

/// Read `lean --json` output (one JSON object per line) or Lean's plain output
/// (`file.lean:3:8: error: …`, with continuation lines), and decide the result: errors when any
/// message is an error, `sorry` when Lean warned that a declaration uses `sorry`, complete when
/// Lean finished cleanly, failed when it did not finish (`finished_ok` false with no error).
pub fn parse_lean(output: &str, finished_ok: bool) -> LeanResult {
    let mut messages: Vec<LeanMessage> = Vec::new();
    for line in output.lines() {
        let t = line.trim();
        if t.starts_with('{') {
            if let Ok(v) = serde_json::from_str::<Value>(t) {
                if let Some(data) = v.get("data").and_then(Value::as_str) {
                    let text = data.trim_end().to_string();
                    messages.push(LeanMessage {
                        severity: severity_word(v.get("severity").and_then(Value::as_str).unwrap_or("error")),
                        line: v.pointer("/pos/line").and_then(Value::as_u64).map(|x| x as u32),
                        column: v.pointer("/pos/column").and_then(Value::as_u64).map(|x| x as u32),
                        goals: goals_of(&text),
                        text,
                    });
                    continue;
                }
            }
        }
        // Plain: `<file>:<line>:<col>: <severity>: <text>`.
        let header = (|| {
            let mut parts = line.splitn(4, ':');
            let _file = parts.next()?;
            let l: u32 = parts.next()?.trim().parse().ok()?;
            let c: u32 = parts.next()?.trim().parse().ok()?;
            let rest = parts.next()?.trim_start();
            for sev in ["error", "warning", "info", "information"] {
                if let Some(r) = rest.strip_prefix(sev).and_then(|r| r.strip_prefix(':')) {
                    return Some((severity_word(sev), l, c, r.trim_start().to_string()));
                }
            }
            None
        })();
        match header {
            Some((severity, l, c, text)) => messages.push(LeanMessage {
                severity,
                line: Some(l),
                column: Some(c),
                text,
                goals: None,
            }),
            None => match messages.last_mut() {
                Some(m) => {
                    m.text.push('\n');
                    m.text.push_str(line);
                }
                None if !t.is_empty() => messages.push(LeanMessage {
                    severity: "info".into(),
                    line: None,
                    column: None,
                    text: line.to_string(),
                    goals: None,
                }),
                None => {}
            },
        }
    }
    for m in &mut messages {
        m.text = m.text.trim_end().to_string();
        if m.goals.is_none() {
            m.goals = goals_of(&m.text);
        }
    }
    let errors = messages.iter().any(|m| m.severity == "error");
    let sorry = messages
        .iter()
        .any(|m| m.severity == "warning" && m.text.contains("declaration uses 'sorry'"));
    let result = if errors {
        "errors"
    } else if !finished_ok {
        "failed"
    } else if sorry {
        "sorry"
    } else {
        "complete"
    };
    LeanResult {
        result: result.into(),
        messages,
    }
}

// ---------------------------------------------------------------------------------------------
// Recording runs

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputIn {
    pub kind: String,
    pub name: String,
    pub media_type: String,
    /// Base64.
    pub data: String,
}

/// `code.run.record` (Folio only): a finished run or Lean check.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordRun {
    pub kind: String,
    pub document_id: String,
    pub segment_id: String,
    pub language: String,
    pub code: String,
    pub interpreter: String,
    pub interpreter_version: String,
    pub started_at: TimestampMs,
    pub finished_at: TimestampMs,
    pub ended: String,
    #[serde(default)]
    pub exit_code: Option<i32>,
    pub isolation: String,
    pub limits: Value,
    pub stdout: String,
    pub stderr: String,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub outputs: Vec<OutputIn>,
    #[serde(default)]
    pub lake_project: Option<String>,
    /// The person who asked for the run (Folio records it; ADR-0059).
    #[serde(default)]
    pub requested_by: Option<Id<kinds::Person>>,
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was recorded."),
    )
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "compute write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not record the run. Nothing was changed.",
    )
}

/// The origins the editor declared for a block, over its whole history (empty: not reported).
pub fn block_origins(conn: &Connection, document: &str, segment: &str) -> rusqlite::Result<Vec<Value>> {
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'segment_history')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        return Ok(Vec::new());
    }
    let mut st = conn.prepare(
        "SELECT origins FROM segment_history WHERE document_id = ?1 AND segment_id = ?2 ORDER BY revision",
    )?;
    let rows = st.query_map(params![document, segment], |r| r.get::<_, String>(0))?;
    let mut out: Vec<Value> = Vec::new();
    for o in rows {
        let v: Value = serde_json::from_str(&o?).unwrap_or(Value::Null);
        for x in v.as_array().into_iter().flatten() {
            if !out.contains(x) {
                out.push(x.clone());
            }
        }
    }
    Ok(out)
}

fn record(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: RecordRun =
        serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "That run could not be read."))?;
    if !matches!(p.kind.as_str(), "run" | "proof") {
        return Err(invalid(ctx, "A run is a code run or a proof check."));
    }
    if (p.kind == "proof") != (p.language == "lean") || !RUNNABLE.contains(&p.language.as_str()) {
        return Err(invalid(
            ctx,
            "Only Python, R, Julia and JavaScript run; Lean is checked.",
        ));
    }
    if p.code.len() > MAX_CODE || p.stdout.len() > MAX_STREAM || p.stderr.len() > MAX_STREAM {
        return Err(invalid(ctx, "The run is larger than Folio keeps."));
    }
    if p.outputs.len() > MAX_OUTPUTS {
        return Err(invalid(ctx, "A run can keep up to 16 outputs."));
    }
    if p.interpreter.len() > 1_000 || p.interpreter_version.len() > 500 || p.isolation.len() > 40 {
        return Err(invalid(ctx, "The interpreter details are malformed."));
    }
    let doc: Id<kinds::Document> = p
        .document_id
        .parse()
        .map_err(|_| invalid(ctx, "The paper id is malformed."))?;
    let view = crate::documents::get(ctx.tx(), doc)
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| invalid(ctx, "That paper is not in this project."))?;
    // Only the code saved in the paper is recorded as that block's run.
    let block = find_block(&view.body, &p.segment_id)
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("codeBlock"))
        .ok_or_else(|| invalid(ctx, "That code block is not in the saved paper."))?;
    let lang = block
        .pointer("/attrs/language")
        .and_then(Value::as_str)
        .unwrap_or("plain");
    if block_code(block) != p.code || lang != p.language {
        return Err(invalid(
            ctx,
            "The code that ran is not the code saved in that block. Save the paper and run it again.",
        ));
    }
    let mut outs: Vec<(String, String, String, Vec<u8>)> = Vec::new();
    for o in &p.outputs {
        if !matches!(o.kind.as_str(), "text" | "image" | "table")
            || o.name.len() > 200
            || o.media_type.len() > 100
        {
            return Err(invalid(ctx, "An output is malformed."));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&o.data)
            .map_err(|_| invalid(ctx, "An output is malformed."))?;
        if bytes.len() > MAX_OUTPUT_BYTES {
            return Err(invalid(ctx, "An output is larger than 8 MB."));
        }
        outs.push((o.kind.clone(), o.name.clone(), o.media_type.clone(), bytes));
    }
    let code_sha = sha256_hex(p.code.as_bytes());
    let (result, messages) = if p.kind == "proof" {
        let finished = p.ended == "exited:0" || p.ended.starts_with("exited:");
        let r = parse_lean(
            &format!("{}\n{}", p.stdout, p.stderr),
            finished && p.ended == "exited:0",
        );
        // Lean exits 1 when there are errors: that is a check that found errors, not a failure.
        let r = if r.result == "failed"
            && p.ended.starts_with("exited:")
            && r.messages.iter().any(|m| m.severity == "error")
        {
            LeanResult {
                result: "errors".into(),
                ..r
            }
        } else {
            r
        };
        (
            Some(r.result.clone()),
            Some(serde_json::to_string(&r.messages).unwrap_or_else(|_| "[]".into())),
        )
    } else {
        (None, None)
    };
    // The digest of what the run produced: its printed output and every file, in order.
    let mut h = Sha256::new();
    h.update(p.stdout.as_bytes());
    for (k, n, m, b) in &outs {
        h.update([0u8]);
        h.update(k.as_bytes());
        h.update([0u8]);
        h.update(n.as_bytes());
        h.update([0u8]);
        h.update(m.as_bytes());
        h.update([0u8]);
        h.update(Sha256::digest(b));
    }
    if let Some(r) = &result {
        h.update(r.as_bytes());
    }
    let outputs_sha = hex::encode(h.finalize());
    let prev: Option<(String, String, String)> = ctx
        .tx()
        .query_row(
            "SELECT id, outputs_sha256, code_sha256 FROM code_runs WHERE document_id = ?1 AND segment_id = ?2 AND kind = ?3
             ORDER BY started_at DESC, rowid DESC LIMIT 1",
            params![p.document_id, p.segment_id, p.kind],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(|e| storage(ctx, e))?;
    let origins = block_origins(ctx.tx(), &p.document_id, &p.segment_id).map_err(|e| storage(ctx, e))?;
    let id: Id<kinds::CodeRun> = Id::new();
    ctx.tx()
        .execute(
            "INSERT INTO code_runs (id, kind, document_id, segment_id, document_revision, language, code, code_sha256,
                 code_origins, interpreter, interpreter_version, started_at, finished_at, ended, exit_code, isolation,
                 limits, stdout, stderr, truncated, outputs_sha256, previous_run_id, outputs_changed, code_changed,
                 result, messages, lake_project)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21,
                 ?22, ?23, ?24, ?25, ?26, ?27)",
            params![
                id.to_string(),
                p.kind,
                p.document_id,
                p.segment_id,
                view.summary.revision.0,
                p.language,
                p.code,
                code_sha,
                Value::Array(origins.clone()).to_string(),
                p.interpreter,
                p.interpreter_version,
                p.started_at,
                p.finished_at,
                p.ended,
                p.exit_code,
                p.isolation,
                p.limits.to_string(),
                p.stdout,
                p.stderr,
                p.truncated,
                outputs_sha,
                prev.as_ref().map(|x| x.0.clone()),
                prev.as_ref().map(|x| x.1 != outputs_sha),
                prev.as_ref().map(|x| x.2 != code_sha),
                result,
                messages,
                p.lake_project,
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    for (i, (k, n, m, b)) in outs.iter().enumerate() {
        ctx.tx()
            .execute(
                "INSERT INTO code_outputs (run_id, idx, kind, name, media_type, sha256, size, data)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id.to_string(),
                    i as i64,
                    k,
                    n,
                    m,
                    sha256_hex(b),
                    b.len() as i64,
                    b
                ],
            )
            .map_err(|e| storage(ctx, e))?;
    }
    let ai = origins
        .iter()
        .any(|o| o.get("type").and_then(Value::as_str) == Some("ai_inserted"));
    ctx.emit(
        if p.kind == "proof" {
            "proof.check.recorded"
        } else {
            "code.run.recorded"
        },
        Some(id.to_string()),
        None,
        json!({
            "run_id": id.to_string(),
            "document_id": p.document_id,
            "segment_id": p.segment_id,
            "language": p.language,
            "code_sha256": code_sha,
            "interpreter_version": p.interpreter_version,
            "ended": p.ended,
            "isolation": p.isolation,
            "outputs": outs.len(),
            "outputs_sha256": outputs_sha,
            "previous_run_id": prev.as_ref().map(|x| x.0.clone()),
            "outputs_changed": prev.as_ref().map(|x| x.1 != outputs_sha),
            "code_from_ai_suggestion": ai,
            "result": result,
            "requested_by": p.requested_by,
        }),
    );
    let view = run(ctx.tx(), &id.to_string())
        .map_err(|e| storage(ctx, e))?
        .ok_or_else(|| ctx.error(ErrorCode::InternalInvariant, "run"))?;
    serde_json::to_value(view).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

// ---------------------------------------------------------------------------------------------
// Settings

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputeSettings {
    pub time_limit_s: u32,
    pub memory_mb: u32,
    pub lake_project: Option<String>,
    pub revision: u64,
}

pub const DEFAULT_TIME_S: u32 = 30;
pub const DEFAULT_MEMORY_MB: u32 = 1024;

pub fn settings(conn: &Connection) -> rusqlite::Result<ComputeSettings> {
    Ok(conn
        .query_row(
            "SELECT time_limit_s, memory_mb, lake_project, revision FROM compute_settings WHERE id = 1",
            [],
            |r| {
                Ok(ComputeSettings {
                    time_limit_s: r.get(0)?,
                    memory_mb: r.get(1)?,
                    lake_project: r.get(2)?,
                    revision: r.get(3)?,
                })
            },
        )
        .optional()?
        .unwrap_or(ComputeSettings {
            time_limit_s: DEFAULT_TIME_S,
            memory_mb: DEFAULT_MEMORY_MB,
            lake_project: None,
            revision: 0,
        }))
}

fn save_settings(
    ctx: &mut HandlerCtx<'_>,
    s: &ComputeSettings,
    expected: u64,
    what: &str,
) -> Result<Value, ErrorEnvelope> {
    let cur = settings(ctx.tx()).map_err(|e| storage(ctx, e))?;
    if cur.revision != expected {
        return Err(ctx.error(
            ErrorCode::ConflictStaleRevision,
            "The run settings changed since you opened them. Nothing was changed.",
        ));
    }
    let rev = cur.revision + 1;
    ctx.tx()
        .execute(
            "INSERT INTO compute_settings (id, time_limit_s, memory_mb, lake_project, revision, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (id) DO UPDATE SET time_limit_s = excluded.time_limit_s, memory_mb = excluded.memory_mb,
                 lake_project = excluded.lake_project, revision = excluded.revision, updated_at = excluded.updated_at",
            params![s.time_limit_s, s.memory_mb, s.lake_project, rev, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    let out = ComputeSettings {
        revision: rev,
        ..s.clone()
    };
    ctx.emit(
        what,
        Some("compute_settings".into()),
        Some(csm::Revision(rev)),
        serde_json::to_value(&out).unwrap_or(Value::Null),
    );
    serde_json::to_value(out).map_err(|_| ctx.error(ErrorCode::InternalInvariant, "encode"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLimits {
    time_limit_s: u32,
    memory_mb: u32,
    expected_revision: u64,
}

fn set_limits(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetLimits = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Say the time and memory limits. Nothing was changed.",
        )
    })?;
    if !(1..=600).contains(&p.time_limit_s) || !(64..=16_384).contains(&p.memory_mb) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "Runs may take 1 to 600 seconds and 64 MB to 16 GB of memory. Nothing was changed.",
        ));
    }
    let cur = settings(ctx.tx()).map_err(|e| storage(ctx, e))?;
    save_settings(
        ctx,
        &ComputeSettings {
            time_limit_s: p.time_limit_s,
            memory_mb: p.memory_mb,
            ..cur
        },
        p.expected_revision,
        "compute.limits.changed",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetLake {
    path: Option<String>,
    expected_revision: u64,
}

fn set_lake(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetLake = serde_json::from_value(payload.clone()).map_err(|_| {
        ctx.error(
            ErrorCode::ValidationPayload,
            "Say which Lake project. Nothing was changed.",
        )
    })?;
    if p.path.as_ref().is_some_and(|x| x.is_empty() || x.len() > 4_000) {
        return Err(ctx.error(
            ErrorCode::ValidationPayload,
            "That folder path is malformed. Nothing was changed.",
        ));
    }
    let cur = settings(ctx.tx()).map_err(|e| storage(ctx, e))?;
    save_settings(
        ctx,
        &ComputeSettings {
            lake_project: p.path,
            ..cur
        },
        p.expected_revision,
        "compute.lake.changed",
    )
}

// ---------------------------------------------------------------------------------------------
// Reading runs

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OutputView {
    pub idx: u32,
    pub kind: String,
    pub name: String,
    pub media_type: String,
    pub sha256: String,
    pub size: u64,
    /// The text of a text or table output (UTF-8; up to 64 KB shown).
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RunView {
    pub id: String,
    pub kind: String,
    pub document_id: String,
    pub segment_id: String,
    pub document_revision: u64,
    pub language: String,
    pub code: String,
    pub code_sha256: String,
    /// The origins the editor declared for the block's code (empty: not reported).
    pub code_origins: Value,
    pub interpreter: String,
    pub interpreter_version: String,
    pub started_at: TimestampMs,
    pub finished_at: TimestampMs,
    pub ended: String,
    pub exit_code: Option<i32>,
    pub isolation: String,
    pub limits: Value,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub outputs_sha256: String,
    pub previous_run_id: Option<String>,
    pub outputs_changed: Option<bool>,
    pub code_changed: Option<bool>,
    pub result: Option<String>,
    pub messages: Option<Value>,
    pub lake_project: Option<String>,
    pub outputs: Vec<OutputView>,
}

const RUN_COLS: &str = "id, kind, document_id, segment_id, document_revision, language, code, code_sha256, code_origins,
    interpreter, interpreter_version, started_at, finished_at, ended, exit_code, isolation, limits, stdout, stderr,
    truncated, outputs_sha256, previous_run_id, outputs_changed, code_changed, result, messages, lake_project";

fn run_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunView> {
    let js = |i: usize| -> rusqlite::Result<Value> {
        let s: String = r.get(i)?;
        Ok(serde_json::from_str(&s).unwrap_or(Value::Null))
    };
    let messages: Option<String> = r.get(25)?;
    Ok(RunView {
        id: r.get(0)?,
        kind: r.get(1)?,
        document_id: r.get(2)?,
        segment_id: r.get(3)?,
        document_revision: r.get(4)?,
        language: r.get(5)?,
        code: r.get(6)?,
        code_sha256: r.get(7)?,
        code_origins: js(8)?,
        interpreter: r.get(9)?,
        interpreter_version: r.get(10)?,
        started_at: r.get(11)?,
        finished_at: r.get(12)?,
        ended: r.get(13)?,
        exit_code: r.get(14)?,
        isolation: r.get(15)?,
        limits: js(16)?,
        stdout: r.get(17)?,
        stderr: r.get(18)?,
        truncated: r.get(19)?,
        outputs_sha256: r.get(20)?,
        previous_run_id: r.get(21)?,
        outputs_changed: r.get(22)?,
        code_changed: r.get(23)?,
        result: r.get(24)?,
        messages: messages.and_then(|m| serde_json::from_str(&m).ok()),
        lake_project: r.get(26)?,
        outputs: Vec::new(),
    })
}

fn outputs_of(conn: &Connection, id: &str) -> rusqlite::Result<Vec<OutputView>> {
    let mut st = conn.prepare(
        "SELECT idx, kind, name, media_type, sha256, size, CASE WHEN kind IN ('text','table') THEN substr(data, 1, 65536) END
         FROM code_outputs WHERE run_id = ?1 ORDER BY idx",
    )?;
    let rows = st.query_map([id], |r| {
        let data: Option<Vec<u8>> = r.get(6)?;
        Ok(OutputView {
            idx: r.get(0)?,
            kind: r.get(1)?,
            name: r.get(2)?,
            media_type: r.get(3)?,
            sha256: r.get(4)?,
            size: r.get(5)?,
            text: data.map(|d| String::from_utf8_lossy(&d).into_owned()),
        })
    })?;
    rows.collect()
}

pub fn run(conn: &Connection, id: &str) -> rusqlite::Result<Option<RunView>> {
    let v = conn
        .query_row(
            &format!("SELECT {RUN_COLS} FROM code_runs WHERE id = ?1"),
            [id],
            run_row,
        )
        .optional()?;
    match v {
        Some(mut v) => {
            v.outputs = outputs_of(conn, id)?;
            Ok(Some(v))
        }
        None => Ok(None),
    }
}

/// Runs of a paper (of one block when `segment` is given), newest first.
pub fn runs(conn: &Connection, document: &str, segment: Option<&str>) -> rusqlite::Result<Vec<RunView>> {
    let mut st = conn.prepare(&format!(
        "SELECT {RUN_COLS} FROM code_runs WHERE document_id = ?1 AND (?2 IS NULL OR segment_id = ?2)
         ORDER BY started_at DESC, rowid DESC LIMIT 200"
    ))?;
    let rows: Vec<RunView> = st
        .query_map(params![document, segment], run_row)?
        .collect::<Result<_, _>>()?;
    let mut out = Vec::with_capacity(rows.len());
    for mut v in rows {
        v.outputs = outputs_of(conn, &v.id)?;
        out.push(v);
    }
    Ok(out)
}

/// One output's bytes and media type.
pub fn output_bytes(
    conn: &Connection,
    run_id: &str,
    idx: u32,
) -> rusqlite::Result<Option<(String, Vec<u8>)>> {
    conn.query_row(
        "SELECT media_type, data FROM code_outputs WHERE run_id = ?1 AND idx = ?2",
        params![run_id, idx],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

// ---------------------------------------------------------------------------------------------
// Export: computed outputs become ordinary paper content

/// A table output (CSV) as rows of cells. Quoted fields with commas, quotes and line breaks are
/// read as CSV writes them.
pub fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match (quoted, c) {
            (true, '"') if it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            (false, '"') if cell.is_empty() => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut cell)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.truncate(500);
    rows
}

/// An output's bytes for an export: key (`run#idx`), media type, bytes.
pub type OutputFile = (String, String, Vec<u8>);

/// Replace each computed output in a body with what it shows: a picture (its bytes returned
/// under the key `run#idx`), a table, or monospaced text. An output whose run or file is
/// missing is shown as a labelled line, never dropped silently.
pub fn expand_outputs(conn: &Connection, body: &Value) -> rusqlite::Result<(Value, Vec<OutputFile>)> {
    let mut files = Vec::new();
    let mut out = body.clone();
    expand(conn, &mut out, &mut files)?;
    Ok((out, files))
}

fn expand(conn: &Connection, n: &mut Value, files: &mut Vec<OutputFile>) -> rusqlite::Result<()> {
    if n.get("type").and_then(Value::as_str) == Some("computedOutput") {
        let run_id = n
            .pointer("/attrs/runId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let idx = n.pointer("/attrs/output").and_then(Value::as_u64).unwrap_or(0) as u32;
        let seg = n.pointer("/attrs/segmentId").cloned().unwrap_or(Value::Null);
        let kind: Option<String> = conn
            .query_row(
                "SELECT kind FROM code_outputs WHERE run_id = ?1 AND idx = ?2",
                params![run_id, idx],
                |r| r.get(0),
            )
            .optional()?;
        let bytes = output_bytes(conn, &run_id, idx)?;
        *n = match (kind.as_deref(), bytes) {
            (Some("image"), Some((media, data))) => {
                let key = format!("{run_id}#{idx}");
                files.push((key.clone(), media, data));
                json!({ "type": "image", "attrs": { "segmentId": seg, "assetId": key, "alt": "Computed output" } })
            }
            (Some("table"), Some((_, data))) => {
                let rows = csv_rows(&String::from_utf8_lossy(&data));
                let rows: Vec<Value> = rows
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let cells: Vec<Value> = r
                            .iter()
                            .map(|c| {
                                let para = if c.is_empty() {
                                    json!({ "type": "paragraph" })
                                } else {
                                    json!({ "type": "paragraph", "content": [{ "type": "text", "text": c }] })
                                };
                                json!({ "type": if i == 0 { "tableHeader" } else { "tableCell" }, "content": [para] })
                            })
                            .collect();
                        json!({ "type": "tableRow", "content": cells })
                    })
                    .collect();
                json!({ "type": "table", "attrs": { "segmentId": seg }, "content": rows })
            }
            (Some(_), Some((_, data))) => {
                let t = String::from_utf8_lossy(&data).into_owned();
                json!({ "type": "codeOutput", "attrs": { "segmentId": seg, "text": t } })
            }
            _ => json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [
                { "type": "text", "text": "[A computed output that is no longer in this project]" }
            ]}),
        };
        return Ok(());
    }
    if let Some(c) = n.get_mut("content").and_then(Value::as_array_mut) {
        for k in c {
            expand(conn, k, files)?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Reports

/// Counts and rows for the AI usage statement and the provenance report.
pub fn report_blocks(conn: &Connection, ai_only: bool) -> rusqlite::Result<Vec<crate::provreport::Block>> {
    use crate::provreport::{when, Block};
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'code_runs')",
        [],
        |r| r.get(0),
    )?;
    let mut b = vec![Block::H(
        2,
        if ai_only {
            "Code suggested by the assistant, run or checked".into()
        } else {
            "Computed outputs and proof checks".into()
        },
    )];
    if !has {
        b.push(Block::P(
            "No code was run and no proof was checked in this project.".into(),
        ));
        return Ok(b);
    }
    let mut st = conn.prepare(&format!(
        "SELECT {RUN_COLS} FROM code_runs ORDER BY started_at, rowid"
    ))?;
    let all: Vec<RunView> = st.query_map([], run_row)?.collect::<Result<_, _>>()?;
    let ai = |r: &RunView| {
        r.code_origins.as_array().is_some_and(|a| {
            a.iter()
                .any(|o| o.get("type").and_then(Value::as_str) == Some("ai_inserted"))
        })
    };
    let rows: Vec<&RunView> = all.iter().filter(|r| !ai_only || ai(r)).collect();
    if rows.is_empty() {
        b.push(Block::P(if ai_only {
            "No code from an assistant suggestion was run or checked.".into()
        } else {
            "No code was run and no proof was checked in this project.".into()
        }));
        return Ok(b);
    }
    let shown: HashSet<String> = shown_runs(conn)?;
    let runs = rows.iter().filter(|r| r.kind == "run").count();
    let proofs = rows.len() - runs;
    let mut facts = vec![
        format!("Code runs recorded: {runs}"),
        format!("Lean proof checks recorded: {proofs}"),
        format!(
            "Runs whose outputs appear in a paper: {}",
            rows.iter().filter(|r| shown.contains(&r.id)).count()
        ),
        format!(
            "Runs without network isolation: {}",
            rows.iter().filter(|r| r.isolation == "none").count()
        ),
    ];
    if !ai_only {
        facts.push(format!(
            "Runs of code inserted from an assistant suggestion: {}",
            rows.iter().filter(|r| ai(r)).count()
        ));
    }
    b.push(Block::Bullets(facts));
    let origin_words = |r: &RunView| -> String {
        let a = r.code_origins.as_array().cloned().unwrap_or_default();
        if a.is_empty() {
            return "not reported".into();
        }
        let mut words: Vec<String> = a
            .iter()
            .map(|o| match o.get("type").and_then(Value::as_str) {
                Some("typed") => "typed".to_string(),
                Some("ai_inserted") => format!(
                    "AI suggestion {}",
                    o.get("suggestion_id").and_then(Value::as_str).unwrap_or("")
                ),
                Some("pasted_external") => "pasted from outside Folio".into(),
                Some("pasted_internal") => "pasted from inside Folio".into(),
                Some("restored") => "restored".into(),
                Some(k) => k.to_string(),
                None => "not reported".into(),
            })
            .collect();
        words.dedup();
        words.join(", ")
    };
    b.push(Block::Table(
        vec![
            "When".into(),
            "Kind".into(),
            "Code (SHA-256)".into(),
            "Interpreter".into(),
            "Result".into(),
            "Outputs".into(),
            "Code came from".into(),
            "Network".into(),
        ],
        rows.iter()
            .map(|r| {
                let result = match r.result.as_deref() {
                    Some("complete") => "proof complete".to_string(),
                    Some("sorry") => "sorry used".to_string(),
                    Some("errors") => "errors".to_string(),
                    Some("failed") => "did not finish".to_string(),
                    _ => r.ended.clone(),
                };
                let n: i64 = conn
                    .query_row(
                        "SELECT count(*) FROM code_outputs WHERE run_id = ?1",
                        [&r.id],
                        |x| x.get(0),
                    )
                    .unwrap_or(0);
                let changed = match r.outputs_changed {
                    Some(true) => ", changed since the run before",
                    Some(false) => ", same as the run before",
                    None => "",
                };
                vec![
                    when(r.started_at),
                    format!(
                        "{} ({})",
                        if r.kind == "proof" { "Lean check" } else { "run" },
                        r.language
                    ),
                    r.code_sha256.chars().take(12).collect(),
                    r.interpreter_version.clone(),
                    result,
                    format!(
                        "{n} file(s){changed}{}",
                        if shown.contains(&r.id) {
                            ", shown in the paper"
                        } else {
                            ""
                        }
                    ),
                    origin_words(r),
                    if r.isolation == "none" {
                        "not isolated".into()
                    } else {
                        "isolated".into()
                    },
                ]
            })
            .collect(),
    ));
    b.push(Block::P(
        "Each run is recorded by Folio with the exact code, the interpreter's own version string, the time, the \
         limits and what it produced; a proof's result is read from Lean's own messages. Folio does not judge whether \
         the code or proof is correct for the assignment."
            .into(),
    ));
    Ok(b)
}

/// Runs whose outputs a current paper shows.
fn shown_runs(conn: &Connection) -> rusqlite::Result<HashSet<String>> {
    let mut out = HashSet::new();
    let has: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'documents')",
        [],
        |r| r.get(0),
    )?;
    if !has {
        return Ok(out);
    }
    let mut st = conn.prepare("SELECT body FROM documents WHERE status = 'active'")?;
    let bodies = st.query_map([], |r| r.get::<_, String>(0))?;
    fn go(n: &Value, out: &mut HashSet<String>) {
        if n.get("type").and_then(Value::as_str) == Some("computedOutput") {
            if let Some(r) = n.pointer("/attrs/runId").and_then(Value::as_str) {
                out.insert(r.to_string());
            }
        }
        for k in n.get("content").and_then(Value::as_array).into_iter().flatten() {
            go(k, out);
        }
    }
    for b in bodies {
        let v: Value = serde_json::from_str(&b?).unwrap_or(Value::Null);
        go(&v, &mut out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lean_json_and_plain_messages_are_read_with_goals() {
        // `lean --json` (Lean 4): one object per message.
        let json_out = r#"{"severity":"warning","pos":{"line":1,"column":8},"endPos":{"line":1,"column":13},"keepFullRange":false,"fileName":"/tmp/Block.lean","data":"declaration uses 'sorry'","caption":"","isSilent":false}
{"severity":"error","pos":{"line":4,"column":2},"endPos":null,"keepFullRange":false,"fileName":"/tmp/Block.lean","data":"unsolved goals\nn : ℕ\n⊢ n + 0 = n","caption":""}"#;
        let r = parse_lean(json_out, false);
        assert_eq!(r.result, "errors");
        assert_eq!(r.messages.len(), 2);
        assert_eq!(r.messages[1].line, Some(4));
        assert_eq!(r.messages[1].goals.as_deref(), Some("n : ℕ\n⊢ n + 0 = n"));
        // Plain output, as `lean Block.lean` prints it.
        let plain = "Block.lean:1:8: warning: declaration uses 'sorry'\n";
        assert_eq!(parse_lean(plain, true).result, "sorry");
        let plain = "Block.lean:3:2: error: unsolved goals\na b : Nat\n⊢ a + b = b + a\nBlock.lean:7:0: error: unknown identifier 'foo'\n";
        let r = parse_lean(plain, false);
        assert_eq!(r.result, "errors");
        assert_eq!(r.messages.len(), 2);
        assert_eq!(r.messages[0].goals.as_deref(), Some("a b : Nat\n⊢ a + b = b + a"));
        assert_eq!(r.messages[1].text, "unknown identifier 'foo'");
        assert_eq!(parse_lean("", true).result, "complete");
        // #eval output without a position is kept as information.
        let r = parse_lean("4\n", true);
        assert_eq!(r.result, "complete");
        assert_eq!(r.messages[0].severity, "info");
        assert_eq!(parse_lean("", false).result, "failed");
    }

    #[test]
    fn csv_is_read_as_written() {
        let rows = csv_rows("a,b\n1,\"x, y\"\n2,\"say \"\"hi\"\"\"\n");
        assert_eq!(
            rows,
            vec![vec!["a", "b"], vec!["1", "x, y"], vec!["2", "say \"hi\""]]
        );
    }

    #[test]
    fn the_contract_for_math_and_code_nodes() {
        let mut labels = HashSet::new();
        let mut runs = HashSet::new();
        let obj = |v: Value| v.as_object().cloned().unwrap_or_default();
        let ok = |ty: &str, attrs: Value, node: Value, l: &mut HashSet<String>, r: &mut HashSet<String>| {
            check_node(ty, &obj(attrs), &obj(node), l, r)
        };
        assert_eq!(
            ok("math", json!({"latex": "x^2"}), json!({}), &mut labels, &mut runs),
            Ok(true)
        );
        assert!(ok("math", json!({}), json!({}), &mut labels, &mut runs).is_err());
        assert_eq!(
            ok(
                "mathBlock",
                json!({"latex": "E", "label": "eq:1", "numbered": true}),
                json!({}),
                &mut labels,
                &mut runs
            ),
            Ok(true)
        );
        assert!(ok(
            "mathBlock",
            json!({"latex": "F", "label": "eq:1"}),
            json!({}),
            &mut labels,
            &mut runs
        )
        .expect_err("dup")
        .contains("share the label"));
        assert!(ok(
            "mathBlock",
            json!({"latex": "F", "label": "bad label!"}),
            json!({}),
            &mut labels,
            &mut runs
        )
        .is_err());
        assert!(
            ok(
                "eqref",
                json!({"label": "eq:9"}),
                json!({}),
                &mut labels,
                &mut runs
            )
            .is_ok(),
            "may dangle"
        );
        assert!(ok(
            "codeBlock",
            json!({"language": "cobol"}),
            json!({}),
            &mut labels,
            &mut runs
        )
        .is_err());
        assert!(ok(
            "codeBlock",
            json!({"language": "python"}),
            json!({"content": [{"type": "text", "text": "x", "marks": [{"type": "bold"}]}]}),
            &mut labels,
            &mut runs
        )
        .is_err());
        assert!(ok(
            "computedOutput",
            json!({"runId": "crn_x", "output": 0}),
            json!({}),
            &mut labels,
            &mut runs
        )
        .is_err());
        let id = Id::<kinds::CodeRun>::new().to_string();
        assert_eq!(
            ok(
                "computedOutput",
                json!({"runId": id, "output": 0}),
                json!({}),
                &mut labels,
                &mut runs
            ),
            Ok(true)
        );
        assert!(runs.contains(&id));
        assert_eq!(
            ok("paragraph", json!({}), json!({}), &mut labels, &mut runs),
            Ok(false)
        );
    }
}

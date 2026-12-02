//! `writing`: the student's choices for the writing checker (ADR-0046) and the writing summary.
//! The only writer of `writing_settings`, `writing_ignores`, `writing_words` and
//! `writing_checks`.
//!
//! * The checker itself is the `prose` crate (deterministic, offline). Nothing here changes the
//!   paper: a suggestion is applied by the student in the editor and recorded in the passage
//!   history with origin `writing_check{rule}` (never as AI).
//! * Per paper: rules turned off (or on, where the style's default is off) and the variety of
//!   English. Per project: words added to the dictionary. Per issue: "ignore once" (this rule on
//!   these words in this passage; changed words are checked again).
//! * `writing.check.record` runs the checker on the saved paper in the core and keeps the counts
//!   by category and the issue keys, so the summary can show what was found and what stopped
//!   being flagged over time. A learning record, never a grade.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use csm::writing::valid_rule_id;
use csm::{
    kinds, ChangeOrigin, DocumentStyle, ErrorCode, ErrorEnvelope, Id, IgnoreWritingIssue, RecordWritingCheck,
    SetWritingDialect, SetWritingRule, WritingBlockKind, WritingCategory, WritingCategoryCount,
    WritingCheckPoint, WritingDialect, WritingReport, WritingRuleCount, WritingRuleOff, WritingSegment,
    WritingSettingsView, WritingSummary, WritingWord,
};
use storage::Migration;

use crate::authz::{ActorClass, Policy};
use crate::pipeline::{CommandSpec, Core, HandlerCtx, Scope};

pub const RULE_SET: &str = "writing.rule.set";
pub const DIALECT_SET: &str = "writing.dialect.set";
pub const IGNORE: &str = "writing.issue.ignore";
pub const WORD_ADD: &str = "writing.word.add";
pub const WORD_REMOVE: &str = "writing.word.remove";
pub const RECORD: &str = "writing.check.record";

const MAX_WORD: usize = 60;
const MAX_FLAGGED: usize = 2_000;

/// Project-database migration (22 on this branch; the integrator renumbers it after
/// `originality`'s 22): checker settings, ignores, the project's dictionary and recorded
/// checks.
pub const WRITING_V1: Migration = Migration {
    version: 23,
    name: "writing_checker",
    sql: "
        CREATE TABLE writing_settings (
            document_id TEXT PRIMARY KEY REFERENCES documents (id),
            dialect     TEXT NOT NULL CHECK (dialect IN ('auto','us','uk')),
            rules_off   TEXT NOT NULL,
            rules_on    TEXT NOT NULL,
            updated_at  INTEGER NOT NULL
        );
        CREATE TABLE writing_ignores (
            document_id TEXT NOT NULL REFERENCES documents (id),
            segment_id  TEXT NOT NULL,
            rule        TEXT NOT NULL,
            flagged     TEXT NOT NULL,
            category    TEXT NOT NULL,
            at          INTEGER NOT NULL,
            PRIMARY KEY (document_id, segment_id, rule, flagged)
        );
        CREATE TABLE writing_words (
            word       TEXT PRIMARY KEY,
            added_at   INTEGER NOT NULL,
            removed_at INTEGER
        );
        CREATE TABLE writing_checks (
            document_id TEXT NOT NULL REFERENCES documents (id),
            revision    INTEGER NOT NULL,
            at          INTEGER NOT NULL,
            words       INTEGER NOT NULL,
            open        TEXT NOT NULL,
            keys        TEXT NOT NULL,
            PRIMARY KEY (document_id, revision)
        );
        CREATE TRIGGER writing_checks_kept_u BEFORE UPDATE ON writing_checks
            BEGIN SELECT RAISE(ABORT, 'recorded checks are kept as recorded'); END;
        CREATE TRIGGER writing_checks_kept_d BEFORE DELETE ON writing_checks
            BEGIN SELECT RAISE(ABORT, 'recorded checks are kept as recorded'); END;
    ",
};

pub fn grant(policy: &mut Policy) {
    for c in [RULE_SET, DIALECT_SET, IGNORE, WORD_ADD, WORD_REMOVE, RECORD] {
        policy.grant(c, &[ActorClass::User]);
    }
}

pub fn register(core: &mut Core) {
    for (command_type, handler) in [
        (RULE_SET, rule_set as crate::pipeline::Handler),
        (DIALECT_SET, dialect_set),
        (IGNORE, ignore),
        (WORD_ADD, word_add),
        (WORD_REMOVE, word_remove),
        (RECORD, record),
    ] {
        core.register(CommandSpec {
            command_type,
            scope: Scope::Project,
            handler,
        });
    }
}

fn invalid(ctx: &HandlerCtx<'_>, why: &str) -> ErrorEnvelope {
    ctx.error(
        ErrorCode::ValidationPayload,
        &format!("{why} Nothing was changed."),
    )
}

fn storage(ctx: &HandlerCtx<'_>, e: rusqlite::Error) -> ErrorEnvelope {
    tracing::error!(error = %e, "writing checker write failed");
    ctx.error(
        ErrorCode::StorageIo,
        "Folio could not save that. Nothing was changed.",
    )
}

fn decode<T: serde::de::DeserializeOwned>(ctx: &HandlerCtx<'_>, payload: &Value) -> Result<T, ErrorEnvelope> {
    serde_json::from_value(payload.clone()).map_err(|_| invalid(ctx, "That was not understood."))
}

/// The document the command targets; it must exist.
fn target_document(ctx: &HandlerCtx<'_>) -> Result<Id<kinds::Document>, ErrorEnvelope> {
    let id: Id<kinds::Document> = ctx
        .target()
        .and_then(|t| t.record_id.parse().ok())
        .ok_or_else(|| invalid(ctx, "Which paper?"))?;
    let exists: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM documents WHERE id = ?1)",
            [id.to_string()],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if !exists {
        return Err(ctx.error(ErrorCode::NotFoundRecord, "That paper does not exist."));
    }
    Ok(id)
}

fn dialect_str(d: WritingDialect) -> &'static str {
    match d {
        WritingDialect::Auto => "auto",
        WritingDialect::Us => "us",
        WritingDialect::Uk => "uk",
    }
}

fn dialect_of(s: &str) -> WritingDialect {
    match s {
        "us" => WritingDialect::Us,
        "uk" => WritingDialect::Uk,
        _ => WritingDialect::Auto,
    }
}

struct Settings {
    dialect: WritingDialect,
    off: Vec<String>,
    on: Vec<String>,
}

fn settings_row(conn: &Connection, doc: &str) -> rusqlite::Result<Settings> {
    let row = conn
        .query_row(
            "SELECT dialect, rules_off, rules_on FROM writing_settings WHERE document_id = ?1",
            [doc],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    Ok(match row {
        Some((d, off, on)) => Settings {
            dialect: dialect_of(&d),
            off: serde_json::from_str(&off).unwrap_or_default(),
            on: serde_json::from_str(&on).unwrap_or_default(),
        },
        None => Settings {
            dialect: WritingDialect::Auto,
            off: Vec::new(),
            on: Vec::new(),
        },
    })
}

fn save_settings(ctx: &HandlerCtx<'_>, doc: &str, s: &Settings) -> Result<(), ErrorEnvelope> {
    ctx.tx()
        .execute(
            "INSERT INTO writing_settings (document_id, dialect, rules_off, rules_on, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (document_id) DO UPDATE SET dialect = excluded.dialect, rules_off = excluded.rules_off,
                 rules_on = excluded.rules_on, updated_at = excluded.updated_at",
            params![
                doc,
                dialect_str(s.dialect),
                serde_json::to_string(&s.off).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&s.on).unwrap_or_else(|_| "[]".into()),
                csm::now_ms()
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    Ok(())
}

fn rule_set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetWritingRule = decode(ctx, payload)?;
    if !valid_rule_id(&p.rule) {
        return Err(invalid(ctx, "That is not a writing-check rule."));
    }
    let doc = target_document(ctx)?;
    let mut s = settings_row(ctx.tx(), &doc.to_string()).map_err(|e| storage(ctx, e))?;
    s.off.retain(|r| r != &p.rule);
    s.on.retain(|r| r != &p.rule);
    if p.on {
        s.on.push(p.rule.clone());
    } else {
        s.off.push(p.rule.clone());
    }
    save_settings(ctx, &doc.to_string(), &s)?;
    let event = if p.on {
        "writing.rule.turned_on"
    } else {
        "writing.rule.turned_off"
    };
    ctx.emit(
        event,
        Some(doc.to_string()),
        None,
        json!({ "document_id": doc.to_string(), "rule": p.rule }),
    );
    Ok(json!({ "rule": p.rule, "on": p.on }))
}

fn dialect_set(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: SetWritingDialect = decode(ctx, payload)?;
    let doc = target_document(ctx)?;
    let mut s = settings_row(ctx.tx(), &doc.to_string()).map_err(|e| storage(ctx, e))?;
    s.dialect = p.dialect;
    save_settings(ctx, &doc.to_string(), &s)?;
    ctx.emit(
        "writing.dialect.changed",
        Some(doc.to_string()),
        None,
        json!({ "document_id": doc.to_string(), "dialect": dialect_str(p.dialect) }),
    );
    Ok(json!({ "dialect": dialect_str(p.dialect) }))
}

fn ignore(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: IgnoreWritingIssue = decode(ctx, payload)?;
    if !valid_rule_id(&p.rule)
        || p.segment_id.parse::<Id<kinds::Segment>>().is_err()
        || p.flagged.len() > MAX_FLAGGED
    {
        return Err(invalid(ctx, "That issue was not understood."));
    }
    let doc = target_document(ctx)?;
    ctx.tx()
        .execute(
            "INSERT OR IGNORE INTO writing_ignores (document_id, segment_id, rule, flagged, category, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![doc.to_string(), p.segment_id, p.rule, p.flagged, p.category.as_str(), csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "writing.issue.ignored",
        Some(doc.to_string()),
        None,
        json!({ "document_id": doc.to_string(), "segment_id": p.segment_id, "rule": p.rule, "category": p.category }),
    );
    Ok(json!({ "ignored": true }))
}

fn clean_word(ctx: &HandlerCtx<'_>, w: &str) -> Result<String, ErrorEnvelope> {
    let w = w.trim();
    let ok = !w.is_empty()
        && w.chars().count() <= MAX_WORD
        && w.chars()
            .all(|c| c.is_alphabetic() || c == '\'' || c == '\u{2019}' || c == '-')
        && w.chars().any(char::is_alphabetic);
    if !ok {
        return Err(invalid(
            ctx,
            "A dictionary word is letters (with ' or -), up to 60 characters.",
        ));
    }
    Ok(w.replace('\u{2019}', "'").to_lowercase())
}

fn word_add(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: WritingWord = decode(ctx, payload)?;
    let w = clean_word(ctx, &p.word)?;
    ctx.tx()
        .execute(
            "INSERT INTO writing_words (word, added_at, removed_at) VALUES (?1, ?2, NULL)
             ON CONFLICT (word) DO UPDATE SET removed_at = NULL",
            params![w, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "writing.word.added",
        Some("writing_words".into()),
        None,
        json!({ "word": w }),
    );
    Ok(json!({ "word": w }))
}

fn word_remove(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let p: WritingWord = decode(ctx, payload)?;
    let w = clean_word(ctx, &p.word)?;
    let n = ctx
        .tx()
        .execute(
            "UPDATE writing_words SET removed_at = ?2 WHERE word = ?1 AND removed_at IS NULL",
            params![w, csm::now_ms()],
        )
        .map_err(|e| storage(ctx, e))?;
    if n == 0 {
        return Err(ctx.error(
            ErrorCode::NotFoundRecord,
            "That word is not in the project's dictionary.",
        ));
    }
    ctx.emit(
        "writing.word.removed",
        Some("writing_words".into()),
        None,
        json!({ "word": w }),
    );
    Ok(json!({ "word": w }))
}

/// The words the student added (current).
pub fn words(conn: &Connection) -> rusqlite::Result<Vec<String>> {
    let mut st = conn.prepare("SELECT word FROM writing_words WHERE removed_at IS NULL ORDER BY word")?;
    let rows = st.query_map([], |r| r.get(0))?;
    rows.collect()
}

type SourceCache = Mutex<HashMap<(i64, i64, String), Arc<HashSet<String>>>>;
static SOURCE_WORDS: OnceLock<SourceCache> = OnceLock::new();

/// Words Folio accepts because they appear in the project's sources (recomputed when the
/// extracted text changes).
pub fn source_words(conn: &Connection) -> rusqlite::Result<Arc<HashSet<String>>> {
    let sig: (i64, i64, String) = conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(length(text)), 0), COALESCE(MIN(asset_id), '') FROM asset_segments",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let cache = SOURCE_WORDS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(w) = cache.lock().ok().and_then(|c| c.get(&sig).cloned()) {
        return Ok(w);
    }
    let mut st = conn.prepare("SELECT text FROM asset_segments ORDER BY asset_id, seq")?;
    let texts: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    // Author names and titles from the source details count too.
    let mut st = conn.prepare("SELECT fields FROM sources")?;
    let fields: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let words = Arc::new(prose::source_words(
        texts.iter().chain(fields.iter()).map(String::as_str),
        50_000,
    ));
    if let Ok(mut c) = cache.lock() {
        if c.len() > 16 {
            c.clear();
        }
        c.insert(sig, words.clone());
    }
    Ok(words)
}

/// The paper's checker settings and the project's dictionary.
pub fn settings(conn: &Connection, doc: Id<kinds::Document>) -> rusqlite::Result<WritingSettingsView> {
    let s = settings_row(conn, &doc.to_string())?;
    Ok(WritingSettingsView {
        document_id: doc.to_string(),
        dialect: s.dialect,
        rules_off: s.off,
        rules_on: s.on,
        words: words(conn)?,
        source_words: source_words(conn)?.len() as u64,
    })
}

/// Everything the checker needs for one paper.
pub fn options(
    conn: &Connection,
    doc: Id<kinds::Document>,
    style: DocumentStyle,
) -> rusqlite::Result<prose::Options> {
    let s = settings_row(conn, &doc.to_string())?;
    let mut all: HashSet<String> = (*source_words(conn)?).clone();
    all.extend(words(conn)?);
    let mut st =
        conn.prepare("SELECT segment_id, rule, flagged FROM writing_ignores WHERE document_id = ?1")?;
    let ignored = st
        .query_map([doc.to_string()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    Ok(prose::Options {
        // Harper's second opinion is on unless the paper turned off `prose::HARPER_SWITCH`
        // (a rule id in `rules_off`), which leaves Folio's own engine alone (ADR-0050).
        engine: prose::Engine::default(),
        style,
        dialect: s.dialect,
        words: Arc::new(all),
        rules_off: s.off.into_iter().collect(),
        rules_on: s.on.into_iter().collect(),
        ignored,
    })
}

/// The passages of a saved body, as the editor sends them: text blocks in order, a citation as
/// U+E000, a footnote as U+E001, a line break as "\n".
pub fn segments_of(body: &Value) -> Vec<WritingSegment> {
    fn inline(n: &Value, out: &mut String) {
        match n["type"].as_str() {
            Some("text") => out.push_str(n["text"].as_str().unwrap_or("")),
            Some("citation") => out.push(prose::CITE),
            Some("footnote") => out.push(prose::NOTE),
            Some("hardBreak") => out.push('\n'),
            _ => {
                if let Some(c) = n["content"].as_array() {
                    for x in c {
                        inline(x, out);
                    }
                }
            }
        }
    }
    fn walk(n: &Value, ctx: Option<WritingBlockKind>, out: &mut Vec<WritingSegment>) {
        let t = n["type"].as_str().unwrap_or("");
        let textblock = matches!(t, "paragraph" | "heading" | "caption");
        if textblock {
            if let Some(id) = n["attrs"]["segmentId"].as_str() {
                let mut text = String::new();
                if let Some(c) = n["content"].as_array() {
                    for x in c {
                        inline(x, &mut text);
                    }
                }
                let kind = match t {
                    "heading" => WritingBlockKind::Heading,
                    "caption" => WritingBlockKind::Caption,
                    _ => ctx.unwrap_or(WritingBlockKind::Paragraph),
                };
                let level = (t == "heading").then(|| n["attrs"]["level"].as_u64().unwrap_or(1).min(6) as u8);
                out.push(WritingSegment {
                    segment_id: id.to_string(),
                    kind,
                    level,
                    text,
                });
            }
            return;
        }
        let inner = match t {
            "blockquote" => Some(WritingBlockKind::Blockquote),
            "listItem" if ctx.is_none() => Some(WritingBlockKind::ListItem),
            "tableCell" | "tableHeader" => Some(WritingBlockKind::TableCell),
            _ => ctx,
        };
        if let Some(c) = n["content"].as_array() {
            for x in c {
                walk(x, inner, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(body, None, &mut out);
    out
}

/// Check the saved paper now (the same checker and settings the editor uses).
pub fn check_saved(
    conn: &Connection,
    doc: Id<kinds::Document>,
) -> rusqlite::Result<Option<(WritingReport, u64, u32)>> {
    let Some(view) = crate::documents::get(conn, doc)? else {
        return Ok(None);
    };
    let opts = options(conn, doc, view.settings.style)?;
    let segs = segments_of(&view.body);
    let mut report = prose::Checker::shared().check(&segs, &opts, true);
    crate::reference::accept_pack_words(conn, &doc.to_string(), &mut report);
    Ok(Some((report, view.summary.revision.0, view.summary.words)))
}

fn counts(map: &BTreeMap<WritingCategory, u32>) -> Vec<WritingCategoryCount> {
    WritingCategory::ALL
        .iter()
        .filter_map(|c| {
            map.get(c).map(|&n| WritingCategoryCount {
                category: *c,
                count: n,
            })
        })
        .filter(|c| c.count > 0)
        .collect()
}

fn category_of(s: &str) -> Option<WritingCategory> {
    WritingCategory::ALL.iter().copied().find(|c| c.as_str() == s)
}

fn record(ctx: &mut HandlerCtx<'_>, payload: &Value) -> Result<Value, ErrorEnvelope> {
    let _: RecordWritingCheck = decode(ctx, payload)?;
    let doc = target_document(ctx)?;
    let Some((report, revision, words)) = check_saved(ctx.tx(), doc).map_err(|e| storage(ctx, e))? else {
        return Err(ctx.error(ErrorCode::NotFoundRecord, "That paper does not exist."));
    };
    let exists: bool = ctx
        .tx()
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM writing_checks WHERE document_id = ?1 AND revision = ?2)",
            params![doc.to_string(), revision as i64],
            |r| r.get(0),
        )
        .map_err(|e| storage(ctx, e))?;
    if exists {
        return Ok(json!({ "recorded": false, "revision": revision }));
    }
    let mut open: BTreeMap<WritingCategory, u32> = BTreeMap::new();
    let mut keys: Vec<String> = Vec::new();
    for i in &report.issues {
        *open.entry(i.category).or_insert(0) += 1;
        keys.push(format!("{}|{}", i.category.as_str(), i.key));
    }
    let open = counts(&open);
    ctx.tx()
        .execute(
            "INSERT INTO writing_checks (document_id, revision, at, words, open, keys) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                doc.to_string(),
                revision as i64,
                csm::now_ms(),
                words,
                serde_json::to_string(&open).unwrap_or_else(|_| "[]".into()),
                serde_json::to_string(&keys).unwrap_or_else(|_| "[]".into())
            ],
        )
        .map_err(|e| storage(ctx, e))?;
    ctx.emit(
        "writing.check.recorded",
        Some(doc.to_string()),
        None,
        json!({ "document_id": doc.to_string(), "revision": revision, "open": open, "engine": report.engine }),
    );
    Ok(json!({ "recorded": true, "revision": revision, "open": open }))
}

/// The writing summary: recorded checks in order with what was new and what stopped being
/// flagged, the suggestions applied (from the passage history), ignores and dictionary words.
pub fn summary(conn: &Connection) -> rusqlite::Result<WritingSummary> {
    let mut st = conn.prepare(
        "SELECT c.document_id, d.name, c.revision, c.at, c.words, c.open, c.keys
         FROM writing_checks c JOIN documents d ON d.id = c.document_id ORDER BY c.at, c.rowid",
    )?;
    let rows: Vec<(String, String, i64, i64, u32, String, String)> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut last: HashMap<String, HashSet<String>> = HashMap::new();
    let mut points = Vec::new();
    for (doc, name, revision, at, words, open, keys) in rows {
        let keys: HashSet<String> = serde_json::from_str::<Vec<String>>(&keys)
            .unwrap_or_default()
            .into_iter()
            .collect();
        let prev = last.get(&doc);
        let tally = |set: Vec<&String>| {
            let mut m: BTreeMap<WritingCategory, u32> = BTreeMap::new();
            for k in set {
                if let Some(c) = k.split('|').next().and_then(category_of) {
                    *m.entry(c).or_insert(0) += 1;
                }
            }
            counts(&m)
        };
        let (new_found, gone) = match prev {
            Some(p) => (
                tally(keys.difference(p).collect()),
                tally(p.difference(&keys).collect()),
            ),
            None => (tally(keys.iter().collect()), Vec::new()),
        };
        points.push(WritingCheckPoint {
            document_id: doc.clone(),
            document_name: name,
            revision: revision as u64,
            at,
            words,
            open: serde_json::from_str(&open).unwrap_or_default(),
            new_found,
            no_longer_flagged: gone,
        });
        last.insert(doc, keys);
    }
    // Suggestions applied: segment changes whose declared origin is a writing check.
    let mut st = conn.prepare("SELECT origins FROM segment_history WHERE origins LIKE '%writing_check%'")?;
    let origins: Vec<String> = st.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut by_rule: BTreeMap<String, u32> = BTreeMap::new();
    for o in origins {
        for x in serde_json::from_str::<Vec<ChangeOrigin>>(&o).unwrap_or_default() {
            if let ChangeOrigin::WritingCheck { rule } = x {
                *by_rule.entry(rule).or_insert(0) += 1;
            }
        }
    }
    let mut applied: BTreeMap<WritingCategory, u32> = BTreeMap::new();
    for (rule, n) in &by_rule {
        // Harper's rules are grammar rules in the summary (the passage history keeps the rule).
        let c = prose::RULES
            .iter()
            .find(|r| r.id == rule)
            .map(|r| r.category)
            .unwrap_or(WritingCategory::Grammar);
        *applied.entry(c).or_insert(0) += n;
    }
    let mut applied_rules: Vec<WritingRuleCount> = by_rule
        .into_iter()
        .map(|(rule, count)| WritingRuleCount { rule, count })
        .collect();
    applied_rules.sort_by(|a, b| b.count.cmp(&a.count).then(a.rule.cmp(&b.rule)));
    let ignored: u32 = conn.query_row("SELECT COUNT(*) FROM writing_ignores", [], |r| r.get(0))?;
    let words_added: u32 = conn.query_row(
        "SELECT COUNT(*) FROM writing_words WHERE removed_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    let mut st = conn.prepare("SELECT document_id, rules_off FROM writing_settings ORDER BY document_id")?;
    let rules_off = st
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .flat_map(|(d, off)| {
            serde_json::from_str::<Vec<String>>(&off)
                .unwrap_or_default()
                .into_iter()
                .map(move |rule| WritingRuleOff {
                    document_id: d.clone(),
                    rule,
                })
        })
        .collect();
    Ok(WritingSummary {
        points,
        applied: counts(&applied),
        applied_rules,
        ignored,
        words_added,
        rules_off,
    })
}

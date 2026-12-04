//! Questions for the student (ADR-0069): suggestions drawn from the record of a submission, each a
//! neutral question with the recorded facts it rests on. They are always shown as suggestions;
//! the instructor keeps, edits or discards each one. Nothing here judges who wrote what: a
//! question asks the student to explain something the record shows.
//!
//! What is looked for, all read from recorded data (never from writing style):
//!
//! * **`late_conclusion`**: the section headed "Conclusion" changed substantially near the end
//!   (in the last 24 hours of recorded writing, or its last fifth): at least 200 characters and
//!   at least 30 % of the section as it is now.
//! * **`ai_little_change`**: a passage that came from an AI suggestion the student accepted and
//!   that still reads almost as suggested (at least 12 words suggested, 90 % or more of them still
//!   in the passage in the same order, making up at least half of it).
//! * **`cited_not_opened`**: a source cited in the paper whose file is in the project but that was
//!   never opened, highlighted or quoted in Folio (the student may have read it elsewhere; the
//!   question asks).
//! * **`evidence_withdrawn`**: a citation resting on evidence the student later rejected.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::documents::text_segments;

/// Most suggestions offered.
pub const MAX_SUGGESTIONS: usize = 20;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// One suggested question and what the record shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// Stable: the same record gives the same key (what the instructor keeps or discards).
    pub key: String,
    /// `late_conclusion`, `ai_little_change`, `cited_not_opened`, `evidence_withdrawn`.
    pub kind: String,
    /// Values the window puts into the question in its language.
    pub params: BTreeMap<String, String>,
    /// The question in English (the window shows its own translation).
    pub text: String,
    /// What the record shows, in English, for the instructor.
    pub basis: String,
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
}

fn has_table(conn: &Connection, t: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [t],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n > 0)
}

fn snippet(s: &str, n: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= n {
        t
    } else {
        format!("{}…", t.chars().take(n).collect::<String>().trim_end())
    }
}

/// Characters that differ between two texts (outside their common start and end).
fn changed_chars(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let pre = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suf = a[pre..]
        .iter()
        .rev()
        .zip(b[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    (a.len() - pre - suf).max(b.len() - pre - suf)
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// Length of the longest common subsequence of two word lists (capped inputs).
fn lcs_len(a: &[String], b: &[String]) -> usize {
    let a = &a[..a.len().min(400)];
    let b = &b[..b.len().min(400)];
    let mut prev = vec![0usize; b.len() + 1];
    for x in a.iter().rev() {
        let mut cur = vec![0usize; b.len() + 1];
        for (j, y) in b.iter().enumerate().rev() {
            cur[j] = if x == y {
                prev[j + 1] + 1
            } else {
                prev[j].max(cur[j + 1])
            };
        }
        prev = cur;
    }
    prev[0]
}

struct Doc {
    id: String,
    body: Value,
}

fn documents(conn: &Connection) -> rusqlite::Result<Vec<Doc>> {
    let mut st =
        conn.prepare("SELECT id, body FROM documents WHERE status = 'active' ORDER BY created_at")?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for r in rows {
        let (id, body) = r?;
        if let Ok(body) = serde_json::from_str(&body) {
            out.push(Doc { id, body });
        }
    }
    Ok(out)
}

/// The segments of the section headed "Conclusion" (heading included), in order.
fn conclusion(body: &Value) -> Vec<String> {
    let blocks = body
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut level: Option<u64> = None;
    for b in &blocks {
        let ty = b.get("type").and_then(Value::as_str).unwrap_or("");
        let seg = b.pointer("/attrs/segmentId").and_then(Value::as_str);
        if ty == "heading" {
            let l = b.pointer("/attrs/level").and_then(Value::as_u64).unwrap_or(1);
            if let Some(cur) = level {
                if l <= cur {
                    break;
                }
            } else {
                let t = crate::documents::plain_text(b).to_lowercase();
                if t.contains("conclusion") || t.contains("conclusión") || t.contains("conclusiones") {
                    level = Some(l);
                    if let Some(s) = seg {
                        out.push(s.to_string());
                    }
                }
                continue;
            }
        }
        if level.is_some() {
            if let Some(s) = seg {
                out.push(s.to_string());
            }
        }
    }
    out
}

fn late_conclusion(conn: &Connection, d: &Doc, out: &mut Vec<Suggestion>) -> rusqlite::Result<()> {
    let segs = conclusion(&d.body);
    if segs.is_empty() {
        return Ok(());
    }
    let (first, last): (Option<i64>, Option<i64>) = conn.query_row(
        "SELECT MIN(at), MAX(at) FROM document_versions WHERE document_id = ?1",
        [&d.id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let (Some(first), Some(last)) = (first, last) else {
        return Ok(());
    };
    let from = (last - DAY_MS).max(first + (last - first) * 4 / 5);
    let set: HashSet<&str> = segs.iter().map(String::as_str).collect();
    let now: HashMap<String, String> = text_segments(&d.body).into_iter().collect();
    let section_len: usize = segs
        .iter()
        .filter_map(|s| now.get(s))
        .map(|t| t.chars().count())
        .sum();
    let mut st = conn.prepare(
        "SELECT segment_id, change, text, previous_text, at FROM segment_history
         WHERE document_id = ?1 AND at >= ?2 AND change IN ('created','edited') ORDER BY at",
    )?;
    let rows = st.query_map(rusqlite::params![d.id, from], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, i64>(4)?,
        ))
    })?;
    let mut changed = 0usize;
    let mut at = 0i64;
    for r in rows {
        let (seg, change, text, prev, when) = r?;
        if !set.contains(seg.as_str()) {
            continue;
        }
        changed += match (change.as_str(), prev) {
            ("edited", Some(p)) => changed_chars(&p, &text),
            _ => text.chars().count(),
        };
        at = at.max(when);
    }
    // Written in one sitting at the very end is not a "late change": the section must have
    // existed before the window.
    let existed: Option<i64> = conn
        .query_row(
            "SELECT MIN(at) FROM segment_history WHERE document_id = ?1 AND segment_id = ?2",
            rusqlite::params![d.id, segs[0]],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    if existed.is_none_or(|e| e >= from) {
        return Ok(());
    }
    if changed >= 200 && section_len > 0 && changed * 10 >= section_len * 3 {
        let mut params = BTreeMap::new();
        params.insert("at".into(), at.to_string());
        params.insert("chars".into(), changed.to_string());
        out.push(Suggestion {
            key: format!("late_conclusion:{}", d.id),
            kind: "late_conclusion".into(),
            text: "Your conclusion changed substantially near the end. What made you change it, and what did you conclude before?".into(),
            basis: format!("About {changed} characters of the conclusion changed in the last day of recorded writing."),
            params,
            document_id: Some(d.id.clone()),
            segment_id: segs.first().cloned(),
        });
    }
    Ok(())
}

fn ai_little_change(conn: &Connection, d: &Doc, out: &mut Vec<Suggestion>) -> rusqlite::Result<()> {
    let now: HashMap<String, String> = text_segments(&d.body).into_iter().collect();
    let mut st = conn.prepare(
        "SELECT segment_id, origins, text FROM segment_history
         WHERE document_id = ?1 AND origins LIKE '%ai_inserted%' ORDER BY at",
    )?;
    let rows: Vec<(String, String, String)> = st
        .query_map([&d.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut seen = HashSet::new();
    let suggestions = has_table(conn, "ai_suggestions")?;
    for (seg, origins, inserted_text) in rows {
        let Some(final_text) = now.get(&seg) else {
            continue;
        };
        if !seen.insert(seg.clone()) {
            continue;
        }
        let origins: Vec<Value> = serde_json::from_str(&origins).unwrap_or_default();
        let sug = origins
            .iter()
            .find(|o| o.get("type").and_then(Value::as_str) == Some("ai_inserted"))
            .and_then(|o| o.get("suggestion_id").and_then(Value::as_str))
            .map(str::to_string);
        // The words the suggestion offered (as the student accepted them), else the passage as
        // it was right after the insertion.
        let offered: Option<String> = match (&sug, suggestions) {
            (Some(id), true) => conn
                .query_row(
                    "SELECT COALESCE(modified_text, text) FROM ai_suggestions WHERE id = ?1",
                    [id],
                    |r| r.get::<_, Option<String>>(0),
                )
                .optional()?
                .flatten(),
            _ => None,
        };
        let offered = offered.unwrap_or(inserted_text);
        let (s, f) = (words(&offered), words(final_text));
        if s.len() < 12 || f.is_empty() {
            continue;
        }
        let kept = lcs_len(&s, &f);
        if kept * 10 >= s.len() * 9 && kept * 2 >= f.len() {
            let mut params = BTreeMap::new();
            params.insert("passage".into(), snippet(final_text, 80));
            params.insert("kept".into(), kept.to_string());
            params.insert("words".into(), s.len().to_string());
            out.push(Suggestion {
                key: format!("ai_little_change:{seg}"),
                kind: "ai_little_change".into(),
                text: format!(
                    "The passage beginning “{}” came from an AI suggestion and reads almost as suggested. How did you decide to use it, and how would you put it in your own words?",
                    snippet(final_text, 60)
                ),
                basis: format!("{kept} of the {} suggested words are still in the passage, in order.", s.len()),
                params,
                document_id: Some(d.id.clone()),
                segment_id: Some(seg),
            });
        }
    }
    Ok(())
}

/// Every citation in a body: (evidence ids, source ids).
fn citations(body: &Value, out: &mut Vec<(Vec<String>, Vec<String>)>) {
    if body.get("type").and_then(Value::as_str) == Some("citation") {
        let list = |k: &str| -> Vec<String> {
            body.pointer(&format!("/attrs/{k}"))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default()
        };
        out.push((list("evidenceIds"), list("sourceIds")));
    }
    if let Some(c) = body.get("content").and_then(Value::as_array) {
        for k in c {
            citations(k, out);
        }
    }
}

fn source_title(fields: &str) -> String {
    serde_json::from_str::<Value>(fields)
        .ok()
        .and_then(|v| v.get("title").and_then(Value::as_str).map(str::to_string))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "a source".into())
}

fn cited(conn: &Connection, docs: &[Doc], out: &mut Vec<Suggestion>) -> rusqlite::Result<()> {
    let mut all = Vec::new();
    for d in docs {
        citations(&d.body, &mut all);
    }
    let mut sources: Vec<String> = Vec::new();
    let mut rejected: Vec<(String, String, Option<String>)> = Vec::new();
    for (evs, srcs) in &all {
        for e in evs {
            let row: Option<(String, Option<String>, String)> = conn
                .query_row(
                    "SELECT state, source_id, text FROM evidence WHERE id = ?1",
                    [e],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((state, src, text)) = row {
                if let Some(s) = &src {
                    if !sources.contains(s) {
                        sources.push(s.clone());
                    }
                }
                if state == "rejected" && !rejected.iter().any(|(id, _, _)| id == e) {
                    rejected.push((e.clone(), text, src));
                }
            }
        }
        for s in srcs {
            if !sources.contains(s) {
                sources.push(s.clone());
            }
        }
    }
    let activity = has_table(conn, "research_activity")?;
    let highlights = has_table(conn, "highlights")?;
    for s in sources {
        let row: Option<(Option<String>, String)> = conn
            .query_row("SELECT asset_id, fields FROM sources WHERE id = ?1", [&s], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .optional()?;
        let Some((Some(asset), fields)) = row else {
            continue;
        };
        let mut touched: i64 = conn.query_row(
            "SELECT COUNT(*) FROM evidence WHERE asset_id = ?1 AND author <> 'assistant'",
            [&asset],
            |r| r.get(0),
        )?;
        if activity {
            touched += conn.query_row(
                "SELECT COUNT(*) FROM research_activity WHERE asset_id = ?1",
                [&asset],
                |r| r.get::<_, i64>(0),
            )?;
        }
        if highlights {
            touched += conn.query_row(
                "SELECT COUNT(*) FROM highlights WHERE asset_id = ?1",
                [&asset],
                |r| r.get::<_, i64>(0),
            )?;
        }
        if touched == 0 {
            let title = source_title(&fields);
            let mut params = BTreeMap::new();
            params.insert("source".into(), snippet(&title, 80));
            out.push(Suggestion {
                key: format!("cited_not_opened:{s}"),
                kind: "cited_not_opened".into(),
                text: format!("You cite “{}”. How did you use this source, and what did you take from it?", snippet(&title, 80)),
                basis: "The source's file is in the project, but Folio has no record of it being opened, highlighted or quoted here. It may have been read elsewhere.".into(),
                params,
                document_id: None,
                segment_id: None,
            });
        }
    }
    for (e, text, src) in rejected {
        let title = match src {
            Some(s) => conn
                .query_row("SELECT fields FROM sources WHERE id = ?1", [&s], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
                .map(|f| source_title(&f))
                .unwrap_or_else(|| "a source".into()),
            None => "a source".into(),
        };
        let mut params = BTreeMap::new();
        params.insert("evidence".into(), snippet(&text, 80));
        params.insert("source".into(), snippet(&title, 80));
        out.push(Suggestion {
            key: format!("evidence_withdrawn:{e}"),
            kind: "evidence_withdrawn".into(),
            text: format!(
                "A citation still rests on evidence you later set aside (“{}”). Does the claim it supports still have support?",
                snippet(&text, 60)
            ),
            basis: "The paper cites evidence whose state in the record is rejected.".into(),
            params,
            document_id: None,
            segment_id: None,
        });
    }
    Ok(())
}

/// Suggested questions for the project's record, in a fixed order (deterministic).
pub fn suggest(conn: &Connection) -> rusqlite::Result<Vec<Suggestion>> {
    let docs = documents(conn)?;
    let mut out = Vec::new();
    for d in &docs {
        late_conclusion(conn, d, &mut out)?;
    }
    for d in &docs {
        ai_little_change(conn, d, &mut out)?;
    }
    cited(conn, &docs, &mut out)?;
    out.truncate(MAX_SUGGESTIONS);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_conclusion_is_found_by_its_heading_and_ends_at_the_next_one() {
        let body = json!({ "type": "doc", "content": [
            { "type": "paragraph", "attrs": { "segmentId": "seg_1" }, "content": [{ "type": "text", "text": "Intro" }] },
            { "type": "heading", "attrs": { "segmentId": "seg_2", "level": 2 }, "content": [{ "type": "text", "text": "Conclusion" }] },
            { "type": "paragraph", "attrs": { "segmentId": "seg_3" }, "content": [{ "type": "text", "text": "So." }] },
            { "type": "heading", "attrs": { "segmentId": "seg_4", "level": 2 }, "content": [{ "type": "text", "text": "References" }] },
            { "type": "paragraph", "attrs": { "segmentId": "seg_5" }, "content": [{ "type": "text", "text": "x" }] },
        ]});
        assert_eq!(conclusion(&body), ["seg_2", "seg_3"]);
        assert!(conclusion(&json!({ "type": "doc", "content": [] })).is_empty());
    }

    #[test]
    fn measures_are_plain_counts() {
        assert_eq!(changed_chars("The cat sat.", "The dog sat."), 3);
        assert_eq!(changed_chars("", "abc"), 3);
        let a = words("Solar power is cheap and getting cheaper every year");
        let b = words("Solar power is very cheap and getting cheaper each year");
        assert_eq!(lcs_len(&a, &b), 8);
    }
}

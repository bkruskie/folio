//! `compare`: two versions of a paper side by side — the read-only first slice of track changes.
//!
//! Both versions are rebuilt exactly ([`crate::documents::version`]); their text passages are
//! compared with the same segment diff the core records on every save
//! ([`crate::documents::diff`]), so "inserted", "deleted", "moved", "split" and "joined" mean here
//! what they mean in the passage history. Inside an edited passage, words are compared word by
//! word (insertions and deletions marked). Nothing is written.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use csm::{kinds, Id, SegmentChange};

/// Above this many token pairs a passage is shown as replaced whole (no word diff).
const MAX_CELLS: usize = 4_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    Same,
    Ins,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Piece {
    pub op: Op,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Same,
    Inserted,
    Deleted,
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PassageCompare {
    pub segment_id: String,
    /// `paragraph`, `heading` or `caption`.
    pub kind: String,
    pub status: Status,
    /// It changed place relative to the passages around it.
    pub moved: bool,
    pub old_text: Option<String>,
    pub new_text: Option<String>,
    /// The new text with the words taken out and put in marked (for `changed`); the whole text
    /// as one piece otherwise.
    pub pieces: Vec<Piece>,
    /// "Split from …" / "Joined into the passage before it", from the recorded diff.
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Comparison {
    pub from: u64,
    pub to: u64,
    pub from_at: i64,
    pub to_at: i64,
    pub from_words: u32,
    pub to_words: u32,
    pub passages: Vec<PassageCompare>,
    pub inserted: u32,
    pub deleted: u32,
    pub changed: u32,
    pub moved: u32,
}

/// Text passages of a body with their block type, in document order.
fn passages(body: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    fn go(n: &Value, out: &mut Vec<(String, String, String)>) {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
        if matches!(ty, "paragraph" | "heading" | "caption") {
            if let Some(s) = n.pointer("/attrs/segmentId").and_then(Value::as_str) {
                out.push((s.to_string(), ty.to_string(), crate::documents::plain_text(n)));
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

/// Words and the spaces between them, kept, so pieces join back to the exact text.
fn tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut space: Option<bool> = None;
    for (i, c) in s.char_indices() {
        let w = c.is_whitespace();
        if space.is_some_and(|sp| sp != w) {
            out.push(&s[start..i]);
            start = i;
        }
        space = Some(w);
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn push(out: &mut Vec<Piece>, op: Op, t: &str) {
    if t.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.op == op {
            last.text.push_str(t);
            return;
        }
    }
    out.push(Piece {
        op,
        text: t.to_string(),
    });
}

/// Word-level differences from `old` to `new`.
pub fn word_diff(old: &str, new: &str) -> Vec<Piece> {
    let (a, b) = (tokens(old), tokens(new));
    let mut out = Vec::new();
    if a.len().saturating_mul(b.len()) > MAX_CELLS {
        push(&mut out, Op::Del, old);
        push(&mut out, Op::Ins, new);
        return out;
    }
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
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            push(&mut out, Op::Same, a[i]);
            i += 1;
            j += 1;
        } else if j < m && (i == n || t[i][j + 1] >= t[i + 1][j]) {
            push(&mut out, Op::Ins, b[j]);
            j += 1;
        } else {
            push(&mut out, Op::Del, a[i]);
            i += 1;
        }
    }
    out
}

/// Compare two bodies passage by passage.
pub fn compare_bodies(old: &Value, new: &Value) -> Vec<PassageCompare> {
    let (old_p, new_p) = (passages(old), passages(new));
    let strip = |v: &[(String, String, String)]| -> Vec<(String, String)> {
        v.iter().map(|(s, _, t)| (s.clone(), t.clone())).collect()
    };
    let changes = crate::documents::diff(&strip(&old_p), &strip(&new_p));
    let mut by_seg: HashMap<&str, Vec<&crate::documents::Change>> = HashMap::new();
    for c in &changes {
        by_seg.entry(c.segment.as_str()).or_default().push(c);
    }
    let old_text: HashMap<&str, (&str, &str)> = old_p
        .iter()
        .map(|(s, k, t)| (s.as_str(), (k.as_str(), t.as_str())))
        .collect();
    let new_ids: HashSet<&str> = new_p.iter().map(|(s, _, _)| s.as_str()).collect();

    // Deleted passages sit after the nearest earlier passage that survives (or at the top).
    let mut after: HashMap<Option<&str>, Vec<PassageCompare>> = HashMap::new();
    let mut last_kept: Option<&str> = None;
    for (s, k, t) in &old_p {
        if new_ids.contains(s.as_str()) {
            last_kept = Some(s.as_str());
            continue;
        }
        let merged = by_seg
            .get(s.as_str())
            .and_then(|cs| cs.iter().find(|c| c.change == SegmentChange::Merged));
        after.entry(last_kept).or_default().push(PassageCompare {
            segment_id: s.clone(),
            kind: k.clone(),
            status: Status::Deleted,
            moved: false,
            old_text: Some(t.clone()),
            new_text: None,
            pieces: vec![Piece {
                op: Op::Del,
                text: t.clone(),
            }],
            note: merged.map(|_| "Joined into the passage before it.".to_string()),
        });
    }
    let mut out: Vec<PassageCompare> = after.remove(&None).unwrap_or_default();
    for (s, k, t) in &new_p {
        let cs = by_seg.get(s.as_str()).cloned().unwrap_or_default();
        let has = |x: SegmentChange| cs.iter().any(|c| c.change == x);
        let moved = has(SegmentChange::Moved);
        let p = match old_text.get(s.as_str()) {
            None => {
                let split = cs.iter().find(|c| c.change == SegmentChange::Split);
                PassageCompare {
                    segment_id: s.clone(),
                    kind: k.clone(),
                    status: Status::Inserted,
                    moved: false,
                    old_text: None,
                    new_text: Some(t.clone()),
                    pieces: vec![Piece {
                        op: Op::Ins,
                        text: t.clone(),
                    }],
                    note: split.map(|_| "Split from the passage before it.".to_string()),
                }
            }
            Some((_, before)) if *before != t.as_str() => PassageCompare {
                segment_id: s.clone(),
                kind: k.clone(),
                status: Status::Changed,
                moved,
                old_text: Some(before.to_string()),
                new_text: Some(t.clone()),
                pieces: word_diff(before, t),
                note: None,
            },
            Some(_) => PassageCompare {
                segment_id: s.clone(),
                kind: k.clone(),
                status: Status::Same,
                moved,
                old_text: Some(t.clone()),
                new_text: Some(t.clone()),
                pieces: vec![Piece {
                    op: Op::Same,
                    text: t.clone(),
                }],
                note: None,
            },
        };
        out.push(p);
        out.extend(after.remove(&Some(s.as_str())).unwrap_or_default());
    }
    out
}

/// Compare version `from` with version `to` of a document. None when either does not exist.
pub fn compare(
    conn: &Connection,
    id: Id<kinds::Document>,
    from: u64,
    to: u64,
) -> rusqlite::Result<Option<Comparison>> {
    let (Some(a), Some(b)) = (
        crate::documents::version(conn, id, from)?,
        crate::documents::version(conn, id, to)?,
    ) else {
        return Ok(None);
    };
    let passages = compare_bodies(&a.body, &b.body);
    let count = |f: &dyn Fn(&PassageCompare) -> bool| passages.iter().filter(|p| f(p)).count() as u32;
    Ok(Some(Comparison {
        from,
        to,
        from_at: a.at,
        to_at: b.at,
        from_words: crate::documents::word_count(&a.body),
        to_words: crate::documents::word_count(&b.body),
        inserted: count(&|p| p.status == Status::Inserted),
        deleted: count(&|p| p.status == Status::Deleted),
        changed: count(&|p| p.status == Status::Changed),
        moved: count(&|p| p.moved),
        passages,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn para(id: &str, t: &str) -> Value {
        json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": t }] })
    }

    #[test]
    fn words_taken_out_and_put_in_are_marked_and_join_back_exactly() {
        let d = word_diff(
            "Speed removes the human from the loop.",
            "Speed removes every human from the loop entirely.",
        );
        let new: String = d
            .iter()
            .filter(|p| p.op != Op::Del)
            .map(|p| p.text.as_str())
            .collect();
        let old: String = d
            .iter()
            .filter(|p| p.op != Op::Ins)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(new, "Speed removes every human from the loop entirely.");
        assert_eq!(old, "Speed removes the human from the loop.");
        assert!(
            d.contains(&Piece {
                op: Op::Del,
                text: "the".into()
            }),
            "{d:?}"
        );
        assert!(
            d.contains(&Piece {
                op: Op::Ins,
                text: "every".into()
            }),
            "{d:?}"
        );
        assert!(
            d.iter().any(|p| p.op == Op::Ins && p.text.contains("entirely.")),
            "{d:?}"
        );
    }

    #[test]
    fn passages_are_inserted_deleted_changed_and_moved_in_place() {
        let old = json!({ "type": "doc", "content": [para("a", "One."), para("b", "Two."), para("c", "Three."), para("d", "Four.")] });
        let new = json!({ "type": "doc", "content": [para("c", "Three."), para("a", "One, edited."), para("x", "New."), para("d", "Four.")] });
        let p = compare_bodies(&old, &new);
        let order: Vec<(&str, &Status)> = p.iter().map(|x| (x.segment_id.as_str(), &x.status)).collect();
        assert_eq!(
            order,
            vec![
                ("c", &Status::Same),
                ("a", &Status::Changed),
                ("b", &Status::Deleted),
                ("x", &Status::Inserted),
                ("d", &Status::Same)
            ]
        );
        // c and a swapped places: one of them is the one that moved.
        assert!(p[0].moved ^ p[1].moved, "{p:?}");
        assert!(!p[4].moved);
    }
}

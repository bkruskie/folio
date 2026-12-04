//! Replay (ADR-0069): a paper's saved versions in order, with markers for what happened between
//! them (research, AI sessions, hand-offs, checkpoints, code runs, key changes and breaks), and
//! the story of one passage of the final paper — who wrote it, the sources and evidence it cites,
//! and any AI suggestion that went into it and what the student did with it.
//!
//! Everything is read from the record and the stored versions: nothing is estimated. Who saved a
//! version is the person whose Folio recorded the save; instructors are named as such.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use csm::{
    kinds, Contributor, Id, MarkerKind, PassageEvidence, PassageSource, PassageStory, PassageSuggestion,
    ReplayMarker, ReplayTimeline, ReplayVersion,
};

/// The most markers returned (the oldest are kept; the window groups them by version).
pub const MARKERS_MAX: usize = 5_000;

/// Which marker an event is, if any.
pub fn marker_kind(event_type: &str) -> Option<MarkerKind> {
    Some(match event_type {
        "source.created"
        | "evidence.captured"
        | "evidence.accepted"
        | "capture.recorded"
        | "research.source_opened"
        | "research.highlight_added"
        | "research.highlight_made_evidence"
        | "research.note_added"
        | "research.sources_compared" => MarkerKind::Research,
        "ai.session.started"
        | "ai.suggestion.accepted"
        | "ai.suggestion.partially_accepted"
        | "ai.suggestion.modified"
        | "ai.suggestion.rejected"
        | "ai.suggestion.incorporated" => MarkerKind::Ai,
        "handoff.passed" | "handoff.received" | "merge.recorded" => MarkerKind::Handoff,
        "record.checkpointed" | "milestone.marked" => MarkerKind::Checkpoint,
        "code.run.recorded" | "proof.check.recorded" => MarkerKind::CodeRun,
        "member.key_rotated"
        | "member.key_replaced"
        | "member.key_confirmed"
        | "member.key_break"
        | "member.instructor_added" => MarkerKind::Key,
        _ => return None,
    })
}

fn label(event_type: &str, p: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let out = match event_type {
        "source.created" => s(&p["fields"]["title"]),
        "ai.session.started" => s(&p["model"]["model"]),
        "handoff.passed" => s(&p["to_name"]),
        "code.run.recorded" | "proof.check.recorded" => s(&p["language"]),
        "member.key_break" => s(&p["new_fingerprint"]),
        "member.key_rotated" | "member.key_replaced" | "member.key_confirmed" => s(&p["new_fingerprint"]),
        "member.instructor_added" => s(&p["display_name"]),
        "milestone.marked" => s(&p["label"]),
        _ => String::new(),
    };
    out.chars().take(120).collect()
}

/// Names for contributors, with instructors named as such (they are reviewers, not authors).
struct Names<'a> {
    conn: &'a Connection,
    owner: Option<Id<kinds::Person>>,
    cont: HashMap<String, String>,
    cache: HashMap<String, String>,
}

impl<'a> Names<'a> {
    fn new(conn: &'a Connection) -> Self {
        Self {
            conn,
            owner: crate::people::owner(conn).ok().flatten(),
            cont: crate::group::continues(conn),
            cache: HashMap::new(),
        }
    }
    fn of(&mut self, c: &Contributor) -> String {
        let c = crate::people::normalise(c.clone(), self.owner, &self.cont);
        let key = crate::people::contributor_key(&c);
        if let Some(n) = self.cache.get(&key) {
            return n.clone();
        }
        let (mut n, _) = crate::people::name_of(self.conn, &c);
        if let Contributor::Person { person_id } = &c {
            if crate::roles::is_instructor(self.conn, &person_id.to_string()) {
                n = format!("{n} (instructor)");
            }
        }
        self.cache.insert(key, n.clone());
        n
    }
}

fn has_members(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'members')
           AND EXISTS (SELECT 1 FROM members)",
        [],
        |r| r.get(0),
    )
    .unwrap_or(false)
}

/// A paper's history to play back: its versions oldest first and the markers in time order.
pub fn timeline(
    conn: &Connection,
    document: Id<kinds::Document>,
) -> rusqlite::Result<Option<ReplayTimeline>> {
    let name: Option<String> = conn
        .query_row(
            "SELECT name FROM documents WHERE id = ?1",
            [document.to_string()],
            |r| r.get(0),
        )
        .optional()?;
    let Some(name) = name else {
        return Ok(None);
    };
    let mut versions: Vec<ReplayVersion> = crate::documents::versions(conn, document)?
        .into_iter()
        .rev()
        .map(|v| ReplayVersion {
            revision: v.revision,
            at: v.at,
            words: u64::from(v.words),
            created: v.created,
            edited: v.edited,
            moved: v.moved,
            deleted: v.deleted,
            by: String::new(),
            restored_from: v.restored_from,
        })
        .collect();
    let group = has_members(conn);
    let mut names = Names::new(conn);
    let doc = document.to_string();
    let mut saved_by: HashMap<u64, String> = HashMap::new();
    let mut markers = Vec::new();
    for e in crate::people::attributed(conn, 0)? {
        if e.event_type.starts_with("document.") && e.record_id.as_deref() == Some(doc.as_str()) {
            if let Some(rev) = e.payload["summary"]["revision"].as_u64() {
                if group {
                    saved_by.entry(rev).or_insert_with(|| names.of(&e.contributor));
                }
            }
            continue;
        }
        let Some(kind) = marker_kind(&e.event_type) else {
            continue;
        };
        if markers.len() >= MARKERS_MAX {
            continue;
        }
        // A code run belongs to this paper when it names it, or names no paper.
        if kind == MarkerKind::CodeRun
            && e.payload["document_id"]
                .as_str()
                .is_some_and(|d| d != doc.as_str())
        {
            continue;
        }
        let after = versions
            .iter()
            .take_while(|v| v.at <= e.at)
            .last()
            .map_or(0, |v| v.revision);
        markers.push(ReplayMarker {
            kind,
            at: e.at,
            event_type: e.event_type.clone(),
            after_revision: after,
            by: names.of(&e.contributor),
            label: label(&e.event_type, &e.payload),
        });
    }
    markers.sort_by_key(|m| m.at);
    for v in &mut versions {
        if let Some(by) = saved_by.get(&v.revision) {
            v.by = by.clone();
        }
    }
    Ok(Some(ReplayTimeline {
        document_id: doc,
        name,
        versions,
        markers,
        key_breaks: crate::roles::key_breaks(conn),
    }))
}

/// The top-level block with this segment id in a body.
fn block<'a>(body: &'a Value, segment: &str) -> Option<&'a Value> {
    body["content"]
        .as_array()?
        .iter()
        .find(|b| b["attrs"]["segmentId"].as_str() == Some(segment))
}

fn citations(node: &Value, out: &mut Vec<Value>) {
    if node["type"] == "citation" {
        out.push(node["attrs"].clone());
    }
    if let Some(cs) = node["content"].as_array() {
        for c in cs {
            citations(c, out);
        }
    }
}

fn source_title(conn: &Connection, id: &str) -> String {
    conn.query_row("SELECT fields FROM sources WHERE id = ?1", [id], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
    .and_then(|f| serde_json::from_str::<Value>(&f).ok())
    .and_then(|v| v["title"].as_str().map(str::to_string))
    .filter(|t| !t.trim().is_empty())
    .unwrap_or_else(|| "Untitled source".into())
}

/// One passage of the paper as it is now, told from the record.
pub fn passage_story(
    conn: &Connection,
    document: Id<kinds::Document>,
    segment: &str,
) -> rusqlite::Result<Option<PassageStory>> {
    let Some(doc) = crate::documents::get(conn, document)? else {
        return Ok(None);
    };
    let history = crate::documents::segment_history(conn, document, segment)?;
    // Who changed it, in order (names as the record gives them).
    let mut writers: Vec<String> = Vec::new();
    {
        let mut names = Names::new(conn);
        for e in crate::people::attributed(conn, 0)? {
            if e.event_type.starts_with("segment.") && e.record_id.as_deref() == Some(segment) {
                let n = names.of(&e.contributor);
                if !writers.contains(&n) {
                    writers.push(n);
                }
            }
        }
    }
    // What it cites now.
    let mut cites = Vec::new();
    if let Some(b) = block(&doc.body, segment) {
        citations(b, &mut cites);
    }
    let mut sources: Vec<PassageSource> = Vec::new();
    let mut evidence: Vec<PassageEvidence> = Vec::new();
    for c in &cites {
        let locator = c["locator"].as_str().map(str::to_string);
        for s in c["sourceIds"].as_array().into_iter().flatten() {
            let Some(sid) = s.as_str() else { continue };
            if !sources.iter().any(|x| x.source_id == sid) {
                sources.push(PassageSource {
                    source_id: sid.to_string(),
                    title: source_title(conn, sid),
                    locator: locator.clone(),
                });
            }
        }
        for e in c["evidenceIds"].as_array().into_iter().flatten() {
            let Some(eid) = e.as_str() else { continue };
            if evidence.iter().any(|x| x.evidence_id == eid) {
                continue;
            }
            let row: Option<(String, Option<String>, Option<i64>)> = conn
                .query_row(
                    "SELECT text, source_id, page FROM evidence WHERE id = ?1",
                    [eid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            if let Some((text, sid, page)) = row {
                evidence.push(PassageEvidence {
                    evidence_id: eid.to_string(),
                    excerpt: Some(text).filter(|t| !t.is_empty()),
                    source_title: sid.map(|s| source_title(conn, &s)).unwrap_or_default(),
                    page: page.and_then(|p| u32::try_from(p).ok()),
                });
            }
        }
    }
    // AI suggestions that went into it (by the passage's origins) or were offered for it.
    let mut ids: Vec<String> = Vec::new();
    for v in &history.versions {
        for o in &v.origins {
            if let csm::ChangeOrigin::AiInserted { suggestion_id } = o {
                if !ids.contains(suggestion_id) {
                    ids.push(suggestion_id.clone());
                }
            }
        }
    }
    {
        let mut st =
            conn.prepare("SELECT id FROM ai_suggestions WHERE segment_id = ?1 ORDER BY created_at")?;
        for id in st.query_map([segment], |r| r.get::<_, String>(0))? {
            let id = id?;
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    let mut suggestions = Vec::new();
    for id in ids {
        type Row = (String, Option<String>, Option<String>, i64, String);
        let row: Option<Row> = conn
            .query_row(
                "SELECT g.state, g.text, g.modified_text, g.created_at, COALESCE(s.model_name, '')
                 FROM ai_suggestions g LEFT JOIN ai_sessions s ON s.id = g.session_id WHERE g.id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()?;
        let Some((state, text, modified, at, model)) = row else {
            continue;
        };
        // Edits to the passage after the suggestion went in: the student's later changes.
        let went_in = history
            .versions
            .iter()
            .find(|v| {
                v.origins.iter().any(
                    |o| matches!(o, csm::ChangeOrigin::AiInserted { suggestion_id } if *suggestion_id == id),
                )
            })
            .map(|v| v.revision);
        let later_edits = went_in.map_or(0, |r| {
            history
                .versions
                .iter()
                .filter(|v| v.revision > r && v.change == csm::SegmentChange::Edited)
                .count() as u32
        });
        suggestions.push(PassageSuggestion {
            suggestion_id: id,
            model,
            state,
            text,
            modified_text: modified,
            at,
            later_edits,
        });
    }
    let comments = conn
        .query_row(
            "SELECT COUNT(*) FROM paper_comments WHERE document_id = ?1 AND segment_id = ?2",
            params![document.to_string(), segment],
            |r| r.get::<_, i64>(0),
        )
        .unwrap_or(0) as u32;
    Ok(Some(PassageStory {
        segment_id: segment.to_string(),
        history,
        writers,
        sources,
        evidence,
        suggestions,
        comments,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_cover_the_kinds_the_plan_names() {
        assert_eq!(marker_kind("source.created"), Some(MarkerKind::Research));
        assert_eq!(marker_kind("ai.session.started"), Some(MarkerKind::Ai));
        assert_eq!(marker_kind("handoff.passed"), Some(MarkerKind::Handoff));
        assert_eq!(marker_kind("record.checkpointed"), Some(MarkerKind::Checkpoint));
        assert_eq!(marker_kind("code.run.recorded"), Some(MarkerKind::CodeRun));
        assert_eq!(marker_kind("member.key_break"), Some(MarkerKind::Key));
        assert_eq!(marker_kind("segment.edited"), None);
        assert_eq!(marker_kind("research.page_viewed"), None);
    }
}

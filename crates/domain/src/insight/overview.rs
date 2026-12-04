//! The overview an instructor sees first in review mode (and a student previews): the record,
//! the paper's health, AI use, hand-offs. Read from the record and the project's tables; every
//! item names the record it is about so the window can go to the spot.

use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use csm::{CitationStyle, DocumentStatus, FindingSeverity};

use super::{accessibility, has_table, origin_tally, AccessIssue, AiPassage};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PaperInfo {
    pub id: String,
    pub name: String,
    pub title: String,
    pub author: String,
    pub style: String,
    pub words: u32,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordPart {
    pub events: u64,
    pub fingerprint: String,
    pub intact: bool,
    /// The first altered event (its place in the log), if any.
    pub broken_at: Option<i64>,
    /// The project's tables agree with the record (`integrity::check`).
    pub data_agrees: bool,
    pub data_problems: Vec<String>,
    pub data_problem_count: u64,
    /// Papers last saved before saves recorded their text's fingerprint (not covered).
    pub papers_not_covered: u64,
    pub checkpoints: Vec<crate::integrity::Checkpoint>,
    /// Combinations of group copies checked, and the first problem in words.
    pub combinations_checked: u32,
    pub combination_problem: Option<String>,
    /// Members who continued under a new key no one could confirm (ADR-0069).
    pub key_breaks: Vec<csm::KeyBreakView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// The check's own key (`missing_page`, `never_cited`…, or a writing category).
    pub kind: String,
    pub problem: bool,
    pub message: String,
    pub record_id: Option<String>,
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
    /// For writing issues: where in the passage (UTF-16 code units).
    pub start: Option<u32>,
    pub end: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckSummary {
    /// `citations`, `writing`, `originality`, `accessibility`.
    pub check: String,
    /// False when the check has never been run (originality) or cannot run (no paper).
    pub ran: bool,
    pub open: u32,
    pub findings: Vec<Finding>,
    pub more: u32,
    /// A few counts in words the window shows (e.g. `units`, `fully_checked`, `matched_words`).
    pub figures: Vec<(String, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelUse {
    pub model: String,
    pub version: String,
    pub backend: String,
    pub sessions: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiPart {
    pub sessions: i64,
    pub exchanges: i64,
    pub models: Vec<ModelUse>,
    pub inference_ms: Option<i64>,
    pub tokens_in: Option<i64>,
    pub tokens_out: Option<i64>,
    pub suggestions_made: i64,
    pub accepted: i64,
    pub partly_accepted: i64,
    pub modified: i64,
    pub rejected: i64,
    pub undecided: i64,
    pub deleted_sessions: i64,
    /// Kinds of help (mode → sessions or proposals).
    pub help: Vec<(String, i64)>,
    pub passages: Vec<AiPassage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffItem {
    pub at: i64,
    pub from: String,
    pub to: String,
    pub note: String,
    pub events_before: u64,
    /// The signature verifies with the sender's key as the record holds it.
    pub signature_ok: bool,
    pub received: Vec<(String, i64)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyChangeItem {
    pub at: i64,
    pub name: String,
    /// `rotated` or `replaced`.
    pub kind: String,
    pub signed_by_old_key: bool,
    pub confirmed_by: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemberItem {
    pub name: String,
    pub fingerprint: String,
    pub role: String,
    pub departed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HandoffPart {
    pub group: bool,
    pub members: Vec<MemberItem>,
    pub handoffs: Vec<HandoffItem>,
    pub key_changes: Vec<KeyChangeItem>,
    /// Copies combined: (when, who it came from).
    pub combinations: Vec<(i64, String)>,
    /// Things still open, in words: a hand-off not received, a key not confirmed.
    pub unresolved: Vec<String>,
    pub key_breaks: Vec<csm::KeyBreakView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overview {
    pub papers: Vec<PaperInfo>,
    pub record: RecordPart,
    pub checks: Vec<CheckSummary>,
    pub ai: AiPart,
    pub handoffs: HandoffPart,
}

const FINDING_CAP: usize = 60;

pub fn papers(conn: &Connection) -> rusqlite::Result<Vec<PaperInfo>> {
    let mut out = Vec::new();
    if !has_table(conn, "documents") {
        return Ok(out);
    }
    for d in crate::documents::list(conn)? {
        if d.status != DocumentStatus::Active {
            continue;
        }
        if let Some(v) = crate::documents::get(conn, d.id)? {
            out.push(PaperInfo {
                id: d.id.to_string(),
                name: d.name.clone(),
                title: v.settings.title.clone(),
                author: v.settings.author.clone(),
                style: crate::stylechange::citation_style(v.settings.style)
                    .as_str()
                    .to_string(),
                words: d.words,
                revision: d.revision.0,
            });
        }
    }
    Ok(out)
}

pub fn record(conn: &Connection, project_id: &str) -> rusqlite::Result<RecordPart> {
    let chain = crate::audit::verify_chain(conn)?;
    let data = crate::integrity::check(conn, crate::migrations::PROJECT)?;
    let (combinations_checked, combination_problem) = match crate::merge::verify(conn, project_id) {
        Ok(n) => (n, None),
        Err(e) => (0, Some(e)),
    };
    Ok(RecordPart {
        events: chain.rows,
        fingerprint: chain.head,
        intact: chain.broken_at.is_none(),
        broken_at: chain.broken_at,
        data_agrees: data.agrees(),
        data_problems: data.problems.iter().take(5).map(|p| p.detail.clone()).collect(),
        data_problem_count: data.problem_count,
        papers_not_covered: data.papers_not_covered,
        checkpoints: crate::integrity::checkpoints(conn)?,
        combinations_checked,
        combination_problem,
        key_breaks: crate::roles::key_breaks(conn),
    })
}

fn style_of(conn: &Connection) -> CitationStyle {
    papers(conn)
        .ok()
        .and_then(|p| p.first().and_then(|p| CitationStyle::parse(&p.style)))
        .unwrap_or(CitationStyle::Apa7)
}

pub fn citations(conn: &Connection) -> rusqlite::Result<CheckSummary> {
    let c = crate::citecheck::check(conn, style_of(conn))?;
    let open = c.findings.len() as u32;
    let findings = c
        .findings
        .iter()
        .take(FINDING_CAP)
        .map(|f| Finding {
            kind: f.kind.clone(),
            problem: f.severity == FindingSeverity::Problem,
            message: f.message.clone(),
            record_id: f.record_id.clone(),
            document_id: f.record_id.clone().filter(|r| r.starts_with("doc_")),
            segment_id: None,
            start: None,
            end: None,
        })
        .collect();
    Ok(CheckSummary {
        check: "citations".into(),
        ran: true,
        open,
        more: open.saturating_sub(FINDING_CAP as u32),
        findings,
        figures: vec![
            ("units".into(), c.units.len() as u64),
            ("fully_checked".into(), u64::from(c.fully_checked)),
            ("waiting".into(), u64::from(c.waiting_for_you)),
        ],
    })
}

/// The writing check run now on the saved papers (Folio's own checker; nothing is recorded).
pub fn writing(conn: &Connection) -> rusqlite::Result<CheckSummary> {
    let mut findings = Vec::new();
    let mut open = 0u32;
    let mut ran = false;
    for p in papers(conn)? {
        let Ok(id) = p.id.parse() else { continue };
        if let Some((report, _, _)) = crate::writing::check_saved(conn, id)? {
            ran = true;
            open += report.issues.len() as u32;
            for i in report.issues {
                if findings.len() >= FINDING_CAP {
                    break;
                }
                findings.push(Finding {
                    kind: i.category.as_str().to_string(),
                    problem: false,
                    message: format!("{} — “{}”", i.message, i.flagged),
                    record_id: None,
                    document_id: Some(p.id.clone()),
                    segment_id: Some(i.segment_id),
                    start: Some(i.start),
                    end: Some(i.end),
                });
            }
        }
    }
    let shown = findings.len() as u32;
    Ok(CheckSummary {
        check: "writing".into(),
        ran,
        open,
        more: open.saturating_sub(shown),
        findings,
        figures: Vec::new(),
    })
}

/// The last originality check of each paper, as stored (never run here: it may need a model).
pub fn originality(conn: &Connection) -> rusqlite::Result<CheckSummary> {
    let mut findings = Vec::new();
    let mut ran = false;
    let mut open = 0u32;
    let (mut matched, mut words, mut stale) = (0u64, 0u64, 0u64);
    if has_table(conn, "originality_reports") {
        for p in papers(conn)? {
            if let Some(r) = crate::originality::report(conn, &p.id)? {
                ran = true;
                matched += u64::from(r.matched_words);
                words += u64::from(r.paper_words);
                stale += u64::from(r.stale);
                open += r.flags.len() as u32;
                for f in r.flags {
                    if findings.len() >= FINDING_CAP {
                        break;
                    }
                    findings.push(Finding {
                        kind: f.kind,
                        problem: true,
                        message: f.message,
                        record_id: f.record_id,
                        document_id: Some(p.id.clone()),
                        segment_id: f.segment_id,
                        start: None,
                        end: None,
                    });
                }
            }
        }
    }
    let shown = findings.len() as u32;
    Ok(CheckSummary {
        check: "originality".into(),
        ran,
        open,
        more: open.saturating_sub(shown),
        findings,
        figures: vec![
            ("matched_words".into(), matched),
            ("paper_words".into(), words),
            ("stale".into(), stale),
        ],
    })
}

pub fn access(conn: &Connection) -> rusqlite::Result<CheckSummary> {
    let mut issues: Vec<AccessIssue> = Vec::new();
    let mut ran = false;
    if has_table(conn, "documents") {
        for d in crate::documents::list(conn)? {
            if d.status != DocumentStatus::Active {
                continue;
            }
            if let Some(v) = crate::documents::get(conn, d.id)? {
                ran = true;
                issues.extend(accessibility(&d.id.to_string(), &v.settings.title, &v.body));
            }
        }
    }
    let open = issues.len() as u32;
    let findings: Vec<Finding> = issues
        .into_iter()
        .take(FINDING_CAP)
        .map(|i| Finding {
            kind: i.kind,
            problem: false,
            message: i.detail.unwrap_or_default(),
            record_id: None,
            document_id: Some(i.document_id),
            segment_id: i.segment_id,
            start: None,
            end: None,
        })
        .collect();
    let shown = findings.len() as u32;
    Ok(CheckSummary {
        check: "accessibility".into(),
        ran,
        open,
        more: open.saturating_sub(shown),
        findings,
        figures: Vec::new(),
    })
}

pub fn ai(conn: &Connection, passages: Vec<AiPassage>) -> rusqlite::Result<AiPart> {
    let f = crate::provreport::ai_facts(conn)?;
    Ok(AiPart {
        sessions: f.sessions,
        exchanges: f.exchanges,
        models: f
            .models
            .into_iter()
            .map(|(model, version, backend, sessions)| ModelUse {
                model,
                version,
                backend,
                sessions,
            })
            .collect(),
        inference_ms: f.inference_ms,
        tokens_in: f.tokens_in,
        tokens_out: f.tokens_out,
        suggestions_made: f.outcomes.made,
        accepted: f.outcomes.accepted,
        partly_accepted: f.outcomes.partly_accepted,
        modified: f.outcomes.modified,
        rejected: f.outcomes.rejected,
        undecided: f.outcomes.undecided,
        deleted_sessions: f.deleted_sessions,
        help: f.help.into_iter().collect(),
        passages,
    })
}

/// Hand-offs, keys and combinations, checked against the record.
pub fn handoffs(conn: &Connection, project_id: &str) -> rusqlite::Result<HandoffPart> {
    let mut part = HandoffPart {
        group: false,
        members: Vec::new(),
        handoffs: Vec::new(),
        key_changes: Vec::new(),
        combinations: Vec::new(),
        unresolved: Vec::new(),
        key_breaks: crate::roles::key_breaks(conn),
    };
    for b in &part.key_breaks {
        part.unresolved.push(format!("key_break:{}", b.name));
    }
    if !has_table(conn, "members") {
        return Ok(part);
    }
    let members = crate::people::members(conn, None).unwrap_or_default();
    part.group = members
        .iter()
        .filter(|m| !crate::roles::is_instructor(conn, &m.person_id.to_string()))
        .count()
        > 1;
    for m in &members {
        part.members.push(MemberItem {
            name: m.display_name.clone(),
            fingerprint: m.fingerprint.clone(),
            role: serde_json::to_value(m.role)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            departed: m.departed.is_some(),
        });
    }
    // Every signed hand-off in the record, its signature checked with the sender's key.
    let mut st = conn.prepare(
        "SELECT seq, payload, prev_hash FROM audit WHERE event_type = 'handoff.passed' ORDER BY seq",
    )?;
    let rows: Vec<(i64, String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let views = crate::people::handoffs(conn).unwrap_or_default();
    for (_, payload, prev_hash) in rows {
        let p: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        let s = |k: &str| p[k].as_str().unwrap_or("").to_string();
        let from = s("from_person");
        let key = crate::people::member_key_in_record(conn, &from).ok().flatten();
        let message = crate::people::handoff_message(
            project_id,
            &s("handoff_id"),
            &from,
            p["to_person"].as_str(),
            &s("to_name"),
            &s("note"),
            p["at"].as_i64().unwrap_or(0),
            &prev_hash,
            p["events_before"].as_u64().unwrap_or(0),
        );
        let signature_ok = key.is_some_and(|k| crate::people::signature_valid(&k, &message, &s("signature")))
            && p["prev_hash"].as_str() == Some(prev_hash.as_str());
        let view = views.iter().find(|v| v.id.to_string() == s("handoff_id"));
        let from_name = view.map(|v| v.from_name.clone()).unwrap_or_default();
        let received: Vec<(String, i64)> = view
            .map(|v| v.received.iter().map(|r| (r.name.clone(), r.at)).collect())
            .unwrap_or_default();
        part.handoffs.push(HandoffItem {
            at: p["at"].as_i64().unwrap_or(0),
            from: from_name,
            to: s("to_name"),
            note: s("note"),
            events_before: p["events_before"].as_u64().unwrap_or(0),
            signature_ok,
            received,
        });
    }
    for k in crate::group::key_changes(conn, None) {
        if k.confirmed_by.is_none() && !k.signed_by_old_key {
            part.unresolved.push(format!("key_unconfirmed:{}", k.name));
        }
        part.key_changes.push(KeyChangeItem {
            at: k.at,
            name: k.name,
            kind: serde_json::to_value(k.kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            signed_by_old_key: k.signed_by_old_key,
            confirmed_by: k.confirmed_by,
        });
    }
    let mut st =
        conn.prepare("SELECT at, payload FROM audit WHERE event_type = 'merge.recorded' ORDER BY seq")?;
    let rows: Vec<(i64, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (at, payload) in rows {
        let p: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        let from = members
            .iter()
            .find(|m| Some(m.person_id.to_string().as_str()) == p["from_person"].as_str())
            .map(|m| m.display_name.clone())
            .unwrap_or_default();
        part.combinations.push((at, from));
    }
    if part.handoffs.last().is_some_and(|h| h.received.is_empty()) {
        part.unresolved.push("last_handoff_not_received".into());
    }
    if part.handoffs.iter().any(|h| !h.signature_ok) {
        part.unresolved.push("handoff_signature".into());
    }
    Ok(part)
}

/// Everything the overview shows.
pub fn overview(conn: &Connection, project_id: &str) -> rusqlite::Result<Overview> {
    let tally = origin_tally(conn)?;
    Ok(Overview {
        papers: papers(conn)?,
        record: record(conn, project_id)?,
        checks: vec![
            citations(conn)?,
            writing(conn)?,
            originality(conn)?,
            access(conn)?,
        ],
        ai: ai(conn, tally.ai_passages)?,
        handoffs: handoffs(conn, project_id)?,
    })
}

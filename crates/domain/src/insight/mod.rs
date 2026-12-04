//! Insight for students and instructors (ADR-0071): statistics per person, the overview an
//! instructor sees first, and the class review over a folder of `.folio` files.
//!
//! Measurements, not verdicts. Every number is counted from recorded events and tables and
//! comes with the entries behind it; there is no authorship score and no single "AI %".
//! Unclassified text is shown as unclassified. Time with a project open is never counted: the
//! activity chart counts recorded actions per day. Everything here reads; nothing writes.

pub mod class;
pub mod origins;
pub mod overview;

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

use csm::{ChangeOrigin, Contributor, TimestampMs};

pub use origins::{AiPassage, HistoryRow, KnownTexts, Origin, OriginEntry, OriginTally};

const DAY: i64 = 86_400_000;
/// Drill-down lists are capped; the count of what was left out is given.
pub const ENTRY_CAP: usize = 300;

fn has_table(conn: &Connection, t: &str) -> bool {
    conn.query_row(
        "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [t],
        |_| Ok(()),
    )
    .optional()
    .ok()
    .flatten()
    .is_some()
}

/// A contributor as a key: the person id, `owner` or `folio`.
pub fn person_key(c: &Contributor) -> String {
    match c {
        Contributor::Person { person_id } => person_id.to_string(),
        Contributor::Owner => "owner".into(),
        Contributor::Folio => "folio".into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Statistics

/// Kinds of recorded activity on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActivityKind {
    Writing,
    Reading,
    Research,
    Ai,
    Comments,
    Code,
}

impl ActivityKind {
    pub const ALL: [ActivityKind; 6] = [
        ActivityKind::Writing,
        ActivityKind::Reading,
        ActivityKind::Research,
        ActivityKind::Ai,
        ActivityKind::Comments,
        ActivityKind::Code,
    ];
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.as_str() == s)
    }
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityKind::Writing => "writing",
            ActivityKind::Reading => "reading",
            ActivityKind::Research => "research",
            ActivityKind::Ai => "ai",
            ActivityKind::Comments => "comments",
            ActivityKind::Code => "code",
        }
    }
}

/// Which activity an event belongs to; `None` for housekeeping, work sessions, the group's own
/// bookkeeping and anything that is not one of the six.
pub fn activity_of(event_type: &str) -> Option<ActivityKind> {
    let head = event_type.split('.').next().unwrap_or("");
    Some(match head {
        "segment" | "writing" => ActivityKind::Writing,
        "document" if event_type != "document.exported" => ActivityKind::Writing,
        "research"
            if matches!(
                event_type,
                "research.sources_compared" | "research.source_set_aside" | "research.source_restored"
            ) =>
        {
            ActivityKind::Research
        }
        "research" | "highlight" => ActivityKind::Reading,
        "source" | "asset" | "capture" | "evidence" | "figure" | "claim" | "citation" | "learning" => {
            ActivityKind::Research
        }
        "ai" => ActivityKind::Ai,
        "comment" => ActivityKind::Comments,
        "code" | "proof" | "compute" => ActivityKind::Code,
        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OriginSlice {
    pub origin: Origin,
    pub chars: u64,
    pub entries: Vec<OriginEntry>,
    /// Entries left out of the list (it is capped).
    pub more: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActivityDay {
    /// Start of the day (UTC, ms).
    pub day: i64,
    pub kind: ActivityKind,
    pub events: u32,
}

/// A paste, a quotation from evidence, a copy within the papers, text brought in from another
/// copy, or a file imported into the sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PasteEvent {
    pub at: i64,
    /// `pasted`, `quoted`, `copied_within`, `combined`, `file_imported`.
    pub kind: String,
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
    pub revision: Option<u64>,
    /// For a file: its asset id; for a quotation: the evidence id.
    pub record_id: Option<String>,
    /// The file's name, the web address the browser gave with a paste, or nothing.
    pub label: Option<String>,
    /// Characters the change inserted (all its origins together).
    pub inserted: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ColourCount {
    pub colour: String,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadingMoment {
    pub at: i64,
    /// `opened`, `page_viewed`, `highlighted`, `noted`, `evidence_taken`.
    pub action: String,
    pub asset_id: Option<String>,
    pub source_id: Option<String>,
    pub record_id: Option<String>,
    pub label: String,
    pub page: Option<u32>,
    pub colour: Option<String>,
    pub evidence_kind: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReadingStats {
    /// Distinct sources (files) opened.
    pub sources_opened: u32,
    pub times_opened: u32,
    /// Distinct (file, page) pairs viewed.
    pub pages_viewed: u32,
    /// Highlights made (removed ones included in `highlights_removed`), by colour.
    pub highlights: Vec<ColourCount>,
    pub highlights_removed: u32,
    pub notes: u32,
    /// Evidence taken, by kind.
    pub evidence: Vec<ColourCount>,
    pub moments: Vec<ReadingMoment>,
    pub more: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PersonStats {
    /// The person id, `owner`, `folio`, or empty for text the record does not attribute.
    pub key: String,
    pub name: String,
    pub fingerprint: Option<String>,
    /// Final text of the active papers by origin (every origin listed, zeros included).
    pub origins: Vec<OriginSlice>,
    pub chars: u64,
    pub activity: Vec<ActivityDay>,
    pub pastes: Vec<PasteEvent>,
    pub pastes_more: u64,
    pub reading: ReadingStats,
}

/// A limitation of the figures, as a code the window words (with a number when there is one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub code: String,
    pub n: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Statistics {
    pub people: Vec<PersonStats>,
    /// More than one person in the record.
    pub group: bool,
    /// Characters of the final text (all people).
    pub total_chars: u64,
    pub ai_passages: Vec<AiPassage>,
    pub notes: Vec<Note>,
    /// Events in the record the figures were counted from.
    pub events: u64,
}

/// The passage history of every paper, in record order, with who recorded each change.
pub fn history_rows(conn: &Connection) -> rusqlite::Result<Vec<HistoryRow>> {
    if !has_table(conn, "segment_history") {
        return Ok(Vec::new());
    }
    let people = crate::people::record_people(conn).unwrap_or_default();
    let mut st = conn.prepare(
        "SELECT document_id, segment_id, revision, at, change, text, previous_text, related, origins
         FROM segment_history ORDER BY document_id, revision, rowid",
    )?;
    let rows = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, Option<String>>(6)?,
            r.get::<_, Option<String>>(7)?,
            r.get::<_, String>(8)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (doc, seg, rev, at, change, text, previous, related, origins) = row?;
        let person = people
            .get(&format!("{seg}@{rev}"))
            .map(person_key)
            .unwrap_or_default();
        out.push(HistoryRow {
            document_id: doc,
            segment_id: seg,
            revision: rev.max(0) as u64,
            at,
            change,
            text,
            previous,
            related,
            origins: serde_json::from_str::<Vec<ChangeOrigin>>(&origins).unwrap_or_default(),
            person,
        });
    }
    // Revisions in order across documents does not matter; within a document they must be.
    out.sort_by(|a, b| {
        a.document_id
            .cmp(&b.document_id)
            .then(a.revision.cmp(&b.revision))
    });
    Ok(out)
}

/// The texts of AI suggestions and evidence the record holds (to split a save with several
/// origins).
pub fn known_texts(conn: &Connection) -> rusqlite::Result<KnownTexts> {
    let mut k = KnownTexts::default();
    if has_table(conn, "ai_suggestions") {
        let mut st = conn.prepare("SELECT id, text, modified_text FROM ai_suggestions")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        for row in rows {
            let (id, t, m) = row?;
            k.suggestions.insert(id, (t, m));
        }
    }
    if has_table(conn, "evidence") {
        let mut st = conn.prepare("SELECT id, text FROM evidence")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, t) = row?;
            k.evidence.insert(id, t);
        }
    }
    Ok(k)
}

/// The passages of the active papers now: (document, segment, text).
pub fn final_passages(conn: &Connection) -> rusqlite::Result<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    if !has_table(conn, "documents") {
        return Ok(out);
    }
    for d in crate::documents::list(conn)? {
        if d.status != csm::DocumentStatus::Active {
            continue;
        }
        if let Some(v) = crate::documents::get(conn, d.id)? {
            for (seg, text) in crate::documents::text_segments(&v.body) {
                out.push((d.id.to_string(), seg, text));
            }
        }
    }
    Ok(out)
}

/// The origin tally of the active papers.
pub fn origin_tally(conn: &Connection) -> rusqlite::Result<OriginTally> {
    let rows = history_rows(conn)?;
    let finals = final_passages(conn)?;
    let known = known_texts(conn)?;
    Ok(origins::tally(&rows, &finals, &known))
}

fn label_maps(conn: &Connection) -> rusqlite::Result<(HashMap<String, String>, HashMap<String, String>)> {
    // asset → label, asset → source id
    let mut label: HashMap<String, String> = HashMap::new();
    let mut source: HashMap<String, String> = HashMap::new();
    if has_table(conn, "assets") {
        let mut st = conn.prepare("SELECT id, name FROM assets")?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, n) = row?;
            label.insert(id, n);
        }
    }
    if has_table(conn, "sources") {
        for s in crate::research::sources(conn)? {
            if let Some(a) = s.asset_id {
                source.entry(a.to_string()).or_insert_with(|| s.id.to_string());
                if let Some(t) = s.fields.title.clone().filter(|t| !t.trim().is_empty()) {
                    label.insert(a.to_string(), t);
                }
            }
        }
    }
    Ok((label, source))
}

/// Statistics per person, from the record.
pub fn statistics(conn: &Connection) -> rusqlite::Result<Statistics> {
    let tally = origin_tally(conn)?;
    let events = crate::people::attributed(conn, 0)?;
    let rows = history_rows(conn)?;
    let (labels, sources) = label_maps(conn)?;
    let removed_highlights: HashSet<String> = if has_table(conn, "highlights") {
        let mut st = conn.prepare("SELECT id FROM highlights WHERE removed_at IS NOT NULL")?;
        let r = st.query_map([], |r| r.get::<_, String>(0))?;
        r.collect::<rusqlite::Result<_>>()?
    } else {
        HashSet::new()
    };

    #[derive(Default)]
    struct Acc {
        activity: BTreeMap<(i64, ActivityKind), u32>,
        pastes: Vec<PasteEvent>,
        opened: HashSet<String>,
        times_opened: u32,
        pages: HashSet<(String, u32)>,
        highlights: BTreeMap<String, u32>,
        highlights_removed: u32,
        notes: u32,
        evidence: BTreeMap<String, u32>,
        moments: Vec<ReadingMoment>,
    }
    // Instructors review; they are never counted (ADR-0069).
    let instructors: HashSet<String> = crate::roles::instructors(conn).into_iter().collect();
    let mut acc: BTreeMap<String, Acc> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    let touch = |k: &str, order: &mut Vec<String>| {
        if !order.iter().any(|o| o == k) {
            order.push(k.to_string());
        }
    };
    for e in &events {
        if matches!(e.contributor, Contributor::Folio) {
            continue;
        }
        let key = person_key(&e.contributor);
        if instructors.contains(&key) {
            continue;
        }
        let Some(kind) = activity_of(&e.event_type) else {
            continue;
        };
        touch(&key, &mut order);
        let a = acc.entry(key).or_default();
        *a.activity.entry((e.at.div_euclid(DAY) * DAY, kind)).or_insert(0) += 1;
        let asset = e
            .payload
            .get("asset_id")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| e.record_id.clone().filter(|r| r.starts_with("ast_")));
        let moment = |action: &str| ReadingMoment {
            at: e.at,
            action: action.into(),
            asset_id: asset.clone(),
            source_id: asset.as_ref().and_then(|x| sources.get(x).cloned()),
            record_id: e.record_id.clone(),
            label: asset
                .as_ref()
                .and_then(|x| labels.get(x).cloned())
                .unwrap_or_default(),
            page: e.payload.get("page").and_then(Value::as_u64).map(|p| p as u32),
            colour: None,
            evidence_kind: None,
        };
        match e.event_type.as_str() {
            "research.source_opened" => {
                if let Some(x) = &asset {
                    a.opened.insert(x.clone());
                }
                a.times_opened += 1;
                a.moments.push(moment("opened"));
            }
            "research.page_viewed" => {
                if let (Some(x), Some(p)) = (&asset, e.payload.get("page").and_then(Value::as_u64)) {
                    if a.pages.insert((x.clone(), p as u32)) {
                        a.moments.push(moment("page_viewed"));
                    }
                }
            }
            "research.highlight_added" => {
                let colour = e.payload["colour"].as_str().unwrap_or("gold").to_string();
                if e.record_id
                    .as_ref()
                    .is_some_and(|r| removed_highlights.contains(r))
                {
                    a.highlights_removed += 1;
                } else {
                    *a.highlights.entry(colour.clone()).or_insert(0) += 1;
                }
                let mut m = moment("highlighted");
                m.colour = Some(colour);
                a.moments.push(m);
            }
            "research.note_added" => {
                a.notes += 1;
                a.moments.push(moment("noted"));
            }
            "evidence.captured" | "evidence.accepted" => {
                let kind = e.payload["kind"].as_str().unwrap_or("quote").to_string();
                *a.evidence.entry(kind.clone()).or_insert(0) += 1;
                let mut m = moment("evidence_taken");
                m.source_id = e.payload["source_id"]
                    .as_str()
                    .map(str::to_string)
                    .or(m.source_id);
                if m.label.is_empty() {
                    m.label = e.payload["text"]
                        .as_str()
                        .unwrap_or("")
                        .chars()
                        .take(80)
                        .collect();
                }
                m.evidence_kind = Some(kind);
                a.moments.push(m);
            }
            "asset.imported" => {
                a.pastes.push(PasteEvent {
                    at: e.at,
                    kind: "file_imported".into(),
                    document_id: None,
                    segment_id: None,
                    revision: None,
                    record_id: e.record_id.clone(),
                    label: e
                        .record_id
                        .as_ref()
                        .and_then(|x| labels.get(x).cloned())
                        .or_else(|| {
                            e.payload["name"]
                                .as_str()
                                .or_else(|| e.payload["asset"]["name"].as_str())
                                .map(str::to_string)
                        }),
                    inserted: 0,
                });
            }
            _ => {}
        }
    }
    // Pastes, quotations, copies and combined passages, from the passage history.
    for r in &rows {
        if !matches!(r.change.as_str(), "created" | "edited" | "split") {
            continue;
        }
        let old: Vec<char> = r.previous.clone().unwrap_or_default().chars().collect();
        let new: Vec<char> = r.text.chars().collect();
        let inserted = origins::char_diff(&old, &new)
            .iter()
            .filter(|k| k.is_none())
            .count() as u64;
        for o in &r.origins {
            let (kind, record, label) = match o {
                ChangeOrigin::PastedExternal { url, source_id } => ("pasted", source_id.clone(), url.clone()),
                ChangeOrigin::PastedInternal {
                    from: csm::InternalPasteSource::Evidence,
                    ref_id,
                } => ("quoted", ref_id.clone(), None),
                ChangeOrigin::PastedInternal { ref_id, .. } => ("copied_within", ref_id.clone(), None),
                ChangeOrigin::Combined {
                    side: csm::CombinedSide::Theirs,
                    merge_id,
                    ..
                } => ("combined", Some(merge_id.clone()), None),
                _ => continue,
            };
            touch(&r.person, &mut order);
            acc.entry(r.person.clone()).or_default().pastes.push(PasteEvent {
                at: r.at,
                kind: kind.into(),
                document_id: Some(r.document_id.clone()),
                segment_id: Some(r.segment_id.clone()),
                revision: Some(r.revision),
                record_id: record,
                label,
                inserted,
            });
        }
    }
    for (p, _, _) in &tally.counts {
        touch(p, &mut order);
    }
    // People in the record's order of members first.
    let mut members: Vec<String> = Vec::new();
    if has_table(conn, "members") {
        let mut st =
            conn.prepare("SELECT person_id FROM members ORDER BY role = 'member', joined_at, person_id")?;
        let r = st.query_map([], |r| r.get::<_, String>(0))?;
        members = r.collect::<rusqlite::Result<_>>()?;
    }
    order.sort_by_key(|k| {
        (
            k.is_empty(),
            members.iter().position(|m| m == k).unwrap_or(usize::MAX),
        )
    });
    let mut people = Vec::new();
    for key in order.into_iter().filter(|k| !instructors.contains(k)) {
        let (name, fingerprint) = if key.is_empty() {
            (String::new(), None)
        } else {
            let c = match key.as_str() {
                "owner" => Contributor::Owner,
                "folio" => Contributor::Folio,
                k => match k.parse() {
                    Ok(person_id) => Contributor::Person { person_id },
                    Err(_) => Contributor::Owner,
                },
            };
            if matches!(c, Contributor::Owner) {
                (String::new(), None)
            } else {
                crate::people::name_of(conn, &c)
            }
        };
        let a = acc.remove(&key).unwrap_or_default();
        let mut slices = Vec::new();
        let mut chars = 0;
        for o in Origin::ALL {
            let n: u64 = tally
                .counts
                .iter()
                .filter(|c| c.0 == key && c.1 == o)
                .map(|c| c.2)
                .sum();
            chars += n;
            let all: Vec<&OriginEntry> = tally
                .entries
                .iter()
                .filter(|e| e.person == key && e.origin == o)
                .collect();
            slices.push(OriginSlice {
                origin: o,
                chars: n,
                more: all.len().saturating_sub(ENTRY_CAP) as u64,
                entries: all.into_iter().take(ENTRY_CAP).cloned().collect(),
            });
        }
        let mut pastes = a.pastes;
        pastes.sort_by_key(|p| p.at);
        let pastes_more = pastes.len().saturating_sub(ENTRY_CAP * 2) as u64;
        pastes.truncate(ENTRY_CAP * 2);
        let mut moments = a.moments;
        moments.sort_by_key(|m| m.at);
        let more = moments.len().saturating_sub(ENTRY_CAP * 2) as u64;
        if moments.len() > ENTRY_CAP * 2 {
            moments.drain(..moments.len() - ENTRY_CAP * 2);
        }
        let reading = ReadingStats {
            sources_opened: a.opened.len() as u32,
            times_opened: a.times_opened,
            pages_viewed: a.pages.len() as u32,
            highlights: a
                .highlights
                .into_iter()
                .map(|(colour, count)| ColourCount { colour, count })
                .collect(),
            highlights_removed: a.highlights_removed,
            notes: a.notes,
            evidence: a
                .evidence
                .into_iter()
                .map(|(colour, count)| ColourCount { colour, count })
                .collect(),
            moments,
            more,
        };
        let empty = chars == 0 && a.activity.is_empty() && pastes.is_empty();
        if empty && key.is_empty() {
            continue;
        }
        people.push(PersonStats {
            key,
            name,
            fingerprint,
            origins: slices,
            chars,
            activity: a
                .activity
                .into_iter()
                .map(|((day, kind), events)| ActivityDay { day, kind, events })
                .collect(),
            pastes,
            pastes_more,
            reading,
        });
    }
    let mut notes = Vec::new();
    if tally.unexplained > 0 {
        notes.push(Note {
            code: "unexplained".into(),
            n: tally.unexplained,
        });
    }
    let paused: u64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'recording.paused'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if paused > 0 {
        notes.push(Note {
            code: "paused".into(),
            n: paused,
        });
    }
    let mixed: u64 = tally
        .counts
        .iter()
        .filter(|c| c.1 == Origin::Mixed)
        .map(|c| c.2)
        .sum();
    if mixed > 0 {
        notes.push(Note {
            code: "mixed".into(),
            n: mixed,
        });
    }
    if has_table(conn, "ai_sessions") {
        let deleted: u64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE event_type = 'ai.session.deleted'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if deleted > 0 {
            notes.push(Note {
                code: "ai_deleted".into(),
                n: deleted,
            });
        }
    }
    let real_people = people
        .iter()
        .filter(|p| !p.key.is_empty() && p.key != "folio")
        .count();
    Ok(Statistics {
        group: real_people > 1,
        total_chars: tally.total,
        ai_passages: tally.ai_passages,
        notes,
        events: events.len() as u64,
        people,
    })
}

/// One recorded event, for a drill-down list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordEntry {
    /// The event's place in the record (1 = first).
    pub n: u64,
    pub at: TimestampMs,
    pub event_type: String,
    pub record_id: Option<String>,
    /// For a passage change: its paper and passage (to go to the spot).
    pub document_id: Option<String>,
    pub segment_id: Option<String>,
    pub asset_id: Option<String>,
}

/// The events behind one cell of the activity chart: one person (`key`), one kind, and one day
/// (start, ms) or all days.
pub fn activity_entries(
    conn: &Connection,
    key: &str,
    kind: ActivityKind,
    day: Option<i64>,
) -> rusqlite::Result<(Vec<RecordEntry>, u64)> {
    let mut out = Vec::new();
    let mut more = 0u64;
    for (n, e) in crate::people::attributed(conn, 0)?.into_iter().enumerate() {
        if person_key(&e.contributor) != key || activity_of(&e.event_type) != Some(kind) {
            continue;
        }
        if day.is_some_and(|d| e.at.div_euclid(DAY) * DAY != d) {
            continue;
        }
        if out.len() >= ENTRY_CAP * 2 {
            more += 1;
            continue;
        }
        let s = |k: &str| e.payload.get(k).and_then(Value::as_str).map(str::to_string);
        out.push(RecordEntry {
            n: n as u64 + 1,
            at: e.at,
            event_type: e.event_type.clone(),
            record_id: e.record_id.clone(),
            document_id: s("document_id"),
            segment_id: s("segment_id"),
            asset_id: s("asset_id").or_else(|| e.record_id.clone().filter(|r| r.starts_with("ast_"))),
        });
    }
    Ok((out, more))
}

// ---------------------------------------------------------------------------------------------
// Accessibility of the paper (deterministic)

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccessIssue {
    /// `picture_without_alt`, `heading_skips_level`, `empty_heading`, `table_without_header`,
    /// `no_title`.
    pub kind: String,
    pub document_id: String,
    pub segment_id: Option<String>,
    /// The heading levels for a skip (from, to).
    pub detail: Option<String>,
}

/// What a screen reader would miss in a paper: pictures without a description, heading levels
/// skipped, empty headings, tables without a header row, no title.
pub fn accessibility(document_id: &str, settings_title: &str, body: &Value) -> Vec<AccessIssue> {
    let mut out = Vec::new();
    let issue = |kind: &str, seg: Option<&str>, detail: Option<String>| AccessIssue {
        kind: kind.into(),
        document_id: document_id.into(),
        segment_id: seg.map(str::to_string),
        detail,
    };
    let mut last_level = 0u64;
    let mut headings = 0;
    fn walk(n: &Value, f: &mut dyn FnMut(&Value)) {
        f(n);
        if let Some(c) = n.get("content").and_then(Value::as_array) {
            for k in c {
                walk(k, f);
            }
        }
    }
    walk(body, &mut |n| {
        let ty = n.get("type").and_then(Value::as_str).unwrap_or("");
        let seg = n.pointer("/attrs/segmentId").and_then(Value::as_str);
        match ty {
            "image" => {
                let alt = n.pointer("/attrs/alt").and_then(Value::as_str).unwrap_or("");
                if alt.trim().is_empty() {
                    out.push(issue("picture_without_alt", seg, None));
                }
            }
            "heading" => {
                headings += 1;
                let level = n.pointer("/attrs/level").and_then(Value::as_u64).unwrap_or(1);
                if level > last_level + 1 {
                    out.push(issue(
                        "heading_skips_level",
                        seg,
                        Some(format!("{last_level}→{level}")),
                    ));
                }
                last_level = level;
                if crate::documents::plain_text(n).trim().is_empty() {
                    out.push(issue("empty_heading", seg, None));
                }
            }
            "table" => {
                let first = n.pointer("/content/0/content").and_then(Value::as_array);
                let header = first.is_some_and(|cells| {
                    !cells.is_empty() && cells.iter().all(|c| c["type"] == "tableHeader")
                });
                if !header {
                    out.push(issue("table_without_header", seg, None));
                }
            }
            _ => {}
        }
    });
    if settings_title.trim().is_empty() && headings == 0 {
        out.push(issue("no_title", None, None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn activity_kinds_leave_out_time_and_housekeeping() {
        assert_eq!(activity_of("segment.edited"), Some(ActivityKind::Writing));
        assert_eq!(activity_of("research.page_viewed"), Some(ActivityKind::Reading));
        assert_eq!(activity_of("evidence.captured"), Some(ActivityKind::Research));
        assert_eq!(activity_of("ai.session.started"), Some(ActivityKind::Ai));
        assert_eq!(activity_of("comment.added"), Some(ActivityKind::Comments));
        assert_eq!(activity_of("code.run.recorded"), Some(ActivityKind::Code));
        // Work sessions and heartbeats are time, not work done: never on the chart.
        assert_eq!(activity_of("work.session_started"), None);
        assert_eq!(activity_of("document.exported"), None);
        assert_eq!(activity_of("record.checkpointed"), None);
    }

    #[test]
    fn accessibility_finds_what_a_screen_reader_would_miss() {
        let body = json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "segmentId": "s1", "level": 1 }, "content": [{ "type": "text", "text": "Title" }] },
            { "type": "heading", "attrs": { "segmentId": "s2", "level": 3 }, "content": [{ "type": "text", "text": "Deep" }] },
            { "type": "image", "attrs": { "segmentId": "s3", "assetId": "ast_x", "alt": "" } },
            { "type": "table", "attrs": { "segmentId": "s4" }, "content": [
                { "type": "tableRow", "content": [{ "type": "tableCell", "content": [] }] }
            ] }
        ]});
        let kinds: Vec<String> = accessibility("doc", "", &body)
            .into_iter()
            .map(|i| i.kind)
            .collect();
        assert_eq!(
            kinds,
            vec![
                "heading_skips_level",
                "picture_without_alt",
                "table_without_header"
            ]
        );
        let empty = json!({ "type": "doc", "content": [] });
        assert_eq!(accessibility("doc", "", &empty)[0].kind, "no_title");
        assert!(accessibility("doc", "A title", &empty).is_empty());
    }
}

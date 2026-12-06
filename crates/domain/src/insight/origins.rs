//! Final text by origin, at the level of characters (ADR-0071).
//!
//! The record keeps every change to every passage (`segment_history`: created, edited, moved,
//! split, merged, deleted, with the old and new text and the origins the editor declared). This
//! replays that history character by character: each character of the final paper carries the
//! change that put it there (who, when, declared how). Nothing is guessed:
//!
//! * a change whose origin was not reported gives **unclassified** characters;
//! * a change that declared several origins (typed and pasted in one save) is split only where
//!   the record holds the exact text of one of them (the AI suggestion, the evidence quoted, the
//!   thesaurus word); what is left is **several origins in one save**, never apportioned;
//! * characters the history does not explain (an old project, an edit outside Folio) are
//!   unclassified and counted in a note.
//!
//! Text that moves (a paragraph split in two, two joined, a passage restored) keeps the origin
//! it had. AI text the student later changed in part is "AI-assisted, then revised"; AI text
//! still exactly as inserted is "AI-suggested and accepted".

use std::collections::{HashMap, HashSet};

use csm::{ChangeOrigin, CombinedSide, InternalPasteSource};
use serde::Serialize;

/// Where a character of the final paper came from, as the record shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Typed in Folio's editor.
    Typed,
    /// Pasted from outside Folio.
    Pasted,
    /// Brought in from another copy of a group project (combining copies), or a picture file
    /// imported from the computer (ADR-0074).
    Imported,
    /// Pasted from the project's evidence (a quotation or passage from a source).
    Quoted,
    /// An AI suggestion the student accepted, still exactly as inserted.
    AiAccepted,
    /// An AI suggestion the student changed before or after inserting it (the AI part kept).
    AiRevised,
    /// A writing-check fix or a thesaurus word the student chose (Folio's own tools, not AI).
    FolioTool,
    /// Copied from another place in a paper of this project.
    CopiedWithin,
    /// Brought back from an earlier version, where the earlier origin is not in the record.
    Restored,
    /// Declared with several origins in one save; not split further.
    Mixed,
    /// No origin reported, or not explained by the history.
    Unclassified,
}

impl Origin {
    pub const ALL: [Origin; 11] = [
        Origin::Typed,
        Origin::Pasted,
        Origin::Imported,
        Origin::Quoted,
        Origin::AiAccepted,
        Origin::AiRevised,
        Origin::FolioTool,
        Origin::CopiedWithin,
        Origin::Restored,
        Origin::Mixed,
        Origin::Unclassified,
    ];
    pub fn as_str(self) -> &'static str {
        match self {
            Origin::Typed => "typed",
            Origin::Pasted => "pasted",
            Origin::Imported => "imported",
            Origin::Quoted => "quoted",
            Origin::AiAccepted => "ai_accepted",
            Origin::AiRevised => "ai_revised",
            Origin::FolioTool => "folio_tool",
            Origin::CopiedWithin => "copied_within",
            Origin::Restored => "restored",
            Origin::Mixed => "mixed",
            Origin::Unclassified => "unclassified",
        }
    }
    fn is_ai(self) -> bool {
        matches!(self, Origin::AiAccepted | Origin::AiRevised)
    }
}

/// One row of a paper's passage history, as the record holds it.
#[derive(Debug, Clone)]
pub struct HistoryRow {
    pub document_id: String,
    pub segment_id: String,
    pub revision: u64,
    pub at: i64,
    /// `created`, `edited`, `moved`, `split`, `merged`, `deleted`.
    pub change: String,
    pub text: String,
    pub previous: Option<String>,
    pub related: Option<String>,
    pub origins: Vec<ChangeOrigin>,
    /// Who recorded it (a person id, `owner`, or empty when the record does not say).
    pub person: String,
}

/// Texts the record holds for some origins, used to split a save that declared several.
#[derive(Debug, Clone, Default)]
pub struct KnownTexts {
    /// AI suggestion id → (text as suggested, text as the student modified it before inserting).
    pub suggestions: HashMap<String, (Option<String>, Option<String>)>,
    /// Evidence id → its text.
    pub evidence: HashMap<String, String>,
}

/// One change's surviving characters: the drill-down behind a chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OriginEntry {
    pub document_id: String,
    pub segment_id: String,
    /// 0 when the characters are not explained by the history.
    pub revision: u64,
    pub at: Option<i64>,
    pub person: String,
    pub origin: Origin,
    /// Characters of the final paper from this change with this origin.
    pub chars: u64,
    /// The words of the final paper they are in (the first 120 characters of the run).
    pub sample: String,
}

/// An AI insertion and what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiPassage {
    pub document_id: String,
    pub segment_id: String,
    pub revision: u64,
    pub at: i64,
    pub person: String,
    pub suggestion_id: Option<String>,
    /// Characters the insertion put in the paper.
    pub inserted: u64,
    /// Of those, still in the final paper.
    pub kept: u64,
    /// `kept` (all still there, unchanged), `changed` (part kept, part changed or removed),
    /// `removed` (none left).
    pub outcome: String,
}

/// The final text of the active papers by origin and person.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OriginTally {
    /// (person, origin) → characters.
    pub counts: Vec<(String, Origin, u64)>,
    /// Every change with surviving characters, by person and origin.
    pub entries: Vec<OriginEntry>,
    pub ai_passages: Vec<AiPassage>,
    /// Characters of the final paper the history does not explain.
    pub unexplained: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Mark {
    origin: Origin,
    /// Index into the change table.
    change: u32,
}

/// What became of every character of one change.
struct ChangeInfo {
    row: usize,
    ai_inserted: u64,
    /// The student changed the suggestion before inserting it.
    ai_modified: bool,
    suggestion: Option<String>,
}

/// Which characters of `new` are kept from `old` (by index), the rest inserted. Words first (a
/// longest common subsequence of words and the characters between them), then characters inside
/// the stretches that differ, so "the black cat" against "the cat" inserts "black ", not "blak c".
/// Bounded: past the bound a stretch is replaced whole, which only loses precision, never invents
/// an origin.
pub fn char_diff(old: &[char], new: &[char]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = vec![None; new.len()];
    let a = tokens(old);
    let b = tokens(new);
    let ta: Vec<&[char]> = a.iter().map(|&(s, e)| &old[s..e]).collect();
    let tb: Vec<&[char]> = b.iter().map(|&(s, e)| &new[s..e]).collect();
    let pairs = lcs_pairs(&ta, &tb);
    // Matched tokens keep their characters; the gaps between them are diffed by character.
    let (mut pa, mut pb) = (0usize, 0usize);
    let mut gaps: Vec<(usize, usize, usize, usize)> = Vec::new();
    for &(i, j) in &pairs {
        gaps.push((
            a.get(pa).map_or(old.len(), |t| t.0),
            a[i].0,
            b.get(pb).map_or(new.len(), |t| t.0),
            b[j].0,
        ));
        for k in 0..(a[i].1 - a[i].0) {
            out[b[j].0 + k] = Some(a[i].0 + k);
        }
        pa = i + 1;
        pb = j + 1;
    }
    gaps.push((
        a.get(pa).map_or(old.len(), |t| t.0),
        old.len(),
        b.get(pb).map_or(new.len(), |t| t.0),
        new.len(),
    ));
    for (os, oe, ns, ne) in gaps {
        if oe > os && ne > ns {
            for (i, j) in lcs_pairs(&old[os..oe], &new[ns..ne]) {
                out[ns + j] = Some(os + i);
            }
        }
    }
    out
}

/// Runs of letters and digits, and every other character on its own.
fn tokens(s: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let st = i;
        if s[i].is_alphanumeric() {
            while i < s.len() && s[i].is_alphanumeric() {
                i += 1;
            }
        } else {
            i += 1;
        }
        out.push((st, i));
    }
    out
}

/// Matched index pairs of a longest common subsequence (common prefix and suffix first; the
/// middle by table when small enough, else left unmatched).
fn lcs_pairs<T: PartialEq>(a: &[T], b: &[T]) -> Vec<(usize, usize)> {
    let mut head = Vec::new();
    let mut p = 0;
    while p < a.len() && p < b.len() && a[p] == b[p] {
        head.push((p, p));
        p += 1;
    }
    let mut s = 0;
    while s < a.len() - p && s < b.len() - p && a[a.len() - 1 - s] == b[b.len() - 1 - s] {
        s += 1;
    }
    let (ma, mb) = (&a[p..a.len() - s], &b[p..b.len() - s]);
    let (n, m) = (ma.len(), mb.len());
    if n > 0 && m > 0 && n.saturating_mul(m) <= 4_000_000 {
        let w = m + 1;
        let mut t = vec![0u32; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * w + j] = if ma[i] == mb[j] {
                    t[(i + 1) * w + j + 1] + 1
                } else {
                    t[(i + 1) * w + j].max(t[i * w + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if ma[i] == mb[j] {
                head.push((p + i, p + j));
                i += 1;
                j += 1;
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    for k in (0..s).rev() {
        head.push((a.len() - 1 - k, b.len() - 1 - k));
    }
    head
}

/// The category one declared origin gives.
fn category(o: &ChangeOrigin) -> Origin {
    match o {
        ChangeOrigin::Typed => Origin::Typed,
        ChangeOrigin::PastedExternal { .. } => Origin::Pasted,
        ChangeOrigin::PastedInternal {
            from: InternalPasteSource::Evidence,
            ..
        } => Origin::Quoted,
        ChangeOrigin::PastedInternal {
            from: InternalPasteSource::Document,
            ..
        } => Origin::CopiedWithin,
        ChangeOrigin::AiInserted { .. } => Origin::AiAccepted,
        // A run's output is produced by the student's own code, run by Folio (not AI).
        ChangeOrigin::WritingCheck { .. }
        | ChangeOrigin::Thesaurus { .. }
        | ChangeOrigin::RunOutput { .. } => Origin::FolioTool,
        ChangeOrigin::Restored { .. } => Origin::Restored,
        ChangeOrigin::Combined { side, .. } => match side {
            CombinedSide::Edited => Origin::Typed,
            CombinedSide::Ours | CombinedSide::Theirs => Origin::Imported,
        },
        // A picture file brought in from the student's computer (only pictures carry it).
        ChangeOrigin::Imported { .. } => Origin::Imported,
    }
}

/// The origins that say something about the words: a draft-journal restore lists the typing it
/// brought back beside itself; the typing is what the words are.
fn effective(origins: &[ChangeOrigin]) -> Vec<&ChangeOrigin> {
    let others = origins.iter().any(|o| {
        !matches!(
            o,
            ChangeOrigin::Restored {
                draft_at: Some(_),
                ..
            }
        )
    });
    origins
        .iter()
        .filter(|o| {
            !(others
                && matches!(
                    o,
                    ChangeOrigin::Restored {
                        draft_at: Some(_),
                        ..
                    }
                ))
        })
        .collect()
}

fn find_free(hay: &[char], free: &[bool], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len())
        .find(|&s| hay[s..s + needle.len()] == *needle && free[s..s + needle.len()].iter().all(|f| *f))
}

fn find(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Label the characters of one inserted run (`run`) from the change's declared origins. Known
/// texts are found first; the rest gets the one remaining category, or `Mixed`.
fn label_run(run: &[char], origins: &[ChangeOrigin], known: &KnownTexts) -> Vec<Origin> {
    let os = effective(origins);
    if os.is_empty() {
        return vec![Origin::Unclassified; run.len()];
    }
    let cats: HashSet<Origin> = os.iter().map(|o| category(o)).collect();
    if cats.len() == 1 {
        let only = *cats.iter().next().unwrap_or(&Origin::Unclassified);
        // A suggestion inserted as the student modified it is AI-assisted, then revised.
        if only == Origin::AiAccepted {
            for o in &os {
                if let ChangeOrigin::AiInserted { suggestion_id } = o {
                    if let Some((text, modified)) = known.suggestions.get(suggestion_id) {
                        let s: String = run.iter().collect();
                        let differs = text
                            .as_deref()
                            .is_some_and(|t| !t.is_empty() && !s.contains(t.trim()));
                        let as_modified = modified
                            .as_deref()
                            .is_some_and(|m| !m.is_empty() && s.contains(m.trim()));
                        if as_modified && differs {
                            return vec![Origin::AiRevised; run.len()];
                        }
                    }
                }
            }
        }
        return vec![only; run.len()];
    }
    let mut out: Vec<Option<Origin>> = vec![None; run.len()];
    let mut free = vec![true; run.len()];
    let mut carved: HashSet<usize> = HashSet::new();
    for (k, o) in os.iter().enumerate() {
        let candidates: Vec<(String, Origin)> = match o {
            ChangeOrigin::AiInserted { suggestion_id } => match known.suggestions.get(suggestion_id) {
                Some((t, m)) => {
                    let mut v = Vec::new();
                    if let Some(t) = t {
                        v.push((t.trim().to_string(), Origin::AiAccepted));
                    }
                    if let Some(m) = m {
                        v.push((m.trim().to_string(), Origin::AiRevised));
                    }
                    v
                }
                None => Vec::new(),
            },
            ChangeOrigin::PastedInternal {
                from: InternalPasteSource::Evidence,
                ref_id: Some(id),
            } => known
                .evidence
                .get(id)
                .map(|t| vec![(t.trim().to_string(), Origin::Quoted)])
                .unwrap_or_default(),
            ChangeOrigin::Thesaurus { replacement, .. } => vec![(replacement.clone(), Origin::FolioTool)],
            _ => Vec::new(),
        };
        for (text, cat) in candidates {
            let needle: Vec<char> = text.chars().collect();
            if let Some(s) = find_free(run, &free, &needle) {
                for i in s..s + needle.len() {
                    out[i] = Some(cat);
                    free[i] = false;
                }
                carved.insert(k);
                break;
            }
        }
    }
    let rest: HashSet<Origin> = os
        .iter()
        .enumerate()
        .filter(|(k, _)| !carved.contains(k))
        .map(|(_, o)| category(o))
        .collect();
    let fill = if rest.len() == 1 {
        *rest.iter().next().unwrap_or(&Origin::Mixed)
    } else {
        Origin::Mixed
    };
    out.into_iter().map(|o| o.unwrap_or(fill)).collect()
}

/// Runs of consecutive inserted positions.
fn runs(kept: &[Option<usize>]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < kept.len() {
        if kept[i].is_none() {
            let s = i;
            while i < kept.len() && kept[i].is_none() {
                i += 1;
            }
            out.push((s, i));
        } else {
            i += 1;
        }
    }
    out
}

struct SegState {
    text: Vec<char>,
    marks: Vec<Mark>,
}

/// Replay the history of every paper. `rows` in record order (revision, then insertion order);
/// `finals` the active papers' passages now: (document id, segment id, text).
pub fn tally(rows: &[HistoryRow], finals: &[(String, String, String)], known: &KnownTexts) -> OriginTally {
    let mut changes: Vec<ChangeInfo> = Vec::new();
    // (document, segment) → state; removed segments are kept aside for a later restore.
    let mut state: HashMap<(String, String), SegState> = HashMap::new();
    let mut gone: HashMap<(String, String), SegState> = HashMap::new();
    // Earlier states of a segment (last few), for restores of an edit.
    let mut past: HashMap<(String, String), Vec<SegState>> = HashMap::new();
    let mut revised: HashSet<u32> = HashSet::new();

    let mut i = 0;
    while i < rows.len() {
        let doc = rows[i].document_id.clone();
        let rev = rows[i].revision;
        let mut j = i;
        while j < rows.len() && rows[j].document_id == doc && rows[j].revision == rev {
            j += 1;
        }
        let group = &rows[i..j];
        // Donors: the state before this revision of segments it merges, deletes or splits.
        let mut donors: HashMap<String, SegState> = HashMap::new();
        for r in group {
            let need: Vec<&str> = match r.change.as_str() {
                "merged" | "deleted" => vec![r.segment_id.as_str()],
                "split" => r.related.iter().map(String::as_str).collect(),
                _ => Vec::new(),
            };
            for s in need {
                if let Some(st) = state.get(&(doc.clone(), s.to_string())) {
                    donors.insert(
                        s.to_string(),
                        SegState {
                            text: st.text.clone(),
                            marks: st.marks.clone(),
                        },
                    );
                }
            }
        }
        // Text that leaves a segment by a split is moved, not revised.
        let split_texts: Vec<(String, Vec<char>)> = group
            .iter()
            .filter(|r| r.change == "split")
            .filter_map(|r| r.related.clone().map(|rel| (rel, r.text.chars().collect())))
            .collect();
        for (k, r) in group.iter().enumerate() {
            let key = (doc.clone(), r.segment_id.clone());
            let idx = changes.len() as u32;
            changes.push(ChangeInfo {
                row: i + k,
                ai_inserted: 0,
                ai_modified: false,
                suggestion: r.origins.iter().find_map(|o| match o {
                    ChangeOrigin::AiInserted { suggestion_id } => Some(suggestion_id.clone()),
                    _ => None,
                }),
            });
            match r.change.as_str() {
                "created" | "edited" | "split" => {
                    let new: Vec<char> = r.text.chars().collect();
                    let (old_text, old_marks) = match (r.change.as_str(), state.get(&key)) {
                        ("edited", Some(st)) => (st.text.clone(), st.marks.clone()),
                        // An edit of a passage the replay has not seen: start from the old text
                        // the record holds, unexplained.
                        ("edited", None) => {
                            let t: Vec<char> = r.previous.clone().unwrap_or_default().chars().collect();
                            let m = vec![
                                Mark {
                                    origin: Origin::Unclassified,
                                    change: u32::MAX
                                };
                                t.len()
                            ];
                            (t, m)
                        }
                        _ => (Vec::new(), Vec::new()),
                    };
                    let kept = char_diff(&old_text, &new);
                    // Deleted characters of an AI insertion: that insertion was revised (unless
                    // the text only moved to a new passage by a split).
                    if r.change == "edited" {
                        let used: HashSet<usize> = kept.iter().flatten().copied().collect();
                        let removed: Vec<usize> = (0..old_text.len()).filter(|p| !used.contains(p)).collect();
                        if !removed.is_empty() {
                            let removed_text: String = removed.iter().map(|&p| old_text[p]).collect();
                            let moved = split_texts.iter().any(|(rel, t)| {
                                *rel == r.segment_id
                                    && removed_text.trim() == t.iter().collect::<String>().trim()
                            });
                            if !moved {
                                for p in removed {
                                    if old_marks[p].origin.is_ai() {
                                        revised.insert(old_marks[p].change);
                                    }
                                }
                            }
                        }
                    }
                    let mut marks: Vec<Mark> = kept
                        .iter()
                        .map(|k| match k {
                            Some(p) => old_marks[*p],
                            None => Mark {
                                origin: Origin::Unclassified,
                                change: idx,
                            },
                        })
                        .collect();
                    // The donors for inserted runs, in order of preference.
                    let mut pool: Vec<&SegState> = Vec::new();
                    if let Some(rel) = &r.related {
                        if let Some(d) = donors.get(rel) {
                            pool.push(d);
                        }
                    }
                    for g in group {
                        if (g.change == "merged" && g.related.as_deref() == Some(r.segment_id.as_str()))
                            || g.change == "deleted"
                        {
                            if let Some(d) = donors.get(&g.segment_id) {
                                pool.push(d);
                            }
                        }
                    }
                    let restored = r
                        .origins
                        .iter()
                        .any(|o| matches!(o, ChangeOrigin::Restored { .. }));
                    if restored {
                        if let Some(g) = gone.get(&key) {
                            pool.push(g);
                        }
                        if let Some(ps) = past.get(&key) {
                            pool.extend(ps.iter().rev());
                        }
                    }
                    for (s, e) in runs(&kept) {
                        let run = &new[s..e];
                        let mut done = vec![false; run.len()];
                        // Whole run found in a donor: it keeps its marks.
                        for d in &pool {
                            if let Some(at) = find(&d.text, run) {
                                for (q, m) in d.marks[at..at + run.len()].iter().enumerate() {
                                    marks[s + q] = *m;
                                    done[q] = true;
                                }
                                break;
                            }
                        }
                        if done.iter().all(|x| *x) {
                            continue;
                        }
                        // A split's new passage: the part found at the end of the old one.
                        if r.change == "split" {
                            if let Some(d) = pool.first() {
                                let n = run
                                    .iter()
                                    .rev()
                                    .zip(d.text.iter().rev())
                                    .take_while(|(a, b)| a == b)
                                    .count();
                                for q in 0..n {
                                    let rq = run.len() - 1 - q;
                                    marks[s + rq] = d.marks[d.text.len() - 1 - q];
                                    done[rq] = true;
                                }
                            }
                        }
                        let labels = label_run(run, &r.origins, known);
                        for (q, l) in labels.into_iter().enumerate() {
                            if !done[q] {
                                marks[s + q] = Mark {
                                    origin: l,
                                    change: idx,
                                };
                                if l.is_ai() {
                                    changes[idx as usize].ai_inserted += 1;
                                }
                                if l == Origin::AiRevised {
                                    changes[idx as usize].ai_modified = true;
                                }
                            }
                        }
                    }
                    if let Some(old) = state.remove(&key) {
                        let list = past.entry(key.clone()).or_default();
                        list.push(old);
                        if list.len() > 8 {
                            list.remove(0);
                        }
                    }
                    gone.remove(&key);
                    state.insert(key, SegState { text: new, marks });
                }
                "merged" | "deleted" => {
                    if let Some(st) = state.remove(&key) {
                        gone.insert(key, st);
                    }
                }
                _ => {}
            }
        }
        i = j;
    }

    // The final papers: whatever the history does not explain is unclassified.
    let mut out = OriginTally::default();
    let mut counts: HashMap<(String, Origin), u64> = HashMap::new();
    // (change, origin) → (chars, sample)
    let mut per_change: HashMap<(u32, Origin, String, String), (u64, String)> = HashMap::new();
    let mut survivors: HashMap<u32, u64> = HashMap::new();
    for (doc, seg, text) in finals {
        let now: Vec<char> = text.chars().collect();
        let marks: Vec<Mark> = match state.get(&(doc.clone(), seg.clone())) {
            Some(st) => char_diff(&st.text, &now)
                .into_iter()
                .map(|k| match k {
                    Some(p) => st.marks[p],
                    None => Mark {
                        origin: Origin::Unclassified,
                        change: u32::MAX,
                    },
                })
                .collect(),
            None => vec![
                Mark {
                    origin: Origin::Unclassified,
                    change: u32::MAX
                };
                now.len()
            ],
        };
        for (p, m) in marks.iter().enumerate() {
            if now[p].is_whitespace() && m.change == u32::MAX {
                // Whitespace the history does not explain is not counted (line ends, padding).
                continue;
            }
            let origin = if m.origin == Origin::AiAccepted && revised.contains(&m.change) {
                Origin::AiRevised
            } else {
                m.origin
            };
            let person = if m.change == u32::MAX {
                String::new()
            } else {
                rows[changes[m.change as usize].row].person.clone()
            };
            if m.change == u32::MAX {
                out.unexplained += 1;
            } else {
                *survivors.entry(m.change).or_insert(0) += u64::from(origin.is_ai());
            }
            out.total += 1;
            *counts.entry((person.clone(), origin)).or_insert(0) += 1;
            let e = per_change
                .entry((m.change, origin, doc.clone(), seg.clone()))
                .or_insert((0, String::new()));
            e.0 += 1;
            if e.1.chars().count() < 120 {
                e.1.push(now[p]);
            }
        }
    }
    let mut c: Vec<(String, Origin, u64)> = counts.into_iter().map(|((p, o), n)| (p, o, n)).collect();
    c.sort();
    out.counts = c;
    let mut entries: Vec<OriginEntry> = per_change
        .into_iter()
        .map(|((ch, origin, doc, seg), (chars, sample))| {
            let r = (ch != u32::MAX).then(|| &rows[changes[ch as usize].row]);
            OriginEntry {
                document_id: doc,
                segment_id: seg,
                revision: r.map_or(0, |r| r.revision),
                at: r.map(|r| r.at),
                person: r.map(|r| r.person.clone()).unwrap_or_default(),
                origin,
                chars,
                sample: sample.trim().to_string(),
            }
        })
        .collect();
    entries.sort_by(|a, b| {
        a.person
            .cmp(&b.person)
            .then(a.origin.cmp(&b.origin))
            .then(b.chars.cmp(&a.chars))
            .then(a.at.cmp(&b.at))
    });
    out.entries = entries;
    for (idx, ch) in changes.iter().enumerate() {
        if ch.ai_inserted == 0 {
            continue;
        }
        let r = &rows[ch.row];
        let kept = survivors
            .get(&(idx as u32))
            .copied()
            .unwrap_or(0)
            .min(ch.ai_inserted);
        let outcome = if kept == 0 {
            "removed"
        } else if kept >= ch.ai_inserted && !ch.ai_modified && !revised.contains(&(idx as u32)) {
            "kept"
        } else {
            "changed"
        };
        out.ai_passages.push(AiPassage {
            document_id: r.document_id.clone(),
            segment_id: r.segment_id.clone(),
            revision: r.revision,
            at: r.at,
            person: r.person.clone(),
            suggestion_id: ch.suggestion.clone(),
            inserted: ch.ai_inserted,
            kept,
            outcome: outcome.into(),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        seg: &str,
        rev: u64,
        change: &str,
        text: &str,
        prev: Option<&str>,
        origins: Vec<ChangeOrigin>,
        person: &str,
    ) -> HistoryRow {
        HistoryRow {
            document_id: "doc".into(),
            segment_id: seg.into(),
            revision: rev,
            at: rev as i64 * 1000,
            change: change.into(),
            text: text.into(),
            previous: prev.map(str::to_string),
            related: None,
            origins,
            person: person.into(),
        }
    }

    fn count(t: &OriginTally, o: Origin) -> u64 {
        t.counts.iter().filter(|c| c.1 == o).map(|c| c.2).sum()
    }

    #[test]
    fn char_diff_keeps_common_text() {
        let a: Vec<char> = "the cat sat".chars().collect();
        let b: Vec<char> = "the black cat sat down".chars().collect();
        let k = char_diff(&a, &b);
        let inserted: String = k
            .iter()
            .zip(&b)
            .filter(|(k, _)| k.is_none())
            .map(|(_, c)| *c)
            .collect();
        assert_eq!(inserted, "black  down");
        assert_eq!(k.iter().flatten().count(), a.len());
    }

    #[test]
    fn typed_pasted_and_unreported_characters_are_counted_where_they_are() {
        let rows = vec![
            row("s1", 1, "created", "Hello", None, vec![ChangeOrigin::Typed], "p1"),
            row(
                "s1",
                2,
                "edited",
                "Hello world",
                Some("Hello"),
                vec![ChangeOrigin::PastedExternal {
                    url: None,
                    source_id: None,
                }],
                "p2",
            ),
            row("s2", 2, "created", "abc", None, vec![], "p2"),
        ];
        let finals = vec![
            ("doc".into(), "s1".into(), "Hello world".into()),
            ("doc".into(), "s2".into(), "abc".into()),
        ];
        let t = tally(&rows, &finals, &KnownTexts::default());
        assert_eq!(count(&t, Origin::Typed), 5);
        assert_eq!(count(&t, Origin::Pasted), 6);
        assert_eq!(count(&t, Origin::Unclassified), 3);
        assert!(t.counts.contains(&("p1".into(), Origin::Typed, 5)));
        assert!(t.counts.contains(&("p2".into(), Origin::Pasted, 6)));
        assert_eq!(t.total, 14);
        assert_eq!(t.unexplained, 0);
    }

    fn ai(id: &str) -> ChangeOrigin {
        ChangeOrigin::AiInserted {
            suggestion_id: id.into(),
        }
    }

    #[test]
    fn a_crafted_history_keeps_each_characters_origin_through_splits_merges_and_restores() {
        let mut known = KnownTexts::default();
        known
            .suggestions
            .insert("sg1".into(), (Some("AI words here.".into()), None));
        known
            .suggestions
            .insert("sg2".into(), (Some("Second idea.".into()), None));
        known.evidence.insert("ev1".into(), "quoted text".into());
        let mut split = row(
            "s3",
            4,
            "split",
            "Second idea.",
            None,
            vec![ChangeOrigin::Typed],
            "p1",
        );
        split.related = Some("s1".into());
        let mut merged = row("s4", 6, "merged", "Gone soon.", None, vec![], "p1");
        merged.related = Some("s2".into());
        let rows = vec![
            // 1: typed "Mine. "; 2: an AI suggestion inserted and typing in the same save.
            row(
                "s1",
                1,
                "created",
                "Mine. ",
                None,
                vec![ChangeOrigin::Typed],
                "p1",
            ),
            row(
                "s1",
                2,
                "edited",
                "Mine. AI words here. Typed too.",
                Some("Mine. "),
                vec![ai("sg1"), ChangeOrigin::Typed],
                "p1",
            ),
            // 3: a quotation from evidence pasted with typing around it.
            row(
                "s2",
                3,
                "created",
                "As said, quoted text ok",
                None,
                vec![
                    ChangeOrigin::Typed,
                    ChangeOrigin::PastedInternal {
                        from: InternalPasteSource::Evidence,
                        ref_id: Some("ev1".into()),
                    },
                ],
                "p2",
            ),
            // 4: a second AI suggestion appended, then split into its own passage (Enter).
            row(
                "s1",
                4,
                "edited",
                "Mine. AI words here. Typed too.",
                Some("Mine. AI words here. Typed too.Second idea."),
                vec![],
                "p1",
            ),
            split,
            // 5: the student changes one AI word in s1.
            row(
                "s1",
                5,
                "edited",
                "Mine. AI words now. Typed too.",
                Some("Mine. AI words here. Typed too."),
                vec![ChangeOrigin::Typed],
                "p1",
            ),
            // 6: s4 is created then merged into s2 (Backspace) in the next revision.
            row(
                "s4",
                5,
                "created",
                "Gone soon.",
                None,
                vec![ChangeOrigin::PastedExternal {
                    url: None,
                    source_id: None,
                }],
                "p2",
            ),
            row(
                "s2",
                6,
                "edited",
                "As said, quoted text okGone soon.",
                Some("As said, quoted text ok"),
                vec![ChangeOrigin::Typed],
                "p1",
            ),
            merged,
            // 7: s3 deleted, 8: restored.
            row("s3", 7, "deleted", "Second idea.", None, vec![], "p1"),
            row(
                "s3",
                8,
                "created",
                "Second idea.",
                None,
                vec![ChangeOrigin::Restored {
                    from_revision: 6,
                    draft_at: None,
                }],
                "p1",
            ),
        ];
        // Revision 4's s1 row in reality records the long text as previous; give the replay a
        // state that has it: insert an AI edit at revision 3.5 equivalent.
        let mut rows = rows;
        rows.insert(
            3,
            row(
                "s1",
                3,
                "edited",
                "Mine. AI words here. Typed too.Second idea.",
                Some("Mine. AI words here. Typed too."),
                vec![ai("sg2")],
                "p1",
            ),
        );
        let finals = vec![
            ("doc".into(), "s1".into(), "Mine. AI words now. Typed too.".into()),
            (
                "doc".into(),
                "s2".into(),
                "As said, quoted text okGone soon.".into(),
            ),
            ("doc".into(), "s3".into(), "Second idea.".into()),
        ];
        let t = tally(&rows, &finals, &known);
        assert_eq!(t.unexplained, 0, "{:?}", t.entries);
        // "Mine. " typed (6) + " Typed too." typed (11) + "now" typed (3, replacing "her" of "here": e kept).
        let typed_p1: u64 = t
            .counts
            .iter()
            .filter(|c| c.0 == "p1" && c.1 == Origin::Typed)
            .map(|c| c.2)
            .sum();
        let ai_rev = count(&t, Origin::AiRevised);
        let ai_acc = count(&t, Origin::AiAccepted);
        // sg1 was changed in part: what is left of it is AI-assisted then revised; sg2 moved by
        // a split, was deleted and restored, and is still exactly as suggested.
        assert_eq!(ai_acc, "Second idea.".chars().count() as u64);
        assert_eq!(ai_rev, 10, "the AI words left after \"here\" became \"now\"");
        assert_eq!(
            typed_p1 + ai_rev,
            "Mine. AI words now. Typed too.".chars().count() as u64
        );
        assert_eq!(count(&t, Origin::Quoted), "quoted text".chars().count() as u64);
        // The typing around the quotation, and the merged pasted passage keeps "pasted".
        assert_eq!(
            t.counts
                .iter()
                .filter(|c| c.0 == "p2" && c.1 == Origin::Typed)
                .map(|c| c.2)
                .sum::<u64>(),
            12
        );
        assert_eq!(count(&t, Origin::Pasted), "Gone soon.".chars().count() as u64);
        assert_eq!(count(&t, Origin::Mixed), 0);
        let outcomes: Vec<(&str, &str)> = t
            .ai_passages
            .iter()
            .map(|p| (p.suggestion_id.as_deref().unwrap_or(""), p.outcome.as_str()))
            .collect();
        assert!(outcomes.contains(&("sg1", "changed")), "{outcomes:?}");
        assert!(outcomes.contains(&("sg2", "kept")), "{outcomes:?}");
    }

    #[test]
    fn several_origins_without_a_known_text_are_not_apportioned() {
        let rows = vec![row(
            "s1",
            1,
            "created",
            "typed and pasted",
            None,
            vec![
                ChangeOrigin::Typed,
                ChangeOrigin::PastedExternal {
                    url: None,
                    source_id: None,
                },
            ],
            "p1",
        )];
        let finals = vec![("doc".into(), "s1".into(), "typed and pasted".into())];
        let t = tally(&rows, &finals, &KnownTexts::default());
        assert_eq!(count(&t, Origin::Mixed), 16);
        assert_eq!(count(&t, Origin::Typed), 0);
    }

    #[test]
    fn text_the_history_does_not_explain_is_unclassified_and_noted() {
        let rows = vec![row(
            "s1",
            1,
            "created",
            "abc",
            None,
            vec![ChangeOrigin::Typed],
            "p1",
        )];
        let finals = vec![
            ("doc".into(), "s1".into(), "abcdef".into()),
            ("doc".into(), "s9".into(), "xyz".into()),
        ];
        let t = tally(&rows, &finals, &KnownTexts::default());
        assert_eq!(count(&t, Origin::Typed), 3);
        assert_eq!(count(&t, Origin::Unclassified), 6);
        assert_eq!(t.unexplained, 6);
    }

    #[test]
    fn a_suggestion_modified_before_inserting_is_ai_assisted_then_revised() {
        let mut known = KnownTexts::default();
        known.suggestions.insert(
            "sg".into(),
            (Some("The big claim.".into()), Some("The modest claim.".into())),
        );
        let rows = vec![row(
            "s1",
            1,
            "created",
            "The modest claim.",
            None,
            vec![ai("sg")],
            "p1",
        )];
        let finals = vec![("doc".into(), "s1".into(), "The modest claim.".into())];
        let t = tally(&rows, &finals, &known);
        assert_eq!(count(&t, Origin::AiRevised), 17);
        assert_eq!(t.ai_passages[0].outcome, "changed");
    }
}

//! `knowledge` domain module (spec §11–12): connections between sources, the knowledge map and
//! the learning review, read-only and built by code from stored records.
//!
//! * **Connections** ([`connections`]): words and phrases that recur across the project's sources
//!   (TF-IDF over their text, on this computer), sources that support the same claims or are cited
//!   together, sources linked to the same concept, sources on two sides of a challenge in the
//!   claims, and the assistant's suggested connections (suggested until the student accepts).
//! * **Knowledge map** ([`knowledge_map`]): concepts, their definitions (the student's own, and
//!   source passages that define them), the sources and claims they connect to, and questions.
//! * **Learning review** ([`review`]): the spec's review questions answered from the record with
//!   counts and lists. Never a score, never a grade, never a claim of mastery.
//!
//! Output order is fixed (records in creation order, ties by id; terms by score then spelling),
//! so the same project always gives the same JSON.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use rusqlite::Connection;
use serde_json::Value;

use csm::{
    Basis, ClaimKind, ClaimRelation, ClaimView, ConceptRelation, ConceptView, ConnectionEnd, ConnectionKind,
    EdgeAuthor, EvidenceState, EvidenceView, InquiryKind, KnowledgeConnection, KnowledgeConnections,
    LearningKind, LearningLinkRole, LearningLinkView, LearningReview, LearningTargetKind, LearningView,
    LinkTarget, MapEdge, MapFlag, MapGraph, MapLinkKind, MapNode, MapNodeKind, MapRelation, QuestionStatus,
    ReviewItem, ReviewItemKind, ReviewSection, ReviewTopic,
};

use crate::provreport::Block;

/// Most recurring terms listed.
pub const MAX_TERMS: usize = 24;
/// Characters of one source's text read for term counts (the rest is said to be left out).
const MAX_CHARS: usize = 2_000_000;
const LABEL: usize = 140;

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        return s.to_string();
    }
    let mut out: String = s.chars().take(n).collect();
    out.push('…');
    out
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---------------------------------------------------------------------------------------------
// Sources: one key per source (its `src_…` when the file has a source entry, else the file)

struct Lib {
    /// Key → label.
    labels: BTreeMap<String, String>,
    /// Key order: registry order, then files without a source.
    order: Vec<String>,
    /// Key → its file, when there is one.
    asset_of: HashMap<String, String>,
    /// File → key.
    key_of_asset: HashMap<String, String>,
}

impl Lib {
    fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let mut labels = BTreeMap::new();
        let mut order = Vec::new();
        let mut asset_of = HashMap::new();
        let mut key_of_asset = HashMap::new();
        for s in crate::research::sources(conn)? {
            let k = s.id.to_string();
            let title = s
                .fields
                .title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .map(|t| clip(t, LABEL))
                .unwrap_or_else(|| "Untitled source".into());
            labels.insert(k.clone(), title);
            order.push(k.clone());
            if let Some(a) = s.asset_id {
                let a = a.to_string();
                key_of_asset.entry(a.clone()).or_insert_with(|| k.clone());
                asset_of.insert(k, a);
            }
        }
        for a in crate::assets::list(conn)? {
            let id = a.id.to_string();
            if !key_of_asset.contains_key(&id) {
                labels.insert(id.clone(), clip(&a.name, LABEL));
                order.push(id.clone());
                asset_of.insert(id.clone(), id.clone());
                key_of_asset.insert(id.clone(), id);
            }
        }
        Ok(Self {
            labels,
            order,
            asset_of,
            key_of_asset,
        })
    }

    fn key_of_evidence(&self, e: &EvidenceView) -> Option<String> {
        if let Some(s) = &e.source_id {
            return Some(s.to_string());
        }
        let a = e.asset_id.as_ref()?.to_string();
        Some(self.key_of_asset.get(&a).cloned().unwrap_or(a))
    }

    fn end(&self, key: &str) -> ConnectionEnd {
        ConnectionEnd {
            id: key.to_string(),
            label: self.labels.get(key).cloned().unwrap_or_else(|| key.to_string()),
            asset_id: self.asset_of.get(key).cloned(),
            count: 0,
            char_start: None,
        }
    }

    fn label(&self, key: &str) -> String {
        self.labels.get(key).cloned().unwrap_or_else(|| key.to_string())
    }

    /// Keys sorted in registry order.
    fn sorted(&self, keys: &BTreeSet<String>) -> Vec<String> {
        self.order.iter().filter(|k| keys.contains(*k)).cloned().collect()
    }
}

/// The sources a claim rests on: its accepted supporting (or grounding) evidence's sources.
fn claim_sources(c: &ClaimView, ev: &HashMap<String, EvidenceView>, lib: &Lib) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for l in &c.links {
        if l.state != EvidenceState::Accepted
            || !matches!(l.relation, ClaimRelation::Supports | ClaimRelation::RestsOn)
        {
            continue;
        }
        if let LinkTarget::Evidence { id } = &l.target {
            if let Some(k) = ev
                .get(&id.to_string())
                .filter(|e| e.state == EvidenceState::Accepted)
                .and_then(|e| lib.key_of_evidence(e))
            {
                out.insert(k);
            }
        }
    }
    out
}

/// The sources a concept is linked to: its listed sources, linked sources, and the sources of
/// linked evidence (definitions from sources included).
fn concept_sources(c: &ConceptView, ev: &HashMap<String, EvidenceView>, lib: &Lib) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = c
        .source_ids
        .iter()
        .map(|s| s.to_string())
        .filter(|s| lib.labels.contains_key(s))
        .collect();
    for l in c.links.iter().filter(|l| l.counts()) {
        match l.target_kind {
            LearningTargetKind::Source if lib.labels.contains_key(&l.target_id) => {
                out.insert(l.target_id.clone());
            }
            LearningTargetKind::Evidence => {
                if let Some(k) = ev.get(&l.target_id).and_then(|e| lib.key_of_evidence(e)) {
                    out.insert(k);
                }
            }
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Term counts (TF-IDF), all local

const STOP: &[&str] = &[
    "the",
    "and",
    "for",
    "are",
    "but",
    "not",
    "you",
    "all",
    "any",
    "can",
    "had",
    "her",
    "was",
    "one",
    "our",
    "out",
    "has",
    "have",
    "him",
    "his",
    "how",
    "its",
    "may",
    "new",
    "now",
    "old",
    "see",
    "two",
    "way",
    "who",
    "did",
    "get",
    "let",
    "put",
    "say",
    "she",
    "too",
    "use",
    "that",
    "with",
    "this",
    "from",
    "they",
    "will",
    "would",
    "there",
    "their",
    "what",
    "about",
    "which",
    "when",
    "make",
    "like",
    "time",
    "just",
    "know",
    "take",
    "into",
    "year",
    "your",
    "some",
    "could",
    "them",
    "than",
    "then",
    "look",
    "only",
    "come",
    "over",
    "also",
    "back",
    "after",
    "work",
    "first",
    "well",
    "even",
    "want",
    "because",
    "these",
    "give",
    "most",
    "been",
    "were",
    "said",
    "each",
    "such",
    "more",
    "other",
    "those",
    "where",
    "while",
    "should",
    "being",
    "very",
    "much",
    "many",
    "between",
    "through",
    "during",
    "before",
    "under",
    "both",
    "same",
    "does",
    "done",
    "here",
    "upon",
    "within",
    "without",
    "however",
    "therefore",
    "thus",
    "although",
    "though",
    "whether",
    "either",
    "neither",
    "among",
    "across",
    "against",
    "around",
    "since",
    "until",
    "unless",
    "every",
    "own",
    "per",
    "via",
    "etc",
    "page",
    "pages",
    "fig",
    "figure",
    "table",
    "doi",
    "http",
    "https",
    "www",
    "com",
    "org",
    "pdf",
    "vol",
    "ibid",
    "can't",
    "don't",
    "isn",
    "aren",
    "wasn",
    "yes",
    "might",
    "must",
    "shall",
    "why",
    "whom",
    "whose",
    "yet",
    "nor",
    "off",
    "again",
    "further",
    "once",
    "few",
    "less",
    "least",
    "more",
    "rather",
    "quite",
    "almost",
    "already",
    "always",
    "never",
    "often",
    "still",
    "able",
    "another",
    "anyone",
    "anything",
    "become",
    "becomes",
    "became",
    "cannot",
    "made",
    "makes",
    "used",
    "uses",
    "using",
    "one's",
    "itself",
    "themselves",
    "himself",
    "herself",
    "ourselves",
    "something",
    "someone",
    "thing",
    "things",
    "seem",
    "seems",
    "seemed",
    "et",
    "al",
    "et al",
];

struct Tok {
    word: String,
    at: u32,
    clause: u32,
}

fn tokens(text: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut start = 0u32;
    let mut clause = 0u32;
    for (i, ch) in text.chars().take(MAX_CHARS).enumerate() {
        if ch.is_alphanumeric() || (ch == '\'' && !word.is_empty()) {
            if word.is_empty() {
                start = i as u32;
            }
            word.extend(ch.to_lowercase());
            continue;
        }
        if !word.is_empty() {
            out.push(Tok {
                word: std::mem::take(&mut word).trim_end_matches('\'').to_string(),
                at: start,
                clause,
            });
        }
        if matches!(
            ch,
            '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')' | '\n' | '"' | '“' | '”' | '[' | ']'
        ) {
            clause += 1;
        }
    }
    if !word.is_empty() {
        out.push(Tok {
            word: word.trim_end_matches('\'').to_string(),
            at: start,
            clause,
        });
    }
    out
}

fn keep(w: &str) -> bool {
    w.chars().count() >= 3 && w.chars().any(char::is_alphabetic) && !STOP.contains(&w)
}

/// Per term: (occurrences, first character) in one text; and the number of tokens read.
/// Per term: occurrences and first character.
type Counts = HashMap<String, (u32, u32)>;

fn term_counts(text: &str) -> (Counts, u32) {
    let toks = tokens(text);
    let mut out: HashMap<String, (u32, u32)> = HashMap::new();
    let mut put = |t: String, at: u32| {
        let e = out.entry(t).or_insert((0, at));
        e.0 += 1;
    };
    for (i, t) in toks.iter().enumerate() {
        if !keep(&t.word) {
            continue;
        }
        put(t.word.clone(), t.at);
        if let Some(n) = toks.get(i + 1) {
            if n.clause == t.clause && keep(&n.word) {
                put(format!("{} {}", t.word, n.word), t.at);
            }
        }
    }
    (out, toks.len() as u32)
}

/// How often a concept's term occurs in a text, as whole words, ignoring case.
pub(crate) fn occurrences(text: &str, term: &str) -> (u32, Option<u32>) {
    let want: Vec<String> = tokens(term).into_iter().map(|t| t.word).collect();
    if want.is_empty() {
        return (0, None);
    }
    let toks = tokens(text);
    let mut n = 0;
    let mut first = None;
    for w in toks.windows(want.len()) {
        if w.iter().zip(&want).all(|(a, b)| a.word == *b) {
            n += 1;
            first.get_or_insert(w[0].at);
        }
    }
    (n, first)
}

/// The project's source texts by key (files whose text has been read), in key order.
fn texts(conn: &Connection, lib: &Lib) -> rusqlite::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for k in &lib.order {
        let Some(a) = lib.asset_of.get(k) else { continue };
        let Ok(id) = a.parse() else { continue };
        if let Some(t) = crate::assets::text(conn, id)? {
            if !t.text.trim().is_empty() {
                out.push((k.clone(), t.text));
            }
        }
    }
    Ok(out)
}

fn recurring_terms(
    texts: &[(String, String)],
    lib: &Lib,
    concept_terms: &HashSet<String>,
) -> Vec<KnowledgeConnection> {
    let n = texts.len();
    if n < 2 {
        return Vec::new();
    }
    let counted: Vec<(&String, Counts, u32)> = texts
        .iter()
        .map(|(k, t)| {
            let (c, total) = term_counts(t);
            (k, c, total.max(1))
        })
        .collect();
    let mut df: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, c, _) in &counted {
        for t in c.keys() {
            *df.entry(t.as_str()).or_default() += 1;
        }
    }
    // A term recurs when it is in two or more sources (not in every one of four or more) and
    // occurs at least three times in all; ranked by its summed TF-IDF, weighted by how often it
    // occurs, so a word seen once in each of two short files does not outrank a real theme.
    let total = |t: &str| -> u32 { counted.iter().filter_map(|(_, c, _)| c.get(t).map(|x| x.0)).sum() };
    let mut scored: Vec<(f64, &str)> = df
        .iter()
        .filter(|(t, d)| **d >= 2 && (n < 4 || **d < n) && total(t) >= 3)
        .map(|(t, d)| {
            let idf = (1.0 + n as f64 / *d as f64).ln();
            let s: f64 = counted
                .iter()
                .filter_map(|(_, c, total)| c.get(*t).map(|(k, _)| *k as f64 / *total as f64 * idf))
                .sum();
            (s * (1.0 + total(t) as f64).ln(), *t)
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
    let mut out = Vec::new();
    for (_, term) in scored.into_iter().take(MAX_TERMS) {
        let mut ends = Vec::new();
        for (k, c, _) in &counted {
            if let Some((count, at)) = c.get(term) {
                let mut e = lib.end(k);
                e.count = *count;
                e.char_start = Some(*at);
                ends.push(e);
            }
        }
        let list = ends
            .iter()
            .map(|e| format!("{} ({}×)", e.label, e.count))
            .collect::<Vec<_>>()
            .join(", ");
        let is_concept = concept_terms.contains(term);
        out.push(KnowledgeConnection {
            kind: ConnectionKind::RecurringTerm,
            basis: Basis::Observed,
            title: format!("“{term}” recurs in {} of {n} sources", ends.len()),
            why: format!(
                "Folio counted it in the sources' text on this computer: {list}. It is frequent in these sources and not common to every source (TF-IDF).{}",
                if is_concept { " You have defined it as a concept." } else { "" }
            ),
            sources: ends,
            claim_ids: Vec::new(),
            concept_id: None,
            term: Some(term.to_string()),
            is_concept,
            suggestion_id: None,
        });
    }
    out
}

/// Citation atoms in a node, in document order.
fn citations_in(v: &Value, out: &mut Vec<Value>) {
    if v["type"] == "citation" {
        out.push(v["attrs"].clone());
    }
    for c in v["content"].as_array().into_iter().flatten() {
        citations_in(c, out);
    }
}

fn pairs(keys: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            out.push((a.clone(), b.clone()));
        }
    }
    out
}

/// Every connection Folio can show, computed and suggested.
pub fn connections(conn: &Connection) -> rusqlite::Result<KnowledgeConnections> {
    let lib = Lib::load(conn)?;
    let learning = crate::learning::view(conn)?;
    let ev: HashMap<String, EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .map(|e| (e.id.to_string(), e))
        .collect();
    let claims = crate::claims::list(conn)?;
    let live: Vec<&ClaimView> = claims.iter().filter(|c| !c.withdrawn).collect();
    let mut items = Vec::new();
    let mut notes = Vec::new();

    // 1. Recurring terms.
    let texts = texts(conn, &lib)?;
    let concept_terms: HashSet<String> = learning
        .concepts
        .iter()
        .map(|c| c.term.trim().to_lowercase())
        .collect();
    if texts.len() < 2 {
        notes.push("Recurring words need the text of at least two sources.".into());
    }
    if texts.iter().any(|(_, t)| t.chars().count() > MAX_CHARS) {
        notes.push(format!(
            "Only the first {} characters of very long sources were counted.",
            MAX_CHARS
        ));
    }
    items.extend(recurring_terms(&texts, &lib, &concept_terms));

    // 2. Co-citation: sources supporting the same claims, or cited together in the paper.
    let mut co: BTreeMap<(String, String), (Vec<String>, u32)> = BTreeMap::new();
    for c in &live {
        let keys = lib.sorted(&claim_sources(c, &ev, &lib));
        for p in pairs(&keys) {
            co.entry(p).or_default().0.push(c.id.to_string());
        }
    }
    for d in crate::documents::list(conn)?
        .into_iter()
        .filter(|d| d.status == csm::DocumentStatus::Active)
    {
        let Some(view) = crate::documents::get(conn, d.id)? else {
            continue;
        };
        let mut found = Vec::new();
        citations_in(&view.body, &mut found);
        for a in found {
            let mut keys = BTreeSet::new();
            for s in a["sourceIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if lib.labels.contains_key(s) {
                    keys.insert(s.to_string());
                }
            }
            for e in a["evidenceIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if let Some(k) = ev.get(e).and_then(|e| lib.key_of_evidence(e)) {
                    keys.insert(k);
                }
            }
            for p in pairs(&lib.sorted(&keys)) {
                co.entry(p).or_default().1 += 1;
            }
        }
    }
    let claim_text: HashMap<String, &str> = claims
        .iter()
        .map(|c| (c.id.to_string(), c.text.as_str()))
        .collect();
    for ((a, b), (cs, cited)) in co {
        let mut why = Vec::new();
        if !cs.is_empty() {
            why.push(format!(
                "both support {}: {}",
                plural(cs.len(), "of your claims", "of your claims"),
                cs.iter()
                    .take(3)
                    .map(|c| format!("“{}”", clip(claim_text.get(c).copied().unwrap_or(""), 80)))
                    .collect::<Vec<_>>()
                    .join("; ")
            ));
        }
        if cited > 0 {
            why.push(format!(
                "they are cited together {} in your paper",
                plural(cited as usize, "time", "times")
            ));
        }
        items.push(KnowledgeConnection {
            kind: ConnectionKind::CoCitation,
            basis: Basis::Observed,
            title: format!("{} and {} are used together", lib.label(&a), lib.label(&b)),
            why: format!(
                "Folio found this in your claim links and citations: {}.",
                why.join("; ")
            ),
            sources: vec![lib.end(&a), lib.end(&b)],
            claim_ids: cs,
            concept_id: None,
            term: None,
            is_concept: false,
            suggestion_id: None,
        });
    }

    // 3. Concepts shared between sources.
    for c in &learning.concepts {
        let keys = lib.sorted(&concept_sources(c, &ev, &lib));
        if keys.len() < 2 {
            continue;
        }
        items.push(KnowledgeConnection {
            kind: ConnectionKind::SharedConcept,
            basis: Basis::Observed,
            title: format!("“{}” links {} sources", c.term, keys.len()),
            why: format!(
                "You linked your concept “{}” to {}.",
                c.term,
                keys.iter().map(|k| lib.label(k)).collect::<Vec<_>>().join(", ")
            ),
            sources: keys.iter().map(|k| lib.end(k)).collect(),
            claim_ids: Vec::new(),
            concept_id: Some(c.id.to_string()),
            term: Some(c.term.clone()),
            is_concept: true,
            suggestion_id: None,
        });
    }

    // 4. Disagreements already in the claims: accepted challenges.
    let by_id: HashMap<String, &ClaimView> = claims.iter().map(|c| (c.id.to_string(), c)).collect();
    for c in &live {
        for l in c
            .links
            .iter()
            .filter(|l| l.state == EvidenceState::Accepted && l.relation == ClaimRelation::Challenges)
        {
            let mine = claim_sources(c, &ev, &lib);
            let (theirs, who, ids) = match &l.target {
                LinkTarget::Claim { id } => {
                    let Some(other) = by_id.get(&id.to_string()).filter(|o| !o.withdrawn) else {
                        continue;
                    };
                    (
                        claim_sources(other, &ev, &lib),
                        format!("your claim “{}”", clip(&other.text, 80)),
                        vec![c.id.to_string(), other.id.to_string()],
                    )
                }
                LinkTarget::Evidence { id } => {
                    let Some(e) = ev
                        .get(&id.to_string())
                        .filter(|e| e.state == EvidenceState::Accepted)
                    else {
                        continue;
                    };
                    (
                        lib.key_of_evidence(e).into_iter().collect(),
                        format!("the passage “{}”", clip(&e.text, 80)),
                        vec![c.id.to_string()],
                    )
                }
            };
            let side = |s: &BTreeSet<String>| {
                if s.is_empty() {
                    "no source yet".to_string()
                } else {
                    lib.sorted(s)
                        .iter()
                        .map(|k| lib.label(k))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            };
            let all: BTreeSet<String> = mine.union(&theirs).cloned().collect();
            items.push(KnowledgeConnection {
                kind: ConnectionKind::Disagreement,
                basis: Basis::Observed,
                title: format!("A disagreement about “{}”", clip(&c.text, 80)),
                why: format!(
                    "In your claims, {who} challenges “{}”. The challenged claim rests on {}; the challenge rests on {}.",
                    clip(&c.text, 80),
                    side(&mine),
                    side(&theirs)
                ),
                sources: lib.sorted(&all).iter().map(|k| lib.end(k)).collect(),
                claim_ids: ids,
                concept_id: None,
                term: None,
                is_concept: false,
                suggestion_id: None,
            });
        }
    }

    // 5. The assistant's suggestions (rejected ones are not shown).
    for s in learning.connections.iter().filter(|s| s.decided != Some(false)) {
        let keys: BTreeSet<String> = s
            .asset_ids
            .iter()
            .map(|a| lib.key_of_asset.get(a).cloned().unwrap_or_else(|| a.clone()))
            .filter(|k| lib.labels.contains_key(k))
            .collect();
        items.push(KnowledgeConnection {
            kind: ConnectionKind::Suggested,
            basis: if s.decided == Some(true) {
                Basis::Declared
            } else {
                Basis::Suggested
            },
            title: clip(&s.text, 120),
            why: if s.decided == Some(true) {
                "The assistant suggested this from passages of your sources; you accepted it.".into()
            } else {
                "The assistant suggested this from passages of your sources. It counts for nothing until you accept it.".into()
            },
            sources: lib.sorted(&keys).iter().map(|k| lib.end(k)).collect(),
            claim_ids: Vec::new(),
            concept_id: s.concept_id.map(|c| c.to_string()),
            term: None,
            is_concept: false,
            suggestion_id: Some(s.id.to_string()),
        });
    }
    // Most telling first: disagreements, suggestions waiting for an answer, sources used together,
    // shared concepts, then recurring words (the order within each kind is kept).
    items.sort_by_key(|i| match (i.kind, i.basis) {
        (ConnectionKind::Disagreement, _) => 0,
        (ConnectionKind::Suggested, Basis::Suggested) => 1,
        (ConnectionKind::CoCitation, _) => 2,
        (ConnectionKind::SharedConcept, _) => 3,
        (ConnectionKind::Suggested, _) => 4,
        (ConnectionKind::RecurringTerm, _) => 5,
    });
    if items.is_empty() {
        notes.push("No connections yet: import sources, define concepts and link claims to evidence.".into());
    }
    Ok(KnowledgeConnections {
        items,
        sources_read: texts.len() as u32,
        notes,
    })
}

// ---------------------------------------------------------------------------------------------
// Knowledge map

fn node(id: &str, kind: MapNodeKind, label: String) -> MapNode {
    MapNode {
        id: id.to_string(),
        kind,
        label,
        detail: None,
        claim_kind: None,
        basis: None,
        flags: Vec::new(),
        gaps: Vec::new(),
        asset_id: None,
        locator: None,
        document_id: None,
        segment_id: None,
        level: None,
    }
}

fn edge(from: &str, to: &str, relation: MapRelation, basis: Basis) -> MapEdge {
    MapEdge {
        id: format!("{from}>{to}>{relation:?}"),
        from: from.to_string(),
        to: to.to_string(),
        relation,
        basis,
        reason: None,
        count: 1,
        via: None,
        unanswered: false,
        drawn_by: match basis {
            Basis::Observed => Some(EdgeAuthor::Folio),
            Basis::Declared => Some(EdgeAuthor::Student),
            Basis::Suggested => Some(EdgeAuthor::Assistant),
        },
        link_kind: None,
        concept_relation: None,
    }
}

/// An edge for a learning link the student can change from the map: its id is the link's.
fn link_edge(from: &str, to: &str, relation: MapRelation, l: &LearningLinkView) -> MapEdge {
    let basis = if l.state == EvidenceState::Accepted {
        Basis::Declared
    } else {
        Basis::Suggested
    };
    let mut e = edge(from, to, relation, basis);
    e.id = l.id.to_string();
    e.reason = l.note.clone();
    e.link_kind = Some(MapLinkKind::Learning);
    e.drawn_by = Some(match (l.suggested_by.is_some(), l.state) {
        (false, _) => EdgeAuthor::Student,
        (true, EvidenceState::Accepted) => EdgeAuthor::AssistantAccepted,
        (true, _) => EdgeAuthor::Assistant,
    });
    if l.target_kind == LearningTargetKind::Concept && l.role == LearningLinkRole::Related {
        e.concept_relation = Some(l.relation.unwrap_or(ConceptRelation::RelatedTo));
    }
    e
}

/// Concepts ↔ definitions ↔ sources ↔ claims ↔ questions.
pub fn knowledge_map(conn: &Connection) -> rusqlite::Result<MapGraph> {
    let lib = Lib::load(conn)?;
    let learning = crate::learning::view(conn)?;
    let ev: HashMap<String, EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .map(|e| (e.id.to_string(), e))
        .collect();
    let claims: HashMap<String, ClaimView> = crate::claims::list(conn)?
        .into_iter()
        .map(|c| (c.id.to_string(), c))
        .collect();
    let texts = texts(conn, &lib)?;

    let mut nodes: Vec<MapNode> = Vec::new();
    let mut edges: Vec<MapEdge> = Vec::new();
    let mut sources: BTreeSet<String> = BTreeSet::new();
    let mut claim_ids: Vec<String> = Vec::new();
    let mut evidence_ids: Vec<String> = Vec::new();
    let mut defs: Vec<MapNode> = Vec::new();

    for c in &learning.concepts {
        let cid = c.id.to_string();
        let mut n = node(&cid, MapNodeKind::Concept, clip(&c.term, LABEL));
        n.basis = Some(Basis::Declared);
        let linked = concept_sources(c, &ev, &lib);
        let mut detail = vec![match (&c.origin_words, c.origin_basis) {
            (Some(w), Some(Basis::Observed)) => format!("Met in {w} (checked by Folio)"),
            (Some(w), _) => format!("Met in {w} (you said so)"),
            (None, _) => "Your concept".to_string(),
        }];
        if !c.earlier.is_empty() {
            n.flags.push(MapFlag::Revised);
            detail.push(format!(
                "definition revised {}",
                plural(c.earlier.len(), "time", "times")
            ));
        }
        // Where the term occurs in the sources (counted by Folio).
        let mut mentioned = BTreeMap::new();
        for (k, t) in &texts {
            let (count, _) = occurrences(t, &c.term);
            if count > 0 {
                mentioned.insert(k.clone(), count);
            }
        }
        if linked.is_empty() && mentioned.is_empty() {
            n.flags.push(MapFlag::NoSource);
        }
        n.detail = Some(detail.join(" · "));
        nodes.push(n);

        // The student's own definition (none yet when the term was marked in one step).
        if !c.definition.trim().is_empty() {
            let did = format!("{cid}#definition");
            let mut d = node(&did, MapNodeKind::Definition, clip(&c.definition, LABEL));
            d.basis = Some(Basis::Declared);
            d.detail = Some("Your definition, in your own words".into());
            defs.push(d);
            edges.push(edge(&did, &cid, MapRelation::Defines, Basis::Declared));
        }

        // Sources named on the concept itself (changed in Learning); linked sources and the
        // sources of linked passages are drawn from the links below.
        for k in c
            .source_ids
            .iter()
            .map(|s| s.to_string())
            .filter(|k| lib.labels.contains_key(k))
        {
            sources.insert(k.clone());
            edges.push(edge(&cid, &k, MapRelation::Related, Basis::Declared));
        }
        for (k, count) in mentioned {
            sources.insert(k.clone());
            let mut e = edge(&cid, &k, MapRelation::Mentions, Basis::Observed);
            e.count = count;
            e.reason = Some(format!(
                "“{}” occurs {} in this source",
                c.term,
                plural(count as usize, "time", "times")
            ));
            edges.push(e);
        }
        // The student's links, and the assistant's waiting suggestions (dashed); rejected and
        // removed ones are not drawn.
        for l in c
            .links
            .iter()
            .filter(|l| l.removed_at.is_none() && l.state != EvidenceState::Rejected)
        {
            match (l.target_kind, l.role) {
                (LearningTargetKind::Evidence, LearningLinkRole::Defines) => {
                    if let Some(e) = ev.get(&l.target_id) {
                        if !evidence_ids.contains(&l.target_id) {
                            evidence_ids.push(l.target_id.clone());
                        }
                        edges.push(link_edge(&l.target_id, &cid, MapRelation::Defines, l));
                        if let Some(k) = lib.key_of_evidence(e) {
                            sources.insert(k);
                        }
                    }
                }
                (LearningTargetKind::Claim, _) if claims.contains_key(&l.target_id) => {
                    if !claim_ids.contains(&l.target_id) {
                        claim_ids.push(l.target_id.clone());
                    }
                    edges.push(link_edge(&cid, &l.target_id, MapRelation::Related, l));
                }
                (LearningTargetKind::Concept, _) => {
                    edges.push(link_edge(&cid, &l.target_id, MapRelation::Related, l));
                }
                (LearningTargetKind::Source, _) if lib.labels.contains_key(&l.target_id) => {
                    sources.insert(l.target_id.clone());
                    edges.push(link_edge(&cid, &l.target_id, MapRelation::Related, l));
                }
                (LearningTargetKind::Evidence, _) => {
                    if let Some(k) = ev.get(&l.target_id).and_then(|e| lib.key_of_evidence(e)) {
                        sources.insert(k.clone());
                        let mut x = link_edge(&cid, &k, MapRelation::Related, l);
                        x.link_kind = None;
                        edges.push(x);
                    }
                }
                _ => {}
            }
        }
    }
    nodes.extend(defs);

    // Questions and uncertainties.
    let mut qnodes = Vec::new();
    for q in &learning.questions {
        let qid = q.id.to_string();
        let mut n = node(&qid, MapNodeKind::Question, clip(&q.text, LABEL));
        n.basis = Some(Basis::Declared);
        n.flags.push(match (q.status, q.kind) {
            (QuestionStatus::Open, InquiryKind::Question) => MapFlag::OpenQuestion,
            (QuestionStatus::Open, InquiryKind::Uncertainty) => MapFlag::Uncertainty,
            _ => MapFlag::Settled,
        });
        n.detail = Some(
            match (q.kind, q.status) {
                (InquiryKind::Question, QuestionStatus::Open) => "Open question",
                (InquiryKind::Uncertainty, QuestionStatus::Open) => "Still uncertain",
                (_, QuestionStatus::Answered) => "Answered",
                (_, QuestionStatus::Dropped) => "Dropped",
            }
            .into(),
        );
        qnodes.push(n);
        for l in q.links.iter().filter(|l| l.counts()) {
            let to = match l.target_kind {
                LearningTargetKind::Claim if claims.contains_key(&l.target_id) => {
                    if !claim_ids.contains(&l.target_id) {
                        claim_ids.push(l.target_id.clone());
                    }
                    l.target_id.clone()
                }
                LearningTargetKind::Source if lib.labels.contains_key(&l.target_id) => {
                    sources.insert(l.target_id.clone());
                    l.target_id.clone()
                }
                LearningTargetKind::Evidence => {
                    match ev.get(&l.target_id).and_then(|e| lib.key_of_evidence(e)) {
                        Some(k) => {
                            sources.insert(k.clone());
                            k
                        }
                        None => continue,
                    }
                }
                LearningTargetKind::Concept | LearningTargetKind::Question => l.target_id.clone(),
                _ => continue,
            };
            let mut x = link_edge(&qid, &to, MapRelation::About, l);
            if to != l.target_id {
                // Drawn to the evidence's source: change it in Learning, where the passage is.
                x.link_kind = None;
            }
            edges.push(x);
        }
    }

    // The assistant's connections: accepted (declared) or waiting (suggested), never rejected.
    for s in learning.connections.iter().filter(|s| s.decided != Some(false)) {
        let basis = if s.decided == Some(true) {
            Basis::Declared
        } else {
            Basis::Suggested
        };
        let keys: Vec<String> = s
            .asset_ids
            .iter()
            .map(|a| lib.key_of_asset.get(a).cloned().unwrap_or_else(|| a.clone()))
            .filter(|k| lib.labels.contains_key(k))
            .collect();
        for k in &keys {
            sources.insert(k.clone());
        }
        let mut add = |from: &str, to: &str| {
            let mut x = edge(from, to, MapRelation::Connected, basis);
            x.drawn_by = Some(if basis == Basis::Declared {
                EdgeAuthor::AssistantAccepted
            } else {
                EdgeAuthor::Assistant
            });
            x.id = format!("{}>{from}>{to}", s.id);
            x.reason = Some(clip(&s.text, 200));
            edges.push(x);
        };
        match s.concept_id {
            Some(c) => {
                for k in &keys {
                    add(&c.to_string(), k);
                }
            }
            None => {
                for (a, b) in pairs(&keys) {
                    add(&a, &b);
                }
            }
        }
    }

    // Source definitions (evidence), then sources, claims, questions.
    for id in &evidence_ids {
        let e = &ev[id];
        let mut n = node(id, MapNodeKind::Evidence, format!("“{}”", clip(&e.text, LABEL)));
        n.detail = Some(match e.locator.and_then(|l| l.page) {
            Some(p) => format!("Definition from a source · page {p}"),
            None => "Definition from a source".into(),
        });
        n.asset_id = e.asset_id.map(|a| a.to_string());
        n.locator = e.locator;
        n.basis = Some(if e.asset_id.is_some() && e.locator.is_some() {
            Basis::Observed
        } else {
            Basis::Declared
        });
        nodes.push(n);
        if let Some(k) = lib.key_of_evidence(e) {
            edges.push(edge(id, &k, MapRelation::TakenFrom, Basis::Observed));
        }
    }
    for k in lib.sorted(&sources) {
        let mut n = node(
            &k,
            if k.starts_with("src_") {
                MapNodeKind::Source
            } else {
                MapNodeKind::File
            },
            lib.label(&k),
        );
        n.asset_id = lib.asset_of.get(&k).cloned();
        nodes.push(n);
    }
    for id in &claim_ids {
        let c = &claims[id];
        let mut n = node(id, MapNodeKind::Claim, clip(&c.text, LABEL));
        n.claim_kind = Some(c.kind);
        n.basis = Some(c.kind_basis);
        if c.withdrawn {
            n.flags.push(MapFlag::Withdrawn);
        }
        if c.standing.tentative {
            n.flags.push(MapFlag::Tentative);
        }
        if c.standing.contested {
            n.flags.push(MapFlag::Contested);
        }
        nodes.push(n);
    }
    nodes.extend(qnodes);

    // Drop edges whose ends are not drawn (a link to a concept or question that is not shown).
    let ids: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    edges.retain(|e| ids.contains(&e.from) && ids.contains(&e.to));
    let mut seen = HashSet::new();
    edges.retain(|e| seen.insert(e.id.clone()));

    let mut notes = Vec::new();
    if learning.concepts.is_empty() {
        notes.push(
            "No concepts yet. Select a term in a source or your paper and choose “Mark as a concept”, then write what it means in your own words."
                .into(),
        );
    }
    if learning.questions.is_empty() {
        notes.push(
            "No questions or uncertainties yet. Add what you want to find out or are unsure about.".into(),
        );
    }
    let waiting = edges.iter().filter(|e| e.basis == Basis::Suggested).count();
    if waiting > 0 {
        notes.push(format!(
            "{} the assistant's {}, drawn dashed: {} for nothing until you accept {}.",
            plural(waiting, "line is", "lines are"),
            if waiting == 1 { "suggestion" } else { "suggestions" },
            if waiting == 1 { "it counts" } else { "they count" },
            if waiting == 1 { "it" } else { "them" },
        ));
    }
    Ok(MapGraph { nodes, edges, notes })
}

// ---------------------------------------------------------------------------------------------
// Learning review

/// Lower-case words only, so "Thresholds, set early" and "thresholds set early" compare equal.
fn normal(s: &str) -> String {
    tokens(s)
        .into_iter()
        .map(|t| t.word)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Assistant text on record: every answer and every suggestion (deleted sessions have none).
fn assistant_texts(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut st = conn.prepare(
        "SELECT session_id, content FROM ai_messages WHERE role = 'assistant' AND content IS NOT NULL ORDER BY created_at, id",
    )?;
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (s, t) = r?;
        out.push((s, normal(&t)));
    }
    let mut st = conn.prepare(
        "SELECT session_id, COALESCE(text, '') || ' ' || COALESCE(modified_text, '') FROM ai_suggestions ORDER BY created_at, id",
    )?;
    for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
        let (s, t) = r?;
        out.push((s, normal(&t)));
    }
    Ok(out)
}

fn claim_item(c: &ClaimView, detail: String) -> ReviewItem {
    ReviewItem {
        kind: ReviewItemKind::Claim,
        id: c.id.to_string(),
        text: c.text.clone(),
        detail: Some(detail),
        claim_kind: Some(c.kind),
        asset_id: None,
        document_id: None,
        segment_id: None,
        opens: None,
    }
}

fn standing_words(c: &ClaimView) -> String {
    let s = &c.standing;
    let mut w = vec![if s.evidence == 0 {
        "rests on no evidence".to_string()
    } else {
        format!(
            "rests on {} from {}",
            plural(s.evidence as usize, "piece of evidence", "pieces of evidence"),
            plural(s.sources as usize, "source", "sources")
        )
    }];
    if s.contested {
        w.push("contested".into());
    }
    if s.unanswered_challenges > 0 {
        w.push(format!(
            "{} not answered",
            plural(s.unanswered_challenges as usize, "challenge", "challenges")
        ));
    }
    if s.tentative {
        w.push("tentative".into());
    }
    if s.gaps.is_empty() {
        w.push("nothing missing found".into());
    } else {
        w.push(format!("still needs: {}", s.gaps.join("; ")));
    }
    let mut out = w.join(", ");
    if let Some(f) = out.get_mut(0..1) {
        f.make_ascii_uppercase();
    }
    out
}

/// One paper as saved: document id, name, and (segment id, text) per passage.
type PaperText = (String, String, Vec<(String, String)>);

/// The project's papers (not archived) as saved.
fn paper_texts(conn: &Connection) -> rusqlite::Result<Vec<PaperText>> {
    let mut out = Vec::new();
    for d in crate::documents::list(conn)? {
        if d.status == csm::DocumentStatus::Archived {
            continue;
        }
        if let Some(v) = crate::documents::get(conn, d.id)? {
            out.push((
                d.id.to_string(),
                d.name.clone(),
                crate::documents::text_segments(&v.body),
            ));
        }
    }
    Ok(out)
}

/// Where a concept was met, for the review.
fn met_words(c: &ConceptView) -> String {
    match (&c.origin_words, c.origin_basis) {
        (Some(w), Some(Basis::Observed)) => format!("met in {w} (checked by Folio)"),
        (Some(w), _) => format!("met in {w} (you said so)"),
        (None, _) => "where you met it is not recorded".into(),
    }
}

/// Concepts whose term is in a paper (with the first passage) and the rest.
fn concepts_in_paper(
    conn: &Connection,
    learning: &LearningView,
) -> rusqlite::Result<(Vec<ReviewItem>, Vec<ReviewItem>)> {
    let papers = paper_texts(conn)?;
    let (mut used, mut unused) = (Vec::new(), Vec::new());
    for c in &learning.concepts {
        let mut count = 0u32;
        let mut first: Option<(String, String)> = None;
        let mut names: Vec<String> = Vec::new();
        for (doc, name, segs) in &papers {
            let mut here = 0;
            for (seg, text) in segs {
                let (n, _) = occurrences(text, &c.term);
                if n > 0 && first.is_none() {
                    first = Some((doc.clone(), seg.clone()));
                }
                here += n;
            }
            if here > 0 {
                count += here;
                names.push(format!("“{name}”"));
            }
        }
        let mut item = ReviewItem::new(ReviewItemKind::Concept, c.id.to_string(), c.term.clone(), None);
        let met = met_words(c);
        match first {
            Some((doc, seg)) => {
                item.detail = Some(format!(
                    "Used {} in {} · {met}",
                    plural(count as usize, "time", "times"),
                    names.join(", ")
                ));
                item.document_id = Some(doc);
                item.segment_id = Some(seg);
                used.push(item);
            }
            None => {
                let mut d = met;
                if let Some(f) = d.get_mut(0..1) {
                    f.make_ascii_uppercase();
                }
                if c.definition.trim().is_empty() {
                    d.push_str(" · not defined in your own words yet");
                }
                item.detail = Some(d);
                unused.push(item);
            }
        }
    }
    Ok((used, unused))
}

/// Links in force, drawn by the student (first) and the assistant's suggestions the student
/// accepted (second). Claim links: the student's when no session suggested them.
fn own_links(learning: &LearningView, claims: &[ClaimView]) -> (Vec<ReviewItem>, Vec<ReviewItem>) {
    let label: HashMap<String, String> = claims
        .iter()
        .map(|c| (c.id.to_string(), clip(&c.text, 80)))
        .chain(
            learning
                .concepts
                .iter()
                .map(|c| (c.id.to_string(), c.term.clone())),
        )
        .chain(
            learning
                .questions
                .iter()
                .map(|q| (q.id.to_string(), clip(&q.text, 80))),
        )
        .collect();
    let name = |id: &str| label.get(id).cloned().unwrap_or_else(|| id.to_string());
    let (mut own, mut accepted) = (Vec::new(), Vec::new());
    for c in claims.iter().filter(|c| !c.withdrawn) {
        for l in c.links.iter().filter(|l| l.state == EvidenceState::Accepted) {
            let (what, from) = match &l.target {
                LinkTarget::Claim { id } => ("Claim", name(&id.to_string())),
                LinkTarget::Evidence { .. } => ("Evidence", "a piece of evidence".to_string()),
            };
            let verb = match l.relation {
                ClaimRelation::Supports => "supports",
                ClaimRelation::Challenges => "challenges",
                ClaimRelation::Qualifies => "qualifies",
                ClaimRelation::RestsOn => "is a ground for",
            };
            let mut item = ReviewItem::new(
                ReviewItemKind::Link,
                l.id.to_string(),
                format!("{from} {verb} “{}”", clip(&c.text, 80)),
                Some(format!("{what} → claim")),
            );
            item.opens = Some(c.id.to_string());
            if l.suggested_by.is_some() {
                item.detail = Some(format!(
                    "{what} → claim · the assistant suggested it; you accepted it"
                ));
                accepted.push(item);
            } else {
                own.push(item);
            }
        }
    }
    let all = learning
        .concepts
        .iter()
        .flat_map(|c| c.links.iter())
        .chain(learning.questions.iter().flat_map(|q| q.links.iter()));
    for l in all.filter(|l| l.counts()) {
        let verb = match (l.role, l.relation) {
            (LearningLinkRole::Defines, _) => "is defined by".to_string(),
            (LearningLinkRole::About, _) => "is about".to_string(),
            (LearningLinkRole::Related, Some(r)) => r.words().to_string(),
            (LearningLinkRole::Related, None) => "is related to".to_string(),
        };
        let target = match l.target_kind {
            LearningTargetKind::Evidence => "a passage of a source".to_string(),
            LearningTargetKind::Source => "a source".to_string(),
            _ => format!("“{}”", name(&l.target_id)),
        };
        let mut item = ReviewItem::new(
            ReviewItemKind::Link,
            l.id.to_string(),
            format!("“{}” {verb} {target}", name(&l.from_id)),
            Some(if l.from_id.starts_with("cpt_") {
                "Concept link".into()
            } else {
                "Question link".into()
            }),
        );
        item.opens = Some(l.from_id.clone());
        if l.suggested_by.is_some() {
            item.detail = Some(format!(
                "{} · the assistant suggested it; you accepted it",
                item.detail.clone().unwrap_or_default()
            ));
            accepted.push(item);
        } else {
            own.push(item);
        }
    }
    (own, accepted)
}

/// The learning review: the spec's questions answered from the record.
pub fn review(conn: &Connection) -> rusqlite::Result<LearningReview> {
    let learning: LearningView = crate::learning::view(conn)?;
    let lib = Lib::load(conn)?;
    let ev: HashMap<String, EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .map(|e| (e.id.to_string(), e))
        .collect();
    let claims = crate::claims::list(conn)?;
    let live: Vec<&ClaimView> = claims.iter().filter(|c| !c.withdrawn).collect();
    let n_entries = |k: LearningKind| learning.entries.iter().filter(|e| e.kind == k).count();
    let mut sections = Vec::new();

    // 1. What have I learned so far?
    let revised = learning.concepts.iter().filter(|c| !c.earlier.is_empty()).count();
    let answered: Vec<_> = learning
        .questions
        .iter()
        .filter(|q| q.status == QuestionStatus::Answered)
        .collect();
    let mut items: Vec<ReviewItem> = learning
        .entries
        .iter()
        .filter(|e| e.kind == LearningKind::Misconception)
        .map(|e| ReviewItem {
            kind: ReviewItemKind::Entry,
            id: e.id.to_string(),
            text: e.text.clone(),
            detail: e.before.as_ref().map(|b| format!("You used to think: {b}")),
            claim_kind: None,
            asset_id: None,
            document_id: None,
            segment_id: None,
            opens: None,
        })
        .collect();
    items.extend(answered.iter().map(|q| ReviewItem {
        kind: ReviewItemKind::Question,
        id: q.id.to_string(),
        text: q.text.clone(),
        detail: Some(match &q.note {
            Some(n) => format!("Answered: {n}"),
            None => "Answered".into(),
        }),
        claim_kind: None,
        asset_id: None,
        document_id: None,
        segment_id: None,
        opens: None,
    }));
    if let Some(p) = learning
        .entries
        .iter()
        .rev()
        .find(|e| e.kind == LearningKind::Position)
    {
        items.push(ReviewItem {
            kind: ReviewItemKind::Entry,
            id: p.id.to_string(),
            text: p.text.clone(),
            detail: Some("Where you last said you stand".into()),
            claim_kind: None,
            asset_id: None,
            document_id: None,
            segment_id: None,
            opens: None,
        });
    }
    sections.push(ReviewSection {
        topic: ReviewTopic::Learned,
        question: "What have I learned so far?".into(),
        summary: format!(
            "You defined {} in your own words{}, corrected {}, answered {} and wrote {} and {}.",
            plural(learning.concepts.len(), "concept", "concepts"),
            if revised > 0 {
                format!(" ({revised} revised)")
            } else {
                String::new()
            },
            plural(
                n_entries(LearningKind::Misconception),
                "misunderstanding",
                "misunderstandings"
            ),
            plural(answered.len(), "question", "questions"),
            plural(n_entries(LearningKind::Reflection), "reflection", "reflections"),
            plural(n_entries(LearningKind::Position), "position", "positions"),
        ),
        rule: "Read from your learning record: what you wrote, never inferred.".into(),
        items,
    });

    // 2. Concepts explained in the student's own words.
    let self_checks = |id: &str| {
        learning
            .entries
            .iter()
            .filter(|e| {
                e.kind == LearningKind::SelfCheck
                    && e.concept_id.map(|c| c.to_string()).as_deref() == Some(id)
            })
            .count()
    };
    let items: Vec<ReviewItem> = learning
        .concepts
        .iter()
        .map(|c| {
            let id = c.id.to_string();
            let live_links: Vec<_> = c.links.iter().filter(|l| l.counts()).collect();
            let defs = live_links
                .iter()
                .filter(|l| l.role == LearningLinkRole::Defines)
                .count();
            let cl = live_links
                .iter()
                .filter(|l| l.target_kind == LearningTargetKind::Claim)
                .count();
            let srcs = concept_sources(c, &ev, &lib).len();
            let mut d = vec![if c.definition.trim().is_empty() {
                "Not defined in your own words yet".to_string()
            } else {
                format!("Your definition: {}", clip(&c.definition, 200))
            }];
            if !c.earlier.is_empty() {
                d.push(format!("revised {}", plural(c.earlier.len(), "time", "times")));
            }
            d.push(format!(
                "linked to {}, {} and {}",
                plural(srcs, "source", "sources"),
                plural(defs, "definition from a source", "definitions from sources"),
                plural(cl, "claim", "claims")
            ));
            let sc = self_checks(&id);
            if sc > 0 {
                d.push(format!(
                    "{} in your own words",
                    plural(sc, "self-check", "self-checks")
                ));
            }
            ReviewItem {
                kind: ReviewItemKind::Concept,
                id,
                text: c.term.clone(),
                detail: Some(d.join(" · ")),
                claim_kind: None,
                asset_id: None,
                document_id: None,
                segment_id: None,
                opens: None,
            }
        })
        .collect();
    let defined = learning
        .concepts
        .iter()
        .filter(|c| !c.definition.trim().is_empty())
        .count();
    let with_sources = learning
        .concepts
        .iter()
        .filter(|c| !concept_sources(c, &ev, &lib).is_empty())
        .count();
    sections.push(ReviewSection {
        topic: ReviewTopic::Concepts,
        question: "Which concepts have I explained in my own words?".into(),
        summary: format!(
            "{} with your own definition{}; {} linked to a source.",
            plural(defined, "concept", "concepts"),
            if defined < learning.concepts.len() {
                format!(
                    " ({} still to define)",
                    learning.concepts.len() - defined
                )
            } else {
                String::new()
            },
            with_sources
        ),
        rule: "Folio cannot tell whether you understand something. It lists the concepts you defined yourself, how often you revised them, and what you linked them to.".into(),
        items,
    });

    // 2b. Concepts used in the paper, and where each was met; concepts met but not used.
    let (used, unused) = concepts_in_paper(conn, &learning)?;
    let n_used = used.len();
    sections.push(ReviewSection {
        topic: ReviewTopic::ConceptsUsed,
        question: "Which concepts have I used in my paper, and where did I meet them?".into(),
        summary: format!(
            "{} of {} {} in your paper.",
            n_used,
            plural(learning.concepts.len(), "concept", "concepts"),
            if n_used == 1 { "is" } else { "are" }
        ),
        rule: "Folio looks for each concept's term in your papers' saved text as whole words, ignoring case, and shows where you marked it as met. Using a word is not the same as explaining it: that is for you to judge.".into(),
        items: used,
    });
    sections.push(ReviewSection {
        topic: ReviewTopic::ConceptsUnused,
        question: "Which concepts have I met but not used yet?".into(),
        summary: format!(
            "{} not in your paper yet.",
            plural(unused.len(), "concept is", "concepts are")
        ),
        rule: "Concepts whose term Folio does not find in your papers' saved text (whole words, ignoring case). Not every concept belongs in the paper.".into(),
        items: unused,
    });

    // 2c. Links the student drew themselves (accepted suggestions listed apart).
    let (own, accepted) = own_links(&learning, &claims);
    let n_own = own.len();
    let n_acc = accepted.len();
    let mut items = own;
    items.extend(accepted);
    sections.push(ReviewSection {
        topic: ReviewTopic::OwnLinks,
        question: "Which links have I drawn myself?".into(),
        summary: format!(
            "{} you drew yourself; {} the assistant suggested and you accepted (listed after yours).",
            plural(n_own, "link", "links"),
            n_acc
        ),
        rule: "Links between claims, evidence, concepts and questions that are in force, with who drew each as the record has it. Waiting suggestions and removed links are not counted.".into(),
        items,
    });

    // 3. Conclusions and whether the research supports them.
    let concluding = |k: ClaimKind| {
        matches!(
            k,
            ClaimKind::Argument | ClaimKind::Inference | ClaimKind::Synthesis | ClaimKind::Interpretation
        )
    };
    let conclusions: Vec<&&ClaimView> = live.iter().filter(|c| concluding(c.kind)).collect();
    let supported = conclusions
        .iter()
        .filter(|c| {
            c.standing.evidence > 0 && c.standing.gaps.is_empty() && c.standing.unanswered_challenges == 0
        })
        .count();
    sections.push(ReviewSection {
        topic: ReviewTopic::Conclusions,
        question: "Which conclusions are supported by my research?".into(),
        summary: format!(
            "{} of {} rest on accepted evidence with nothing missing found and no unanswered challenge.",
            supported,
            plural(conclusions.len(), "conclusion", "conclusions")
        ),
        rule: "Your arguments, inferences, syntheses and interpretations, with the standing the Claims panel computes from your links.".into(),
        items: conclusions.iter().map(|c| claim_item(c, standing_words(c))).collect(),
    });

    // 4. Assumptions not yet examined.
    let unexamined: Vec<&&ClaimView> = live
        .iter()
        .filter(|c| c.kind == ClaimKind::Assumption)
        .filter(|c| {
            !c.links.iter().any(|l| {
                l.state == EvidenceState::Accepted
                    && matches!(
                        l.relation,
                        ClaimRelation::Supports | ClaimRelation::RestsOn | ClaimRelation::Challenges
                    )
            })
        })
        .collect();
    let assumptions = live.iter().filter(|c| c.kind == ClaimKind::Assumption).count();
    sections.push(ReviewSection {
        topic: ReviewTopic::Assumptions,
        question: "What assumptions still need examination?".into(),
        summary: format!(
            "{} of {} have nothing linked yet: no evidence or claim supports, grounds or challenges them.",
            unexamined.len(),
            plural(assumptions, "assumption", "assumptions")
        ),
        rule: "Claims you marked as assumptions with no accepted supporting, grounding or challenging link."
            .into(),
        items: unexamined
            .iter()
            .map(|c| claim_item(c, "Not examined yet: link evidence for or against it".into()))
            .collect(),
    });

    // 5. Arguments developed independently.
    let ai = assistant_texts(conn)?;
    let mut independent = Vec::new();
    let mut matched = Vec::new();
    for c in live
        .iter()
        .filter(|c| c.kind == ClaimKind::Argument && c.kind_basis == Basis::Declared)
    {
        let words = normal(&c.text);
        let hit = (words.chars().count() >= 20)
            .then(|| ai.iter().find(|(_, t)| t.contains(&words)))
            .flatten();
        match hit {
            Some((session, _)) => matched.push(claim_item(
                c,
                format!("Its words match an assistant answer or suggestion (session {session}), so it is not listed as developed on your own"),
            )),
            None => independent.push(claim_item(
                c,
                format!("Written by you; its words match no assistant answer or suggestion on record. {}", standing_words(c)),
            )),
        }
    }
    let deleted: i64 = conn.query_row(
        "SELECT COUNT(*) FROM ai_sessions WHERE deleted_at IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    let n_ind = independent.len();
    let n_match = matched.len();
    independent.extend(matched);
    sections.push(ReviewSection {
        topic: ReviewTopic::Independent,
        question: "Which arguments have I developed independently?".into(),
        summary: format!(
            "{} you wrote yourself; {} whose words match the assistant's.",
            plural(n_ind, "argument", "arguments"),
            n_match
        ),
        rule: format!(
            "Claims you marked as your own argument, compared word for word with every assistant answer and suggestion on record. Folio never guesses authorship from writing style.{}",
            if deleted > 0 {
                format!(" {} deleted, so {} cannot be compared.", plural(deleted as usize, "AI session was", "AI sessions were"), if deleted == 1 { "its words" } else { "their words" })
            } else {
                String::new()
            }
        ),
        items: independent,
    });

    // 6. Open questions and uncertainties.
    let open: Vec<_> = learning
        .questions
        .iter()
        .filter(|q| q.status == QuestionStatus::Open)
        .collect();
    let uncertain = open.iter().filter(|q| q.kind == InquiryKind::Uncertainty).count();
    sections.push(ReviewSection {
        topic: ReviewTopic::Open,
        question: "What questions and uncertainties are still open?".into(),
        summary: format!(
            "{} and {} still open.",
            plural(open.len() - uncertain, "question", "questions"),
            plural(uncertain, "uncertainty", "uncertainties")
        ),
        rule: "The questions and uncertainties you added and have not marked answered or dropped.".into(),
        items: open
            .iter()
            .map(|q| ReviewItem {
                kind: ReviewItemKind::Question,
                id: q.id.to_string(),
                text: q.text.clone(),
                detail: Some(
                    if q.kind == InquiryKind::Uncertainty {
                        "Still uncertain"
                    } else {
                        "Open question"
                    }
                    .into(),
                ),
                claim_kind: None,
                asset_id: None,
                document_id: None,
                segment_id: None,
                opens: None,
            })
            .collect(),
    });

    // 7. What to study further: sources unread or set aside, concepts with no source, gaps.
    let mut items = Vec::new();
    for u in crate::provenance::source_use(conn)? {
        let a = u.asset_id.to_string();
        let key = lib.key_of_asset.get(&a).cloned().unwrap_or_else(|| a.clone());
        let why = match (&u.set_aside, u.opened) {
            (Some(r), _) => format!("Set aside: {r}"),
            (None, 0) => "Not opened in Folio yet".into(),
            _ => continue,
        };
        items.push(ReviewItem {
            kind: ReviewItemKind::Source,
            id: key.clone(),
            text: lib.label(&key),
            detail: Some(why),
            claim_kind: None,
            asset_id: Some(a),
            document_id: None,
            segment_id: None,
            opens: None,
        });
    }
    let unread = items.len();
    for c in learning
        .concepts
        .iter()
        .filter(|c| concept_sources(c, &ev, &lib).is_empty())
    {
        items.push(ReviewItem {
            kind: ReviewItemKind::Concept,
            id: c.id.to_string(),
            text: c.term.clone(),
            detail: Some("Linked to no source yet".into()),
            claim_kind: None,
            asset_id: None,
            document_id: None,
            segment_id: None,
            opens: None,
        });
    }
    let lonely = items.len() - unread;
    for c in live
        .iter()
        .filter(|c| !c.standing.gaps.is_empty() && !c.standing.tentative)
    {
        items.push(claim_item(
            c,
            format!("Still needs: {}", c.standing.gaps.join("; ")),
        ));
    }
    let gaps = items.len() - unread - lonely;
    sections.push(ReviewSection {
        topic: ReviewTopic::FurtherStudy,
        question: "What areas should I study further?".into(),
        summary: format!(
            "{} not opened or set aside, {} with no source, {} with gaps.",
            plural(unread, "source", "sources"),
            plural(lonely, "concept", "concepts"),
            plural(gaps, "claim", "claims")
        ),
        rule: "Places the record shows are thin: sources you have not opened in Folio or set aside, concepts linked to no source, and claims whose standing lists gaps. Your open questions are above.".into(),
        items,
    });

    Ok(LearningReview {
        sections,
        reflections: learning
            .entries
            .iter()
            .filter(|e| e.kind == LearningKind::Reflection)
            .cloned()
            .collect(),
        shared_in_reports: learning.review_shared,
        person: None,
        people: Vec::new(),
    })
}

/// The learning review as report blocks, when the student chose to include it; else nothing.
pub fn report_blocks(conn: &Connection) -> rusqlite::Result<Vec<Block>> {
    if !crate::learning::review_shared(conn)? {
        return Ok(Vec::new());
    }
    let r = review(conn)?;
    let mut b = vec![
        Block::H(2, "Learning review (included by the student)".into()),
        Block::P(
            "The student's own learning record and Folio's counts from it. A learning aid, not a grade or a measure of mastery."
                .into(),
        ),
    ];
    const MAX: usize = 25;
    for s in &r.sections {
        b.push(Block::H(3, s.question.clone()));
        b.push(Block::P(format!("{} ({})", s.summary, s.rule)));
        if !s.items.is_empty() {
            let mut lines: Vec<String> = s
                .items
                .iter()
                .take(MAX)
                .map(|i| match &i.detail {
                    Some(d) => format!("{} — {d}", i.text),
                    None => i.text.clone(),
                })
                .collect();
            if s.items.len() > MAX {
                lines.push(format!("… and {} more.", s.items.len() - MAX));
            }
            b.push(Block::Bullets(lines));
        }
    }
    b.push(Block::H(3, "The student's reflections".into()));
    b.push(if r.reflections.is_empty() {
        Block::P("No reflections written.".into())
    } else {
        Block::Bullets(
            r.reflections
                .iter()
                .map(|e| format!("{}: {}", crate::provreport::when(e.created_at), e.text))
                .collect(),
        )
    });
    Ok(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terms_are_words_and_phrases_in_one_clause() {
        let (c, total) = term_counts("Autonomous systems decide. Autonomous systems, again; the systems");
        assert_eq!(total, 8);
        assert_eq!(c["autonomous"].0, 2);
        assert_eq!(c["systems"].0, 3);
        assert_eq!(c["autonomous systems"].0, 2);
        // No phrase across a clause break, no stop words.
        assert!(!c.contains_key("systems again") && !c.contains_key("the"));
        assert!(!c.contains_key("decide autonomous"));
        assert_eq!(c["autonomous"].1, 0, "first place, in characters");
    }

    #[test]
    fn occurrences_count_whole_words_ignoring_case() {
        assert_eq!(
            occurrences("A Threshold; thresholds, threshold.", "threshold"),
            (2, Some(2))
        );
        assert_eq!(
            occurrences("set the kill chain early. Kill chain!", "kill chain").0,
            2
        );
        assert_eq!(occurrences("anything", "").0, 0);
    }

    #[test]
    fn normal_form_ignores_case_and_punctuation() {
        assert_eq!(normal("Thresholds, set EARLY!"), normal("thresholds set early"));
    }
}

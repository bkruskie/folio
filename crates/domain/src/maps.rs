//! `maps` domain module: the research visualizations (Phase 5), read-only.
//!
//! Four views of records other modules own, built by code with stated rules and no model:
//!
//! * **Evidence map** ([`evidence_map`]): claims, the evidence and claims that bear on them
//!   (supports, challenges, qualifies, rests on), and the sources the evidence was taken from.
//! * **Argument map** ([`argument_map`]): claims by kind and how they bear on one another.
//! * **Source map** ([`source_map`]): the paper's sections (its headings) and the sources their
//!   citations reach, directly, through evidence or through a cited claim.
//! * **Contribution timeline** ([`timeline`]): writing changes by declared origin, imports,
//!   evidence, AI sessions, milestones and work sessions.
//!
//! Rules that keep the maps honest:
//! * Every node is an existing record and carries its id; nothing is added that is not stored.
//! * Every edge carries its basis. The assistant's proposed links are `suggested` and stay so
//!   until the student accepts them; rejected links are not drawn.
//! * Contested claims, unanswered challenges and gaps come from the claim's computed standing
//!   ([`crate::claims::standing`]), so the map and the claims panel never disagree.
//! * Output order is fixed (records in creation order, ties by id), so the same project always
//!   gives the same JSON.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use serde_json::Value;

use csm::{
    Basis, ChangeOrigin, ClaimLinkView, ClaimRelation, ClaimView, EdgeAuthor, EvidenceAuthor, EvidenceKind,
    EvidenceState, EvidenceView, LinkTarget, MapEdge, MapFlag, MapGraph, MapLane, MapLinkKind, MapNode,
    MapNodeKind, MapRelation, MapTimeline, MapTimelineItem, OriginCount, SegmentChange, SourceView,
    TimestampMs, WritingOrigin,
};

/// Writing changes kept on the timeline by default (the newest).
pub const DEFAULT_WRITING_LIMIT: u32 = 3_000;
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

fn relation(r: ClaimRelation) -> MapRelation {
    match r {
        ClaimRelation::Supports => MapRelation::Supports,
        ClaimRelation::Challenges => MapRelation::Challenges,
        ClaimRelation::Qualifies => MapRelation::Qualifies,
        ClaimRelation::RestsOn => MapRelation::RestsOn,
    }
}

fn target_id(t: &LinkTarget) -> (bool, String) {
    match t {
        LinkTarget::Evidence { id } => (true, id.to_string()),
        LinkTarget::Claim { id } => (false, id.to_string()),
    }
}

// ---------------------------------------------------------------------------------------------
// Sources and files

/// The registry and the imported files, with how evidence reaches them.
struct Library {
    sources: Vec<SourceView>,
    /// Files with no source registered for them: (id, name).
    files: Vec<(String, String)>,
    names: HashMap<String, String>,
    /// File → the first source registered for it.
    source_of_file: HashMap<String, String>,
    set_aside: HashMap<String, String>,
}

impl Library {
    fn load(conn: &Connection) -> rusqlite::Result<Self> {
        let sources = crate::research::sources(conn)?;
        let mut source_of_file = HashMap::new();
        for s in &sources {
            if let Some(a) = &s.asset_id {
                source_of_file
                    .entry(a.to_string())
                    .or_insert_with(|| s.id.to_string());
            }
        }
        let mut files = Vec::new();
        let mut names = HashMap::new();
        for a in crate::assets::list(conn)? {
            let id = a.id.to_string();
            names.insert(id.clone(), a.name.clone());
            if !source_of_file.contains_key(&id) {
                files.push((id, a.name));
            }
        }
        let mut st = conn.prepare("SELECT asset_id, reason FROM source_status ORDER BY asset_id")?;
        let set_aside = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<Result<HashMap<String, String>, _>>()?;
        Ok(Self {
            sources,
            files,
            names,
            source_of_file,
            set_aside,
        })
    }

    /// The source (or, failing that, the file) a piece of evidence was taken from.
    fn key_of(&self, e: &EvidenceView) -> Option<String> {
        if let Some(s) = &e.source_id {
            return Some(s.to_string());
        }
        let a = e.asset_id.as_ref()?.to_string();
        Some(self.source_of_file.get(&a).cloned().unwrap_or(a))
    }

    /// The node for a source or file key, from its stored fields only.
    fn node(&self, key: &str) -> Option<MapNode> {
        if let Some(s) = self.sources.iter().find(|s| s.id.to_string() == key) {
            let mut n = node(
                key,
                MapNodeKind::Source,
                s.fields
                    .title
                    .as_deref()
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| clip(t, LABEL))
                    .unwrap_or_else(|| "Untitled source".into()),
            );
            let who = match s.fields.authors.as_slice() {
                [] => None,
                [a] => Some(a.family.clone()),
                [a, b] => Some(format!("{} and {}", a.family, b.family)),
                [a, ..] => Some(format!("{} et al.", a.family)),
            };
            n.detail = match (who, s.fields.issued.as_deref()) {
                (Some(w), Some(y)) => Some(format!("{w}, {y}")),
                (Some(w), None) => Some(w),
                (None, Some(y)) => Some(y.to_string()),
                (None, None) => None,
            };
            n.asset_id = s.asset_id.map(|a| a.to_string());
            if n.asset_id
                .as_ref()
                .is_some_and(|a| self.set_aside.contains_key(a))
            {
                n.flags.push(MapFlag::SetAside);
            }
            // A user-generated or contested source says so on every map.
            for m in &s.marks {
                n.flags.push(match m {
                    csm::SourceMark::UserGenerated => MapFlag::UserGenerated,
                    csm::SourceMark::Contested => MapFlag::SourceContested,
                });
            }
            return Some(n);
        }
        let name = self.names.get(key)?;
        let mut n = node(key, MapNodeKind::File, clip(name, LABEL));
        n.detail = Some("File with no source details yet".into());
        n.asset_id = Some(key.to_string());
        if self.set_aside.contains_key(key) {
            n.flags.push(MapFlag::SetAside);
        }
        Some(n)
    }

    /// Every source in registry order, then every file without one.
    fn all_keys(&self) -> Vec<String> {
        self.sources
            .iter()
            .map(|s| s.id.to_string())
            .chain(self.files.iter().map(|(id, _)| id.clone()))
            .collect()
    }
}

// ---------------------------------------------------------------------------------------------
// Claims and evidence

fn kind_word(k: EvidenceKind) -> &'static str {
    match k {
        EvidenceKind::Quote => "Quote",
        EvidenceKind::Paraphrase => "Paraphrase",
        EvidenceKind::Statistic => "Statistic",
        EvidenceKind::Figure => "Figure",
        EvidenceKind::Observation => "Your observation",
    }
}

fn evidence_node(e: &EvidenceView, used: bool) -> MapNode {
    let id = e.id.to_string();
    let words = if e.kind == EvidenceKind::Observation {
        clip(&e.text, LABEL)
    } else {
        format!("“{}”", clip(&e.text, LABEL))
    };
    let mut n = node(&id, MapNodeKind::Evidence, words);
    let place = e.locator.map(|l| match l.page {
        Some(p) => format!("page {p}"),
        None if l.line_start == l.line_end => format!("line {}", l.line_start),
        None => format!("lines {}–{}", l.line_start, l.line_end),
    });
    n.detail = Some(match place {
        Some(p) => format!("{} · {p}", kind_word(e.kind)),
        None => kind_word(e.kind).to_string(),
    });
    n.asset_id = e.asset_id.map(|a| a.to_string());
    n.locator = e.locator;
    n.basis = Some(match e.state {
        EvidenceState::Accepted if e.asset_id.is_some() && e.locator.is_some() => Basis::Observed,
        EvidenceState::Accepted => Basis::Declared,
        _ => Basis::Suggested,
    });
    if e.state == EvidenceState::Proposed {
        n.flags.push(MapFlag::Proposed);
    }
    match e.quote_check {
        Some(csm::QuoteCheck::Found) => n.flags.push(MapFlag::QuoteFound),
        Some(csm::QuoteCheck::NotFound) => n.flags.push(MapFlag::QuoteNotFound),
        None => {}
    }
    if e.kind == EvidenceKind::Observation {
        n.flags.push(MapFlag::OwnObservation);
    }
    if !used && e.state == EvidenceState::Accepted {
        n.flags.push(MapFlag::Unused);
    }
    n
}

fn claim_node(c: &ClaimView, counter: bool) -> MapNode {
    let id = c.id.to_string();
    let mut n = node(&id, MapNodeKind::Claim, clip(&c.text, LABEL));
    n.claim_kind = Some(c.kind);
    n.basis = Some(c.kind_basis);
    let s = &c.standing;
    n.detail = Some(if s.evidence == 0 {
        "Rests on no evidence".into()
    } else {
        format!(
            "Rests on {} evidence from {} {}",
            s.evidence,
            s.sources,
            if s.sources == 1 { "source" } else { "sources" }
        )
    });
    if c.withdrawn {
        n.flags.push(MapFlag::Withdrawn);
    }
    if s.contested {
        n.flags.push(MapFlag::Contested);
    }
    if s.unanswered_challenges > 0 {
        n.flags.push(MapFlag::UnansweredChallenge);
    }
    if s.tentative {
        n.flags.push(MapFlag::Tentative);
    }
    if c.kind_basis == Basis::Suggested {
        n.flags.push(MapFlag::KindSuggested);
    }
    if counter {
        n.flags.push(MapFlag::Counterargument);
    }
    if !s.gaps.is_empty() {
        n.flags.push(MapFlag::Gap);
        n.gaps = s.gaps.clone();
    }
    n
}

/// Live links: proposed (suggested) and accepted, never rejected.
fn live(l: &ClaimLinkView) -> bool {
    l.state != EvidenceState::Rejected
}

/// The claim edges (target → claim), in claim then link order, with unanswered challenges marked
/// by the same rule as the claim's standing (`claims::standing`): a link on X pointing at Y with
/// `challenges` reads "Y challenges X", and a challenge from claim B is answered when B itself
/// carries an accepted challenge from a claim (someone challenged the challenger).
fn claim_edges(claims: &[ClaimView], keep: impl Fn(bool, &str) -> bool) -> Vec<MapEdge> {
    let challenged: HashSet<String> = claims
        .iter()
        .filter(|c| {
            c.links.iter().any(|l| {
                l.state == EvidenceState::Accepted
                    && l.relation == ClaimRelation::Challenges
                    && matches!(l.target, LinkTarget::Claim { .. })
            })
        })
        .map(|c| c.id.to_string())
        .collect();
    let mut out = Vec::new();
    for c in claims {
        let cid = c.id.to_string();
        for l in c.links.iter().filter(|l| live(l)) {
            let (is_ev, tid) = target_id(&l.target);
            if !keep(is_ev, &tid) {
                continue;
            }
            // A challenge from evidence is answered when the student qualifies the challenged
            // claim with another claim (as in the standing).
            let unanswered = l.state == EvidenceState::Accepted
                && l.relation == ClaimRelation::Challenges
                && if is_ev {
                    !c.links.iter().any(|q| {
                        q.state == EvidenceState::Accepted
                            && q.relation == ClaimRelation::Qualifies
                            && matches!(q.target, LinkTarget::Claim { .. })
                    })
                } else {
                    !challenged.contains(&tid)
                };
            out.push(MapEdge {
                id: l.id.to_string(),
                from: tid,
                to: cid.clone(),
                relation: relation(l.relation),
                // Accepted links are declared; a proposal stays a suggestion.
                basis: if l.state == EvidenceState::Accepted {
                    l.basis
                } else {
                    Basis::Suggested
                },
                reason: l.reason.clone(),
                count: 1,
                via: None,
                unanswered,
                drawn_by: Some(match (l.suggested_by.is_some(), l.state) {
                    (false, _) => EdgeAuthor::Student,
                    (true, EvidenceState::Accepted) => EdgeAuthor::AssistantAccepted,
                    (true, _) => EdgeAuthor::Assistant,
                }),
                link_kind: Some(MapLinkKind::Claim),
                concept_relation: None,
            });
        }
    }
    out
}

/// Claims that the student counts (not withdrawn), plus withdrawn claims something still points
/// at, so no live link is left dangling or hidden.
fn claims_to_draw(all: &[ClaimView]) -> (Vec<ClaimView>, HashSet<String>) {
    let mut wanted: HashSet<String> = all
        .iter()
        .filter(|c| !c.withdrawn)
        .map(|c| c.id.to_string())
        .collect();
    for c in all.iter().filter(|c| !c.withdrawn) {
        for l in c.links.iter().filter(|l| live(l)) {
            if let LinkTarget::Claim { id } = &l.target {
                wanted.insert(id.to_string());
            }
        }
    }
    let drawn: Vec<ClaimView> = all
        .iter()
        .filter(|c| wanted.contains(&c.id.to_string()))
        .cloned()
        .collect();
    (drawn, wanted)
}

/// Claims that challenge another claim (accepted): drawn as counterarguments.
fn counterarguments(claims: &[ClaimView]) -> HashSet<String> {
    let mut out = HashSet::new();
    for c in claims.iter().filter(|c| !c.withdrawn) {
        for l in &c.links {
            if l.state == EvidenceState::Accepted && l.relation == ClaimRelation::Challenges {
                if let LinkTarget::Claim { id } = &l.target {
                    out.insert(id.to_string());
                }
            }
        }
    }
    out
}

fn suggestion_note(edges: &[MapEdge], notes: &mut Vec<String>) {
    let n = edges
        .iter()
        .filter(|e| e.basis == Basis::Suggested && e.relation != MapRelation::TakenFrom)
        .count();
    if n > 0 {
        notes.push(format!(
            "{n} {} the assistant's {}, drawn dashed: {} for nothing until you accept {}.",
            if n == 1 { "link is" } else { "links are" },
            if n == 1 { "suggestion" } else { "suggestions" },
            if n == 1 { "it counts" } else { "they count" },
            if n == 1 { "it" } else { "them" },
        ));
    }
}

/// Claims, the evidence and claims that bear on them, and the sources the evidence came from.
pub fn evidence_map(conn: &Connection) -> rusqlite::Result<MapGraph> {
    let lib = Library::load(conn)?;
    let all = crate::claims::list(conn)?;
    let (claims, drawn) = claims_to_draw(&all);
    let counter = counterarguments(&all);
    let evidence: Vec<EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .filter(|e| e.state != EvidenceState::Rejected)
        .collect();
    let ev_ids: HashSet<String> = evidence.iter().map(|e| e.id.to_string()).collect();
    let edges_c = claim_edges(&claims, |is_ev, id| {
        if is_ev {
            ev_ids.contains(id)
        } else {
            drawn.contains(id)
        }
    });
    let used: HashSet<&str> = edges_c.iter().map(|e| e.from.as_str()).collect();

    let mut nodes: Vec<MapNode> = claims
        .iter()
        .map(|c| claim_node(c, counter.contains(&c.id.to_string())))
        .collect();
    let mut edges = edges_c.clone();
    let mut keys: Vec<String> = Vec::new();
    for e in &evidence {
        let id = e.id.to_string();
        nodes.push(evidence_node(e, used.contains(id.as_str())));
        if let Some(k) = lib.key_of(e) {
            // The words were cut from that file by position (observed); otherwise the source was
            // named by whoever recorded the evidence (declared).
            let basis = if e.asset_id.is_some() && e.locator.is_some() {
                Basis::Observed
            } else {
                Basis::Declared
            };
            edges.push(MapEdge {
                id: format!("{id}>{k}"),
                from: id,
                to: k.clone(),
                relation: MapRelation::TakenFrom,
                basis: if e.state == EvidenceState::Accepted {
                    basis
                } else {
                    Basis::Suggested
                },
                reason: None,
                count: 1,
                via: None,
                unanswered: false,
                drawn_by: (basis == Basis::Observed).then_some(EdgeAuthor::Folio),
                link_kind: None,
                concept_relation: None,
            });
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    // Sources in registry order (then files), only those evidence was taken from.
    for k in lib.all_keys() {
        if keys.contains(&k) {
            if let Some(n) = lib.node(&k) {
                nodes.push(n);
            }
        }
    }
    let mut notes = Vec::new();
    if claims.is_empty() {
        notes.push("No claims yet. Add a claim and the evidence it rests on to see it here.".into());
    }
    if evidence.is_empty() {
        notes.push("No evidence yet. Save a passage from a source to see it here.".into());
    }
    suggestion_note(&edges, &mut notes);
    let proposed = evidence
        .iter()
        .filter(|e| e.state == EvidenceState::Proposed)
        .count();
    if proposed > 0 {
        notes.push(format!(
            "{proposed} {} evidence {} proposed and {} for you to accept or reject; drawn dashed.",
            if proposed == 1 { "piece of" } else { "pieces of" },
            if proposed == 1 { "was" } else { "were" },
            if proposed == 1 { "waits" } else { "wait" },
        ));
    }
    Ok(MapGraph { nodes, edges, notes })
}

/// Claims by kind and how they bear on one another (claim-to-claim links only).
pub fn argument_map(conn: &Connection) -> rusqlite::Result<MapGraph> {
    let all = crate::claims::list(conn)?;
    let (claims, drawn) = claims_to_draw(&all);
    let counter = counterarguments(&all);
    let nodes = claims
        .iter()
        .map(|c| claim_node(c, counter.contains(&c.id.to_string())))
        .collect();
    let edges = claim_edges(&claims, |is_ev, id| !is_ev && drawn.contains(id));
    let mut notes = Vec::new();
    if claims.is_empty() {
        notes.push("No claims yet.".into());
    } else if edges.is_empty() {
        notes.push(
            "No claim bears on another yet. Link claims (supports, challenges, qualifies, rests on) to see the argument."
                .into(),
        );
    }
    suggestion_note(&edges, &mut notes);
    Ok(MapGraph { nodes, edges, notes })
}

// ---------------------------------------------------------------------------------------------
// Source map

/// Citation atoms in a node, in document order.
fn citations_in(v: &Value, out: &mut Vec<Value>) {
    if v["type"] == "citation" {
        out.push(v["attrs"].clone());
    }
    for c in v["content"].as_array().into_iter().flatten() {
        citations_in(c, out);
    }
}

/// Figures placed in the paper (`image` nodes with `figure` or a credited source or evidence).
fn figure_credits_in(v: &Value, out: &mut Vec<Value>) {
    if v["type"] == "image" && (v["attrs"]["sourceId"].is_string() || v["attrs"]["evidenceId"].is_string()) {
        out.push(v["attrs"].clone());
    }
    for c in v["content"].as_array().into_iter().flatten() {
        figure_credits_in(c, out);
    }
}

/// The source a figure credits: its `sourceId` (direct), else its evidence's source.
fn figure_reach(
    attrs: &Value,
    lib: &Library,
    evidence: &HashMap<String, EvidenceView>,
) -> Option<(String, usize)> {
    if let Some(s) = attrs["sourceId"].as_str().filter(|s| lib.node(s).is_some()) {
        return Some((s.to_string(), 0));
    }
    attrs["evidenceId"]
        .as_str()
        .and_then(|e| evidence.get(e))
        .and_then(|e| lib.key_of(e))
        .map(|k| (k, 1))
}

/// How directly a citation reaches a source: 0 direct, 1 through evidence, 2 through a claim.
const VIA: [&str; 3] = ["direct", "evidence", "claim"];

/// Which sources one citation reaches, each with how directly.
fn reach(
    attrs: &Value,
    lib: &Library,
    evidence: &HashMap<String, EvidenceView>,
    claims: &HashMap<String, ClaimView>,
) -> BTreeMap<String, usize> {
    let mut out: BTreeMap<String, usize> = BTreeMap::new();
    let mut put = |k: String, v: usize| {
        let e = out.entry(k).or_insert(v);
        *e = (*e).min(v);
    };
    for s in attrs["sourceIds"].as_array().into_iter().flatten() {
        if let Some(s) = s.as_str() {
            if lib.node(s).is_some() {
                put(s.to_string(), 0);
            }
        }
    }
    for e in attrs["evidenceIds"].as_array().into_iter().flatten() {
        if let Some(k) = e
            .as_str()
            .and_then(|e| evidence.get(e))
            .and_then(|e| lib.key_of(e))
        {
            put(k, 1);
        }
    }
    if let Some(c) = attrs["claimId"].as_str().and_then(|c| claims.get(c)) {
        for l in c.links.iter().filter(|l| {
            l.state == EvidenceState::Accepted
                && matches!(l.relation, ClaimRelation::Supports | ClaimRelation::RestsOn)
        }) {
            if let LinkTarget::Evidence { id } = &l.target {
                if let Some(k) = evidence.get(&id.to_string()).and_then(|e| lib.key_of(e)) {
                    put(k, 2);
                }
            }
        }
    }
    out
}

/// A section being collected: its node, the sources its citations and figure credits reach
/// (count, most direct way), how many citations it holds and how many figures it credits.
type Section = (MapNode, BTreeMap<String, (u32, usize)>, u32, u32);

/// The paper's sections (its headings, in order) and the sources their citations reach.
pub fn source_map(conn: &Connection) -> rusqlite::Result<MapGraph> {
    let lib = Library::load(conn)?;
    let evidence: HashMap<String, EvidenceView> = crate::research::evidence(conn, None)?
        .into_iter()
        .map(|e| (e.id.to_string(), e))
        .collect();
    let claims: HashMap<String, ClaimView> = crate::claims::list(conn)?
        .into_iter()
        .map(|c| (c.id.to_string(), c))
        .collect();
    let mut nodes = Vec::new();
    let mut edges: Vec<MapEdge> = Vec::new();
    let mut cited: HashSet<String> = HashSet::new();
    let docs: Vec<_> = crate::documents::list(conn)?
        .into_iter()
        .filter(|d| d.status == csm::DocumentStatus::Active)
        .collect();
    for d in &docs {
        let Some(view) = crate::documents::get(conn, d.id)? else {
            continue;
        };
        let doc_id = d.id.to_string();
        let mut dn = node(&doc_id, MapNodeKind::Document, clip(&d.name, LABEL));
        dn.document_id = Some(doc_id.clone());
        dn.detail = Some(format!("{} words", d.words));
        nodes.push(dn);
        // (section node, citations reaching each key with the most direct way, count)
        let mut sections: Vec<Section> = Vec::new();
        for block in view.body["content"].as_array().into_iter().flatten() {
            let seg = block["attrs"]["segmentId"].as_str().map(String::from);
            if block["type"] == "heading" {
                let text = crate::documents::plain_text(block);
                let id = seg
                    .clone()
                    .unwrap_or_else(|| format!("{doc_id}#h{}", sections.len()));
                let mut n = node(
                    &id,
                    MapNodeKind::Section,
                    if text.trim().is_empty() {
                        "Untitled heading".into()
                    } else {
                        clip(&text, 90)
                    },
                );
                n.document_id = Some(doc_id.clone());
                n.segment_id = seg;
                n.level = block["attrs"]["level"]
                    .as_u64()
                    .map(|l| l.clamp(1, 3) as u8)
                    .or(Some(1));
                sections.push((n, BTreeMap::new(), 0, 0));
                continue;
            }
            if sections.is_empty() {
                let mut n = node(
                    &format!("{doc_id}#start"),
                    MapNodeKind::Section,
                    "Before the first heading".into(),
                );
                n.document_id = Some(doc_id.clone());
                n.segment_id = seg;
                n.level = Some(0);
                sections.push((n, BTreeMap::new(), 0, 0));
            }
            let mut found = Vec::new();
            citations_in(block, &mut found);
            let mut credits = Vec::new();
            figure_credits_in(block, &mut credits);
            let (_, reached, count, figures) = sections.last_mut().expect("a section");
            for c in found {
                *count += 1;
                for (k, via) in reach(&c, &lib, &evidence, &claims) {
                    let e = reached.entry(k).or_insert((0, via));
                    e.0 += 1;
                    e.1 = e.1.min(via);
                }
            }
            // A figure credits its source (as the citation check counts it): a use of it here.
            for f in credits {
                *figures += 1;
                if let Some((k, via)) = figure_reach(&f, &lib, &evidence) {
                    let e = reached.entry(k).or_insert((0, via));
                    e.0 += 1;
                    e.1 = e.1.min(via);
                }
            }
        }
        for (mut n, reached, count, figures) in sections {
            let cites = match count {
                0 => "No citations".to_string(),
                1 => "1 citation".into(),
                c => format!("{c} citations"),
            };
            n.detail = Some(match figures {
                0 => cites,
                1 => format!("{cites} · 1 figure credited"),
                f => format!("{cites} · {f} figures credited"),
            });
            let sid = n.id.clone();
            edges.push(MapEdge {
                id: format!("{doc_id}>{sid}"),
                from: doc_id.clone(),
                to: sid.clone(),
                relation: MapRelation::Contains,
                basis: Basis::Observed,
                reason: None,
                count: 1,
                via: None,
                unanswered: false,
                drawn_by: Some(EdgeAuthor::Folio),
                link_kind: None,
                concept_relation: None,
            });
            nodes.push(n);
            for (k, (count, via)) in reached {
                cited.insert(k.clone());
                edges.push(MapEdge {
                    id: format!("{sid}>{k}"),
                    from: sid.clone(),
                    to: k,
                    relation: MapRelation::Cites,
                    // A citation naming the source or its evidence is in the paper (observed); one
                    // that reaches it only through a claim rests on the student's links (declared).
                    basis: if via < 2 { Basis::Observed } else { Basis::Declared },
                    reason: None,
                    count,
                    via: Some(VIA[via].into()),
                    unanswered: false,
                    drawn_by: Some(EdgeAuthor::Folio),
                    link_kind: None,
                    concept_relation: None,
                });
            }
        }
    }
    for k in lib.all_keys() {
        if let Some(mut n) = lib.node(&k) {
            if !cited.contains(&k) {
                n.flags.push(MapFlag::NotCited);
            }
            nodes.push(n);
        }
    }
    let mut notes = Vec::new();
    if docs.is_empty() {
        notes.push("No paper yet. Start one in the Paper tab to see its sections here.".into());
    }
    if lib.sources.is_empty() && lib.files.is_empty() {
        notes.push("No sources yet.".into());
    }
    Ok(MapGraph { nodes, edges, notes })
}

// ---------------------------------------------------------------------------------------------
// Contribution timeline

fn origin_of(o: &ChangeOrigin) -> WritingOrigin {
    match o {
        ChangeOrigin::Typed => WritingOrigin::Typed,
        ChangeOrigin::PastedInternal { .. } => WritingOrigin::PastedInternal,
        ChangeOrigin::PastedExternal { .. } => WritingOrigin::PastedExternal,
        ChangeOrigin::AiInserted { .. } => WritingOrigin::AiSuggestion,
        ChangeOrigin::WritingCheck { .. } => WritingOrigin::WritingCheck,
        ChangeOrigin::Thesaurus { .. } => WritingOrigin::Thesaurus,
        ChangeOrigin::RunOutput { .. } => WritingOrigin::RunOutput,
        ChangeOrigin::Restored { .. } => WritingOrigin::Restored,
        ChangeOrigin::Combined { .. } => WritingOrigin::Combined,
        ChangeOrigin::Imported { .. } => WritingOrigin::Imported,
    }
}

fn lane_order(l: MapLane) -> u8 {
    match l {
        MapLane::Writing => 0,
        MapLane::Sources => 1,
        MapLane::Evidence => 2,
        MapLane::Ai => 3,
        MapLane::Milestones => 4,
        MapLane::Work => 5,
    }
}

fn item(lane: MapLane, at: TimestampMs, label: String) -> MapTimelineItem {
    MapTimelineItem {
        lane,
        at,
        end_at: None,
        label,
        change: None,
        origins: Vec::new(),
        basis: None,
        record_id: None,
        document_id: None,
        asset_id: None,
        person: None,
    }
}

type HistoryRow = (String, String, i64, String, String, Option<String>, String);

/// Writing, research, AI sessions, milestones and work sessions in time order. At most
/// `writing_limit` writing changes are kept (the newest); counts by origin cover them all.
pub fn timeline(conn: &Connection, now: TimestampMs, writing_limit: u32) -> rusqlite::Result<MapTimeline> {
    let mut items = Vec::new();
    let mut notes = Vec::new();
    // Writing: every recorded segment change, with the origins the window declared.
    let mut st = conn.prepare(
        "SELECT document_id, segment_id, at, change, text, previous_text, origins, revision FROM segment_history
         ORDER BY at, document_id, revision, segment_id, change",
    )?;
    let rows: Vec<(HistoryRow, i64)> = st
        .query_map([], |r| {
            Ok((
                (
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ),
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;
    let total = rows.len();
    let keep_from = total.saturating_sub(writing_limit.max(1) as usize);
    let mut by_origin: BTreeMap<WritingOrigin, u32> = BTreeMap::new();
    let mut writing_revision: Vec<i64> = Vec::new();
    for (i, ((doc, seg, at, change, text, previous, origins), revision)) in rows.into_iter().enumerate() {
        let declared: Vec<ChangeOrigin> = serde_json::from_str(&origins).unwrap_or_default();
        let mut origins: Vec<WritingOrigin> = declared.iter().map(origin_of).collect();
        origins.sort();
        origins.dedup();
        if origins.is_empty() {
            *by_origin.entry(WritingOrigin::NotReported).or_default() += 1;
        }
        for o in &origins {
            *by_origin.entry(*o).or_default() += 1;
        }
        if i < keep_from {
            continue;
        }
        let change = SegmentChange::parse(&change);
        let words = if change == Some(SegmentChange::Deleted) && text.trim().is_empty() {
            previous.unwrap_or_default()
        } else {
            text
        };
        let mut it = item(MapLane::Writing, at, clip(&words, 100));
        it.basis = if origins.contains(&WritingOrigin::Restored) {
            Some(Basis::Observed)
        } else if origins.is_empty() {
            None
        } else {
            Some(Basis::Declared)
        };
        it.change = change;
        it.origins = origins;
        it.record_id = Some(seg);
        it.document_id = Some(doc);
        writing_revision.push(revision);
        items.push(it);
    }
    if keep_from > 0 {
        notes.push(format!(
            "Only the newest {} of {total} writing changes are drawn; the counts by origin cover all of them.",
            total - keep_from
        ));
    }
    // Sources: files imported, and sources typed in without a file.
    for a in crate::assets::list(conn)? {
        let mut it = item(MapLane::Sources, a.created_at, clip(&a.name, 100));
        it.basis = Some(Basis::Observed);
        it.record_id = Some(a.id.to_string());
        it.asset_id = Some(a.id.to_string());
        items.push(it);
    }
    for s in crate::research::sources(conn)?
        .into_iter()
        .filter(|s| s.asset_id.is_none())
    {
        let mut it = item(
            MapLane::Sources,
            s.created_at,
            s.fields
                .title
                .as_deref()
                .map(|t| clip(t, 100))
                .unwrap_or_else(|| "Untitled source".into()),
        );
        it.basis = Some(Basis::Declared);
        it.record_id = Some(s.id.to_string());
        items.push(it);
    }
    // Evidence, with who put it there; proposals stay suggestions.
    for e in crate::research::evidence(conn, None)?
        .into_iter()
        .filter(|e| e.state != EvidenceState::Rejected)
    {
        let by = match e.author {
            EvidenceAuthor::Student => "",
            EvidenceAuthor::Assistant { .. } => " · proposed by the assistant",
            EvidenceAuthor::Capture => " · selected in your browser",
        };
        let mut it = item(
            MapLane::Evidence,
            e.created_at,
            format!("{}{by}: {}", kind_word(e.kind), clip(&e.text, 80)),
        );
        it.basis = Some(if e.state == EvidenceState::Accepted {
            if e.asset_id.is_some() && e.locator.is_some() {
                Basis::Observed
            } else {
                Basis::Declared
            }
        } else {
            Basis::Suggested
        });
        it.record_id = Some(e.id.to_string());
        it.asset_id = e.asset_id.map(|a| a.to_string());
        items.push(it);
    }
    // AI sessions, as recorded by Folio (never by the model).
    let mut st = conn.prepare(
        "SELECT id, mode, model_name, started_at, ended_at, deleted_at FROM ai_sessions ORDER BY started_at, id",
    )?;
    type AiRow = (String, String, String, i64, Option<i64>, Option<i64>);
    let sessions: Vec<AiRow> = st
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?
        .collect::<Result<_, _>>()?;
    for (id, mode, model, started, ended, deleted) in sessions {
        let gone = if deleted.is_some() {
            " (contents deleted)"
        } else {
            ""
        };
        let mut it = item(MapLane::Ai, started, format!("{mode} · {model}{gone}"));
        it.end_at = ended;
        it.basis = Some(Basis::Observed);
        it.record_id = Some(id);
        items.push(it);
    }
    for m in crate::provenance::milestones(conn)? {
        let what = m.kind.as_str().replace('_', " ");
        let label = match m.note {
            Some(n) => format!("{what}: {}", clip(&n, 80)),
            None => what,
        };
        let mut it = item(MapLane::Milestones, m.at, label);
        it.basis = Some(m.basis);
        items.push(it);
    }
    let work = crate::provenance::work_summary(conn, now)?;
    for s in &work.sessions {
        let mins = s.active_ms / 60_000;
        let mut it = item(
            MapLane::Work,
            s.started_at,
            format!("{mins} min of recorded activity"),
        );
        it.end_at = Some(s.ended_at.unwrap_or(s.last_at));
        it.basis = Some(Basis::Observed);
        it.record_id = Some(s.id.to_string());
        items.push(it);
    }
    if !work.pauses.is_empty() {
        notes.push(format!(
            "Recording was paused {} {}; nothing but the paper itself was recorded then.",
            work.pauses.len(),
            if work.pauses.len() == 1 { "time" } else { "times" }
        ));
    }
    // In a group project, who each item belongs to, from the record (ADR-0059).
    let people = person_keys(conn, &mut items, &writing_revision)?;
    items.sort_by(|a, b| {
        (a.at, lane_order(a.lane), &a.record_id).cmp(&(b.at, lane_order(b.lane), &b.record_id))
    });
    let start = items.iter().map(|i| i.at).min();
    let end = items.iter().map(|i| i.end_at.unwrap_or(i.at).max(i.at)).max();
    if items.is_empty() {
        notes.push("Nothing recorded yet.".into());
    }
    Ok(MapTimeline {
        items,
        start,
        end,
        writing: by_origin
            .into_iter()
            .map(|(origin, changes)| OriginCount { origin, changes })
            .collect(),
        active_ms: work.active_ms,
        truncated: keep_from > 0,
        notes,
        people,
    })
}

/// Fill in `person` on timeline items (writing items first, in order, matched to their
/// revisions) and list the people found. Nothing when the project has no members.
fn person_keys(
    conn: &Connection,
    items: &mut [MapTimelineItem],
    writing_revision: &[i64],
) -> rusqlite::Result<Vec<csm::TimelinePerson>> {
    let has_members: bool = conn
        .query_row("SELECT EXISTS (SELECT 1 FROM members)", [], |r| r.get(0))
        .unwrap_or(false);
    if !has_members {
        return Ok(Vec::new());
    }
    let who = crate::people::record_people(conn)?;
    let mut writing = writing_revision.iter();
    let mut seen: Vec<csm::Contributor> = Vec::new();
    for it in items.iter_mut() {
        let Some(rid) = it.record_id.clone() else {
            continue;
        };
        let key = if it.lane == MapLane::Writing {
            writing.next().map(|rev| format!("{rid}@{rev}"))
        } else {
            Some(rid)
        };
        let Some(c) = key.and_then(|k| who.get(&k)) else {
            continue;
        };
        it.person = Some(crate::people::contributor_key(c));
        if !seen.contains(c) {
            seen.push(c.clone());
        }
    }
    Ok(seen
        .into_iter()
        .map(|c| csm::TimelinePerson {
            key: crate::people::contributor_key(&c),
            name: crate::people::name_of(conn, &c).0,
        })
        .collect())
}

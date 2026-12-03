//! Research maps: a project with sources, evidence, claims and a paper, drawn as the evidence,
//! argument and source maps and the contribution timeline. Every node is a real record, every
//! edge says how Folio knows it, suggestions stay suggestions, and nothing is invented.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, Basis, CommandEnvelope, Id, MapFlag, MapGraph, MapLane, MapNodeKind, MapRelation, Revision,
    Target, TextLocator, WritingOrigin,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{claims, documents, maps, project, provenance, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

fn line_extractor() -> Extractor {
    Arc::new(|path: &Path, _media: &str| {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut segments = Vec::new();
        let mut offset = 0u32;
        for (i, line) in text.split('\n').enumerate() {
            let len = line.chars().count() as u32;
            if !line.trim().is_empty() {
                segments.push((
                    line.to_string(),
                    TextLocator {
                        line_start: i as u32 + 1,
                        line_end: i as u32 + 1,
                        char_start: offset,
                        char_end: offset + len,
                        page: Some(i as u32 + 1),
                    },
                ));
            }
            offset += len + 1;
        }
        Ok(Extracted {
            text,
            segments,
            ..Default::default()
        })
    })
}

const ARTICLE: &str = "Debates over autonomous systems inherited the vocabulary of kinetic weapons.\n\
The engineer who sets the threshold has made the decision.\n";
const SURVEY: &str =
    "Attribution of the incident took eleven days.\nNobody reviewed the automated response.\n";

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}
fn assistant() -> Session {
    Session::new(Actor::Assistant {
        session_id: Id::new(),
    })
}
fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}
fn cit() -> String {
    Id::<kinds::Citation>::new().to_string()
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        assets::grant(&mut policy);
        tasks::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        documents::grant(&mut policy);
        provenance::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        documents::register(&mut core);
        provenance::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: id.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &user(), &open).expect("open");
        let sched = Scheduler::start(SchedulerConfig {
            app_db: dir.path().join("app.sqlite"),
            app_db_version: domain::migrations::APP_DB_VERSION,
            data_root: dir.path().to_path_buf(),
            limits: SchedulerConfig::default_limits(),
            notify: Arc::new(|| {}),
        });
        for (kind, job) in assets::jobs(line_extractor()) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
        }
    }

    fn import(&mut self, name: &str, body: &str) -> String {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, body).expect("write");
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
        self.core.execute(&user(), &c).expect("queued");
        self.sched.poke();
        assert!(self.sched.wait_idle(Duration::from_secs(15)), "import finished");
        assets::list(self.conn())
            .expect("list")
            .into_iter()
            .find(|a| a.name == name)
            .expect("imported")
            .id
            .to_string()
    }

    fn run(&mut self, who: &Session, ty: &str, payload: Value, target: Option<(String, u64)>) -> Value {
        self.try_run(who, ty, payload, target).expect(ty)
    }
    fn try_run(
        &mut self,
        who: &Session,
        ty: &str,
        payload: Value,
        target: Option<(String, u64)>,
    ) -> Result<Value, csm::ErrorEnvelope> {
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(who, &c).map(|o| o.result)
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }

    fn capture(&mut self, asset: &str, body: &str, words: &str, kind: &str) -> String {
        let at = body[..body.find(words).expect("words")].chars().count() as u32;
        let v = self.run(
            &user(),
            research::EVIDENCE_CAPTURE,
            json!({ "asset_id": asset, "char_start": at, "char_end": at + words.chars().count() as u32, "kind": kind }),
            None,
        );
        v["id"].as_str().expect("id").to_string()
    }

    fn claim(&mut self, text: &str, kind: &str, evidence: &[&str]) -> String {
        let v = self.run(
            &user(),
            claims::CREATE,
            json!({ "text": text, "kind": kind, "evidence": evidence }),
            None,
        );
        v["id"].as_str().expect("id").to_string()
    }

    fn claim_rev(&self, id: &str) -> u64 {
        claims::get(self.conn(), id.parse().expect("id"))
            .expect("get")
            .expect("claim")
            .revision
            .0
    }
}

/// Every id the project actually stores, by kind of record.
fn stored_ids(conn: &rusqlite::Connection) -> HashSet<String> {
    let mut out = HashSet::new();
    for t in ["claims", "evidence", "sources", "assets", "documents"] {
        let mut st = conn.prepare(&format!("SELECT id FROM {t}")).expect("prep");
        for id in st.query_map([], |r| r.get::<_, String>(0)).expect("q") {
            out.insert(id.expect("id"));
        }
    }
    let mut st = conn
        .prepare("SELECT DISTINCT segment_id FROM segment_history")
        .expect("prep");
    for id in st.query_map([], |r| r.get::<_, String>(0)).expect("q") {
        out.insert(id.expect("id"));
    }
    out
}

fn nothing_invented(g: &MapGraph, stored: &HashSet<String>) {
    let ids: HashSet<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids.len(), g.nodes.len(), "each record drawn once");
    for n in &g.nodes {
        let real = stored.contains(&n.id) || (n.kind == MapNodeKind::Section && n.id.ends_with("#start"));
        assert!(real, "{} is not a stored record", n.id);
    }
    for e in &g.edges {
        assert!(
            ids.contains(e.from.as_str()) && ids.contains(e.to.as_str()),
            "edge {} dangles",
            e.id
        );
    }
}

struct Project {
    article: String,
    survey: String,
    source: String,
    uncited: String,
    e_quote: String,
    e_survey: String,
    e_note: String,
    e_proposed: String,
    c_design: String,
    c_object: String,
    c_survey: String,
    c_guess: String,
    suggested_link: String,
    doc: String,
    intro: String,
    counter: String,
}

fn build(fx: &mut Fx) -> Project {
    let article = fx.import("lindqvist.txt", ARTICLE);
    let survey = fx.import("survey.txt", SURVEY);
    let source = fx.run(
        &user(),
        research::SOURCE_CREATE,
        json!({ "kind": "journal_article", "asset_id": article, "fields": {
            "title": "Thresholds and blame", "authors": [{ "family": "Lindqvist", "given": "Ada" }], "issued": "2021" } }),
        None,
    )["id"]
        .as_str()
        .expect("id")
        .to_string();
    let uncited = fx.run(
        &user(),
        research::SOURCE_CREATE,
        json!({ "kind": "book", "fields": { "title": "A book never cited" } }),
        None,
    )["id"]
        .as_str()
        .expect("id")
        .to_string();
    let e_quote = fx.capture(
        &article,
        ARTICLE,
        "The engineer who sets the threshold has made the decision.",
        "quote",
    );
    let e_survey = fx.capture(
        &survey,
        SURVEY,
        "Attribution of the incident took eleven days.",
        "statistic",
    );
    let e_note = fx.run(
        &user(),
        research::EVIDENCE_OBSERVE,
        json!({ "text": "Two engineers I asked disagreed." }),
        None,
    )["id"]
        .as_str()
        .expect("id")
        .to_string();
    let e_proposed = fx.run(
        &assistant(),
        research::EVIDENCE_PROPOSE,
        json!({ "asset_id": article, "kind": "quote", "text": "inherited the vocabulary of kinetic weapons" }),
        None,
    )["id"]
        .as_str()
        .expect("id")
        .to_string();

    let c_design = fx.claim(
        "Responsibility is fixed when the threshold is set.",
        "paraphrase",
        &[&e_quote],
    );
    let c_object = fx.claim("Thresholds cannot anticipate every adversary.", "argument", &[]);
    let c_survey = fx.claim("Slow attribution leaves nobody accountable.", "argument", &[]);
    let c_guess = fx.claim(
        "Faster attribution would restore accountability.",
        "hypothesis",
        &[],
    );
    // The objection challenges the design claim (stored on the challenged claim, ADR-0027).
    let rev = fx.claim_rev(&c_design);
    fx.run(
        &user(),
        claims::LINK,
        json!({ "relation": "challenges", "to": { "type": "claim", "id": c_object } }),
        Some((c_design.clone(), rev)),
    );
    // The hypothesis rests on the survey claim (declared by the student).
    let rev = fx.claim_rev(&c_guess);
    fx.run(
        &user(),
        claims::LINK,
        json!({ "relation": "rests_on", "to": { "type": "claim", "id": c_survey } }),
        Some((c_guess.clone(), rev)),
    );
    // The assistant proposes that the survey evidence supports the survey claim.
    let rev = fx.claim_rev(&c_survey);
    let v = fx.run(
        &assistant(),
        claims::PROPOSE_LINK,
        json!({ "relation": "supports", "to": { "type": "evidence", "id": e_survey }, "reason": "It reports eleven days." }),
        Some((c_survey.clone(), rev)),
    );
    let suggested_link = v["links"][0]["id"].as_str().expect("link").to_string();

    // The paper: text before any heading, then two sections with citations.
    let made = fx.run(&user(), documents::CREATE, json!({ "name": "Essay" }), None);
    let doc = made["summary"]["id"].as_str().expect("doc").to_string();
    let rev = made["summary"]["revision"].as_u64().expect("rev");
    let (pre, intro, p1, counter, p2) = (seg(), seg(), seg(), seg(), seg());
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": pre }, "content": [{ "type": "text", "text": "A working title." }] },
        { "type": "heading", "attrs": { "segmentId": intro, "level": 1 }, "content": [{ "type": "text", "text": "Introduction" }] },
        { "type": "paragraph", "attrs": { "segmentId": p1 }, "content": [
            { "type": "text", "text": "Design fixes blame " },
            { "type": "citation", "attrs": { "citationId": cit(), "claimId": null, "evidenceIds": [], "sourceIds": [source], "locator": "2" } } ] },
        { "type": "heading", "attrs": { "segmentId": counter, "level": 2 }, "content": [{ "type": "text", "text": "Objections" }] },
        { "type": "paragraph", "attrs": { "segmentId": p2 }, "content": [
            { "type": "text", "text": "Critics disagree " },
            { "type": "citation", "attrs": { "citationId": cit(), "claimId": c_design, "evidenceIds": [], "sourceIds": [], "locator": null } },
            { "type": "text", "text": " and the survey is slow " },
            { "type": "citation", "attrs": { "citationId": cit(), "claimId": null, "evidenceIds": [e_survey], "sourceIds": [], "locator": null } } ] }
    ]});
    let v = fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body, "origins": [
            { "segment_id": pre, "origin": { "type": "typed" } },
            { "segment_id": intro, "origin": { "type": "typed" } },
            { "segment_id": p1, "origin": { "type": "pasted_external", "url": "https://example.org/a" } } ] }),
        Some((doc.clone(), rev)),
    );
    // A second save edits the first paragraph and says nothing about where it came from.
    let rev = v["summary"]["revision"].as_u64().expect("rev");
    let mut body2 = body.clone();
    body2["content"][0]["content"][0]["text"] = json!("A better working title.");
    fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body2 }),
        Some((doc.clone(), rev)),
    );
    Project {
        article,
        survey,
        source,
        uncited,
        e_quote,
        e_survey,
        e_note,
        e_proposed,
        c_design,
        c_object,
        c_survey,
        c_guess,
        suggested_link,
        doc,
        intro,
        counter,
    }
}

fn node<'a>(g: &'a MapGraph, id: &str) -> &'a csm::MapNode {
    g.nodes
        .iter()
        .find(|n| n.id == id)
        .unwrap_or_else(|| panic!("node {id}"))
}
fn edge<'a>(g: &'a MapGraph, from: &str, to: &str) -> Option<&'a csm::MapEdge> {
    g.edges.iter().find(|e| e.from == from && e.to == to)
}

#[test]
fn the_evidence_map_draws_real_records_and_keeps_suggestions_apart() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let g = maps::evidence_map(fx.conn()).expect("map");
    nothing_invented(&g, &stored_ids(fx.conn()));

    // Claims with their standing as facts on the node.
    let design = node(&g, &p.c_design);
    assert_eq!(design.kind, MapNodeKind::Claim);
    assert!(design.flags.contains(&MapFlag::Contested));
    assert!(design.flags.contains(&MapFlag::UnansweredChallenge));
    assert!(design.gaps.iter().any(|g| g.starts_with("Answer or acknowledge")));
    assert!(node(&g, &p.c_object).flags.contains(&MapFlag::Counterargument));
    assert!(node(&g, &p.c_guess).flags.contains(&MapFlag::Tentative));

    // The challenge: from the objection to the claim, declared by the student, unanswered.
    let ch = edge(&g, &p.c_object, &p.c_design).expect("challenge");
    assert_eq!(
        (ch.relation, ch.basis, ch.unanswered),
        (MapRelation::Challenges, Basis::Declared, true)
    );
    // Evidence the claim rests on, taken from the registered source (observed: cut by position).
    let sup = edge(&g, &p.e_quote, &p.c_design).expect("support");
    assert_eq!(
        (sup.relation, sup.basis),
        (MapRelation::Supports, Basis::Declared)
    );
    let from = edge(&g, &p.e_quote, &p.source).expect("taken from");
    assert_eq!(
        (from.relation, from.basis),
        (MapRelation::TakenFrom, Basis::Observed)
    );
    // The survey has no source details: its file stands in for it, said so.
    let file = node(&g, &p.survey);
    assert_eq!(file.kind, MapNodeKind::File);
    assert!(edge(&g, &p.e_survey, &p.survey).is_some());
    assert!(
        !g.nodes.iter().any(|n| n.id == p.article),
        "the article is drawn as its source"
    );
    assert_eq!(node(&g, &p.source).detail.as_deref(), Some("Lindqvist, 2021"));

    // The assistant's proposals: a suggested link and suggested evidence, never facts.
    let s = edge(&g, &p.e_survey, &p.c_survey).expect("suggested");
    assert_eq!(
        (s.basis, s.id.as_str()),
        (Basis::Suggested, p.suggested_link.as_str())
    );
    assert_eq!(s.reason.as_deref(), Some("It reports eleven days."));
    let survey_claim = node(&g, &p.c_survey);
    assert_eq!(
        survey_claim.detail.as_deref(),
        Some("Rests on no evidence"),
        "a proposal counts for nothing"
    );
    let prop = node(&g, &p.e_proposed);
    assert_eq!(prop.basis, Some(Basis::Suggested));
    assert!(prop.flags.contains(&MapFlag::Proposed));
    assert_eq!(
        edge(&g, &p.e_proposed, &p.source).expect("from").basis,
        Basis::Suggested
    );
    assert!(
        g.notes
            .iter()
            .any(|n| n.starts_with("1 link is the assistant's suggestion")),
        "{:?}",
        g.notes
    );
    // The observation: the student's own, used by nothing, from no source.
    let note = node(&g, &p.e_note);
    assert!(note.flags.contains(&MapFlag::OwnObservation) && note.flags.contains(&MapFlag::Unused));
    assert!(!g
        .edges
        .iter()
        .any(|e| e.from == p.e_note && e.relation == MapRelation::TakenFrom));
    // Only suggested edges are suggested; every other edge is observed or declared.
    let suggested: Vec<&str> = g
        .edges
        .iter()
        .filter(|e| e.basis == Basis::Suggested)
        .map(|e| e.from.as_str())
        .collect();
    assert_eq!(suggested, [p.e_survey.as_str(), p.e_proposed.as_str()]);

    // Deterministic: the same project gives the same JSON.
    let again = maps::evidence_map(fx.conn()).expect("map");
    assert_eq!(
        serde_json::to_string(&g).expect("j"),
        serde_json::to_string(&again).expect("j")
    );

    // Accepting the proposal makes it the student's; rejecting would remove it from the map.
    fx.run(
        &user(),
        claims::DECIDE_LINK,
        json!({ "accept": true }),
        Some((p.suggested_link.clone(), 0)),
    );
    let g = maps::evidence_map(fx.conn()).expect("map");
    assert_eq!(
        edge(&g, &p.e_survey, &p.c_survey).expect("accepted").basis,
        Basis::Declared
    );
    assert!(g.notes.iter().all(|n| !n.contains("suggestion")));
    assert!(g
        .notes
        .iter()
        .any(|n| n.starts_with("1 piece of evidence was proposed")));
}

#[test]
fn the_argument_map_shows_claims_and_their_relations_only() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let g = maps::argument_map(fx.conn()).expect("map");
    nothing_invented(&g, &stored_ids(fx.conn()));
    assert!(g.nodes.iter().all(|n| n.kind == MapNodeKind::Claim));
    assert_eq!(g.nodes.len(), 4);
    assert_eq!(g.edges.len(), 2, "claim-to-claim links only: {:?}", g.edges);
    let r = edge(&g, &p.c_survey, &p.c_guess).expect("rests on");
    assert_eq!((r.relation, r.basis), (MapRelation::RestsOn, Basis::Declared));
    let guess = node(&g, &p.c_guess);
    assert_eq!(guess.claim_kind, Some(csm::ClaimKind::Hypothesis));
    assert!(guess.flags.contains(&MapFlag::Tentative));
    // A claim with no claim links yet is still on the map.
    assert!(g.nodes.iter().any(|n| n.id == p.c_survey));
    // A withdrawn claim that something still bears on stays visible, marked withdrawn.
    let rev = fx.claim_rev(&p.c_object);
    fx.run(
        &user(),
        claims::WITHDRAW,
        json!({}),
        Some((p.c_object.clone(), rev)),
    );
    let g = maps::argument_map(fx.conn()).expect("map");
    assert!(node(&g, &p.c_object).flags.contains(&MapFlag::Withdrawn));
}

/// The map marks a challenge answered by the same rule as the claim's standing: once another
/// claim challenges the challenger, the claim's gap is gone and so is the map's "unanswered".
#[test]
fn an_answered_challenge_is_answered_on_the_map_as_in_the_claims_standing() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let g = maps::argument_map(fx.conn()).expect("map");
    assert!(edge(&g, &p.c_object, &p.c_design).expect("challenge").unanswered);

    // The student answers the objection: a reply that challenges it (stored on the objection).
    let reply = fx.claim(
        "A threshold can be reviewed after every incident.",
        "argument",
        &[],
    );
    let rev = fx.claim_rev(&p.c_object);
    fx.run(
        &user(),
        claims::LINK,
        json!({ "relation": "challenges", "to": { "type": "claim", "id": reply } }),
        Some((p.c_object.clone(), rev)),
    );
    for g in [
        maps::argument_map(fx.conn()).expect("map"),
        maps::evidence_map(fx.conn()).expect("map"),
    ] {
        let design = node(&g, &p.c_design);
        assert!(design.flags.contains(&MapFlag::Contested), "still contested");
        assert!(
            !design.flags.contains(&MapFlag::UnansweredChallenge),
            "the standing says answered"
        );
        assert!(
            !edge(&g, &p.c_object, &p.c_design).expect("challenge").unanswered,
            "the edge agrees with the standing"
        );
        // The reply now challenges the objection, and nothing answers the reply yet.
        assert!(edge(&g, &reply, &p.c_object).expect("reply").unanswered);
        assert!(node(&g, &p.c_object)
            .flags
            .contains(&MapFlag::UnansweredChallenge));
    }
}

#[test]
fn the_source_map_follows_citations_from_sections_to_sources() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let g = maps::source_map(fx.conn()).expect("map");
    nothing_invented(&g, &stored_ids(fx.conn()));
    let sections: Vec<(&str, Option<u8>)> = g
        .nodes
        .iter()
        .filter(|n| n.kind == MapNodeKind::Section)
        .map(|n| (n.label.as_str(), n.level))
        .collect();
    assert_eq!(
        sections,
        [
            ("Before the first heading", Some(0)),
            ("Introduction", Some(1)),
            ("Objections", Some(2))
        ]
    );
    assert_eq!(node(&g, &p.doc).kind, MapNodeKind::Document);
    assert_eq!(node(&g, &p.intro).document_id.as_deref(), Some(p.doc.as_str()));
    // Direct citation: observed, once.
    let direct = edge(&g, &p.intro, &p.source).expect("direct");
    assert_eq!(
        (direct.relation, direct.basis, direct.count, direct.via.as_deref()),
        (MapRelation::Cites, Basis::Observed, 1, Some("direct"))
    );
    // Through a claim: reaches the source by the student's own links (declared).
    let via_claim = edge(&g, &p.counter, &p.source).expect("through the claim");
    assert_eq!(
        (via_claim.basis, via_claim.via.as_deref()),
        (Basis::Declared, Some("claim"))
    );
    // Through evidence: the survey's file.
    let via_ev = edge(&g, &p.counter, &p.survey).expect("through evidence");
    assert_eq!(
        (via_ev.basis, via_ev.via.as_deref()),
        (Basis::Observed, Some("evidence"))
    );
    assert_eq!(node(&g, &p.counter).detail.as_deref(), Some("2 citations"));
    // A source the paper never cites is shown, and said so.
    assert!(node(&g, &p.uncited).flags.contains(&MapFlag::NotCited));
    assert!(!node(&g, &p.source).flags.contains(&MapFlag::NotCited));
    let _ = (&p.article, &p.e_quote);
}

#[test]
fn the_timeline_keeps_declared_origins_and_never_guesses_one() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let t = maps::timeline(fx.conn(), csm::now_ms(), maps::DEFAULT_WRITING_LIMIT).expect("timeline");
    assert!(t.items.windows(2).all(|w| w[0].at <= w[1].at), "time order");
    let writing: Vec<_> = t.items.iter().filter(|i| i.lane == MapLane::Writing).collect();
    assert!(!writing.is_empty());
    let count = |o: WritingOrigin| {
        t.writing
            .iter()
            .find(|c| c.origin == o)
            .map(|c| c.changes)
            .unwrap_or(0)
    };
    assert_eq!(count(WritingOrigin::PastedExternal), 1);
    assert_eq!(count(WritingOrigin::Typed), 2);
    assert!(
        count(WritingOrigin::NotReported) >= 1,
        "unreported changes counted as such"
    );
    assert_eq!(
        count(WritingOrigin::AiSuggestion),
        0,
        "no AI text claimed where none was inserted"
    );
    // The unreported edit has no origin and no basis: unknown stays unknown.
    let edited = writing
        .iter()
        .find(|i| i.change == Some(csm::SegmentChange::Edited))
        .expect("edit");
    assert!(edited.origins.is_empty() && edited.basis.is_none());
    assert_eq!(edited.label, "A better working title.");
    assert_eq!(edited.document_id.as_deref(), Some(p.doc.as_str()));
    // Imports and a typed-in source; evidence with the proposal kept as a suggestion.
    let sources: Vec<_> = t.items.iter().filter(|i| i.lane == MapLane::Sources).collect();
    assert_eq!(sources.len(), 3, "two files and one typed source: {sources:?}");
    assert!(sources
        .iter()
        .any(|i| i.asset_id.as_deref() == Some(p.article.as_str())));
    let prop = t
        .items
        .iter()
        .find(|i| i.record_id.as_deref() == Some(p.e_proposed.as_str()))
        .expect("proposal");
    assert_eq!(
        (prop.lane, prop.basis),
        (MapLane::Evidence, Some(Basis::Suggested))
    );
    assert!(prop.label.contains("proposed by the assistant"));
    assert!(t
        .items
        .iter()
        .any(|i| i.lane == MapLane::Milestones && i.basis == Some(Basis::Observed)));
    assert!(
        t.items.iter().all(|i| i.lane != MapLane::Ai),
        "no AI session was recorded"
    );
    assert!(!t.truncated);
    assert_eq!(t.start, t.items.first().map(|i| i.at));
    // Capping the drawn writing changes keeps the counts and says so.
    let small = maps::timeline(fx.conn(), csm::now_ms(), 1).expect("timeline");
    assert!(small.truncated);
    assert_eq!(
        small.items.iter().filter(|i| i.lane == MapLane::Writing).count(),
        1
    );
    assert_eq!(small.writing, t.writing);
    assert!(small.notes.iter().any(|n| n.starts_with("Only the newest 1 of")));
    let _ = (&p.e_note, &p.e_quote);
}

#[test]
fn an_empty_project_has_empty_maps_with_plain_notes() {
    let fx = Fx::new();
    let g = maps::evidence_map(fx.conn()).expect("map");
    assert!(g.nodes.is_empty() && g.edges.is_empty());
    assert!(g.notes.iter().any(|n| n.starts_with("No claims yet")));
    let s = maps::source_map(fx.conn()).expect("map");
    assert!(s.notes.iter().any(|n| n.starts_with("No paper yet")));
    let t = maps::timeline(fx.conn(), csm::now_ms(), 10).expect("t");
    assert!(t.items.iter().all(|i| i.lane == MapLane::Milestones) || t.items.is_empty());
}

#[test]
fn a_figure_credit_counts_as_a_use_of_its_source_on_the_source_map() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let g = maps::source_map(fx.conn()).expect("map");
    assert!(node(&g, &p.uncited).flags.contains(&MapFlag::NotCited));
    // A section with two figures: one credits a source directly, one only through its evidence.
    let doc: Id<kinds::Document> = p.doc.parse().expect("doc");
    let view = documents::get(fx.conn(), doc).expect("read").expect("doc");
    let mut body = view.body.clone();
    let figs = seg();
    body["content"].as_array_mut().expect("content").extend([
        json!({ "type": "heading", "attrs": { "segmentId": figs, "level": 1 }, "content": [{ "type": "text", "text": "Figures" }] }),
        json!({ "type": "image", "attrs": { "segmentId": seg(), "assetId": p.article, "alt": "A page", "figure": true, "figureTitle": "Credited", "sourceId": p.uncited } }),
        json!({ "type": "image", "attrs": { "segmentId": seg(), "assetId": p.survey, "alt": "A table", "figure": true, "figureTitle": "From evidence", "evidenceId": p.e_survey } }),
    ]);
    fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body }),
        Some((p.doc.clone(), view.summary.revision.0)),
    );
    let g = maps::source_map(fx.conn()).expect("map");
    nothing_invented(&g, &stored_ids(fx.conn()));
    assert!(
        !node(&g, &p.uncited).flags.contains(&MapFlag::NotCited),
        "a figure credit is a use, as in the citation check"
    );
    let direct = edge(&g, &figs, &p.uncited).expect("credited directly");
    assert_eq!(
        (direct.basis, direct.via.as_deref(), direct.count),
        (Basis::Observed, Some("direct"), 1)
    );
    let via_ev = edge(&g, &figs, &p.survey).expect("credited through its evidence");
    assert_eq!(
        (via_ev.basis, via_ev.via.as_deref()),
        (Basis::Observed, Some("evidence"))
    );
    assert_eq!(
        node(&g, &figs).detail.as_deref(),
        Some("No citations · 2 figures credited")
    );
    // The citation check agrees for the directly credited source.
    let refs = domain::citecheck::references(fx.conn(), csm::CitationStyle::Apa7, true).expect("refs");
    assert!(refs.iter().any(|r| r.source_id.to_string() == p.uncited));
}

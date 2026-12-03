//! Knowledge development (spec §11–12): concepts marked in a source or the paper with the
//! student's own definition and its history, links to source definitions, claims and questions,
//! uncertainties, a misconception corrected through a revised definition, connections Folio
//! computes (recurring terms, co-citation, shared concepts, disagreements) and the assistant's
//! suggested ones, the knowledge map, and the learning review (never a score), which goes into the
//! reports only when the student chooses.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, Basis, CommandEnvelope, ConnectionKind, ErrorCode, Id, InquiryKind, LearningKind, MapFlag,
    MapNodeKind, MapRelation, ReviewTopic, Revision, Target, TextLocator,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{
    claims, documents, knowledge, learning, project, provenance, provreport, research, tasks, Core, Policy,
    Session,
};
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

const ARTICLE: &str = "Accountability means that someone must answer for what autonomous systems do.\n\
Autonomous systems shift accountability toward the engineer who sets the threshold.\n\
The threshold is a design decision.\n";
const SURVEY: &str = "Operators of autonomous systems rarely saw the threshold.\n\
Attribution of the incident took eleven days, and accountability was never settled.\n";
const BLOG: &str = "Gardening in spring needs patience and good soil.\n\
Compost improves the soil over a few seasons.\n";

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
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
        learning::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        documents::register(&mut core);
        provenance::register(&mut core);
        learning::register(&mut core);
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
    fn link(&mut self, from: &str, kind: &str, to: &str, role: &str) -> Result<Value, csm::ErrorEnvelope> {
        self.try_run(
            &user(),
            learning::LINK_ADD,
            json!({ "from_id": from, "target_kind": kind, "target_id": to, "role": role }),
            None,
        )
    }
}

fn at(body: &str, words: &str) -> u32 {
    body[..body.find(words).expect("words")].chars().count() as u32
}

struct Built {
    article: String,
    survey: String,
    blog: String,
    source: String,
    e_def: String,
    c_arg: String,
    c_counter: String,
    c_assume: String,
    c_echo: String,
    concept: String,
    question: String,
    uncertainty: String,
}

fn build(fx: &mut Fx) -> Built {
    let article = fx.import("article.txt", ARTICLE);
    let survey = fx.import("survey.txt", SURVEY);
    let blog = fx.import("blog.txt", BLOG);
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
    let e_def = fx.capture(
        &article,
        ARTICLE,
        "Accountability means that someone must answer for what autonomous systems do.",
        "quote",
    );
    let e_survey = fx.capture(
        &survey,
        SURVEY,
        "Attribution of the incident took eleven days, and accountability was never settled.",
        "statistic",
    );
    let e_threshold = fx.capture(&article, ARTICLE, "The threshold is a design decision.", "quote");
    let c_arg = fx.claim(
        "Responsibility belongs with whoever sets the threshold.",
        "argument",
        &[&e_threshold],
    );
    fx.claim(
        "Both studies tie accountability to how autonomous systems are configured.",
        "synthesis",
        &[&e_def, &e_survey],
    );
    let c_counter = fx.claim(
        "Operators share the blame because they run the system.",
        "argument",
        &[],
    );
    let rev = fx.claim_rev(&c_arg);
    fx.run(
        &user(),
        claims::LINK,
        json!({ "relation": "challenges", "to": { "type": "claim", "id": c_counter } }),
        Some((c_arg.clone(), rev)),
    );
    let c_assume = fx.claim(
        "Engineers know where the threshold will matter.",
        "assumption",
        &[],
    );
    let c_echo = fx.claim(
        "Accountability gaps grow when attribution is slow and nobody reviews the response.",
        "argument",
        &[],
    );

    // A concept marked in the article, defined in the student's own words, linked to the
    // dictionary entry.
    let s = at(ARTICLE, "Accountability means");
    let concept = fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "accountability", "definition": "Being blamed when something goes wrong.",
            "origin": { "type": "source", "asset_id": article, "char_start": s, "char_end": s + 14 },
            "reference": { "type": "dictionary", "word": "accountability" } }),
        None,
    )["id"]
        .as_str()
        .expect("concept")
        .to_string();
    let question = fx.run(
        &user(),
        learning::QUESTION_ADD,
        json!({ "text": "Who is accountable when the threshold was never reviewed?" }),
        None,
    )["id"]
        .as_str()
        .expect("q")
        .to_string();
    let uncertainty = fx.run(
        &user(),
        learning::QUESTION_ADD,
        json!({ "text": "I am not sure accountability and responsibility are the same.", "kind": "uncertainty" }),
        None,
    )["id"]
        .as_str()
        .expect("u")
        .to_string();
    fx.link(&concept, "evidence", &e_def, "defines")
        .expect("definition from a source");
    fx.link(&concept, "claim", &c_arg, "related")
        .expect("concept to claim");
    fx.link(&concept, "evidence", &e_survey, "related")
        .expect("concept to the survey passage");
    fx.link(&question, "claim", &c_arg, "about")
        .expect("question about a claim");
    fx.link(&uncertainty, "concept", &concept, "about")
        .expect("uncertainty about a concept");
    Built {
        article,
        survey,
        blog,
        source,
        e_def,
        c_arg,
        c_counter,
        c_assume,
        c_echo,
        concept,
        question,
        uncertainty,
    }
}

#[test]
fn concepts_keep_their_origin_reference_history_and_links() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let v = learning::view(fx.conn()).expect("view");
    let c = v
        .concepts
        .iter()
        .find(|c| c.id.to_string() == b.concept)
        .expect("concept");
    match c.origin.as_ref().expect("origin") {
        csm::ConceptOrigin::Source { asset_id, page, .. } => {
            assert_eq!(asset_id.to_string(), b.article);
            assert_eq!(*page, Some(1), "the page comes from the file, not the window");
        }
        o => panic!("origin {o:?}"),
    }
    assert_eq!(
        c.reference,
        Some(csm::CiteEntry::Dictionary {
            word: "accountability".into()
        })
    );
    assert_eq!(c.links.len(), 3);
    let q = v
        .questions
        .iter()
        .find(|q| q.id.to_string() == b.uncertainty)
        .expect("u");
    assert_eq!(q.kind, InquiryKind::Uncertainty);
    assert_eq!(q.links[0].target_id, b.concept);

    // Marking a term outside the file's text, or across pages, is refused.
    let e = fx
        .try_run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "x", "definition": "y", "origin": { "type": "source", "asset_id": b.article, "char_start": 0, "char_end": 200 } }),
            None,
        )
        .expect_err("across pages");
    assert_eq!(e.code, ErrorCode::ValidationPayload);

    // Revising the definition as a corrected misconception keeps the earlier one and records
    // what the student used to think, linked to the concept.
    fx.run(
        &user(),
        learning::CONCEPT_UPDATE,
        json!({ "term": "accountability", "definition": "Having to answer for a decision, whether or not anyone is blamed.",
            "reference": { "type": "dictionary", "word": "accountability" },
            "corrects_misconception": true, "why_changed": "Lindqvist separates answering from blame." }),
        Some((b.concept.clone(), 1)),
    );
    let v = learning::view(fx.conn()).expect("view");
    let c = v
        .concepts
        .iter()
        .find(|c| c.id.to_string() == b.concept)
        .expect("concept");
    assert_eq!(
        c.earlier,
        vec!["Being blamed when something goes wrong.".to_string()]
    );
    assert!(c.origin.is_some(), "where it was first marked is kept");
    let m = v
        .entries
        .iter()
        .find(|e| e.kind == LearningKind::Misconception)
        .expect("misconception");
    assert_eq!(
        m.before.as_deref(),
        Some("Being blamed when something goes wrong.")
    );
    assert!(m.text.contains("whether or not anyone is blamed") && m.text.contains("Lindqvist separates"));
    assert_eq!(m.concept_id.map(|c| c.to_string()), Some(b.concept.clone()));
    // The same definition cannot be "corrected"; the origin cannot be moved.
    assert!(fx
        .try_run(
            &user(),
            learning::CONCEPT_UPDATE,
            json!({ "term": "accountability", "definition": c.definition, "corrects_misconception": true }),
            Some((b.concept.clone(), 2)),
        )
        .is_err());
    assert!(fx
        .try_run(
            &user(),
            learning::CONCEPT_UPDATE,
            json!({ "term": "accountability", "definition": "z", "origin": { "type": "source", "asset_id": b.article, "char_start": 0, "char_end": 3 } }),
            Some((b.concept.clone(), 2)),
        )
        .is_err());
}

#[test]
fn a_term_marked_in_the_paper_must_be_in_a_saved_passage() {
    let mut fx = Fx::new();
    let made = fx.run(&user(), documents::CREATE, json!({ "name": "Essay" }), None);
    let doc = made["summary"]["id"].as_str().expect("doc").to_string();
    let rev = made["summary"]["revision"].as_u64().expect("rev");
    let seg = Id::<kinds::Segment>::new().to_string();
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": "Meaningful human control matters." }] } ]});
    fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body }),
        Some((doc.clone(), rev)),
    );
    fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "meaningful human control", "definition": "A person can still stop it in time.",
            "origin": { "type": "paper", "document_id": doc, "segment_id": seg } }),
        None,
    );
    let other = Id::<kinds::Segment>::new().to_string();
    assert!(fx
        .try_run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "x", "definition": "y", "origin": { "type": "paper", "document_id": doc, "segment_id": other } }),
            None,
        )
        .is_err());
}

#[test]
fn links_are_checked_kept_and_removed_only_with_a_reason() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    // Only an accepted passage of a file defines a concept; a concept is never "about" something.
    assert!(fx.link(&b.concept, "claim", &b.c_arg, "defines").is_err());
    assert!(fx.link(&b.concept, "source", &b.source, "about").is_err());
    assert!(fx.link(&b.concept, "concept", &b.concept, "related").is_err());
    assert!(fx
        .link(&b.concept, "claim", "clm_doesnotexist", "related")
        .is_err());
    assert!(
        fx.link(&b.concept, "evidence", &b.e_def, "defines").is_err(),
        "no duplicates"
    );
    let id = fx.link(&b.concept, "source", &b.source, "related").expect("link")["id"]
        .as_str()
        .expect("id")
        .to_string();
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_REMOVE,
            json!({ "reason": " " }),
            Some((id.clone(), 0))
        )
        .is_err());
    fx.run(
        &user(),
        learning::LINK_REMOVE,
        json!({ "reason": "Linked by mistake" }),
        Some((id.clone(), 0)),
    );
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_REMOVE,
            json!({ "reason": "again" }),
            Some((id.clone(), 0))
        )
        .is_err());
    let l = learning::links(fx.conn())
        .expect("links")
        .into_iter()
        .find(|l| l.id.to_string() == id)
        .expect("kept");
    assert_eq!(l.removed_reason.as_deref(), Some("Linked by mistake"));
    assert!(fx.conn().execute("DELETE FROM learning_links", []).is_err());
    assert!(fx
        .conn()
        .execute(
            "UPDATE learning_links SET target_id = 'x' WHERE removed_at IS NULL",
            []
        )
        .is_err());
    // The assistant cannot link or decide; the student cannot suggest.
    let ai = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert!(fx
        .try_run(
            &ai,
            learning::LINK_ADD,
            json!({ "from_id": b.concept, "target_kind": "claim", "target_id": b.c_counter, "role": "related" }),
            None
        )
        .is_err());
}

/// A recorded assistant answer whose first statement cites passages of two files, and whose
/// second cites nothing. Written directly (the assistant module's tables) to set up the case.
fn recorded_answer(fx: &mut Fx, b: &Built) -> (Id<kinds::AiSession>, String) {
    let session: Id<kinds::AiSession> = Id::new();
    let message = Id::<kinds::Message>::new().to_string();
    let loc =
        |s: u32, e: u32| json!({ "line_start": 1, "line_end": 1, "char_start": s, "char_end": e, "page": 1 });
    let context = json!([
        { "n": 1, "asset_id": b.article, "asset_name": "article.txt", "seq": 0, "locator": loc(0, 10), "text": "Accountability means", "digest": "x" },
        { "n": 2, "asset_id": b.survey, "asset_name": "survey.txt", "seq": 0, "locator": loc(0, 10), "text": "Operators of autonomous", "digest": "y" }
    ]);
    let answer = json!({ "statements": [
        { "text": "Both sources tie accountability to who configures the system.", "label": "synthesis", "passages": [1, 2],
          "quote": null, "quote_found": null, "supported": true, "problems": [] },
        { "text": "Accountability gaps grow when attribution is slow and nobody reviews the response.", "label": "inference", "passages": [],
          "quote": null, "quote_found": null, "supported": false, "problems": [] }
    ], "not_found": false, "unreadable": false, "suggestion": null });
    fx.conn()
        .execute(
            "INSERT INTO ai_sessions (id, mode, model, backend, model_name, started_at, revision) VALUES (?1, 'reasoning', '{}', 'built_in', 'tiny', 1, 1)",
            [session.to_string()],
        )
        .expect("session");
    fx.conn()
        .execute(
            "INSERT INTO ai_messages (id, session_id, seq, role, content, context, answer, created_at) VALUES (?1, ?2, 2, 'assistant', ?3, ?4, ?5, 1)",
            rusqlite::params![
                message,
                session.to_string(),
                "Both sources tie accountability to who configures the system. Accountability gaps grow when attribution is slow and nobody reviews the response.",
                context.to_string(),
                answer.to_string()
            ],
        )
        .expect("message");
    (session, message)
}

#[test]
fn connections_are_computed_explained_and_suggestions_stay_suggestions() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let c = knowledge::connections(fx.conn()).expect("connections");
    assert_eq!(c.sources_read, 3);

    // Recurring terms: in the article and survey, never the unrelated blog; with counts.
    let term = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::RecurringTerm && i.term.as_deref() == Some("autonomous systems"))
        .expect("recurring phrase");
    assert_eq!(term.basis, Basis::Observed);
    let ids: Vec<&str> = term.sources.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![b.source.as_str(), b.survey.as_str()],
        "registry order: source, then the file"
    );
    assert_eq!(term.sources[0].count, 2);
    assert!(term.why.contains("TF-IDF"));
    let acc = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::RecurringTerm && i.term.as_deref() == Some("accountability"))
        .expect("the concept recurs");
    assert!(acc.is_concept && acc.why.contains("concept"));
    assert!(c.items.iter().all(|i| !i.sources.iter().any(|s| s.id == b.blog)));
    // Its first place opens the source at the word.
    let first = term.sources[1].char_start.expect("place") as usize;
    assert!(SURVEY
        .chars()
        .skip(first)
        .collect::<String>()
        .to_lowercase()
        .starts_with("autonomous systems"));

    // Co-citation: the synthesis rests on both.
    let co = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::CoCitation)
        .expect("co-citation");
    assert_eq!(co.claim_ids.len(), 1);
    assert!(co.why.contains("both support 1 of your claims"));
    // Shared concept: the concept reaches the article (definition) and the survey (passage).
    let shared = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::SharedConcept)
        .expect("shared concept");
    assert_eq!(shared.concept_id.as_deref(), Some(b.concept.as_str()));
    assert_eq!(shared.sources.len(), 2);
    // Disagreement: the counterargument challenges the claim resting on the article.
    let d = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::Disagreement)
        .expect("disagreement");
    assert_eq!(d.claim_ids, vec![b.c_arg.clone(), b.c_counter.clone()]);
    assert!(d.why.contains("Thresholds and blame") && d.why.contains("no source yet"));

    // The assistant suggests a connection from a statement it made; Folio reads the passages.
    let (session, message) = recorded_answer(&mut fx, &b);
    let ai = Session::new(Actor::Assistant { session_id: session });
    let s = fx.run(
        &ai,
        learning::PROPOSE_CONNECTION,
        json!({ "message_id": message, "statement": 0, "concept_id": b.concept }),
        None,
    );
    let sid = s["id"].as_str().expect("id").to_string();
    assert!(
        fx.try_run(
            &ai,
            learning::PROPOSE_CONNECTION,
            json!({ "message_id": message, "statement": 0 }),
            None
        )
        .is_err(),
        "once per statement"
    );
    assert!(
        fx.try_run(
            &ai,
            learning::PROPOSE_CONNECTION,
            json!({ "message_id": message, "statement": 1 }),
            None
        )
        .is_err(),
        "a statement citing nothing connects nothing"
    );
    let other = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert!(
        fx.try_run(
            &other,
            learning::PROPOSE_CONNECTION,
            json!({ "message_id": message, "statement": 0 }),
            None
        )
        .is_err(),
        "another session's answer"
    );
    assert!(
        fx.try_run(
            &user(),
            learning::PROPOSE_CONNECTION,
            json!({ "message_id": message, "statement": 0 }),
            None
        )
        .is_err(),
        "only the assistant suggests"
    );

    let c = knowledge::connections(fx.conn()).expect("connections");
    let sug = c
        .items
        .iter()
        .find(|i| i.kind == ConnectionKind::Suggested)
        .expect("suggested");
    assert_eq!(sug.basis, Basis::Suggested);
    assert_eq!(sug.sources.len(), 2);
    let m = knowledge::knowledge_map(fx.conn()).expect("map");
    assert!(m
        .edges
        .iter()
        .any(|e| e.relation == MapRelation::Connected && e.basis == Basis::Suggested && e.from == b.concept));
    assert!(m.notes.iter().any(|n| n.contains("dashed")));

    // The student accepts: now declared. The assistant cannot decide.
    assert!(fx
        .try_run(
            &ai,
            learning::DECIDE_CONNECTION,
            json!({ "accept": true }),
            Some((sid.clone(), 0))
        )
        .is_err());
    fx.run(
        &user(),
        learning::DECIDE_CONNECTION,
        json!({ "accept": true, "note": "Yes, configuration is the link." }),
        Some((sid.clone(), 0)),
    );
    let c = knowledge::connections(fx.conn()).expect("connections");
    assert_eq!(
        c.items
            .iter()
            .find(|i| i.kind == ConnectionKind::Suggested)
            .expect("accepted")
            .basis,
        Basis::Declared
    );
    let s = provreport::ai_statement(fx.conn(), "Paper", csm::now_ms()).expect("statement");
    assert!(s.markdown.contains("suggested connections between sources"));
}

#[test]
fn the_knowledge_map_draws_concepts_definitions_sources_claims_and_questions() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let g = knowledge::knowledge_map(fx.conn()).expect("map");
    let ids: HashSet<&str> = g.nodes.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(ids.len(), g.nodes.len(), "each record drawn once");
    for e in &g.edges {
        assert!(
            ids.contains(e.from.as_str()) && ids.contains(e.to.as_str()),
            "edge {} dangles",
            e.id
        );
    }
    let kind = |id: &str| g.nodes.iter().find(|n| n.id == id).map(|n| n.kind);
    assert_eq!(kind(&b.concept), Some(MapNodeKind::Concept));
    assert_eq!(
        kind(&format!("{}#definition", b.concept)),
        Some(MapNodeKind::Definition)
    );
    assert_eq!(kind(&b.e_def), Some(MapNodeKind::Evidence));
    assert_eq!(kind(&b.source), Some(MapNodeKind::Source));
    assert_eq!(kind(&b.c_arg), Some(MapNodeKind::Claim));
    assert_eq!(kind(&b.question), Some(MapNodeKind::Question));
    assert!(kind(&b.blog).is_none(), "an unrelated file is not drawn");
    let q = g.nodes.iter().find(|n| n.id == b.uncertainty).expect("u");
    assert!(q.flags.contains(&MapFlag::Uncertainty));
    let has = |from: &str, to: &str, r: MapRelation| {
        g.edges
            .iter()
            .find(|e| e.from == from && e.to == to && e.relation == r)
    };
    assert!(has(&b.e_def, &b.concept, MapRelation::Defines).is_some());
    assert!(has(&b.e_def, &b.source, MapRelation::TakenFrom).is_some());
    assert!(has(&b.concept, &b.c_arg, MapRelation::Related).is_some());
    assert!(has(&b.question, &b.c_arg, MapRelation::About).is_some());
    assert!(has(&b.uncertainty, &b.concept, MapRelation::About).is_some());
    // Folio counts the term in the sources as whole words, ignoring case: twice in the article.
    let m = has(&b.concept, &b.source, MapRelation::Mentions).expect("mentions");
    assert_eq!((m.count, m.basis), (2, Basis::Observed));
    assert!(has(&b.concept, &b.survey, MapRelation::Mentions).is_some());
    // The same project gives the same map.
    assert_eq!(g, knowledge::knowledge_map(fx.conn()).expect("again"));
}

#[test]
fn the_learning_review_answers_from_the_record_and_is_shared_only_by_choice() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let (_session, _message) = recorded_answer(&mut fx, &b);
    fx.run(
        &user(),
        learning::RECORD,
        json!({ "kind": "reflection", "text": "I now read thresholds as decisions." }),
        None,
    );
    let r = knowledge::review(fx.conn()).expect("review");
    let sec = |t: ReviewTopic| r.sections.iter().find(|s| s.topic == t).expect("section");
    let ids = |t: ReviewTopic| sec(t).items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();

    assert!(ids(ReviewTopic::Concepts).contains(&b.concept));
    assert!(sec(ReviewTopic::Concepts)
        .rule
        .contains("cannot tell whether you understand"));
    assert_eq!(ids(ReviewTopic::Assumptions), vec![b.c_assume.clone()]);
    // Independent arguments: written by the student; one whose words match the assistant's
    // answer is listed apart and not counted.
    let ind = sec(ReviewTopic::Independent);
    assert!(ind
        .summary
        .starts_with("2 arguments you wrote yourself; 1 whose words match"));
    let echo = ind.items.iter().find(|i| i.id == b.c_echo).expect("echo listed");
    assert!(echo
        .detail
        .as_deref()
        .unwrap_or("")
        .contains("match an assistant answer"));
    assert!(ind
        .items
        .iter()
        .find(|i| i.id == b.c_arg)
        .and_then(|i| i.detail.as_deref())
        .unwrap_or("")
        .starts_with("Written by you"));
    // Conclusions with their standing in words.
    let conc = sec(ReviewTopic::Conclusions);
    assert!(conc
        .items
        .iter()
        .any(|i| i.id == b.c_arg && i.detail.as_deref().unwrap_or("").contains("not answered")));
    let open: HashSet<String> = ids(ReviewTopic::Open).into_iter().collect();
    assert_eq!(open, HashSet::from([b.question.clone(), b.uncertainty.clone()]));
    // Sources never opened are places to study further.
    let further = sec(ReviewTopic::FurtherStudy);
    assert!(further
        .items
        .iter()
        .any(|i| i.id == b.source && i.detail.as_deref() == Some("Not opened in Folio yet")));
    assert_eq!(r.reflections.len(), 1);
    // Never a score.
    let text = serde_json::to_string(&r).expect("json").to_lowercase();
    for w in ["score", "grade:", "mastery level", "%"] {
        assert!(!text.contains(w), "the review says {w}");
    }

    // Reports: not included until the student chooses, then included (instructor report reads
    // the same project report).
    let rep = provreport::project_report(fx.conn(), "Paper", csm::now_ms()).expect("report");
    assert!(!rep.markdown.contains("Learning review"));
    fx.run(&user(), learning::SHARE_REVIEW, json!({ "include": true }), None);
    assert!(learning::view(fx.conn()).expect("view").review_shared);
    let rep = provreport::project_report(fx.conn(), "Paper", csm::now_ms()).expect("report");
    assert!(
        rep.markdown
            .contains("Learning review \\(included by the student\\)")
            || rep.markdown.contains("Learning review (included by the student)")
    );
    assert!(rep.markdown.contains("What assumptions still need examination?"));
    assert!(rep.markdown.contains("I now read thresholds as decisions."));
    fx.run(&user(), learning::SHARE_REVIEW, json!({ "include": false }), None);
    let rep = provreport::project_report(fx.conn(), "Paper", csm::now_ms()).expect("report");
    assert!(!rep.markdown.contains("Learning review"));
    // Every choice is in the record.
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'learning.review_sharing_set'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(n, 2);
    let _ = (b.blog, b.article);
}

// ---------------------------------------------------------------------------------------------
// ADR-0062: where concepts were met, typed links drawn on the maps, the review's new questions

fn id_of(v: &Value) -> String {
    v["id"].as_str().expect("id").to_string()
}

#[test]
fn a_concept_keeps_where_it_was_met_observed_or_declared() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let (session, message) = recorded_answer(&mut fx, &b);

    // Marked in one step: the term and where it was met; the definition comes later.
    let s = at(ARTICLE, "threshold.");
    let quick = id_of(&fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "threshold", "definition": "",
            "origin": { "type": "source", "asset_id": b.article, "char_start": s, "char_end": s + 9 } }),
        None,
    ));
    // From the assistant's explanation: the term must be in that recorded answer.
    let from_ai = id_of(&fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "attribution", "definition": "Working out who did it.",
            "origin": { "type": "assistant", "session_id": session, "message_id": message } }),
        None,
    ));
    assert!(
        fx.try_run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "deterrence", "definition": "x",
                "origin": { "type": "assistant", "session_id": session, "message_id": message } }),
            None,
        )
        .is_err(),
        "a term the answer never used"
    );
    assert!(
        fx.try_run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "attribution", "definition": "x",
                "origin": { "type": "assistant", "session_id": Id::<kinds::AiSession>::new(), "message_id": message } }),
            None,
        )
        .is_err(),
        "an answer from another session"
    );
    // From a lecture, and the student's own idea: declared.
    let lecture = id_of(&fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "deterrence", "definition": "Stopping an attack by the threat of a response.",
            "origin": { "type": "lecture", "note": "Week 3 lecture on cyber conflict" } }),
        None,
    ));
    assert!(fx
        .try_run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "x", "definition": "y", "origin": { "type": "lecture", "note": "  " } }),
            None
        )
        .is_err());
    let own = id_of(&fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "accountability gap", "definition": "", "origin": { "type": "own_idea" } }),
        None,
    ));

    let v = learning::view(fx.conn()).expect("view");
    let c = |id: &str| {
        v.concepts
            .iter()
            .find(|c| c.id.to_string() == id)
            .expect("concept")
    };
    assert_eq!(c(&quick).origin_basis, Some(Basis::Observed));
    assert_eq!(c(&quick).origin_words.as_deref(), Some("page 2 of article.txt"));
    assert_eq!(c(&quick).origin_excerpt.as_deref(), Some("threshold"));
    assert_eq!(c(&from_ai).origin_basis, Some(Basis::Observed));
    assert!(c(&from_ai)
        .origin_words
        .as_deref()
        .expect("words")
        .contains("assistant (tiny)"));
    assert_eq!(
        c(&from_ai).origin_excerpt.as_deref(),
        Some("Accountability gaps grow when attribution is slow and nobody reviews the response.")
    );
    assert_eq!(c(&lecture).origin_basis, Some(Basis::Declared));
    assert_eq!(
        c(&lecture).origin_words.as_deref(),
        Some("a lecture: Week 3 lecture on cyber conflict")
    );
    assert_eq!(c(&own).origin_words.as_deref(), Some("your own idea"));
    assert_eq!(c(&b.concept).origin_basis, Some(Basis::Observed));

    // Writing the first definition later is not a revision (nothing earlier to keep), and an
    // empty definition is never counted as explained in the student's own words.
    let r = knowledge::review(fx.conn()).expect("review");
    let concepts = r
        .sections
        .iter()
        .find(|s| s.topic == ReviewTopic::Concepts)
        .expect("concepts");
    assert!(concepts
        .summary
        .starts_with("3 concepts with your own definition (2 still to define)"));
    let g = knowledge::knowledge_map(fx.conn()).expect("map");
    assert!(!g.nodes.iter().any(|n| n.id == format!("{quick}#definition")));
    fx.run(
        &user(),
        learning::CONCEPT_UPDATE,
        json!({ "term": "threshold", "definition": "The point where the system acts on its own." }),
        Some((quick.clone(), 1)),
    );
    let v = learning::view(fx.conn()).expect("view");
    assert!(v
        .concepts
        .iter()
        .find(|c| c.id.to_string() == quick)
        .expect("c")
        .earlier
        .is_empty());
    // A corrected misconception needs an earlier definition.
    assert!(fx
        .try_run(
            &user(),
            learning::CONCEPT_UPDATE,
            json!({ "term": "accountability gap", "definition": "A gap.", "corrects_misconception": true }),
            Some((own.clone(), 1)),
        )
        .is_err());
}

fn concept(fx: &mut Fx, term: &str) -> String {
    id_of(&fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": term, "definition": format!("{term}, in my words") }),
        None,
    ))
}

#[test]
fn concept_links_are_typed_relabelled_and_the_assistants_wait_for_the_student() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let (session, message) = recorded_answer(&mut fx, &b);
    let gap = concept(&mut fx, "accountability gaps");
    let attribution = concept(&mut fx, "attribution");
    let response = concept(&mut fx, "response");

    // A typed link between two concepts; a relation only between concepts.
    let l = id_of(&fx.run(
        &user(),
        learning::LINK_ADD,
        json!({ "from_id": attribution, "target_kind": "concept", "target_id": gap, "role": "related", "relation": "causes" }),
        None,
    ));
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_ADD,
            json!({ "from_id": b.concept, "target_kind": "claim", "target_id": b.c_arg, "role": "related", "relation": "kind_of" }),
            None
        )
        .is_err());
    assert!(
        fx.link(&gap, "concept", &attribution, "related").is_err(),
        "the same pair the other way round"
    );

    // Relabel: the old link is removed with the reason, a new one replaces it.
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_RELABEL,
            json!({ "relation": "causes" }),
            Some((l.clone(), 0))
        )
        .is_err());
    let r = fx.run(
        &user(),
        learning::LINK_RELABEL,
        json!({ "relation": "depends_on", "reason": "It is the other way round" }),
        Some((l.clone(), 0)),
    );
    let new = id_of(&r);
    let links = learning::links(fx.conn()).expect("links");
    let old = links.iter().find(|x| x.id.to_string() == l).expect("old kept");
    assert!(old.removed_at.is_some());
    assert_eq!(
        old.removed_reason.as_deref(),
        Some("Relabelled: causes → depends on. It is the other way round")
    );
    let now = links.iter().find(|x| x.id.to_string() == new).expect("new");
    assert_eq!(now.relation, Some(csm::ConceptRelation::DependsOn));
    assert_eq!(now.replaces.map(|r| r.to_string()), Some(l.clone()));
    assert!(
        fx.conn()
            .execute(
                "UPDATE learning_links SET relation = 'causes' WHERE id = ?1",
                [&new]
            )
            .is_err(),
        "a link's relation is never edited in place"
    );

    // The assistant suggests links from a statement naming two or more concepts; Folio reads
    // the statement. Only the assistant may; the student decides.
    let ai = Session::new(Actor::Assistant { session_id: session });
    assert!(fx
        .try_run(
            &user(),
            learning::PROPOSE_LINKS,
            json!({ "message_id": message, "statement": 1 }),
            None
        )
        .is_err());
    assert!(
        fx.try_run(
            &ai,
            learning::PROPOSE_LINKS,
            json!({ "message_id": message, "statement": 0 }),
            None
        )
        .is_err(),
        "the first statement names one concept"
    );
    let made = fx.run(
        &ai,
        learning::PROPOSE_LINKS,
        json!({ "message_id": message, "statement": 1 }),
        None,
    );
    let suggested: Vec<String> = made["suggested"]
        .as_array()
        .expect("list")
        .iter()
        .map(id_of)
        .collect();
    // "Accountability gaps grow when attribution is slow and nobody reviews the response."
    // names accountability, accountability gaps, attribution and response: six pairs, and
    // gaps–attribution is linked already.
    assert_eq!(suggested.len(), 5, "{made}");
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_REMOVE,
            json!({ "reason": "no" }),
            Some((suggested[0].clone(), 0))
        )
        .is_err());
    assert!(fx
        .try_run(
            &user(),
            learning::LINK_RELABEL,
            json!({ "relation": "part_of" }),
            Some((suggested[0].clone(), 0))
        )
        .is_err());
    // Waiting: counted for nothing, drawn dashed, said to be the assistant's.
    let g = knowledge::knowledge_map(fx.conn()).expect("map");
    let edge = |id: &str| g.edges.iter().find(|e| e.id == id).cloned().expect("edge");
    let e = edge(&suggested[0]);
    assert_eq!(e.basis, Basis::Suggested);
    assert_eq!(e.drawn_by, Some(csm::EdgeAuthor::Assistant));
    assert_eq!(e.link_kind, Some(csm::MapLinkKind::Learning));
    assert!(e
        .reason
        .as_deref()
        .expect("statement")
        .contains("attribution is slow"));
    let e = edge(&new);
    assert_eq!(
        (e.basis, e.drawn_by),
        (Basis::Declared, Some(csm::EdgeAuthor::Student))
    );
    assert_eq!(e.concept_relation, Some(csm::ConceptRelation::DependsOn));
    let v = learning::view(fx.conn()).expect("view");
    let resp = v
        .concepts
        .iter()
        .find(|c| c.id.to_string() == response)
        .expect("c");
    assert!(resp.links.is_empty() || !resp.links.iter().any(|l| l.counts()));
    assert!(!v
        .concepts
        .iter()
        .flat_map(|c| c.links.iter())
        .any(|l| l.state == csm::EvidenceState::Proposed && l.counts()));

    // The student accepts one and rejects the other; a decided link is not decided again.
    fx.run(
        &user(),
        learning::DECIDE_LINK,
        json!({ "accept": true }),
        Some((suggested[0].clone(), 0)),
    );
    fx.run(
        &user(),
        learning::DECIDE_LINK,
        json!({ "accept": false, "note": "Not what I meant" }),
        Some((suggested[1].clone(), 0)),
    );
    assert!(fx
        .try_run(
            &user(),
            learning::DECIDE_LINK,
            json!({ "accept": true }),
            Some((suggested[1].clone(), 0))
        )
        .is_err());
    assert!(
        fx.try_run(
            &ai,
            learning::DECIDE_LINK,
            json!({ "accept": true }),
            Some((suggested[0].clone(), 0))
        )
        .is_err(),
        "the assistant never decides"
    );
    let g = knowledge::knowledge_map(fx.conn()).expect("map");
    let accepted = g.edges.iter().find(|e| e.id == suggested[0]).expect("accepted");
    assert_eq!(accepted.drawn_by, Some(csm::EdgeAuthor::AssistantAccepted));
    assert_eq!(accepted.basis, Basis::Declared);
    assert!(
        !g.edges.iter().any(|e| e.id == suggested[1]),
        "rejected ones are not drawn"
    );

    // Every change is in the record.
    let kinds: Vec<String> = {
        let mut st = fx.conn().prepare("SELECT event_type FROM audit").expect("audit");
        let rows = st.query_map([], |r| r.get::<_, String>(0)).expect("rows");
        rows.map(|r| r.expect("row")).collect()
    };
    for k in [
        "learning.link_relabelled",
        "learning.link_suggested",
        "learning.link_decided",
    ] {
        assert!(kinds.iter().any(|x| x == k), "{k} recorded: {kinds:?}");
    }
}

#[test]
fn maps_say_who_drew_each_claim_link() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let (session, _) = recorded_answer(&mut fx, &b);
    let ai = Session::new(Actor::Assistant { session_id: session });
    let rev = fx.claim_rev(&b.c_assume);
    fx.run(
        &ai,
        claims::PROPOSE_LINK,
        json!({ "relation": "supports", "to": { "type": "claim", "id": b.c_echo }, "reason": "Both are about review." }),
        Some((b.c_assume.clone(), rev)),
    );
    let g = domain::maps::argument_map(fx.conn()).expect("map");
    let challenge = g
        .edges
        .iter()
        .find(|e| e.from == b.c_counter && e.to == b.c_arg)
        .expect("challenge");
    assert_eq!(challenge.drawn_by, Some(csm::EdgeAuthor::Student));
    assert_eq!(challenge.link_kind, Some(csm::MapLinkKind::Claim));
    assert!(challenge.id.starts_with("rel_"));
    let proposed = g
        .edges
        .iter()
        .find(|e| e.from == b.c_echo && e.to == b.c_assume)
        .expect("proposed");
    assert_eq!(
        (proposed.basis, proposed.drawn_by),
        (Basis::Suggested, Some(csm::EdgeAuthor::Assistant))
    );
    let g = domain::maps::evidence_map(fx.conn()).expect("evidence map");
    assert!(g
        .edges
        .iter()
        .filter(|e| e.relation == MapRelation::TakenFrom)
        .all(|e| e.drawn_by == Some(csm::EdgeAuthor::Folio) && e.link_kind.is_none()));
}

#[test]
fn the_review_lists_concepts_used_and_unused_and_links_drawn_by_the_student() {
    let mut fx = Fx::new();
    let b = build(&mut fx);
    let (session, message) = recorded_answer(&mut fx, &b);
    let unused = concept(&mut fx, "deterrence");
    let gaps = concept(&mut fx, "accountability gaps");
    let attribution = concept(&mut fx, "attribution");
    let made = fx.run(&user(), documents::CREATE, json!({ "name": "Essay" }), None);
    let doc = made["summary"]["id"].as_str().expect("doc").to_string();
    let rev = made["summary"]["revision"].as_u64().expect("rev");
    let (s1, s2) = (
        Id::<kinds::Segment>::new().to_string(),
        Id::<kinds::Segment>::new().to_string(),
    );
    let body = json!({ "type": "doc", "content": [
        { "type": "paragraph", "attrs": { "segmentId": s1 }, "content": [{ "type": "text", "text": "Thresholds are set early." }] },
        { "type": "paragraph", "attrs": { "segmentId": s2 }, "content": [{ "type": "text", "text": "Accountability needs review. Accountability is shared." }] } ]});
    fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body }),
        Some((doc.clone(), rev)),
    );
    let ai = Session::new(Actor::Assistant { session_id: session });
    let made = fx.run(
        &ai,
        learning::PROPOSE_LINKS,
        json!({ "message_id": message, "statement": 1 }),
        None,
    );
    let first = id_of(&made["suggested"][0]);
    fx.run(
        &user(),
        learning::DECIDE_LINK,
        json!({ "accept": true }),
        Some((first.clone(), 0)),
    );
    let own = id_of(&fx.run(
        &user(),
        learning::LINK_ADD,
        json!({ "from_id": gaps, "target_kind": "concept", "target_id": unused, "role": "related", "relation": "part_of" }),
        None,
    ));

    let r = knowledge::review(fx.conn()).expect("review");
    let sec = |t: ReviewTopic| r.sections.iter().find(|s| s.topic == t).expect("section");
    let used = sec(ReviewTopic::ConceptsUsed);
    assert_eq!(used.items.len(), 1);
    let item = &used.items[0];
    assert_eq!(item.id, b.concept);
    assert_eq!(item.segment_id.as_deref(), Some(s2.as_str()));
    assert_eq!(item.document_id.as_deref(), Some(doc.as_str()));
    let d = item.detail.as_deref().expect("detail");
    assert!(d.starts_with("Used 2 times in “Essay”"), "{d}");
    assert!(
        d.contains("met in page 1 of article.txt (checked by Folio)"),
        "{d}"
    );
    let not_used: Vec<&str> = sec(ReviewTopic::ConceptsUnused)
        .items
        .iter()
        .map(|i| i.id.as_str())
        .collect();
    assert!(not_used.contains(&unused.as_str()) && not_used.contains(&attribution.as_str()));
    assert!(!not_used.contains(&b.concept.as_str()));

    let links = sec(ReviewTopic::OwnLinks);
    let ids: Vec<&str> = links.items.iter().map(|i| i.id.as_str()).collect();
    assert!(ids.contains(&own.as_str()));
    let own_item = links.items.iter().find(|i| i.id == own).expect("own");
    assert_eq!(own_item.text, "“accountability gaps” is part of “deterrence”");
    assert_eq!(own_item.opens.as_deref(), Some(gaps.as_str()));
    // The accepted suggestion is listed after the student's own, and said to be the assistant's.
    let acc = links
        .items
        .iter()
        .position(|i| i.id == first)
        .expect("accepted listed");
    assert!(links.items[acc]
        .detail
        .as_deref()
        .expect("d")
        .contains("the assistant suggested it"));
    assert!(links.items[..acc]
        .iter()
        .all(|i| !i.detail.as_deref().unwrap_or("").contains("assistant")));
    assert!(
        links.summary.contains("1 the assistant suggested"),
        "{}",
        links.summary
    );
    // The claim challenge the student drew is one of theirs.
    assert!(links
        .items
        .iter()
        .any(|i| i.opens.as_deref() == Some(b.c_arg.as_str())));
}

//! Acceptance tests for the six-step citation check: each step says honestly whether it is done,
//! only the student decides relevance, and reference lists never invent fields.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, CitationStyle, CommandEnvelope, ErrorCode, Id, Revision, StepStatus, Target, TextLocator,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{citecheck, claims, project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

/// One segment per line, with exact locators; page = line number, to exercise page locators.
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
Responsibility can be fixed, documented and audited at the moment the thresholds are set.\n\
The engineer who sets the threshold has made the decision.\n";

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
        citecheck::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        citecheck::register(&mut core);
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

    /// Import one file and wait until its text is extracted.
    fn import(&mut self, name: &str, body: &str) -> Id<kinds::SourceAsset> {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        std::fs::write(&p, body).expect("write");
        let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
        self.core.execute(&user(), &c).expect("queued");
        self.sched.poke();
        assert!(self.sched.wait_idle(Duration::from_secs(15)), "import finished");
        let a = assets::list(self.core.project_db().expect("open").conn())
            .expect("list")
            .into_iter()
            .find(|a| a.name == name)
            .expect("imported");
        assert_eq!(
            a.extraction,
            csm::ExtractionState::Extracted,
            "{:?}",
            a.extraction_error
        );
        a.id
    }

    fn run(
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
}

impl Fx {
    fn evidence(&mut self, asset: Id<kinds::SourceAsset>, body: &str, words: &str, kind: &str) -> String {
        let at = body[..body.find(words).expect("words in body")].chars().count() as u32;
        let v = self
            .run(
                &user(),
                research::EVIDENCE_CAPTURE,
                json!({ "asset_id": asset, "char_start": at, "char_end": at + words.chars().count() as u32, "kind": kind }),
                None,
            )
            .expect("captured");
        v["id"].as_str().expect("id").to_string()
    }
    fn claim(&mut self, text: &str, kind: &str, evidence: &[&str]) -> String {
        let v = self
            .run(
                &user(),
                claims::CREATE,
                json!({ "text": text, "kind": kind, "evidence": evidence }),
                None,
            )
            .expect("claim");
        v["id"].as_str().expect("id").to_string()
    }
    fn source(&mut self, asset: Id<kinds::SourceAsset>, fields: Value) -> (String, u64) {
        let v = self
            .run(
                &user(),
                research::SOURCE_CREATE,
                json!({ "kind": "journal_article", "fields": fields, "asset_id": asset }),
                None,
            )
            .expect("source");
        (
            v["id"].as_str().expect("id").to_string(),
            v["revision"].as_u64().expect("rev"),
        )
    }
}

fn full_fields() -> Value {
    json!({
        "title": "Designing responsibility",
        "authors": [{ "family": "Lindqvist", "given": "Anna" }],
        "issued": "2024",
        "container_title": "Journal of Strategic Studies",
        "volume": "47",
        "issue": "2",
        "pages": "112-138",
        "doi": "10.1080/01402390.2024.1234567"
    })
}

fn steps(u: &csm::CitationUnit) -> Vec<StepStatus> {
    u.steps.iter().map(|s| s.status).collect()
}

#[test]
fn six_steps_complete_only_when_the_student_has_verified_and_decided() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let (src, rev) = fx.source(asset, full_fields());
    let quote = "The engineer who sets the threshold has made the decision.";
    let ev = fx.evidence(asset, ARTICLE, quote, "quote");
    let claim = fx.claim(quote, "quotation", &[&ev]);

    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    assert_eq!(c.units.len(), 1);
    let u = &c.units[0];
    assert_eq!(
        u.in_text.as_deref(),
        Some("(Lindqvist, 2024, p. 3)"),
        "the evidence's page is the locator"
    );
    use StepStatus::*;
    // Fields typed but not verified by the student; relevance not decided.
    assert_eq!(steps(u), vec![Done, Attention, Done, Done, Waiting, Done]);
    assert!(u.steps[4].yours);
    assert_eq!(c.waiting_for_you, 1);
    assert_eq!(c.fully_checked, 0);

    // The assistant may suggest relevance; that never completes step 5.
    let payload = json!({ "claim_id": claim, "evidence_id": ev, "relevance": "supports" });
    let e = fx
        .run(&assistant(), citecheck::RELEVANCE_DECIDE, payload.clone(), None)
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    fx.run(&assistant(), citecheck::RELEVANCE_SUGGEST, payload.clone(), None)
        .expect("suggest");
    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    assert_eq!(c.units[0].steps[4].status, Waiting);
    assert_eq!(c.units[0].relevance_suggested, Some(csm::Relevance::Supports));
    assert_eq!(c.units[0].relevance, None);
    // The student cannot use the suggest command either.
    assert_eq!(
        fx.run(&user(), citecheck::RELEVANCE_SUGGEST, payload.clone(), None)
            .expect_err("user")
            .code,
        ErrorCode::AuthDenied
    );

    // The student verifies the fields and decides.
    let fields: Vec<&str> = vec![
        "title",
        "authors",
        "issued",
        "container_title",
        "volume",
        "issue",
        "pages",
        "doi",
    ];
    fx.run(
        &user(),
        research::SOURCE_VERIFY,
        json!({ "fields": fields, "verified": true }),
        Some((src, rev)),
    )
    .expect("verify");
    fx.run(&user(), citecheck::RELEVANCE_DECIDE, payload, None)
        .expect("decide");
    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    assert_eq!(steps(&c.units[0]), vec![Done; 6]);
    assert_eq!((c.fully_checked, c.waiting_for_you), (1, 0));
    assert!(c.findings.is_empty(), "{:?}", c.findings);

    // Every decision is audited.
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type IN ('citation.relevance_suggested','citation.relevance_decided')",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    assert_eq!(n, 2);
}

#[test]
fn rejecting_relevance_needs_a_reason_and_shows_as_a_problem() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    fx.source(asset, full_fields());
    let ev = fx.evidence(asset, ARTICLE, "fixed, documented and audited", "paraphrase");
    let claim = fx.claim(
        "Responsibility can be audited when thresholds are set.",
        "paraphrase",
        &[&ev],
    );
    let p = json!({ "claim_id": claim, "evidence_id": ev, "relevance": "does_not_support" });
    let e = fx
        .run(&user(), citecheck::RELEVANCE_DECIDE, p, None)
        .expect_err("needs a reason");
    assert!(e.summary.contains("why"), "{}", e.summary);
    let p = json!({ "claim_id": claim, "evidence_id": ev, "relevance": "does_not_support", "note": "Too general." });
    fx.run(&user(), citecheck::RELEVANCE_DECIDE, p, None)
        .expect("decided");
    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    assert_eq!(c.units[0].steps[4].status, StepStatus::Problem);

    // A decision about evidence the claim does not rest on is refused.
    let other = fx.evidence(asset, ARTICLE, "Debates over autonomous systems", "paraphrase");
    let p = json!({ "claim_id": claim, "evidence_id": other, "relevance": "supports" });
    assert!(fx.run(&user(), citecheck::RELEVANCE_DECIDE, p, None).is_err());
}

#[test]
fn findings_name_missing_pages_bad_dois_uncited_and_incomplete_references() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    // Incomplete: no date, no journal, no volume.
    let (src, _) = fx.source(
        asset,
        json!({ "title": "Designing responsibility", "authors": [{ "family": "Lindqvist", "given": "A." }] }),
    );
    let ev = fx.evidence(asset, ARTICLE, "fixed, documented and audited", "paraphrase");
    fx.claim("Responsibility can be audited.", "paraphrase", &[&ev]);
    // A second source, never cited, with a DOI typed wrong (forced in, as an old record might be).
    let other = fx.import("other.txt", "Unrelated text.\n");
    let (unused, _) = fx.source(other, json!({ "title": "Unused work", "authors": [{ "family": "Okafor", "given": "C." }], "issued": "2020", "container_title": "J", "volume": "1" }));
    fx.conn()
        .execute(
            "UPDATE sources SET fields = json_set(fields, '$.doi', '10.12/bad') WHERE id = ?1",
            [&unused],
        )
        .expect("force");

    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    let kinds: Vec<(&str, Option<&str>)> = c
        .findings
        .iter()
        .map(|f| (f.kind.as_str(), f.record_id.as_deref()))
        .collect();
    assert!(
        kinds.contains(&("incomplete_reference", Some(src.as_str()))),
        "{kinds:?}"
    );
    assert!(
        kinds.contains(&("never_cited", Some(unused.as_str()))),
        "{kinds:?}"
    );
    assert!(
        kinds.contains(&("doi_format", Some(unused.as_str()))),
        "{kinds:?}"
    );
    let f = c
        .findings
        .iter()
        .find(|f| f.kind == "incomplete_reference")
        .expect("incomplete");
    assert!(f.message.contains("publication date"), "{}", f.message);
    // Step 2 names what is missing; step 6 says the reference is incomplete.
    let u = &c.units[0];
    assert_eq!(u.steps[1].status, StepStatus::Problem);
    assert!(u.steps[1].detail.contains("journal, book or site name"));
    assert_eq!(u.steps[5].status, StepStatus::Problem);
    assert_eq!(
        u.in_text.as_deref(),
        Some("(Lindqvist, n.d., p. 2)"),
        "n.d., never an invented year"
    );
}

#[test]
fn reference_lists_follow_the_style_and_leave_out_what_was_never_cited() {
    let mut fx = Fx::new();
    let a = fx.import("lindqvist.txt", ARTICLE);
    fx.source(a, full_fields());
    let ev = fx.evidence(a, ARTICLE, "fixed, documented and audited", "paraphrase");
    fx.claim("Responsibility can be audited.", "paraphrase", &[&ev]);
    let b = fx.import("other.txt", "Unrelated text.\n");
    fx.source(b, json!({ "title": "Another work", "authors": [{ "family": "Abbott", "given": "Bea" }], "issued": "2019", "container_title": "J", "volume": "1" }));

    let all = citecheck::references(fx.conn(), CitationStyle::Apa7, false).expect("refs");
    assert_eq!(all.len(), 2);
    assert!(
        all[0].text.starts_with("Abbott, B. (2019)."),
        "alphabetical: {}",
        all[0].text
    );
    assert_eq!(
        all[1].text,
        "Lindqvist, A. (2024). Designing responsibility. Journal of Strategic Studies, 47(2), 112\u{2013}138. \
         https://doi.org/10.1080/01402390.2024.1234567"
    );
    assert!(all[1]
        .runs
        .iter()
        .any(|r| r.italic && r.text.starts_with("Journal of Strategic Studies")));
    assert_eq!(all[1].in_text, "(Lindqvist, 2024)");

    let cited = citecheck::references(fx.conn(), CitationStyle::Ieee, true).expect("refs");
    assert_eq!(cited.len(), 1);
    assert_eq!(cited[0].number, Some(1));
    assert!(
        cited[0]
            .text
            .starts_with("A. Lindqvist, \u{201C}Designing responsibility,\u{201D}"),
        "{}",
        cited[0].text
    );
}

#[test]
fn citations_in_a_paper_are_checked_and_unknown_sources_are_flagged() {
    let mut fx = Fx::new();
    let a = fx.import("lindqvist.txt", ARTICLE);
    let (src, _) = fx.source(a, full_fields());
    let ev = fx.evidence(a, ARTICLE, "The engineer who sets the threshold", "quote");
    // Written straight into the editor's table: the editor would refuse the unknown source,
    // but a paper from an older or damaged file can still hold one, and the check must say so.
    let body = json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":"p1"},"content":[
        {"type":"text","text":"As argued "},
        {"type":"citation","attrs":{"citationId":"c1","claimId":null,"evidenceIds":[ev],"sourceIds":[src],"locator":null}},
        {"type":"citation","attrs":{"citationId":"c2","claimId":null,"evidenceIds":[],"sourceIds":["src_missing"],"locator":"4"}}
    ]}]});
    fx.conn()
        .execute(
            "INSERT INTO documents (id, name, status, settings, body, revision, created_at, updated_at) \
             VALUES ('d1', 'Essay', 'active', ?1, ?2, 1, 0, 0)",
            [
                json!({"style":"mla9","title":"Essay"}).to_string(),
                body.to_string(),
            ],
        )
        .expect("doc");
    let c = citecheck::check(fx.conn(), CitationStyle::Apa7).expect("check");
    let doc_units: Vec<_> = c.units.iter().filter(|u| u.origin == "document").collect();
    assert_eq!(doc_units.len(), 1);
    assert_eq!(doc_units[0].in_text.as_deref(), Some("(Lindqvist, 2024, p. 3)"));
    assert_eq!(
        doc_units[0].steps[3].status,
        StepStatus::Attention,
        "not tied to a claim"
    );
    let kinds: Vec<&str> = c.findings.iter().map(|f| f.kind.as_str()).collect();
    assert!(kinds.contains(&"cited_not_listed"), "{kinds:?}");
    assert!(kinds.contains(&"inconsistent_style"), "{kinds:?}");
    assert!(!kinds.contains(&"never_cited"), "{kinds:?}");
    assert!(
        !kinds.contains(&"missing_page"),
        "the evidence carries its page: {kinds:?}"
    );
}

/// What the check reads is what the export prints: a citation of evidence with no locator of its
/// own takes the evidence's page (and its source when none is named); a locator the student
/// typed is kept, and a citation of nothing is left alone.
#[test]
fn the_exported_paper_takes_the_page_and_source_its_evidence_carries() {
    let mut fx = Fx::new();
    let a = fx.import("lindqvist.txt", ARTICLE);
    let (src, _) = fx.source(a, full_fields());
    let ev = fx.evidence(a, ARTICLE, "The engineer who sets the threshold", "quote");
    let body = json!({"type":"doc","content":[{"type":"paragraph","attrs":{"segmentId":"p1"},"content":[
        {"type":"text","text":"As argued "},
        {"type":"citation","attrs":{"citationId":"c1","claimId":null,"evidenceIds":[ev],"sourceIds":[src],"locator":null}},
        {"type":"citation","attrs":{"citationId":"c2","claimId":null,"evidenceIds":[ev],"sourceIds":[],"locator":"para. 4"}},
        {"type":"citation","attrs":{"citationId":"c3","claimId":null,"evidenceIds":[],"sourceIds":[src],"locator":null}}
    ]}]});
    let out = citecheck::with_evidence_places(fx.conn(), &body).expect("places");
    let cites = &out["content"][0]["content"];
    assert_eq!(
        cites[1]["attrs"]["locator"],
        json!("3"),
        "the quotation's page, as the check reads it"
    );
    assert_eq!(cites[1]["attrs"]["sourceIds"], json!([src]));
    assert_eq!(
        cites[2]["attrs"]["locator"],
        json!("para. 4"),
        "the student's own locator stays"
    );
    assert_eq!(
        cites[2]["attrs"]["sourceIds"],
        json!([src]),
        "the evidence's source"
    );
    assert_eq!(
        cites[3]["attrs"]["locator"],
        Value::Null,
        "nothing to take it from"
    );
    assert_eq!(cites[0], body["content"][0]["content"][0], "text untouched");
}

#[test]
fn no_documents_table_means_no_paper_citations_not_an_error() {
    let fx = Fx::new();
    assert!(citecheck::documents(fx.conn()).expect("ok").is_empty());
    assert!(citecheck::document_body(fx.conn(), "d1").expect("ok").is_none());
    let c = citecheck::check(fx.conn(), CitationStyle::Mla9).expect("check");
    assert!(c.units.is_empty() && c.findings.is_empty());
}

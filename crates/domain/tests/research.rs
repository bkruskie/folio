//! Acceptance tests for the research store: sources never invent details, evidence words always
//! come from the original, and only the student decides.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, CommandEnvelope, ErrorCode, EvidenceAuthor, EvidenceKind, EvidenceState, FieldOrigin, Id,
    QuoteCheck, Revision, SourceKind, SourceView, Target, TextLocator,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{claims, project, research, tasks, Core, Policy, Session};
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
        // Stand-in for a PDF's document properties: "Title: …" and "Author: …" first lines.
        let prop = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::to_string);
        let doc_meta = (prop("Title: ").is_some() || prop("Author: ").is_some()).then(|| {
            domain::sourcedetails::DocMeta {
                title: prop("Title: "),
                author: prop("Author: "),
            }
        });
        Ok(Extracted {
            text,
            segments,
            doc_meta,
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
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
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

fn source_of(v: &Value) -> SourceView {
    serde_json::from_value(v.clone()).expect("source view")
}

#[test]
fn a_source_says_what_is_missing_and_never_fills_it_in() {
    let mut fx = Fx::new();
    let v = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "fields": {
                "title": "  Designing responsibility  ",
                "authors": [{ "family": "Lindqvist", "given": "A." }],
                "doi": "https://doi.org/10.1080/01402390.2024.1234567"
            }}),
            None,
        )
        .expect("created");
    let s = source_of(&v);
    assert_eq!(
        s.fields.title.as_deref(),
        Some("Designing responsibility"),
        "trimmed, not rewritten"
    );
    assert_eq!(s.fields.doi.as_deref(), Some("10.1080/01402390.2024.1234567"));
    assert_eq!(s.fields.issued, None, "no date was given, so none is invented");
    assert_eq!(
        s.missing,
        vec!["publication date", "journal, book or site name", "volume"]
    );
    assert!(s
        .field_states
        .iter()
        .all(|f| f.origin == FieldOrigin::Typed && !f.verified));
    assert_eq!(s.kind, SourceKind::JournalArticle);
}

#[test]
fn bad_identifiers_are_refused_with_a_reason_and_nothing_is_written() {
    let mut fx = Fx::new();
    for (fields, words) in [
        (json!({ "doi": "11.1080/x" }), "not a DOI"),
        (json!({ "isbn": "978-0-306-40615-8" }), "check digit"),
        (json!({ "issued": "March 2024" }), "YYYY"),
        (json!({ "url": "www.example.com" }), "https://"),
    ] {
        let e = fx
            .run(
                &user(),
                research::SOURCE_CREATE,
                json!({ "kind": "book", "fields": fields }),
                None,
            )
            .expect_err("refused");
        assert_eq!(e.code, ErrorCode::ValidationPayload);
        assert!(e.summary.contains(words), "{}", e.summary);
    }
    assert!(research::sources(fx.conn()).expect("list").is_empty());
}

#[test]
fn detected_details_fill_gaps_only_and_only_the_student_verifies() {
    let mut fx = Fx::new();
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "fields": { "title": "My own title" } }),
            None,
        )
        .expect("created"),
    );
    let detected = json!({ "origin": "file", "fields": {
        "title": "A different title from the PDF", "issued": "2024", "volume": "47"
    }});
    // The window cannot claim that values came from the file.
    let e = fx
        .run(
            &user(),
            research::SOURCE_DETECTED,
            detected.clone(),
            Some((s.id.to_string(), 1)),
        )
        .expect_err("user");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let s = source_of(
        &fx.run(
            &Session::new(Actor::System),
            research::SOURCE_DETECTED,
            detected,
            Some((s.id.to_string(), 1)),
        )
        .expect("detected"),
    );
    assert_eq!(
        s.fields.title.as_deref(),
        Some("My own title"),
        "what you typed is never overwritten"
    );
    assert_eq!(s.fields.issued.as_deref(), Some("2024"));
    let issued = s
        .field_states
        .iter()
        .find(|f| f.field == "issued")
        .expect("state");
    assert_eq!((issued.origin, issued.verified), (FieldOrigin::File, false));

    // Only the student can verify; the assistant cannot.
    let verify = json!({ "fields": ["issued"], "verified": true });
    let e = fx
        .run(
            &assistant(),
            research::SOURCE_VERIFY,
            verify.clone(),
            Some((s.id.to_string(), 2)),
        )
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_VERIFY,
            verify,
            Some((s.id.to_string(), 2)),
        )
        .expect("ok"),
    );
    assert!(
        s.field_states
            .iter()
            .find(|f| f.field == "issued")
            .expect("issued")
            .verified
    );

    // A verified value is not changed in passing: the check is taken back first, then the value
    // changes (typed, unverified); both steps stand in the record. Untouched fields keep theirs.
    let mut fields = s.fields.clone();
    fields.issued = Some("2023".into());
    let e = fx
        .run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "journal_article", "fields": fields }),
            Some((s.id.to_string(), 3)),
        )
        .expect_err("verified first");
    assert!(e.summary.contains("Un-verify"), "{}", e.summary);
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_VERIFY,
            json!({ "fields": ["issued"], "verified": false }),
            Some((s.id.to_string(), 3)),
        )
        .expect("un-verified"),
    );
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "journal_article", "fields": fields }),
            Some((s.id.to_string(), 4)),
        )
        .expect("updated"),
    );
    let issued = s
        .field_states
        .iter()
        .find(|f| f.field == "issued")
        .expect("state");
    assert_eq!((issued.origin, issued.verified), (FieldOrigin::Typed, false));
    let volume = s
        .field_states
        .iter()
        .find(|f| f.field == "volume")
        .expect("state");
    assert_eq!(volume.origin, FieldOrigin::File);
    // The history shows every step, from the record.
    let h = research::history(fx.conn(), s.id).expect("history");
    type Step<'a> = (&'a str, Option<&'a str>, Option<&'a str>, bool, bool);
    let steps: Vec<Step<'_>> = h
        .iter()
        .flat_map(|c| {
            c.changes.iter().filter(|f| f.field == "issued").map(move |f| {
                (
                    c.event.as_str(),
                    f.before.as_deref(),
                    f.after.as_deref(),
                    f.verified_before,
                    f.verified_after,
                )
            })
        })
        .collect();
    assert_eq!(
        steps,
        vec![
            ("source.detected", None, Some("2024"), false, false),
            ("source.verified", Some("2024"), Some("2024"), false, true),
            ("source.verified", Some("2024"), Some("2024"), true, false),
            ("source.updated", Some("2024"), Some("2023"), false, false),
        ]
    );
    // A stale write is refused.
    let e = fx
        .run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "book", "fields": {} }),
            Some((s.id.to_string(), 4)),
        )
        .expect_err("stale");
    assert_eq!(e.code, ErrorCode::ConflictStaleRevision);
}

#[test]
fn captured_evidence_is_cut_from_the_original_with_its_page_and_lines() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let src = source_of(
        &fx.run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "asset_id": asset, "fields": { "title": "Designing responsibility" } }),
            None,
        )
        .expect("source"),
    );
    let line2_start = ARTICLE.split('\n').next().expect("l1").chars().count() as u32 + 1;
    let quote = "fixed, documented and audited";
    let start = line2_start + "Responsibility can be ".chars().count() as u32;
    let v = fx
        .run(
            &user(),
            research::EVIDENCE_CAPTURE,
            json!({ "asset_id": asset, "char_start": start, "char_end": start + quote.chars().count() as u32, "kind": "quote" }),
            None,
        )
        .expect("captured");
    let e: csm::EvidenceView = serde_json::from_value(v).expect("view");
    assert_eq!(e.text, quote, "the words come from the stored text");
    let l = e.locator.expect("locator");
    assert_eq!((l.page, l.line_start, l.line_end), (Some(2), 2, 2));
    assert_eq!(
        (e.quote_check, e.state, e.author.clone()),
        (
            Some(QuoteCheck::Found),
            EvidenceState::Accepted,
            EvidenceAuthor::Student
        )
    );
    assert_eq!(
        e.source_id,
        Some(src.id),
        "linked to the source registered for that file"
    );

    // A passage may not run across pages.
    let e = fx
        .run(
            &user(),
            research::EVIDENCE_CAPTURE,
            json!({ "asset_id": asset, "char_start": 10, "char_end": line2_start + 5, "kind": "paraphrase" }),
            None,
        )
        .expect_err("spans pages");
    assert!(e.summary.contains("one page"), "{}", e.summary);
}

#[test]
fn the_assistant_proposes_and_only_words_really_in_the_source_can_be_accepted() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let ai = assistant();
    let real = fx
        .run(
            &ai,
            research::EVIDENCE_PROPOSE,
            json!({ "asset_id": asset, "kind": "quote", "text": "The engineer who sets the\n threshold has made the decision." }),
            None,
        )
        .expect("proposed");
    let made_up = fx
        .run(
            &ai,
            research::EVIDENCE_PROPOSE,
            json!({ "asset_id": asset, "kind": "quote", "text": "Engineers are always to blame." }),
            None,
        )
        .expect("proposed");
    let real: csm::EvidenceView = serde_json::from_value(real).expect("view");
    let made_up: csm::EvidenceView = serde_json::from_value(made_up).expect("view");
    assert_eq!(
        (real.quote_check, real.locator.and_then(|l| l.page)),
        (Some(QuoteCheck::Found), Some(3))
    );
    assert_eq!(
        (made_up.quote_check, made_up.locator),
        (Some(QuoteCheck::NotFound), None)
    );
    assert!(matches!(real.author, EvidenceAuthor::Assistant { .. }));
    assert_eq!(
        research::evidence(fx.conn(), Some(EvidenceState::Proposed))
            .expect("list")
            .len(),
        2
    );

    // The assistant cannot decide, and cannot capture as if it were the student.
    let e = fx
        .run(
            &ai,
            research::EVIDENCE_DECIDE,
            json!({ "accept": true }),
            Some((real.id.to_string(), 1)),
        )
        .expect_err("assistant decides");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let e = fx
        .run(
            &ai,
            research::EVIDENCE_CAPTURE,
            json!({ "asset_id": asset, "char_start": 0, "char_end": 5, "kind": "quote" }),
            None,
        )
        .expect_err("assistant captures");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    // The student cannot propose as the assistant.
    let e = fx
        .run(
            &user(),
            research::EVIDENCE_PROPOSE,
            json!({ "asset_id": asset, "kind": "quote", "text": "x" }),
            None,
        )
        .expect_err("student proposes");
    assert_eq!(e.code, ErrorCode::AuthDenied);

    // Words not in the source can never be accepted; rejecting needs a reason.
    let e = fx
        .run(
            &user(),
            research::EVIDENCE_DECIDE,
            json!({ "accept": true }),
            Some((made_up.id.to_string(), 1)),
        )
        .expect_err("not found");
    assert!(e.summary.contains("not in the source"), "{}", e.summary);
    let e = fx
        .run(
            &user(),
            research::EVIDENCE_DECIDE,
            json!({ "accept": false }),
            Some((made_up.id.to_string(), 1)),
        )
        .expect_err("no reason");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    fx.run(
        &user(),
        research::EVIDENCE_DECIDE,
        json!({ "accept": false, "reason": "Not in Lindqvist." }),
        Some((made_up.id.to_string(), 1)),
    )
    .expect("rejected");
    fx.run(
        &user(),
        research::EVIDENCE_DECIDE,
        json!({ "accept": true }),
        Some((real.id.to_string(), 1)),
    )
    .expect("accepted");
    let all = research::evidence(fx.conn(), None).expect("all");
    assert_eq!(
        all.iter().map(|e| e.state).collect::<Vec<_>>(),
        vec![EvidenceState::Accepted, EvidenceState::Rejected]
    );
    assert_eq!(all[1].reason.as_deref(), Some("Not in Lindqvist."));
}

#[test]
fn evidence_words_cannot_be_rewritten_or_deleted_even_by_direct_sql() {
    let mut fx = Fx::new();
    let v = fx
        .run(
            &user(),
            research::EVIDENCE_OBSERVE,
            json!({ "text": "Interviewee said attribution took weeks." }),
            None,
        )
        .expect("observed");
    let e: csm::EvidenceView = serde_json::from_value(v).expect("view");
    assert_eq!((e.kind, e.quote_check), (EvidenceKind::Observation, None));
    let conn = fx.conn();
    assert!(conn
        .execute(
            "UPDATE evidence SET text = 'something else' WHERE id = ?1",
            [e.id.to_string()]
        )
        .is_err());
    assert!(conn
        .execute("DELETE FROM evidence WHERE id = ?1", [e.id.to_string()])
        .is_err());
    // Every change left an audit row in the same transaction.
    let n: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'evidence.captured'",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    assert_eq!(n, 1);
}

#[test]
fn a_json_file_is_imported_and_quotable_like_any_source() {
    let mut fx = Fx::new();
    let body = "{\n  \"finding\": \"Attribution took eleven days on average\"\n}\n";
    let asset = fx.import("survey.json", body);
    let a = assets::get(fx.conn(), asset).expect("get").expect("asset");
    assert_eq!(a.media_type, "application/json");
    let v = fx
        .run(
            &assistant(),
            research::EVIDENCE_PROPOSE,
            json!({ "asset_id": asset, "kind": "statistic", "text": "Attribution took eleven days on average" }),
            None,
        )
        .expect("proposed");
    let e: csm::EvidenceView = serde_json::from_value(v).expect("view");
    assert_eq!(e.quote_check, Some(QuoteCheck::Found));
}

#[test]
fn the_record_is_a_hash_chain_that_shows_where_it_was_tampered_with() {
    let mut fx = Fx::new();
    for i in 0..5 {
        fx.run(
            &user(),
            research::EVIDENCE_OBSERVE,
            json!({ "text": format!("Observation {i}") }),
            None,
        )
        .expect("observed");
    }
    let ok = domain::audit::verify_chain(fx.conn()).expect("verify");
    assert_eq!((ok.rows, ok.broken_at), (5, None));
    // Someone edits the database with an outside tool: drop the guard, change row 3, restore it.
    let conn = fx.conn();
    conn.execute_batch(
        "DROP TRIGGER audit_no_update;
         UPDATE audit SET payload = replace(payload, 'Observation 2', 'Observation two') WHERE seq = 3;",
    )
    .expect("tamper");
    let bad = domain::audit::verify_chain(conn).expect("verify");
    assert_eq!(bad.broken_at, Some(3));
}

// ---------------------------------------------------------------------------------------------
// Claims: what kind of statement each one is, what bears on it, and how Folio knows.

impl Fx {
    /// Capture `words` from an imported file as accepted evidence; returns its id.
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
    fn claim(
        &mut self,
        text: &str,
        kind: &str,
        evidence: &[&str],
    ) -> Result<csm::ClaimView, csm::ErrorEnvelope> {
        self.run(
            &user(),
            claims::CREATE,
            json!({ "text": text, "kind": kind, "evidence": evidence }),
            None,
        )
        .map(|v| serde_json::from_value(v).expect("claim view"))
    }
}

const SURVEY: &str =
    "Attribution of the incident took eleven days.\nNobody reviewed the automated response.\n";

#[test]
fn each_kind_of_claim_must_rest_on_what_it_says_it_rests_on() {
    let mut fx = Fx::new();
    let article = fx.import("lindqvist.txt", ARTICLE);
    let survey = fx.import("survey.txt", SURVEY);
    let quote = "The engineer who sets the threshold has made the decision.";
    let ev_quote = fx.evidence(article, ARTICLE, quote, "quote");
    let ev_survey = fx.evidence(
        survey,
        SURVEY,
        "Nobody reviewed the automated response.",
        "paraphrase",
    );
    let obs = fx
        .run(
            &user(),
            research::EVIDENCE_OBSERVE,
            json!({ "text": "My own note." }),
            None,
        )
        .expect("obs")["id"]
        .as_str()
        .expect("id")
        .to_string();

    // A quotation must be found word for word in what it cites.
    let e = fx
        .claim(
            "The engineer who sets the threshold made the decision.",
            "quotation",
            &[&ev_quote],
        )
        .expect_err("altered");
    assert!(e.summary.contains("word for word"), "{}", e.summary);
    let q = fx
        .claim(quote, "quotation", &[&ev_quote])
        .expect("exact quotation");
    assert_eq!(
        (
            q.standing.evidence,
            q.standing.found_word_for_word,
            q.standing.gaps.len()
        ),
        (1, 1, 0)
    );
    assert_eq!(q.kind_basis, csm::Basis::Declared);
    // Source kinds need evidence, and an observation of yours is not a source.
    assert!(fx
        .claim("Responsibility moves to design time.", "paraphrase", &[])
        .is_err());
    assert!(fx
        .claim("Responsibility moves to design time.", "paraphrase", &[&obs])
        .is_err());
    // A synthesis needs two different sources.
    let e = fx
        .claim("Design and review both fail.", "synthesis", &[&ev_quote])
        .expect_err("one source");
    assert!(e.summary.contains("two sources"), "{}", e.summary);
    let syn = fx
        .claim(
            "Design-time responsibility meets unreviewed responses.",
            "synthesis",
            &[&ev_quote, &ev_survey],
        )
        .expect("two");
    assert_eq!(syn.standing.sources, 2);
    // Your own kinds need nothing, and hypotheses and assumptions are tentative.
    let hyp = fx
        .claim("Attribution delays will grow with automation.", "hypothesis", &[])
        .expect("hypothesis");
    assert!(hyp.standing.tentative && hyp.standing.gaps.is_empty());
    // An inference must say what it rests on: until it does, that is a gap, shown in words.
    let inf = fx
        .claim("So no one was accountable in practice.", "inference", &[])
        .expect("inference");
    assert_eq!(inf.standing.gaps, vec!["Say what this inference rests on."]);
    let inf = fx
        .claim(
            "So no one was accountable in practice.",
            "inference",
            &[&ev_survey],
        )
        .expect("inference with basis");
    assert!(inf
        .links
        .iter()
        .all(|l| l.relation == csm::ClaimRelation::RestsOn));
    assert!(inf.standing.gaps.is_empty());
}

#[test]
fn a_challenged_claim_is_contested_with_the_challenge_listed_never_hidden() {
    let mut fx = Fx::new();
    let article = fx.import("lindqvist.txt", ARTICLE);
    let ev = fx.evidence(article, ARTICLE, "fixed, documented and audited", "paraphrase");
    let a = fx
        .claim(
            "Responsibility can be fixed at design time.",
            "paraphrase",
            &[&ev],
        )
        .expect("a");
    let b = fx
        .claim("Thresholds cannot anticipate every adversary.", "argument", &[])
        .expect("b");
    // B challenges A.
    let link = json!({ "relation": "challenges", "to": { "type": "claim", "id": b.id } });
    fx.run(
        &user(),
        claims::LINK,
        link,
        Some((a.id.to_string(), a.revision.0)),
    )
    .expect("link");
    let a1 = claims::get(fx.conn(), a.id).expect("get").expect("a");
    assert!(a1.standing.contested);
    assert_eq!(a1.standing.unanswered_challenges, 1);
    assert_eq!(
        a1.standing.evidence, 1,
        "a challenge never lowers what supports it"
    );
    assert!(a1
        .standing
        .gaps
        .iter()
        .any(|g| g.starts_with("Answer or acknowledge the challenge")));
    // C answers B (C challenges the challenger): still contested, no longer unanswered.
    let c = fx
        .claim(
            "Treat attribution confidence as a threshold input.",
            "argument",
            &[],
        )
        .expect("c");
    // Recorded on B: "C challenges B" (a link on X pointing at Y reads "Y challenges X").
    let b_now = claims::get(fx.conn(), b.id).expect("get").expect("b");
    let reply = json!({ "relation": "challenges", "to": { "type": "claim", "id": c.id } });
    fx.run(
        &user(),
        claims::LINK,
        reply,
        Some((b.id.to_string(), b_now.revision.0)),
    )
    .expect("reply");
    let a2 = claims::get(fx.conn(), a.id).expect("get").expect("a");
    assert!(a2.standing.contested);
    assert_eq!(
        (a2.standing.unanswered_challenges, a2.standing.gaps.len()),
        (0, 0)
    );
    // A claim cannot bear on itself, and links are never deleted.
    let selfie = json!({ "relation": "supports", "to": { "type": "claim", "id": a.id } });
    assert!(fx
        .run(
            &user(),
            claims::LINK,
            selfie,
            Some((a.id.to_string(), a2.revision.0))
        )
        .is_err());
    assert!(fx.conn().execute("DELETE FROM claim_links", []).is_err());
    assert!(fx.conn().execute("DELETE FROM claims", []).is_err());
}

#[test]
fn the_assistant_only_suggests_kinds_and_links_and_the_student_decides() {
    let mut fx = Fx::new();
    let article = fx.import("lindqvist.txt", ARTICLE);
    let ev = fx.evidence(article, ARTICLE, "fixed, documented and audited", "paraphrase");
    let a = fx
        .claim(
            "Responsibility can be fixed when thresholds are set.",
            "argument",
            &[],
        )
        .expect("a");
    let ai = assistant();

    // A suggested kind is shown as a suggestion; the declared kind does not change.
    fx.run(
        &ai,
        claims::SUGGEST_KIND,
        json!({ "kind": "paraphrase" }),
        Some((a.id.to_string(), 0)),
    )
    .expect("suggest");
    let a1 = claims::get(fx.conn(), a.id).expect("get").expect("a");
    assert_eq!(
        (a1.kind, a1.suggested_kind, a1.kind_basis),
        (
            csm::ClaimKind::Argument,
            Some(csm::ClaimKind::Paraphrase),
            csm::Basis::Declared
        )
    );

    // A proposed link is suggested and does not count until the student accepts it.
    let e = fx
        .run(
            &ai,
            claims::PROPOSE_LINK,
            json!({ "relation": "supports", "to": { "type": "evidence", "id": ev } }),
            Some((a.id.to_string(), 0)),
        )
        .expect_err("no reason");
    assert_eq!(e.code, ErrorCode::ValidationPayload, "the assistant must say why");
    fx.run(
        &ai,
        claims::PROPOSE_LINK,
        json!({ "relation": "supports", "to": { "type": "evidence", "id": ev }, "reason": "Page 2 says responsibility is fixed at design time." }),
        Some((a.id.to_string(), 0)),
    )
    .expect("proposed");
    let a2 = claims::get(fx.conn(), a.id).expect("get").expect("a");
    let l = &a2.links[0];
    assert_eq!(
        (l.basis, l.state),
        (csm::Basis::Suggested, EvidenceState::Proposed)
    );
    assert_eq!(a2.standing.evidence, 0, "a suggestion is not support");

    // Only the student decides, creates, labels or withdraws.
    for (cmd, payload, target) in [
        (claims::DECIDE_LINK, json!({ "accept": true }), l.id.to_string()),
        (
            claims::CREATE,
            json!({ "text": "x", "kind": "argument" }),
            String::new(),
        ),
        (
            claims::SET_KIND,
            json!({ "kind": "paraphrase" }),
            a.id.to_string(),
        ),
        (claims::WITHDRAW, json!({}), a.id.to_string()),
    ] {
        let t = (!target.is_empty()).then_some((target, a2.revision.0));
        assert_eq!(
            fx.run(&ai, cmd, payload, t).expect_err("assistant").code,
            ErrorCode::AuthDenied,
            "{cmd}"
        );
    }
    let e = fx
        .run(
            &user(),
            claims::DECIDE_LINK,
            json!({ "accept": false }),
            Some((l.id.to_string(), 0)),
        )
        .expect_err("reason");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    fx.run(
        &user(),
        claims::DECIDE_LINK,
        json!({ "accept": true }),
        Some((l.id.to_string(), 0)),
    )
    .expect("accept");
    let a3 = claims::get(fx.conn(), a.id).expect("get").expect("a");
    let l = &a3.links[0];
    assert_eq!(
        (l.basis, l.state, a3.standing.evidence),
        (csm::Basis::Declared, EvidenceState::Accepted, 1)
    );
    assert!(l.suggested_by.is_some(), "who first suggested it is kept");

    // The student confirms the kind; then withdraws the claim (kept, never deleted).
    let a4: csm::ClaimView = serde_json::from_value(
        fx.run(
            &user(),
            claims::SET_KIND,
            json!({ "kind": "paraphrase" }),
            Some((a.id.to_string(), a3.revision.0)),
        )
        .expect("set"),
    )
    .expect("view");
    assert_eq!((a4.kind, a4.suggested_kind), (csm::ClaimKind::Paraphrase, None));
    fx.run(
        &user(),
        claims::WITHDRAW,
        json!({}),
        Some((a.id.to_string(), a4.revision.0)),
    )
    .expect("withdraw");
    assert!(claims::get(fx.conn(), a.id).expect("get").expect("a").withdrawn);
    let audit: Vec<String> = fx
        .conn()
        .prepare("SELECT event_type FROM audit WHERE event_type LIKE 'claim.%' ORDER BY seq")
        .expect("q")
        .query_map([], |r| r.get(0))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("audit");
    assert_eq!(
        audit,
        [
            "claim.created",
            "claim.kind_suggested",
            "claim.link_proposed",
            "claim.link_accepted",
            "claim.kind_set",
            "claim.withdrawn"
        ]
    );
}

#[test]
fn details_found_in_the_file_are_suggestions_until_the_student_uses_them() {
    let mut fx = Fx::new();
    let body = "Title: Designing Responsibility\nAuthor: A. Lindqvist\n\
The engineer who sets the threshold has made the decision.\n\
Published version: https://doi.org/10.1080/01402390.2024.1234567.\n";
    let a = fx.import("props.txt", body);
    let found = domain::sourcedetails::detect(fx.conn(), a)
        .expect("read")
        .expect("file");
    let f = |n: &str| found.values.iter().find(|v| v.field == n).cloned();
    assert_eq!(f("title").expect("title").value, "Designing Responsibility");
    let au = f("authors").expect("authors");
    assert_eq!(
        (
            au.value.as_str(),
            au.authors[0].family.as_str(),
            au.authors[0].given.as_deref()
        ),
        ("A. Lindqvist", "Lindqvist", Some("A."))
    );
    let doi = f("doi").expect("doi");
    assert_eq!(doi.value, "10.1080/01402390.2024.1234567");
    assert_eq!(doi.found_in, "page 4 of the file's text");
    assert!(f("isbn").is_none(), "nothing invented");
    // Detecting wrote nothing.
    assert!(research::sources(fx.conn()).expect("list").is_empty());

    // The student uses the title and DOI as found, types the date, and changes the author.
    let made = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "asset_id": a.to_string(), "from_file": ["title", "doi"], "fields": {
                "title": "Designing Responsibility", "doi": "10.1080/01402390.2024.1234567", "issued": "2024",
                "authors": [{ "family": "Lindqvist", "given": "Ada" }] } }),
            None,
        )
        .expect("created");
    let s = source_of(&made);
    let st = |n: &str| {
        s.field_states
            .iter()
            .find(|x| x.field == n)
            .map(|x| (x.origin, x.verified))
    };
    assert_eq!(st("title"), Some((FieldOrigin::File, false)));
    assert_eq!(st("doi"), Some((FieldOrigin::File, false)));
    assert_eq!(st("issued"), Some((FieldOrigin::Typed, false)));
    assert_eq!(st("authors"), Some((FieldOrigin::Typed, false)));
    assert!(s.missing.contains(&"journal, book or site name".to_string()));

    // A value the file does not give cannot be recorded as from the file.
    let refused = fx
        .run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "journal_article", "from_file": ["authors"], "fields": {
                "title": "Designing Responsibility", "doi": "10.1080/01402390.2024.1234567", "issued": "2024",
                "authors": [{ "family": "Lindqvist", "given": "Ada" }] } }),
            Some((s.id.to_string(), s.revision.0)),
        )
        .expect_err("not what the file says");
    assert_eq!(refused.code, ErrorCode::ValidationPayload);
    assert!(
        refused.summary.contains("not what Folio found in the file"),
        "{}",
        refused.summary
    );
    // A source with no file has nothing to take from a file.
    let refused = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "from_file": ["title"], "fields": { "title": "Designing Responsibility" } }),
            None,
        )
        .expect_err("no file");
    assert!(refused.summary.contains("no file"), "{}", refused.summary);

    // Taking the author as the file reads it makes it from the file; the student then verifies.
    let v = fx
        .run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "journal_article", "from_file": ["authors"], "fields": {
                "title": "Designing Responsibility", "doi": "10.1080/01402390.2024.1234567", "issued": "2024",
                "authors": [{ "family": "Lindqvist", "given": "A." }] } }),
            Some((s.id.to_string(), s.revision.0)),
        )
        .expect("updated");
    let s = source_of(&v);
    let st = |n: &str| {
        s.field_states
            .iter()
            .find(|x| x.field == n)
            .map(|x| (x.origin, x.verified))
    };
    assert_eq!(st("authors"), Some((FieldOrigin::File, false)));
    assert_eq!(
        st("title"),
        Some((FieldOrigin::File, false)),
        "unchanged keeps its origin"
    );
    let v = fx
        .run(
            &user(),
            research::SOURCE_VERIFY,
            json!({ "fields": ["authors"], "verified": true }),
            Some((s.id.to_string(), s.revision.0)),
        )
        .expect("verified");
    let s = source_of(&v);
    assert_eq!(
        s.field_states
            .iter()
            .find(|x| x.field == "authors")
            .map(|x| (x.origin, x.verified)),
        Some((FieldOrigin::File, true))
    );
    // The assistant cannot create sources at all.
    assert!(fx
        .run(
            &assistant(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "fields": {} }),
            None
        )
        .is_err());
}

// ---------------------------------------------------------------------------------------------
// ADR-0053: social posts, source marks, OCR quotations checked against the picture

#[test]
fn a_social_post_is_user_generated_and_any_source_can_be_marked_contested() {
    let mut fx = Fx::new();
    let v = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "social_post", "fields": { "title": "Reefs bleached again", "handle": "reefwatch", "issued": "2024-03-07", "container_title": "X", "url": "https://x.com/reefwatch/status/1" } }),
            None,
        )
        .expect("created");
    let post = source_of(&v);
    assert_eq!(post.fields.handle.as_deref(), Some("@reefwatch"));
    assert_eq!(post.marks, vec![csm::SourceMark::UserGenerated]);
    assert!(post.missing.is_empty(), "{:?}", post.missing);
    let bad = fx.run(
        &user(),
        research::SOURCE_CREATE,
        json!({ "kind": "social_post", "fields": { "handle": "two words" } }),
        None,
    );
    assert!(bad.is_err());

    let book = source_of(
        &fx.run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "fields": { "title": "Slang" } }),
            None,
        )
        .expect("book"),
    );
    let marked = fx
        .run(
            &user(),
            research::SOURCE_MARK,
            json!({ "marks": ["contested", "user_generated"], "note": "Crowd-written definitions" }),
            Some((book.id.to_string(), book.revision.0)),
        )
        .expect("marked");
    let marked = source_of(&marked);
    assert_eq!(
        marked.marks,
        vec![csm::SourceMark::Contested, csm::SourceMark::UserGenerated]
    );
    assert_eq!(marked.mark_note.as_deref(), Some("Crowd-written definitions"));
    // The source's own revision is untouched, and the record says what happened.
    assert_eq!(marked.revision, book.revision);
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'source.marked'",
            [],
            |r| r.get(0),
        )
        .expect("ok");
    assert_eq!(n, 1);
    let all = research::marks_by_source(fx.conn()).expect("ok");
    assert_eq!(all.len(), 2);
    // The assistant cannot mark a source.
    assert!(fx
        .run(
            &assistant(),
            research::SOURCE_MARK,
            json!({ "marks": [] }),
            Some((book.id.to_string(), book.revision.0))
        )
        .is_err());
}

#[test]
fn a_quotation_from_ocr_text_waits_for_the_student_to_compare_it_with_the_picture() {
    let mut fx = Fx::new();
    let body = "The tide carried the boats past the old harbour wall.";
    let asset = fx.import("scan.txt", body);
    // Pretend the text was read by OCR (as a picture's or a scan's is).
    fx.conn()
        .execute(
            "UPDATE assets SET text_origin = 'ocr' WHERE id = ?1",
            [asset.to_string()],
        )
        .expect("ok");
    let id = fx.evidence(asset, body, "the old harbour wall", "quote");
    let e = research::evidence_item(fx.conn(), id.parse().expect("ok"))
        .expect("ok")
        .expect("ok");
    assert_eq!(e.ocr, Some(csm::OcrCheck::Unconfirmed));
    let v = fx
        .run(
            &user(),
            research::EVIDENCE_CONFIRM_OCR,
            json!({ "matches": true }),
            Some((id.clone(), e.revision.0)),
        )
        .expect("confirmed");
    assert_eq!(v["ocr"], "matches");
    // Not-OCR text has nothing to compare.
    let plain = fx.import("plain.txt", "Plain words typed by someone.");
    let pid = fx.evidence(
        plain,
        "Plain words typed by someone.",
        "typed by someone",
        "quote",
    );
    let pe = research::evidence_item(fx.conn(), pid.parse().expect("ok"))
        .expect("ok")
        .expect("ok");
    assert_eq!(pe.ocr, None);
    assert!(fx
        .run(
            &user(),
            research::EVIDENCE_CONFIRM_OCR,
            json!({ "matches": true }),
            Some((pid, pe.revision.0))
        )
        .is_err());
}

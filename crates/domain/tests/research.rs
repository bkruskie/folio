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
use domain::{project, research, tasks, Core, Policy, Session};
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
        Ok(Extracted { text, segments })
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
    Session::new(Actor::User)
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
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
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

    // Changing a verified value makes it typed and unverified again; untouched fields keep theirs.
    let mut fields = s.fields.clone();
    fields.issued = Some("2023".into());
    let s = source_of(
        &fx.run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "journal_article", "fields": fields }),
            Some((s.id.to_string(), 3)),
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
    // A stale write is refused.
    let e = fx
        .run(
            &user(),
            research::SOURCE_UPDATE,
            json!({ "kind": "book", "fields": {} }),
            Some((s.id.to_string(), 3)),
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

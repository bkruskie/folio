//! Acceptance tests for the process record: time is counted only while working, pauses are
//! always disclosed, nothing is recorded during a pause, the timeline is the record in order,
//! traces walk real relationships, and reports say "unknown" when the record does not know.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, ActivityKind, Actor, Basis, CommandEnvelope, ErrorCode, Id, LearningKind, MilestoneKind, Revision,
    Target, TextLocator,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::provenance::{self as prov, Accounted};
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{claims, learning, project, provreport, research, tasks, Core, Policy, Session};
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
        prov::grant(&mut policy);
        learning::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        prov::register(&mut core);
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

    fn import(&mut self, name: &str, body: &str) -> Id<kinds::SourceAsset> {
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

    fn audit_count(&self) -> i64 {
        self.conn()
            .query_row("SELECT COUNT(*) FROM audit", [], |r| r.get(0))
            .expect("count")
    }
}

const MIN: i64 = 60_000;

#[test]
fn idle_time_is_never_counted_as_work() {
    let fx = Fx::new();
    let c = fx.conn();
    let t0 = 1_000_000_000_000;
    // Threshold is two minutes by default.
    assert!(matches!(
        prov::account(c, ActivityKind::Writing, t0).expect("a"),
        Accounted::Started { ended: None, .. }
    ));
    assert_eq!(
        prov::account(c, ActivityKind::Writing, t0 + MIN).expect("a"),
        Accounted::Continued { added_ms: MIN }
    );
    assert_eq!(
        prov::account(c, ActivityKind::Reading, t0 + 2 * MIN).expect("a"),
        Accounted::Continued { added_ms: MIN }
    );
    // Forty minutes with the window open and nothing done: a new session, the gap not counted.
    let later = t0 + 42 * MIN;
    match prov::account(c, ActivityKind::Writing, later).expect("a") {
        Accounted::Started {
            ended: Some((_, active)),
            ..
        } => assert_eq!(active, 2 * MIN),
        other => panic!("expected a new session, got {other:?}"),
    }
    prov::account(c, ActivityKind::Writing, later + MIN).expect("a");
    let w = prov::work_summary(c, later + MIN).expect("summary");
    assert_eq!(w.sessions.len(), 2);
    assert_eq!(w.active_ms, 3 * MIN, "43 minutes elapsed, 3 active");
    let writing = w
        .by_kind
        .iter()
        .find(|k| k.kind == ActivityKind::Writing)
        .expect("writing");
    let reading = w
        .by_kind
        .iter()
        .find(|k| k.kind == ActivityKind::Reading)
        .expect("reading");
    assert_eq!((writing.active_ms, reading.active_ms), (2 * MIN, MIN));
    // Read much later, the open session is shown ended: idle time is not added at read time either.
    let w = prov::work_summary(c, later + 90 * MIN).expect("summary");
    assert!(w.sessions.iter().all(|s| s.ended_at.is_some()));
    assert_eq!(w.active_ms, 3 * MIN);
}

#[test]
fn heartbeats_write_to_the_record_only_when_a_session_starts() {
    let mut fx = Fx::new();
    let before = fx.audit_count();
    for _ in 0..5 {
        fx.run(&user(), prov::HEARTBEAT, json!({ "kind": "writing" }), None)
            .expect("beat");
    }
    assert_eq!(fx.audit_count(), before + 1, "one session start, not five events");
    let e = fx.run(
        &user(),
        prov::HEARTBEAT,
        json!({ "kind": "keystrokes", "text": "secret" }),
        None,
    );
    assert!(e.is_err(), "only a kind of activity is accepted, never content");
}

#[test]
fn nothing_is_recorded_during_a_pause_and_every_pause_is_disclosed() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    fx.run(&user(), prov::HEARTBEAT, json!({ "kind": "reading" }), None)
        .expect("beat");
    fx.run(&user(), prov::PAUSE, json!({ "reason": "Lunch" }), None)
        .expect("pause");
    assert!(
        fx.run(&user(), prov::PAUSE, json!({}), None).is_err(),
        "already paused"
    );
    let before = fx.audit_count();
    let r = fx
        .run(&user(), prov::HEARTBEAT, json!({ "kind": "writing" }), None)
        .expect("beat");
    assert_eq!(r["recorded"], false);
    assert_eq!(
        prov::account(fx.conn(), ActivityKind::Writing, csm::now_ms()).expect("a"),
        Accounted::Paused
    );
    let e = fx
        .run(
            &user(),
            prov::RESEARCH,
            json!({ "type": "source_opened", "asset_id": asset }),
            None,
        )
        .expect_err("refused while paused");
    assert!(e.summary.contains("paused"), "{}", e.summary);
    assert_eq!(fx.audit_count(), before, "nothing written while paused");
    let n: i64 = fx
        .conn()
        .query_row("SELECT COUNT(*) FROM research_activity", [], |r| r.get(0))
        .expect("n");
    assert_eq!(n, 0);

    std::thread::sleep(Duration::from_millis(5));
    let r = fx.run(&user(), prov::RESUME, json!({}), None).expect("resume");
    assert!(r["paused_ms"].as_i64().expect("ms") > 0);
    let w = prov::work_summary(fx.conn(), csm::now_ms()).expect("w");
    assert!(!w.recording_paused);
    assert_eq!(w.pauses.len(), 1);
    assert_eq!(w.pauses[0].reason.as_deref(), Some("Lunch"));
    assert!(w.paused_ms > 0);
    // The pause cannot be erased from the record.
    assert!(fx.conn().execute("DELETE FROM recording_pauses", []).is_err());
    // Both reports disclose it.
    let s = provreport::ai_statement(fx.conn(), "Paper", csm::now_ms()).expect("statement");
    assert!(s.markdown.contains("paused 1 time"), "{}", s.markdown);
    assert!(s.markdown.contains("Lunch"));
    let p = provreport::project_report(fx.conn(), "Paper", csm::now_ms()).expect("report");
    assert!(p.markdown.contains("paused 1 time"));
}

#[test]
fn milestones_are_marked_by_the_student_or_found_in_the_record() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    fx.run(
        &user(),
        prov::MARK_MILESTONE,
        json!({ "kind": "outline_established", "note": "Three parts" }),
        None,
    )
    .expect("mark");
    let e = fx
        .run(
            &user(),
            prov::MARK_MILESTONE,
            json!({ "kind": "first_source_imported" }),
            None,
        )
        .expect_err("observed milestones are not hand-marked");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    let ms = prov::milestones(fx.conn()).expect("ms");
    let outline = ms
        .iter()
        .find(|m| m.kind == MilestoneKind::OutlineEstablished)
        .expect("outline");
    assert_eq!(
        (outline.basis, outline.note.as_deref()),
        (Basis::Declared, Some("Three parts"))
    );
    let first = ms
        .iter()
        .find(|m| m.kind == MilestoneKind::FirstSourceImported)
        .expect("first import");
    assert_eq!(first.basis, Basis::Observed);
    assert!(ms.windows(2).all(|w| w[0].at <= w[1].at), "in time order");
    let _ = asset;
}

#[test]
fn research_activity_is_recorded_and_summarised_per_source() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "source_opened", "asset_id": asset }),
        None,
    )
    .expect("open");
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "page_viewed", "asset_id": asset, "page": 2 }),
        None,
    )
    .expect("page");
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "passage_highlighted", "asset_id": asset, "char_start": 0, "char_end": 7 }),
        None,
    )
    .expect("hl");
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "source_set_aside", "asset_id": asset, "reason": "Off topic" }),
        None,
    )
    .expect("aside");
    let missing: Id<kinds::SourceAsset> = Id::new();
    assert!(fx
        .run(
            &user(),
            prov::RESEARCH,
            json!({ "type": "source_opened", "asset_id": missing }),
            None
        )
        .is_err());
    let u = prov::source_use(fx.conn()).expect("use");
    let u = u.iter().find(|u| u.asset_id == asset).expect("row");
    assert_eq!((u.opened, u.pages_viewed, u.highlights), (1, 1, 1));
    assert_eq!(u.set_aside.as_deref(), Some("Off topic"));
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "source_restored", "asset_id": asset }),
        None,
    )
    .expect("restore");
    let u = prov::source_use(fx.conn()).expect("use");
    assert_eq!(
        u.iter().find(|u| u.asset_id == asset).expect("row").set_aside,
        None
    );
}

#[test]
fn the_timeline_is_the_record_in_order() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    fx.run(
        &user(),
        prov::RESEARCH,
        json!({ "type": "source_opened", "asset_id": asset }),
        None,
    )
    .expect("open");
    fx.run(
        &user(),
        learning::RECORD,
        json!({ "kind": "position", "text": "Responsibility sits with designers." }),
        None,
    )
    .expect("pos");
    fx.run(
        &user(),
        prov::MARK_MILESTONE,
        json!({ "kind": "outline_established" }),
        None,
    )
    .expect("mark");
    let t = prov::timeline(fx.conn(), 0, 1000).expect("timeline");
    let seqs: Vec<i64> = t.entries.iter().map(|e| e.entry.seq).collect();
    let audit: Vec<i64> = {
        let mut st = fx
            .conn()
            .prepare("SELECT seq FROM audit ORDER BY seq")
            .expect("st");
        st.query_map([], |r| r.get(0))
            .expect("q")
            .collect::<Result<_, _>>()
            .expect("rows")
    };
    assert_eq!(seqs, audit, "every recorded event, in the record's order");
    assert!(!t.truncated);
    assert!(t.entries.iter().any(|e| e.strand == csm::Strand::Learning));
    assert!(t.entries.iter().any(|e| e.strand == csm::Strand::Research));
    let page = prov::timeline(fx.conn(), seqs[1], 1).expect("page");
    assert_eq!(page.entries.len(), 1);
    assert_eq!(page.entries[0].entry.seq, seqs[2]);
    assert!(page.truncated);
}

#[test]
fn a_trace_walks_from_evidence_to_its_file_and_source() {
    let mut fx = Fx::new();
    let asset = fx.import("lindqvist.txt", ARTICLE);
    let src = fx
        .run(&user(), research::SOURCE_CREATE, json!({ "kind": "journal_article", "asset_id": asset, "fields": { "title": "Designing responsibility" } }), None)
        .expect("source")["id"]
        .as_str()
        .expect("id")
        .to_string();
    let words = "The engineer who sets the threshold has made the decision.";
    let at = ARTICLE[..ARTICLE.find(words).expect("in")].chars().count() as u32;
    let ev = fx
        .run(&user(), research::EVIDENCE_CAPTURE, json!({ "asset_id": asset, "char_start": at, "char_end": at + words.chars().count() as u32, "kind": "quote" }), None)
        .expect("ev")["id"]
        .as_str()
        .expect("id")
        .to_string();
    let claim = fx
        .run(
            &user(),
            claims::CREATE,
            json!({ "text": words, "kind": "quotation", "evidence": [ev] }),
            None,
        )
        .expect("claim")["id"]
        .as_str()
        .expect("id")
        .to_string();

    let t = prov::trace(fx.conn(), &ev).expect("trace");
    let has = |kind: &str, id: &str| t.nodes.iter().any(|n| n.kind == kind && n.id == id);
    assert!(
        has("evidence", &ev)
            && has("file", &asset.to_string())
            && has("source", &src)
            && has("claim", &claim)
    );
    let from_file = t
        .edges
        .iter()
        .find(|e| e.from == ev && e.to == asset.to_string())
        .expect("evidence→file");
    assert_eq!(
        from_file.basis,
        Basis::Observed,
        "the words were found in the stored original"
    );
    assert!(t.edges.iter().any(|e| e.from == asset.to_string() && e.to == src));
    assert!(t
        .events
        .iter()
        .any(|e| e.record_id.as_deref() == Some(ev.as_str())));
    assert!(t.events.windows(2).all(|w| w[0].seq < w[1].seq));

    // From the claim and from the source the same chain is reachable.
    let t = prov::trace(fx.conn(), &claim).expect("claim trace");
    assert!(t.nodes.iter().any(|n| n.id == src));
    let t = prov::trace(fx.conn(), &src).expect("source trace");
    assert!(t.nodes.iter().any(|n| n.id == ev));
    // A passage with no recorded history: said plainly, not invented.
    let seg = prov::trace(fx.conn(), "seg_0000");
    assert!(seg.is_err() || !seg.expect("t").not_available.is_empty());
    assert!(prov::trace(fx.conn(), "nope").is_err());
}

#[test]
fn the_ai_statement_says_unknown_when_the_record_does_not_know() {
    let mut fx = Fx::new();
    let s = provreport::ai_statement(fx.conn(), "Paper", csm::now_ms()).expect("statement");
    assert!(s.markdown.contains("No AI sessions recorded"), "{}", s.markdown);
    assert!(s.markdown.contains("never paused"));
    assert!(s.record_intact);
    assert!(s.html.starts_with("<!doctype html>"));
    assert!(!s.markdown.contains('%'), "no invented percentages");

    // An assistant table with a session whose runtime reported no tokens and no version.
    fx.conn()
        .execute_batch(
            // The assistant's own table (assistant module); written directly here to set up the case.
            "INSERT INTO ai_sessions (id, mode, model, backend, model_name, model_version, started_at, ended_at,
                 input_tokens, output_tokens, revision)
             VALUES ('ais_1', 'explain', '{}', 'llama.cpp', 'qwen2.5-7b-instruct', NULL, 0, 90000, NULL, NULL, 1);",
        )
        .expect("assistant table");
    let s = provreport::ai_statement(fx.conn(), "Paper", csm::now_ms()).expect("statement");
    assert!(s.markdown.contains("qwen2.5-7b-instruct"));
    assert!(s.markdown.contains("version not reported"));
    assert!(
        s.markdown.contains("Tokens in: not reported") && s.markdown.contains("Tokens out: not reported"),
        "{}",
        s.markdown
    );
    // A session's open time is not inference time: with no recorded exchange it is not reported.
    assert!(s.markdown.contains("Exchanges with a model: 0"));
    assert!(s
        .markdown
        .contains("Inference time (measured by Folio around each request): not reported"));
    assert!(s.markdown.contains("explain: 1"));

    // Proposals by the assistant are counted from the record.
    let ai = assistant();
    fx.run(
        &ai,
        learning::SUGGEST_CHANGE,
        json!({ "note": "Your position may have shifted toward designers." }),
        None,
    )
    .expect("suggest");
    let f = provreport::ai_facts(fx.conn()).expect("facts");
    assert_eq!(f.help.get("noticed a possible change of position"), Some(&1));
    assert_eq!(f.tokens_in, None);
}

#[test]
fn the_project_report_is_written_from_the_record() {
    let mut fx = Fx::new();
    fx.import("lindqvist.txt", ARTICLE);
    fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "Threshold", "definition": "The point a system acts on.", "source_ids": [] }),
        None,
    )
    .expect("concept");
    fx.run(
        &user(),
        learning::QUESTION_ADD,
        json!({ "text": "Who audits thresholds?" }),
        None,
    )
    .expect("q");
    let r = provreport::project_report(fx.conn(), "Paper", csm::now_ms()).expect("report");
    for words in [
        "Files imported: 1",
        "Threshold",
        "1 open",
        "No AI sessions recorded",
        "not a measure of effort",
    ] {
        assert!(r.markdown.contains(words), "missing {words:?} in\n{}", r.markdown);
    }
    assert!(r.record_intact && !r.fingerprint.is_empty());
}

/// Reports in Spanish (ADR-0062): every heading and table header Folio writes is translated, the
/// student's words are not, and the HTML says which language it is in.
#[test]
fn reports_are_written_in_the_interface_language() {
    let mut fx = Fx::new();
    fx.import("lindqvist.txt", ARTICLE);
    fx.run(
        &user(),
        learning::CONCEPT_ADD,
        json!({ "term": "Threshold", "definition": "The point a system acts on.", "source_ids": [] }),
        None,
    )
    .expect("concept");
    let es = csm::ReportLang::Es;
    let now = csm::now_ms();
    // Every heading and table header of the English reports has a Spanish text.
    let parts = [
        provreport::project_report_parts(fx.conn(), "Who Decides?", now).expect("report"),
        provreport::ai_statement_parts(fx.conn(), "Who Decides?", now).expect("statement"),
    ];
    for p in &parts {
        for b in &p.blocks {
            match b {
                provreport::Block::H(_, t) => assert!(
                    !es.untranslated(t),
                    "no Spanish for the heading: {t}"
                ),
                provreport::Block::Table(h, _) => {
                    for c in h {
                        assert!(!es.untranslated(c), "no Spanish for the table header: {c}");
                    }
                }
                _ => {}
            }
        }
    }
    let r = provreport::project_report_in(fx.conn(), "Who Decides?", now, es).expect("report");
    for words in [
        "# Cómo se hizo este proyecto — Who Decides?",
        "## Cómo avanzó el trabajo",
        "## Investigación",
        "Archivos importados: 1",
        "## Límites de este registro",
        "El tiempo es un registro de actividad",
        // The student's own words stay as written.
        "Threshold",
    ] {
        assert!(r.markdown.contains(words), "missing {words:?} in\n{}", r.markdown);
    }
    assert!(r.html.contains("<html lang=\"es\">"));
    let s = provreport::ai_statement_in(fx.conn(), "Who Decides?", now, es).expect("statement");
    assert!(
        s.markdown.contains("# Declaración de uso de IA — Who Decides?"),
        "{}",
        s.markdown
    );
    assert!(
        s.markdown.contains("No hay sesiones de IA registradas."),
        "{}",
        s.markdown
    );
    // English is unchanged by default.
    let en = provreport::project_report(fx.conn(), "Who Decides?", now).expect("report");
    assert!(en.markdown.contains("## How the work proceeded") && en.html.contains("<html lang=\"en\">"));
}

#[test]
fn learning_is_the_students_and_the_assistant_only_suggests() {
    let mut fx = Fx::new();
    let e = fx
        .run(
            &user(),
            learning::RECORD,
            json!({ "kind": "misconception", "text": "Thresholds are decisions." }),
            None,
        )
        .expect_err("needs the earlier view");
    assert!(e.summary.contains("used to think"));
    let m = fx
        .run(&user(), learning::RECORD, json!({ "kind": "misconception", "text": "Thresholds are decisions.", "before": "Machines decide alone." }), None)
        .expect("ok");
    assert!(
        fx.conn()
            .execute("UPDATE learning_entries SET text = 'x'", [])
            .is_err(),
        "entries are kept as written"
    );
    assert!(fx.conn().execute("DELETE FROM learning_entries", []).is_err());

    let c = fx
        .run(
            &user(),
            learning::CONCEPT_ADD,
            json!({ "term": "Threshold", "definition": "A number.", "source_ids": [] }),
            None,
        )
        .expect("concept");
    let cid = c["id"].as_str().expect("id").to_string();
    fx.run(
        &user(),
        learning::CONCEPT_UPDATE,
        json!({ "term": "Threshold", "definition": "A decision made in advance.", "source_ids": [] }),
        Some((cid.clone(), 1)),
    )
    .expect("update");
    assert!(fx
        .run(
            &user(),
            learning::CONCEPT_UPDATE,
            json!({ "term": "T", "definition": "Stale.", "source_ids": [] }),
            Some((cid.clone(), 1))
        )
        .is_err());
    let v = learning::view(fx.conn()).expect("view");
    let concept = v
        .concepts
        .iter()
        .find(|c| c.id.to_string() == cid)
        .expect("concept");
    assert_eq!(concept.definition, "A decision made in advance.");
    assert_eq!(concept.earlier.len(), 1, "the earlier definition is kept");
    assert!(v
        .entries
        .iter()
        .any(|e| e.id.to_string() == m["id"].as_str().expect("id") && e.kind == LearningKind::Misconception));

    // The student cannot pose as the assistant; the assistant cannot decide.
    assert!(fx
        .run(&user(), learning::SUGGEST_CHANGE, json!({ "note": "x" }), None)
        .is_err());
    let ai = assistant();
    let s = fx
        .run(
            &ai,
            learning::SUGGEST_CHANGE,
            json!({ "note": "Your position seems to have changed." }),
            None,
        )
        .expect("s");
    let sid = s["id"].as_str().expect("id").to_string();
    let e = fx
        .run(
            &ai,
            learning::DECIDE_CHANGE,
            json!({ "accept": true }),
            Some((sid.clone(), 0)),
        )
        .expect_err("assistant decides");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    assert!(fx
        .run(
            &ai,
            learning::RECORD,
            json!({ "kind": "position", "text": "x" }),
            None
        )
        .is_err());
    fx.run(
        &user(),
        learning::DECIDE_CHANGE,
        json!({ "accept": false, "note": "Not really." }),
        Some((sid.clone(), 0)),
    )
    .expect("student decides");
    assert!(
        fx.run(
            &user(),
            learning::DECIDE_CHANGE,
            json!({ "accept": true }),
            Some((sid, 0))
        )
        .is_err(),
        "once"
    );
    let v = learning::view(fx.conn()).expect("view");
    assert_eq!(v.suggestions[0].decided, Some(false));
    assert_eq!(v.suggestions[0].student_note.as_deref(), Some("Not really."));
}

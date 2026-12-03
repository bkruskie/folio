//! The originality check: a paper compared with the project's own files, offline, every match
//! judged from Folio's record. Fixtures: exact copy, lightly edited copy, patchwriting, a proper
//! quotation with its citation, an altered quotation, a common phrase, text inserted from an AI
//! suggestion, a PDF line-break hyphen, the student's own other paper, a figure without credit,
//! and passages that must not be flagged. Plus the time budget on a large project.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use csm::{
    kinds, Actor, BackendKind, CommandEnvelope, Id, MatchJudgement, MatchKind, ModelUsed, OriginalityReport,
    Revision, Target, TextLocator, Usage, WordMark,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::{assistant, claims, documents, originality, project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

/// One passage per line; page = line number (so a line break is also a page break).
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

const HARTMANN: &str = "Coastal wetlands store carbon at rates up to ten times higher than mature tropical forests, making their protection a cost-effective climate strategy.\n\
Sea-level rise threatens to drown these ecosystems unless sediment supply keeps pace with the rising water.\n\
Restoration projects that reconnect rivers to their floodplains have repeatedly re-\n\
stored sediment delivery within a decade of the work.\n\
Managers often underestimate how quickly invasive grasses colonise disturbed marsh edges after storms.\n\
Wetland loss is not a single event but a slow accumulation of small decisions.\n\
It is important to note that the results of this study are preliminary and local.\n";

const SURVEY: &str = "Farmers in the delta reported that saltwater intrusion had reduced rice yields by nearly a third over five years.\n";

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}
fn system() -> Session {
    Session::new(Actor::System)
}
fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}
fn cit(source: &str, locator: Option<&str>) -> Value {
    json!({ "type": "citation", "attrs": { "citationId": Id::<kinds::Citation>::new().to_string(),
        "claimId": null, "evidenceIds": [], "sourceIds": [source], "locator": locator } })
}
fn text(t: &str) -> Value {
    json!({ "type": "text", "text": t })
}
fn para(id: &str, content: Vec<Value>) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": content })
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
        assistant::grant(&mut policy);
        documents::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        assistant::register(&mut core);
        documents::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Wetlands" })),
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
        for (kind, job) in originality::jobs() {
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
        let mut c = CommandEnvelope::new(ty, Some(self.project), payload);
        c.target = target.map(|(record_id, r)| Target {
            record_id,
            expected_revision: Some(Revision(r)),
        });
        self.core.execute(who, &c).map(|o| o.result).expect(ty)
    }

    fn conn(&self) -> &rusqlite::Connection {
        self.core.project_db().expect("open").conn()
    }

    fn source(&mut self, asset: &str, title: &str, family: &str) -> String {
        self.run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "journal_article", "asset_id": asset, "fields": {
                "title": title, "authors": [{ "family": family, "given": "A." }], "issued": "2022" } }),
            None,
        )["id"]
            .as_str()
            .expect("id")
            .to_string()
    }

    fn paper(&mut self, name: &str) -> String {
        self.run(&user(), documents::CREATE, json!({ "name": name }), None)["summary"]["id"]
            .as_str()
            .expect("id")
            .to_string()
    }

    fn save(&mut self, doc: &str, rev: u64, blocks: Vec<Value>, origins: Value) {
        self.run(
            &user(),
            documents::SAVE,
            json!({ "body": { "type": "doc", "content": blocks }, "origins": origins }),
            Some((doc.to_string(), rev)),
        );
    }

    fn check(&self, doc: &str) -> OriginalityReport {
        originality::check(self.conn(), doc, &mut |_, _| true).expect("checked")
    }
}

fn plain(p: &[csm::MarkedPiece]) -> String {
    p.iter().map(|x| x.text.as_str()).collect()
}

/// An accepted assistant suggestion with these words (recorded the way the assistant records it).
fn accepted_suggestion(fx: &mut Fx, words: &str) -> String {
    let model = ModelUsed {
        backend: BackendKind::Ollama,
        model: "fake-7b".into(),
        version: None,
        temperature: 0.2,
        max_tokens: 800,
        context_window: Some(8192),
    };
    let s = fx.run(
        &user(),
        assistant::SESSION_START,
        json!({ "mode": "writing", "model": model }),
        None,
    )["id"]
        .as_str()
        .expect("id")
        .to_string();
    let raw = json!({ "statements": [], "not_found": true, "suggestion": words });
    let usage = Usage {
        prompt_tokens: Some(10),
        completion_tokens: None,
        elapsed_ms: 5,
    };
    let out = fx.run(
        &system(),
        assistant::EXCHANGE_RECORD,
        json!({ "session_id": s, "question": "Suggest a sentence", "passages": [], "raw": raw.to_string(), "usage": usage }),
        None,
    );
    let sug = out["suggestion_id"].as_str().expect("suggestion").to_string();
    fx.run(
        &user(),
        assistant::SUGGESTION_VIEWED,
        json!({}),
        Some((sug.clone(), 1)),
    );
    fx.run(
        &user(),
        assistant::SUGGESTION_ACCEPTED,
        json!({}),
        Some((sug.clone(), 2)),
    );
    sug
}

struct Paper {
    doc: String,
    hartmann: String,
    hartmann_asset: String,
    s: Vec<String>,
}

fn build(fx: &mut Fx) -> Paper {
    let ha = fx.import("hartmann.txt", HARTMANN);
    let su = fx.import("survey.txt", SURVEY);
    let h = fx.source(&ha, "Carbon in the tides", "Hartmann");
    fx.source(&su, "Delta farming survey", "Okafor");

    // The student's other paper in this project (own earlier writing).
    let notes = fx.paper("Field notes essay");
    let own = "In my field notes I described the tidal channel as a living archive of past storms and slow repairs.";
    let n1 = seg();
    fx.save(&notes, 1, vec![para(&n1, vec![text(own)])], json!([]));

    let doc = fx.paper("Wetlands paper");
    let s: Vec<String> = (0..12).map(|_| seg()).collect();
    let ai_words = "Farmers in the delta reported that saltwater intrusion had reduced rice yields by nearly a third over five years.";
    let sug = accepted_suggestion(fx, ai_words);
    let blocks = vec![
        // 0. Exact copy, not cited.
        para(&s[0], vec![text("Coastal wetlands store carbon at rates up to ten times higher than mature tropical forests, making their protection a cost-effective climate strategy.")]),
        // 1. Lightly edited copy, cited but not quoted.
        para(&s[1], vec![text("Sea-level rise threatens to drown these coastal ecosystems unless the sediment supply keeps pace with rising water "), cit(&h, Some("2")), text(".")]),
        // 2. Patchwriting, not cited.
        para(&s[2], vec![text("After storms, invasive grasses quickly colonise the disturbed edges of marshes, something managers frequently underestimate.")]),
        // 3. A proper quotation with its citation (right page).
        para(&s[3], vec![text("As Hartmann puts it, “Wetland loss is not a single event but a slow accumulation of small decisions” "), cit(&h, Some("6")), text(".")]),
        // 4. An altered quotation.
        para(&s[4], vec![text("Another way to say it: “wetland loss is never a single event but a slow accumulation of small decisions” "), cit(&h, Some("6")), text(".")]),
        // 5. A common academic phrase.
        para(&s[5], vec![text("It is important to note that the results of this study are only one part of a larger picture.")]),
        // 6. Inserted from an accepted AI suggestion, not cited.
        para(&s[6], vec![text(ai_words)]),
        // 7. A PDF line-break hyphen, cited with the wrong page.
        para(&s[7], vec![text("Restoration projects that reconnect rivers to their floodplains have repeatedly restored sediment delivery within a decade "), cit(&h, Some("9")), text(".")]),
        // 8. Must not flag: the student's own sentence on the topic.
        para(&s[8], vec![text("Our town's marsh boardwalk was rebuilt last spring with volunteer labour and donated timber from the old pier.")]),
        // 9. Must not flag: a real paraphrase, cited.
        para(&s[9], vec![text("Because marshes hold so much carbon, keeping them intact is among the cheapest ways to slow warming "), cit(&h, Some("1")), text(".")]),
        // 10. Own writing from the other paper.
        para(&s[10], vec![text(own)]),
        // 11. A picture from the source, placed without a credit.
        json!({ "type": "image", "attrs": { "segmentId": s[11], "assetId": ha, "alt": "" } }),
    ];
    let origins = json!([{ "segment_id": s[6], "origin": { "type": "ai_inserted", "suggestion_id": sug } }]);
    fx.save(&doc, 1, blocks, origins);
    Paper {
        doc,
        hartmann: h,
        hartmann_asset: ha,
        s,
    }
}

fn in_seg<'a>(r: &'a OriginalityReport, s: &str) -> Vec<&'a csm::OriginalityMatch> {
    r.matches.iter().filter(|m| m.segment_id == s).collect()
}

#[test]
fn each_fixture_is_matched_and_judged_from_the_record() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let r = fx.check(&p.doc);

    // 0. Exact copy, not cited: the whole sentence, with its exact place.
    let m = in_seg(&r, &p.s[0]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].kind, MatchKind::Exact);
    assert_eq!(m[0].judgement, MatchJudgement::NotCited);
    assert_eq!(m[0].words, 22);
    assert_eq!(m[0].place.name, "hartmann.txt");
    assert_eq!((m[0].place.page_start, m[0].place.line_start), (Some(1), 1));
    assert_eq!(m[0].place.source_ids, vec![p.hartmann.clone()]);
    assert!(m[0].paper.iter().all(|x| x.mark != WordMark::Different));
    assert!(m[0].fix.contains("quotation marks"));

    // 1. Lightly edited copy, cited: too close to be a paraphrase; differing words marked.
    let m = in_seg(&r, &p.s[1]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].kind, MatchKind::Edited);
    assert_eq!(m[0].judgement, MatchJudgement::CitedNotQuoted);
    assert!(m[0].cited && !m[0].quoted);
    let sim = m[0].similarity.as_ref().expect("measure");
    assert!(sim.shared * 10 >= sim.content_words * 8, "{sim:?}");
    assert!(m[0]
        .paper
        .iter()
        .any(|x| x.mark == WordMark::Different && x.text.contains("coastal")));

    // 2. Patchwriting: reordered, not cited.
    let m = in_seg(&r, &p.s[2]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].kind, MatchKind::Patchwriting);
    assert_eq!(m[0].judgement, MatchJudgement::NotCited);
    assert!(m[0].explanation.contains("content words"));
    assert_eq!(m[0].place.page_start, Some(5));

    // 3. A proper quotation and citation: fine, and no flag.
    let m = in_seg(&r, &p.s[3]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].judgement, MatchJudgement::QuotedCited);
    assert!(m[0].quoted && m[0].cited);
    assert!(!r
        .flags
        .iter()
        .any(|f| f.segment_id.as_deref() == Some(p.s[3].as_str())));

    // 4. An altered quotation: still a quotation with its citation, but flagged with the diff.
    let f: Vec<_> = r
        .flags
        .iter()
        .filter(|f| f.segment_id.as_deref() == Some(p.s[4].as_str()))
        .collect();
    assert_eq!(f.len(), 1, "{f:#?}");
    assert_eq!(f[0].kind, "quotation_differs");
    assert!(plain(&f[0].source).contains("single event"));

    // 5. A common phrase: counted as such, nothing to do.
    let m = in_seg(&r, &p.s[5]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].judgement, MatchJudgement::CommonPhrase);

    // 6. AI-inserted text matching a source: the route is named, the words were in the suggestion.
    let m = in_seg(&r, &p.s[6]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].judgement, MatchJudgement::AiOrPaste);
    assert_eq!(m[0].place.name, "survey.txt");
    assert!(m[0]
        .arrived
        .iter()
        .any(|a| a.kind == "ai_suggestion" && a.words_in_it));
    assert!(m[0].explanation.contains("AI suggestion you accepted"));

    // 7. A PDF line-break hyphen ("re-⏎stored") is still an exact match, across two pages, and
    // the citation's page 9 does not hold the words.
    let m = in_seg(&r, &p.s[7]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].kind, MatchKind::Exact);
    assert_eq!(m[0].judgement, MatchJudgement::CitedNotQuoted);
    assert_eq!((m[0].place.page_start, m[0].place.page_end), (Some(3), Some(4)));
    assert!(r
        .flags
        .iter()
        .any(|f| f.kind == "cited_page_mismatch" && f.segment_id.as_deref() == Some(p.s[7].as_str())));
    // …while the right pages (1, 2 and 6) gave no page flag.
    assert_eq!(
        r.flags.iter().filter(|f| f.kind == "cited_page_mismatch").count(),
        1
    );

    // 8 and 9. Must not flag: the student's own sentence, and a real paraphrase.
    assert!(in_seg(&r, &p.s[8]).is_empty(), "{:#?}", in_seg(&r, &p.s[8]));
    assert!(in_seg(&r, &p.s[9]).is_empty(), "{:#?}", in_seg(&r, &p.s[9]));

    // 10. The student's other paper.
    let m = in_seg(&r, &p.s[10]);
    assert_eq!(m.len(), 1, "{m:#?}");
    assert_eq!(m[0].judgement, MatchJudgement::OwnWriting);
    assert_eq!(m[0].place.kind, "paper");

    // 11. The picture from a source without a credit.
    assert!(r
        .flags
        .iter()
        .any(|f| f.kind == "figure_without_credit" && f.record_id.as_deref() == Some(p.hartmann.as_str())));
    let _ = &p.hartmann_asset;

    // Counts: each category's words add up to the words in matches; no single score.
    let sum: u32 = r.categories.iter().map(|c| c.words).sum();
    assert_eq!(sum, r.matched_words);
    assert!(r.matched_words < r.paper_words);
    let not_cited = r
        .categories
        .iter()
        .find(|c| c.judgement == MatchJudgement::NotCited)
        .expect("row");
    assert_eq!(not_cited.matches, 2);
    assert!(r.caveats.iter().any(|c| c.contains("not a measure of honesty")));
    assert_eq!(r.sources[0].name, "hartmann.txt");
    assert!(!r.paraphrase_note.is_empty() && r.measure.len() >= 4);

    // Stored, and read back as current; stale once the paper is saved again.
    let stored = originality::report(fx.conn(), &p.doc)
        .expect("read")
        .expect("stored");
    assert!(!stored.stale);
    assert_eq!(stored.matches.len(), r.matches.len());

    // The instructor's section and the citation check's quotation finding.
    let rendered = originality::rendered(fx.conn(), &p.doc)
        .expect("r")
        .expect("report");
    assert!(rendered.markdown.contains("Originality check") && rendered.markdown.contains("Not cited"));
    let report = domain::provreport::project_report(fx.conn(), "Wetlands", csm::now_ms()).expect("report");
    assert!(
        report.markdown.contains("Originality check — Wetlands paper"),
        "{}",
        report.markdown
    );
    let cc = domain::citecheck::check(fx.conn(), csm::CitationStyle::Apa7).expect("check");
    let q: Vec<_> = cc
        .findings
        .iter()
        .filter(|f| f.kind == "quotation_not_word_for_word")
        .collect();
    assert_eq!(q.len(), 1, "only the altered quotation: {q:#?}");
    assert!(q[0].message.contains("never a single event"));
}

#[test]
fn a_save_rechecks_only_what_changed_and_the_task_queue_runs_it() {
    let mut fx = Fx::new();
    let p = build(&mut fx);
    let first = fx.check(&p.doc);
    assert_eq!(first.passages_reused, 0);
    let again = fx.check(&p.doc);
    assert_eq!(again.passages_checked, 0, "nothing changed, nothing re-matched");

    // Change one passage: only it is matched again. Fix the uncited copy by quoting and citing.
    let doc: csm::DocumentView = documents::get(fx.conn(), p.doc.parse().expect("id"))
        .expect("read")
        .expect("doc");
    let mut body = doc.body.clone();
    body["content"][0] = para(
        &p.s[0],
        vec![
            text("“Coastal wetlands store carbon at rates up to ten times higher than mature tropical forests, making their protection a cost-effective climate strategy” "),
            cit(&p.hartmann, Some("1")),
            text("."),
        ],
    );
    fx.run(
        &user(),
        documents::SAVE,
        json!({ "body": body, "origins": [] }),
        Some((p.doc.clone(), doc.summary.revision.0)),
    );
    assert!(
        originality::report(fx.conn(), &p.doc)
            .expect("r")
            .expect("s")
            .stale
    );

    // Through the task queue, as a save does in the app.
    let app = fx.core.app_db().conn();
    let t = originality::enqueue(app, fx.project, &p.doc, "test").expect("queued");
    assert!(t.is_some());
    assert!(
        originality::enqueue(app, fx.project, &p.doc, "test")
            .expect("q")
            .is_none(),
        "one waiting check per paper"
    );
    fx.sched.poke();
    assert!(fx.sched.wait_idle(Duration::from_secs(30)), "check finished");
    let r = originality::report(fx.conn(), &p.doc)
        .expect("r")
        .expect("stored");
    assert!(!r.stale);
    assert_eq!(r.passages_checked, 1, "only the changed passage");
    let m = in_seg(&r, &p.s[0]);
    assert_eq!(m[0].judgement, MatchJudgement::QuotedCited);
}

// ---------------------------------------------------------------------------------------------
// Budget: a 5,000-word paper against 20 files of 30 pages

/// Deterministic made-up words, so unrelated texts share no runs by accident.
struct Words(u64);
impl Words {
    fn next(&mut self) -> String {
        const SYL: &[&str] = &[
            "ka", "lo", "mi", "ne", "ru", "sa", "te", "vo", "pa", "di", "go", "fu", "be", "zo", "ri", "ma",
        ];
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        let n = 2 + (self.0 % 3) as usize;
        let mut w = String::new();
        let mut x = self.0 >> 8;
        for _ in 0..n {
            w.push_str(SYL[(x % SYL.len() as u64) as usize]);
            x /= SYL.len() as u64;
        }
        w
    }
    fn sentence(&mut self, n: usize) -> String {
        let mut s: Vec<String> = (0..n).map(|_| self.next()).collect();
        s[0] = {
            let mut c = s[0].chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        };
        format!("{}.", s.join(" "))
    }
}

#[test]
fn a_5000_word_paper_against_20_files_of_30_pages_is_checked_within_budget() {
    let mut fx = Fx::new();
    let mut g = Words(0x9E37_79B9_7F4A_7C15);
    // 20 files × 30 pages × ~450 words, written straight into the project's store.
    let mut copied: Vec<String> = Vec::new();
    {
        let conn = fx.conn();
        for f in 0..20 {
            let id = Id::<kinds::SourceAsset>::new().to_string();
            let mut segs = Vec::new();
            for page in 1..=30u32 {
                let mut lines = Vec::new();
                for _ in 0..30 {
                    lines.push(g.sentence(15));
                }
                let t = lines.join(" ");
                if page % 10 == 0 && copied.len() < 6 {
                    copied.push(lines[3].clone());
                }
                segs.push((page, t));
            }
            let all: String = segs
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            conn.execute(
                "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, text, revision, created_at, updated_at)
                 VALUES (?1, ?2, 'text/plain', ?3, ?4, 'kept', 'extracted', ?5, 1, 0, 0)",
                rusqlite::params![id, format!("file{f}.txt"), all.len() as i64, format!("{f:064}"), all],
            )
            .expect("asset");
            let mut at = 0u32;
            for (seq, (page, t)) in segs.iter().enumerate() {
                let n = t.chars().count() as u32;
                conn.execute(
                    "INSERT INTO asset_segments (asset_id, seq, text, line_start, line_end, char_start, char_end, page)
                     VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7)",
                    rusqlite::params![id, seq as i64, t, seq as i64 + 1, at, at + n, page],
                )
                .expect("segment");
                at += n + 1;
            }
        }
    }
    // The paper: 5,000 words in 50 paragraphs, six of them carrying a copied sentence.
    let doc = fx.paper("Long paper");
    let mut blocks = Vec::new();
    let mut ids = Vec::new();
    for i in 0..50 {
        let id = seg();
        let mut sents: Vec<String> = (0..6).map(|_| g.sentence(17)).collect();
        if i % 8 == 0 {
            if let Some(c) = copied.get(i / 8) {
                sents[2] = c.clone();
            }
        }
        blocks.push(para(&id, vec![text(&sents.join(" "))]));
        ids.push(id);
    }
    fx.save(&doc, 1, blocks.clone(), json!([]));

    let t0 = Instant::now();
    let r = fx.check(&doc);
    let cold = t0.elapsed();
    assert!(r.paper_words >= 5_000, "{}", r.paper_words);
    let exact = r.matches.iter().filter(|m| m.kind == MatchKind::Exact).count();
    assert_eq!(exact, 6, "the six copied sentences, nothing else");
    assert_eq!(r.corpus.files, 20);

    // Save with one paragraph changed: only it is matched again, the files' index is reused.
    blocks[1] = para(&ids[1], vec![text(&g.sentence(40))]);
    fx.save(&doc, 2, blocks, json!([]));
    let t1 = Instant::now();
    let r2 = fx.check(&doc);
    let warm = t1.elapsed();
    assert_eq!(r2.passages_checked, 1);
    assert_eq!(r2.passages_reused, 49);
    eprintln!(
        "originality budget: {} words vs {} file words: cold {:?}, after one edit {:?} ({} build)",
        r.paper_words,
        20 * 30 * 30 * 15,
        cold,
        warm,
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "optimised"
        }
    );
    // The budget is for optimised builds (the app); unoptimised test builds (about ten times slower) get four times more.
    let budget = if cfg!(debug_assertions) {
        Duration::from_secs(8)
    } else {
        Duration::from_secs(2)
    };
    assert!(cold < budget, "cold check took {cold:?}");
    assert!(warm < budget / 4, "incremental check took {warm:?}");
}

//! Acceptance tests for Glass Screen: pictures as sources and figures as evidence with three
//! layers kept apart (visible, model reads, your description), and the rule that a model's
//! reading never becomes a statistic.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, CommandEnvelope, ErrorCode, FigureView, Id, Revision, Target, TextLocator, TextOrigin,
};
use domain::assets::{self, Extracted, Extractor};
use domain::migrations::APP;
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::vision::{self, ImageMeta};
use domain::{assistant as ai, claims, project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

/// What OCR "read" from the test picture: the only text that counts as visible.
const OCR: &str = "Figure 2. Reported incidents fell 37% between 2019 and 2021.";

/// Stands in for the extractor child + OCR: pictures yield OCR text (page-less locator) and their
/// facts; text files are read as text.
fn picture_extractor() -> Extractor {
    Arc::new(|path: &Path, media: &str| {
        if vision::is_image(media) {
            let len = OCR.chars().count() as u32;
            return Ok(Extracted {
                text: OCR.into(),
                segments: vec![(
                    OCR.into(),
                    TextLocator {
                        line_start: 1,
                        line_end: 1,
                        char_start: 0,
                        char_end: len,
                        page: None,
                    },
                )],
                text_origin: TextOrigin::Ocr,
                image: Some(ImageMeta {
                    format: "png".into(),
                    width: 1200,
                    height: 800,
                    thumbnail_png: vec![0x89, b'P', b'N', b'G'],
                }),
                ..Default::default()
            });
        }
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let len = text.chars().count() as u32;
        Ok(Extracted {
            segments: vec![(
                text.clone(),
                TextLocator {
                    line_start: 1,
                    line_end: 1,
                    char_start: 0,
                    char_end: len,
                    page: None,
                },
            )],
            text,
            ..Default::default()
        })
    })
}

/// A file that starts like a PNG (import checks the signature; decoding happens in the child).
fn png_bytes() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend_from_slice(&[0u8; 64]);
    b
}

fn system() -> Session {
    Session::new(Actor::System)
}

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
        vision::grant(&mut policy);
        ai::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        vision::register(&mut core);
        ai::register(&mut core);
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
        for (kind, job) in assets::jobs(picture_extractor()) {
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
    fn import(&mut self, name: &str, body: &[u8]) -> Id<kinds::SourceAsset> {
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

fn fig(v: &Value) -> FigureView {
    serde_json::from_value(v.clone()).expect("figure view")
}

impl Fx {
    fn capture(&mut self, asset: Id<kinds::SourceAsset>) -> FigureView {
        let v = self
            .run(
                &user(),
                vision::CAPTURE,
                json!({ "asset_id": asset, "area": { "page": null, "x": 0.1, "y": 0.2, "w": 0.5, "h": 0.4 } }),
                None,
            )
            .expect("captured");
        fig(&v)
    }
    fn on(
        &mut self,
        who: &Session,
        ty: &str,
        f: &FigureView,
        payload: Value,
    ) -> Result<FigureView, csm::ErrorEnvelope> {
        self.run(who, ty, payload, Some((f.evidence_id.to_string(), f.revision.0)))
            .map(|v| fig(&v))
    }
    fn latest(&self, f: &FigureView) -> FigureView {
        vision::figure(self.conn(), f.evidence_id)
            .expect("read")
            .expect("exists")
    }
    /// Glass Screen as the host runs it: the model's answer recorded by Folio as a session of its
    /// own (mode "vision"), then the assistant inside that session. Returns the reader's session.
    fn vision_session(&mut self, f: &FigureView, text: &str, model: &str, tokens: Option<u64>) -> Session {
        let used = ai::model_used(csm::BackendKind::BuiltIn, model, 0.1, 400, Some(4096), None);
        let v = self
            .run(
                &system(),
                ai::VISION_RECORD,
                json!({ "model": used, "evidence_id": f.evidence_id, "prompt": "Describe this figure.",
                        "raw": text, "usage": { "prompt_tokens": tokens, "completion_tokens": tokens, "elapsed_ms": 1200 } }),
                None,
            )
            .expect("recorded");
        Session::new(Actor::Assistant {
            session_id: v["session_id"].as_str().expect("id").parse().expect("id"),
        })
    }
    fn claim(&mut self, text: &str, evidence: Vec<String>) -> Result<Value, csm::ErrorEnvelope> {
        self.run(
            &user(),
            claims::CREATE,
            json!({ "text": text, "kind": "statistic", "evidence": evidence }),
            None,
        )
    }
}

#[test]
fn pictures_are_checked_by_content_and_their_text_is_marked_as_ocr() {
    let mut fx = Fx::new();
    let a = fx.import("chart.png", &png_bytes());
    let v = vision::visual(fx.conn(), a).expect("read").expect("exists");
    assert_eq!(
        v.text_origin,
        TextOrigin::Ocr,
        "OCR text is labelled, never passed off as a text layer"
    );
    let img = v.image.expect("facts");
    assert_eq!((img.width, img.height, img.format.as_str()), (1200, 800, "png"));
    assert!(vision::thumbnail(fx.conn(), a).expect("read").is_some());
    let t = assets::text(fx.conn(), a).expect("read").expect("text");
    assert_eq!(t.segments[0].locator.page, None, "a picture has no pages");
    assert_eq!(t.text, OCR);

    // A text file named .png never gets in: the content is checked, not the name.
    let p = fx.dir.path().join("inbox").join("fake.png");
    std::fs::write(&p, "just text").expect("write");
    let c = CommandEnvelope::new(assets::IMPORT, None, json!({ "paths": [p.to_string_lossy()] }));
    fx.core.execute(&user(), &c).expect("queued");
    fx.sched.poke();
    assert!(fx.sched.wait_idle(Duration::from_secs(15)));
    assert!(assets::list(fx.conn())
        .expect("list")
        .iter()
        .all(|a| a.name != "fake.png"));
    // So does a text file, as before.
    let doc = fx.import("notes.txt", b"plain words");
    let v = vision::visual(fx.conn(), doc).expect("read").expect("exists");
    assert_eq!(v.text_origin, TextOrigin::TextLayer);
    assert!(v.image.is_none());
}

#[test]
fn the_three_layers_of_a_figure_stay_apart() {
    let mut fx = Fx::new();
    let a = fx.import("chart.png", &png_bytes());
    let f = fx.capture(a);
    assert_eq!(
        (
            f.visible_text.as_deref(),
            f.model_reading.as_ref(),
            f.your_description.as_deref()
        ),
        (None, None, None)
    );
    let ev = research::evidence_item(fx.conn(), f.evidence_id)
        .expect("read")
        .expect("evidence");
    assert_eq!(ev.kind, csm::EvidenceKind::Figure);
    assert_eq!(
        ev.text, "Figure from chart.png",
        "the evidence words are a label, never a reading"
    );

    // Visible: recorded by Folio itself, never by the window or the assistant.
    let denied = fx
        .on(&user(), vision::VISIBLE, &f, json!({ "text": "made up" }))
        .expect_err("refused");
    assert_eq!(denied.code, ErrorCode::AuthDenied);
    assert_eq!(
        fx.on(&assistant(), vision::VISIBLE, &f, json!({ "text": "made up" }))
            .expect_err("refused")
            .code,
        ErrorCode::AuthDenied
    );
    let f = fx
        .on(&system(), vision::VISIBLE, &f, json!({ "text": OCR }))
        .expect("visible");

    // Model reads: only the assistant, and only into its own layer.
    assert_eq!(
        fx.on(&user(), vision::READ, &f, json!({ "text": "x", "model": "m" }))
            .expect_err("refused")
            .code,
        ErrorCode::AuthDenied
    );
    // Not inside a recorded Glass Screen session: refused.
    assert!(fx
        .on(
            &assistant(),
            vision::READ,
            &f,
            json!({ "text": "x", "model": "m" })
        )
        .is_err());
    let reader = fx.vision_session(
        &f,
        "A bar chart; incidents fell about 42%.",
        "qwen2.5-vl-3b",
        Some(310),
    );
    // The reading must be the session's recorded answer, by the session's model.
    assert!(fx
        .on(
            &reader,
            vision::READ,
            &f,
            json!({ "text": "Something else.", "model": "qwen2.5-vl-3b" })
        )
        .is_err());
    assert!(fx
        .on(
            &reader,
            vision::READ,
            &f,
            json!({ "text": "A bar chart; incidents fell about 42%.", "model": "other" })
        )
        .is_err());
    let f = fx
        .on(
            &reader,
            vision::READ,
            &f,
            json!({ "text": "A bar chart; incidents fell about 42%.", "model": "qwen2.5-vl-3b" }),
        )
        .expect("read");
    assert!(
        fx.on(
            &reader,
            vision::READ,
            &f,
            json!({ "text": "A bar chart; incidents fell about 42%.", "model": "qwen2.5-vl-3b" })
        )
        .is_err(),
        "one reading per session"
    );
    let r = f.model_reading.clone().expect("reading");
    assert_eq!(r.model, "qwen2.5-vl-3b");
    let Actor::Assistant { session_id } = reader.actor().clone() else {
        unreachable!()
    };
    assert_eq!(
        r.session_id, session_id,
        "the reading names the session that made it"
    );
    assert_eq!(
        f.visible_text.as_deref(),
        Some(OCR),
        "a reading never touches what is visible"
    );
    assert_eq!(
        f.your_description, None,
        "a reading never becomes your description"
    );

    // Your description: the student's own words, declared; the assistant cannot write it.
    assert_eq!(
        fx.on(&assistant(), vision::DESCRIBE, &f, json!({ "description": "x" }))
            .expect_err("refused")
            .code,
        ErrorCode::AuthDenied
    );
    let f = fx
        .on(
            &user(),
            vision::DESCRIBE,
            &f,
            json!({ "description": "Incidents by year, 2019 to 2021." }),
        )
        .expect("described");
    assert_eq!(
        f.your_description.as_deref(),
        Some("Incidents by year, 2019 to 2021.")
    );
    assert_eq!(f.visible_text.as_deref(), Some(OCR));
    assert_eq!(
        f.model_reading.as_ref().map(|r| r.text.as_str()),
        Some("A bar chart; incidents fell about 42%.")
    );

    // A second reading is added, the first kept; neither can be edited or deleted.
    let again = fx.vision_session(&f, "Second look.", "m2", None);
    fx.on(
        &again,
        vision::READ,
        &f,
        json!({ "text": "Second look.", "model": "m2" }),
    )
    .expect("again");
    assert_eq!(vision::readings(fx.conn(), f.evidence_id).expect("read").len(), 2);
    assert!(fx
        .conn()
        .execute("UPDATE figure_readings SET text = 'fact'", [])
        .is_err());
    assert!(fx.conn().execute("DELETE FROM figure_readings", []).is_err());
    assert!(
        fx.conn().execute("UPDATE figures SET x = 0.9", []).is_err(),
        "a figure's place is fixed"
    );

    // A stale revision is refused.
    let stale = fx
        .on(&user(), vision::DESCRIBE, &f, json!({ "description": "y" }))
        .expect_err("refused");
    assert_eq!(stale.code, ErrorCode::ConflictStaleRevision);
}

#[test]
fn a_model_reading_can_never_become_a_statistic() {
    let mut fx = Fx::new();
    let a = fx.import("chart.png", &png_bytes());
    let f = fx.capture(a);
    let id = f.evidence_id.to_string();

    // Nothing visible yet: no number can be confirmed, and no statistic may cite the figure.
    let reader = fx.vision_session(&f, "Incidents fell 42%.", "m", Some(100));
    let f = fx
        .on(
            &reader,
            vision::READ,
            &f,
            json!({ "text": "Incidents fell 42%.", "model": "m" }),
        )
        .expect("read");
    let e = fx
        .on(&user(), vision::CONFIRM_NUMBER, &f, json!({ "number": "42%" }))
        .expect_err("refused");
    assert!(
        e.summary.contains("A model's reading cannot become a statistic"),
        "{}",
        e.summary
    );
    let e = fx
        .claim("Incidents fell 42% between 2019 and 2021.", vec![id.clone()])
        .expect_err("refused");
    assert!(
        e.summary.contains("A model's reading cannot become a statistic"),
        "{}",
        e.summary
    );

    // Folio reads the figure's text. The model's number is not in it, so it is refused.
    let f = fx
        .on(&system(), vision::VISIBLE, &fx.latest(&f), json!({ "text": OCR }))
        .expect("visible");
    let e = fx
        .on(&user(), vision::CONFIRM_NUMBER, &f, json!({ "number": "42%" }))
        .expect_err("refused");
    assert!(
        e.summary.contains("A model's reading cannot become a statistic"),
        "{}",
        e.summary
    );
    // Part of a visible number is not a visible number.
    assert!(fx
        .on(&user(), vision::CONFIRM_NUMBER, &f, json!({ "number": "7%" }))
        .is_err());
    assert!(fx
        .on(&user(), vision::CONFIRM_NUMBER, &f, json!({ "number": "201" }))
        .is_err());
    // Still no statistic until the student confirms a visible number.
    assert!(fx
        .claim("Incidents fell 37% between 2019 and 2021.", vec![id.clone()])
        .is_err());
    // The database itself refuses a confirmed number that is not visible.
    assert!(fx
        .conn()
        .execute(
            "UPDATE figures SET confirmed_number = '42%' WHERE evidence_id = ?1",
            [&id]
        )
        .is_err());

    let f = fx
        .on(&user(), vision::CONFIRM_NUMBER, &f, json!({ "number": "37%" }))
        .expect("confirmed");
    assert_eq!(f.confirmed_number.as_deref(), Some("37%"));
    // The statistic must state the confirmed number, not the model's.
    let e = fx
        .claim("Incidents fell 42% between 2019 and 2021.", vec![id.clone()])
        .expect_err("refused");
    assert!(e.summary.contains("number you confirmed"), "{}", e.summary);
    fx.claim(
        "Reported incidents fell 37% between 2019 and 2021.",
        vec![id.clone()],
    )
    .expect("a confirmed, visible number backs the statistic");

    // If Folio re-reads the figure and the number is gone, the confirmation goes with it.
    let f = fx
        .on(
            &system(),
            vision::VISIBLE,
            &f,
            json!({ "text": "Figure 2 (illegible)" }),
        )
        .expect("re-read");
    assert_eq!(f.confirmed_number, None);
}

#[test]
fn a_figure_needs_a_real_region_of_a_picture_or_page() {
    let mut fx = Fx::new();
    let a = fx.import("chart.png", &png_bytes());
    let doc = fx.import("notes.txt", b"plain words");
    for (asset, area, why) in [
        (
            a,
            json!({ "page": null, "x": 0.5, "y": 0.5, "w": 0.6, "h": 0.1 }),
            "outside",
        ),
        (
            a,
            json!({ "page": null, "x": 0.1, "y": 0.1, "w": 0.0, "h": 0.1 }),
            "empty",
        ),
        (
            a,
            json!({ "page": 2, "x": 0.1, "y": 0.1, "w": 0.1, "h": 0.1 }),
            "a picture has no pages",
        ),
        (
            doc,
            json!({ "page": null, "x": 0.1, "y": 0.1, "w": 0.1, "h": 0.1 }),
            "text file",
        ),
    ] {
        let r = fx.run(
            &user(),
            vision::CAPTURE,
            json!({ "asset_id": asset, "area": area }),
            None,
        );
        assert_eq!(
            r.expect_err("refused").code,
            ErrorCode::ValidationPayload,
            "{why}"
        );
    }
    assert!(
        vision::figures(fx.conn(), None).expect("list").is_empty(),
        "nothing was written"
    );
}

#[test]
fn a_project_from_before_pictures_keeps_its_files_and_evidence() {
    let dir = tempfile::tempdir().expect("tmp");
    let path = dir.path().join("p.sqlite");
    let all = domain::migrations::PROJECT;
    let old = &all[..all.len() - 1];
    {
        let db = Database::open(&path, old, &dir.path().join("b")).expect("old db");
        db.conn()
            .execute_batch(
                "INSERT INTO assets (id, name, media_type, size, sha256, retention, extraction, text, revision, created_at, updated_at)
                 VALUES ('ast_x', 'a.txt', 'text/plain', 3, 'abc', 'kept', 'extracted', 'abc', 1, 1, 1);
                 INSERT INTO evidence (id, kind, text, asset_id, author, state, revision, created_at, updated_at)
                 VALUES ('evd_x', 'paraphrase', 'abc', 'ast_x', '{\"type\":\"student\"}', 'accepted', 1, 1, 1);",
            )
            .expect("seed");
    }
    let db = Database::open(&path, domain::migrations::PROJECT, &dir.path().join("b")).expect("migrated");
    let (name, origin): (String, String) = db
        .conn()
        .query_row(
            "SELECT name, text_origin FROM assets WHERE id = 'ast_x'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("kept");
    assert_eq!((name.as_str(), origin.as_str()), ("a.txt", "text_layer"));
    let fk: i64 = db
        .conn()
        .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0))
        .expect("check");
    assert_eq!(fk, 0, "every reference to a file still holds");
}

#[test]
fn a_figure_reading_is_an_assistant_session_and_is_in_the_ai_statement() {
    let mut fx = Fx::new();
    let a = fx.import("chart.png", &png_bytes());
    let f = fx.capture(a);
    // The window cannot record a model's reading, nor open a vision session itself.
    assert_eq!(
        fx.run(
            &user(),
            ai::VISION_RECORD,
            json!({ "model": ai::model_used(csm::BackendKind::BuiltIn, "m", 0.1, 400, None, None),
                    "evidence_id": f.evidence_id, "prompt": "p", "raw": "r",
                    "usage": { "prompt_tokens": null, "completion_tokens": null, "elapsed_ms": 1 } }),
            None,
        )
        .expect_err("refused")
        .code,
        ErrorCode::AuthDenied
    );
    assert!(fx
        .run(
            &user(),
            ai::SESSION_START,
            json!({ "mode": "vision", "model": ai::model_used(csm::BackendKind::BuiltIn, "m", 0.1, 400, None, None) }),
            None,
        )
        .is_err());

    let reader = fx.vision_session(
        &f,
        "A bar chart of incidents by year.",
        "qwen2.5-vl-3b",
        Some(250),
    );
    fx.on(
        &reader,
        vision::READ,
        &f,
        json!({ "text": "A bar chart of incidents by year.", "model": "qwen2.5-vl-3b" }),
    )
    .expect("read");
    let Actor::Assistant { session_id } = reader.actor().clone() else {
        unreachable!()
    };
    // The session lists it, with its model and the tokens as reported, and it is closed.
    let sessions = ai::sessions(fx.conn()).expect("sessions");
    assert_eq!(sessions.len(), 1);
    let s = &sessions[0];
    assert_eq!(
        (s.id, s.mode, s.model.model.as_str()),
        (session_id, csm::AssistMode::Vision, "qwen2.5-vl-3b")
    );
    assert!(s.ended_at.is_some());
    assert_eq!(
        (s.exchanges, s.prompt_tokens, s.completion_tokens),
        (1, Some(250), Some(250))
    );
    assert!(s.messages[0]
        .content
        .as_deref()
        .is_some_and(|q| q.contains(&f.evidence_id.to_string()) && q.contains("Figure from chart.png")));
    assert_eq!(
        s.messages[1].content.as_deref(),
        Some("A bar chart of incidents by year.")
    );
    // A second reading whose runtime reported no tokens.
    let again = fx.vision_session(&f, "Bars for 2019-2021.", "qwen2.5-vl-3b", None);
    fx.on(
        &again,
        vision::READ,
        &fx.latest(&f),
        json!({ "text": "Bars for 2019-2021.", "model": "qwen2.5-vl-3b" }),
    )
    .expect("read again");

    // The AI statement counts both as AI use, names model, time and figure, and says plainly
    // that one did not report its tokens.
    let facts = domain::provreport::ai_facts(fx.conn()).expect("facts");
    assert_eq!(facts.sessions, 2);
    assert_eq!(facts.help.get("Glass Screen figure reading"), Some(&2));
    assert_eq!(facts.figure_readings.len(), 2);
    assert_eq!(facts.figure_readings[0].figure, "Figure from chart.png");
    assert_eq!(facts.figure_readings[0].tokens_in, Some(250));
    assert_eq!(facts.figure_readings[1].tokens_in, None);
    assert_eq!((facts.tokens_in, facts.tokens_in_unreported), (Some(250), 1));
    let st = domain::provreport::ai_statement(fx.conn(), "Paper", csm::now_ms()).expect("statement");
    assert!(
        st.markdown.contains("Glass Screen: model readings of figures"),
        "{}",
        st.markdown
    );
    assert!(st.markdown.contains("qwen2.5-vl-3b"));
    assert!(
        st.html.contains(&f.evidence_id.to_string()),
        "the figure is named"
    );
    assert!(st.markdown.contains("never used as a fact"));
    assert!(
        st.markdown
            .contains("Tokens in: 250 reported by 1 of 2 exchange(s); the other 1 did not report it"),
        "{}",
        st.markdown
    );
    assert!(st.markdown.contains("not reported, not zero"));
}

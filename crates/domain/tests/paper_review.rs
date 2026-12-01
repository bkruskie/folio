//! Acceptance tests for reviewing a paper: comments anchored by Folio that follow edits honestly
//! (and say so when their words are gone), never deleted, audited, with assistant comments only
//! as suggestions; figures placed with captions and credits in the paper's style and alt text
//! only from the student; and two versions compared passage by passage.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use csm::{
    kinds, Actor, CommandEnvelope, DocumentView, ErrorCode, Id, Revision, Target, TextLocator, TextOrigin,
};
use domain::assets::{self, Extracted, Extractor};
use domain::comments::{self, AnchorState, CommentView};
use domain::compare::{self, Op, Status};
use domain::migrations::APP;
use domain::paperfigures::{self, PlacementRequest};
use domain::scheduler::{Scheduler, SchedulerConfig};
use domain::vision::{self, ImageMeta};
use domain::{assistant as ai, claims, documents, project, research, tasks, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

const OCR: &str = "Incidents by year";

fn extractor() -> Extractor {
    Arc::new(|_path: &Path, _media: &str| {
        let len = OCR.chars().count() as u32;
        Ok(Extracted {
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
        })
    })
}

fn user() -> Session {
    Session::new(Actor::User)
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn para(id: &str, text: &str) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": text }] })
}

fn doc(blocks: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": blocks })
}

struct Fx {
    dir: tempfile::TempDir,
    core: Core,
    sched: Scheduler,
    project: Id<kinds::Project>,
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
        documents::grant(&mut policy);
        comments::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        assets::register(&mut core);
        tasks::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        vision::register(&mut core);
        ai::register(&mut core);
        documents::register(&mut core);
        comments::register(&mut core);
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
        for (kind, job) in assets::jobs(extractor()) {
            sched.register(kind, job);
        }
        Self {
            dir,
            core,
            sched,
            project: id,
        }
    }

    fn import(&mut self, name: &str) -> Id<kinds::SourceAsset> {
        let p = self.dir.path().join("inbox").join(name);
        std::fs::create_dir_all(p.parent().expect("parent")).expect("mkdir");
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend_from_slice(&[0u8; 64]);
        b.extend_from_slice(name.as_bytes());
        std::fs::write(&p, b).expect("write");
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

    fn paper(&mut self, blocks: Vec<Value>) -> DocumentView {
        let d: DocumentView = serde_json::from_value(
            self.run(&user(), documents::CREATE, json!({ "name": "Paper" }), None)
                .expect("create"),
        )
        .expect("view");
        self.save(&d, doc(blocks))
    }

    fn save(&mut self, d: &DocumentView, body: Value) -> DocumentView {
        serde_json::from_value(
            self.run(
                &user(),
                documents::SAVE,
                json!({ "body": body, "origins": [] }),
                Some((d.summary.id.to_string(), d.summary.revision.0)),
            )
            .expect("save"),
        )
        .expect("view")
    }

    fn comment(
        &mut self,
        who: &Session,
        d: &DocumentView,
        seg: &str,
        start: u32,
        end: u32,
        text: &str,
    ) -> Result<CommentView, csm::ErrorEnvelope> {
        let ty = if matches!(who.actor(), Actor::Assistant { .. }) {
            comments::PROPOSE
        } else {
            comments::ADD
        };
        self.run(
            who,
            ty,
            json!({ "document_id": d.summary.id, "revision": d.summary.revision.0,
                    "segment_id": seg, "start": start, "end": end, "text": text }),
            None,
        )
        .map(|v| serde_json::from_value(v).expect("comment view"))
    }

    fn on(&mut self, ty: &str, c: &CommentView, payload: Value) -> Result<CommentView, csm::ErrorEnvelope> {
        self.run(&user(), ty, payload, Some((c.id.clone(), c.revision)))
            .map(|v| serde_json::from_value(v).expect("comment view"))
    }

    fn comments(&self, d: &DocumentView) -> Vec<CommentView> {
        comments::list(self.conn(), d.summary.id).expect("list")
    }

    fn events(&self, ty: &str) -> i64 {
        self.conn()
            .query_row("SELECT COUNT(*) FROM audit WHERE event_type = ?1", [ty], |r| {
                r.get(0)
            })
            .expect("audit")
    }
}

#[test]
fn comments_are_anchored_by_folio_follow_edits_and_say_when_their_words_are_gone() {
    let mut fx = Fx::new();
    let (a, b, c) = (seg(), seg(), seg());
    let d = fx.paper(vec![
        para(&a, "Speed removes the human from the loop."),
        para(&b, "Design fixes responsibility early."),
        para(&c, "Critics object to this view."),
    ]);
    // "the human" in a, "responsibility" in b, "Critics" in c.
    let on_a = fx
        .comment(&user(), &d, &a, 14, 23, "Which human? Be specific.")
        .expect("added");
    assert_eq!(
        on_a.quote, "the human",
        "Folio reads the words from the saved paper"
    );
    assert_eq!(on_a.status, "open");
    assert_eq!(on_a.anchor.state, AnchorState::Exact);
    let on_b = fx
        .comment(&user(), &d, &b, 13, 27, "Cite Lindqvist here.")
        .expect("added");
    let on_c = fx.comment(&user(), &d, &c, 0, 7, "Name them.").expect("added");
    assert_eq!(fx.events("comment.added"), 3);

    // A range from a stale revision, an empty range, or a passage not in the paper: refused.
    let mut stale = d.clone();
    stale.summary.revision = Revision(1);
    assert_eq!(
        fx.comment(&user(), &stale, &a, 0, 5, "x")
            .expect_err("stale")
            .code,
        ErrorCode::ConflictStaleRevision
    );
    assert!(fx.comment(&user(), &d, &a, 5, 5, "x").is_err());
    assert!(fx.comment(&user(), &d, &a, 0, 400, "x").is_err());
    assert!(fx.comment(&user(), &d, &seg(), 0, 3, "x").is_err());
    assert!(fx.comment(&user(), &d, &a, 0, 5, "   ").is_err());

    // Edit around a's words, split b so its words go to the new second half, delete c.
    let b2 = seg();
    let d = fx.save(
        &d,
        doc(vec![
            para(&a, "Automated speed removes the human from the loop."),
            para(&b, "Design fixes"),
            para(&b2, "responsibility early."),
        ]),
    );
    let now = fx.comments(&d);
    let find = |id: &str| now.iter().find(|x| x.id == id).expect("listed").clone();
    let a_now = find(&on_a.id);
    assert_eq!(a_now.anchor.state, AnchorState::Shifted);
    assert_eq!((a_now.anchor.start, a_now.anchor.end), (Some(24), Some(33)));
    let b_now = find(&on_b.id);
    assert_eq!(b_now.anchor.state, AnchorState::Followed, "{:?}", b_now.anchor);
    assert_eq!(b_now.anchor.segment_id.as_deref(), Some(b2.as_str()));
    assert!(b_now.anchor.note.as_deref().unwrap_or("").contains("split"));
    let c_now = find(&on_c.id);
    assert_eq!(c_now.anchor.state, AnchorState::Detached);
    assert_eq!(
        c_now.anchor.note.as_deref(),
        Some("The passage this comment was on was deleted.")
    );
    assert_eq!(c_now.quote, "Critics", "a detached comment still shows its words");
    assert_eq!(
        now.last().map(|x| x.id.as_str()),
        Some(on_c.id.as_str()),
        "detached last"
    );

    // Rewording the commented words detaches the comment instead of moving it to look-alikes.
    let d = fx.save(
        &d,
        doc(vec![
            para(&a, "Automated speed removes people from the loop."),
            para(&b, "Design fixes"),
            para(&b2, "responsibility early."),
        ]),
    );
    let a_now = fx
        .comments(&d)
        .into_iter()
        .find(|x| x.id == on_a.id)
        .expect("listed");
    assert_eq!(a_now.anchor.state, AnchorState::Detached);
    assert_eq!(
        a_now.anchor.note.as_deref(),
        Some("The words this comment was on were changed or removed.")
    );

    // Reply, resolve, reopen; never deleted; stale revision refused.
    let r = fx
        .on(comments::REPLY, &a_now, json!({ "text": "Changed to people." }))
        .expect("reply");
    assert_eq!(r.replies.len(), 1);
    assert_eq!(
        fx.on(comments::RESOLVE, &a_now, json!({}))
            .expect_err("stale")
            .code,
        ErrorCode::ConflictStaleRevision
    );
    let r = fx.on(comments::RESOLVE, &r, json!({})).expect("resolved");
    assert_eq!(r.status, "resolved");
    assert!(
        fx.on(comments::RESOLVE, &r, json!({})).is_err(),
        "already resolved"
    );
    let r = fx.on(comments::REOPEN, &r, json!({})).expect("reopened");
    assert_eq!(r.status, "open");
    for ty in ["comment.replied", "comment.resolved", "comment.reopened"] {
        assert_eq!(fx.events(ty), 1, "{ty}");
    }
    assert!(fx.conn().execute("DELETE FROM paper_comments", []).is_err());
    assert!(fx
        .conn()
        .execute("DELETE FROM paper_comment_replies", [])
        .is_err());
    assert!(fx
        .conn()
        .execute("UPDATE paper_comments SET text = 'rewritten'", [])
        .is_err());
    assert_eq!(fx.comments(&d).len(), 3);
}

#[test]
fn the_assistant_only_proposes_comments_and_the_student_keeps_or_dismisses_them() {
    let mut fx = Fx::new();
    let a = seg();
    let d = fx.paper(vec![para(&a, "Everyone agrees automation is safer.")]);
    // The window (the student) cannot propose; the assistant cannot add, keep or resolve.
    assert_eq!(
        fx.run(
            &user(),
            comments::PROPOSE,
            json!({ "document_id": d.summary.id, "revision": d.summary.revision.0, "segment_id": a, "start": 0, "end": 8, "text": "x" }),
            None
        )
        .expect_err("not the student's command")
        .code,
        ErrorCode::AuthDenied
    );
    // Outside a recorded session, a proposal is refused.
    let ghost = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    assert!(fx.comment(&ghost, &d, &a, 0, 8, "Overgeneralisation?").is_err());
    let session: Id<kinds::AiSession> = Id::new();
    fx.conn()
        .execute(
            "INSERT INTO ai_sessions (id, mode, model, backend, model_name, started_at, revision)
             VALUES (?1, 'review', '{}', 'built_in', 'tiny', 1, 1)",
            [session.to_string()],
        )
        .expect("session");
    let ai = Session::new(Actor::Assistant { session_id: session });
    let s = fx
        .comment(&ai, &d, &a, 0, 8, "\"Everyone\" is an overgeneralisation.")
        .expect("proposed");
    assert_eq!((s.status.as_str(), s.author.as_str()), ("suggested", "assistant"));
    assert_eq!(s.ai_session_id, Some(session.to_string()));
    assert_eq!(fx.events("comment.proposed"), 1);
    assert_eq!(
        fx.run(&ai, comments::KEEP, json!({}), Some((s.id.clone(), s.revision)))
            .expect_err("the assistant cannot keep its own")
            .code,
        ErrorCode::AuthDenied
    );
    assert!(
        fx.on(comments::REPLY, &s, json!({ "text": "ok" })).is_err(),
        "keep it first"
    );
    assert!(fx.on(comments::RESOLVE, &s, json!({})).is_err());
    let kept = fx.on(comments::KEEP, &s, json!({})).expect("kept");
    assert_eq!(
        (kept.status.as_str(), kept.author.as_str()),
        ("open", "assistant")
    );
    let t = fx
        .comment(&ai, &d, &a, 9, 15, "Cite a source.")
        .expect("proposed");
    let gone = fx.on(comments::DISMISS, &t, json!({})).expect("dismissed");
    assert_eq!(gone.status, "dismissed");
    assert_eq!(fx.events("comment.kept"), 1);
    assert_eq!(fx.events("comment.dismissed"), 1);
    assert_eq!(fx.comments(&d).len(), 2, "a dismissed suggestion stays on record");
}

#[test]
fn a_figure_is_placed_with_its_style_caption_credit_and_the_students_alt_text() {
    let mut fx = Fx::new();
    let asset = fx.import("chart.png");
    let src = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "asset_id": asset, "fields": {
                "title": "Machines and blame", "authors": [{ "family": "Abbott", "given": "Bea" }],
                "issued": "2019", "publisher": "Harbor Press" } }),
            None,
        )
        .expect("source");
    let src_id = src["id"].as_str().expect("id").to_string();
    let f: csm::FigureView = serde_json::from_value(
        fx.run(
            &user(),
            vision::CAPTURE,
            json!({ "asset_id": asset, "area": { "page": null, "x": 0.1, "y": 0.2, "w": 0.5, "h": 0.4 } }),
            None,
        )
        .expect("figure"),
    )
    .expect("view");
    let req = |style: &str, title: &str, page: Option<&str>| PlacementRequest {
        evidence_id: Some(f.evidence_id.to_string()),
        asset_id: None,
        style: Some(style.into()),
        number: 2,
        title: title.into(),
        page: page.map(str::to_string),
    };
    // No description yet: the alt text is left empty, never filled from a model.
    let p = paperfigures::placement(fx.conn(), &req("apa7", "Blame by year", Some("45"))).expect("placed");
    assert_eq!(p.alt, "");
    assert_eq!(p.source_id.as_deref(), Some(src_id.as_str()));
    assert_eq!(
        p.nodes.len(),
        3,
        "APA: label and title above, picture, note below"
    );
    assert_eq!(
        p.nodes[0]["content"][0],
        json!({ "type": "text", "text": "Figure 2", "marks": [{ "type": "bold" }] })
    );
    assert_eq!(p.nodes[0]["content"][2]["marks"][0]["type"], "italic");
    assert_eq!(
        p.nodes[1]["attrs"]["evidenceId"],
        json!(f.evidence_id.to_string())
    );
    assert_eq!(p.nodes[1]["attrs"]["sourceId"], json!(src_id));
    assert_eq!(
        p.credit.as_deref(),
        Some("Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press.")
    );
    // The student's description becomes the alt text.
    fx.run(
        &user(),
        vision::DESCRIBE,
        json!({ "description": "Bar chart of blame by year" }),
        Some((f.evidence_id.to_string(), f.revision.0)),
    )
    .expect("described");
    let p = paperfigures::placement(fx.conn(), &req("mla9", "Blame by year", None)).expect("placed");
    assert_eq!(p.alt, "Bar chart of blame by year");
    assert_eq!(p.nodes.len(), 2, "MLA: picture, then one caption");
    let cap = documents::plain_text(&p.nodes[1]);
    assert!(
        cap.starts_with("Fig. 2. Blame by year. Source: Abbott, Bea. "),
        "{cap}"
    );
    // IEEE credits through a citation the export numbers.
    let p = paperfigures::placement(fx.conn(), &req("ieee", "", Some("45"))).expect("placed");
    let content = p.nodes[1]["content"].as_array().expect("content");
    assert_eq!(content[1]["type"], "citation");
    assert_eq!(content[1]["attrs"]["sourceIds"], json!([src_id]));
    assert_eq!(content[1]["attrs"]["locator"], "45");

    // The nodes are valid paper content and save (references checked by the core).
    let d = fx.paper(vec![para(&seg(), "Blame moves to design.")]);
    let mut blocks = vec![para(&seg(), "Blame moves to design.")];
    blocks.extend(p.nodes.clone());
    let saved = fx.save(&d, doc(blocks));
    assert_eq!(saved.summary.revision, Revision(3));
    // A figure id that is not in the project is refused on save.
    let mut bad = p.nodes[0].clone();
    bad["attrs"]["evidenceId"] = json!(Id::<kinds::Evidence>::new().to_string());
    let e = fx
        .run(
            &user(),
            documents::SAVE,
            json!({ "body": doc(vec![bad]), "origins": [] }),
            Some((saved.summary.id.to_string(), saved.summary.revision.0)),
        )
        .expect_err("unknown figure");
    assert!(
        e.summary.contains("evidence that is not in this project"),
        "{}",
        e.summary
    );

    // A picture with no source record: placed, with no credit and the reason given.
    let bare = fx.import("bare.png");
    let p = paperfigures::placement(
        fx.conn(),
        &PlacementRequest {
            evidence_id: None,
            asset_id: Some(bare.to_string()),
            style: Some("apa7".into()),
            number: 1,
            title: String::new(),
            page: None,
        },
    )
    .expect("placed");
    assert_eq!(p.nodes.len(), 2, "label, picture, and no invented credit");
    assert!(p.credit.is_none() && p.note.is_some());
}

#[test]
fn two_versions_compare_passage_by_passage_with_words_marked() {
    let mut fx = Fx::new();
    let (a, b) = (seg(), seg());
    let d = fx.paper(vec![
        para(&a, "Speed removes the human."),
        para(&b, "Critics object."),
    ]);
    let x = seg();
    let d = fx.save(
        &d,
        doc(vec![
            para(&a, "Speed removes every human."),
            para(&x, "A new point."),
        ]),
    );
    let c = compare::compare(fx.conn(), d.summary.id, 2, 3)
        .expect("read")
        .expect("both exist");
    assert_eq!((c.inserted, c.deleted, c.changed), (1, 1, 1));
    let first = &c.passages[0];
    assert_eq!(first.status, Status::Changed);
    assert!(first.pieces.iter().any(|p| p.op == Op::Del && p.text == "the"));
    assert!(first.pieces.iter().any(|p| p.op == Op::Ins && p.text == "every"));
    assert_eq!(c.passages[1].status, Status::Deleted);
    assert_eq!(c.passages[1].old_text.as_deref(), Some("Critics object."));
    assert_eq!(c.passages[2].status, Status::Inserted);
    // Either order works; a version that does not exist gives nothing.
    let back = compare::compare(fx.conn(), d.summary.id, 3, 2)
        .expect("read")
        .expect("exists");
    assert_eq!((back.inserted, back.deleted), (1, 1));
    assert!(compare::compare(fx.conn(), d.summary.id, 2, 9)
        .expect("read")
        .is_none());
}

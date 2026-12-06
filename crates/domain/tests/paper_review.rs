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
    Session::new(Actor::user())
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
    // One image carrying the figure's structure; label and credit are not stored as text.
    assert_eq!(p.nodes.len(), 1);
    let img = &p.nodes[0];
    assert_eq!(img["attrs"]["figure"], json!(true));
    assert_eq!(img["attrs"]["figureTitle"], "Blame by year");
    assert_eq!(img["attrs"]["figurePage"], "45");
    assert_eq!(img["attrs"]["evidenceId"], json!(f.evidence_id.to_string()));
    assert_eq!(img["attrs"]["sourceId"], json!(src_id));
    assert_eq!(p.label, "Figure 2");
    assert_eq!(
        p.credit.as_deref(),
        Some("Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press.")
    );
    // As shown and exported (APA): label in bold and title in italics above, note below.
    let body = doc(vec![p.nodes[0].clone()]);
    let x = paperfigures::expand(fx.conn(), &body, csm::CitationStyle::Apa7).expect("expanded");
    let c = x["content"].as_array().expect("content");
    assert_eq!(c.len(), 3);
    assert_eq!(
        c[0]["content"][0],
        json!({ "type": "text", "text": "Figure 1", "marks": [{ "type": "bold" }] })
    );
    assert_eq!(c[0]["content"][2]["marks"][0]["type"], "italic");
    assert_eq!(c[1]["type"], "image");
    assert_eq!(
        documents::plain_text(&c[2]),
        "Note. From Machines and blame (p. 45), by B. Abbott, 2019, Harbor Press."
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
    let x = paperfigures::expand(fx.conn(), &doc(p.nodes.clone()), csm::CitationStyle::Mla9).expect("x");
    assert_eq!(
        x["content"].as_array().expect("c").len(),
        2,
        "MLA: picture, then one caption"
    );
    let cap = documents::plain_text(&x["content"][1]);
    assert!(
        cap.starts_with("Fig. 1. Blame by year. Source: Abbott, Bea. "),
        "{cap}"
    );
    // IEEE credits through a citation the export numbers.
    let p = paperfigures::placement(fx.conn(), &req("ieee", "", Some("45"))).expect("placed");
    let x = paperfigures::expand(fx.conn(), &doc(p.nodes.clone()), csm::CitationStyle::Ieee).expect("x");
    let content = x["content"][1]["content"].as_array().expect("content");
    assert_eq!(content[1]["type"], "citation");
    assert_eq!(content[1]["attrs"]["sourceIds"], json!([src_id]));
    assert_eq!(content[1]["attrs"]["locator"], "45");
    assert!(
        documents::validate(&x).is_ok(),
        "what export receives is valid paper content"
    );

    // The node is valid paper content and saves (references checked by the core).
    let d = fx.paper(vec![para(&seg(), "Blame moves to design.")]);
    let mut blocks = vec![para(&seg(), "Blame moves to design.")];
    blocks.extend(p.nodes.clone());
    let saved = fx.save(&d, doc(blocks));
    assert_eq!(saved.summary.revision, Revision(3));
    // A figure id that is not in the project is refused on save; so is a title that is not text.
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
    let mut bad = p.nodes[0].clone();
    bad["attrs"]["figureTitle"] = json!(7);
    assert!(fx
        .run(
            &user(),
            documents::SAVE,
            json!({ "body": doc(vec![bad]), "origins": [] }),
            Some((saved.summary.id.to_string(), saved.summary.revision.0)),
        )
        .is_err());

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
    assert!(p.credit.is_none() && p.note.is_some());
    let x = paperfigures::expand(fx.conn(), &doc(p.nodes.clone()), csm::CitationStyle::Apa7).expect("x");
    assert_eq!(
        x["content"].as_array().expect("c").len(),
        2,
        "label, picture, and no invented credit"
    );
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

// Editor wave 4: figures numbered by order with credits in the current style; the citation
// check counts a figure's source; one passage restored from an older version.

fn picture_source(fx: &mut Fx, file: &str, title: &str, family: &str) -> (Id<kinds::SourceAsset>, String) {
    let asset = fx.import(file);
    let src = fx
        .run(
            &user(),
            research::SOURCE_CREATE,
            json!({ "kind": "book", "asset_id": asset, "fields": {
                "title": title, "authors": [{ "family": family, "given": "Bea" }],
                "issued": "2019", "publisher": "Harbor Press" } }),
            None,
        )
        .expect("source");
    (asset, src["id"].as_str().expect("id").to_string())
}

fn place(fx: &Fx, asset: Id<kinds::SourceAsset>, title: &str) -> Value {
    paperfigures::placement(
        fx.conn(),
        &PlacementRequest {
            evidence_id: None,
            asset_id: Some(asset.to_string()),
            style: Some("apa7".into()),
            number: 1,
            title: title.into(),
            page: None,
        },
    )
    .expect("placed")
    .nodes[0]
        .clone()
}

/// The labels of the expanded paper's captions that start with the style's figure word.
fn labels(fx: &Fx, body: &Value, style: csm::CitationStyle) -> Vec<String> {
    let x = paperfigures::expand(fx.conn(), body, style).expect("expanded");
    documents::text_segments(&x)
        .into_iter()
        .map(|(_, t)| t)
        .filter(|t| t.starts_with("Fig"))
        .collect()
}

#[test]
fn figures_renumber_by_order_and_credits_follow_the_current_style() {
    let mut fx = Fx::new();
    let (a_asset, a_src) = picture_source(&mut fx, "a.png", "Machines and blame", "Abbott");
    let (b_asset, _) = picture_source(&mut fx, "b.png", "Design and duty", "Baker");
    let fig_a = place(&fx, a_asset, "Blame by year");
    let fig_b = place(&fx, b_asset, "Duty by sector");
    let (p1, p2) = (seg(), seg());
    let d = fx.paper(vec![
        para(&p1, "Intro."),
        fig_a.clone(),
        para(&p2, "Middle."),
        fig_b.clone(),
    ]);
    // Nothing about the label or the credit is stored as text in the paper.
    let stored = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    let all: String = documents::text_segments(&stored.body)
        .into_iter()
        .map(|(_, t)| t)
        .collect();
    assert!(!all.contains("Figure") && !all.contains("Harbor"), "{all}");
    assert_eq!(
        labels(&fx, &stored.body, csm::CitationStyle::Apa7),
        vec!["Figure 1\nBlame by year", "Figure 2\nDuty by sector"]
    );
    // Moved: B comes first and is Figure 1.
    let d = fx.save(
        &d,
        doc(vec![
            fig_b.clone(),
            para(&p1, "Intro."),
            fig_a.clone(),
            para(&p2, "Middle."),
        ]),
    );
    assert_eq!(
        labels(&fx, &d.body, csm::CitationStyle::Apa7),
        vec!["Figure 1\nDuty by sector", "Figure 2\nBlame by year"]
    );
    // Removed: A alone is Figure 1.
    let d = fx.save(&d, doc(vec![para(&p1, "Intro."), fig_a.clone()]));
    assert_eq!(
        labels(&fx, &d.body, csm::CitationStyle::Apa7),
        vec!["Figure 1\nBlame by year"]
    );
    // The style changes: the same figure is labelled and credited in the new style.
    let mla = labels(&fx, &d.body, csm::CitationStyle::Mla9);
    assert!(
        mla[0].starts_with("Fig. 1. Blame by year. Source: Abbott, Bea. "),
        "{mla:?}"
    );
    let chicago = labels(&fx, &d.body, csm::CitationStyle::Chicago17AuthorDate);
    assert!(
        chicago[0].starts_with("Figure 1. Blame by year. Source: Abbott, Bea."),
        "{chicago:?}"
    );
    // The window's view of one figure says the same.
    let cap = paperfigures::caption_for(
        fx.conn(),
        &paperfigures::CaptionRequest {
            style: Some("mla9".into()),
            number: 3,
            attrs: fig_a["attrs"].clone(),
            ..Default::default()
        },
    )
    .expect("caption");
    assert_eq!(cap.label, "Fig. 3.");
    assert!(cap.credit.expect("credit").starts_with("Source: Abbott"));
    assert!(!cap.above);

    // An older paper's figure (image + written caption) keeps its words and still counts.
    let old_img = json!({ "type": "image", "attrs": { "segmentId": seg(), "assetId": b_asset.to_string(), "alt": "" } });
    let old_cap = json!({ "type": "caption", "attrs": { "segmentId": seg() }, "content": [{ "type": "text", "text": "Figure 1. Written by hand." }] });
    let d = fx.save(&d, doc(vec![old_img, old_cap, fig_a.clone()]));
    assert_eq!(
        labels(&fx, &d.body, csm::CitationStyle::Apa7),
        vec!["Figure 1. Written by hand.", "Figure 2\nBlame by year"]
    );

    // The citation check counts a figure's source as cited (it is credited in the paper).
    let check = domain::citecheck::check(fx.conn(), csm::CitationStyle::Apa7).expect("check");
    assert!(
        !check
            .findings
            .iter()
            .any(|f| f.kind == "never_cited" && f.record_id.as_deref() == Some(a_src.as_str())),
        "{:?}",
        check.findings
    );
    let refs = domain::citecheck::references(fx.conn(), csm::CitationStyle::Apa7, true).expect("refs");
    assert!(refs.iter().any(|r| r.source_id.to_string() == a_src));
}

#[test]
fn one_passage_is_restored_from_an_older_version_as_a_new_version() {
    let mut fx = Fx::new();
    let (a, b, c) = (seg(), seg(), seg());
    let d = fx.paper(vec![
        para(&a, "Speed removes the human."),
        para(&b, "Critics object."),
        para(&c, "Third."),
    ]);
    let x = seg();
    let d = fx.save(
        &d,
        doc(vec![
            para(&a, "Speed removes every human."),
            para(&x, "A new point."),
            para(&c, "Third."),
        ]),
    );
    assert_eq!(d.summary.revision, Revision(3));
    let restore = |fx: &mut Fx, d: &DocumentView, seg: &str, from: u64| {
        fx.run(
            &user(),
            documents::RESTORE_PASSAGE,
            json!({ "revision": from, "segment_id": seg }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .map(|v| serde_json::from_value::<DocumentView>(v).expect("view"))
    };
    let texts = |d: &DocumentView| -> Vec<String> {
        documents::text_segments(&d.body)
            .into_iter()
            .map(|(_, t)| t)
            .collect()
    };
    // Reject the edit: the older words come back, as a new version.
    let d = restore(&mut fx, &d, &a, 2).expect("text restored");
    assert_eq!(d.summary.revision, Revision(4));
    assert_eq!(
        texts(&d),
        vec!["Speed removes the human.", "A new point.", "Third."]
    );
    let h = documents::segment_history(fx.conn(), d.summary.id, &a).expect("history");
    let last = h.versions.last().expect("last");
    assert_eq!(last.revision, 4);
    assert_eq!(
        last.origins,
        vec![csm::ChangeOrigin::Restored {
            from_revision: 2,
            draft_at: None
        }]
    );
    // Reject the deletion: the removed passage is put back where it stood.
    let d = restore(&mut fx, &d, &b, 2).expect("put back");
    assert_eq!(
        texts(&d),
        vec![
            "Speed removes the human.",
            "Critics object.",
            "A new point.",
            "Third."
        ]
    );
    // Reject the insertion: the added passage is taken out.
    let d = restore(&mut fx, &d, &x, 2).expect("taken out");
    assert_eq!(
        texts(&d),
        vec!["Speed removes the human.", "Critics object.", "Third."]
    );
    assert_eq!(d.summary.revision, Revision(6));
    // Nothing earlier was rewritten: version 3 still reads as it did.
    let v3 = documents::version(fx.conn(), d.summary.id, 3)
        .expect("v")
        .expect("v3");
    assert_eq!(
        documents::plain_text(&v3.body["content"][0]),
        "Speed removes every human."
    );
    assert_eq!(fx.events("passage.restored"), 3);
    assert_eq!(fx.events("document.passage_restored"), 3);
    // Already as it was; a later version; a stale revision: refused, nothing changed.
    assert!(restore(&mut fx, &d, &a, 2)
        .expect_err("same")
        .summary
        .contains("already"));
    assert!(restore(&mut fx, &d, &a, 6).is_err());
    let mut stale = d.clone();
    stale.summary.revision = Revision(5);
    assert_eq!(
        restore(&mut fx, &stale, &a, 3).expect_err("stale").code,
        ErrorCode::ConflictStaleRevision
    );
    assert_eq!(
        documents::get(fx.conn(), d.summary.id)
            .expect("g")
            .expect("d")
            .summary
            .revision,
        Revision(6)
    );
}

/// An older figure as Folio wrote it before ADR-0042: a plain picture (no `figure`) with caption
/// paragraphs holding the label, the title and the credit, in `style`.
fn old_figure(
    fx: &Fx,
    asset: Id<kinds::SourceAsset>,
    src: Option<&str>,
    style: csm::CitationStyle,
    title: &str,
    page: Option<&str>,
) -> (String, Vec<Value>) {
    let id = seg();
    let mut attrs = json!({ "segmentId": id, "assetId": asset.to_string(), "alt": "A chart" });
    if let Some(s) = src {
        attrs["sourceId"] = json!(s);
    }
    let mut gen = attrs.clone();
    gen["figureTitle"] = json!(title);
    gen["figurePage"] = json!(page);
    let gen = json!({ "type": "image", "attrs": gen });
    let cap = paperfigures::caption(fx.conn(), style, 1, &gen).expect("caption");
    let (above, below) = paperfigures::caption_blocks(&cap, &gen);
    let mut nodes = above;
    nodes.push(json!({ "type": "image", "attrs": attrs }));
    nodes.extend(below);
    (id, nodes)
}

#[test]
fn older_figures_convert_to_figure_nodes_on_confirmation_keeping_the_students_words() {
    let mut fx = Fx::new();
    let (asset, src) = picture_source(&mut fx, "a.png", "Machines and blame", "Abbott");
    let (apa, apa_nodes) = old_figure(
        &fx,
        asset,
        Some(&src),
        csm::CitationStyle::Apa7,
        "Blame by year",
        Some("45"),
    );
    let (mla, mla_nodes) = old_figure(
        &fx,
        asset,
        Some(&src),
        csm::CitationStyle::Mla9,
        "Duty by sector",
        None,
    );
    let (ieee, ieee_nodes) = old_figure(
        &fx,
        asset,
        Some(&src),
        csm::CitationStyle::Ieee,
        "Speed",
        Some("12"),
    );
    // A caption the student edited: words added to Folio's credit are theirs and are kept.
    let (edited, mut edited_nodes) = old_figure(
        &fx,
        asset,
        Some(&src),
        csm::CitationStyle::Chicago17AuthorDate,
        "Risk",
        None,
    );
    let cap = edited_nodes.last_mut().expect("caption");
    let words = cap["content"].as_array_mut().expect("runs");
    words.push(json!({ "type": "text", "text": " Redrawn by the author." }));
    // No source and a hand-written caption.
    let hand = seg();
    let hand_nodes = vec![
        json!({ "type": "image", "attrs": { "segmentId": hand, "assetId": asset.to_string(), "alt": "" } }),
        json!({ "type": "caption", "attrs": { "segmentId": seg() }, "content": [{ "type": "text", "text": "Figure 5. Written by hand." }] }),
    ];
    let p = seg();
    let mut blocks = vec![para(&p, "Intro.")];
    for n in [apa_nodes, mla_nodes, ieee_nodes, edited_nodes, hand_nodes] {
        blocks.extend(n);
    }
    let d = fx.paper(blocks);

    // The preview: each older figure, its caption as written and the title that would be kept.
    let found = paperfigures::old_figures(fx.conn(), &d.body).expect("found");
    let by = |id: &str| found.iter().find(|f| f.segment_id == id).expect(id).clone();
    assert_eq!(found.len(), 5, "{found:?}");
    let f = by(&apa);
    assert_eq!(
        (f.title.as_str(), f.page.as_deref()),
        ("Blame by year", Some("45"))
    );
    assert!(
        f.label_found && f.credit_found && f.caption_segments.len() == 2,
        "{f:?}"
    );
    assert!(
        f.caption_text.contains("Note. From Machines and blame (p. 45)"),
        "{f:?}"
    );
    let f = by(&mla);
    assert_eq!((f.title.as_str(), f.page), ("Duty by sector", None));
    let f = by(&ieee);
    assert_eq!((f.title.as_str(), f.page.as_deref()), ("Speed", Some("12")));
    let f = by(&edited);
    assert_eq!(f.title, "Risk. Redrawn by the author");
    let f = by(&hand);
    assert_eq!(
        (f.title.as_str(), f.label_found, f.credit_found),
        ("Written by hand", true, false)
    );

    // Nothing changes until the student confirms; an id that is not an older figure is refused.
    assert!(fx
        .run(
            &user(),
            documents::CONVERT_FIGURES,
            json!({ "segment_ids": [p] }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .is_err());
    // Confirmed (all but the hand-written one): a new version, an audited event.
    let v = fx
        .run(
            &user(),
            documents::CONVERT_FIGURES,
            json!({ "segment_ids": [apa, mla, ieee, edited] }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .expect("converted");
    let d2: DocumentView = serde_json::from_value(v).expect("view");
    assert_eq!(d2.summary.revision.0, d.summary.revision.0 + 1);
    let kids = d2.body["content"].as_array().expect("content");
    let figs: Vec<&Value> = kids.iter().filter(|k| paperfigures::is_structured(k)).collect();
    assert_eq!(figs.len(), 4);
    assert_eq!(figs[0]["attrs"]["segmentId"], json!(apa));
    assert_eq!(figs[0]["attrs"]["figureTitle"], "Blame by year");
    assert_eq!(figs[0]["attrs"]["figurePage"], "45");
    assert_eq!(figs[0]["attrs"]["sourceId"], json!(src));
    assert_eq!(figs[0]["attrs"]["alt"], "A chart");
    assert_eq!(figs[3]["attrs"]["figureTitle"], "Risk. Redrawn by the author");
    // Only the hand-written figure's caption is left; it still counts in the numbering.
    let caps = kids.iter().filter(|k| k["type"] == "caption").count();
    assert_eq!(caps, 1);
    assert_eq!(
        labels(&fx, &d2.body, csm::CitationStyle::Apa7),
        vec![
            "Figure 1\nBlame by year",
            "Figure 2\nDuty by sector",
            "Figure 3\nSpeed",
            "Figure 4\nRisk. Redrawn by the author",
            "Figure 5. Written by hand."
        ]
    );
    assert_eq!(fx.events("figures.converted"), 1);
    let payload: String = fx
        .conn()
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'figures.converted'",
            [],
            |r| r.get(0),
        )
        .expect("event");
    assert!(payload.contains("Redrawn by the author") && payload.contains("caption_as_written"));
    // The earlier version is still there, unchanged.
    let old = documents::version(fx.conn(), d.summary.id, d.summary.revision.0)
        .expect("version")
        .expect("old");
    assert_eq!(old.body, d.body);
    // A stale revision is refused.
    assert!(fx
        .run(
            &user(),
            documents::CONVERT_FIGURES,
            json!({ "segment_ids": [hand] }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .is_err());
}

/// Two group members on one paper (ADR-0066): who wrote what, kinds, mentions, threads, edits
/// and withdrawals, all recorded with the person, none of it touching the paper or its history.
#[test]
fn comments_name_their_writer_and_are_edited_or_withdrawn_only_by_them_on_record() {
    let mut fx = Fx::new();
    let ana: Id<kinds::Person> = Id::new();
    let ben: Id<kinds::Person> = Id::new();
    for (p, name, role) in [(ana, "Ana Lima", "owner"), (ben, "Ben Okafor", "member")] {
        fx.conn()
            .execute(
                "INSERT INTO members (person_id, display_name, public_key, role, joined_at) VALUES (?1, ?2, ?3, ?4, 1)",
                rusqlite::params![p.to_string(), name, "00".repeat(32), role],
            )
            .expect("member");
    }
    let (as_ana, as_ben) = (Session::new(Actor::person(ana)), Session::new(Actor::person(ben)));
    let a = seg();
    let d = fx.paper(vec![para(&a, "Renewable energy has become essential.")]);
    let body_before = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc")
        .body;
    let history_before: i64 = fx
        .conn()
        .query_row("SELECT COUNT(*) FROM segment_history", [], |r| r.get(0))
        .expect("history");

    // Ben comments, as a suggestion, mentioning Ana.
    let payload = |kind: &str, mentions: Vec<String>| {
        json!({ "document_id": d.summary.id, "revision": d.summary.revision.0, "segment_id": a,
                "start": 0, "end": 16, "text": "Add a statistic here, @Ana Lima.", "kind": kind, "mentions": mentions })
    };
    let c: CommentView = serde_json::from_value(
        fx.run(
            &as_ben,
            comments::ADD,
            payload("suggestion", vec![ana.to_string()]),
            None,
        )
        .expect("ben comments"),
    )
    .expect("view");
    assert_eq!(c.quote, "Renewable energy");
    assert_eq!(c.person_id.as_deref(), Some(ben.to_string().as_str()));
    assert_eq!(c.author_name.as_deref(), Some("Ben Okafor"));
    assert_eq!(c.source, "member", "a group member's comment, not the owner's");
    assert_eq!(c.kind.as_deref(), Some("suggestion"));
    assert_eq!(c.mentions.len(), 1);
    assert_eq!(c.mentions[0].name, "Ana Lima");
    assert!(c.mine, "Ben sees it as his");

    // Kinds and mentions are checked.
    let bad = fx
        .run(&as_ben, comments::ADD, payload("rant", vec![]), None)
        .expect_err("kind");
    assert_eq!(bad.code, ErrorCode::ValidationPayload);
    let stranger = Id::<kinds::Person>::new().to_string();
    assert!(fx
        .run(&as_ben, comments::ADD, payload("question", vec![stranger]), None)
        .is_err());

    // Ana sees who wrote it; it is not hers.
    let mine_for_ana = comments::list_for(fx.conn(), d.summary.id, Some(&ana.to_string())).expect("list");
    assert!(!mine_for_ana[0].mine);
    assert_eq!(mine_for_ana[0].author_name.as_deref(), Some("Ben Okafor"));

    // Ana replies (recorded with her), then cannot edit or withdraw Ben's comment.
    let c = {
        let mut cmd = CommandEnvelope::new(
            comments::REPLY,
            Some(fx.project),
            json!({ "text": "Added one from the IEA.", "mentions": [ben.to_string()] }),
        );
        cmd.target = Some(Target {
            record_id: c.id.clone(),
            expected_revision: Some(Revision(c.revision)),
        });
        let v: CommentView =
            serde_json::from_value(fx.core.execute(&as_ana, &cmd).expect("reply").result).expect("view");
        v
    };
    assert_eq!(c.replies[0].author_name.as_deref(), Some("Ana Lima"));
    assert_eq!(c.replies[0].mentions[0].name, "Ben Okafor");
    let as_ana_on = |fx: &mut Fx, ty: &str, c: &CommentView, p: Value| {
        let mut cmd = CommandEnvelope::new(ty, Some(fx.project), p);
        cmd.target = Some(Target {
            record_id: c.id.clone(),
            expected_revision: Some(Revision(c.revision)),
        });
        fx.core
            .execute(&as_ana, &cmd)
            .map(|o| serde_json::from_value::<CommentView>(o.result).expect("view"))
    };
    let e = as_ana_on(
        &mut fx,
        comments::EDIT,
        &c,
        json!({ "text": "Rewritten by Ana." }),
    )
    .expect_err("not hers");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let e = as_ana_on(&mut fx, comments::WITHDRAW, &c, json!({})).expect_err("not hers");
    assert_eq!(e.code, ErrorCode::AuthDenied);

    // Ben edits his words: the original and every edit stay, and the event carries both.
    let mut cmd = CommandEnvelope::new(
        comments::EDIT,
        Some(fx.project),
        json!({ "text": "Add a statistic from a 2025 source." }),
    );
    cmd.target = Some(Target {
        record_id: c.id.clone(),
        expected_revision: Some(Revision(c.revision)),
    });
    let c: CommentView =
        serde_json::from_value(fx.core.execute(&as_ben, &cmd).expect("edit").result).expect("view");
    assert_eq!(c.text, "Add a statistic from a 2025 source.");
    assert_eq!(c.original_text, "Add a statistic here, @Ana Lima.");
    assert_eq!(c.edits.len(), 1);
    let (recorded, actor): (String, String) = fx
        .conn()
        .query_row(
            "SELECT payload, actor FROM audit WHERE event_type = 'comment.edited'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("edited event");
    assert!(
        recorded.contains("Add a statistic here, @Ana Lima.") && recorded.contains("from a 2025 source"),
        "{recorded}"
    );
    assert!(actor.contains(&ben.to_string()), "the edit is Ben's: {actor}");
    let replied_by: String = fx
        .conn()
        .query_row(
            "SELECT actor FROM audit WHERE event_type = 'comment.replied'",
            [],
            |r| r.get(0),
        )
        .expect("replied");
    assert!(replied_by.contains(&ana.to_string()));

    // Ana resolves it; Ben's second comment is withdrawn by him and stays on record.
    let c = as_ana_on(&mut fx, comments::RESOLVE, &c, json!({})).expect("resolve");
    assert_eq!(c.status, "resolved");
    let c = as_ana_on(&mut fx, comments::REOPEN, &c, json!({})).expect("reopen");
    let second: CommentView = serde_json::from_value(
        fx.run(&as_ben, comments::ADD, payload("praise", vec![]), None)
            .expect("second"),
    )
    .expect("view");
    let mut cmd = CommandEnvelope::new(comments::WITHDRAW, Some(fx.project), json!({}));
    cmd.target = Some(Target {
        record_id: second.id.clone(),
        expected_revision: Some(Revision(second.revision)),
    });
    let w: CommentView =
        serde_json::from_value(fx.core.execute(&as_ben, &cmd).expect("withdraw").result).expect("view");
    assert!(w.withdrawn_at.is_some());
    assert!(
        fx.core
            .execute(&as_ben, &{
                let mut c2 = cmd.clone();
                c2.target = Some(Target {
                    record_id: w.id.clone(),
                    expected_revision: Some(Revision(w.revision)),
                });
                c2
            })
            .is_err(),
        "withdrawn once"
    );
    let e = as_ana_on(&mut fx, comments::REPLY, &w, json!({ "text": "too late" })).expect_err("withdrawn");
    assert_eq!(e.code, ErrorCode::ValidationPayload);
    assert_eq!(fx.comments(&d).len(), 2, "a withdrawn comment stays in the list");
    assert!(
        fx.conn()
            .execute("UPDATE paper_comments SET withdrawn_at = NULL", [])
            .is_err(),
        "and stays withdrawn"
    );
    // Undo after Delete (ADR-0072): only Ben puts it back, recorded; then he deletes it again.
    let e = as_ana_on(&mut fx, comments::RESTORE, &w, json!({})).expect_err("not hers");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    let ben_on = |fx: &mut Fx, ty: &str, c: &CommentView| {
        let mut cmd = CommandEnvelope::new(ty, Some(fx.project), json!({}));
        cmd.target = Some(Target {
            record_id: c.id.clone(),
            expected_revision: Some(Revision(c.revision)),
        });
        fx.core
            .execute(&as_ben, &cmd)
            .map(|o| serde_json::from_value::<CommentView>(o.result).expect("view"))
    };
    let back = ben_on(&mut fx, comments::RESTORE, &w).expect("restore");
    assert!(back.withdrawn_at.is_none());
    assert!(back.revision > w.revision);
    assert_eq!(back.text, w.text, "it comes back as it was");
    assert_eq!(fx.events("comment.restored"), 1);
    ben_on(&mut fx, comments::RESTORE, &back).expect_err("not withdrawn now");
    let w = ben_on(&mut fx, comments::WITHDRAW, &back).expect("withdrawn again");
    assert!(w.withdrawn_at.is_some());
    assert!(
        fx.conn()
            .execute(
                "UPDATE paper_comments SET withdrawn_at = withdrawn_at + 1 WHERE withdrawn_at IS NOT NULL",
                []
            )
            .is_err(),
        "a withdrawal is never re-dated"
    );
    assert!(
        fx.conn()
            .execute("UPDATE paper_comments SET person_id = 'x'", [])
            .is_err(),
        "who wrote it is fixed"
    );
    assert!(
        fx.conn().execute("DELETE FROM paper_comment_edits", []).is_err(),
        "edits are kept"
    );
    assert!(fx
        .conn()
        .execute("UPDATE paper_comment_edits SET text = 'x'", [])
        .is_err());
    for ev in [
        "comment.added",
        "comment.replied",
        "comment.edited",
        "comment.resolved",
        "comment.reopened",
        "comment.withdrawn",
    ] {
        assert!(fx.events(ev) >= 1, "{ev} recorded");
    }

    // None of it touched the paper or its passage history.
    let body_after = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc")
        .body;
    assert_eq!(body_before, body_after);
    let history_after: i64 = fx
        .conn()
        .query_row("SELECT COUNT(*) FROM segment_history", [], |r| r.get(0))
        .expect("history");
    assert_eq!(history_before, history_after);

    // The export takes the open one (with Ana's reply), not the withdrawn one, and marks its words.
    let ex = comments::for_export(fx.conn(), d.summary.id).expect("export");
    assert_eq!(ex.len(), 1);
    assert_eq!(
        (ex[0].number, ex[0].author.as_str(), ex[0].start, ex[0].end),
        (1, "Ben Okafor", 0, 16)
    );
    assert_eq!(ex[0].text, "Add a statistic from a 2025 source.");
    assert_eq!(ex[0].replies[0].author, "Ana Lima");
    assert_eq!(ex[0].person_key, ben.to_string());
    let marked = comments::mark_body(&body_after, &[(1, a.clone(), 0, 16)]);
    assert_eq!(marked["content"][0]["content"][0]["text"], "Renewable energy");
    assert_eq!(
        marked["content"][0]["content"][0]["marks"][0]["attrs"]["ids"],
        json!([1])
    );
    assert_eq!(c.status, "open");
}

/// Comments written before people were recorded (or by the single student) belong to the owner,
/// come from the student, and the owner may edit them.
#[test]
fn older_comments_belong_to_the_owner() {
    let mut fx = Fx::new();
    let a = seg();
    let d = fx.paper(vec![para(&a, "Speed removes the human from the loop.")]);
    let c = fx.comment(&user(), &d, &a, 0, 5, "Which speed?").expect("added");
    assert_eq!(c.source, "student");
    assert!(c.person_id.is_none() && c.mine && c.kind.is_none());
    let c = fx
        .on(comments::EDIT, &c, json!({ "text": "Which speed, exactly?" }))
        .expect("edit");
    assert_eq!(
        (c.text.as_str(), c.original_text.as_str()),
        ("Which speed, exactly?", "Which speed?")
    );
    assert!(
        fx.on(comments::EDIT, &c, json!({ "text": "Which speed, exactly?" }))
            .is_err(),
        "no empty edit"
    );
}

// Insert › Picture › From a file, text boxes, caption positions and Picture Format › Arrange
// (ADR-0074).

impl Fx {
    fn save_with(
        &mut self,
        d: &DocumentView,
        body: Value,
        origins: Value,
    ) -> Result<DocumentView, csm::ErrorEnvelope> {
        self.run(
            &user(),
            documents::SAVE,
            json!({ "body": body, "origins": origins }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .map(|v| serde_json::from_value(v).expect("view"))
    }

    fn payloads(&self, ty: &str) -> Vec<Value> {
        let mut st = self
            .conn()
            .prepare("SELECT payload FROM audit WHERE event_type = ?1 ORDER BY seq")
            .expect("prepare");
        let rows = st
            .query_map([ty], |r| r.get::<_, String>(0))
            .expect("query")
            .map(|r| serde_json::from_str(&r.expect("row")).expect("json"))
            .collect();
        rows
    }
}

#[test]
fn a_picture_from_a_file_is_recorded_as_imported_and_its_arrangement_as_formatting() {
    let mut fx = Fx::new();
    let photo = fx.import("photo.png");
    let other = fx.import("other.png");
    let p = seg();
    let d = fx.paper(vec![para(&p, "Before the picture.")]);
    let mut fig = place(&fx, photo, "The harbour at dawn");
    fig["attrs"]["wrap"] = json!("square");
    fig["attrs"]["align"] = json!("right");
    fig["attrs"]["width"] = json!(50);
    let fig_seg = fig["attrs"]["segmentId"].as_str().expect("seg").to_string();
    let body = doc(vec![para(&p, "Before the picture."), fig.clone()]);

    // "Imported" belongs to that picture only: not to words, not naming another file.
    let on_words = fx
        .save_with(
            &d,
            body.clone(),
            json!([{ "segment_id": p, "origin": { "type": "imported", "asset_id": photo.to_string() } }]),
        )
        .expect_err("words are never imported pictures");
    assert_eq!(on_words.code, ErrorCode::ValidationPayload);
    let wrong_file = fx
        .save_with(&d, body.clone(), json!([{ "segment_id": fig_seg, "origin": { "type": "imported", "asset_id": other.to_string() } }]))
        .expect_err("another file");
    assert_eq!(wrong_file.code, ErrorCode::ValidationPayload);
    // An arrangement Folio does not know is refused.
    let mut odd = fig.clone();
    odd["attrs"]["wrap"] = json!("tight");
    let refused = fx
        .save_with(&d, doc(vec![para(&p, "Before the picture."), odd]), json!([]))
        .expect_err("unknown wrap");
    assert_eq!(refused.code, ErrorCode::ValidationPayload);
    let mut wide = fig.clone();
    wide["attrs"]["width"] = json!(400);
    assert!(fx
        .save_with(&d, doc(vec![para(&p, "Before the picture."), wide]), json!([]))
        .is_err());

    // Placed with the imported origin: one event saying so, with the file and no source.
    let d = fx
        .save_with(&d, body, json!([{ "segment_id": fig_seg, "origin": { "type": "imported", "asset_id": photo.to_string() } }]))
        .expect("saved");
    let placed = fx.payloads("document.picture_inserted");
    assert_eq!(placed.len(), 1, "{placed:?}");
    assert_eq!(placed[0]["origin"], "imported");
    assert_eq!(placed[0]["asset_id"], photo.to_string());
    assert_eq!(placed[0]["segment_id"], fig_seg);
    assert!(placed[0]["source_id"].is_null());
    // The arrangement is kept as the student set it.
    let stored = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    let img = stored.body["content"][1]["attrs"].clone();
    assert_eq!(
        (img["wrap"].as_str(), img["align"].as_str(), img["width"].as_u64()),
        (Some("square"), Some("right"), Some(50))
    );

    // Changing the side is formatting, never authorship, and places nothing new.
    let mut left = fig.clone();
    left["attrs"]["align"] = json!("left");
    let d = fx
        .save_with(&d, doc(vec![para(&p, "Before the picture."), left]), json!([]))
        .expect("saved");
    let formatted = fx.payloads("document.formatted");
    let last = formatted.last().expect("formatted");
    assert!(
        last["passages"]
            .as_array()
            .expect("passages")
            .iter()
            .any(|x| x["segment_id"] == fig_seg && x["attrs"] == json!(["align"])),
        "{last}"
    );
    assert_eq!(fx.payloads("document.picture_inserted").len(), 1);

    // A picture placed from the library without a declared origin is not called imported.
    let again = place(&fx, other, "");
    fx.save_with(
        &d,
        doc(vec![para(&p, "Before the picture."), fig, again]),
        json!([]),
    )
    .expect("saved");
    let placed = fx.payloads("document.picture_inserted");
    assert_eq!(placed.len(), 2);
    assert_eq!(placed[1]["origin"], "not_reported");
}

#[test]
fn a_text_box_holds_passages_recorded_as_typing_and_is_itself_layout() {
    let mut fx = Fx::new();
    let (p, inner) = (seg(), seg());
    let d = fx.paper(vec![para(&p, "Body text.")]);
    let boxed = json!({ "type": "textBox", "attrs": { "segmentId": seg() }, "content": [para(&inner, "Key term: a threshold.")] });
    let d = fx
        .save_with(
            &d,
            doc(vec![para(&p, "Body text."), boxed]),
            json!([{ "segment_id": inner, "origin": { "type": "typed" } }]),
        )
        .expect("saved");
    // The words in the box are a passage of the paper, recorded as typed.
    let segs = documents::text_segments(&d.body);
    assert!(
        segs.iter()
            .any(|(s, t)| s == &inner && t == "Key term: a threshold."),
        "{segs:?}"
    );
    let history = documents::segment_history(fx.conn(), d.summary.id, &inner).expect("history");
    assert!(
        history
            .versions
            .iter()
            .any(|e| e.origins.contains(&csm::ChangeOrigin::Typed)),
        "{history:?}"
    );
    // The box itself is recorded as layout added.
    let formatted = fx.payloads("document.formatted");
    assert!(
        formatted.iter().any(|f| f["layout_added"]
            .as_array()
            .is_some_and(|a| a.iter().any(|x| x["type"] == "textBox"))),
        "{formatted:?}"
    );
}

#[test]
fn a_chosen_caption_position_moves_the_label_and_the_style_decides_otherwise() {
    let mut fx = Fx::new();
    let (asset, _) = picture_source(&mut fx, "c.png", "Ports of the north", "Carver");
    let fig = place(&fx, asset, "Harbour traffic");
    let image_at = |x: &Value| {
        x["content"]
            .as_array()
            .expect("blocks")
            .iter()
            .position(|b| b["type"] == "image")
            .expect("image")
    };
    let kinds = |x: &Value| -> Vec<String> {
        x["content"]
            .as_array()
            .expect("blocks")
            .iter()
            .map(|b| {
                if b["type"] == "caption" {
                    documents::text_segments(&doc(vec![b.clone()]))[0].1.clone()
                } else {
                    b["type"].as_str().unwrap_or("").to_string()
                }
            })
            .collect()
    };
    // APA: label and title above, the note with the credit below.
    let apa = paperfigures::expand(fx.conn(), &doc(vec![fig.clone()]), csm::CitationStyle::Apa7).expect("x");
    assert_eq!(image_at(&apa), 1, "{:?}", kinds(&apa));
    // Chosen below: the label goes under the picture too (the note stays below).
    let mut below = fig.clone();
    below["attrs"]["captionPosition"] = json!("below");
    let apa_below = paperfigures::expand(fx.conn(), &doc(vec![below]), csm::CitationStyle::Apa7).expect("x");
    let k = kinds(&apa_below);
    assert_eq!(image_at(&apa_below), 0, "{k:?}");
    assert!(k[1].starts_with("Figure 1"), "{k:?}");
    // MLA puts its one caption below; chosen above, it goes above.
    let mut above = fig.clone();
    above["attrs"]["captionPosition"] = json!("above");
    let mla_above =
        paperfigures::expand(fx.conn(), &doc(vec![above.clone()]), csm::CitationStyle::Mla9).expect("x");
    let k = kinds(&mla_above);
    assert_eq!(image_at(&mla_above), 1, "{k:?}");
    assert!(k[0].starts_with("Fig. 1. Harbour traffic."), "{k:?}");
    let cap = paperfigures::caption_for(
        fx.conn(),
        &paperfigures::CaptionRequest {
            style: Some("mla9".into()),
            number: 1,
            attrs: above["attrs"].clone(),
            ..Default::default()
        },
    )
    .expect("caption");
    assert!(cap.label_above && !cap.above);
    // The screen draws the very blocks export writes (wave 16): MLA chosen above, one caption
    // above; APA by its own rule, the bold label and italic title above, nothing printed below
    // without a credit.
    let req = |style: &str, attrs: serde_json::Value| paperfigures::CaptionRequest {
        style: Some(style.into()),
        number: 1,
        attrs,
        ..Default::default()
    };
    let v = paperfigures::caption_view(fx.conn(), &req("mla9", above["attrs"].clone())).expect("view");
    assert_eq!((v.above_blocks.len(), v.below_blocks.len()), (1, 0));
    assert!(
        v.above_blocks[0].to_string().contains("Fig. 1. Harbour traffic."),
        "{:?}",
        v.above_blocks
    );
    let v = paperfigures::caption_view(fx.conn(), &req("apa7", fig["attrs"].clone())).expect("view");
    assert_eq!(v.below_blocks.len(), 1, "APA's note with the credit goes below");
    let line = &v.above_blocks[0]["content"];
    assert_eq!(line[0]["text"], "Figure 1");
    assert_eq!(line[0]["marks"][0]["type"], "bold");
    assert_eq!(line[1]["type"], "hardBreak");
    assert_eq!(line[2]["marks"][0]["type"], "italic");
    let json = serde_json::to_value(&v).expect("json");
    assert_eq!(json["label"], "Figure 1");
    assert!(json["above_blocks"].is_array() && json["below_blocks"].is_array());
    // A table's caption position is checked like a picture's.
    let d = fx.paper(vec![para(&seg(), "Text.")]);
    let cell = |t: &str| json!({ "type": "tableCell", "attrs": { "segmentId": seg() }, "content": [para(&seg(), t)] });
    let table = |pos: &str| {
        json!({ "type": "table", "attrs": { "segmentId": seg(), "tableTitle": "Counts", "captionPosition": pos },
        "content": [{ "type": "tableRow", "attrs": { "segmentId": seg() }, "content": [cell("a")] }] })
    };
    assert!(fx.save_with(&d, doc(vec![table("below")]), json!([])).is_ok());
    let d = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    assert!(fx.save_with(&d, doc(vec![table("sideways")]), json!([])).is_err());
}

/// ADR-0073: a reply's writer edits it (the first words stay, every edit is kept and recorded
/// with the words before); nobody else can. An instructor's feedback comment is never edited
/// here, not even by the person it names: only a later signed file changes it.
#[test]
fn replies_are_edited_only_by_their_writer_and_instructor_feedback_never_here() {
    let mut fx = Fx::new();
    let ana: Id<kinds::Person> = Id::new();
    let ben: Id<kinds::Person> = Id::new();
    for (p, name, role) in [(ana, "Ana Lima", "owner"), (ben, "Ben Okafor", "member")] {
        fx.conn()
            .execute(
                "INSERT INTO members (person_id, display_name, public_key, role, joined_at) VALUES (?1, ?2, ?3, ?4, 1)",
                rusqlite::params![p.to_string(), name, "00".repeat(32), role],
            )
            .expect("member");
    }
    let (as_ana, as_ben) = (Session::new(Actor::person(ana)), Session::new(Actor::person(ben)));
    let a = seg();
    let d = fx.paper(vec![para(&a, "Renewable energy has become essential.")]);
    let on = |fx: &mut Fx, who: &Session, ty: &str, c: &CommentView, p: Value| {
        let mut cmd = CommandEnvelope::new(ty, Some(fx.project), p);
        cmd.target = Some(Target {
            record_id: c.id.clone(),
            expected_revision: Some(Revision(c.revision)),
        });
        fx.core
            .execute(who, &cmd)
            .map(|o| serde_json::from_value::<CommentView>(o.result).expect("view"))
    };
    let c: CommentView = serde_json::from_value(
        fx.run(
            &as_ben,
            comments::ADD,
            json!({ "document_id": d.summary.id, "revision": d.summary.revision.0, "segment_id": a,
                    "start": 0, "end": 16, "text": "Which source?" }),
            None,
        )
        .expect("comment"),
    )
    .expect("view");
    let c = on(
        &mut fx,
        &as_ana,
        comments::REPLY,
        &c,
        json!({ "text": "The IEA, 2024." }),
    )
    .expect("reply");
    assert!(
        !comments::list_for(fx.conn(), d.summary.id, Some(&ben.to_string())).expect("l")[0].replies[0].mine
    );
    // Ben cannot edit Ana's reply.
    let e = on(
        &mut fx,
        &as_ben,
        comments::REPLY_EDIT,
        &c,
        json!({ "reply_seq": 1, "text": "Wikipedia." }),
    )
    .expect_err("not his");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    // Ana edits hers: the first words stay, the edit is kept and recorded with the words before.
    let c = on(
        &mut fx,
        &as_ana,
        comments::REPLY_EDIT,
        &c,
        json!({ "reply_seq": 1, "text": "The IEA, 2025 report." }),
    )
    .expect("edit");
    let r = &c.replies[0];
    assert_eq!(r.text, "The IEA, 2025 report.");
    assert_eq!(r.original_text, "The IEA, 2024.");
    assert_eq!(r.edits.len(), 1);
    let payload: String = fx
        .conn()
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'comment.reply_edited'",
            [],
            |row| row.get(0),
        )
        .expect("event");
    assert!(payload.contains("The IEA, 2024."), "{payload}");
    // The same words again, and a reply that is not there, are refused.
    assert!(on(
        &mut fx,
        &as_ana,
        comments::REPLY_EDIT,
        &c,
        json!({ "reply_seq": 1, "text": "The IEA, 2025 report." })
    )
    .is_err());
    assert!(on(
        &mut fx,
        &as_ana,
        comments::REPLY_EDIT,
        &c,
        json!({ "reply_seq": 9, "text": "x" })
    )
    .is_err());
    // Kept for good.
    assert!(fx
        .conn()
        .execute("DELETE FROM paper_comment_reply_edits", [])
        .is_err());
    assert!(fx
        .conn()
        .execute("UPDATE paper_comment_reply_edits SET text = 'x'", [])
        .is_err());
    // The export shows the reply's words now.
    let ex = comments::for_export(fx.conn(), d.summary.id).expect("export");
    assert_eq!(ex[0].replies[0].text, "The IEA, 2025 report.");

    // An instructor feedback comment, even one naming the person acting, is not edited here.
    let fb_id = Id::<kinds::Comment>::new().to_string();
    fx.conn()
        .execute(
            "INSERT INTO paper_comments (id, document_id, segment_id, char_start, char_end, quote, anchored_revision, text,
                author, status, revision, created_at, updated_at, person_id, source, mentions)
             VALUES (?4, ?1, ?2, 0, 9, 'Renewable', 1, 'Cite this.', 'student', 'open', 1, 1, 1, ?3,
                'instructor_feedback', '[]')",
            rusqlite::params![d.summary.id.to_string(), a, ana.to_string(), fb_id],
        )
        .expect("instructor comment");
    let fb = comments::get_for(fx.conn(), &fb_id, Some(&ana.to_string()))
        .expect("get")
        .expect("there");
    let e = on(
        &mut fx,
        &as_ana,
        comments::EDIT,
        &fb,
        json!({ "text": "Well done." }),
    )
    .expect_err("instructor's");
    assert_eq!(e.code, ErrorCode::AuthDenied, "{}", e.summary);
    assert!(e.summary.contains("instructor"), "{}", e.summary);
    // Replying to it is the student's own (and editable by them).
    let fb = on(
        &mut fx,
        &as_ana,
        comments::REPLY,
        &fb,
        json!({ "text": "Added Smith (2020)." }),
    )
    .expect("reply");
    let fb = on(
        &mut fx,
        &as_ana,
        comments::REPLY_EDIT,
        &fb,
        json!({ "reply_seq": 1, "text": "Added Smith (2021)." }),
    )
    .expect("edit own reply");
    assert_eq!(fb.text, "Cite this.", "the instructor's words are untouched");
    assert_eq!(fb.replies[0].text, "Added Smith (2021).");
}

// Picture Format › Crop, Rotate and caption numbering with chapters (wave 17).

#[test]
fn a_pictures_crop_and_turn_are_checked_kept_and_recorded_as_formatting() {
    let mut fx = Fx::new();
    let photo = fx.import("photo.png");
    let p = seg();
    let d = fx.paper(vec![para(&p, "Before the picture.")]);
    let fig = place(&fx, photo, "The harbour at dawn");
    let d = fx
        .save_with(
            &d,
            doc(vec![para(&p, "Before the picture."), fig.clone()]),
            json!([]),
        )
        .expect("placed");
    let with = |attrs: Value| {
        let mut f = fig.clone();
        for (k, v) in attrs.as_object().expect("attrs") {
            f["attrs"][k] = v.clone();
        }
        doc(vec![para(&p, "Before the picture."), f])
    };
    // Refused: more than 90 % from a side, less than 5 % left, a turn that is not a quarter,
    // a mirror that is not true or false.
    for bad in [
        json!({ "cropLeft": 95 }),
        json!({ "cropLeft": 60, "cropRight": 40 }),
        json!({ "rotate": 45 }),
        json!({ "flipH": "yes" }),
        json!({ "cropTop": -5 }),
    ] {
        let e = fx
            .save_with(&d, with(bad.clone()), json!([]))
            .expect_err("refused");
        assert_eq!(e.code, ErrorCode::ValidationPayload, "{bad}");
    }
    let before = fx.payloads("document.formatted").len();
    let placed = fx.payloads("document.picture_inserted").len();
    let changed = json!({ "cropLeft": 12.5, "cropBottom": 20, "rotate": 270, "flipH": true, "width": 40 });
    let d = fx.save_with(&d, with(changed.clone()), json!([])).expect("kept");
    let stored = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    let a = &stored.body["content"][1]["attrs"];
    for (k, v) in changed.as_object().expect("o") {
        assert_eq!(&a[k], v, "{k}");
    }
    // The original file is untouched: the picture still names the same file.
    assert_eq!(a["assetId"], json!(photo.to_string()));
    // Formatting, never authorship: one document.formatted naming the picture's attributes.
    let formatted = fx.payloads("document.formatted");
    assert_eq!(formatted.len(), before + 1, "{formatted:?}");
    let last = formatted.last().expect("formatted").to_string();
    assert!(last.contains("rotate") && last.contains("cropLeft"), "{last}");
    assert_eq!(
        fx.payloads("document.picture_inserted").len(),
        placed,
        "nothing placed anew"
    );
    // Reset (Word's Reset Picture): the attributes go, the picture stays.
    let d = fx
        .save_with(
            &d,
            doc(vec![para(&p, "Before the picture."), fig.clone()]),
            json!([]),
        )
        .expect("reset");
    let stored = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    assert!(stored.body["content"][1]["attrs"].get("rotate").is_none());
}

#[test]
fn figures_number_with_chapters_and_charts_count_as_figures() {
    let mut fx = Fx::new();
    let (asset, _) = picture_source(&mut fx, "c.png", "Ports of the north", "Carver");
    let fig = |title: &str| {
        let mut f = place(&fx, asset, title);
        f["attrs"]["segmentId"] = json!(seg());
        f
    };
    let h1 = |w: &str| json!({ "type": "heading", "attrs": { "segmentId": seg(), "level": 1 }, "content": [{ "type": "text", "text": w }] });
    let h2 = json!({ "type": "heading", "attrs": { "segmentId": seg(), "level": 2 }, "content": [{ "type": "text", "text": "Sub" }] });
    let chart = json!({ "type": "chart", "attrs": { "segmentId": seg(), "table": seg(), "kind": "bar" } });
    let body = doc(vec![h1("Method"), fig("A"), h1("Results"), chart, h2, fig("B")]);
    let labels = |x: &Value| -> Vec<String> {
        x["content"]
            .as_array()
            .expect("c")
            .iter()
            .filter(|b| b["type"] == "caption")
            .map(|b| b["content"][0]["text"].as_str().unwrap_or("").to_string())
            .filter(|t| t.starts_with("Fig"))
            .collect()
    };
    // Without chapter numbering: 1, 2, 3 through the paper, the chart counted as a figure (as
    // the export and the paper count it).
    let plain = paperfigures::expand(fx.conn(), &body, csm::CitationStyle::Apa7).expect("x");
    assert_eq!(labels(&plain), vec!["Figure 1", "Figure 3"]);
    // With chapters from Heading 1 (a Heading 2 does not restart), separator "-" or ".".
    let setup = csm::layout::CaptionSetup {
        figure: Some(csm::layout::ChapterSeparator::Hyphen),
        ..Default::default()
    };
    let x =
        paperfigures::expand_numbered(fx.conn(), &body, csm::CitationStyle::Apa7, Some(&setup)).expect("x");
    assert_eq!(labels(&x), vec!["Figure 1-1", "Figure 2-2"]);
    let dot = csm::layout::CaptionSetup {
        figure: Some(csm::layout::ChapterSeparator::Period),
        ..Default::default()
    };
    let mla =
        paperfigures::expand_numbered(fx.conn(), &body, csm::CitationStyle::Mla9, Some(&dot)).expect("x");
    assert!(labels(&mla)[0].starts_with("Fig. 1.1. A."), "{:?}", labels(&mla));
    // The screen asks for the same label (figure.caption with the chapter).
    let v = paperfigures::caption_view(
        fx.conn(),
        &paperfigures::CaptionRequest {
            style: Some("apa7".into()),
            number: 2,
            chapter: Some(3),
            separator: Some(csm::layout::ChapterSeparator::Period),
            attrs: fig("C")["attrs"].clone(),
        },
    )
    .expect("view");
    assert_eq!(v.caption.label, "Figure 3.2");
    // A contents list of listings is accepted; another kind is not.
    let d = fx.paper(vec![para(&seg(), "Text.")]);
    let list =
        |kind: &str| json!({ "type": "tableOfContents", "attrs": { "segmentId": seg(), "kind": kind } });
    assert!(fx.save_with(&d, doc(vec![list("listings")]), json!([])).is_ok());
    let d = documents::get(fx.conn(), d.summary.id)
        .expect("get")
        .expect("doc");
    assert!(fx.save_with(&d, doc(vec![list("recipes")]), json!([])).is_err());
}

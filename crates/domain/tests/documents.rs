//! Acceptance tests for documents and writing provenance: the contract is enforced, every save
//! is diffed into segment history with declared origins, any version can be rebuilt exactly,
//! restoring never deletes history, and stale or unauthorised writes change nothing.

use csm::{
    kinds, Actor, ChangeOrigin, CommandEnvelope, DocumentView, ErrorCode, Id, Revision, SegmentChange, Target,
};
use domain::migrations::APP;
use domain::{claims, documents, project, research, Core, Policy, Session};
use serde_json::{json, Value};
use storage::Database;

struct Fx {
    _dir: tempfile::TempDir,
    core: Core,
    project: Id<kinds::Project>,
}

fn user() -> Session {
    Session::new(Actor::user())
}

fn seg() -> String {
    Id::<kinds::Segment>::new().to_string()
}

fn para(id: &str, text: &str) -> Value {
    if text.is_empty() {
        return json!({ "type": "paragraph", "attrs": { "segmentId": id } });
    }
    json!({ "type": "paragraph", "attrs": { "segmentId": id }, "content": [{ "type": "text", "text": text }] })
}

fn doc(blocks: Vec<Value>) -> Value {
    json!({ "type": "doc", "content": blocks })
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let db =
            Database::open(&dir.path().join("app.sqlite"), APP, &dir.path().join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        research::grant(&mut policy);
        claims::grant(&mut policy);
        documents::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(dir.path());
        project::register(&mut core);
        research::register(&mut core);
        claims::register(&mut core);
        documents::register(&mut core);
        let r = core
            .execute(
                &user(),
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Paper" })),
            )
            .expect("create");
        let id: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("id");
        let mut c = Fx {
            _dir: dir,
            core,
            project: id,
        };
        c.open();
        c
    }
    fn open(&mut self) {
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: self.project.to_string(),
            expected_revision: None,
        });
        project::open(&mut self.core, &user(), &open).expect("open");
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
    fn create(&mut self, name: &str) -> DocumentView {
        serde_json::from_value(
            self.run(&user(), documents::CREATE, json!({ "name": name }), None)
                .expect("create"),
        )
        .expect("view")
    }
    fn save(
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
    fn changes(&self, d: &DocumentView, segment: &str) -> Vec<SegmentChange> {
        documents::segment_history(self.conn(), d.summary.id, segment)
            .expect("history")
            .versions
            .into_iter()
            .map(|v| v.change)
            .collect()
    }
}

#[test]
fn every_save_is_diffed_into_segment_history_with_declared_origins() {
    let mut fx = Fx::new();
    let d = fx.create("Research paper");
    assert_eq!(d.summary.revision, Revision(1));
    let (a, b, c) = (seg(), seg(), seg());
    let d = fx
        .save(
            &d,
            doc(vec![para(&a, "Speed removes the human."), para(&b, "Design fixes responsibility."), para(&c, "Critics object.")]),
            json!([{ "segment_id": a, "origin": { "type": "typed" } },
                   { "segment_id": b, "origin": { "type": "pasted_external", "url": "https://example.org/article" } }]),
        )
        .expect("save 2");
    assert_eq!(d.summary.words, 9);
    // Edit a, move c to the top, split b, delete nothing; c's origin was not reported.
    let x = seg();
    let d = fx
        .save(
            &d,
            doc(vec![
                para(&c, "Critics object."),
                para(&a, "Speed removes the human reviewer."),
                para(&b, "Design"),
                para(&x, "fixes responsibility."),
            ]),
            json!([{ "segment_id": a, "origin": { "type": "typed" } },
                   { "segment_id": a, "origin": { "type": "pasted_internal", "from": "document", "ref_id": null } },
                   { "segment_id": "seg_gone", "origin": { "type": "typed" } }]),
        )
        .expect("save 3");
    assert_eq!(
        fx.changes(&d, &a),
        [SegmentChange::Created, SegmentChange::Edited]
    );
    assert_eq!(fx.changes(&d, &c), [SegmentChange::Created, SegmentChange::Moved]);
    assert_eq!(
        fx.changes(&d, &b),
        [SegmentChange::Created, SegmentChange::Edited]
    );
    let hx = documents::segment_history(fx.conn(), d.summary.id, &x).expect("x");
    assert_eq!(
        (hx.versions[0].change, hx.versions[0].related.as_deref()),
        (SegmentChange::Split, Some(b.as_str()))
    );
    let ha = documents::segment_history(fx.conn(), d.summary.id, &a).expect("a");
    assert_eq!(
        ha.versions[1].previous_text.as_deref(),
        Some("Speed removes the human.")
    );
    assert_eq!(
        ha.versions[1].origins,
        vec![
            ChangeOrigin::Typed,
            ChangeOrigin::PastedInternal {
                from: csm::InternalPasteSource::Document,
                ref_id: None
            }
        ],
        "both declared origins kept, the report for a missing segment ignored"
    );
    let hb = documents::segment_history(fx.conn(), d.summary.id, &b).expect("b");
    assert_eq!(
        hb.versions[0].origins,
        vec![ChangeOrigin::PastedExternal {
            url: Some("https://example.org/article".into()),
            source_id: None
        }],
        "no captured source has that address"
    );
    assert!(
        documents::segment_history(fx.conn(), d.summary.id, &c)
            .expect("c")
            .versions[1]
            .origins
            .is_empty(),
        "not reported stays not reported"
    );
    // Merge x back into b, delete c.
    let d = fx
        .save(
            &d,
            doc(vec![
                para(&a, "Speed removes the human reviewer."),
                para(&b, "Design fixes responsibility."),
            ]),
            json!([]),
        )
        .expect("save 4");
    assert_eq!(fx.changes(&d, &x), [SegmentChange::Split, SegmentChange::Merged]);
    assert_eq!(
        fx.changes(&d, &c),
        [
            SegmentChange::Created,
            SegmentChange::Moved,
            SegmentChange::Deleted
        ]
    );
    // Every change is audited in the hash-chained record.
    let n: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type LIKE 'segment.%'",
            [],
            |r| r.get(0),
        )
        .expect("audit");
    let rows: i64 = fx
        .conn()
        .query_row("SELECT COUNT(*) FROM segment_history", [], |r| r.get(0))
        .expect("rows");
    assert_eq!(n, rows);
    assert_eq!(
        domain::audit::verify_chain(fx.conn()).expect("chain").broken_at,
        None
    );
}

#[test]
fn the_contract_and_the_project_references_are_checked_and_refusals_change_nothing() {
    let mut fx = Fx::new();
    let d = fx.create("Paper");
    let a = seg();
    let missing_claim = Id::<kinds::Claim>::new().to_string();
    for (body, words) in [
        (
            doc(vec![
                json!({ "type": "paragraph", "content": [{ "type": "text", "text": "x" }] }),
            ]),
            "segment id",
        ),
        (
            doc(vec![json!({ "type": "marquee", "attrs": { "segmentId": a } })]),
            "not part of Folio",
        ),
        (
            doc(vec![
                json!({ "type": "paragraph", "attrs": { "segmentId": a }, "content": [
                { "type": "citation", "attrs": { "citationId": Id::<kinds::Citation>::new().to_string(), "claimId": missing_claim, "evidenceIds": [], "sourceIds": [] } }
            ] }),
            ]),
            "not in this project",
        ),
    ] {
        let e = fx.save(&d, body, json!([])).expect_err("refused");
        assert_eq!(e.code, ErrorCode::ValidationPayload);
        assert!(e.summary.contains(words), "{}", e.summary);
    }
    // The window cannot claim a restore.
    let e = fx
        .save(
            &d,
            doc(vec![para(&a, "x")]),
            json!([{ "segment_id": a, "origin": { "type": "restored", "from_revision": 1 } }]),
        )
        .expect_err("restored");
    assert!(e.summary.contains("Only Folio"), "{}", e.summary);
    let n: i64 = fx
        .conn()
        .query_row("SELECT COUNT(*) FROM document_versions", [], |r| r.get(0))
        .expect("n");
    assert_eq!(n, 1, "only the creation is recorded");

    // A citation to things that exist is fine.
    let obs = fx
        .run(
            &user(),
            research::EVIDENCE_OBSERVE,
            json!({ "text": "Interview: eleven days." }),
            None,
        )
        .expect("obs");
    let claim = fx
        .run(
            &user(),
            claims::CREATE,
            json!({ "text": "Attribution was slow.", "kind": "argument" }),
            None,
        )
        .expect("claim");
    let body = doc(vec![
        json!({ "type": "paragraph", "attrs": { "segmentId": a }, "content": [
        { "type": "text", "text": "Attribution was slow " },
        { "type": "citation", "attrs": { "citationId": Id::<kinds::Citation>::new().to_string(), "claimId": claim["id"], "evidenceIds": [obs["id"]], "sourceIds": [], "locator": null } },
        { "type": "footnote", "attrs": { "id": "fn1", "text": "Field notes, week 9." } }
    ] }),
    ]);
    let d = fx.save(&d, body, json!([])).expect("cited");
    let h = documents::segment_history(fx.conn(), d.summary.id, &a).expect("h");
    assert_eq!(h.versions[0].text, "Attribution was slow [citation][note]");

    // Stale saves and the assistant are refused.
    let stale = fx.save(
        &DocumentView {
            summary: csm::DocumentSummary {
                revision: Revision(1),
                ..d.summary.clone()
            },
            ..d.clone()
        },
        doc(vec![]),
        json!([]),
    );
    assert_eq!(stale.expect_err("stale").code, ErrorCode::ConflictStaleRevision);
    let ai = Session::new(Actor::Assistant {
        session_id: Id::new(),
    });
    let e = fx
        .run(
            &ai,
            documents::SAVE,
            json!({ "body": doc(vec![]) }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .expect_err("assistant");
    assert_eq!(e.code, ErrorCode::AuthDenied);
    // Archived documents cannot be saved, and nothing is ever deleted.
    let arch: DocumentView = serde_json::from_value(
        fx.run(
            &user(),
            documents::ARCHIVE,
            json!({}),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .expect("archive"),
    )
    .expect("view");
    assert!(fx.save(&arch, doc(vec![]), json!([])).is_err());
    assert!(fx.conn().execute("DELETE FROM segment_history", []).is_err());
    assert!(fx.conn().execute("DELETE FROM document_versions", []).is_err());
    assert!(fx.conn().execute("DELETE FROM documents", []).is_err());
}

#[test]
fn any_version_is_rebuilt_exactly_and_restoring_keeps_all_history() {
    let mut fx = Fx::new();
    let mut d = fx.create("Long paper");
    let ids: Vec<String> = (0..6).map(|_| seg()).collect();
    let (heading, list, item, item_p) = (seg(), seg(), seg(), seg());
    let mut bodies = vec![(1u64, documents::empty_body())];
    // 45 saves: crosses two snapshot boundaries; blocks edited, reordered, added, removed,
    // including a heading and a nested list.
    for n in 0..45u64 {
        let mut blocks: Vec<Value> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| !(n as usize + i).is_multiple_of(5))
            .map(|(i, s)| para(s, &format!("Paragraph {i} at save {}", n / (i as u64 + 1))))
            .collect();
        if n.is_multiple_of(3) {
            blocks.reverse();
        }
        blocks.insert(
            0,
            json!({ "type": "heading", "attrs": { "segmentId": heading, "level": 1 },
            "content": [{ "type": "text", "text": format!("Title {}", n / 7) }] }),
        );
        blocks.push(json!({ "type": "bulletList", "attrs": { "segmentId": list }, "content": [
            { "type": "listItem", "attrs": { "segmentId": item }, "content": [para(&item_p, &format!("Point {}", n / 4))] }
        ] }));
        let body = doc(blocks);
        d = fx.save(&d, body.clone(), json!([])).expect("save");
        bodies.push((d.summary.revision.0, body));
    }
    let snaps: i64 = fx
        .conn()
        .query_row(
            "SELECT COUNT(*) FROM document_versions WHERE snapshot IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .expect("snaps");
    assert_eq!(snaps, 3, "versions 1, 20 and 40 are kept whole");
    for (rev, body) in &bodies {
        let v = documents::version(fx.conn(), d.summary.id, *rev)
            .expect("read")
            .expect("exists");
        assert_eq!(&v.body, body, "version {rev} rebuilt exactly");
    }
    // Restore version 10: a new version whose body is version 10's; the history before it stays.
    let before = documents::versions(fx.conn(), d.summary.id)
        .expect("versions")
        .len();
    let r: DocumentView = serde_json::from_value(
        fx.run(
            &user(),
            documents::RESTORE,
            json!({ "revision": 10 }),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .expect("restore"),
    )
    .expect("view");
    assert_eq!(r.body, bodies.iter().find(|(v, _)| *v == 10).expect("10").1);
    let vs = documents::versions(fx.conn(), d.summary.id).expect("versions");
    assert_eq!(vs.len(), before + 1);
    assert_eq!(vs[0].restored_from, Some(10));
    let any_edit = documents::segment_history(fx.conn(), d.summary.id, &ids[1]).expect("h");
    let last = any_edit.versions.last().expect("last");
    assert_eq!(last.revision, r.summary.revision.0);
    assert_eq!(
        last.origins,
        vec![ChangeOrigin::Restored {
            from_revision: 10,
            draft_at: None
        }]
    );
    assert!(fx
        .run(
            &user(),
            documents::RESTORE,
            json!({ "revision": 999 }),
            Some((d.summary.id.to_string(), r.summary.revision.0))
        )
        .is_err());

    // History survives closing and reopening the project.
    let count = |fx: &Fx| -> i64 {
        fx.conn()
            .query_row("SELECT COUNT(*) FROM segment_history", [], |x| x.get(0))
            .expect("n")
    };
    let n = count(&fx);
    project::close(&mut fx.core);
    fx.open();
    assert_eq!(count(&fx), n);
    assert_eq!(documents::list(fx.conn()).expect("list")[0].name, "Long paper");
}

#[test]
fn several_documents_with_settings_names_and_tabs() {
    let mut fx = Fx::new();
    let a = fx.create("Paper");
    let b = fx.create("Annotated bibliography");
    let set = json!({ "settings": { "style": "apa7", "title": "Ethics of Autonomous Cyber Defense", "author": "A. Student",
        "course": "POLS 342", "instructor": "Dr. Ruiz", "date": "2026-12-12", "running_head": null } });
    let a2: DocumentView = serde_json::from_value(
        fx.run(
            &user(),
            documents::SET_SETTINGS,
            set,
            Some((a.summary.id.to_string(), 1)),
        )
        .expect("settings"),
    )
    .expect("view");
    assert_eq!(a2.settings.course, "POLS 342");
    let b2: DocumentView = serde_json::from_value(
        fx.run(
            &user(),
            documents::RENAME,
            json!({ "name": "Sources" }),
            Some((b.summary.id.to_string(), 1)),
        )
        .expect("rename"),
    )
    .expect("view");
    let names: Vec<String> = documents::list(fx.conn())
        .expect("list")
        .into_iter()
        .map(|d| d.name)
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"Sources".to_string()) && names.contains(&"Paper".to_string()));
    assert_eq!(b2.summary.revision, Revision(2));
    assert!(fx
        .run(&user(), documents::CREATE, json!({ "name": "  " }), None)
        .is_err());
}

// ---------------------------------------------------------------------------------------------
// Draft journal (ADR-0053) and recorded exports

fn events_of(conn: &rusqlite::Connection, ty: &str) -> Vec<Value> {
    let mut st = conn
        .prepare("SELECT payload FROM audit WHERE event_type = ?1 ORDER BY seq")
        .expect("audit");
    st.query_map([ty], |r| r.get::<_, String>(0))
        .expect("rows")
        .map(|p| serde_json::from_str(&p.expect("row")).expect("json"))
        .collect()
}

#[test]
fn words_typed_before_a_crash_are_offered_back_and_recovered_as_restored_never_silently() {
    let mut fx = Fx::new();
    let d = fx.create("Essay");
    let a = seg();
    let d = fx
        .save(&d, doc(vec![para(&a, "Saved before the crash.")]), json!([]))
        .expect("save");
    let dir = project::project_dir(fx.core.data_root().expect("ok"), fx.project);
    // Nothing journaled: nothing offered, nothing to recover.
    assert!(domain::drafts::offer(fx.conn(), &dir, d.summary.id)
        .expect("ok")
        .is_none());
    let none = fx.run(
        &user(),
        documents::RECOVER_DRAFT,
        json!({}),
        Some((d.summary.id.to_string(), d.summary.revision.0)),
    );
    assert_eq!(none.expect_err("refused").code, ErrorCode::NotFoundRecord);

    // The editor journals the passage it changed and a new one, then Folio dies.
    let b = seg();
    let mut w = domain::drafts::DraftWriter::new();
    let write = csm::DraftJournalWrite {
        document_id: d.summary.id,
        base_revision: d.summary.revision.0,
        seq: 7,
        order: Some(vec![a.clone(), b.clone()]),
        blocks: vec![
            para(&a, "Saved before the crash. Typed in the second before it."),
            para(&b, "A new paragraph."),
        ],
        origins: serde_json::from_value(json!([{ "segment_id": b, "origin": { "type": "typed" } }]))
            .expect("ok"),
    };
    w.append(&dir, &write, 1234).expect("ok");
    w.sync();
    drop(w);

    let offer = domain::drafts::offer(fx.conn(), &dir, d.summary.id)
        .expect("ok")
        .expect("offered")
        .0;
    assert_eq!(
        (offer.words_added, offer.words_removed, offer.passages),
        (9, 0, 2)
    );
    assert_eq!(offer.journaled_at, 1234);
    // Offering changes nothing.
    assert_eq!(
        documents::get(fx.conn(), d.summary.id)
            .expect("ok")
            .expect("ok")
            .summary
            .revision,
        d.summary.revision
    );

    let v: DocumentView = serde_json::from_value(
        fx.run(
            &user(),
            documents::RECOVER_DRAFT,
            json!({}),
            Some((d.summary.id.to_string(), d.summary.revision.0)),
        )
        .expect("recovered"),
    )
    .expect("ok");
    let text = documents::plain_text(&v.body);
    assert!(text.contains("Typed in the second before it.") && text.contains("A new paragraph."));
    let restored = ChangeOrigin::Restored {
        from_revision: d.summary.revision.0,
        draft_at: Some(1234),
    };
    let hist = documents::segment_history(fx.conn(), d.summary.id, &a).expect("ok");
    assert_eq!(hist.versions.last().expect("ok").origins, vec![restored.clone()]);
    let hist = documents::segment_history(fx.conn(), d.summary.id, &b).expect("ok");
    assert_eq!(
        hist.versions.last().expect("ok").origins,
        vec![ChangeOrigin::Typed, restored]
    );
    let rec = events_of(fx.conn(), "document.draft_recovered");
    assert_eq!(rec.len(), 1);
    assert_eq!(rec[0]["words_added"], 9);
    // The journal is gone once recovered.
    assert!(!domain::drafts::journal_path(&dir, d.summary.id).exists());
    assert!(domain::drafts::offer(fx.conn(), &dir, d.summary.id)
        .expect("ok")
        .is_none());

    // A journal the student sets aside is recorded as discarded, not applied.
    let mut w = domain::drafts::DraftWriter::new();
    w.append(
        &dir,
        &csm::DraftJournalWrite {
            document_id: d.summary.id,
            base_revision: v.summary.revision.0,
            seq: 9,
            order: None,
            blocks: vec![para(&a, "Something else entirely.")],
            origins: vec![],
        },
        99,
    )
    .expect("ok");
    drop(w);
    fx.run(
        &user(),
        documents::DISCARD_DRAFT,
        json!({}),
        Some((d.summary.id.to_string(), v.summary.revision.0)),
    )
    .expect("discarded");
    assert_eq!(events_of(fx.conn(), "document.draft_discarded").len(), 1);
    assert_eq!(
        documents::get(fx.conn(), d.summary.id)
            .expect("ok")
            .expect("ok")
            .summary
            .revision,
        v.summary.revision
    );
    assert!(!domain::drafts::journal_path(&dir, d.summary.id).exists());

    // A journal identical to the saved paper is not offered.
    let mut w = domain::drafts::DraftWriter::new();
    w.append(
        &dir,
        &csm::DraftJournalWrite {
            document_id: d.summary.id,
            base_revision: v.summary.revision.0,
            seq: 10,
            order: None,
            blocks: vec![],
            origins: vec![],
        },
        100,
    )
    .expect("ok");
    assert!(domain::drafts::offer(fx.conn(), &dir, d.summary.id)
        .expect("ok")
        .is_none());
}

#[test]
fn an_export_is_recorded_with_format_version_and_fingerprint_and_only_the_file_name() {
    let mut fx = Fx::new();
    let d = fx.create("Essay");
    let d = fx
        .save(&d, doc(vec![para(&seg(), "Words.")]), json!([]))
        .expect("save");
    let sha = "a".repeat(64);
    let r = fx
        .run(
            &user(),
            documents::EXPORT_WRITTEN,
            json!({ "document_id": d.summary.id, "format": "docx", "file_name": "/home/maya/secret/Essay.docx", "bytes": 1200, "sha256": sha }),
            None,
        )
        .expect("recorded");
    assert_eq!(r["file_name"], "Essay.docx");
    let e = events_of(fx.conn(), "document.exported");
    assert_eq!(e.len(), 1);
    assert_eq!(e[0]["revision"], d.summary.revision.0);
    assert_eq!(e[0]["format"], "docx");
    assert!(!e[0].to_string().contains("secret"));
    let ms = domain::provenance::milestones(fx.conn()).expect("ok");
    assert!(ms.iter().any(|m| m.kind == csm::MilestoneKind::FirstExport));
    // Not a format, a malformed fingerprint: refused.
    for bad in [
        json!({ "document_id": d.summary.id, "format": "exe", "sha256": "a".repeat(64) }),
        json!({ "document_id": d.summary.id, "format": "pdf", "sha256": "xyz" }),
    ] {
        assert!(fx.run(&user(), documents::EXPORT_WRITTEN, bad, None).is_err());
    }
}

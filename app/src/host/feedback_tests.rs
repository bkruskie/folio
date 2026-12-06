//! Instructor feedback through the host, as two computers (ADR-0070): the student's and the
//! instructor's. The instructor reviews a `.folio` file, gives feedback that never touches the
//! reviewed project, closes and comes back to it, writes a signed `.folio-feedback` file and a
//! feedback PDF; the student opens the file, sees it in the margin, replies and resolves.
//! Tampered and misbound files are refused with a reason.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::super::{CoreHost, DataDirs, CLOSE_PROJECT};
use super::*;

fn cmd(t: &str, project: Option<&str>, payload: Value, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": csm::Id::<csm::kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "feedback-test",
        "payload": payload
    })
}

fn computer(root: &Path, name: &str) -> (DataDirs, CoreHost) {
    let dirs = DataDirs::under(&root.join(name.split(' ').next().unwrap_or("x")));
    let h = CoreHost::open(&dirs).expect("open");
    rename(&h, name);
    (dirs, h)
}

fn rename(h: &CoreHost, name: &str) {
    let me = h.query("people.me", &Value::Null).expect("me");
    h.execute(cmd(
        "person.rename",
        None,
        json!({ "display_name": name }),
        Some((me["id"].as_str().expect("id"), me["revision"].as_u64())),
    ))
    .expect("rename");
}

const S1: &str = "seg_01a1cdcbf7cb7a478afc86e0dc7f7c01";
const S2: &str = "seg_01a1cdcbf7cb7a478afc86e0dc7f7c02";
const S3: &str = "seg_01a1cdcbf7cb7a478afc86e0dc7f7c03";
const S4: &str = "seg_01a1cdcbf7cb7a478afc86e0dc7f7c04";

fn block(kind: &str, seg: &str, text: &str) -> Value {
    if kind == "heading" {
        json!({ "type": "heading", "attrs": { "segmentId": seg, "level": 2 }, "content": [{ "type": "text", "text": text }] })
    } else {
        json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": text }] })
    }
}

const P1: &str = "Renewable energy has become an essential part of the conversation about sustainability.";
const P2: &str = "Solar power is now the cheapest source of new electricity in many countries.";

/// The student's project with one paper; returns (project, document, revision).
fn student_paper(h: &CoreHost) -> (String, String, u64) {
    let (p, _) = h
        .execute(cmd(
            "project.create",
            None,
            json!({ "name": "Energy essay" }),
            None,
        ))
        .expect("create");
    let pid = p["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", None, json!({}), Some((&pid, None))))
        .expect("open");
    let (d, _) = h
        .execute(cmd(
            "document.create",
            Some(&pid),
            json!({ "name": "Essay" }),
            None,
        ))
        .expect("doc");
    let did = d["summary"]["id"].as_str().expect("id").to_string();
    let body = json!({ "type": "doc", "content": [
        block("heading", S1, "Introduction"), block("p", S2, P1), block("heading", S3, "Conclusion"), block("p", S4, P2),
    ]});
    let (saved, _) = h
        .execute(cmd(
            "document.save",
            Some(&pid),
            json!({ "body": body, "origins": [] }),
            Some((&did, Some(1))),
        ))
        .expect("save");
    (pid, did, saved["summary"]["revision"].as_u64().expect("rev"))
}

/// Every file of a folder, by relative path, with its SHA-256.
fn tree(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    fn go(base: &Path, d: &Path, out: &mut BTreeMap<String, String>) {
        for e in std::fs::read_dir(d).expect("dir").flatten() {
            let p = e.path();
            if p.is_dir() {
                go(base, &p, out);
            } else {
                let rel = p.strip_prefix(base).expect("rel").to_string_lossy().into_owned();
                out.insert(rel, hex::encode(Sha256::digest(std::fs::read(&p).expect("read"))));
            }
        }
    }
    go(dir, dir, &mut out);
    out
}

fn sub_id(h: &CoreHost) -> String {
    h.query("feedback.current", &Value::Null).expect("current")["submission"]["id"]
        .as_str()
        .expect("submission")
        .to_string()
}

#[test]
fn feedback_goes_from_the_instructor_to_the_student_without_touching_the_submission() {
    let root = tempfile::tempdir().expect("tmp");
    let (_sd, student) = computer(root.path(), "Ana Lima");
    let (idirs, instructor) = computer(root.path(), "Dr Rivera");
    let (pid, did, _) = student_paper(&student);
    let package = root.path().join("essay.folio");
    student
        .export_package(pid.parse().expect("pid"), &package, None)
        .expect("package");

    // The instructor reviews the file.
    instructor.review_package(&package, None).expect("review");
    assert!(instructor.in_review());
    let pdir = domain::project::project_dir(&idirs.data, pid.parse().expect("pid"));
    let before_files = tree(&pdir);
    let before_events = instructor.query("record.verify", &Value::Null).expect("verify");
    assert_eq!(
        instructor
            .query("feedback.current", &Value::Null)
            .expect("current")["submission"],
        Value::Null
    );

    // Feedback: opened per submission, then comments, a highlight, a rubric, questions.
    let (opened, _) = instructor
        .execute(cmd(OPEN, None, json!({}), None))
        .expect("open feedback");
    let sub = opened["id"].as_str().expect("id").to_string();
    assert_eq!(opened["project_id"], json!(pid));
    assert_eq!(opened["fingerprint"], before_events["fingerprint"]);
    // The quote is read by the host from the paper (the window's is ignored).
    let (c, _) = instructor
        .execute(cmd(
            feedback::COMMENT_ADD,
            None,
            json!({ "submission_id": sub, "document_id": did, "segment_id": S2, "start": 0, "end": 16, "quote": "made up", "text": "Good opening; add a statistic.", "kind": "suggestion" }),
            None,
        ))
        .expect("comment");
    assert_eq!(c["quote"], "Renewable energy");
    instructor
        .execute(cmd(
            feedback::HIGHLIGHT_ADD,
            None,
            json!({ "submission_id": sub, "document_id": did, "segment_id": S4, "start": 0, "end": 11, "quote": "", "meaning": "needs_source" }),
            None,
        ))
        .expect("highlight");
    // Words outside the paper are refused.
    assert!(instructor
        .execute(cmd(
            feedback::COMMENT_ADD,
            None,
            json!({ "submission_id": sub, "document_id": did, "segment_id": S4, "start": 0, "end": 900, "quote": "", "text": "x" }),
            None
        ))
        .is_err());
    // The student's own commands are still refused in review.
    assert!(instructor
        .execute(cmd(
            "comment.add",
            Some(&pid),
            json!({ "document_id": did, "revision": 2, "segment_id": S2, "start": 0, "end": 3, "text": "x" }),
            None
        ))
        .expect_err("review")
        .summary
        .contains("open for review"));
    let draft = instructor
        .query(
            "feedback.rubric_draft",
            &json!({ "instructions": "- Clear thesis\n- Cite five sources in APA 7" }),
        )
        .expect("draft");
    let mut rubric: rubric::Rubric = serde_json::from_value(draft["rubric"].clone()).expect("rubric");
    assert_eq!(rubric.criteria.len(), 2);
    rubric.criteria[0].chosen = Some("good".into());
    rubric.criteria[0].passages.push(rubric::PassageLink {
        segment_id: S2.into(),
        quote: "Renewable energy".into(),
    });
    rubric.fields.push(rubric::Field {
        id: "late".into(),
        label: "Late penalty".into(),
        kind: rubric::FieldKind::Number,
        value: json!(-1),
        counts: true,
    });
    let (set, _) = instructor
        .execute(cmd(
            feedback::RUBRIC_SET,
            None,
            json!({ "submission_id": sub, "rubric": rubric, "expected_revision": 0 }),
            None,
        ))
        .expect("rubric");
    assert_eq!(set["total"]["total"], json!(2.0));
    let (tpl, _) = instructor
        .execute(cmd(
            feedback::TEMPLATE_SAVE,
            None,
            json!({ "name": "Essay rubric", "rubric": rubric }),
            None,
        ))
        .expect("template");
    assert_eq!(tpl["rubric"]["criteria"][0]["chosen"], Value::Null);
    instructor
        .execute(cmd(
            feedback::QUESTION_KEEP,
            None,
            json!({ "submission_id": sub, "text": "Which source supports the claim about solar costs?" }),
            None,
        ))
        .expect("question");
    instructor
        .execute(cmd(
            feedback::QUESTION_DISCARD,
            None,
            json!({ "submission_id": sub, "key": "late_conclusion:x" }),
            None,
        ))
        .expect("discard");

    // Nothing of the reviewed project changed: its files are byte for byte the same.
    assert_eq!(
        instructor.query("record.verify", &Value::Null).expect("verify"),
        before_events
    );
    assert_eq!(tree(&pdir), before_files);

    // Close, reopen Folio, review again: the feedback is still there.
    instructor
        .execute(cmd(CLOSE_PROJECT, None, json!({}), None))
        .expect("close");
    drop(instructor);
    let instructor = CoreHost::open(&idirs).expect("reopen");
    instructor.review_package(&package, None).expect("review again");
    let cur = instructor
        .query("feedback.current", &Value::Null)
        .expect("current");
    assert_eq!(cur["submission"]["comments"].as_array().map(Vec::len), Some(1));
    assert_eq!(cur["submission"]["highlights"].as_array().map(Vec::len), Some(1));
    assert_eq!(cur["submission"]["questions"].as_array().map(Vec::len), Some(1));
    assert_eq!(cur["submission"]["discarded"], json!(["late_conclusion:x"]));
    assert_eq!(
        instructor
            .query("feedback.templates", &Value::Null)
            .expect("t")
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    let ifp = cur["instructor"]["fingerprint"].as_str().expect("fp").to_string();

    // The feedback PDF and the signed files (one sealed).
    let (_, pdf) = instructor
        .export_feedback_pdf_in(&did, csm::ReportLang::En)
        .expect("pdf");
    assert!(pdf.starts_with(b"%PDF"));
    let (_, plain) = instructor
        .export_document(&did, export::Format::Pdf)
        .expect("plain");
    assert!(pdf.len() > plain.len());
    let open_file = root.path().join("feedback.folio-feedback");
    let sealed_file = root.path().join("sealed.folio-feedback");
    let (w, ev) = instructor.export_feedback_to(&open_file, None).expect("file");
    assert_eq!(w.instructor_fingerprint, ifp);
    assert!(ev.iter().any(|e| e.event.event_type == "feedback.exported"));
    instructor
        .export_feedback_to(&sealed_file, Some("correct horse"))
        .expect("sealed");
    assert!(instructor
        .export_feedback_to(&root.path().join("short.folio-feedback"), Some("short"))
        .is_err());
    assert_eq!(tree(&pdir), before_files);

    // Meanwhile the student went on: the first passage changed around the commented words.
    let view = student
        .query("document.get", &json!({ "document_id": did }))
        .expect("doc");
    let rev = view["summary"]["revision"].as_u64().expect("rev");
    let body = json!({ "type": "doc", "content": [
        block("heading", S1, "Introduction"), block("p", S2, &format!("Today, {P1}")), block("heading", S3, "Conclusion"), block("p", S4, P2),
    ]});
    student
        .execute(cmd(
            "document.save",
            Some(&pid),
            json!({ "body": body, "origins": [] }),
            Some((&did, Some(rev))),
        ))
        .expect("save");

    // Sealed: a password is asked for; the wrong one is refused.
    let e = student
        .import_feedback(&sealed_file, None)
        .expect_err("needs password");
    assert_eq!(e.field_errors[0].message, "needed");
    let e = student
        .import_feedback(&sealed_file, Some("wrong password"))
        .expect_err("wrong");
    assert_eq!(e.field_errors[0].message, "wrong");
    // The student added Dr Rivera to the group with their key card (ADR-0069): the same person.
    let me_i = instructor.query("people.me", &Value::Null).expect("me");
    let rivera = me_i["id"].as_str().expect("id").to_string();
    student
        .run(&csm::CommandEnvelope::new(
            domain::roles::ADD_INSTRUCTOR,
            Some(pid.parse().expect("pid")),
            json!({ "person_id": rivera, "display_name": "Dr Rivera", "public_key": me_i["public_key"] }),
        ))
        .expect("instructor added");
    let (imported, ev) = student
        .import_feedback(&sealed_file, Some("correct horse"))
        .expect("import");
    assert_eq!(imported["instructor_person"], json!(rivera));
    assert_eq!(imported["record"], "continued");
    assert_eq!(imported["instructor_name"], "Dr Rivera");
    let how: Vec<&str> = imported["placement"]
        .as_array()
        .expect("p")
        .iter()
        .map(|p| p["how"].as_str().unwrap_or(""))
        .collect();
    assert_eq!(how, ["moved", "exact"]);
    let rec = ev
        .iter()
        .find(|e| e.event.event_type == "feedback.imported")
        .expect("recorded");
    assert_eq!(rec.event.payload["instructor_fingerprint"], json!(ifp));
    assert_eq!(rec.event.payload["instructor_in_group"], "instructor");
    assert_eq!(imported["rubric"]["criteria"][0]["chosen"], "good");
    assert_eq!(imported["questions"].as_array().map(Vec::len), Some(1));

    // In the margin, in the instructor's name; the student replies and resolves (recorded).
    let list = student
        .query("comments.list", &json!({ "document_id": did }))
        .expect("comments");
    let c = list
        .as_array()
        .expect("list")
        .iter()
        .find(|c| c["kind"] == "suggestion")
        .expect("comment")
        .clone();
    assert_eq!(c["source"], "instructor_feedback");
    assert_eq!(c["author_name"], "Dr Rivera");
    assert_eq!(c["mine"], false);
    assert_eq!(c["anchor"]["start"], 7);
    let id = c["id"].as_str().expect("id");
    let (r, _) = student
        .execute(cmd(
            "comment.reply",
            Some(&pid),
            json!({ "text": "Added one from the IEA." }),
            Some((id, c["revision"].as_u64())),
        ))
        .expect("reply");
    let (done, ev) = student
        .execute(cmd(
            "comment.resolve",
            Some(&pid),
            json!({}),
            Some((id, r["revision"].as_u64())),
        ))
        .expect("resolve");
    assert_eq!(done["status"], "resolved");
    assert!(ev.iter().any(|e| e.event.event_type == "comment.resolved"));
    // The instructor's words cannot be edited by the student.
    assert!(student
        .execute(cmd(
            "comment.edit",
            Some(&pid),
            json!({ "text": "changed" }),
            Some((id, done["revision"].as_u64()))
        ))
        .is_err());

    // A fix after feedback shows as changed since.
    let view = student
        .query("document.get", &json!({ "document_id": did }))
        .expect("doc");
    let rev = view["summary"]["revision"].as_u64().expect("rev");
    let body = json!({ "type": "doc", "content": [
        block("heading", S1, "Introduction"), block("p", S2, &format!("Today, {P1}")), block("heading", S3, "Conclusion"),
        block("p", S4, "Solar power is now the cheapest source of new electricity in many countries (IEA, 2024)."),
    ]});
    student
        .execute(cmd(
            "document.save",
            Some(&pid),
            json!({ "body": body, "origins": [] }),
            Some((&did, Some(rev))),
        ))
        .expect("fix");
    let imports = student.query("feedback.imports", &Value::Null).expect("imports");
    let changed = &imports[0]["changed_since"];
    assert_eq!(changed.as_array().map(Vec::len), Some(1), "{changed}");
    assert_eq!(changed[0]["segment_id"], S4);

    // The same file twice: refused. The open copy of the same feedback is a different file and
    // opens (the instructor wrote two files).
    assert!(student
        .import_feedback(&sealed_file, Some("correct horse"))
        .expect_err("twice")
        .summary
        .contains("already"));

    // Tampered: one word of the content changed, the signature kept.
    let raw = std::fs::read_to_string(&open_file).expect("read");
    let tampered = root.path().join("tampered.folio-feedback");
    std::fs::write(&tampered, raw.replace("add a statistic", "add a citation")).expect("write");
    let e = student.import_feedback(&tampered, None).expect_err("tampered");
    assert!(e.summary.contains("signature does not match"), "{}", e.summary);

    // Misbound: a correctly signed file for another project.
    let content = {
        let core = instructor.core.lock().expect("core");
        let app = core.app_db().conn();
        let me = domain::people::local_person(app).expect("p").expect("me");
        let mut c = feedback::content(
            app,
            &sub_id_in(app),
            file::Instructor {
                person_id: me.id.to_string(),
                name: me.display_name.clone(),
                public_key: me.public_key.clone(),
            },
            1,
        )
        .expect("c")
        .expect("content");
        c.project_id = csm::Id::<csm::kinds::Project>::new().to_string();
        let text = serde_json::to_string(&c).expect("json");
        let signature = domain::people::sign(app, &file::message(&text)).expect("sign");
        file::write(
            &file::Signed {
                content: text,
                signature,
            },
            None,
        )
        .expect("bytes")
    };
    let other = root.path().join("other.folio-feedback");
    std::fs::write(&other, content).expect("write");
    let e = student.import_feedback(&other, None).expect_err("misbound");
    assert!(e.summary.contains("another project"), "{}", e.summary);
    let _ = sub_id(&instructor);
}

fn sub_id_in(app: &rusqlite::Connection) -> String {
    feedback::submissions(app).expect("subs")[0].0.clone()
}

#[test]
fn feedback_on_a_library_project_in_review_never_writes_to_it() {
    let root = tempfile::tempdir().expect("tmp");
    let (dirs, h) = computer(root.path(), "Dr Rivera");
    let (pid, did, _) = student_paper(&h);
    h.execute(cmd(CLOSE_PROJECT, None, json!({}), None))
        .expect("close");
    let pdir = domain::project::project_dir(&dirs.data, pid.parse().expect("pid"));
    let before = tree(&pdir);
    h.execute(cmd(
        crate::host::REVIEW_PROJECT,
        None,
        json!({}),
        Some((&pid, None)),
    ))
    .expect("review");
    let (opened, _) = h.execute(cmd(OPEN, None, json!({}), None)).expect("open");
    let sub = opened["id"].as_str().expect("id").to_string();
    h.execute(cmd(
        feedback::COMMENT_ADD,
        None,
        json!({ "submission_id": sub, "document_id": did, "segment_id": S2, "start": 0, "end": 9, "quote": "", "text": "Clear." }),
        None,
    ))
    .expect("comment");
    let m = h.query("feedback.meanings", &Value::Null).expect("m");
    let mut list = m["meanings"].clone();
    list[0]["label"] = json!("Excellent");
    h.execute(cmd(
        feedback::MEANINGS_SET,
        None,
        json!({ "meanings": list, "expected_revision": 0 }),
        None,
    ))
    .expect("meanings");
    assert!(h.query("feedback.questions", &Value::Null).expect("q").is_array());
    h.export_feedback_pdf_to_in(&did, &root.path().join("f.pdf"), csm::ReportLang::Es)
        .expect("pdf");
    // A student cannot import into a project open for review.
    assert!(h.import_feedback(&root.path().join("f.pdf"), None).is_err());
    h.execute(cmd(CLOSE_PROJECT, None, json!({}), None))
        .expect("close");
    assert_eq!(tree(&pdir), before);
}

#[test]
fn an_instructor_whose_key_differs_from_the_groups_record_is_refused() {
    let root = tempfile::tempdir().expect("tmp");
    let (_sd, student) = computer(root.path(), "Ana Lima");
    let (_idirs, instructor) = computer(root.path(), "Dr Rivera");
    let (pid, did, _) = student_paper(&student);
    let package = root.path().join("essay.folio");
    student
        .export_package(pid.parse().expect("pid"), &package, None)
        .expect("package");
    instructor.review_package(&package, None).expect("review");
    let (opened, _) = instructor
        .execute(cmd(OPEN, None, json!({}), None))
        .expect("open");
    instructor
        .execute(cmd(
            feedback::COMMENT_ADD,
            None,
            json!({ "submission_id": opened["id"], "document_id": did, "segment_id": S2, "start": 0, "end": 9, "quote": "", "text": "Clear." }),
            None,
        ))
        .expect("comment");
    let file = root.path().join("f.folio-feedback");
    instructor.export_feedback_to(&file, None).expect("file");
    // The group records Dr Rivera's person with another key (here: a third computer's).
    let (_odirs, other) = computer(root.path(), "Someone Else");
    let wrong = other.query("people.me", &Value::Null).expect("me")["public_key"].clone();
    let rivera = instructor.query("people.me", &Value::Null).expect("me")["id"].clone();
    student
        .run(&csm::CommandEnvelope::new(
            domain::roles::ADD_INSTRUCTOR,
            Some(pid.parse().expect("pid")),
            json!({ "person_id": rivera, "display_name": "Dr Rivera", "public_key": wrong }),
        ))
        .expect("instructor added");
    let e = student.import_feedback(&file, None).expect_err("refused");
    assert!(e.summary.contains("group records"), "{}", e.summary);
}

/// ADR-0073: the instructor edits a comment after sending feedback. Their store keeps the earlier
/// words; the next file says the comment was edited and is signed over that; the student's Folio
/// keeps the earlier words and shows the new ones as the instructor's edit of the same margin
/// comment (no duplicate). Only the instructor's signed file changes their words.
#[test]
fn an_instructors_later_file_edits_their_comment_and_keeps_the_earlier_words() {
    let root = tempfile::tempdir().expect("tmp");
    let (_sd, student) = computer(root.path(), "Ana Lima");
    let (_idirs, instructor) = computer(root.path(), "Dr Rivera");
    let (pid, did, _) = student_paper(&student);
    let package = root.path().join("essay.folio");
    student
        .export_package(pid.parse().expect("pid"), &package, None)
        .expect("package");
    instructor.review_package(&package, None).expect("review");
    let (opened, _) = instructor
        .execute(cmd(OPEN, None, json!({}), None))
        .expect("open");
    instructor
        .execute(cmd(
            feedback::COMMENT_ADD,
            None,
            json!({ "submission_id": opened["id"], "document_id": did, "segment_id": S2, "start": 0, "end": 9, "quote": "", "text": "Clear." }),
            None,
        ))
        .expect("comment");
    let first = root.path().join("first.folio-feedback");
    instructor.export_feedback_to(&first, None).expect("file");
    student.import_feedback(&first, None).expect("import");
    let comments = |h: &CoreHost| {
        h.query("comments.list", &json!({ "document_id": did }))
            .expect("comments")
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    let c = comments(&student);
    assert_eq!(c.len(), 1);
    let cid = c[0]["id"].as_str().expect("id").to_string();
    // The student replies; their reply is theirs.
    student
        .execute(cmd(
            "comment.reply",
            Some(&pid),
            json!({ "text": "Thank you." }),
            Some((&cid, c[0]["revision"].as_u64())),
        ))
        .expect("reply");

    // The instructor edits their comment: the earlier words stay in their store.
    let cur = instructor
        .query("feedback.current", &Value::Null)
        .expect("current");
    let item = &cur["submission"]["comments"][0];
    let (v, _) = instructor
        .execute(cmd(
            feedback::ITEM_EDIT,
            None,
            json!({ "text": "Clear, but cite the IEA figure." }),
            Some((item["id"].as_str().expect("id"), item["revision"].as_u64())),
        ))
        .expect("edit");
    assert_eq!(v["earlier"], json!(["Clear."]));
    assert!(v["edited_at"].is_i64());
    let second = root.path().join("second.folio-feedback");
    instructor.export_feedback_to(&second, None).expect("file");
    // The file says it was edited, and is signed over that.
    let signed = file::read(&std::fs::read(&second).expect("read"), None).expect("signed");
    let content = file::verify(&signed).expect("verifies");
    assert!(content.comments[0].edited_at.is_some());
    assert_eq!(content.comments[0].text, "Clear, but cite the IEA figure.");

    // The student opens it: the same margin comment, with the instructor's edit and the earlier
    // words kept; the reply stays on it.
    let (view, _) = student.import_feedback(&second, None).expect("second import");
    assert_eq!(view["placement"][0]["how"], "updated");
    let c = comments(&student);
    assert_eq!(c.len(), 1, "no second comment for the same item");
    assert_eq!(c[0]["text"], "Clear, but cite the IEA figure.");
    assert_eq!(c[0]["original_text"], "Clear.");
    assert_eq!(c[0]["edits"].as_array().map(Vec::len), Some(1));
    assert_eq!(c[0]["replies"][0]["text"], "Thank you.");
    assert_eq!(c[0]["source"], "instructor_feedback");
    // The student cannot change the instructor's words.
    let e = student
        .execute(cmd(
            "comment.edit",
            Some(&pid),
            json!({ "text": "Perfect." }),
            Some((&cid, c[0]["revision"].as_u64())),
        ))
        .expect_err("instructor's words");
    assert_eq!(e.code, csm::ErrorCode::AuthDenied);
    // The same file again is refused; an unchanged later file changes nothing.
    assert!(student.import_feedback(&second, None).is_err());
    let third = root.path().join("third.folio-feedback");
    instructor.export_feedback_to(&third, None).expect("file");
    let (view, _) = student.import_feedback(&third, None).expect("third import");
    assert_eq!(view["placement"][0]["how"], "unchanged");
    assert_eq!(comments(&student)[0]["edits"].as_array().map(Vec::len), Some(1));
}

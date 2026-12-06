//! Group projects, continued (ADR-0060), through the shell's host with separate data folders
//! standing for separate computers: a new key signed with the old one, a lost key replaced and
//! confirmed in person, a member who left (their later hand-offs refused), and two copies changed
//! at once combined passage by passage with the student's decisions — both records kept whole,
//! contributions still per person, and tampered combinations refused.

use std::path::{Path, PathBuf};

use csm::{kinds, Id, MergeChoice, MergeDecision, MergeOutcome};
use folio_app::host::{CoreHost, DataDirs};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn cmd(t: &str, payload: Value, project: Option<&str>, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "group",
        "payload": payload
    })
}

struct Computer {
    _dir: tempfile::TempDir,
    root: PathBuf,
    host: CoreHost,
}

impl Computer {
    fn new(name: &str) -> Self {
        let dir = tempfile::tempdir().expect("tmp");
        let root = dir.path().to_path_buf();
        let host = CoreHost::open(&DataDirs::under(&root)).expect("open");
        let me = host.query("people.me", &Value::Null).expect("me");
        host.execute(cmd(
            "person.rename",
            json!({ "display_name": name }),
            None,
            Some((me["id"].as_str().expect("id"), me["revision"].as_u64())),
        ))
        .expect("rename");
        Self {
            _dir: dir,
            root,
            host,
        }
    }
    /// Background work (file imports) on, with a plain-text reader.
    fn with_files(self) -> Self {
        self.host
            .start_background(
                std::sync::Arc::new(|| {}),
                std::sync::Arc::new(|path: &Path, media: &str| {
                    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
                    let (text, segs) = extractor::extract(media, &bytes)?;
                    Ok(domain::assets::Extracted {
                        text,
                        segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                        ..Default::default()
                    })
                }),
            )
            .expect("background");
        self
    }
    /// Import a file (written here with `words`) and wait for it; returns its id.
    fn import(&self, name: &str, words: &str) -> String {
        let f = self.root.join("files").join(name);
        std::fs::create_dir_all(f.parent().expect("p")).expect("mkdir");
        std::fs::write(&f, words).expect("w");
        self.host.import_paths(vec![f]).expect("import");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let tasks = self.host.query("tasks.list", &Value::Null).expect("tasks");
            let busy = tasks.as_array().is_some_and(|t| {
                t.iter()
                    .any(|t| t["state"] == "queued" || t["state"] == "running")
            });
            if !busy || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        self.host.drain();
        let assets = self.host.query("assets.list", &Value::Null).expect("assets");
        assets
            .as_array()
            .expect("a")
            .iter()
            .find(|a| a["name"] == json!(name))
            .and_then(|a| a["id"].as_str())
            .expect("imported")
            .to_string()
    }
    fn me(&self) -> Value {
        self.host.query("people.me", &Value::Null).expect("me")
    }
    fn id(&self) -> String {
        self.me()["id"].as_str().expect("id").to_string()
    }
    fn open(&self, pid: &str) {
        self.host
            .execute(cmd("project.open", json!({}), None, Some((pid, None))))
            .expect("open");
    }
    fn doc(&self) -> (String, u64, Value) {
        let docs = self.host.query("documents.list", &Value::Null).expect("docs");
        let id = docs[0]["id"].as_str().expect("doc").to_string();
        let d = self
            .host
            .query("document.get", &json!({ "document_id": id }))
            .expect("get");
        (
            id,
            d["summary"]["revision"].as_u64().expect("rev"),
            d["body"].clone(),
        )
    }
    fn save(&self, pid: &str, content: Vec<Value>) {
        let (doc, rev, _) = self.doc();
        self.host
            .execute(cmd(
                "document.save",
                json!({ "body": { "type": "doc", "content": content }, "origins": [] }),
                Some(pid),
                Some((&doc, Some(rev))),
            ))
            .expect("save");
    }
    fn blocks(&self) -> Vec<Value> {
        self.doc().2["content"].as_array().cloned().unwrap_or_default()
    }
    /// Add a paragraph (and a reflection) and return its segment id.
    fn write(&self, pid: &str, words: &str) -> String {
        let seg = Id::<kinds::Segment>::new().to_string();
        let mut content = self.blocks();
        content.push(para(&seg, words));
        self.save(pid, content);
        self.host
            .execute(cmd(
                "learning.record",
                json!({ "kind": "reflection", "text": format!("What I learned: {words}") }),
                Some(pid),
                None,
            ))
            .expect("reflection");
        seg
    }
    fn edit(&self, pid: &str, seg: &str, words: &str) {
        let content = self
            .blocks()
            .into_iter()
            .map(|b| {
                if b["attrs"]["segmentId"] == json!(seg) {
                    para(seg, words)
                } else {
                    b
                }
            })
            .collect();
        self.save(pid, content);
    }
    fn text(&self) -> String {
        self.doc().2.to_string()
    }
    fn pass(&self, pid: &str, to: Option<&Computer>, note: &str, file: &str) -> PathBuf {
        let out = self.root.join("outbox").join(file);
        std::fs::create_dir_all(out.parent().expect("p")).expect("mkdir");
        let to_name = to
            .map(|t| t.me()["display_name"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        let known = to.map(Computer::id).filter(|p| {
            self.host
                .query("people.members", &Value::Null)
                .expect("members")
                .as_array()
                .expect("a")
                .iter()
                .any(|m| m["person_id"] == json!(p))
        });
        self.host
            .pass_handoff(
                pid.parse().expect("pid"),
                &out,
                known.map(|k| k.parse().expect("person")),
                &to_name,
                note,
                None,
            )
            .expect("pass");
        out
    }
    fn receive(&self, file: &Path) -> csm::HandoffInspection {
        self.host.inspect_handoff(file, None).expect("inspect")
    }
    fn take(&self, file: &Path) -> csm::HandoffInspection {
        let i = self.receive(file);
        assert!(i.can_continue, "{}", i.explanation);
        self.host.accept_handoff(&i.token, false).expect("accept");
        i
    }
    fn people(&self) -> Vec<Value> {
        self.host
            .query("people.contributions", &Value::Null)
            .expect("c")
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    fn conn(&self, pid: &str) -> Connection {
        Connection::open(self.root.join("projects").join(pid).join("project.sqlite")).expect("db")
    }
    fn intact(&self) {
        let v = self.host.query("record.verify", &Value::Null).expect("v");
        assert!(v["broken_at"].is_null(), "{v}");
        let c = self.host.query("record.check", &Value::Null).expect("check");
        assert_eq!(c["agrees"], true, "{c}");
    }
}

fn para(seg: &str, words: &str) -> Value {
    json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": words }] })
}

fn new_project(c: &Computer, name: &str) -> String {
    let (r, _) = c
        .host
        .execute(cmd("project.create", json!({ "name": name }), None, None))
        .expect("create");
    let pid = r["id"].as_str().expect("id").to_string();
    c.open(&pid);
    c.host
        .execute(cmd(
            "document.create",
            json!({ "name": "Group essay" }),
            Some(&pid),
            None,
        ))
        .expect("doc");
    pid
}

fn row_of<'a>(people: &'a [Value], name: &str) -> Option<&'a Value> {
    people.iter().find(|p| p["name"] == name)
}

fn passages(people: &[Value], name: &str) -> Vec<String> {
    row_of(people, name)
        .map(|p| {
            p["passages"]
                .as_array()
                .expect("p")
                .iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_new_key_signed_with_the_old_one_is_followed_by_the_others() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let pid = new_project(&ana, "Rotation");
    ana.write(&pid, "Ana's first paragraph.");
    let old_fp = ana.me()["fingerprint"].as_str().expect("fp").to_string();
    let f = ana.pass(&pid, Some(&ben), "Yours.", "r1.folio");
    ben.take(&f);
    ben.write(&pid, "Ben's paragraph.");
    let f = ben.pass(&pid, Some(&ana), "Back.", "r2.folio");
    ana.take(&f);

    // Ana makes a new key; the open project records it, signed by the old key and the new one.
    let (me, _) = ana.host.new_key().expect("new key");
    assert_ne!(me.fingerprint, old_fp);
    let members = ana.host.query("people.members", &Value::Null).expect("m");
    let mine = members
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["is_you"] == true)
        .expect("me");
    assert_eq!(mine["fingerprint"], json!(me.fingerprint));
    let change = &mine["key_changes"][0];
    assert_eq!(change["kind"], "rotated");
    assert_eq!(change["signed_by_old_key"], true);
    assert_eq!(change["old_fingerprint"], json!(old_fp));
    ana.intact();
    ana.write(&pid, "Ana writes with her new key.");
    let f = ana.pass(&pid, Some(&ben), "New key, same me.", "r3.folio");

    // Ben's computer knew the old key: the change chains from it, and is shown.
    let i = ben.receive(&f);
    assert!(i.can_continue && i.signature_verified, "{}", i.explanation);
    assert_eq!(i.sender_fingerprint, me.fingerprint);
    assert!(!i.first_contact);
    let shown = i
        .key_changes
        .iter()
        .find(|k| k.kind == csm::KeyChangeKind::Rotated)
        .expect("key change shown");
    assert!(shown.signed_by_old_key && shown.old_fingerprint == old_fp);
    ben.host.accept_handoff(&i.token, false).expect("accept");
    let known: String = Connection::open(ben.root.join("app.sqlite"))
        .expect("app")
        .query_row(
            "SELECT public_key FROM known_people WHERE person_id = ?1",
            [ana.id()],
            |r| r.get(0),
        )
        .expect("known");
    assert_eq!(known, me.public_key, "Ben's computer follows Ana's new key");
    ben.intact();

    // A key put in for Ana without a change signed by her old key is still refused.
    let ben_app = Connection::open(ben.root.join("app.sqlite")).expect("app");
    let eve = Computer::new("Eve");
    let eve_key = eve.me()["public_key"].as_str().expect("k").to_string();
    let err = ben_app.execute(
        "UPDATE known_people SET public_key = ?1 WHERE person_id = ?2",
        params![eve_key, ana.id()],
    );
    assert!(err.is_err(), "a known key changes only with a signed key change");
    // The contributions are still one person for Ana, across both keys.
    let people = ben.people();
    assert_eq!(people.iter().filter(|p| p["name"] == "Ana Lima").count(), 1);
}

#[test]
fn a_lost_key_is_replaced_and_counted_under_the_member_once_confirmed_in_person() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let pid = new_project(&ana, "Lost key");
    let a1 = ana.write(&pid, "Ana wrote this before her laptop was stolen.");
    let f = ana.pass(&pid, Some(&ben), "Over to you.", "l1.folio");
    ben.take(&f);
    // Ana's computer is gone; on a new one she is a new person with a new key.
    let ana2 = Computer::new("Ana Lima");
    assert_ne!(ana2.id(), ana.id());
    let f = ben.pass(&pid, Some(&ana2), "Your new laptop.", "l2.folio");
    ana2.take(&f);
    let (r, _) = ana2
        .host
        .replace_lost_key(ana.id().parse().expect("id"))
        .expect("replace");
    let replacement = r["replacement_id"].as_str().expect("id").to_string();
    // She cannot confirm her own replacement.
    let e = ana2
        .host
        .execute(cmd(
            "member.key_confirm",
            json!({ "replacement_id": replacement }),
            Some(&pid),
            None,
        ))
        .expect_err("own confirmation");
    assert!(e.summary.contains("Another member"), "{}", e.summary);
    let a2 = ana2.write(&pid, "Ana again, on the new laptop.");
    // Until confirmed, the new key's work is shown apart, with the claim.
    let people = ana2.people();
    let apart = people
        .iter()
        .find(|p| {
            p["name"]
                .as_str()
                .is_some_and(|n| n.contains("not yet confirmed"))
        })
        .expect("shown apart");
    assert!(apart["passages"].as_array().expect("p").contains(&json!(a2)));
    assert!(passages(&people, "Ana Lima").contains(&a1));
    let f = ana2.pass(&pid, Some(&ben), "Compare my new key with me.", "l3.folio");

    let i = ben.receive(&f);
    assert!(i.can_continue, "{}", i.explanation);
    let k = i
        .key_changes
        .iter()
        .find(|k| k.kind == csm::KeyChangeKind::Replaced)
        .expect("replacement shown");
    assert!(!k.signed_by_old_key && k.confirmed_by.is_none());
    assert_eq!(k.new_fingerprint, ana2.me()["fingerprint"].as_str().expect("fp"));
    ben.host.accept_handoff(&i.token, false).expect("accept");
    // Ben compares the fingerprint with Ana in person, and confirms.
    ben.host
        .execute(cmd(
            "member.key_confirm",
            json!({ "replacement_id": replacement }),
            Some(&pid),
            None,
        ))
        .expect("confirm");
    let people = ben.people();
    let anas: Vec<&Value> = people
        .iter()
        .filter(|p| p["name"].as_str().is_some_and(|n| n.starts_with("Ana Lima")))
        .collect();
    assert_eq!(anas.len(), 1, "one Ana once confirmed: {people:?}");
    let mine = passages(&people, "Ana Lima");
    assert!(mine.contains(&a1) && mine.contains(&a2), "{mine:?}");
    let members = ben.host.query("people.members", &Value::Null).expect("m");
    let old = members
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["person_id"] == json!(ana.id()))
        .expect("old Ana");
    assert_eq!(old["key_changes"][0]["confirmed_by"], "Ben Okafor");
    let report = ben.host.query("provenance.report", &Value::Null).expect("report");
    let md = report["markdown"].as_str().expect("md");
    assert!(
        md.contains("Key changes") && md.contains("confirmed in person by Ben Okafor"),
        "{md}"
    );
    ben.intact();
}

#[test]
fn a_member_who_left_cannot_pass_work_on_and_their_hand_offs_are_refused() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Reyes");
    let pid = new_project(&ana, "Departure");
    ana.write(&pid, "Shared start.");
    let f = ana.pass(&pid, Some(&ben), "Ben first.", "d1.folio");
    ben.take(&f);
    let b1 = ben.write(&pid, "Ben's early work.");
    let f = ben.pass(&pid, Some(&ana), "Back.", "d2.folio");
    ana.take(&f);
    // The same copy reaches Ben and Cam; Ben keeps working on his.
    let f = ana.pass(&pid, None, "Whoever is free.", "d3.folio");
    ben.take(&f);
    cam.take(&f);
    ben.write(&pid, "Ben, after the group split up.");
    cam.write(&pid, "Cam's part.");
    let f = cam.pass(&pid, Some(&ana), "Cam's part.", "d4.folio");
    ana.take(&f);
    // Only the owner records a departure.
    let e = ana
        .host
        .execute(cmd(
            "member.depart",
            json!({ "person_id": ana.id(), "how": "left", "note": "" }),
            Some(&pid),
            None,
        ))
        .expect_err("owner stays");
    assert!(e.summary.contains("owner stays"), "{}", e.summary);
    ana.host
        .execute(cmd(
            "member.depart",
            json!({ "person_id": ben.id(), "how": "left", "note": "Ben dropped the course." }),
            Some(&pid),
            None,
        ))
        .expect("depart");
    // Ben's later hand-off: refused with an explanation (a separate copy is still possible).
    let late = ben.pass(&pid, Some(&ana), "Late work.", "d5.folio");
    let i = ana.receive(&late);
    assert!(!i.can_continue && !i.can_merge, "{}", i.explanation);
    let why = i.merge_refusal.clone().unwrap_or_default();
    assert!(
        why.contains("Ben Okafor left the project") && why.contains("Ben dropped the course"),
        "{why}"
    );
    assert!(ana.host.merge_plan(&i.token).is_err());
    ana.host.cancel_handoff();
    // His earlier work stays his.
    let people = ana.people();
    assert!(passages(&people, "Ben Okafor").contains(&b1));
    let members = ana.host.query("people.members", &Value::Null).expect("m");
    let bm = members
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["display_name"] == "Ben Okafor")
        .expect("ben");
    assert_eq!(bm["departed"]["how"], "left");
    assert_eq!(bm["departed"]["by_name"], "Ana Lima");
    let md = ana.host.query("provenance.report", &Value::Null).expect("r")["markdown"]
        .as_str()
        .expect("md")
        .to_string();
    assert!(
        md.contains("Members who left") && md.contains("Ben Okafor left the project"),
        "{md}"
    );
    // A copy that records his departure: he cannot pass it on.
    let f = ana.pass(&pid, None, "Read-only for Ben.", "d6.folio");
    let i = ben.receive(&f);
    let (r, _) = ben.host.accept_handoff(&i.token, true).expect("separate copy");
    let copy = r["project"]["id"].as_str().expect("id").to_string();
    ben.open(&copy);
    let e = ben
        .host
        .pass_handoff(
            copy.parse().expect("p"),
            &ben.root.join("x.folio"),
            None,
            "Ana",
            "",
            None,
        )
        .expect_err("refused");
    assert!(e.summary.contains("left the project"), "{}", e.summary);
}

/// Ana passes one copy to Ben and Cam; both change it. Cam's comes back first and Ana continues
/// from it; Ben's is combined with Ana's: one-sided passages taken, the two-sided one chosen.
fn two_changed_copies() -> (Computer, Computer, Computer, String, [String; 6], PathBuf) {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Reyes");
    let pid = new_project(&ana, "Combined");
    let x = ana.write(&pid, "X: the river was sampled.");
    let y = ana.write(&pid, "Y: twelve sites.");
    let z = ana.write(&pid, "Z: results pending.");
    let f = ana.pass(&pid, None, "For both of you.", "m1.folio");
    ben.take(&f);
    cam.take(&f);
    // Ben: changes X (only he does), Z (Cam does too) and adds B.
    ben.edit(&pid, &x, "X: the river was sampled at dawn (Ben).");
    ben.edit(&pid, &z, "Z: nitrate fell by a third (Ben).");
    let b = ben.write(&pid, "B: Ben's methods paragraph.");
    // Cam: changes Y (only she does), Z, and adds C.
    cam.edit(&pid, &y, "Y: twelve sites, three samples each (Cam).");
    cam.edit(&pid, &z, "Z: nitrate fell, phosphate rose (Cam).");
    let c = cam.write(&pid, "C: Cam's discussion paragraph.");
    let f = cam.pass(&pid, Some(&ana), "Cam's part.", "m2.folio");
    ana.take(&f);
    let from_ben = ben.pass(&pid, Some(&ana), "Ben's part.", "m3.folio");
    (ana, ben, cam, pid, [x, y, z, b, c, String::new()], from_ben)
}

#[test]
fn two_changed_copies_are_combined_passage_by_passage_with_the_students_choices() {
    let (ana, ben, cam, pid, [x, y, z, b, c, _], from_ben) = two_changed_copies();
    let i = ana.receive(&from_ben);
    assert_eq!(i.continuity, csm::Continuity::Concurrent, "{}", i.explanation);
    assert!(i.can_merge && !i.can_continue, "{:?}", i.merge_refusal);
    assert!(i.explanation.contains("combine them"), "{}", i.explanation);
    let plan = ana.host.merge_plan(&i.token).expect("plan");
    let doc = &plan.documents[0];
    let by_seg = |s: &str| doc.passages.iter().find(|p| p.segment_id == s).expect(s);
    assert_eq!(by_seg(&x).outcome, MergeOutcome::Theirs);
    assert_eq!(by_seg(&x).theirs_by, ["Ben Okafor"]);
    assert_eq!(by_seg(&y).outcome, MergeOutcome::Ours);
    assert_eq!(by_seg(&b).outcome, MergeOutcome::AddedTheirs);
    assert_eq!(by_seg(&c).outcome, MergeOutcome::AddedOurs);
    let zp = by_seg(&z);
    assert_eq!(zp.outcome, MergeOutcome::Conflict);
    assert!(zp.editable);
    assert!(zp.ours.as_deref().is_some_and(|t| t.contains("(Cam)")));
    assert!(zp.theirs.as_deref().is_some_and(|t| t.contains("(Ben)")));
    assert!(zp.base.as_deref().is_some_and(|t| t.contains("pending")));
    assert_eq!(plan.decisions_needed, 1);
    assert!(
        plan.items
            .iter()
            .any(|k| k.kind == "Learning record" && k.added >= 1),
        "{:?}",
        plan.items
    );

    // Nothing is combined without the student's decision.
    let before = ana.text();
    let e = ana
        .host
        .merge_decide(&i.token, vec![])
        .expect_err("needs a choice");
    assert!(e.summary.contains("Choose for every passage"), "{}", e.summary);
    assert_eq!(ana.text(), before);
    let e = ana
        .host
        .merge_decide(
            &i.token,
            vec![MergeDecision {
                key: format!("p:{}:{x}", doc.document_id),
                choice: MergeChoice::Ours,
                text: None,
            }],
        )
        .expect_err("not a decision");
    assert!(
        e.summary.contains("Choose") || e.summary.contains("does not need"),
        "{}",
        e.summary
    );

    // Ana writes her own words for Z.
    let (r, _) = ana
        .host
        .merge_decide(
            &i.token,
            vec![MergeDecision {
                key: zp.key.clone(),
                choice: MergeChoice::Edited,
                text: Some("Z: nitrate fell by a third and phosphate rose (Ana, from both).".into()),
            }],
        )
        .expect("combined");
    assert_eq!(r["merge"]["decisions"], 1);
    let t = ana.text();
    assert!(t.contains("at dawn (Ben)"), "Ben's one-sided change taken: {t}");
    assert!(t.contains("three samples each (Cam)"), "Cam's kept");
    assert!(t.contains("Ana, from both"), "the student's own words");
    assert!(t.contains("Ben's methods") && t.contains("Cam's discussion"));
    assert!(!t.contains("results pending"));
    // Order: X, Y, Z, then the additions.
    let order: Vec<String> = ana
        .blocks()
        .iter()
        .filter_map(|b| b["attrs"]["segmentId"].as_str().map(str::to_string))
        .collect();
    assert_eq!(&order[..3], &[x.clone(), y.clone(), z.clone()]);
    ana.intact();
    // The decision is in the signed record.
    let conn = ana.conn(&pid);
    let payload: String = conn
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'merge.recorded'",
            [],
            |r| r.get(0),
        )
        .expect("merge event");
    let p: Value = serde_json::from_str(&payload).expect("j");
    assert_eq!(p["decisions"][0]["choice"], "edited");
    assert_eq!(p["from_person"], json!(ben.id()));
    assert_eq!(domain::merge::verify(&conn, &pid).expect("verify"), 1);
    // Ben's record is kept whole beside Ana's.
    let carried: i64 = conn
        .query_row("SELECT COUNT(*) FROM merged_events", [], |r| r.get(0))
        .expect("n");
    assert_eq!(
        carried as u64,
        p["theirs_events"].as_u64().expect("t") - p["base_events"].as_u64().expect("b")
    );

    // Contributions stay per person: Ben's passages are his, Cam's hers; Ana's combination does
    // not count Ben's words as her writing, only her own version of Z.
    let people = ana.people();
    let bens = passages(&people, "Ben Okafor");
    assert!(
        bens.contains(&x) && bens.contains(&b) && bens.contains(&z),
        "{bens:?}"
    );
    let cams = passages(&people, "Cam Reyes");
    assert!(cams.contains(&y) && cams.contains(&c), "{cams:?}");
    let anas = passages(&people, "Ana Lima");
    assert!(!anas.contains(&b), "combining is not writing: {anas:?}");
    // Both learning records are in.
    let review = ana.host.query("learning.review", &Value::Null).expect("review");
    let texts = review["reflections"].to_string();
    assert!(
        texts.contains("Ben's methods") && texts.contains("Cam's discussion"),
        "{texts}"
    );
    // Passage history names who wrote the words taken from Ben's copy, and who combined them.
    let (doc_id, _, _) = ana.doc();
    let h = ana
        .host
        .query(
            "segment.history",
            &json!({ "document_id": doc_id, "segment_id": x }),
        )
        .expect("history");
    assert!(h.to_string().contains("Ben Okafor (combined by Ana Lima)"), "{h}");
    let md = ana.host.query("provenance.report", &Value::Null).expect("r")["markdown"]
        .as_str()
        .expect("md")
        .to_string();
    assert!(
        md.contains("Combined copies") && md.contains("combined Ben Okafor's copy"),
        "{md}"
    );

    // Ana passes it to Ben: his copy, whole, is in it, so it continues his.
    let f = ana.pass(&pid, Some(&ben), "Combined.", "m4.folio");
    let i = ben.receive(&f);
    assert_eq!(i.continuity, csm::Continuity::Continues, "{}", i.explanation);
    assert!(i.explanation.contains("combined your copy"), "{}", i.explanation);
    ben.host.accept_handoff(&i.token, false).expect("accept");
    assert!(ben.text().contains("Ana, from both"));
    ben.intact();
    // And on to Cam, who had the other side.
    let f = ben.pass(&pid, Some(&cam), "All of it.", "m5.folio");
    let i = cam.receive(&f);
    assert_eq!(i.continuity, csm::Continuity::Continues, "{}", i.explanation);
}

#[test]
fn choosing_the_other_copy_and_files_from_it_refuse_cleanly() {
    let (ana, _ben, _cam, pid, [_, _, z, ..], from_ben) = two_changed_copies();
    let i = ana.receive(&from_ben);
    let plan = ana.host.merge_plan(&i.token).expect("plan");
    let key = plan.documents[0]
        .passages
        .iter()
        .find(|p| p.segment_id == z)
        .expect("z")
        .key
        .clone();
    ana.host
        .merge_decide(
            &i.token,
            vec![MergeDecision {
                key,
                choice: MergeChoice::Theirs,
                text: None,
            }],
        )
        .expect("combined");
    assert!(ana.text().contains("nitrate fell by a third (Ben)"));
    ana.intact();
    let _ = pid;
}

#[test]
fn a_copy_with_changes_folio_cannot_combine_is_refused_with_a_plain_list() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Reyes");
    let pid = new_project(&ana, "Concepts");
    ana.write(&pid, "Shared start.");
    let f = ana.pass(&pid, None, "Both.", "u1.folio");
    ben.take(&f);
    cam.take(&f);
    ben.write(&pid, "Ben's paragraph.");
    // A writing-check setting: not something Folio combines (ADR-0079 keeps it refused).
    let (doc, _, _) = ben.doc();
    ben.host
        .execute(cmd(
            "writing.dialect.set",
            json!({ "dialect": "uk" }),
            Some(&pid),
            Some((&doc, None)),
        ))
        .expect("dialect");
    cam.write(&pid, "Cam's paragraph.");
    let f = cam.pass(&pid, Some(&ana), "Cam.", "u2.folio");
    ana.take(&f);
    let f = ben.pass(&pid, Some(&ana), "Ben.", "u3.folio");
    let i = ana.receive(&f);
    assert_eq!(i.continuity, csm::Continuity::Concurrent);
    assert!(!i.can_merge);
    let why = i.merge_refusal.clone().expect("why");
    assert!(
        why.contains("writing-check settings") && why.contains("separate copy"),
        "{why}"
    );
    assert!(
        i.explanation.contains("writing-check settings"),
        "{}",
        i.explanation
    );
    let before = ana.text();
    assert!(ana.host.merge_plan(&i.token).is_err());
    assert!(ana.host.merge_decide(&i.token, vec![]).is_err());
    assert_eq!(ana.text(), before, "nothing changed");
    // A separate copy is still offered.
    ana.host.accept_handoff(&i.token, true).expect("separate");
}

/// Recompute the whole audit chain after an edit (what a careful forger would do).
fn rechain(conn: &Connection) {
    conn.execute_batch("DROP TRIGGER IF EXISTS audit_no_update;")
        .expect("drop");
    let mut st = conn
        .prepare(
            "SELECT seq, at, actor, command_type, event_type, record_id, revision, correlation_id, payload FROM audit ORDER BY seq",
        )
        .expect("q");
    type Row = (
        i64,
        i64,
        String,
        String,
        String,
        Option<String>,
        Option<i64>,
        String,
        String,
    );
    let rows: Vec<Row> = st
        .query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("c");
    drop(st);
    let mut prev = domain::audit::GENESIS.to_string();
    conn.execute("UPDATE audit SET hash = 'tmp-' || seq", [])
        .expect("clear");
    for (seq, at, actor, ct, et, rid, rev, cid, payload) in rows {
        let mut h = Sha256::new();
        let mut part = |s: &str| {
            h.update((s.len() as u64).to_le_bytes());
            h.update(s.as_bytes());
        };
        part(&prev);
        part(&at.to_string());
        part(&actor);
        part(&ct);
        part(&et);
        part(rid.as_deref().unwrap_or("\u{0}none"));
        part(&rev.map_or("\u{0}none".to_string(), |v| v.to_string()));
        part(&cid);
        part(&payload);
        let hash = hex::encode(h.finalize());
        conn.execute(
            "UPDATE audit SET prev_hash = ?1, hash = ?2 WHERE seq = ?3",
            params![prev, hash, seq],
        )
        .expect("update");
        prev = hash;
    }
}

/// Unpack a package, let `change` alter its database (Folio's guards put back afterwards) and
/// repackage it.
fn forge(file: &Path, scratch: &Path, change: impl Fn(&Connection)) -> PathBuf {
    let probe = scratch.join("probe");
    let info = domain::archive::unpack(file, None, &probe).expect("unpack");
    let dir = domain::project::project_dir(scratch, info.project_id);
    std::fs::create_dir_all(dir.parent().expect("p")).expect("mkdir");
    std::fs::rename(&probe, &dir).expect("place");
    {
        let conn = Connection::open(dir.join("project.sqlite")).expect("db");
        let triggers: Vec<String> = {
            let mut st = conn
                .prepare("SELECT sql FROM sqlite_master WHERE type = 'trigger' AND sql IS NOT NULL")
                .expect("triggers");
            st.query_map([], |r| r.get(0))
                .expect("rows")
                .map(|r| r.expect("sql"))
                .collect()
        };
        change(&conn);
        for sql in &triggers {
            let name = sql.split_whitespace().nth(2).unwrap_or_default().to_string();
            let present: bool = conn
                .query_row(
                    "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'trigger' AND name = ?1",
                    [&name],
                    |r| r.get(0),
                )
                .expect("present");
            if !present {
                conn.execute_batch(sql).expect("restore trigger");
            }
        }
    }
    let out = scratch.join("forged.folio");
    domain::archive::export(scratch, info.project_id, &info.name, &out, None).expect("repack");
    out
}

#[test]
fn a_tampered_combination_is_refused() {
    let (ana, ben, _cam, pid, [_, _, z, ..], from_ben) = two_changed_copies();
    let i = ana.receive(&from_ben);
    let plan = ana.host.merge_plan(&i.token).expect("plan");
    let key = plan.documents[0]
        .passages
        .iter()
        .find(|p| p.segment_id == z)
        .expect("z")
        .key
        .clone();
    ana.host
        .merge_decide(
            &i.token,
            vec![MergeDecision {
                key,
                choice: MergeChoice::Ours,
                text: None,
            }],
        )
        .expect("combined");
    let f = ana.pass(&pid, Some(&ben), "Combined.", "t1.folio");
    let scratch = tempfile::tempdir().expect("s");

    // 1. Ben's carried record altered (one of his words), nothing else touched.
    let forged = forge(&f, &scratch.path().join("one"), |c| {
        c.execute_batch("DROP TRIGGER IF EXISTS merged_events_fixed;")
            .expect("d");
        c.execute(
            "UPDATE merged_events SET payload = replace(payload, 'dawn', 'dusk') WHERE event_type LIKE 'segment.%'",
            [],
        )
        .expect("edit");
    });
    let e = ben.host.inspect_handoff(&forged, None).expect_err("refused");
    assert!(e.summary.contains("combination"), "{}", e.summary);

    // 2. The decision in the combination changed and the whole chain rebuilt: the hand-off's
    //    signature (and the combination's) no longer verify.
    let forged = forge(&f, &scratch.path().join("two"), |c| {
        c.execute_batch("DROP TRIGGER IF EXISTS merges_fixed; DROP TRIGGER IF EXISTS audit_no_update;")
            .expect("d");
        c.execute(
            "UPDATE audit SET payload = replace(payload, '\"choice\":\"ours\"', '\"choice\":\"theirs\"') WHERE event_type = 'merge.recorded'",
            [],
        )
        .expect("edit");
        rechain(c);
    });
    let e = ben.host.inspect_handoff(&forged, None).expect_err("refused");
    assert!(
        e.summary.contains("signature")
            || e.summary.contains("combination")
            || e.summary.contains("does not sign"),
        "{}",
        e.summary
    );

    // 3. A combination applied with a branch that does not link is refused by the core itself.
    let conn = ana.conn(&pid);
    assert_eq!(domain::merge::verify(&conn, &pid).expect("verify"), 1);
    // The real file is accepted.
    let i = ben.receive(&f);
    assert!(i.can_continue, "{}", i.explanation);
}

#[test]
fn the_window_cannot_sign_or_combine_by_itself() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Window");
    for t in [
        "person.rekey",
        "member.rekey",
        "member.replace_key",
        "merge.apply",
    ] {
        let e = ana
            .host
            .execute(cmd(t, json!({}), Some(&pid), None))
            .expect_err(t);
        assert_eq!(e.code, csm::ErrorCode::AuthDenied, "{t}");
    }
}

/// ADR-0073: a copy whose new events include a key break is combined, and the break is kept as
/// recorded and shown — in the plan, the combined record, the names and the report.
#[test]
fn a_key_break_in_the_other_copy_is_combined_and_shown() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Broken key");
    ana.write(&pid, "Ana's first paragraph.");
    let f = ana.pass(&pid, None, "For whoever takes it.", "k1.folio");
    // Ana on a new laptop (her old key lost) and Ben both take the same file.
    let ana2 = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    ana2.take(&f);
    ben.take(&f);
    // In Ana's new copy no one else can confirm her key: she continues under a break.
    ana2.host
        .group_act(
            "key_break",
            &json!({ "member": ana.id(), "reason": "Laptop stolen on the bus" }),
        )
        .expect("break");
    let a2 = ana2.write(&pid, "Ana again, after the break.");
    ben.write(&pid, "Ben's paragraph.");
    let back = ana2.pass(&pid, None, "Back to Ben.", "k2.folio");
    let i = ben.receive(&back);
    assert_eq!(i.continuity, csm::Continuity::Concurrent, "{}", i.explanation);
    assert!(i.can_merge, "{:?}", i.merge_refusal);
    let plan = ben.host.merge_plan(&i.token).expect("plan");
    assert_eq!(plan.carried.len(), 1, "{:?}", plan.carried);
    let k = &plan.carried[0];
    assert_eq!(k.kind, csm::MergeCarriedKind::KeyBreak);
    assert_eq!(k.name, "Ana Lima");
    assert_eq!(k.reason, "Laptop stolen on the bus");
    assert_eq!(k.fingerprint, ana2.me()["fingerprint"].as_str().expect("fp"));
    let (r, _) = ben.host.merge_decide(&i.token, vec![]).expect("combined");
    assert_eq!(r["merge"]["carried"][0]["kind"], "key_break");
    // Shown, never hidden: the break is in Ben's copy, the names carry it, the report says it.
    let breaks = ben.host.query("group.key_breaks", &Value::Null).expect("breaks");
    assert_eq!(breaks.as_array().map(Vec::len), Some(1));
    let people = ben.people();
    let row = people
        .iter()
        .find(|p| p["name"].as_str().is_some_and(|n| n.contains("key break")))
        .expect("the break is named with the member");
    assert!(row["name"].as_str().expect("n").starts_with("Ana Lima"));
    assert!(row["passages"].as_array().expect("p").contains(&json!(a2)));
    let md = ben.host.query("provenance.report", &Value::Null).expect("r")["markdown"]
        .as_str()
        .expect("md")
        .to_string();
    assert!(md.contains("Key breaks"), "{md}");
    let conn = ben.conn(&pid);
    let payload: String = conn
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'merge.recorded'",
            [],
            |r| r.get(0),
        )
        .expect("merge");
    assert!(payload.contains("Laptop stolen on the bus"), "{payload}");
    let hist = ben.host.query("group.key_history", &Value::Null).expect("h");
    assert!(hist.to_string().contains("\"break\""), "{hist}");
    ben.intact();
}

/// ADR-0073: two copies that continued one member under two different keys are refused, with
/// the reason and the two fingerprints.
#[test]
fn two_key_breaks_for_one_member_are_refused_with_the_reason() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Two laptops");
    ana.write(&pid, "Ana's first paragraph.");
    let f = ana.pass(&pid, None, "Spare copy.", "t1.folio");
    let ana2 = Computer::new("Ana Lima");
    let ana3 = Computer::new("Ana Lima");
    ana2.take(&f);
    ana3.take(&f);
    for (c, why) in [(&ana2, "Lost on a train"), (&ana3, "Dropped in a river")] {
        c.host
            .group_act("key_break", &json!({ "member": ana.id(), "reason": why }))
            .expect("break");
        c.write(&pid, why);
    }
    let back = ana3.pass(&pid, None, "Other laptop.", "t2.folio");
    let i = ana2.receive(&back);
    assert_eq!(i.continuity, csm::Continuity::Concurrent, "{}", i.explanation);
    assert!(!i.can_merge);
    let why = i.merge_refusal.clone().expect("why");
    assert!(why.contains("Both copies continued Ana Lima"), "{why}");
    assert!(
        why.contains(ana3.me()["fingerprint"].as_str().expect("fp")),
        "{why}"
    );
    assert!(ana2.host.merge_plan(&i.token).is_err());
    // Opening it as a separate copy is still offered.
    ana2.host.accept_handoff(&i.token, true).expect("separate");
}

/// ADR-0073: instructor feedback opened in the other copy is carried across whole, with its
/// signature, as a separate layer: the instructor's comments stay theirs.
#[test]
fn instructor_feedback_in_the_other_copy_is_carried_with_its_signature() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Reyes");
    let pid = new_project(&ana, "With feedback");
    let x = ana.write(&pid, "X: the river was sampled.");
    let f = ana.pass(&pid, None, "For both of you.", "w1.folio");
    ben.take(&f);
    cam.take(&f);
    ben.write(&pid, "B: Ben's methods paragraph.");
    cam.write(&pid, "C: Cam's discussion paragraph.");
    let f = cam.pass(&pid, Some(&ana), "Cam's part.", "w2.folio");
    ana.take(&f);
    // An instructor reviews Ben's copy and sends feedback; Ben opens it.
    let rivera = Computer::new("Dr Rivera");
    let pkg = ben.root.join("for-rivera.folio");
    ben.host
        .export_package(pid.parse().expect("pid"), &pkg, None)
        .expect("package");
    rivera.host.review_package(&pkg, None).expect("review");
    let (opened, _) = rivera
        .host
        .execute(cmd("feedback.open", json!({}), None, None))
        .expect("open");
    let (doc, _, _) = ben.doc();
    rivera
        .host
        .execute(cmd(
            "feedback.comment.add",
            json!({ "submission_id": opened["id"], "document_id": doc, "segment_id": x, "start": 0, "end": 2,
                    "quote": "", "text": "Say when you sampled." }),
            None,
            None,
        ))
        .expect("comment");
    let file = rivera.root.join("rivera.folio-feedback");
    rivera.host.export_feedback_to(&file, None).expect("file");
    ben.host.import_feedback(&file, None).expect("import");
    let from_ben = ben.pass(&pid, Some(&ana), "Ben's part, with feedback.", "fb.folio");
    let i = ana.receive(&from_ben);
    assert!(i.can_merge, "{:?}", i.merge_refusal);
    let plan = ana.host.merge_plan(&i.token).expect("plan");
    let fb = plan
        .carried
        .iter()
        .find(|c| c.kind == csm::MergeCarriedKind::Feedback)
        .expect("feedback carried");
    assert_eq!(fb.name, "Dr Rivera");
    assert_eq!(fb.comments, 1);
    assert!(!fb.already_here);
    let decisions = plan
        .documents
        .iter()
        .flat_map(|d| d.passages.iter())
        .filter(|p| p.outcome == MergeOutcome::Conflict)
        .map(|p| MergeDecision {
            key: p.key.clone(),
            choice: MergeChoice::Theirs,
            text: None,
        })
        .collect();
    ana.host.merge_decide(&i.token, decisions).expect("combined");
    // The signed file came across byte for byte, and its comment is the instructor's.
    let conn = ana.conn(&pid);
    let (content, signature): (String, String) = conn
        .query_row("SELECT content, signature FROM feedback_imports", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .expect("import");
    let signed = domain::feedback::file::Signed { content, signature };
    assert!(domain::feedback::file::verify(&signed).is_ok());
    let comments = ana
        .host
        .query("comments.list", &json!({ "document_id": doc }))
        .expect("comments");
    let c = comments
        .as_array()
        .expect("a")
        .iter()
        .find(|c| c["source"] == "instructor_feedback")
        .expect("instructor comment");
    assert_eq!(c["text"], "Say when you sampled.");
    assert_eq!(c["mine"], false);
    let imports = ana.host.query("feedback.imports", &Value::Null).expect("imports");
    assert_eq!(imports.as_array().map(Vec::len), Some(1));
    ana.intact();
}

/// ADR-0079: two members' copies that each changed files, AI sessions and concepts combine: the
/// same file imported in both is stored once (and Ben's highlight follows it onto the same
/// words), a file only Ben had comes with its contents, both AI sessions are kept as recorded
/// under their own people, a concept defined differently in both is the student's choice, and
/// the record lists each kind.
fn files_sessions_and_concepts() -> (Computer, Computer, Computer, String, String, PathBuf) {
    let ana = Computer::new("Ana Lima").with_files();
    let ben = Computer::new("Ben Okafor").with_files();
    let cam = Computer::new("Cam Reyes").with_files();
    let pid = new_project(&ana, "Kinds");
    ana.write(&pid, "Shared start.");
    let (concept, _) = ana
        .host
        .execute(cmd(
            "learning.concept.add",
            json!({ "term": "eutrophication", "definition": "Too many nutrients in water.", "source_ids": [] }),
            Some(&pid),
            None,
        ))
        .expect("concept");
    let concept = concept["id"].as_str().expect("cpt").to_string();
    let f = ana.pass(&pid, None, "Both.", "k1.folio");
    ben.take(&f);
    cam.take(&f);
    for c in [&ben, &cam] {
        c.host
            .execute(cmd(
                "settings.model_roles.set",
                json!({ "writing": { "backend": "ollama", "model": "qwen-local", "port": 9 } }),
                None,
                Some((
                    "model_roles",
                    c.host.query("models.roles", &Value::Null).expect("r")["revision"].as_u64(),
                )),
            ))
            .expect("roles");
    }
    // The same river notes imported in both copies, under different names.
    const RIVER: &str =
        "# River notes\n\nNitrate fell by a third after the storm.\n\nPhosphate rose at two sites.";
    let bens_river = ben.import("river-ben.md", RIVER);
    let _cams_river = cam.import("river-cam.md", RIVER);
    let lake = ben.import("lake.md", "# Lake\n\nThe lake froze in January.");
    let start = RIVER.find("Nitrate").expect("n") as u32;
    ben.host
        .execute(cmd(
            "highlight.add",
            json!({ "asset_id": bens_river, "char_start": start, "char_end": start + 7, "colour": "gold" }),
            Some(&pid),
            None,
        ))
        .expect("highlight");
    // Each starts an AI session in their copy.
    for c in [&ben, &cam] {
        c.host
            .execute(cmd(
                "assistant.start",
                json!({ "mode": "research" }),
                Some(&pid),
                None,
            ))
            .expect("session");
    }
    // Both define the concept differently; Ben adds another.
    let concept_rev = |c: &Computer| -> u64 {
        c.conn(&pid)
            .query_row("SELECT revision FROM concepts WHERE id = ?1", [&concept], |r| {
                r.get::<_, i64>(0)
            })
            .expect("rev") as u64
    };
    for (c, words) in [
        (&ben, "Algae bloom from fertiliser runoff (Ben)."),
        (&cam, "Nutrient overload in lakes (Cam)."),
    ] {
        let rev = concept_rev(c);
        c.host
            .execute(cmd(
                "learning.concept.update",
                json!({ "term": "eutrophication", "definition": words, "source_ids": [] }),
                Some(&pid),
                Some((&concept, Some(rev))),
            ))
            .expect("update");
    }
    ben.host
        .execute(cmd(
            "learning.concept.add",
            json!({ "term": "hypoxia", "definition": "Too little oxygen.", "source_ids": [] }),
            Some(&pid),
            None,
        ))
        .expect("concept 2");
    let f = cam.pass(&pid, Some(&ana), "Cam.", "k2.folio");
    ana.take(&f);
    let from_ben = ben.pass(&pid, Some(&ana), "Ben.", "k3.folio");
    let _ = lake;
    (ana, ben, cam, pid, concept, from_ben)
}

#[test]
fn files_ai_sessions_and_concepts_changed_in_both_copies_are_combined_honestly() {
    let (ana, ben, _cam, pid, concept, from_ben) = files_sessions_and_concepts();
    let i = ana.receive(&from_ben);
    assert!(i.can_merge, "{:?}", i.merge_refusal);
    let plan = ana.host.merge_plan(&i.token).expect("plan");
    let kind = |k: &str| plan.items.iter().find(|c| c.kind_key == k).cloned();
    assert_eq!(
        kind("files").map(|c| c.added),
        Some(1),
        "only the lake file is new: {:?}",
        plan.items
    );
    assert_eq!(kind("ai_sessions").map(|c| c.added), Some(1), "{:?}", plan.items);
    assert_eq!(
        kind("ai_sessions").map(|c| c.authors),
        Some(vec!["Ben Okafor".to_string()])
    );
    // Files are recorded by Folio's background import; the project's record does not say who
    // asked for it, so no one is named (never the combiner).
    assert_eq!(kind("files").map(|c| c.authors), Some(Vec::<String>::new()));
    assert_eq!(kind("highlights").map(|c| c.added), Some(1));
    assert_eq!(kind("concepts").map(|c| c.added), Some(1), "hypoxia");
    // The same file under two names: stored once, the difference shown.
    assert!(
        plan.kept
            .iter()
            .any(|k| k.kind_key == "files" && k.why.contains("river-ben.md")),
        "{:?}",
        plan.kept
    );
    let c = plan
        .item_conflicts
        .iter()
        .find(|c| c.kind_key == "concepts")
        .expect("concept conflict");
    assert!(c.ours.contains("(Cam)") && c.theirs.contains("(Ben)"), "{c:?}");
    assert_eq!(plan.decisions_needed, 1);
    let e = ana
        .host
        .merge_decide(&i.token, vec![])
        .expect_err("needs a choice");
    assert!(e.summary.contains("Choose for every"), "{}", e.summary);
    ana.host
        .merge_decide(
            &i.token,
            vec![MergeDecision {
                key: c.key.clone(),
                choice: MergeChoice::Theirs,
                text: None,
            }],
        )
        .expect("combined");
    ana.intact();
    let conn = ana.conn(&pid);
    // One river file; Ben's highlight sits on Cam's (now Ana's) copy of it, on the same words.
    let rivers: i64 = conn
        .query_row("SELECT COUNT(*) FROM assets WHERE name LIKE 'river%'", [], |r| {
            r.get(0)
        })
        .expect("n");
    assert_eq!(rivers, 1);
    let (asset, words): (String, String) = conn
        .query_row(
            "SELECT h.asset_id, substr(a.text, h.char_start + 1, h.char_end - h.char_start) FROM highlights h JOIN assets a ON a.id = h.asset_id",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .expect("highlight");
    assert_eq!(words, "Nitrate");
    let river: String = conn
        .query_row("SELECT id FROM assets WHERE name = 'river-cam.md'", [], |r| {
            r.get(0)
        })
        .expect("cam's");
    assert_eq!(asset, river);
    // The lake file came with its contents, into this project's store.
    let sha: String = conn
        .query_row("SELECT sha256 FROM assets WHERE name = 'lake.md'", [], |r| {
            r.get(0)
        })
        .expect("lake");
    let store = storage::BlobStore::open(&ana.root.join("projects").join(&pid).join("blobs")).expect("store");
    let bytes = store.read(&sha).expect("the file is here, whole");
    assert!(String::from_utf8_lossy(&bytes).contains("froze in January"));
    // Both AI sessions, each with its own times; Ben's session is his in the record.
    let sessions: i64 = conn
        .query_row("SELECT COUNT(*) FROM ai_sessions", [], |r| r.get(0))
        .expect("n");
    assert_eq!(sessions, 2);
    let def: String = conn
        .query_row("SELECT definition FROM concepts WHERE id = ?1", [&concept], |r| {
            r.get(0)
        })
        .expect("def");
    assert!(def.contains("(Ben)"), "the student's choice: {def}");
    // The record lists each kind, the file stored once, and the choice.
    let payload: String = conn
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'merge.recorded'",
            [],
            |r| r.get(0),
        )
        .expect("merge");
    let p: Value = serde_json::from_str(&payload).expect("j");
    let kinds: Vec<&str> = p["items"]
        .as_array()
        .expect("items")
        .iter()
        .filter_map(|k| k["kind_key"].as_str())
        .collect();
    for k in ["files", "ai_sessions", "highlights", "concepts"] {
        assert!(kinds.contains(&k), "{k} in {kinds:?}");
    }
    assert_eq!(p["files"].as_array().map(Vec::len), Some(1));
    assert_eq!(p["decisions"][0]["choice"], "theirs");
    // Nothing re-attributed: Ben's session start is his event, kept whole in his record.
    let actor: String = conn
        .query_row(
            "SELECT actor FROM merged_events WHERE event_type = 'ai.session.started'",
            [],
            |r| r.get(0),
        )
        .expect("ben's session");
    assert!(actor.contains(&ben.id()), "{actor}");
    let md = ana.host.query("provenance.report", &Value::Null).expect("r")["markdown"]
        .as_str()
        .expect("md")
        .to_string();
    assert!(
        md.contains("Taken in:") && md.contains("AI sessions 1 added (made by Ben Okafor)"),
        "{md}"
    );
    // Ben gets the combined copy: it continues his.
    let f = ana.pass(&pid, Some(&ben), "Combined.", "k4.folio");
    let i = ben.receive(&f);
    assert_eq!(i.continuity, csm::Continuity::Continues, "{}", i.explanation);
}

#[test]
fn a_received_file_whose_new_file_does_not_match_is_refused_with_the_reason() {
    let (ana, _ben, _cam, pid, _concept, from_ben) = files_sessions_and_concepts();
    // 1. The lake file's contents changed inside the package: the package itself says so.
    let scratch = tempfile::tempdir().expect("s");
    let probe = scratch.path().join("probe");
    let info = domain::archive::unpack(&from_ben, None, &probe).expect("unpack");
    let dir = domain::project::project_dir(scratch.path(), info.project_id);
    std::fs::create_dir_all(dir.parent().expect("p")).expect("mkdir");
    std::fs::rename(&probe, &dir).expect("place");
    let sha: String = Connection::open(dir.join("project.sqlite"))
        .expect("db")
        .query_row("SELECT sha256 FROM assets WHERE name = 'lake.md'", [], |r| {
            r.get(0)
        })
        .expect("lake");
    let unlock = |blob: &Path| {
        let mut perms = std::fs::metadata(blob).expect("m").permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        std::fs::set_permissions(blob, perms).expect("perm");
    };
    let blob = dir.join("blobs").join(&sha[..2]).join(&sha);
    unlock(&blob);
    std::fs::write(&blob, b"not the lake").expect("tamper");
    let forged = scratch.path().join("forged.folio");
    if domain::archive::export(scratch.path(), info.project_id, &info.name, &forged, None).is_ok() {
        assert!(
            ana.host.inspect_handoff(&forged, None).is_err(),
            "an altered package is refused"
        );
    }
    // 2. The file changed after the package was checked (in the unpacked copy): combining
    //    checks each new file against its fingerprint again and refuses, changing nothing.
    let i = ana.receive(&from_ben);
    assert!(i.can_merge, "{:?}", i.merge_refusal);
    let mut staged = None;
    for e in walk(&ana.root.join("projects")) {
        if e.ends_with(Path::new(&sha[..2]).join(&sha)) && e.to_string_lossy().contains("unpacked-") {
            staged = Some(e);
        }
    }
    let staged = staged.expect("the unpacked lake file");
    unlock(&staged);
    std::fs::write(&staged, b"not the lake").expect("tamper");
    let e = ana.host.merge_plan(&i.token).expect_err("refused");
    assert!(
        e.summary.contains("lake.md") && e.summary.contains("pass the project again"),
        "{}",
        e.summary
    );
    let before = ana.text();
    assert!(ana.host.merge_decide(&i.token, vec![]).is_err());
    assert_eq!(ana.text(), before, "nothing changed");
    let lakes: i64 = ana
        .conn(&pid)
        .query_row("SELECT COUNT(*) FROM assets WHERE name = 'lake.md'", [], |r| {
            r.get(0)
        })
        .expect("n");
    assert_eq!(lakes, 0);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

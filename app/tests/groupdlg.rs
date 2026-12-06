//! The Group dialog's rules (ADR-0069), through the shell's host with separate data folders
//! standing for separate computers: an instructor added by the owner with their key card reviews,
//! comments and confirms keys but is not an author and cannot pass the project on; a lost key is
//! confirmed by the instructor with a signed confirmation carried as text (also from review
//! mode); with no one to confirm, the student continues under a new key and the break is recorded
//! and shown in contributions, reports and the replay; refused attempts are kept on this computer
//! with a next step; and the replay and passage story are read from a crafted history.

use std::path::{Path, PathBuf};

use csm::{kinds, Id};
use folio_app::host::{CoreHost, DataDirs};
use rusqlite::Connection;
use serde_json::{json, Value};

fn cmd(t: &str, payload: Value, project: Option<&str>, target: Option<(&str, Option<u64>)>) -> Value {
    json!({
        "contract_version": "1.0",
        "command_id": Id::<kinds::Command>::new().to_string(),
        "command_type": t,
        "project_id": project,
        "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
        "idempotency_key": null,
        "correlation_id": "groupdlg",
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
    fn me(&self) -> Value {
        self.host.query("people.me", &Value::Null).expect("me")
    }
    fn id(&self) -> String {
        self.me()["id"].as_str().expect("id").to_string()
    }
    fn q(&self, name: &str, args: Value) -> Value {
        self.host.query(name, &args).expect(name)
    }
    fn doc(&self) -> (String, u64, Value) {
        let docs = self.q("documents.list", Value::Null);
        let id = docs[0]["id"].as_str().expect("doc").to_string();
        let d = self.q("document.get", json!({ "document_id": id }));
        (
            id,
            d["summary"]["revision"].as_u64().expect("rev"),
            d["body"].clone(),
        )
    }
    fn save(&self, pid: &str, content: Vec<Value>) -> u64 {
        let (doc, rev, _) = self.doc();
        let (r, _) = self
            .host
            .execute(cmd(
                "document.save",
                json!({ "body": { "type": "doc", "content": content }, "origins": [] }),
                Some(pid),
                Some((&doc, Some(rev))),
            ))
            .expect("save");
        r["summary"]["revision"].as_u64().expect("rev")
    }
    fn blocks(&self) -> Vec<Value> {
        self.doc().2["content"].as_array().cloned().unwrap_or_default()
    }
    fn write(&self, pid: &str, words: &str) -> String {
        let seg = Id::<kinds::Segment>::new().to_string();
        let mut content = self.blocks();
        content.push(para(&seg, words));
        self.save(pid, content);
        seg
    }
    fn pass(
        &self,
        pid: &str,
        to: Option<&Computer>,
        to_name: &str,
        file: &str,
    ) -> Result<PathBuf, csm::ErrorEnvelope> {
        let out = self.root.join("outbox").join(file);
        std::fs::create_dir_all(out.parent().expect("p")).expect("mkdir");
        let members = self.q("people.members", Value::Null);
        let known = to.map(Computer::id).filter(|p| {
            members
                .as_array()
                .is_some_and(|ms| ms.iter().any(|m| m["person_id"] == json!(p)))
        });
        self.host
            .pass_handoff(
                pid.parse().expect("pid"),
                &out,
                known.map(|k| k.parse().expect("person")),
                to_name,
                "Over to you.",
                None,
            )
            .map(|_| out)
    }
    fn take(&self, file: &Path) {
        let i = self.host.inspect_handoff(file, None).expect("inspect");
        assert!(i.can_continue, "{}", i.explanation);
        self.host.accept_handoff(&i.token, false).expect("accept");
    }
    fn people(&self) -> Vec<Value> {
        self.q("people.contributions", Value::Null)
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    fn problems(&self) -> Vec<Value> {
        self.q("group.problems", json!({ "all": true }))
            .as_array()
            .cloned()
            .unwrap_or_default()
    }
    fn conn(&self, pid: &str) -> Connection {
        Connection::open(self.root.join("projects").join(pid).join("project.sqlite")).expect("db")
    }
    fn intact(&self) {
        let v = self.q("record.verify", Value::Null);
        assert!(v["broken_at"].is_null(), "{v}");
        let c = self.q("record.check", Value::Null);
        assert_eq!(c["agrees"], true, "{c}");
    }
    fn act(&self, action: &str, args: Value) -> Result<Value, csm::ErrorEnvelope> {
        self.host.group_act(action, &args).map(|(v, _)| v)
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
    c.host
        .execute(cmd("project.open", json!({}), None, Some((&pid, None))))
        .expect("open");
    c.host
        .execute(cmd(
            "document.create",
            json!({ "name": "Essay" }),
            Some(&pid),
            None,
        ))
        .expect("doc");
    pid
}

fn add_instructor(owner: &Computer, teacher: &Computer) {
    let card = teacher.q("people.key_card", Value::Null)["card"]
        .as_str()
        .expect("card")
        .to_string();
    assert!(card.starts_with("folio-key/1:"));
    owner
        .act("add_instructor", json!({ "card": card }))
        .expect("add instructor");
}

fn report_text(conn: &Connection) -> String {
    format!(
        "{:?}",
        domain::people::report_blocks(conn, false).expect("report")
    )
}

#[test]
fn an_instructor_reviews_and_confirms_but_is_not_an_author_and_cannot_pass_it_on() {
    let ana = Computer::new("Ana Lima");
    let reyes = Computer::new("Dr Rosa Reyes");
    let pid = new_project(&ana, "Instructed");
    let seg = ana.write(&pid, "Ana's paragraph about rivers.");

    // The window cannot add an instructor by itself (a role change is host-only).
    let e = ana
        .host
        .execute(cmd(
            "member.add_instructor",
            json!({ "person_id": reyes.id(), "public_key": reyes.me()["public_key"], "display_name": "Dr Rosa Reyes" }),
            Some(&pid),
            None,
        ))
        .expect_err("window");
    assert_eq!(e.code, csm::ErrorCode::AuthDenied);
    // A broken card is refused in words.
    let e = ana
        .act("add_instructor", json!({ "card": "folio-key/1:nonsense" }))
        .expect_err("card");
    assert!(e.summary.contains("key card"), "{}", e.summary);
    add_instructor(&ana, &reyes);
    let members = ana.q("people.members", Value::Null);
    let teacher = members
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["person_id"] == json!(reyes.id()))
        .expect("instructor listed");
    assert_eq!(teacher["role"], "instructor");
    assert_eq!(teacher["fingerprint"], reyes.me()["fingerprint"]);
    // Adding again is refused.
    let card = reyes.q("people.key_card", Value::Null)["card"]
        .as_str()
        .expect("c")
        .to_string();
    assert!(ana.act("add_instructor", json!({ "card": card })).is_err());
    // Key history shows the key the owner recorded, recorded by Ana.
    let hist = ana.q("group.key_history", Value::Null);
    let h = hist
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["person_id"] == json!(reyes.id()))
        .expect("history");
    assert_eq!(h["events"][0]["kind"], "instructor_added");
    assert_eq!(h["events"][0]["recorded_by"], "Ana Lima");
    assert_eq!(h["verified"], true);

    // Ana passes it to the instructor, who reviews and comments in their copy.
    let f = ana
        .pass(&pid, Some(&reyes), "Dr Rosa Reyes", "to-reyes.folio")
        .expect("pass");
    reyes.take(&f);
    let (doc, rev, _) = reyes.doc();
    reyes
        .host
        .execute(cmd(
            "comment.add",
            json!({ "document_id": doc, "revision": rev, "segment_id": seg, "start": 0, "end": 5, "text": "Which river?" }),
            Some(&pid),
            None,
        ))
        .expect("an instructor comments");
    // Not an author: nothing of theirs is counted.
    let people = reyes.people();
    assert!(
        people
            .iter()
            .all(|p| !p["name"].as_str().unwrap_or("").contains("Reyes")),
        "{people:?}"
    );
    assert!(people.iter().any(|p| p["name"] == "Ana Lima"));
    // And cannot pass it on: refused with the reason, kept with a next step.
    let e = reyes
        .pass(&pid, Some(&ana), "Ana Lima", "back.folio")
        .expect_err("instructor pass");
    assert!(e.summary.contains("instructor"), "{}", e.summary);
    let p = reyes.problems();
    let refused = p.iter().find(|x| x["kind"] == "pass").expect("kept");
    assert_eq!(refused["next_step"], "ask_student");
    assert_eq!(refused["project_id"], json!(pid));
    assert!(refused["resolved_at"].is_null());
    // The student (here: the instructor) may mark it dealt with; it stays listed.
    reyes
        .host
        .execute(cmd(
            "group.problem.resolve",
            json!({ "problem_id": refused["id"] }),
            None,
            None,
        ))
        .expect("resolve");
    assert!(reyes.problems()[0]["resolved_at"].is_number());
    // The problem is in the app database, not the project's record.
    let in_record: i64 = reyes
        .conn(&pid)
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type LIKE 'group.problem%'",
            [],
            |r| r.get(0),
        )
        .expect("count");
    assert_eq!(in_record, 0);
    // Reports name the instructor apart.
    assert!(report_text(&reyes.conn(&pid)).contains("Instructors"));
    reyes.intact();
}

#[test]
fn a_break_is_refused_while_the_instructor_can_confirm_and_no_one_confirms_their_own_key() {
    let ana = Computer::new("Ana Lima");
    let reyes = Computer::new("Dr Rosa Reyes");
    let pid = new_project(&ana, "Lost, with an instructor");
    ana.write(&pid, "Before the laptop was stolen.");
    add_instructor(&ana, &reyes);
    let f = ana
        .pass(&pid, None, "Ana on her new laptop", "new-laptop.folio")
        .expect("pass");
    let ana2 = Computer::new("Ana Lima");
    ana2.take(&f);
    let (r, _) = ana2
        .host
        .replace_lost_key(ana.id().parse().expect("id"))
        .expect("replace");
    let replacement = r["replacement_id"].as_str().expect("id").to_string();
    // The instructor can confirm, so no break is needed: refused with the instructor named.
    let opts = ana2.q("group.lost_key_options", json!({ "member": ana.id() }));
    assert_eq!(opts["instructors"], json!(["Dr Rosa Reyes"]));
    assert_eq!(opts["students"], json!([]));
    let e = ana2
        .act(
            "key_break",
            json!({ "member": ana.id(), "reason": "Laptop stolen" }),
        )
        .expect_err("break refused");
    assert!(e.summary.contains("Dr Rosa Reyes"), "{}", e.summary);
    assert!(ana2
        .problems()
        .iter()
        .any(|p| p["kind"] == "key" && p["next_step"] == "ask_instructor"));
    // Nobody signs a confirmation of their own new key.
    let e = ana2
        .act("confirm_code", json!({ "replacement_id": replacement }))
        .expect_err("own key");
    assert!(e.summary.contains("Another member"), "{}", e.summary);
    // The instructor's in-project confirmation works too (in a copy they hold).
    let f = ana2
        .pass(&pid, Some(&reyes), "Dr Rosa Reyes", "to-reyes.folio")
        .expect("pass");
    reyes.take(&f);
    reyes
        .host
        .execute(cmd(
            "member.key_confirm",
            json!({ "replacement_id": replacement }),
            Some(&pid),
            None,
        ))
        .expect("an instructor confirms in their copy");
    reyes.intact();
}

#[test]
fn a_signed_confirmation_is_checked_against_the_record_and_counts_the_work_under_the_member() {
    let ana = Computer::new("Ana Lima");
    let reyes = Computer::new("Dr Rosa Reyes");
    let pid = new_project(&ana, "Confirmed from afar");
    let a1 = ana.write(&pid, "Ana before.");
    add_instructor(&ana, &reyes);
    let f = ana
        .pass(&pid, None, "Ana on her new laptop", "n.folio")
        .expect("pass");
    let ana2 = Computer::new("Ana Lima");
    ana2.take(&f);
    let (r, _) = ana2
        .host
        .replace_lost_key(ana.id().parse().expect("id"))
        .expect("replace");
    let replacement = r["replacement_id"].as_str().expect("id").to_string();
    let a2 = ana2.write(&pid, "Ana after, on the new laptop.");
    // The instructor reviews the same record (a copy of it) without holding the project.
    let copy = ana2.root.join("copy.folio");
    ana2.host
        .export_package(pid.parse().expect("pid"), &copy, None)
        .expect("export");
    reyes.host.review_package(&copy, None).expect("review");
    let code = reyes
        .act("confirm_code", json!({ "replacement_id": replacement }))
        .expect("code")["code"]
        .as_str()
        .expect("code")
        .to_string();
    // Tampered: another key in the code no longer verifies.
    let mut c = domain::roles::Confirmation::decode(&code).expect("decode");
    c.new_key = reyes.me()["public_key"].as_str().expect("k").to_string();
    let e = ana2
        .host
        .execute(cmd(
            "member.key_confirm_signed",
            json!({ "code": c.encode() }),
            Some(&pid),
            None,
        ))
        .expect_err("tampered");
    assert!(
        e.summary.contains("different key") || e.summary.contains("not signed"),
        "{}",
        e.summary
    );
    // The real one is recorded.
    ana2.host
        .execute(cmd(
            "member.key_confirm_signed",
            json!({ "code": code }),
            Some(&pid),
            None,
        ))
        .expect("confirm");
    let hist = ana2.q("group.key_history", Value::Null);
    let h = hist
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["person_id"] == json!(ana.id()))
        .expect("history");
    let kinds: Vec<&str> = h["events"]
        .as_array()
        .expect("e")
        .iter()
        .filter_map(|e| e["kind"].as_str())
        .collect();
    assert_eq!(kinds, ["joined", "replaced", "confirmed"]);
    assert_eq!(h["events"][1]["confirmed_by"], "Dr Rosa Reyes");
    assert_eq!(h["events"][2]["signature"], "confirmer");
    assert_eq!(h["events"][2]["signed_by"][0], reyes.me()["fingerprint"]);
    // Once confirmed, Ana's new key counts under her name.
    let people = ana2.people();
    let row = people.iter().find(|p| p["name"] == "Ana Lima").expect("Ana");
    let passages = row["passages"].as_array().expect("p");
    assert!(passages.contains(&json!(a1)) && passages.contains(&json!(a2)));
    assert!(people
        .iter()
        .all(|p| !p["name"].as_str().unwrap_or("").contains("not yet confirmed")));
    // A confirmation is used once.
    assert!(ana2
        .host
        .execute(cmd(
            "member.key_confirm_signed",
            json!({ "code": code }),
            Some(&pid),
            None
        ))
        .is_err());
    ana2.intact();
}

#[test]
fn with_no_one_to_confirm_the_student_continues_under_a_new_key_and_the_break_is_shown() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Alone");
    ana.write(&pid, "Ana's first paragraph.");
    let f = ana
        .pass(&pid, None, "Ana on her new laptop", "alone.folio")
        .expect("pass");
    let ana2 = Computer::new("Ana Lima");
    ana2.take(&f);
    // The window cannot record a break (it is signed by the host).
    let e = ana2
        .host
        .execute(cmd("member.key_break", json!({}), Some(&pid), None))
        .expect_err("window");
    assert_eq!(e.code, csm::ErrorCode::AuthDenied);
    // A reason is needed.
    assert!(ana2
        .act("key_break", json!({ "member": ana.id(), "reason": "  " }))
        .is_err());
    ana2.act(
        "key_break",
        json!({ "member": ana.id(), "reason": "Laptop stolen on the bus" }),
    )
    .expect("break");
    let a2 = ana2.write(&pid, "Ana again, after the break.");
    // Recorded in the chain, shown in the key history, contributions, report and replay.
    let breaks = ana2.q("group.key_breaks", Value::Null);
    assert_eq!(breaks.as_array().map(Vec::len), Some(1));
    assert!(breaks[0]["words"]
        .as_str()
        .expect("w")
        .contains("Laptop stolen on the bus"));
    assert_eq!(breaks[0]["new_fingerprint"], ana2.me()["fingerprint"]);
    let hist = ana2.q("group.key_history", Value::Null);
    let h = hist
        .as_array()
        .expect("a")
        .iter()
        .find(|m| m["person_id"] == json!(ana.id()))
        .expect("history");
    assert!(h["events"]
        .as_array()
        .expect("e")
        .iter()
        .any(|e| e["kind"] == "break"));
    let people = ana2.people();
    let row = people
        .iter()
        .find(|p| p["name"].as_str().is_some_and(|n| n.contains("key break")))
        .expect("the break is named with the member");
    assert!(row["name"].as_str().expect("n").starts_with("Ana Lima"));
    assert!(row["passages"].as_array().expect("p").contains(&json!(a2)));
    assert!(report_text(&ana2.conn(&pid)).contains("Key breaks"));
    let (doc, _, _) = ana2.doc();
    let replay = ana2.q("replay.timeline", json!({ "document_id": doc }));
    assert_eq!(replay["key_breaks"].as_array().map(Vec::len), Some(1));
    assert!(replay["markers"]
        .as_array()
        .expect("m")
        .iter()
        .any(|m| m["event_type"] == "member.key_break" && m["kind"] == "key"));
    let n: i64 = ana2
        .conn(&pid)
        .query_row(
            "SELECT COUNT(*) FROM audit WHERE event_type = 'member.key_break'",
            [],
            |r| r.get(0),
        )
        .expect("n");
    assert_eq!(n, 1);
    // Only once.
    assert!(ana2
        .act("key_break", json!({ "member": ana.id(), "reason": "again" }))
        .is_err());
    ana2.intact();
}

#[test]
fn refused_attempts_are_kept_on_this_computer_with_a_next_step() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Diaz");
    // A file that is not a Folio package.
    let junk = ana.root.join("junk.folio");
    std::fs::write(&junk, b"not a folio file").expect("write");
    assert!(ana.host.inspect_handoff(&junk, None).is_err());
    let p = ana.problems();
    assert_eq!(p[0]["kind"], "receive");
    assert_eq!(p[0]["file_name"], "junk.folio");
    assert_eq!(p[0]["next_step"], "try_again");
    // Two copies changed after they parted.
    let pid = new_project(&ana, "Both changed");
    ana.write(&pid, "Shared start.");
    let f = ana.pass(&pid, None, "Both of you", "both.folio").expect("pass");
    ben.take(&f);
    cam.take(&f);
    ben.write(&pid, "Ben's part.");
    cam.write(&pid, "Cam's part.");
    let fb = ben
        .pass(&pid, Some(&cam), "Cam Diaz", "from-ben.folio")
        .expect("pass");
    let i = cam.host.inspect_handoff(&fb, None).expect("inspect");
    assert!(!i.can_continue);
    let p = cam.problems();
    let kept = p
        .iter()
        .find(|x| x["file_name"] == "from-ben.folio")
        .expect("kept");
    assert_eq!(kept["other_name"], "Ben Okafor");
    assert!(
        kept["next_step"] == "combine" || kept["next_step"] == "open_separate",
        "{kept}"
    );
    cam.host.cancel_handoff();
    // An import that is not a package.
    assert!(ana.host.import_package(&junk, None).is_err());
    assert!(ana.problems().iter().any(|x| x["kind"] == "import"));
}

#[test]
fn replay_and_passage_story_come_from_a_crafted_history() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Replayed");
    let s1 = ana.write(&pid, "First thoughts.");
    let (src, _) = ana
        .host
        .execute(cmd(
            "source.create",
            json!({ "kind": "book", "fields": { "title": "Rivers of Europe", "authors": [{ "family": "Okafor", "given": "N." }],
                    "issued": "2021", "publisher": "Field Press" } }),
            Some(&pid),
            None,
        ))
        .expect("source");
    let sid = src["id"].as_str().expect("sid").to_string();
    let s2 = Id::<kinds::Segment>::new().to_string();
    let mut content = ana.blocks();
    content.push(json!({ "type": "paragraph", "attrs": { "segmentId": s2 }, "content": [
        { "type": "text", "text": "Rivers carry nitrate " },
        { "type": "citation", "attrs": { "citationId": Id::<kinds::Citation>::new().to_string(), "claimId": null, "evidenceIds": [], "sourceIds": [sid], "locator": "p. 4" } }
    ] }));
    ana.save(&pid, content);
    let mut content = ana.blocks();
    content[0] = para(&s1, "First thoughts, revised.");
    let last = ana.save(&pid, content);
    let (doc, rev, _) = ana.doc();
    assert_eq!(rev, last);
    let t = ana.q("replay.timeline", json!({ "document_id": doc }));
    let versions = t["versions"].as_array().expect("v");
    assert!(versions.len() >= 3, "{t}");
    assert_eq!(versions.last().expect("last")["revision"], json!(last));
    // Oldest first, and the research marker sits after the version saved before it.
    let revs: Vec<u64> = versions.iter().filter_map(|v| v["revision"].as_u64()).collect();
    assert!(revs.windows(2).all(|w| w[0] < w[1]));
    let research = t["markers"]
        .as_array()
        .expect("m")
        .iter()
        .find(|m| m["event_type"] == "source.created")
        .expect("research marker");
    assert_eq!(research["kind"], "research");
    assert_eq!(research["label"], "Rivers of Europe");
    let after = research["after_revision"].as_u64().expect("after");
    assert!(after < last && after >= revs[0], "{research}");
    // The passage story of the cited passage.
    let story = ana.q("passage.story", json!({ "document_id": doc, "segment_id": s2 }));
    assert_eq!(story["sources"][0]["title"], "Rivers of Europe");
    assert_eq!(story["sources"][0]["locator"], "p. 4");
    assert_eq!(story["writers"], json!(["Ana Lima"]));
    assert!(!story["history"]["versions"].as_array().expect("h").is_empty());
    // And of the edited one: two changes.
    let story = ana.q("passage.story", json!({ "document_id": doc, "segment_id": s1 }));
    assert!(story["history"]["versions"].as_array().expect("h").len() >= 2);
    // The replay works in review too (read-only).
    let copy = ana.root.join("r.folio");
    ana.host
        .export_package(pid.parse().expect("pid"), &copy, None)
        .expect("export");
    let reyes = Computer::new("Dr Rosa Reyes");
    reyes.host.review_package(&copy, None).expect("review");
    let t2 = reyes.q("replay.timeline", json!({ "document_id": doc }));
    assert_eq!(t2["versions"].as_array().map(Vec::len), Some(versions.len()));
}

/// ADR-0073: when the step a problem suggested succeeds, the problem resolves by itself and says
/// by what; problems the fix does not answer stay open.
#[test]
fn a_problem_resolves_by_itself_when_its_fix_succeeds() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Diaz");
    let junk = cam.root.join("junk.folio");
    std::fs::write(&junk, b"not a folio file").expect("write");
    assert!(cam.host.inspect_handoff(&junk, None).is_err());
    let pid = new_project(&ana, "Both changed");
    ana.write(&pid, "Shared start.");
    let f = ana.pass(&pid, None, "Both of you", "both.folio").expect("pass");
    ben.take(&f);
    cam.take(&f);
    ben.write(&pid, "Ben's part.");
    cam.write(&pid, "Cam's part.");
    let fb = ben
        .pass(&pid, Some(&cam), "Cam Diaz", "from-ben.folio")
        .expect("pass");
    let i = cam.host.inspect_handoff(&fb, None).expect("inspect");
    assert!(!i.can_continue && i.can_merge, "{}", i.explanation);
    let open = |c: &Computer, file: &str| -> Vec<Value> {
        c.problems()
            .into_iter()
            .filter(|p| p["file_name"] == file && p["resolved_at"].is_null())
            .collect()
    };
    assert!(!open(&cam, "from-ben.folio").is_empty(), "kept with a next step");
    // Cam combines the copies (the step it suggested): it resolves by itself, saying so.
    let plan = cam.host.merge_plan(&i.token).expect("plan");
    assert_eq!(plan.decisions_needed, 0);
    let (_, events) = cam.host.merge_decide(&i.token, vec![]).expect("combined");
    assert!(
        events
            .iter()
            .any(|e| e.event.event_type == "group.problem.resolved"),
        "the window hears of it at once"
    );
    assert!(open(&cam, "from-ben.folio").is_empty());
    let done: Vec<Value> = cam
        .problems()
        .into_iter()
        .filter(|p| p["file_name"] == "from-ben.folio")
        .collect();
    assert!(done.iter().all(|p| p["fixed_by"] == "combined"), "{done:?}");
    // The unrelated refused file stays open (another file, no project).
    assert_eq!(open(&cam, "junk.folio").len(), 1);
    assert!(open(&cam, "junk.folio")[0]["fixed_by"].is_null());
}

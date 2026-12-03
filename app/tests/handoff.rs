//! Hand-off between group members (ADR-0059), through the shell's host with two (or three)
//! separate data folders standing for separate computers: each has its own person and key; a
//! project goes back and forth as signed `.folio` files; signatures and chain continuity are
//! verified; tampered files and copies changed on both sides are refused; older single-person
//! projects take their first member cleanly; and the reports count contributions per person.

use std::path::{Path, PathBuf};

use csm::{kinds, Actor, CommandEnvelope, Id, Target};
use domain::migrations::APP;
use domain::{documents, learning, project, Core, Policy, Session};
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
        "correlation_id": "handoff",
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
        let rev = me["revision"].as_u64();
        host.execute(cmd(
            "person.rename",
            json!({ "display_name": name }),
            None,
            Some((me["id"].as_str().expect("id"), rev)),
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
    fn open(&self, pid: &str) -> Value {
        self.host
            .execute(cmd("project.open", json!({}), None, Some((pid, None))))
            .expect("open")
            .0
    }
    fn doc(&self, pid: &str) -> (String, u64, Value) {
        let docs = self.host.query("documents.list", &Value::Null).expect("docs");
        let id = docs[0]["id"].as_str().expect("doc").to_string();
        let d = self
            .host
            .query("document.get", &json!({ "document_id": id }))
            .expect("get");
        let _ = pid;
        (
            id,
            d["summary"]["revision"].as_u64().expect("rev"),
            d["body"].clone(),
        )
    }
    /// Add a paragraph to the paper (and a reflection to the learning record).
    fn write(&self, pid: &str, words: &str) -> String {
        let (doc, rev, body) = self.doc(pid);
        let seg = Id::<kinds::Segment>::new().to_string();
        let mut content = body["content"].as_array().cloned().unwrap_or_default();
        content.push(json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": words }] }));
        self.host
            .execute(cmd(
                "document.save",
                json!({ "body": { "type": "doc", "content": content }, "origins": [] }),
                Some(pid),
                Some((&doc, Some(rev))),
            ))
            .expect("save");
        self.host
            .execute(cmd(
                "learning.record",
                json!({ "kind": "reflection", "text": format!("What I learned writing: {words}") }),
                Some(pid),
                None,
            ))
            .expect("reflection");
        seg
    }
    /// Change an existing paragraph's words.
    fn edit(&self, pid: &str, seg: &str, words: &str) {
        let (doc, rev, body) = self.doc(pid);
        let content: Vec<Value> = body["content"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|b| {
                if b["attrs"]["segmentId"] == json!(seg) {
                    json!({ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": words }] })
                } else {
                    b
                }
            })
            .collect();
        self.host
            .execute(cmd(
                "document.save",
                json!({ "body": { "type": "doc", "content": content }, "origins": [] }),
                Some(pid),
                Some((&doc, Some(rev))),
            ))
            .expect("edit");
    }
    fn pass(&self, pid: &str, to: Option<&Computer>, note: &str, file: &str) -> PathBuf {
        let out = self.root.join("outbox").join(file);
        std::fs::create_dir_all(out.parent().expect("p")).expect("mkdir");
        let to_person = to.and_then(|t| t.me()["id"].as_str().and_then(|s| s.parse().ok()));
        let to_name = to
            .map(|t| t.me()["display_name"].as_str().unwrap_or("").to_string())
            .unwrap_or_default();
        let id: Id<kinds::Project> = pid.parse().expect("pid");
        // A member the record does not know yet is named, not chosen.
        let known = to_person.filter(|p: &Id<kinds::Person>| {
            self.host
                .query("people.members", &Value::Null)
                .expect("members")
                .as_array()
                .expect("a")
                .iter()
                .any(|m| m["person_id"] == json!(p.to_string()))
        });
        self.host
            .pass_handoff(id, &out, known, &to_name, note, None)
            .expect("pass");
        out
    }
    fn receive(&self, file: &Path) -> csm::HandoffInspection {
        self.host.inspect_handoff(file, None).expect("inspect")
    }
    fn continue_from(&self, i: &csm::HandoffInspection) -> Value {
        self.host.accept_handoff(&i.token, false).expect("accept").0
    }
    fn text(&self, pid: &str) -> String {
        self.doc(pid).2.to_string()
    }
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

#[test]
fn two_people_pass_a_project_back_and_forth_three_times_with_signatures_verified() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    assert_ne!(ana.me()["public_key"], ben.me()["public_key"]);
    let pid = new_project(&ana, "Group report");
    let a1 = ana.write(&pid, "Ana opens the introduction.");
    let members = ana.host.query("people.members", &Value::Null).expect("m");
    assert_eq!(members[0]["role"], "owner");
    assert_eq!(members[0]["display_name"], "Ana Lima");

    let mut file = ana.pass(&pid, Some(&ben), "Over to you for the methods.", "round1.folio");
    // Passed on: Ana's copy opens read-only until it comes back.
    ana.open(&pid);
    assert_eq!(
        ana.host.query("session.review", &Value::Null).expect("r")["review"],
        true
    );
    assert!(ana
        .host
        .execute(cmd(
            "learning.record",
            json!({ "kind": "reflection", "text": "x" }),
            Some(&pid),
            None
        ))
        .is_err());

    let mut last_seg = a1.clone();
    for round in 1..=3 {
        // Ben receives.
        let i = ben.receive(&file);
        assert!(
            i.signature_verified && i.can_continue,
            "round {round}: {}",
            i.explanation
        );
        assert_eq!(i.handoff.from_name, "Ana Lima");
        assert_eq!(
            i.sender_fingerprint,
            ana.me()["fingerprint"].as_str().expect("fp")
        );
        assert_eq!(
            i.continuity,
            if round == 1 {
                csm::Continuity::New
            } else {
                csm::Continuity::Continues
            }
        );
        assert_eq!(i.first_contact, round == 1);
        // What changed since Ben had it: Ana's passage, under her name.
        let ana_part = i.by_person.iter().find(|p| p.name == "Ana Lima").expect("ana");
        assert!(ana_part.passages.contains(&last_seg), "round {round}");
        assert!(i
            .passages
            .iter()
            .any(|p| p.segment_id == last_seg && p.changes.iter().all(|s| s.name == "Ana Lima")));
        ben.continue_from(&i);
        assert_eq!(
            ben.host.query("session.review", &Value::Null).expect("r")["review"],
            false
        );
        assert!(ben.text(&pid).contains("Ana"));
        let b = ben.write(&pid, &format!("Ben adds method step {round}."));
        if round > 1 {
            ben.edit(
                &pid,
                &a1,
                &format!("Ana opens the introduction (Ben tightened it, round {round})."),
            );
        }
        file = ben.pass(
            &pid,
            Some(&ana),
            &format!("Back to you, round {round}."),
            &format!("b{round}.folio"),
        );

        // Ana receives: continues her own copy, sees Ben's passages and edit of hers.
        let i = ana.receive(&file);
        assert_eq!(i.continuity, csm::Continuity::Continues, "{}", i.explanation);
        assert!(!i.first_contact || round == 1);
        let bens = i.by_person.iter().find(|p| p.name == "Ben Okafor").expect("ben");
        assert!(bens.passages.contains(&b));
        if round > 1 {
            let p = i
                .passages
                .iter()
                .find(|p| p.segment_id == a1)
                .expect("edited passage");
            assert!(p.before.as_deref().is_some_and(|t| t.contains("Ana opens")));
            assert!(p.now.as_deref().is_some_and(|t| t.contains("Ben tightened")));
            assert!(p
                .changes
                .iter()
                .any(|s| s.name == "Ben Okafor" && s.change == "edited"));
        }
        ana.continue_from(&i);
        assert_eq!(
            ana.host.query("session.review", &Value::Null).expect("r")["review"],
            false
        );
        last_seg = ana.write(&pid, &format!("Ana answers round {round}."));
        if round < 3 {
            file = ana.pass(
                &pid,
                Some(&ben),
                &format!("Round {}", round + 1),
                &format!("a{round}.folio"),
            );
        }
    }
    // Both records verify; the hand-offs are all there, each received once by the other.
    let v = ana.host.query("record.verify", &Value::Null).expect("v");
    assert!(v["broken_at"].is_null());
    let hs = ana.host.query("handoff.list", &Value::Null).expect("h");
    // Ana's first, Ben's three and Ana's two in between.
    assert_eq!(hs.as_array().expect("a").len(), 6);
    assert!(hs
        .as_array()
        .expect("a")
        .iter()
        .all(|h| h["received"].as_array().expect("r").len() == 1));
    // Every hand-off event's signature verifies with its sender's key from the record.
    let conn = Connection::open(ana.root.join("projects").join(&pid).join("project.sqlite")).expect("db");
    let mut st = conn
        .prepare("SELECT payload, prev_hash FROM audit WHERE event_type = 'handoff.passed' ORDER BY seq")
        .expect("q");
    let rows: Vec<(String, String)> = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .expect("rows")
        .collect::<Result<_, _>>()
        .expect("c");
    assert_eq!(rows.len(), 6);
    for (payload, prev) in rows {
        let p: Value = serde_json::from_str(&payload).expect("p");
        let from = p["from_person"].as_str().expect("from");
        let key = domain::people::member_key_in_record(&conn, from)
            .expect("k")
            .expect("key");
        let m = domain::people::handoff_message(
            &pid,
            p["handoff_id"].as_str().expect("id"),
            from,
            p["to_person"].as_str(),
            p["to_name"].as_str().expect("n"),
            p["note"].as_str().expect("note"),
            p["at"].as_i64().expect("at"),
            &prev,
            p["events_before"].as_u64().expect("b"),
        );
        assert!(domain::people::signature_valid(
            &key,
            &m,
            p["signature"].as_str().expect("s")
        ));
    }

    // Contributions under each name, in the reports and the timeline (observed counts only).
    let report = ana.host.query("provenance.report", &Value::Null).expect("report");
    let md = report["markdown"].as_str().expect("md");
    assert!(md.contains("Contributions by person"), "{md}");
    assert!(md.contains("Ana Lima") && md.contains("Ben Okafor"));
    assert!(md.contains("Hand-offs") && md.contains("Over to you for the methods"));
    let section = md
        .split("## Contributions by person")
        .nth(1)
        .and_then(|s| s.split("\n## ").next())
        .expect("section");
    assert!(!section.contains('%'), "counts only, no invented percentages");
    let ai = ana
        .host
        .query("provenance.ai_statement", &Value::Null)
        .expect("ai");
    assert!(ai["markdown"].as_str().expect("md").contains("AI use by person"));
    let people = ana.host.query("people.contributions", &Value::Null).expect("c");
    let ben_row = people
        .as_array()
        .expect("a")
        .iter()
        .find(|p| p["name"] == "Ben Okafor")
        .expect("ben");
    assert!(ben_row["passages"].as_array().expect("p").len() >= 3);
    let tl = ana
        .host
        .query("maps.timeline", &json!({ "writing_limit": 500 }))
        .expect("timeline");
    let keys: Vec<&str> = tl["people"]
        .as_array()
        .expect("people")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert!(
        keys.contains(&"Ana Lima") && keys.contains(&"Ben Okafor"),
        "{keys:?}"
    );
    let ben_id = ben.me()["id"].as_str().expect("id").to_string();
    assert!(tl["items"]
        .as_array()
        .expect("items")
        .iter()
        .any(|i| i["lane"] == "writing" && i["person"] == json!(ben_id)));
    // Passage history names who made each change.
    let (doc, _, _) = ana.doc(&pid);
    let h = ana
        .host
        .query(
            "segment.history",
            &json!({ "document_id": doc, "segment_id": a1 }),
        )
        .expect("history");
    let by: Vec<&str> = h["versions"]
        .as_array()
        .expect("v")
        .iter()
        .filter_map(|v| v["by"].as_str())
        .collect();
    assert!(by.contains(&"Ana Lima") && by.contains(&"Ben Okafor"), "{by:?}");
    // The learning review, one person at a time.
    let all = ana.host.query("learning.review", &Value::Null).expect("review");
    assert_eq!(all["people"].as_array().expect("p").len(), 2);
    let only_ben = ana
        .host
        .query("learning.review", &json!({ "person": ben_id }))
        .expect("review");
    assert_eq!(only_ben["person"]["name"], "Ben Okafor");
    assert!(only_ben["reflections"]
        .as_array()
        .expect("r")
        .iter()
        .all(|r| r["text"].as_str().expect("t").contains("Ben")));
    assert_eq!(only_ben["reflections"].as_array().expect("r").len(), 3);
}

/// Recompute the whole hash chain after an edit (what a careful forger would do).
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
    // Clear hashes first so the UNIQUE constraint never trips half-way.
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
    assert!(domain::audit::verify_chain(conn).expect("v").broken_at.is_none());
}

/// Unpack a package, let `change` alter its database, rebuild the chain and repackage it.
fn forge(file: &Path, scratch: &Path, change: impl Fn(&Connection)) -> PathBuf {
    let probe = scratch.join("probe");
    let info = domain::archive::unpack(file, None, &probe).expect("unpack");
    let dir = project::project_dir(scratch, info.project_id);
    std::fs::create_dir_all(dir.parent().expect("p")).expect("mkdir");
    std::fs::rename(&probe, &dir).expect("place");
    {
        let conn = Connection::open(dir.join("project.sqlite")).expect("db");
        // A careful forger puts Folio's guards back afterwards, so the
        // structure check passes and the signature is what has to catch it.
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
        rechain(&conn);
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
fn a_tampered_handoff_file_is_refused() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let pid = new_project(&ana, "Tamper");
    ana.write(&pid, "The sample had forty people.");
    let file = ana.pass(&pid, Some(&ben), "Yours.", "t.folio");
    let scratch = tempfile::tempdir().expect("s");

    // 1. An earlier event changed (the paper's words), chain recomputed: the signature fails.
    let s1 = scratch.path().join("one");
    let forged = forge(&file, &s1, |c| {
        c.execute_batch("DROP TRIGGER IF EXISTS audit_no_update;")
            .expect("d");
        c.execute(
            "UPDATE audit SET payload = replace(payload, 'forty', 'four hundred') WHERE event_type LIKE 'segment.%'",
            [],
        )
        .expect("edit");
    });
    let e = ben.host.inspect_handoff(&forged, None).expect_err("refused");
    assert!(
        e.summary.contains("signature") || e.summary.contains("does not sign"),
        "{}",
        e.summary
    );

    // 2. The hand-off's signature itself altered.
    let s2 = scratch.path().join("two");
    let forged = forge(&file, &s2, |c| {
        c.execute_batch("DROP TRIGGER IF EXISTS audit_no_update; DROP TRIGGER IF EXISTS handoffs_no_update;")
            .expect("d");
        let p: String = c
            .query_row(
                "SELECT payload FROM audit WHERE event_type = 'handoff.passed'",
                [],
                |r| r.get(0),
            )
            .expect("p");
        let mut v: Value = serde_json::from_str(&p).expect("j");
        let sig = v["signature"].as_str().expect("s").to_string();
        let flipped = format!("{}{}", if sig.starts_with('0') { "1" } else { "0" }, &sig[1..]);
        v["signature"] = json!(flipped);
        c.execute(
            "UPDATE audit SET payload = ?1 WHERE event_type = 'handoff.passed'",
            [v.to_string()],
        )
        .expect("u");
        c.execute("UPDATE handoffs SET signature = ?1", [flipped])
            .expect("u2");
    });
    let e = ben.host.inspect_handoff(&forged, None).expect_err("refused");
    assert!(e.summary.contains("signature"), "{}", e.summary);

    // 3. A forger puts their own key in for Ana and signs the hand-off again with it. The
    //    record and the signature are consistent, so only the key can tell: the fingerprint
    //    shown is the forger's, not Ana's (to compare with her), and once Ben's computer has seen
    //    Ana's real key the file is refused outright.
    let eve = Computer::new("Eve");
    let eve_key = eve.me()["public_key"].as_str().expect("k").to_string();
    let eve_app = Connection::open(eve.root.join("app.sqlite")).expect("eve app");
    let s3 = scratch.path().join("three");
    let forged_key = forge(&file, &s3, |c| {
        c.execute_batch(
            "DROP TRIGGER IF EXISTS audit_no_update; DROP TRIGGER IF EXISTS members_key_fixed; DROP TRIGGER IF EXISTS members_key_rotated;
             DROP TRIGGER IF EXISTS handoffs_no_update;",
        )
        .expect("d");
        c.execute(
            "UPDATE audit SET payload = json_set(payload, '$.public_key', ?1) WHERE event_type = 'member.joined'",
            [&eve_key],
        )
        .expect("u");
        c.execute("UPDATE members SET public_key = ?1", [&eve_key])
            .expect("u2");
        rechain(c);
        let (payload, prev): (String, String) = c
            .query_row(
                "SELECT payload, prev_hash FROM audit WHERE event_type = 'handoff.passed'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("h");
        let mut p: Value = serde_json::from_str(&payload).expect("j");
        let m = domain::people::handoff_message(
            &pid,
            p["handoff_id"].as_str().expect("id"),
            p["from_person"].as_str().expect("from"),
            p["to_person"].as_str(),
            p["to_name"].as_str().expect("n"),
            p["note"].as_str().expect("note"),
            p["at"].as_i64().expect("at"),
            &prev,
            p["events_before"].as_u64().expect("b"),
        );
        let sig = domain::people::sign(&eve_app, &m).expect("sign");
        p["prev_hash"] = json!(prev);
        p["signature"] = json!(sig);
        c.execute(
            "UPDATE audit SET payload = ?1 WHERE event_type = 'handoff.passed'",
            [p.to_string()],
        )
        .expect("u3");
        c.execute(
            "UPDATE handoffs SET signature = ?1, prev_hash = ?2",
            params![sig, prev],
        )
        .expect("u4");
    });
    let first = ben
        .host
        .inspect_handoff(&forged_key, None)
        .expect("consistent forgery");
    assert_ne!(
        first.sender_fingerprint,
        ana.me()["fingerprint"].as_str().expect("fp")
    );
    assert_eq!(
        first.sender_fingerprint,
        eve.me()["fingerprint"].as_str().expect("fp")
    );
    assert!(
        first.first_contact,
        "shown as a first contact, with the key to compare"
    );
    ben.host.cancel_handoff();

    // 4. An event added after the hand-off was signed.
    let s4 = scratch.path().join("four");
    let forged = forge(&file, &s4, |c| {
        c.execute(
            "INSERT INTO audit (at, actor, command_type, event_type, record_id, revision, correlation_id, payload, prev_hash, hash)
             VALUES (1, '{\"type\":\"user\"}', 'x', 'learning.reflection', NULL, NULL, 'c', '{}', 'p', 'h')",
            [],
        )
        .expect("insert");
    });
    let e = ben.host.inspect_handoff(&forged, None).expect_err("refused");
    assert!(e.summary.contains("after its last hand-off"), "{}", e.summary);

    // 5. Byte-level damage without rebuilding anything: refused as a package.
    let mut bytes = std::fs::read(&file).expect("read");
    let n = bytes.len();
    bytes[n / 2] ^= 0xff;
    let damaged = scratch.path().join("damaged.folio");
    std::fs::write(&damaged, bytes).expect("w");
    assert!(ben.host.inspect_handoff(&damaged, None).is_err());

    // Nothing was added to Ben's library by any of these; the real file still works.
    assert!(ben
        .host
        .query("projects.list", &Value::Null)
        .expect("l")
        .as_array()
        .expect("a")
        .is_empty());
    let i = ben.receive(&file);
    assert!(i.can_continue);
    ben.continue_from(&i);
    // Now Ben's computer knows Ana's key: the re-signed forgery is refused.
    let e = ben.host.inspect_handoff(&forged_key, None).expect_err("refused");
    assert!(e.summary.contains("different key"), "{}", e.summary);
}

#[test]
fn copies_changed_on_both_sides_are_refused_and_can_open_as_a_separate_copy() {
    let ana = Computer::new("Ana Lima");
    let ben = Computer::new("Ben Okafor");
    let cam = Computer::new("Cam Reyes");
    let pid = new_project(&ana, "Concurrent");
    ana.write(&pid, "Shared start.");
    let file = ana.pass(&pid, None, "For whoever takes it first.", "c.folio");
    // The same file reaches two people; both work on it.
    for c in [&ben, &cam] {
        let i = c.receive(&file);
        c.continue_from(&i);
        c.write(
            &pid,
            &format!("{} was here.", c.me()["display_name"].as_str().expect("n")),
        );
    }
    let from_cam = cam.pass(&pid, Some(&ana), "Cam's part.", "cam.folio");
    let i = ana.receive(&from_cam);
    assert_eq!(i.continuity, csm::Continuity::Continues);
    ana.continue_from(&i);
    let from_ben = ben.pass(&pid, Some(&ana), "Ben's part.", "ben.folio");
    let i = ana.receive(&from_ben);
    assert_eq!(i.continuity, csm::Continuity::Concurrent, "{}", i.explanation);
    assert!(!i.can_continue);
    assert!(i.explanation.contains("both changed") && i.explanation.contains("separate copy"));
    // Continuing is refused, Ana's copy untouched.
    let e = ana.host.accept_handoff(&i.token, false).expect_err("refused");
    assert!(e.summary.contains("Choose the file again") || e.summary.contains("both changed"));
    assert!(ana.text(&pid).contains("Cam Reyes was here") && !ana.text(&pid).contains("Ben Okafor was here"));
    // Opened as a separate copy instead: a new project beside hers.
    let i = ana.receive(&from_ben);
    let (r, _) = ana.host.accept_handoff(&i.token, true).expect("separate");
    let copy = r["project"]["id"].as_str().expect("id").to_string();
    assert_ne!(copy, pid);
    let names: Vec<String> = ana
        .host
        .query("projects.list", &Value::Null)
        .expect("l")
        .as_array()
        .expect("a")
        .iter()
        .map(|p| p["name"].as_str().expect("n").to_string())
        .collect();
    assert!(names.iter().any(|n| n.contains("from Ben Okafor")), "{names:?}");
    ana.open(&copy);
    assert!(ana.text(&copy).contains("Ben Okafor was here"));
    // Ben, who kept working after passing his copy on, has a read-only copy now.
    ben.open(&pid);
    assert_eq!(
        ben.host.query("session.review", &Value::Null).expect("r")["review"],
        true
    );
}

#[test]
fn an_older_single_person_project_takes_its_first_member_cleanly() {
    let dir = tempfile::tempdir().expect("tmp");
    let root = dir.path();
    // A project made before people were recorded: every event's actor is the bare user.
    let (pid, events_before, head_before) = {
        let db = storage::Database::open(&root.join("app.sqlite"), APP, &root.join("backups")).expect("db");
        let mut policy = Policy::new();
        project::grant(&mut policy);
        documents::grant(&mut policy);
        learning::grant(&mut policy);
        let mut core = Core::new(db, policy).with_data_root(root);
        project::register(&mut core);
        documents::register(&mut core);
        learning::register(&mut core);
        let old = Session::new(Actor::user());
        let r = core
            .execute(
                &old,
                &CommandEnvelope::new(project::CREATE, None, json!({ "name": "Old essay" })),
            )
            .expect("create");
        let pid: Id<kinds::Project> = r.result["id"].as_str().expect("id").parse().expect("p");
        let mut open = CommandEnvelope::new(project::OPEN, None, json!({}));
        open.target = Some(Target {
            record_id: pid.to_string(),
            expected_revision: None,
        });
        project::open(&mut core, &old, &open).expect("open");
        let d = core
            .execute(
                &old,
                &CommandEnvelope::new(documents::CREATE, Some(pid), json!({ "name": "Essay" })),
            )
            .expect("doc");
        let doc = d.result["summary"]["id"].as_str().expect("doc").to_string();
        let mut save = CommandEnvelope::new(
            documents::SAVE,
            Some(pid),
            json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": "seg_01a1cdcbf7cb7a478afc86e0dc7f7ca1" }, "content": [{ "type": "text", "text": "Written alone, long ago." }] }] }, "origins": [] }),
        );
        save.target = Some(Target {
            record_id: doc,
            expected_revision: Some(csm::Revision(1)),
        });
        core.execute(&old, &save).expect("save");
        let conn = core.project_db().expect("p").conn();
        let (n, head) = domain::people::chain_state(conn).expect("chain");
        let actors: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit WHERE actor = '{\"type\":\"user\"}'",
                [],
                |r| r.get(0),
            )
            .expect("a");
        assert_eq!(actors as u64, n, "older events carry no person");
        (pid.to_string(), n, head)
    };
    // Today's Folio opens it: the app and project databases migrate, the owner joins.
    let host = CoreHost::open(&DataDirs::under(root)).expect("open");
    let me = host.query("people.me", &Value::Null).expect("me");
    host.execute(cmd(
        "person.rename",
        json!({ "display_name": "Dana Silva" }),
        None,
        Some((me["id"].as_str().expect("id"), me["revision"].as_u64())),
    ))
    .expect("rename");
    host.execute(cmd("project.open", json!({}), None, Some((&pid, None))))
        .expect("open");
    let v = host.query("record.verify", &Value::Null).expect("verify");
    assert!(v["broken_at"].is_null(), "the older record still verifies");
    let conn = Connection::open(root.join("projects").join(&pid).join("project.sqlite")).expect("db");
    assert_eq!(
        domain::people::hash_at(&conn, events_before)
            .expect("h")
            .as_deref(),
        Some(head_before.as_str()),
        "older events kept their exact place in the chain"
    );
    let members = host.query("people.members", &Value::Null).expect("m");
    assert_eq!(members.as_array().expect("a").len(), 1);
    assert_eq!(members[0]["role"], "owner");
    assert_eq!(members[0]["display_name"], "Dana Silva");
    let joined: Value = conn
        .query_row(
            "SELECT payload FROM audit WHERE event_type = 'member.joined'",
            [],
            |r| r.get::<_, String>(0),
        )
        .map(|s| serde_json::from_str(&s).expect("j"))
        .expect("joined");
    assert_eq!(joined["events_before"], json!(events_before));
    // The older, person-less events are the owner's: one person, never "the owner" beside her.
    let people = host.query("people.contributions", &Value::Null).expect("c");
    let names: Vec<&str> = people
        .as_array()
        .expect("a")
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    assert_eq!(names, ["Dana Silva"]);
    assert_eq!(people[0]["passages"].as_array().expect("p").len(), 1);
    // Opening it again adds nothing more (she is already a member).
    let n = domain::people::chain_state(&conn).expect("c").0;
    host.execute(cmd("project.open", json!({}), None, Some((&pid, None))))
        .expect("again");
    assert_eq!(domain::people::chain_state(&conn).expect("c").0, n);
}

#[test]
fn the_window_cannot_sign_join_or_receive_by_itself() {
    let ana = Computer::new("Ana Lima");
    let pid = new_project(&ana, "Window");
    for t in ["member.join", "handoff.pass", "handoff.receive", "person.ensure"] {
        let e = ana
            .host
            .execute(cmd(t, json!({}), Some(&pid), None))
            .expect_err(t);
        assert_eq!(e.code, csm::ErrorCode::AuthDenied, "{t}");
    }
    // A hand-off needs a name first.
    let nameless = tempfile::tempdir().expect("t");
    let h = CoreHost::open(&DataDirs::under(nameless.path())).expect("open");
    let (r, _) = h
        .execute(cmd("project.create", json!({ "name": "N" }), None, None))
        .expect("c");
    let p = r["id"].as_str().expect("id").to_string();
    h.execute(cmd("project.open", json!({}), None, Some((&p, None))))
        .expect("o");
    let e = h
        .pass_handoff(
            p.parse().expect("p"),
            &nameless.path().join("x.folio"),
            None,
            "",
            "",
            None,
        )
        .expect_err("needs a name");
    assert!(e.summary.contains("Write your name"));
}

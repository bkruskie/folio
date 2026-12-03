//! Checkpoints for instructors and checking a submitted file (security audit 2026-12, O3, O4).
//!
//! * **Checkpoint** (`record.checkpoint`, the student): the record's fingerprint now, shown
//!   large to hand to the instructor, and recorded as `record.checkpointed`. Later the
//!   instructor opens the project for review and enters it (`record.anchor`): if it is found,
//!   everything up to it is the record that existed then; a record rebuilt from scratch cannot
//!   contain it. The instructor report says whether the earlier fingerprint last checked for this
//!   project was found, lists the checkpoints the record holds and how to use them.
//! * **Check a submitted file** (review mode): the file the student handed in, chosen in the
//!   native dialog, is hashed and compared with every export the record holds
//!   (`document.exported`): which paper, when, which format, or no match.

use std::io::Read;
use std::path::Path;

use rusqlite::Connection;
use serde_json::{json, Value};

use csm::{kinds, Id};

use super::{internal, no_project, stopped, CoreHost};

/// Largest submitted file hashed (a paper export is far smaller).
pub const MAX_SUBMITTED_BYTES: u64 = 2 << 30;

impl CoreHost {
    /// Remember a well-formed earlier fingerprint checked for the open project.
    pub(super) fn remember_anchor(&self, project: Option<Id<kinds::Project>>, fingerprint: &str) {
        let fp = fingerprint.trim().to_ascii_lowercase();
        let (Some(p), true) = (
            project,
            fp.len() == 64 && fp.bytes().all(|b| b.is_ascii_hexdigit()),
        ) else {
            return;
        };
        if let Ok(mut slot) = self.checked_anchor.lock() {
            *slot = Some((p.to_string(), fp));
        }
    }

    /// The earlier fingerprint last checked for this project, if any.
    pub(super) fn anchor_for(&self, project: Option<Id<kinds::Project>>) -> Option<String> {
        let p = project?.to_string();
        self.checked_anchor
            .lock()
            .ok()?
            .as_ref()
            .filter(|(id, _)| *id == p)
            .map(|(_, fp)| fp.clone())
    }

    /// Hash a file chosen in the native dialog and compare it with the exports this project
    /// recorded. Reads only; records nothing (it works in review mode). The answer names the
    /// file, never its folder.
    pub fn check_submitted_file(&self, path: &Path) -> Result<Value, csm::ErrorEnvelope> {
        use sha2::{Digest, Sha256};
        let unreadable = || internal("Folio could not read that file.");
        let meta = std::fs::metadata(path).map_err(|_| unreadable())?;
        if !meta.is_file() {
            return Err(unreadable());
        }
        if meta.len() > MAX_SUBMITTED_BYTES {
            return Err(internal("That file is larger than any paper Folio exports."));
        }
        let mut f = std::fs::File::open(path).map_err(|_| unreadable())?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        let mut bytes = 0u64;
        loop {
            let n = f.read(&mut buf).map_err(|_| unreadable())?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            hasher.update(&buf[..n]);
        }
        let sha = hex::encode(hasher.finalize());
        let core = self.core.lock().map_err(|_| stopped())?;
        let db = core.project_db().ok_or_else(no_project)?;
        let check = domain::integrity::submitted_file(db.conn(), &sha)
            .map_err(|_| internal("Could not read the record."))?;
        let file_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(json!({
            "file_name": file_name,
            "bytes": bytes,
            "sha256": check.sha256,
            "matches": check.matches,
            "exports_recorded": check.exports_recorded,
        }))
    }
}

/// The sentences about the record printed on the instructor report's cover: whether the data
/// agrees with it, the checkpoints it holds, the earlier fingerprint last checked, and how to
/// use checkpoints.
pub fn record_notes(conn: &Connection, earlier: Option<&str>) -> Vec<String> {
    let mut notes = Vec::new();
    match domain::integrity::check(conn, domain::migrations::PROJECT) {
        Ok(c) => notes.push(c.sentence()),
        Err(_) => notes.push("The project's data could not be compared with the record.".into()),
    }
    let cps = domain::integrity::checkpoints(conn).unwrap_or_default();
    if cps.is_empty() {
        notes.push("Checkpoints: the student made none in Folio.".into());
    } else {
        let list = cps
            .iter()
            .map(|c| {
                format!(
                    "{} — {} (event {}){}{}",
                    domain::provreport::when(c.at),
                    c.fingerprint,
                    c.events,
                    c.note.as_deref().map(|n| format!(", “{n}”")).unwrap_or_default(),
                    if c.still_in_record {
                        ", still in this record"
                    } else {
                        ", NOT in this record any more"
                    }
                )
            })
            .collect::<Vec<_>>()
            .join("; ");
        notes.push(format!(
            "Checkpoints the student made ({}): {list}. A checkpoint proves something only if you hold its fingerprint from when it was made.",
            cps.len()
        ));
    }
    if let Some(fp) = earlier {
        notes.push(match domain::audit::find_anchor(conn, fp) {
            Ok(a) => match a.found_at {
                Some(n) => format!(
                    "An earlier fingerprint checked in review mode ({fp}) is event {n} of {}: everything up to it is the record that had that fingerprint.",
                    a.events
                ),
                None => format!(
                    "An earlier fingerprint checked in review mode ({fp}) is NOT in this record: it was changed or rebuilt before that point, or the fingerprint is from another project."
                ),
            },
            Err(_) => "An earlier fingerprint could not be compared with the record.".into(),
        });
    }
    notes.push(
        "How to use checkpoints: at milestones (a proposal, a first draft), ask the student for a checkpoint (Folio: Checkpoint for my instructor) and keep the fingerprint. Later, open the project for review in Folio and enter it under Earlier fingerprint. If it is found, the record up to that point is exactly the one that existed then; a record rebuilt or changed before that point cannot contain it."
            .into(),
    );
    notes
}

#[cfg(test)]
mod tests {
    use super::super::{CoreHost, DataDirs, CLOSE_PROJECT, REVIEW_PROJECT};
    use serde_json::{json, Value};

    fn command(
        t: &str,
        payload: Value,
        target: Option<(&str, Option<u64>)>,
        project: Option<&str>,
        n: u8,
    ) -> Value {
        json!({
            "contract_version": "1.0",
            "command_id": format!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7e{n:02x}"),
            "command_type": t,
            "project_id": project,
            "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
            "idempotency_key": null,
            "correlation_id": format!("k{n}"),
            "payload": payload
        })
    }

    /// The whole checkpoint flow: the student checkpoints, works on, exports; the instructor
    /// opens the project for review, finds the checkpoint, checks the submitted file, and the
    /// instructor report says so. A file not exported by Folio does not match.
    #[test]
    fn a_checkpoint_handed_in_is_found_later_and_a_submitted_file_is_matched_to_its_export() {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        let (created, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, None, 1))
            .expect("create");
        let pid = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&pid, None)), None, 2))
            .expect("open");
        let (doc, _) = h
            .execute(command(
                "document.create",
                json!({"name": "Essay"}),
                None,
                Some(&pid),
                3,
            ))
            .expect("doc");
        let did = doc["summary"]["id"].as_str().expect("id").to_string();

        // The student checkpoints: the fingerprint is the record's head before the event.
        let before = h.query("record.verify", &Value::Null).expect("verify");
        let (cp, events) = h
            .execute(command(
                "record.checkpoint",
                json!({ "note": "handed in with the proposal" }),
                None,
                Some(&pid),
                4,
            ))
            .expect("checkpoint");
        assert_eq!(cp["fingerprint"], before["fingerprint"]);
        assert_eq!(cp["events"], before["events"]);
        assert!(events.iter().any(|e| e.event.event_type == "record.checkpointed"));
        let fp = cp["fingerprint"].as_str().expect("fp").to_string();

        // Work goes on; the paper is exported.
        let seg = "seg_01a1cdcbf7cb7a478afc86e0dc7f7ca1";
        h.execute(command(
            "document.save",
            json!({ "body": { "type": "doc", "content": [{ "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": "My argument." }] }] }, "origins": [] }),
            Some((&did, Some(1))),
            Some(&pid),
            5,
        ))
        .expect("save");
        let out = d.path().join("Essay.txt");
        h.export_document_to(&did, export::Format::Text, &out)
            .expect("export");
        let listed = h.query("record.checkpoints", &Value::Null).expect("list");
        assert_eq!(listed[0]["fingerprint"], json!(fp));
        assert_eq!(listed[0]["still_in_record"], json!(true));
        assert_eq!(listed[0]["note"], json!("handed in with the proposal"));

        // The instructor opens the project for review.
        h.execute(command(CLOSE_PROJECT, json!({}), None, None, 6))
            .expect("close");
        h.execute(command(REVIEW_PROJECT, json!({}), Some((&pid, None)), None, 7))
            .expect("review");
        // A checkpoint cannot be made in review mode (nothing is recorded there).
        assert!(h
            .execute(command("record.checkpoint", json!({}), None, Some(&pid), 8))
            .is_err());
        let a = h
            .query("record.anchor", &json!({ "fingerprint": fp }))
            .expect("anchor");
        assert_eq!(a["found_at"], before["events"]);

        // The submitted file matches its recorded export; a re-saved copy does not.
        let r = h.check_submitted_file(&out).expect("check");
        assert_eq!(r["matches"].as_array().map(Vec::len), Some(1), "{r}");
        assert_eq!(r["matches"][0]["paper"], "Essay");
        assert_eq!(r["matches"][0]["format"], "txt");
        assert_eq!(r["matches"][0]["file_name"], "Essay.txt");
        assert_eq!(r["file_name"], "Essay.txt");
        assert!(
            !r.to_string().contains(&*d.path().to_string_lossy()),
            "no folder in the answer"
        );
        let other = d.path().join("Essay (edited).txt");
        let mut changed = std::fs::read(&out).expect("read");
        changed.push(b'\n');
        std::fs::write(&other, changed).expect("write");
        let r = h.check_submitted_file(&other).expect("check");
        assert_eq!(r["matches"], json!([]));
        assert_eq!(r["exports_recorded"], 1);

        // The instructor report says the earlier fingerprint was found and lists the checkpoint.
        let notes = {
            let core = h.core.lock().expect("core");
            let db = core.project_db().expect("db");
            super::record_notes(db.conn(), h.anchor_for(core.open_project_id()).as_deref())
        };
        let all = notes.join("\n");
        assert!(
            all.contains(&format!("({fp}) is event {}", before["events"])),
            "{all}"
        );
        assert!(
            all.contains("Checkpoints the student made (1)") && all.contains("still in this record"),
            "{all}"
        );
        assert!(all.contains("agrees with the record"), "{all}");
        let (_, pdf) = h.export_instructor_report(&did).expect("instructor report");
        assert!(pdf.starts_with(b"%PDF"));
        // Reviewing changed nothing.
        assert_eq!(
            h.query("record.checkpoints", &Value::Null)
                .expect("list")
                .as_array()
                .map(Vec::len),
            Some(1)
        );
    }

    #[test]
    fn an_unknown_fingerprint_is_reported_as_not_in_the_record() {
        let d = tempfile::tempdir().expect("tempdir");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        let (created, _) = h
            .execute(command("project.create", json!({"name": "P"}), None, None, 1))
            .expect("create");
        let pid = created["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&pid, None)), None, 2))
            .expect("open");
        let core = h.core.lock().expect("core");
        let db = core.project_db().expect("db");
        let notes = super::record_notes(db.conn(), Some(&"ab".repeat(32))).join("\n");
        assert!(notes.contains("is NOT in this record"), "{notes}");
        assert!(notes.contains("the student made none"), "{notes}");
    }
}

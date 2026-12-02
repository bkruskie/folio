//! The originality check in the host (ADR-0044).
//!
//! * Every accepted `document.save` (and restore) queues a check of that paper (`originality.check` task, one
//!   waiting per paper), which re-matches only the passages that changed.
//! * The window may ask for a check (`originality.check`), read the stored report
//!   (`originality.report`) and the instructor's section (`originality.export`).
//! * `originality.meaning`: meaning-level matches by the embedding model assigned in Models,
//!   computed outside the core lock, labelled with the model and never counted with the word
//!   matches. Without an embedding model it says so and returns nothing.

use csm::{CommandEnvelope, ErrorCode, ErrorEnvelope, EventDelivery, MeaningReport};
use domain::{documents, originality, retrieval};
use inference::http::Cancel;
use serde_json::{json, Value};

use super::{encode, internal, no_project, stopped, CoreHost};

/// Check a paper now (window → host). Payload `{ document_id }`.
pub const CHECK: &str = originality::TASK;
/// Meaning-level matches (window → host). Payload `{ document_id, threshold? }`.
pub const MEANING: &str = "originality.meaning";

/// Source passages embedded at most per request (the rest on the next one).
const MAX_EMBED: usize = 2_000;

fn refuse(s: &str) -> ErrorEnvelope {
    ErrorEnvelope::new(ErrorCode::ValidationPayload, s, "originality")
}

fn document_arg(v: &Value) -> Result<String, ErrorEnvelope> {
    v["document_id"]
        .as_str()
        .filter(|s| s.parse::<csm::Id<csm::kinds::Document>>().is_ok())
        .map(str::to_string)
        .ok_or_else(|| refuse("Which paper?"))
}

impl CoreHost {
    pub(super) fn originality_command(
        &self,
        cmd: &CommandEnvelope,
    ) -> Option<Result<(Value, Vec<EventDelivery>), ErrorEnvelope>> {
        match cmd.command_type.as_str() {
            documents::SAVE | documents::RESTORE | documents::RESTORE_PASSAGE => Some((|| {
                let (r, mut events) = self.run(cmd)?;
                if let Some(doc) = cmd.target.as_ref().map(|t| t.record_id.clone()) {
                    match self.queue_check(&doc, &cmd.correlation_id) {
                        Ok(more) => events.extend(more),
                        // The save stands; the check simply runs on the next save or request.
                        Err(e) => tracing::warn!(error = %e.summary, "originality check not queued"),
                    }
                }
                Ok((r, events))
            })()),
            CHECK => Some((|| {
                let doc = document_arg(&cmd.payload)?;
                let events = self.queue_check(&doc, &cmd.correlation_id)?;
                Ok((json!({ "queued": true }), events))
            })()),
            MEANING => Some(self.meaning(cmd).map(|r| (r, Vec::new()))),
            _ => None,
        }
    }

    fn queue_check(&self, doc: &str, correlation: &str) -> Result<Vec<EventDelivery>, ErrorEnvelope> {
        let events = {
            let mut core = self.core.lock().map_err(|_| stopped())?;
            let project = core.open_project_id().ok_or_else(no_project)?;
            originality::enqueue(core.app_db().conn(), project, doc, correlation)
                .map_err(|_| internal("Could not queue the originality check."))?;
            self.drain_locked(&mut core)
        };
        self.poke();
        Ok(events)
    }

    pub(super) fn originality_query(&self, name: &str, args: &Value) -> Option<Result<Value, ErrorEnvelope>> {
        Some(match name {
            "originality.report" => (|| {
                let doc = document_arg(args)?;
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    originality::report(db.conn(), &doc)
                        .map_err(|_| internal("Could not read the originality check."))?,
                )
            })(),
            "originality.export" => (|| {
                let doc = document_arg(args)?;
                let core = self.core.lock().map_err(|_| stopped())?;
                let db = core.project_db().ok_or_else(no_project)?;
                encode(
                    originality::rendered(db.conn(), &doc)
                        .map_err(|_| internal("Could not write the report."))?
                        .ok_or_else(|| refuse("Run the originality check first."))?,
                )
            })(),
            _ => return None,
        })
    }

    fn meaning(&self, cmd: &CommandEnvelope) -> Result<Value, ErrorEnvelope> {
        let doc = document_arg(&cmd.payload)?;
        let threshold = cmd.payload["threshold"]
            .as_f64()
            .filter(|t| (0.5..=0.99).contains(t))
            .unwrap_or(originality::MEANING_THRESHOLD);
        let (project, role, sentences) = {
            let core = self.core.lock().map_err(|_| stopped())?;
            let project = core.open_project_id().ok_or_else(no_project)?;
            let db = core.project_db().ok_or_else(no_project)?;
            let sentences = originality::meaning_sentences(db.conn(), &doc)
                .map_err(|_| internal("Could not read the paper."))?
                .ok_or_else(|| refuse("That paper is not in this project."))?;
            (project, Self::embedding_role(&core)?, sentences)
        };
        let none = |note: String| {
            encode(MeaningReport {
                document_id: doc.clone(),
                model: None,
                note: Some(note),
                threshold,
                matches: Vec::new(),
            })
        };
        let Some(role) = role else {
            return none("No embedding model is assigned in Models, so meaning-level matching was not run. The word matches above do not depend on it.".into());
        };
        let e = match self.embedder(&role) {
            Ok(e) => e,
            Err(why) => return none(format!("The embedding model could not be used ({why}).")),
        };
        let cancel = Cancel::new();
        let conn = self.project_conn(project)?;
        let failed = |_| internal("Could not read or store the passage vectors.");
        let key = e.key();
        let (todo, _) = retrieval::missing(&conn, &key, &[], MAX_EMBED).map_err(failed)?;
        for chunk in todo.chunks(inference::embed::MAX_BATCH) {
            let texts: Vec<String> = chunk.iter().map(|(_, t)| t.clone()).collect();
            match e.embed(&texts, &cancel) {
                Ok(vs) => {
                    let items: Vec<(String, Vec<f32>)> =
                        chunk.iter().map(|(d, _)| d.clone()).zip(vs).collect();
                    retrieval::store(&conn, &key, &items).map_err(failed)?;
                }
                Err(why) => return none(format!("The embedding model could not be used ({why}).")),
            }
        }
        let mut sentence_vectors = Vec::with_capacity(sentences.len());
        for chunk in sentences.chunks(inference::embed::MAX_BATCH) {
            let texts: Vec<String> = chunk.iter().map(|(_, s)| s.clone()).collect();
            match e.embed(&texts, &cancel) {
                Ok(vs) if vs.len() == texts.len() => sentence_vectors.extend(vs),
                Ok(_) => return none("The embedding model did not return one vector per sentence.".into()),
                Err(why) => return none(format!("The embedding model could not be used ({why}).")),
            }
        }
        let passages = retrieval::all_passages(&conn, &[]).map_err(failed)?;
        let vectors = retrieval::vectors(&conn, &key).map_err(failed)?;
        encode(originality::meaning_report(
            &doc,
            &e.label(),
            &sentences,
            &sentence_vectors,
            &passages,
            &vectors,
            threshold,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CoreHost, DataDirs};
    use serde_json::{json, Value};

    fn command(
        t: &str,
        payload: Value,
        target: Option<(&str, Option<u64>)>,
        n: u8,
        project: Option<&str>,
    ) -> Value {
        json!({
            "contract_version": "1.0",
            "command_id": format!("cmd_01a1cdcbf7cb7a478afc86e0dc7f7d{n:02x}"),
            "command_type": t,
            "project_id": project,
            "target": target.map(|(id, rev)| json!({ "record_id": id, "expected_revision": rev })),
            "idempotency_key": null,
            "correlation_id": format!("o{n}"),
            "payload": payload
        })
    }

    fn settle(h: &CoreHost) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        loop {
            let tasks = h.query("tasks.list", &Value::Null).expect("tasks");
            let busy = tasks.as_array().is_some_and(|t| {
                t.iter()
                    .any(|t| t["state"] == "queued" || t["state"] == "running")
            });
            if !busy || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.drain();
    }

    #[test]
    fn a_save_from_the_window_queues_the_check_and_the_report_can_be_read_and_exported() {
        let d = tempfile::tempdir().expect("tmp");
        let h = CoreHost::open(&DataDirs::under(d.path())).expect("open");
        let ex: domain::assets::Extractor = std::sync::Arc::new(|path: &std::path::Path, media: &str| {
            let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
            let (text, segs) = extractor::extract(media, &bytes)?;
            Ok(domain::assets::Extracted {
                text,
                segments: segs.into_iter().map(|s| (s.text, s.locator)).collect(),
                ..Default::default()
            })
        });
        h.start_background(std::sync::Arc::new(|| {}), ex)
            .expect("background");
        let (p, _) = h
            .execute(command("project.create", json!({"name": "Essay"}), None, 1, None))
            .expect("create");
        let pid = p["id"].as_str().expect("id").to_string();
        h.execute(command("project.open", json!({}), Some((&pid, None)), 2, None))
            .expect("open");
        let file = d.path().join("article.txt");
        let words =
            "Tidal marshes trap sediment faster than any engineered barrier yet built along the coast.";
        std::fs::write(&file, format!("{words}\n")).expect("w");
        h.import_paths(vec![file]).expect("import");
        settle(&h);

        let (doc, _) = h
            .execute(command(
                "document.create",
                json!({"name": "Paper"}),
                None,
                3,
                Some(&pid),
            ))
            .expect("doc");
        let doc = doc["summary"]["id"].as_str().expect("id").to_string();
        let seg = csm::Id::<csm::kinds::Segment>::new().to_string();
        let body = json!({ "type": "doc", "content": [
            { "type": "paragraph", "attrs": { "segmentId": seg }, "content": [{ "type": "text", "text": words }] } ] });
        h.execute(command(
            "document.save",
            json!({ "body": body, "origins": [] }),
            Some((&doc, Some(1))),
            4,
            Some(&pid),
        ))
        .expect("save");
        settle(&h);
        let r = h
            .query("originality.report", &json!({ "document_id": doc }))
            .expect("report");
        assert_eq!(r["revision"], json!(2), "{r}");
        assert_eq!(r["stale"], json!(false));
        assert_eq!(r["matches"][0]["kind"], json!("exact"));
        assert_eq!(r["matches"][0]["judgement"], json!("not_cited"));
        assert_eq!(r["matches"][0]["place"]["name"], json!("article.txt"));
        let md = h
            .query("originality.export", &json!({ "document_id": doc }))
            .expect("export");
        assert!(md["markdown"]
            .as_str()
            .expect("md")
            .contains("Originality check — Paper"));
        // The window can ask again; a malformed paper id is refused.
        h.execute(command(
            "originality.check",
            json!({ "document_id": doc }),
            None,
            5,
            Some(&pid),
        ))
        .expect("queued");
        assert!(h
            .execute(command(
                "originality.check",
                json!({ "document_id": "x" }),
                None,
                6,
                Some(&pid)
            ))
            .is_err());
        // No embedding model assigned: meaning-level matching says so and finds nothing.
        let (m, _) = h
            .execute(command(
                "originality.meaning",
                json!({ "document_id": doc }),
                None,
                7,
                Some(&pid),
            ))
            .expect("meaning");
        assert!(m["model"].is_null());
        assert!(m["note"].as_str().expect("note").contains("No embedding model"));
        assert_eq!(m["matches"], json!([]));
        settle(&h);
        h.stop_background();
    }
}

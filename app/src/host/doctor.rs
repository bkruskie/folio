//! `models.doctor {model_id}`: a registered model's readiness in plain words. The header and the
//! paired projector's header are read again from disk now (bounded, safe code), and the bundled
//! runtime's files are checked against its build record; nothing is loaded or run.

use std::path::Path;

use csm::{kinds, ErrorCode, ErrorEnvelope, Id};
use domain::{models, vision};
use inference::doctor::{self, Input, ProjectorFacts, Report};

use super::internal;
use crate::models::ModelRuntime;

pub(super) fn examine(
    app: &rusqlite::Connection,
    runtime: &ModelRuntime,
    id: Id<kinds::ModelProfile>,
) -> Result<Report, ErrorEnvelope> {
    let m = models::get(app, id)
        .map_err(|_| internal("Could not read the model list."))?
        .ok_or_else(|| {
            ErrorEnvelope::new(
                ErrorCode::NotFoundRecord,
                "That model is not registered.",
                "query",
            )
        })?;
    let header = inference::gguf::read(Path::new(&m.summary.path));
    let projector = vision::projector(app, id)
        .map_err(|_| internal("Could not read the model's projector."))?
        .map(|p| ProjectorFacts {
            file_state: models::file_state(&p.path, p.file_size, p.file_mtime_ms),
            header: inference::gguf::read_projector(Path::new(&p.path)),
        });
    Ok(doctor::examine(&Input {
        file_state: m.summary.file_state,
        header,
        projector,
        runtime: runtime.facts(),
        default_context: models::DEFAULT_CONTEXT,
        memory_available: runtime::hardware::memory_available(),
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use crate::host::{CoreHost, DataDirs};
    use crate::models::{built_manifest, locate_server, ModelRuntime};

    #[test]
    fn the_doctor_reads_a_registered_model_again_and_the_bundled_runtime() {
        let d = tempfile::tempdir().expect("tmp");
        let h = CoreHost::open(&DataDirs::under(&d.path().join("data")))
            .expect("open")
            .with_runtime(ModelRuntime::new(
                locate_server(None),
                built_manifest(),
                d.path().to_path_buf(),
            ));
        let tiny =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/test-model/tiny-llama.gguf");
        let copy = d.path().join("tiny.gguf");
        std::fs::copy(&tiny, &copy).expect("copy");
        let (out, _) = h.register_model_path(&copy).expect("register");
        let id = out["id"].as_str().expect("id").to_string();

        let r = h
            .query("models.doctor", &json!({ "model_id": id }))
            .expect("doctor");
        let st = |r: &Value, id: &str| {
            r["checks"]
                .as_array()
                .expect("checks")
                .iter()
                .find(|c| c["id"] == id)
                .map(|c| c["status"].as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };
        assert_eq!(st(&r, "header"), "ok", "{r:#}");
        assert_eq!(st(&r, "chat_template"), "ok");
        // The runtime bundled with this build, its files checked against the build record.
        assert_eq!(st(&r, "runtime"), "ok", "{r:#}");
        assert!(r["checks"].to_string().contains("0c1e57098"));
        assert!(r["works"][0].as_str().expect("works").starts_with("Writing help"));
        assert!(r["wont"].to_string().contains("no vision projector"));

        // The file is damaged after registering: the doctor reads it again and says so.
        let bytes = std::fs::read(&copy).expect("read");
        std::fs::write(&copy, &bytes[..48]).expect("truncate");
        let r = h
            .query("models.doctor", &json!({ "model_id": id }))
            .expect("doctor");
        assert_eq!(st(&r, "file"), "fail");
        assert_eq!(st(&r, "header"), "fail");
        assert_eq!(r["works"], json!([]));
        assert!(h
            .query(
                "models.doctor",
                &json!({ "model_id": "mdl_01a1cdcbf7cb7a478afc86e0dc7f7ca1" })
            )
            .is_err());
    }
}

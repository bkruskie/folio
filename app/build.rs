fn main() {
    // The local model server's manifest (tools/build_llama_server.py) is compiled in, so the app
    // verifies the server's files against what this build was made with, never against a file
    // that could be replaced next to them (ADR-0022).
    let manifest = std::path::Path::new("resources/llama/manifest.json");
    println!("cargo:rerun-if-changed=resources/llama/manifest.json");
    if let Ok(text) = std::fs::read_to_string(manifest) {
        let v: serde_json::Value = serde_json::from_str(&text).expect("llama manifest is JSON");
        println!(
            "cargo:rustc-env=FOLIO_LLAMA_MANIFEST={}",
            serde_json::to_string(&v).expect("json")
        );
    } else {
        println!("cargo:warning=app/resources/llama is missing: this build has no local model server (run tools/build_llama_server.py)");
    }
    // Only these app commands exist; each must also be granted in capabilities/main.json.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "execute_command",
            "query",
            "import_dialog",
            "add_model_dialog",
            "open_models_folder",
            "export_source_json_dialog",
            "export_sources_dialog",
            "export_document_dialog",
            "export_package_dialog",
            "import_package_dialog",
            "review_package_dialog",
            "document_pages",
            "import_package_unlock",
            "import_package_cancel",
            "back_up_now",
            "restore_backup",
            "identify_file_dialog",
            "check_submitted_file_dialog",
            "pick_label_image",
            "pick_projector_dialog",
            "smoke_import_fixture",
            "journey_import",
            "capture_set_enabled",
            "capture_pairing_code",
            "app_ready",
            "smoke_report",
            "assistant_ask",
            "test_model_role",
            "code_run",
            "choose_lake_project",
            "writing_check",
            "pick_reference_pack",
            "reference_cite",
            "handoff_pass_dialog",
            "handoff_receive_dialog",
            "handoff_receive_unlock",
            "handoff_decide",
            "handoff_cancel",
            "person_new_key",
            "member_replace_key",
            "handoff_merge_plan",
            "handoff_merge",
            "feedback_export_dialog",
            "feedback_pdf_dialog",
            "feedback_open_dialog",
            "insert_picture_dialog",
            "feedback_open_unlock",
            "feedback_open_cancel",
            "class_review_dialog",
            "class_review_cancel",
            "class_review_close",
            "class_submitted_dialog",
            "class_review_open",
            "group_act",
        ]),
    ))
    .expect("tauri build script");
}

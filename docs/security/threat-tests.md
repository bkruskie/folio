# Threat table → tests

Each threat Folio defends against, the mitigation, and the test that proves it. Rows carried over
from Blueprint keep their tests where the code came across; rows whose tests stayed in Blueprint
(the run loop, approvals, Brains) are listed as open until Folio's assistant has its own.

| Threat | Mitigation | Test(s) |
|---|---|---|
| Malformed or hostile PDF | Parsing only in the sandboxed extractor process with limits | `crates/extractor/tests/extractor.rs` `random_bytes_never_panic_the_extractor`, `across_the_process_boundary_with_limits`; `crates/extractor/tests/pdf.rs` `damaged_pdfs_never_crash_the_parent` |
| Invalid JSON posing as a source | Checked, never repaired; refused with line and column | `crates/extractor/tests/extractor.rs` `json_is_checked_and_kept_exactly_as_written` |
| Hostile model file | Parsed defensively; loaded only inside the llama-server child | `crates/inference/tests/gguf.rs` (all) |
| Another local process calling the model server | Loopback only, random port, per-launch key | `crates/inference/tests/server.rs` |
| Cross-project leakage | The core resolves the project itself | `crates/domain/tests/project.rs` `a_tampered_project_id_is_refused_with_no_side_effect`; `crates/domain/tests/pipeline.rs` `tampered_project_id_is_rejected_with_no_side_effect` |
| The assistant deciding for the student | Assistant granted proposals only; accept, reject, verify, capture and edit are the student's | `crates/domain/tests/research.rs` `the_assistant_proposes_and_only_words_really_in_the_source_can_be_accepted`, `detected_details_fill_gaps_only_and_only_the_student_verifies`; `crates/domain/tests/pipeline.rs` `deny_by_default_and_the_assistant_cannot_use_user_only_commands` |
| A made-up quotation | Words searched for in the stored text; not found can never be accepted (also a CHECK constraint) | `crates/domain/tests/research.rs` `the_assistant_proposes_and_only_words_really_in_the_source_can_be_accepted` |
| Invented source details | Missing fields stay missing; file/fetched values only from Folio itself, never overwrite typed ones | `crates/domain/tests/research.rs` `a_source_says_what_is_missing_and_never_fills_it_in`, `detected_details_fill_gaps_only_and_only_the_student_verifies` |
| Rewriting evidence or the record | Evidence words and origin fixed by triggers; audit append-only; record is a hash chain | `crates/domain/tests/research.rs` `evidence_words_cannot_be_rewritten_or_deleted_even_by_direct_sql`, `the_record_is_a_hash_chain_that_shows_where_it_was_tampered_with` |
| Unexpected network traffic | No HTTP client of Folio's own; model server on 127.0.0.1 only; CSP allows only Folio; no network/shell/fs permission | `app/tests/network.rs` (all three tests) |
| Path traversal or symlink tricks on import | Absolute paths only; links refused, not followed; bytes copied into the content store | `crates/domain/tests/assets.rs` `the_import_request_itself_is_checked`, `a_symlink_to_a_file_elsewhere_is_refused_not_followed` |
| Window naming files on disk | Paths come only from native dialogs and drag-drop, in Rust | `app/src/host.rs` `the_window_cannot_import_paths_but_trusted_code_can_and_search_follows`, `the_window_cannot_register_a_model_path` |
| Supply chain | Locked dependencies; `cargo-deny` and `npm audit` in CI; llama.cpp and PDFium pinned by hash | CI job `linux` |
| Editing the tables reports read (AI sessions, passage origins, the paper's text, runs, captures, evidence) outside Folio | Compared with the hash-chained events; saves record the paper text's SHA-256; reports say "intact" only when both agree (audit 2026-12) | `crates/domain/tests/integrity.rs` (all) |
| A record rebuilt from scratch, extended or cut short | Anchors: an earlier fingerprint held elsewhere must still be in the record (`record.anchor`, review banner) | `crates/domain/tests/integrity.rs` `an_earlier_fingerprint_anchors_everything_before_it` |
| A planted trigger or removed guard in someone else's `.folio` file | The packaged database's structure must be exactly Folio's; `trusted_schema=OFF` | `crates/domain/tests/packages.rs` `a_package_database_with_a_planted_or_missing_trigger_is_refused` |
| Code that writes outside its run (start-up files that later run with the network) | Landlock confines writes to the run's folder (Linux); recorded as `files_confined` | `crates/runtime/tests/sandbox.rs` `a_run_writes_only_inside_its_own_folder` |
| A new command or grant widening what the window can reach | Reviewed table of every command, its actors and window reach | `app/src/host/policy_audit.rs` (all) |
| Review mode written to through a host-only path | Host-only paths check review too | `app/src/host.rs` `typing_is_journaled_offered_back_exports_are_recorded_and_review_changes_nothing` |
| Prompt injection inside a source | Passages numbered and framed as data; answers in a checked form (quotes found word for word, unsupplied passages refused); the assistant only proposes (ADR-0033). It can still steer an answer's wording, which stays labelled and unverified | `crates/domain/tests/assistant.rs` `retrieval_numbers_passages_as_data_and_the_prompt_says_so`, `fabricated_quotes_and_unsupplied_passages_are_caught_and_labels_kept` |
| Secrets in logs after a model run | Prompts and answers never reach llama-server's log (pinned build, verbosity 4); log redaction itself is tested in `crates/obs` | `crates/inference/tests/server.rs` `prompts_and_answers_never_reach_the_server_log`; `crates/obs` tests |

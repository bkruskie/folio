# Folio

**Research. Reason. Record.** A local, offline academic research and writing studio. Students
research, write and get help from a local AI, and Folio keeps a transparent, verifiable record of
how the paper was made: every source, every quotation's exact place, and what the AI did.

Free and open source under the [MIT licence](LICENSE).

**Status:** early. The trusted core, the research store and the desktop shell run and are tested;
the full editor, citations in the paper, the assistant and the provenance views are next. See
[`STATUS.md`](STATUS.md) for exactly what exists and how it was verified.

## Where the code came from

Folio's foundation was taken from Blueprint (same owner), then renamed and reshaped for Folio:
the command pipeline, audit log, storage and migrations, sandboxed extraction (PDFium), the
pinned local model server (llama.cpp), file import, search, settings, and the desktop shell.
Blueprint's Brains, Cortex, run/approval loop, graph and code intelligence were left behind.
Folio's own research store (ADR-0023) and hash-chained record (ADR-0024) are new.

## Layout

```
crates/
  csm/        Shared types: typed IDs, envelopes, error codes, research records (types only)
  storage/    SQLite with migrations and backup-before-migrate; content-addressed blob store
  obs/        Local JSON logging with redaction and rotation
  runtime/    Supervised child processes with limits (the extractor, the model server)
  extractor/  Text extraction: plain text, Markdown, JSON, PDF (PDFium) with exact locators
  inference/  The pinned local llama-server: verification, supervision, adapter, GGUF reader
  domain/     Trusted core: command pipeline, authorization, audit (hash chain), projects,
              import, search, models, settings, tasks, research store (sources, evidence)
app/          Desktop shell (Tauri 2): hosts the UI and the core in-process
ui/           React UI: Folio workspace, data clients, components, motion, generated contracts
docs/adr/     Architecture decision records
tools/        Pinned PDFium fetch, pinned llama-server build, tiny test model
```

## Build and test

Requires Rust 1.90+ and Node 22+. On Linux, also the WebKitGTK and GTK development packages
(`libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev`).

```
python3 tools/fetch_pdfium.py           # pinned PDFium, hash-checked (Windows and Linux so far)
python3 tools/build_llama_server.py     # pinned llama-server (needed for the inference tests)
python3 tools/make_test_model.py        # tiny random-weight test model
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                  # also regenerates ui/src/contracts
cd ui
npm ci
npm run typecheck
npm run check                           # colour contrast + motion guard
npm test
npm run build
```

Run the desktop app: `npm run app:dev` in `ui/`. Self-test the built app:
`folio --smoke-test report.json` (temporary data folder; settings, the project lifecycle and a
real text + PDF import through the real window; exits 0 on success).

Interface only, in a browser: `npm run dev` in `ui/`. The core is not connected there, and the
window says so rather than showing anything invented.

## Principles enforced in code

- Every state change goes through `domain::Core::execute`: deny by default, actor from the
  session only, project scope resolved by the core, idempotency, one transaction, outbox events,
  and one audit row per event in the same transaction.
- The assistant may propose; only the student accepts, rejects, verifies or changes the paper.
- Nothing about a source is invented; missing details stay missing and are listed.
- A quotation's words come from the stored original, with page, lines and characters.
- The record is append-only and hash-chained: tampering with it is detected and located.
- Logs never contain prompts, record text, file paths or e-mail addresses.
- Folio makes no network requests of its own. Anything that goes online will be started by the
  student, visible and recorded, and switched off by strict isolation.

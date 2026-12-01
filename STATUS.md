# Status (2026-12-01)

**Totals:** 56 Rust test binaries passing (`cargo test --workspace`, Linux), clippy clean with `-D warnings`; 74 UI tests; UI typecheck, contrast and motion checks pass; release desktop self-test passed.

Only what was actually run is marked done. "Linux" means verified in the Linux cloud workspace.
Windows and macOS have not been run yet for Folio (Blueprint's Windows CI history does not count).

## Foundation taken from Blueprint and reshaped

| Part | State | Verified | Tests |
|---|---|---|---|
| `csm` types | **Done**: renamed; Brain, DIARREA, approval, knowledge, report and graph types removed; actors are `user`, `system`, `assistant`; Folio record kinds (source, evidence, citation, note, concept, question, AI session, suggestion) | Linux | 84 |
| `storage`, `obs`, `runtime` | **Done**: unchanged apart from names | Linux | storage 15, obs 4, runtime 2 + 9 limits (+ Windows-only) |
| `extractor` | **Done**: text, Markdown, PDF (pinned PDFium 7999), and **JSON** (checked, kept exactly as written) | Linux | 6 + 6 PDF |
| `inference` | **Done**: pinned llama-server build (CPU), verification, supervision, adapter, GGUF reader | Linux, real server, tiny model | 33 (7 unit + 26 against the real server) |
| Command pipeline, authorization, outbox, idempotency | **Done**: Brain scope and approval receipts removed; the assistant may only propose | Linux | pipeline 13 |
| Projects, tasks, scheduler, settings, models, search, file import, File Intelligence | **Done**: one database per project (files, text and search moved from Brains into the project) | Linux | assets 13, project 14, models 11, tasks 7, settings 7, search 5, domain unit 11 |
| Audit log | **Done + new**: hash chain (ADR-0024), `verify_chain` finds the first altered row | Linux | tamper test |
| Desktop shell (Tauri 2) | **Done**: Folio queries (`sources.list`, `evidence.list`, `record.verify`, `asset.json`), JSON export dialog; Blueprint-only commands removed | Linux (WebKitGTK, real window) | 15 host + network + manifest |
| Backup and restore rehearsal | **Done**: whole-folder copy and delete → restore, rewritten for Folio's content; record chain verified after the copy | Linux | 1 (end to end) |
| Desktop self-test | **Passed**: `folio --smoke-test` in a real window (Xvfb): settings with live event, project lifecycle with typed delete and restore, a Markdown and a PDF imported through the trusted path and extracted in the sandboxed child, search hit with an exact locator | Linux | report kept in CI artifacts |

## New for Folio

| Part | State | Tests |
|---|---|---|
| Research store (ADR-0023) | **Done, first slice**: sources with per-field origin and verification, missing fields listed per kind (APA 7 core elements), DOI/ISBN/date checks; evidence captured by position (exact by construction, page and lines), observations, assistant proposals searched word for word, decisions with reasons; evidence words fixed by triggers | 8 integration + 3 unit (in the 11 above) |
| Claims (ADR-0027) | **Done, first slice**: eleven kinds (quotation … hypothesis/conjecture, argument, observation), rules enforced on writing (exact quotations, evidence for source kinds, two sources for a synthesis), supports/challenges/qualifies/rests-on links, assistant suggestions that count for nothing until accepted, observed/declared/suggested basis, computed standing (contested, unanswered challenges, tentative, gaps in words); UI panel to add claims and see their standing | 3 integration (in research suite) + UI |
| Process record and learning (ADR-0028) | **Done, first slice**: work sessions from activity heartbeats (kind only, never content) with a configurable idle threshold, so idle gaps are never counted; pause/resume recording, always disclosed with its length, nothing recorded while paused; student-marked and record-found milestones; research activity (opened, pages, highlights, set aside with reason, compared); learning record (positions, reflections, corrected misconceptions, concepts with kept earlier definitions, questions, self-checks — never graded; the assistant can only suggest a change of position, the student decides); timeline = the record in order; traces evidence → file → source → claims (editor/assistant tables read when present, else said); deterministic AI usage statement and provenance report (Markdown/HTML, unknown stays "not reported", record fingerprint); Project Insights UI and status-bar recording control | 10 integration + 2 unit + 7 UI |
| JSON (ADR-0025) | **Done**: `.json` import; any source exported as `folio.source/1` JSON with every passage's page, lines and characters | extractor + host |
| Folio Capture (ADR-0029) | **Done, first slice**: MV3 extension (page, selection, snip; visible text only; detected citation details); loopback-only, opt-in, paired receiver; sealed PDF snapshot through the import pipeline with a text layer and page locators; `web_page` source with fetched details; selection proposed as evidence; `capture::source_for_url` for paste matching. Not yet run in a real browser | domain 4 unit + 3 integration, app 4, UI 3, extension 10 (node) |
| Workspace UI | **First slice**: projects (create, open, close), sources list, reader by page, select a passage → save as quote, paraphrase or statistic at its exact place, evidence list with checks, record status; browser preview says the core is absent | 36 UI tests incl. axe; selection → exact characters |
| Project files, encryption, backups (ADR-0030) | **Done**: one `.folio` file per project (SQLite container, per-file SHA-256, record chain checked), export/open through native dialogs only, optional password (Argon2id + ChaCha20-Poly1305), refusal of damaged, altered, forged or newer packages with nothing written, imports never overwrite, duplicate; automatic backups with schedule, retention, verify and restore-as-new; strict network isolation setting and `network.status` indicator; macOS PDFium pins and CI job (macOS not yet run) | domain 7, host 4 + 1, network +1, UI 9 |
| Paper editor and writing provenance (ADR-0031) | **Done, first slice**: documents per project (tabs, rename, archive, settings), ProseMirror contract validated by the core (citations must point at real claims/evidence/sources), segment diff into created/edited/moved/split/merged/deleted history with declared paste origins, versions with snapshots every 20 and exact rebuild, restore as a new version; TipTap (MIT) page with toolbar, Cite… / quote-and-cite, footnotes, page breaks, tables, find, undo/redo, truthful autosave, passage history and versions panels; journey run against the real core (`ui/e2e/paper.mjs`) | domain 4 integration + 2 unit, UI 9 |
| Citations and export (ADR-0032) | **Done, first slice**: `cite` engine (APA 7 in depth, MLA 9, Chicago 17 author-date and notes, IEEE) with rich-text runs and missing fields in words; six-step check per citation (relevance is the student's alone; the assistant only suggests) with findings and fixes; reference lists; Markdown/HTML verification report; DOCX, PDF, HTML, Markdown and text export (APA student layout, footnotes, tables, images) via a save dialog; Citation check view with reference preview | cite 33, domain 3 unit + 6 integration, export 13 (DOCX XML, PDF via PDFium), host 1, UI 3 |
| Professional exports (ADR-0037) | **Done**: PDF embeds Source Serif 4 (OFL, subsetted CIDFontType2 + ToUnicode; Latin, Greek, Cyrillic print, other scripts extract), footnotes and Chicago notes at the foot of their page (long notes continue), DOI/URL links as PDF link annotations and DOCX hyperlinks, DOCX lists via Word numbering (nested, restarting), PNG with alpha, palette transparency and 16-bit in PDF (SMask), per-style running heads (APA number only, MLA "Surname N", Chicago unnumbered title page) | export 26 (PDFium text, positions, links, pixels; DOCX XML) |
| Local assistant (ADR-0033) | **Done, first slice**: one adapter trait over the built-in llama.cpp runtime, Ollama and LM Studio, loopback only (any other address refused); role assignment in settings; recorded sessions (`ai_sessions`, `ai_messages`) with mode, model, every prompt, the exact passages supplied (digest-checked against the project), full response, tokens only as reported; grounded answers as constrained JSON with labels, checked by Folio (quotes word for word, unsupplied passages refused, "not found in your sources"); suggestion lifecycle as audited steps; assistant may only propose (`evidence.propose`, `claim.suggest_kind`, `claim.propose_link`); deleting a session removes contents and keeps `ai.session.deleted`; Assistant and Models panels. Not yet run against a real Ollama/LM Studio | inference 4, domain 9 + 1, host 2, UI 3 |
| Glass Screen (ADR-0034) | **Done, first slice**: PNG/JPEG/WebP sources (content-checked, decoded only in the limited child, thumbnails); PDF figure regions and page drawing; local Tesseract OCR as its own limited child (pictures; scanned PDFs with page locators; `text_origin` marked; "OCR unavailable" when absent); vision projector (`--mmproj`) per model via native dialog and picture input to the pinned server; figure evidence with Visible (Folio) / Model reads (assistant, append-only, suggested) / Your description (student) kept apart; only a confirmed, visible number backs a statistic; viewer with region select, figure panel, "Ask Glass Screen" disabled with reason. Not yet run against a real vision model | extractor 6, domain 5, inference 4, app 3 + 1, UI 4 |
| Integration of the four modules (ADR-0035) | **Done**: honest token totals (reported only, unreported exchanges and sessions named), Glass Screen readings as `vision` assistant sessions and in the AI statement, suggestion outcomes; "Insert into paper" → `ai_inserted` origin → `ai.suggestion.incorporated` with the real segment id on save; pasted URLs matched to captured sources by the core; Capture receiver in `network.status` and the offline indicator; record count refreshes on every event. Host Glass Screen path not yet run against a real vision model | domain +4 (assistant 2, vision 1, capture paste), host network +1, UI +4 |
| Research maps (ADR-0036) | **Done, first slice**: `domain::maps` builds the evidence map (claims ↔ evidence ↔ sources with supports/challenges/qualifies/rests-on, basis on every edge, suggestions dashed and never counted, contested/unanswered/gaps from standing, unused evidence), argument map (claims by kind, claim links), source map (paper headings → sources via direct, evidence or claim citations; uncited sources shown) and contribution timeline (writing by declared origin, never guessed; imports, evidence, AI sessions, milestones, work sessions); read-only host queries `maps.*`; Maps view beside Project insights with four tabs, own deterministic SVG layout, keyboard navigation, nodes open the claim, passage, source or section | domain 5 integration, host 1, UI 9 (incl. axe, contrast) |

## Not done yet (in order)

Wave 2, in progress on agent branches: wiring the parts together (AI statement from real
sessions, Glass Screen readings as assistant sessions, inserting accepted suggestions, paste
matching, Capture in the network indicator); evidence/argument/source maps and the contribution
timeline; export polish (embedded fonts, footnotes per page, links, Word numbering, PNG alpha);
Folio design tokens, dark theme, writing mode and resizable panels.

Then:
1. Editor: comments and annotations, images and captions from figure evidence, title-page settings UI, track changes.
2. Real-model runs: the assistant against a real GGUF, Ollama and LM Studio; Glass Screen with a real vision model and projector; streaming and cancel.
3. Embedding-based retrieval for the assistant (search is word matching today).
4. Mixed PDFs (some scanned pages) read page by page with OCR.
5. Source viewer annotations/highlights; source-inspection events (pages viewed, set aside).
6. Instructor viewer (PDF report exists first); signed releases; macOS model server build.
7. Performance baseline, larger-project tests, and a full offline verification pass.

## Removed from Blueprint (not needed for Folio)

Brains, Cortex, offers between Brains, DIARREA requests/plans/approvals/executor, the knowledge
graph and clusters, Blueprint's reports and claims ledger, code intelligence, the equipment-style
UI and sound, browser journeys and screenshots, the performance baseline (to be rewritten for
Folio's data).

# Architecture decision records

| ADR | Title | Status |
|---|---|---|
| [0001](0001-desktop-shell-and-platform.md) | Desktop shell and platform | approved |
| [0002](0002-core-language.md) | Core language | approved |
| [0003](0003-ui-stack.md) | UI stack | approved |
| [0004](0004-process-topology.md) | Process topology | approved |
| [0005](0005-persistence.md) | Persistence | approved |
| [0006](0006-project-file-storage.md) | Project file storage | approved |
| [0007](0007-identity.md) | Identity | approved |
| [0008](0008-change-propagation.md) | Change propagation | approved |
| [0009](0009-durable-tasks-and-scheduling.md) | Durable tasks and scheduling | approved |
| [0010](0010-search.md) | Search | approved |
| [0011](0011-model-runtime.md) | Model runtime | approved |
| [0012](0012-network-policy.md) | Network policy | approved |
| [0013](0013-untrusted-parsing-and-execution.md) | Untrusted parsing and execution | approved |
| [0014](0014-secrets.md) | Secrets | approved |
| [0015](0015-backup-restore-and-migrations.md) | Backup, restore and migrations | approved |
| [0016](0016-observability.md) | Observability | approved |
| [0017](0017-packaging-and-updates.md) | Packaging and updates | approved |
| [0018](0018-contract-type-generation.md) | Contract type generation | approved |
| [0019](0019-pdf-text-extraction-engine.md) | PDF text extraction engine | approved |
| [0020](0020-evidence-locators-are-computed-by-the-app.md) | Evidence locators are computed by the app | recommended-pending-approval |
| [0021](0021-sandboxed-extraction-trusted-file-paths-single-unsafe-module.md) | Sandboxed extraction, trusted file paths, single unsafe module | approved |
| [0022](0022-llama-server-built-from-a-pinned-source-commit-verified-before-every-launch.md) | llama-server built from a pinned source commit, verified before every launch | recommended-pending-approval |
| [0023](0023-one-research-store-per-project.md) | One research store per project, and nothing invented | accepted (built) |
| [0024](0024-the-record-is-a-hash-chain.md) | The record is a hash chain | accepted (built) |
| [0025](0025-json-sources-and-structured-export.md) | JSON sources and structured export | accepted (built) |
| [0026](0026-file-intelligence-identify.md) | File Intelligence starts with Identify, and identification only reads bytes | inherited from Blueprint |
| [0027](0027-claims-kinds-relations-and-basis.md) | Claims: what kind of statement, what bears on it, and how Folio knows | accepted (built, first slice) |
| [0028](0028-process-record-and-learning.md) | Process record and learning record | accepted (built, first slice) |
| [0029](0029-folio-capture.md) | Folio Capture | accepted (built, first slice; not yet run in a real browser) |
| [0030](0030-folio-packages-encryption-backups.md) | `.folio` packages, optional encryption, backups, network isolation, macOS | accepted (built; macOS not yet run) |
| [0031](0031-documents-versions-and-writing-provenance.md) | Papers, versions and segment-level writing provenance | accepted (built, first slice) |
| [0032](0032-citation-formatting-check-and-export.md) | Citation styles, the six-step citation check, paper export | accepted (built, first slice) |
| [0033](0033-local-assistant-grounding.md) | Local assistant: adapters, recorded sessions, checked grounding, suggestion lifecycle | accepted (built, first slice) |
| [0034](0034-glass-screen.md) | Glass Screen: pictures, OCR, vision model, figures in three layers | accepted (built, first slice) |
| [0035](0035-wiring-the-assistant-glass-screen-editor-and-capture.md) | Wiring: honest AI statement, vision sessions, inserting suggestions, paste matching, Capture status | accepted (built) |
| [0036](0036-research-maps.md) | Evidence, argument and source maps; contribution timeline | accepted (built, first slice) |
| [0037](0037-export-fonts-page-notes-links-lists.md) | Export: embedded fonts, notes per page, links, Word lists, PNG alpha | accepted (built) |
| [0038](0038-folio-theme-and-layout.md) | Folio tokens, dark theme with light pages, writing mode, panels | accepted (built) |
| [0039](0039-source-viewer-highlights-inspection-comparison-mixed-pdfs.md) | Source highlights and notes, inspection events, side-by-side sources, mixed PDFs | accepted (built, first slice) |
| [0040](0040-paper-comments-figures-title-page-compare.md) | Paper comments, figures with captions and credits, title page, version compare | accepted (built, first slice) |
| [0041](0041-assistant-retrieval-streaming-learning-review.md) | Assistant: retrieval by meaning, streaming and Stop, role tests, Learning and Review modes | accepted (built, first slice) |
| [0042](0042-assignment-details-review-comments-passage-restore-figure-numbering.md) | Assignment details, Review findings as comments, passage restore, figure numbering | accepted (built) |
| [0043](0043-source-details-claim-links-figure-credits-on-the-source-map.md) | Source details form with detection, claim links in the UI, figure credits on the source map | accepted (built) |
| [0044](0044-originality-check.md) | Originality check: exact, near-exact and paraphrase matches judged from the record | accepted (built, first slice) |
| [0045](0045-sandboxed-export-pictures-stop-polling-model-doctor-instructor-report.md) | Export pictures decoded only in the sandbox, older figures converted, Stop on every OS, model readiness, instructor report | accepted (built) |
| [0046](0046-writing-checker.md) | Writing checker: offline grammar, spelling, academic style, consistency and claim-aware checks | accepted (built, first slice) |
| [0047](0047-layout-tools-styles-sections-and-exports.md) | Layout tools: formatting, named styles and presets, page setup and sections, tables, contents and cross-references, in the editor and every export | accepted (built) |
| [0048](0048-detecting-source-details-in-every-format-and-rare-recorded-updates.md) | Source details detected in every imported format (with place and reliability), backfill, rare recorded updates | accepted (built) |
| [0049](0049-equations-code-blocks-sandboxed-runs-and-lean-checks.md) | Equations (OMML, MathML, PDF with KaTeX fonts), code blocks, sandboxed runs, Lean checks | accepted (built, first slice) |
| [0050](0050-folios-own-grammar-and-spelling-engine.md) | Folio's own grammar and spelling engine; harper optional | accepted (built) |
| [0051](0051-guidance-icons-and-accessibility.md) | Guidance, icons, command palette and accessibility settings | accepted (built) |
| [0052](0052-reference-panel-dictionary-thesaurus-encyclopedia-packs.md) | Reference panel: dictionary, thesaurus, encyclopedia and dictionary packs, slang look-ups | accepted (built) |
| [0053](0053-use-case-follow-ups.md) | Use-case follow-ups: draft journal, recorded exports, review mode, social posts and source cautions, OCR quotations, scenarios in CI, one list of importable types | accepted (built) |
| [0054](0054-one-visual-language-and-window-sizes.md) | One visual language (shared system.css) and window sizes up to 200% text | accepted (built) |
| [0055](0055-hardening-sandboxed-reference-files-ocr-boxes-pagination-review-files.md) | Hardening: reference files parsed in the sandbox, ZIM full text, OCR word boxes, live pagination, .odt/.rtf, review from a file | accepted (built) |
| [0056](0056-capture-end-to-end-receiver-hardening-release-artifacts.md) | Folio Capture tested end to end, receiver hardening, popup, release artifacts for every platform | accepted (built) |
| [0057](0057-knowledge-development-concepts-connections-knowledge-map-learning-review.md) | Knowledge development: concepts marked where they were met, links, uncertainties, computed and suggested connections, knowledge map, learning review | accepted (built) |
| [0058](0058-record-data-checked-against-the-chain-anchors-confined-runs.md) | Record data checked against the chain, fingerprint anchors, confined code runs | accepted (built) |
| [0059](0059-hand-off-between-group-members.md) | Hand-off between group members: people, signed hand-offs, contributions per person | accepted (built) |
| [0060](0060-group-keys-departures-and-combining-copies.md) | Group projects continued: new and lost keys, members who leave, combining two changed copies | accepted (built) |
| [0061](0061-audit-follow-ups-confined-runs-everywhere-checkpoints-submitted-files.md) | Audit follow-ups: runs confined on macOS and Windows, checkpoints, submitted files, Capture proof, defensive SQLite | accepted (built) |
| [0062](0062-concepts-where-met-links-drawn-on-the-maps.md) | Concepts where they were met, links drawn on the maps, learning review | accepted (built) |
| [0063](0063-interface-language-translation-catalogue.md) | The interface in the student's language: typed catalogue, Spanish, pseudo-locales, right to left, reports in the language | accepted (built; every screen since ADR-0068) |
| [0064](0064-search-everything-library-search-zim-full-text-word-97.md) | Search everything in a project and across projects, whole-article encyclopedia search and pictures, Word 97-2003 import | accepted (built) |
| [0065](0065-paper-first-layout-ribbon-and-panels-on-demand.md) | Paper-first window: ribbon tabs, panels on demand, contextual tabs, KeyTips, Quick Access Toolbar | accepted (built) |
| [0066](0066-margin-comments-threads-colours-exports.md) | Comments in the margin: threads, people, kinds and colours, edits and withdrawals on record, Word comments and PDF balloons in exports | accepted (built) |
| [0067](0067-source-manager-style-change-preview-reading-made-visible.md) | Source Manager, citation-style change preview, reading made visible | accepted (built) |
| [0068](0068-illustrated-guide-chaptered-tour-and-wording-pass.md) | The illustrated guide inside Folio, the chaptered tour, and the wording pass over the remaining screens | accepted (built) |
| [0069](0069-group-dialog-instructor-role-key-breaks-replay.md) | The Group dialog, the instructor role, key breaks and replay | accepted (built) |
| [0070](0070-instructor-feedback-layer.md) | The instructor feedback layer: signed feedback files, rubrics, questions from the record, citation spot-check, feedback PDF | accepted (built) |
| [0072](0072-endnotes-index-hyphenation-comment-undo.md) | Endnotes, the index, hyphenation, and undo after deleting a comment | accepted (built) |
| [0076](0076-pdf-hyphenation-index-layout-endnotes-per-section.md) | PDF hyphenation, index layout and cross-references, endnotes per section, no tooltip over an open menu | accepted (built) |
| [0079](0079-combining-files-ai-sessions-concepts-highlights.md) | Combining copies that changed files, AI sessions, code runs, concepts, highlights and notes | accepted (built) |

ADRs 0001–0022 and 0026 were written for Blueprint and carry over with its code. ADR-0001 says "Windows first"; Folio targets Windows, macOS and Linux (owner decision, 1 Dec 2026) and needs an amendment.

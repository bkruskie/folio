# ADR-0053: Use-case follow-ups — draft journal, recorded exports, review mode, social posts, OCR quotations

Status: accepted (built).

## Context

The use-case scenarios (`docs/use-cases.md`) found friction that was too big for a contained fix
(R1–R9), and ADR-0051 left two items (a `window.prompt` in Insights, arrow keys in the paper
tabs). The most serious (P1): when the whole app dies, words typed since the last save (up to the
1.2 s autosave pause, longer while saves fail) were lost.

## Decision

1. **Draft journal (R1).** The editor sends `draft.journal` (a session action, never a record)
   a quarter of a second after typing and every quarter second while typing goes on: only the
   top-level blocks that differ from the saved version it started from (ProseMirror keeps
   unchanged blocks as the same objects, so a 30,000-word thesis costs no more than a note), the
   block order when it changed, and the origins it saw. The host appends one JSON line to
   `<project>/drafts/<document>.jsonl` at once (a crash of Folio alone loses nothing) and a timer
   thread `sync_data`s written journals every 250 ms (a power cut loses at most that). A journal
   over 256 KB is rewritten as its last entry (written beside, synced, renamed). After a save the
   editor sends `draft.clear` with the last sequence number the save contained; a later write
   keeps the journal. On opening a paper, `draft.pending` rebuilds the journal's text from the
   saved version it started from and, if it differs from the saved paper, offers it: "Recover 12
   words typed before Folio closed", with the first changed passage. Nothing is applied without
   the student: `document.recover_draft` saves it as a new version (kind `recovered`) whose
   changed passages carry the origin `restored { from_revision, draft_at }` beside what the
   editor had declared, and records `document.draft_recovered`; `document.discard_draft` records
   `document.draft_discarded`. The journal is not in packages or backups. The editor does not
   journal until the offer is answered.
2. **Exports are recorded.** Every paper export Folio writes (DOCX, PDF, HTML, Markdown, text and
   the instructor report) runs the host-only `document.export_written`, which records
   `document.exported` with the format, the paper's revision and word count, the file's name only
   (any folder is cut off), size and SHA-256. The first-export milestone and Next steps read it;
   the export step is ticked from the record and otherwise says "Not exported yet". Reports the
   window downloads itself (provenance and originality reports) are not recorded: the core does
   not write them.
3. **Cite a file before its details (R2).** The Cite dialog lists files that have no source yet;
   "Use the details found in the file" makes a source from `source.detect`'s most reliable
   usable value of each field (a field the file gives differently in different places is left
   out), with `from_file` so the core re-detects and records them as from the file, unverified.
   The kind follows a stated rule (picture → image; journal and volume → article; ISBN → book;
   web address without DOI → web page; else other). The reference and the citation check's step 2
   say what is unverified or missing.
4. **Find a source among many (R3).** From eight files the list has a search box (name, title,
   authors), filters (kind or "no details yet", reading state, has evidence, all details
   verified) and a sort (date added, name, last read from the record's `research.source_opened`,
   most cited from the citation check), with a polite count ("1 of 200 files") and Clear filters.
5. **Review mode (R4).** `session.review_project` opens a project (including one brought in from a
   `.folio` file) without writing anything to it, not even the visit; until it is closed or opened
   normally the host refuses every command but opening and closing, the assistant, code runs,
   imports and the draft journal, and records no export. The window shows a banner with the
   record check and fingerprint, the paper is not editable, and the paper's tab controls are
   hidden. "Open for review (read-only)" is in each project's menu.
6. **Social posts and cautions (R6).** `social_post` is a source kind with a `handle` field
   (stored as `@name`), the platform as the container, the post date, address and capture date.
   `crates/cite` formats it in APA 7 (name [@handle]. (date). *first 20 words* [Post]. Platform.
   URL), MLA 9, Chicago 17 (author-date, bibliography and the full note, text up to 160
   characters) and IEEE; a post with no name is cited in the text by its handle. Any source can
   be marked `user_generated` and/or `contested` with a reason (`source.mark`, the student only;
   project migration 29, table `source_marks`); a social post is always user-generated. The marks
   show in the reference list (with what to do), the citation check (`marked_source` finding),
   the maps (flags) and the originality report's sources.
7. **OCR quotations (R7).** Evidence cut from text that OCR read (a picture, a scan, or an OCR page
   of a mixed PDF) is recorded in `evidence_ocr` as unconfirmed: "Found in OCR text", not "found
   word for word". "Compare with the picture" shows the picture or page beside the words; the
   student's answer (`evidence.confirm_ocr`) is recorded. The citation check's step 3 says
   "found in the OCR text, not yet checked against the picture" (attention) or, when the student
   found a misreading, a problem; the originality check flags cited OCR quotations the same way.
   A crop of the exact line needs OCR word boxes, which Folio does not store yet: the whole
   picture or page is shown.
8. **CI (R8).** A separate `scenarios` job on Linux builds the UI and the bridge, installs
   Tesseract, qpdf, reportlab and Pillow, runs `ui/e2e/scenarios/run.mjs` in the runner's
   headless Chrome and uploads the report; `publish` does not wait for it yet.
9. **One list of importable types (R9).** `assets::IMPORTABLE` (label, extensions, media type)
   makes `media_type_for`, the import dialog's filter, the refusal message and the `import.types`
   query that the empty state lists.
10. **ADR-0051 leftovers.** Setting a source aside and pausing the recording ask in an accessible
    dialog (`ReasonDialog`); arrow keys, Home and End move between the paper tabs (one Tab stop).

## Consequences

- New record events: `document.exported`, `document.draft_recovered`, `document.draft_discarded`,
  `source.marked`, `evidence.ocr_confirmed`. New commands as above; `draft.*` and
  `session.review_project` are session actions handled by the host.
- `ChangeOrigin::Restored` gained an optional `draft_at`; `SourceFields` an optional `handle`;
  `SourceView`, `ReferenceEntry` and `SourceTally` optional `marks`; `EvidenceView` an optional
  `ocr`.
- Not done: OCR word boxes for an exact crop; recording window-downloaded reports; review mode
  for a `.folio` file without bringing it in as a project first.

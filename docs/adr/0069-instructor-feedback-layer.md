# ADR-0069: The instructor feedback layer — signed feedback files, rubrics, questions from the record

Status: accepted (built). Implements sections 4 and 6 of the approved instructor workspace plan
(Dec 3, 2026). Builds on ADR-0066 (margin comments and their `source: instructor_feedback` seam),
ADR-0059/0060 (people, Ed25519 keys), ADR-0030 (packages and their sealing), ADR-0053/0055
(review mode) and ADR-0024/0058 (the record and its integrity checks).

## Context

An instructor reads a submission in review mode, where nothing can change. They need to give
feedback — comments, highlights, a rubric, questions — that travels back to the student, offline,
without touching the student's paper or record, and that the student's Folio can trust.

## Decision

1. **The instructor's store (app migration 16, `domain::feedback`).** Feedback lives in the
   instructor's own app database, per submission: the project id and the record's fingerprint
   (its last hash) when reviewed (`feedback_submissions`, unique on both). Items
   (`feedback_items`: comments, highlights with a meaning, kept questions; removed ones are kept
   with `removed_at`), the rubric (`feedback_rubrics`, revisioned), discarded suggestions,
   templates (`feedback_templates`), the instructor's highlight meanings (`feedback_meanings`;
   defaults strong/unclear/needs a source/check this, each shown as a comment kind) and the files
   written (`feedback_files`, SHA-256). Every change is an **app-scope command** recorded in the
   instructor's app record (`feedback.*` events): `feedback.comment.add`, `.highlight.add`,
   `.item.edit`, `.item.remove`, `.meanings.set`, `.rubric.set`, `.template.save`,
   `.template.remove`, `.question.keep`, `.question.discard`. These are the only commands the
   host lets through while a project is open for review (`REVIEW_COMMANDS`), besides the session
   action `feedback.open`. Host-only: `feedback.submission.open` (the host reads the reviewed
   project's id, fingerprint and length itself), `feedback.file_written`. The host also reads the
   commented words from the reviewed paper, so a quote is never the window's say-so, and refuses
   feedback for another submission than the one open. A test hashes every file of the reviewed
   project before and after a full feedback session: identical.
2. **The rubric** (`feedback::rubric`): criteria with levels (label, points), the chosen level,
   a comment and linked passages; custom fields (text, number, check box; a number may count
   towards the total, e.g. a late penalty). Checked for shape (limits, ids, chosen level among the
   levels, values of the field's kind). Folio only adds up the levels the instructor chose
   (`Total`). Templates keep the structure without choices. **Draft from the instructions**:
   bullet or numbered lines, else sentences that ask for something (must, include, cite… in
   English and Spanish), become criteria with four levels (4–1 points); deterministic. The
   assistant does not suggest criteria (not built).
3. **Questions from the record** (`feedback::questions`), always suggestions with the facts they
   rest on, deterministic, never a verdict: the "Conclusion" section changed by ≥ 200 characters
   and ≥ 30 % in the last day (or last fifth) of recorded writing, having existed before; a passage
   from an accepted AI suggestion still holding ≥ 90 % of ≥ 12 suggested words in order, making up
   at least half of it; a cited source whose file is in the project but was never opened,
   highlighted or quoted; a citation resting on rejected evidence. The window words them in its
   language from `kind` and `params`.
4. **The `.folio-feedback` file** (`feedback::file`): JSON with the content as text and an Ed25519
   signature (this computer's key, `people::sign`) over `folio.feedback/1` ‖ content, each
   length-prefixed. The content names the project id, the fingerprint and length of the
   submission, the instructor (person id, name, public key), comments, highlights with their
   meanings, the rubric and the chosen questions. Optionally sealed: Argon2id (64 MiB, 3 passes)
   and ChaCha20-Poly1305, as packages.
5. **Opening it (project migration 39, `feedback::import`).** Host-only `feedback.import` runs in
   the student's project transaction and checks again: the signature against the key the content
   names; the project id; that the same file (SHA-256) was not opened before; that an instructor
   whose feedback is already here signs with the same key. Refused files say why. The submission's
   fingerprint is looked for in today's record (`same`, `continued` with the number of events
   since, or `not_found`, said plainly). Each comment and highlight is placed by its words —
   exact, moved within its passage, or the same words once anywhere else — or listed as
   "couldn't place", never guessed. Placed ones become `paper_comments` rows with
   `source = 'instructor_feedback'`, written by the instructor's person and naming their import
   (`feedback_import`, fixed by trigger); the instructor's name comes from the import. The student
   replies and resolves with the usual comment commands; the instructor's words cannot be edited.
   `feedback.imported` records the instructor's key fingerprint and what was placed. Imports are
   kept for good (triggers). The panel lists passages changed since the feedback was opened.
6. **The feedback PDF** (`export::feedback_pdf`): cover, the paper with the instructor's comments
   and highlights as margin balloons (ADR-0066's drawing), the rubric (criteria, levels chosen,
   points, comments, linked passages, fields, the total with "Folio only added up the points"),
   the questions, and an overview (record intact or where altered, the fingerprint, whether the
   data agrees with the record, citation-check counts, words, sources, AI sessions, feedback
   counts); English or Spanish.
7. **The window.** Review banner › Give feedback and Review › Feedback open the Feedback panel
   (Comments with highlight meanings, Rubric, Questions, Send). A feedback bar above the page
   highlights the selection with a meaning or comments in the margin (Ctrl+Alt+M too); the
   reviewed paper takes a caret and a selection for keyboard users, while a plugin refuses every
   change to its text. The margin shows the student's comments read-only and the instructor's
   own, which they edit or remove. In review mode every citation is a button: the spot-check shows
   the evidence's words, page, word-for-word check, the figure's picture and the six steps.
   Students use Review › Open feedback (password asked for sealed files). New Tauri commands:
   `feedback_export_dialog`, `feedback_pdf_dialog`, `feedback_open_dialog`,
   `feedback_open_unlock`, `feedback_open_cancel` (events `feedback://saved`,
   `feedback://imported`); the screens bridge drives them.

## Consequences

- Every new command has a reviewed row in `app/src/host/policy_audit.rs`.
- Tests: domain unit tests (rubric drafting/totals/shape, anchors, questions on a crafted record);
  host tests (two computers: review, feedback, close and reopen, PDF, sealed and open files,
  import with moved anchors, reply/resolve, already opened, tampered, misbound, byte-identical
  project files; feedback on a library project in review); UI tests with axe; scenario 24.
- Guide: Instructors chapter, sections `feedback`, `feedback-comments`, `feedback-rubric`,
  `feedback-questions`, `feedback-spot-check`, `feedback-file`, `feedback-pdf`,
  `feedback-student`.
- Not built: assistant suggestions for rubric criteria; feedback across a whole class list;
  instructor keys confirmed through the group (ADR-0060) rather than shown to compare.

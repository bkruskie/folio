# ADR-0071: Statistics, the instructor's overview, and class review

Status: accepted (built). Plan: the instructor workspace (approved Dec 3), sections 1, 2 and the
statistics of 6.

## Context

An instructor opening a student's `.folio` file in review mode (ADR-0053, 0055) saw the paper and a
banner. The facts an instructor needs first — is the record intact, does it continue from the
checkpoints the student handed out (ADR-0061), what do Folio's checks say, how was AI used, who held
a group project when — were spread over the banner, Insights, the reports and the group dialog.
There was no way to read a whole class at once. Students had no picture of how their paper came to
be beyond the timeline, and no way to see what their instructor would see.

The principles (plan §Principles): measurements, not verdicts; every number comes from recorded
events and leads back to them; no authorship score, no single "AI %", no style-based detection;
unclassified text shown as unclassified; time with a document open never presented as work; the
student's work never touched; offline.

## Decision

### 1. Final text by origin, per character (`domain::insight::origins`)

The passage history (`segment_history`) holds every change with old and new text and the origins
the editor declared. `origins::tally` replays it per paper: every character carries the change
that put it there (who, when, how). Diffs are word-first, then characters inside changed stretches
(so "the black cat" over "the cat" inserts "black ", not "blak c"); a stretch past 4 M cells is
replaced whole (precision lost, nothing invented). Text that moves keeps its origin: a split takes
its characters from the passage it split from (as it stood before that revision), a merge from the
passage merged in, a cut-and-paste across passages from a passage deleted in the same revision, a
restore from the passage's earlier states or from its removed state.

Categories: typed, pasted (from outside), quoted (pasted from evidence), AI-suggested and accepted,
AI-assisted then revised, Folio tools (writing check, thesaurus), copied within the papers, from
another copy (combining), restored (where the earlier origin is not in the record), several origins
in one save, unclassified. A save that declared several origins is split **only where the record
holds the exact words** of one of them (the AI suggestion's text or its modified text, the
evidence's text, the thesaurus word); what is left gets the single remaining category or "several
origins in one save" — never apportioned. AI text stays "accepted" while every character of the
insertion is still there; once the student changes part of it (or inserted the suggestion as they
modified it), what is left is "AI-assisted, then revised". Characters the history does not explain
(older projects, edits outside Folio) are unclassified and counted in a note. Each AI insertion is
listed with characters inserted, still there, and kept / changed / removed.

Persons come from `people::record_people` (seg@revision → contributor), so a group project's chart
is per member.

### 2. Statistics (`insight::statistics`, query `insight.statistics`; `insight.entries`)

Per person: the origin tally with its entries (passage, version, time, the words; capped at 300 per
cell with the count left out); recorded actions per UTC day in six kinds (writing, reading,
research, AI, comments, code runs — work sessions, heartbeats, exports and housekeeping are not
activity); pastes, quotations, copies, combined passages and imported files, each with where it went;
reading (sources and pages opened, highlights by colour with removed ones apart, notes, evidence by
kind, moments). `insight.entries {person, kind, day}` lists the recorded events behind one cell of
the activity chart. Notes say what the figures cannot: unexplained characters, pauses of the
recording, several-origin saves, deleted AI sessions.

### 3. The overview (`insight::overview`, query `insight.overview`)

Record (chain, data against the record via `integrity::check`, papers not covered, combinations
via `merge::verify`, fingerprint, each checkpoint and whether the record continues from it);
document health (the citation check; the writing check run now on the saved papers, read-only;
the originality check as the student last ran it — never run here, it may need a model; a small
deterministic accessibility check: pictures without description, skipped heading levels, empty
headings, tables without a header row, no title); AI use (`provreport::ai_facts` plus the AI
passages of §1); hand-offs (members, every `handoff.passed` signature verified with the sender's key
as the record holds it, key changes and confirmations, combinations, what is still open). Every
finding names its passage or record so the window goes to the spot.

The overview is shown first when a project opens in review mode, and students reach it as
Review › Overview ("what my instructor will see"); File › Info has Statistics and Overview cards.

### 4. Class review (`insight::class`, host `insight.rs`)

`Review several…` (start page, File › Open, palette) opens a folder in the system dialog
(`class_review_dialog`). A thread reads every `.folio` file in it: verified and unpacked by
`archive::unpack` into its own staging folder (`project::new_staging`, tidied at start-up if Folio
stops), read through a read-only hardened connection, removed. Nothing is registered, recorded or
written back. Refusals become rows: altered (Folio's reason), sealed (password), newer Folio,
unreadable; intact packages whose data differ from the record are "data differs", those whose paper
predates text fingerprints "not covered". Progress goes out as `class://progress` after each file;
`class_review_cancel` stops before the next. Rows carry student/group, paper, words, style, record
status, checkpoints, open issues per check, AI sessions and exports; the record's hashes and the
exports' SHA-256 stay in the host. `class.anchor {index, fingerprint}` checks an instructor's
fingerprint against a row's record; the window reads a CSV of checkpoints itself (file input, text
only) and matches lines to rows by file name, member, author or project name.
`class_submitted_dialog` hashes a folder of submitted files and marks each row whose record holds an
export with exactly those bytes. `class_review_open {index}` opens a row in review mode exactly as
"Review a .folio file" does; the overview offers "Class list" to go back.

### 5. Charts

Folio's own SVG (no new dependency): horizontal stacked bars (origin per person, everyone),
columns over time (per day, per week past 60 days), count bars. Colours are the comment palette
tokens `--fo-cmt-1…8` (checked for non-text contrast in light, dark and both high-contrast themes);
restored and several-origin are greys; unclassified is a hatch pattern, seen without colour. Text
stays in text inks. Every chart has a legend of what is present, a screen-reader summary of every
count, a Table switch with the same figures, and marks that are buttons (Tab, Enter) opening the
entries behind them. Counts only; no percentage anywhere.

## Consequences

- No migration, no record kind, no core command (nothing to add to `policy_audit.rs`'s reviewed
  command table). New read-only queries: `insight.statistics`, `insight.overview`,
  `insight.entries`, `class.list`, `class.anchor`. New Tauri commands (in `build.rs`,
  `capabilities/main.json`, the screens bridge): `class_review_dialog`, `class_review_cancel`,
  `class_review_close`, `class_submitted_dialog`, `class_review_open`; events `class://progress`,
  `class://submitted`. Review mode stays read-only: every insight query reads; a test reviews a
  submission from the class list and checks the record and the instructor's own database unchanged.
- Performance: 100 small packages in about 15 s in a debug build (domain test, budget 120 s);
  44 through the window in about 10 s (scenario 23), with the list answering throughout.
- Not done (plan §3–5): replay, the feedback layer and rubric, the instructor role, `.folio-feedback`.
  Sealed submissions are listed as sealed; opening one asks for its password as usual, but the
  class list cannot read it without one. The "several origins in one save" share depends on how
  often the editor saves between kinds of input; the editor could save at each paste to make it
  smaller (left to the paper's owner).

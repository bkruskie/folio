# ADR-0040: Comments on the paper, figures with captions and credits, title-page settings, version comparison

Status: accepted (built, first slice). Completes the editor items left open in ADR-0031.

## Context

Students review their own drafts (and receive the assistant's remarks), place figures they saved
with Glass Screen, set up the title page for their style, and want to see what changed between
two drafts. Each of these touches Folio's rules: the core reads what a comment is on, nothing
moves or disappears silently, the assistant only proposes, a model's reading is never presented
as fact, and nothing is invented in a credit.

## Decision

1. **Comments** (`domain::comments`, project migration `paper_comments`, kind `cmt`).
   * A comment names a passage (`segmentId`) and a character range in the core's plain text of it
     (`documents::plain_text`: Unicode scalar values; citations read `[citation]`, notes `[note]`,
     line breaks `\n`), plus the paper revision the window saw. The core refuses a stale revision
     and reads the commented words itself; the window's mapping (`ui/src/app/paper/review.ts`)
     uses the same units (code points), tested with an emoji, a citation and a line break.
   * Where a comment sits is computed on every read: `exact`; `shifted` (same words elsewhere in
     the same passage, nearest to the old place); `followed` (the words are in a passage the
     segment history records this one was split into or joined into, with the reason); otherwise
     `detached` — "The words this comment was on were changed or removed." / "The passage this
     comment was on was deleted." — showing the original words. Comments are never moved to
     look-alike words in an unrelated passage.
   * Commands: `comment.add`, `comment.reply`, `comment.resolve`, `comment.reopen` (student);
     `comment.propose` (assistant only, inside a recorded, undeleted `ai_sessions` row) makes a
     `suggested` comment; `comment.keep` / `comment.dismiss` (student) decide it. Events
     `comment.added|proposed|kept|dismissed|replied|resolved|reopened`, audited. Triggers refuse
     deleting comments or replies and changing a comment's words or anchor.
   * UI: "Comment" in the toolbar (saves first, then checks the words are still there), a
     Comments panel (suggestions apart, "Not yours until you keep them"), highlights drawn as
     decorations, click to scroll to the words; detached comments say so.
   * Not yet: the assistant's Review mode does not call `comment.propose` (the command and the UI
     for suggestions exist and are tested).
2. **Figures in the paper** (`domain::paperfigures`, query `figure.placement`; `figure.image`).
   * A saved figure (evidence of kind figure) or a whole picture source becomes `image{assetId,
     alt, evidenceId?, sourceId?}` plus caption(s). The core validates `evidenceId`/`sourceId` as
     records of the project.
   * Label and credit come from `crates/cite` (`figure_label`, `figure_credit`): APA 7 — bold
     "Figure n", italic title above, *Note.* "From *Title* (p. x), by A. Author, Year, Publisher."
     (APA §12.14 attribution) below; MLA 9 — "Fig. n. Title. Source: " + works-cited entry;
     Chicago 17 — "Figure n. Title. Source: " + bibliography entry with the page; IEEE — "Fig. n.
     Title. Reproduced from" + a `citation` node, so export numbers it ("[1, p. 45]"). Missing
     fields are left out and listed; with no source record no credit is written and the reason
     is shown.
   * The page is only what the student types (as printed); the PDF page index is shown as a hint,
     never used as the printed page.
   * Alt text starts from the student's "Your description"; the latest model reading is shown as
     "Suggested, not a fact" with "Copy into alt text" (the student's act). Empty stays empty.
   * Origin: a figure's inserted passages are declared `pasted_internal{evidence}`; a whole
     picture's are left unreported (never "typed").
   * Export: an image with `sourceId` puts that source in the reference list; a figure is drawn
     from its region in the extractor child (as Glass Screen shows it) and passed to export under
     its evidence id; captions carry their own marks (the DOCX Caption style and HTML caption no
     longer italicise everything; Markdown no longer wraps captions in `*`).
   * Caption numbers are computed when placed (pictures before the cursor + 1); they are text the
     student can edit and are not renumbered when figures move. A credit is written in the style
     current when placed; changing the style later does not rewrite it (IEEE's citation does
     follow).
3. **Title page and style**: a dialog over `DocumentSettings` using `document.settings.set`;
   fields are trimmed, empty ones stay empty, a blank running head is none.
4. **Compare versions** (`domain::compare`, query `document.compare {document_id, from, to}`):
   both versions rebuilt exactly; passages classified with the same `documents::diff` the save
   records (inserted, deleted, edited, moved, split, joined); edited passages diffed word by word
   (tokens keep spaces, so pieces join back to the exact text; above 4M token pairs a passage is
   shown replaced whole). The panel shows inline (struck/underlined) or side by side, changes
   only or all. Read-only: nothing is accepted or rejected yet.

## Consequences

* Tests: cite 1 (labels and credits per style, nothing invented); export 1 (DOCX runs and alt
  text, Caption style, PDF words and one placed picture via PDFium, IEEE number, Markdown marks,
  source listed); domain 4 integration (`tests/paper_review.rs`: anchoring through edit, split,
  deletion and rewording; replies/resolve/reopen, triggers; assistant proposal only in a session,
  keep/dismiss; placement in APA/MLA/IEEE, alt text only from the description, unknown figure ids
  refused on save; comparison) + 3 unit; app 1 (`app/tests/paper_review.rs`: figure region drawn
  in the child, placement, save, DOCX/PDF/text export with the credit and the reference, comments
  and compare queries, window cannot propose); UI 8 (`paper/review.test.tsx`, two with axe).
* Not done: accepting/rejecting changes (track changes is read-only), comment threads on
  sources, renumbering figures automatically, citecheck does not yet count a figure's `sourceId`
  as a citation (the reference list does).

# ADR-0042: Assignment details, Review findings as proposed comments, restoring one passage, figures numbered by order

Status: accepted (built). Closes the editor items left open in ADR-0040 and the project-level
assignment field left open in ADR-0041.

## Context

Review took the assignment instructions per question; the project had nowhere to keep what the
assignment asks. Review findings pointed at paragraphs but could not become comments. Track
changes was read-only. Figure numbers and credits were written into caption text when placed,
so they went stale when figures moved or the style changed. The citation check did not count a
figure's credited source as cited.

## Decision

1. **Assignment details** (`domain::assignment`, project migration `assignment_details`, one
   row; command `assignment.set`, query `assignment.get`). Instructions (≤ 8,000), research
   question, discipline (≤ 1,000 each), required citation style (or none), formatting notes
   (≤ 4,000), trimmed, empty kept empty. Replaced whole at the revision the student saw (stale
   refused). Audited as `assignment.changed` with the whole new set and which fields changed.
   Kept in the project database, so it travels in `.folio` packages.
   * `document.create` without settings starts the paper in the required style.
   * Review: `assistant::review_instructions` uses what the student typed for this question
     (an override) or else the stored details (instructions plus the question, discipline,
     style and formatting, one per line). `PaperContext.instructions_from` records which
     (`project` / `question`; absent on older exchanges). On recording, instructions said to be
     the project's must equal the stored ones, or the exchange is refused.
   * UI: "Project details" dialog beside the project name; the Review box is now "Other
     instructions for this question only".
2. **Review findings as proposed comments.** `comment.propose` also takes `{message_id,
   finding}`: the core reads the finding from the recorded exchange (it must belong to the
   acting assistant session), refuses a whole-paper finding, anchors to the paragraph in the
   version that was reviewed (to the quoted words when they were found word for word, otherwise
   the whole paragraph), and writes "Severity · Kind: text" (the panel's labels). The comment
   records `review_message_id`/`review_finding` (project migration `paper_comments_from_review`)
   and a finding is proposed once. Anchoring then follows edits as for any comment (exact,
   shifted, followed, or detached with the reason). The host session action
   `assistant.review_comments {session_id, message_id, findings}` (the student's request) runs
   each proposal as the session's assistant (`comment.propose` added to `ASSISTANT_MAY`) and
   reports refusals in words. The paper is never edited; the student keeps or dismisses.
3. **Restoring one passage** (`document.restore_passage {revision, segment_id}`, student,
   target = the paper at the revision seen). Against the current body: a passage in both
   versions gets the older block back (text, marks, citations, notes; clashing citation/note
   ids renumbered); a passage removed since is put back in its old container after the nearest
   earlier neighbour still there (refused, with the reason, if its list/quotation/table is
   gone); a passage added since is taken out (an emptied list item, list or quotation goes with
   it; a table cell is never emptied). The result is validated like any save and written as a
   new version (`document.passage_restored`) with the passage's origin `restored{from}`, plus
   `passage.restored {from_revision, action}`. Nothing earlier changes. UI: in Compare, when
   "To" is the current version, each changed/removed/added passage has "Restore the older text"
   / "Put this passage back" / "Take this passage out".
4. **Figures as structure.** A placed figure is one `image` node with `figure: true`,
   `figureTitle`, `figurePage` (the printed page typed), `sourceId`, `evidenceId`; no caption
   text is stored. `paperfigures::expand(body, style)` writes the captions at export time
   (number = place among the paper's pictures; label and credit from `crates/cite` in the
   paper's current style; IEEE "Reproduced from" + a citation export numbers). The editor draws
   the same through the `figure.caption` query, redrawing on every change of order or style;
   the student edits the title in place. Figures placed before this (image + written caption)
   are read as they are: their caption words are the student's and are never rewritten, but
   they count in the numbering. The core validates `figure` (boolean), `figureTitle` (≤ 500)
   and `figurePage` (≤ 40).
5. **Citation check**: a figure's `sourceId` counts as a citation of that source (not "never
   cited"; in the cited-only reference list; first-appearance order follows the paper).

## Consequences

* Tests: domain `assistant.rs` +1 (assignment set/stale/audited, default style, Review
  instructions from project vs override, forged project instructions refused, findings proposed
  as comments anchored at the reviewed version, labels, refusals, keep); `paper_review.rs` +2
  (figures renumber when moved/removed, credits in MLA/Chicago, old captions kept and counted,
  citation check and references count the figure's source; passage text/put back/taken out as
  new versions with `restored` origin, history intact, refusals) and the placement test
  rewritten for the new shape; documents unit +2 (lists, tables, id clashes); assignment unit
  +1; app `assistant.rs` +1 (host action, instructions from project, window cannot propose),
  `paper_review.rs` extended (style change re-renders the exported credit; `figure.caption`);
  UI `paper/editor3.test.tsx` (7, two with axe) and the Review streaming test extended.
* A figure no longer declares a `pasted_internal` origin: it has no text passage. Its title is
  an attribute (kept in versions, not in segment history).
* Not done: restoring a passage's position (moves); comment threads on sources.

## Addendum: converting older figures (built)

Older figures (a picture that is not `figure: true`, with the caption paragraphs right after it
and, when not another picture's, the one right before it) are offered for conversion when the
paper opens: `document.old_figures {document_id}` (query) lists each with its caption as
written, the title that would be kept and the page found. The student confirms in the banner
above the paper ("Show what changes" / "Convert N figures" / "Not now"); nothing changes before.
`document.convert_figures {segment_ids}` (student; target = the paper at the revision seen;
every id must be an older figure that can be converted, else nothing changes) removes the
caption paragraphs and gives the picture (same passage id, alt text, source, evidence)
`figure: true`, `figureTitle` and `figurePage`. **What is kept**: Folio's label ("Figure n",
"Fig. n.") at the start of a caption is dropped; Folio's credit for the figure's source is
dropped when it is found word for word as `crates/cite` writes it in any style (with the page
read from where the page goes), or IEEE's "Reproduced from" + citation (page from its
locator); every other caption word — the title and anything the student added or changed —
is kept, whitespace collapsed and Folio's separators trimmed, as the title. A figure whose kept
words exceed 500 characters is not converted and says why. Written as a new version
(`figures_converted`) and audited as `figures.converted` with each figure's caption as
written, title kept and page. Tests: domain `paper_review.rs` (APA with page, MLA, IEEE with
locator, an edited Chicago credit keeping the student's words, a hand-written caption without a
source; refused ids, stale revision, event, earlier version unchanged, numbering after);
UI `paper/oldfigures.test.tsx` (3, one with axe).

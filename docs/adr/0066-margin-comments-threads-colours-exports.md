# ADR-0066: Comments in the margin: threads, colours with meaning, and exports

Status: accepted (built).

## Context

The owner (Dec 3) asked for comments as in Word: balloons in the page's margin, each joined to
its words, numbered and stacked without overlapping (the reference is
`docs/design/reference/margin-comments.png`). He also asked for:

- colours that mean something (by author or by kind);
- threads, with replies and resolving;
- editing your own comment, and deleting it as "withdrawn";
- @mentions of group members;
- the Review › Comments tools that ADR-0065 had left out;
- Word comments in a DOCX, and a PDF with comments in the margin.

Comments already existed (`domain::comments`, ADR-0042). They were anchored by Folio to a
passage and a character range, followed edits honestly, were never deleted, and were shown in a
side panel. What they lacked: who wrote them in a group (ADR-0059), what kind they are, edits,
withdrawal, mentions, a margin and exports.

## Decision

1. **The record (project migration 37, `COMMENTS_V3`).** Each comment and reply names the person
   who wrote it (`person_id`: the actor's person; none means the project's owner, as before
   people were recorded). Each comment also records:
   - `source`: `student` (the owner), `member` (another group member), or
     `instructor_feedback`;
   - `kind`, optional: `praise`, `suggestion`, `question` or `must_fix`;
   - `mentions`: person ids, checked against the record's members (at most 20);
   - `withdrawn_at`.

   Triggers keep the writer, kind, source and mentions fixed. A withdrawn comment stays
   withdrawn.
2. **Edits and withdrawals are never silent.**
   - `comment.edit`: only the writer may edit, which the handler checks against the actor's
     person. The original text stays in the comment. Every edit is kept in
     `paper_comment_edits`, which is append-only. The `comment.edited` event carries the words
     before and after.
   - `comment.withdraw`: only the writer may withdraw. The comment leaves the margin, the
     exports and search, and stays in the list ("withdrawn, kept in the record") and in the
     record.

   Replies record their writer and mentions. Replies cannot yet be edited or withdrawn. Every
   command runs as `Actor::User { person }` through the pipeline: `comment.added`, `.replied`,
   `.resolved`, `.reopened`, `.edited`, `.withdrawn` (and the assistant's `.proposed`, `.kept`,
   `.dismissed`). No comment command touches the paper's body or its segment history (tested).
   Combining copies (ADR-0060) joins the edits table like replies. The search index finds a
   comment by its current words and leaves withdrawn ones out.
3. **The margin (`ui/src/app/comments/`).**
   - `MarginComments.tsx` draws numbered balloons in an absolutely positioned column beside the
     sheet, inside the paper's scroller. Each balloon is placed at the top of its first
     highlighted line. `stack.ts` (pure, unit-tested) pushes balloons down so none overlap.
   - The active comment sits exactly at its line, and the ones above it move up. The active
     balloon steps 8 px toward the page and gets a ring. Its highlight is darker and outlined.
   - The active comment's line is dotted from its words along the line to the page's edge and
     on to the balloon, drawn under the words so it never reads as struck-through text. The
     other comments get a dashed stub from the page's edge.
   - The canvas makes room for the margin (`data-margin` on the scroller adds padding on the
     chosen side). Auto zoom subtracts the margin when it fits the page, and refits when the
     margin appears or goes (`folio:refit`).
   - Turning Auto on is no longer mistaken for a manual zoom: only an actual change of zoom is
     judged, against the zooms Auto set lately.
   - A window narrower than 760 px keeps the highlights without the margin. The side panel
     lists the comments, and a new comment is written in the bar above the page.
4. **Three modes**, chosen in Review › Comments › Show comments ▾ and kept per user
   (`folio.comments.v1`):
   - **margin**: the default, drawn when there are comments.
   - **side panel**: the existing list, now with the same cards as the balloons.
   - **hidden**: highlights only, or none ("Highlight commented words when hidden").

   The same menu offers:
   - Colour by author or by kind.
   - Margin on the right (as Word) or on the left.
   - Show resolved comments.

   View › Show › Comments is a check box that shows or hides comments.
5. **Colours with meaning, never alone.** Eight accessible tokens (`--fo-cmt-1…8`, light, dark
   and high contrast) are checked at 3:1 against the canvas and the paper.
   - **By author**: a stable slot per person (FNV-1a of the person id, the same hash as the
     exports' `author_colour`; parity tested in Rust and TypeScript). An initials chip stands
     for the writer.
   - **By kind**: green praise, blue suggestion, purple question, red must-fix, with the kind's
     icon in the chip.

   The kind is also always shown as an icon and its word. Text stays in ink on a light tint,
   so contrast never depends on the colour. The kind is chosen when writing, with toggle
   buttons (icon and word).
6. **Threads.** Each card has these actions:
   - Reply, with an @ button listing the other group members. Ctrl+Enter sends; Esc cancels.
   - Resolve and Reopen.
   - Edit and Withdraw on your own comment only. Withdraw asks first, saying the comment stays
     in the record.
   - Keep and Dismiss for an assistant's suggestion.

   Activation happens after a click has done its work (or when keyboard focus arrives), so a
   balloon never moves between a button's press and release.
7. **Keyboard and screen readers.**
   - Ctrl+Alt+M (global) starts a new comment at the selection, written in a draft balloon in
     the margin.
   - Review › Comments is now New, Delete, Previous, Next and Show comments ▾. Delete withdraws
     your own active comment, and otherwise says why it cannot. Previous and Next move from the
     active comment, or from the cursor, focus the balloon and announce "comment N by X".
   - Esc in a balloon returns to its words in the paper.
   - Each highlight ends with visually hidden text "[comment N by X]" (a decoration widget, not
     part of the paper).
   - The balloons are an ordered list in a "Comments" region, each headed by a button named
     "Comment N by X". axe finds nothing in light and dark (unit tests, scenario 20,
     `ribbon.mjs`).
8. **Exports** (`export::render_with_comments`; the host's `export_document_with`; the export
   dialog's `comments: "author" | "kind"`, offered as "With comments" beside the export
   buttons). Folio marks the body with `folioComment` marks at the core's plain-text offsets
   (`comments::mark_body`, the same offsets comments are anchored by); runs carry the numbers.
   - **DOCX**: real Word comments.
     - `comments.xml` has author, initials, ISO date, and the kind in bold before the words.
     - Comment ranges and references sit on the exact words.
     - Replies are threaded Word replies (`commentsExtended.xml`, `paraIdParent`). Resolved
       comments are marked `done`.
     - Validated by part checks, python-docx (4 comments) and LibreOffice (4 annotations, one
       resolved, the reply threaded).
   - **PDF**, with comments in the margin: every page is widened by a 210 pt margin.
     - Open comments are drawn as balloons beside their line, numbered, with author, kind and
       replies, stacked like the window's (down, then up from the foot).
     - Each balloon is joined to its words by a dotted line in its colour, and the words are
       tinted. The paper's own text stays exactly where it was (tested with PDFium).
   - **HTML**: marked words with a numbered link, and margin notes (`<aside role="note">`)
     floated into a right gutter.
   - Markdown and plain text never carry comments.

   With no comments asked for, every format is byte for byte the clean export (tested).
   Withdrawn comments, suggestions that were not kept and detached comments are never exported.
9. **Instructor feedback seam.** `source = 'instructor_feedback'` is allowed by the schema and
   shown as "Instructor feedback" on a card, but no command writes it. A later layer can bring
   in comments signed with an instructor's key, in their own table or as imported rows checked
   against the signature, without touching the student's record. It can reuse `CommentCard`,
   the margin, the colours and the exports as they are.

## Consequences

- New commands `comment.edit` and `comment.withdraw` have reviewed rows in
  `app/src/host/policy_audit.rs`.
- The Tauri command `export_document_dialog` takes an optional `comments`.
- Scenario 20 (`ui/e2e/scenarios/20-margin-comments.mjs`) covers the group flow:
  1. Ana passes the paper to Ben.
  2. Ben comments with Ctrl+Alt+M in the margin, adds a question that mentions Ana and a
     must-fix, and passes it back.
  3. Ana sees the balloons under Ben's name, walks them with Next, uses Esc, replies and
     resolves.
  4. Ana changes colours and the dark theme, and exports DOCX and PDF with comments.

  The scenario also checks that the record names each person, that the paper and its passage
  history are unchanged, and that axe finds nothing.
- `ui/e2e/ribbon.mjs` checks the Review › Comments group, the margin beside the page without
  overlap or sideways scrolling, and the three modes. Everything after that point runs with
  comments on the paper.
- Not built:
  - editing or withdrawing replies;
  - mentions in replies typed without the @ button (only the button records the person);
  - notifications for mentions (Folio is offline; a mention is shown on the card);
  - the instructor feedback layer itself.
- The PDF cuts a balloon after 24 lines with "…"; the DOCX keeps every word.
- `document.exported` does not yet say whether comments were included; the file's SHA-256
  identifies it.

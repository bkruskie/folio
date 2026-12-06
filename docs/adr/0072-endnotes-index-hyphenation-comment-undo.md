# ADR-0072: Endnotes, the index, hyphenation, and undo after deleting a comment

Status: accepted (built). Closes four ribbon gaps against Word: References › Insert Endnote and the
Footnote and Endnote dialog, References › Index, Layout › Hyphenation, Review › Comments
(Previous / Next / Delete with keys, and Undo after Delete).

## Context

Footnotes existed (the `footnote{id, text}` atom, real Word footnotes in DOCX, notes at the foot of
the PDF page). Endnotes, an index and hyphenation did not, and Review › Delete comment withdrew a
comment for good: the row refused any change to `withdrawn_at`, so Ctrl+Z — which in Word brings a
deleted comment back — could not.

## Decision

### 1. Endnotes are notes of another kind

- The document contract keeps one note atom: `footnote{id, text, kind?}`; `kind: "endnote"` makes
  it an endnote (absent or `"footnote"`: a footnote). Everything that already reads notes (word
  counts, comment anchoring `[note]`, provenance text, merging) keeps working; converting a note is
  one attribute change, so its words and id stay and Undo reverses it in one step.
- Numbering and place live in the paper's layout (`PaperLayout.notes`, `csm::layout::NoteSetup`):
  footnote and endnote number formats (Word's defaults when unset: 1, 2, 3 and i, ii, iii) and
  where endnotes go: `before_references` (default; Chicago's "Notes" page) or `end_of_document`
  (after the references, Word's "End of document"). Older papers serialise exactly as before.
- In the paper, the marks are CSS counters in the chosen format and the endnotes are listed after
  the last line (a widget, not part of the document); each entry goes to its mark.
- **DOCX:** real Word endnotes (`endnotes.xml`, `w:endnoteReference`, Endnote Text/Reference
  styles, `numFmt` in the settings and every section). Before the references: the body's section
  ends where the endnotes are collected and the settings say `w:pos="sectEnd"`; earlier sections
  carry `w:noEndnote` so their endnotes wait for that one. After the references: `docEnd`. When
  nothing follows the endnotes, the end of the document is used (no empty section).
- **PDF, HTML, Markdown, text:** `Doc::expand_endnotes` prints them where they are collected, on a
  new page under "Notes" ("Endnotes" when the paper also has footnotes, which those formats list
  as "Notes"), each after its mark ("iv. "). In-text marks: superscript in PDF and HTML (linked),
  `<sup>` in Markdown, `[iv]` in text. Footnote marks follow their format too.
- Shortcuts as Word: Ctrl+Alt+F (footnote), Ctrl+Alt+D (endnote). References › Next Footnote ▾
  goes to the next or previous footnote or endnote. The group's ↘ opens Footnote and Endnote:
  formats, place, convert all (to endnotes, to footnotes, swap) or the note at the cursor.

### 2. The index

- `indexEntry{term, sub?}`: an inline atom with no text of its own (comments, provenance and the
  writing check read around it). Terms and subentries are up to 200 characters and may not contain
  `:` or `"` (Word's XE syntax uses them); the core refuses them, the dialog says why.
- Mark Entry (Alt+Shift+X) puts the atom right after the selected words, as Word puts its XE field;
  Mark all marks every place the same words appear (case as typed). Insert Index adds a
  `tableOfContents` block of kind `"index"` (the core accepts the new kind). Update Index redraws
  it; it also redraws on every change and when new pages arrive.
- Order everywhere: alphabetical by lower-cased term, then each term's subentries; terms differing
  only in case are one entry; each page listed once. In the paper, pages come from the live
  pagination (ADR-0055) in print layout; in web layout, where there are no pages, "–".
- **DOCX:** every mark is an `XE "Term"` / `XE "Term:Subentry"` field and the index is an `INDEX`
  field (`\e ", " \c "1"`) whose cached result is Folio's index with the PDF layout's pages, in
  Index 1/Index 2 styles: Word's Update Field rebuilds it from the XE fields.
- **PDF:** a mark is a zero-width piece that makes its line a named destination (`ix-N`); the
  page-filling loop that already serves contents lists fills the index from those destinations.
  HTML links each page number to its place; Markdown and text print term, pages and indented
  subentries.

### 3. Hyphenation

- `PaperLayout.hyphenation`: `none` (default, unset) or `automatic`; a paragraph's `noHyphen`
  (Word's "Don't hyphenate") keeps it whole. Layout › Page Setup › Hyphenation ▾ offers None,
  Automatic and Don't hyphenate this paragraph (Word's interactive "Manual" is not offered).
- The paper: CSS `hyphens: auto` with the editor's `lang` set from the paper's dialect (en-US,
  en-GB, en). DOCX: `w:autoHyphenation` and `w:suppressAutoHyphens` per paragraph. HTML:
  `hyphens:auto` on the page (`lang="en"`), `manual` on refusing paragraphs.
- **PDF: not hyphenated.** The PDF engine has no hyphenation patterns; words wrap whole, so a
  justified PDF can have wider gaps than the paper on screen. The menu and the guide say so.

### 4. Comments: keys, and Undo after Delete

- Previous (Alt+Page Up), Next (Alt+Page Down) and Delete (Alt+Delete) are global shortcuts of the
  existing Review › Comments commands; KeyTips are assigned by the ribbon as for every tool.
- `comment.restore` (student, the comment's writer only; reviewed row in `policy_audit.rs`) puts a
  withdrawn comment back and records `comment.restored` with the time it was withdrawn.
  Project migration 41 replaces the trigger: `withdrawn_at` can go back to NULL only together with
  a new revision (what the command writes) and is never re-dated; a raw `UPDATE … SET
  withdrawn_at = NULL` is still refused.
- The window keeps one undo step for a deletion: Ctrl+Z (in the paper, outside it, or the Undo
  button) restores the comment while the deletion is the last thing done; Ctrl+Shift+Z / Ctrl+Y
  deletes it again; any change to the paper hands Undo back to the paper's own history. The
  instructor feedback layer has no restore and keeps its old behaviour.

## Consequences

- New contract types: `NoteSetup`, `EndnotePlace`, `Hyphenation` (ts-rs). New document attributes:
  `footnote.kind`, `indexEntry`, `tableOfContents.kind = "index"`, `noHyphen` on text blocks.
- New command `comment.restore`; project migration 41 (`paper_comments_restore`).
- Not done: PDF hyphenation (needs a pattern-based hyphenator, e.g. Liang's algorithm with TeX's
  English patterns); index letter headings and multi-column indexes; endnotes at the end of each
  section; "Mark all" matching case-insensitively; a page-range or cross-reference ("See") index
  entry.

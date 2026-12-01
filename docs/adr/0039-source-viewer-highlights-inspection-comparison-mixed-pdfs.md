# ADR-0039: Source viewer — highlights and notes, inspection events, side-by-side reading, mixed PDFs

Status: accepted (built, first slice). Number provisional; the integrator renumbers.

## Context

Students read their sources in Folio's Reader. They mark passages long before they decide what
is evidence, write notes beside them, set weak sources aside, and read two sources against each
other. The process record (ADR-0028) already had research-activity kinds (opened, pages viewed,
highlighted, set aside, compared), but nothing in the window produced most of them, and a PDF
that mixes text pages with scanned pages was read from its text layer only (ADR-0034).

## Decision

1. **Highlights** (`highlights`, kind `hlt`) are cut by the core from the stored text by
   character position, exactly like evidence: within one passage, with page, lines and
   characters; the words are never typed. A highlight has a colour **role** (`gold`, `sage`,
   `sky`, `rose`), drawn with its own token `--fo-mark-<role>` (contrast checked in both themes
   and on the light page). A highlight is **not** evidence. `highlight.make_evidence` (student)
   saves it as evidence in one step through the evidence pipeline (`evidence.captured`, same
   place) and links the two; it can happen once.
2. **Notes** (`source_notes`, kind `nte`) belong to a highlight (and take its page), to a page
   that has text, or to the whole source.
3. **Nothing is deleted.** `highlight.remove` / `source_note.remove` set `removed_at` and emit an
   event; the window hides them and says how many are hidden. Triggers refuse deletion, changes
   to a highlight's place or words, changes to a note's text, un-removing, and a second evidence
   link. Recolouring is a revision with an event.
4. **Inspection events** are kind and ids only. `research.highlight_added` carries asset, page,
   character span and colour, never the source's words; notes carry the student's own words.
   The Reader records `source_opened`, `page_viewed` (a page that stayed in the middle band of
   the view for 2 s, once per opening — coarse by design), `source_set_aside` with a reason /
   `source_restored` ("Back in use"), and `sources_compared` when a second source is opened
   beside the first. A highlight also adds a `passage_highlighted` research-activity row (so
   Project insights counts it per source) unless recording is paused; the highlight itself is
   the student's work and is kept either way.
5. **Side by side.** "Compare with…" opens a second source next to the first in the centre panel;
   each pane has its own selection, highlights and save bar, so evidence is saved from either.
6. **Mixed PDFs.** The extractor child returns each page's text when some pages have no text
   layer. The parent draws only those pages and reads them with Tesseract (up to 300); pages with
   a text layer keep their own text; the text is rebuilt page by page so every locator names its
   true page. The OCR'd pages are stored (`asset_visual.ocr_pages`) and returned by
   `asset.visual`; the Reader labels them "read by OCR" and says OCR is less certain. A fully
   scanned PDF lists every page it read. Without Tesseract the text pages are still read and the
   scanned pages stay empty — nothing is invented.

Migration: project `source_viewer` (adds `asset_visual.ocr_pages`, `highlights`, `source_notes`).
Kind: `Highlight = "hlt"`. Query: `annotations.list {asset_id}`.

## Consequences

- A highlight, a note and the evidence made from a highlight all point at the exact place in
  the original.
- Page-view counts are coarse (whole pages, two seconds); they show reading, not attention.
- Without Tesseract a mixed PDF's scanned pages have no words and are not yet listed as such in
  the Reader (only OCR'd pages are listed).
- Notes cannot be edited yet (a change of mind is a new note; the old one can be removed).

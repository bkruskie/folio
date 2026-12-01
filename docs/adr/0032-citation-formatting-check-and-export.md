# ADR-0032: Citation formatting, the six-step citation check, and paper export

Status: accepted (2026-12-01)

## Context

A reference existing in a paper does not mean the citation is sound. Students need references
formatted correctly in APA 7, MLA 9, Chicago 17 or IEEE. They need to see, for each citation,
what has been checked and what has not. And they need the paper written out as a real Word
document or PDF, laid out as their style requires. None of this may invent a field, a page or a
year.

## Decision

### `crates/cite`: a pure formatting engine with style definitions

No I/O and no storage. A style is a `StyleDef` made of three things:

* a template per kind of source: the ordered `Part`s a reference is built from (authors, date,
  title, container, publisher, retrieved, link);
* the fields each kind needs in that style;
* `Rules`: names, dates, titles, sorting, year suffixes, numbering, and in-text citations.

The engine walks the template and skips any part that has nothing to show. Adding a style means
adding a definition; the engine does not change.

The output is rich-text runs (`TextRun{text, italic}`) plus `missing` (absent fields, in words).

* Where a style itself prescribes "n.d.", Folio writes it and also reports the date as missing.
* A missing title shows as a visible "[no title]".
* Titles are never re-cased.

`Bibliography` handles ordering and in-text forms:

* It sorts each style's list.
* It gives same-author, same-year works a/b suffixes in APA and Chicago author-date.
* It numbers IEEE entries in order of first citation.
* It produces parenthetical and narrative in-text citations with page or paragraph locators.
* For Chicago notes it produces full first notes and short notes.

Covered so far:

* **APA 7:** 1, 2, 3–20 and 21+ authors; organisations; title in the author position;
  `https://doi.org/` links; retrieval dates only for undated pages; personal communications cited
  in text only.
* **MLA 9:** containers, "et al.", and access dates for undated web pages.
* **Chicago 17:** author-date, and notes-bibliography basics.
* **IEEE:** the core forms.

### `domain::citecheck`: six steps, computed each time

The check reads sources, evidence, claims and, when the editor's `documents` table exists, the
`citation` nodes in papers. For every citation it reports six steps, each `done`, `attention`,
`waiting` or `problem` with a reason in words:

1. source identified;
2. metadata verified (every field the style needs is present and checked by the student);
3. evidence extracted (a quotation found word for word, with its page);
4. evidence associated with a claim;
5. relevance reviewed;
6. formatting validated.

Step 5 belongs to the student alone:

* `citation.relevance.decide` is granted to the user only.
* `citation.relevance.suggest` is granted to the assistant only, and is stored as a suggestion.
* "Does not support" needs a reason.
* Both commands require an accepted link between the claim and the evidence.
* Both commands are audited.

Findings, each with a fix in words:

* missing page for a direct quotation;
* malformed DOI;
* never cited;
* cited but not in the registry;
* inconsistent style;
* a source-reporting claim without evidence;
* incomplete reference.

Queries are `citations.check {style}`, `references.list {style, cited_only}` and
`citations.report {style, format}`. Project migration `citation_relevance` holds only the
decisions and suggestions. Everything else is computed.

### `crates/export`: one layout model, five writers, no dependencies

`render(body, settings, sources, assets, format)` knows nothing about storage. It first builds one
layout model from the ProseMirror contract. The model holds:

* the style's front matter: an APA 7 student title page; MLA's heading block; IEEE's title block;
* the text with citations formatted;
* the reference list on a new page, with hanging indents;
* notes. Footnote nodes become notes, and so do Chicago citations.

Five writers turn that one model into DOCX, PDF, HTML, Markdown and plain text, so every format
carries the same words.

* **DOCX:** a stored ZIP of WordprocessingML, written by hand.
  * Letter pages with one-inch margins; Times New Roman 12 pt; double spacing.
  * A header with the page number (and the MLA surname, or a running head if one is set).
  * Real Word footnotes, tables, and inline images.
  * Byte-for-byte reproducible.
* **PDF:** written by hand with the standard Times fonts and WinAnsi encoding, with real line
  breaking.
  * JPEG images are embedded as they are.
  * 8-bit non-interlaced grey, RGB and palette PNGs are embedded through Flate with PNG predictors,
    so no decoding is needed.
  * Other images show a labelled placeholder.
  * Notes go on a final "Notes" page.
* **HTML:** standalone, with images as data URIs.

The host's `export_document_dialog {document_id, format}` reads the document from the `documents`
table and says "No document yet" before opening any dialog if there is none. It writes only to the
path chosen in the save dialog.

## Consequences

* Golden tests: the DOCX is unzipped and its XML checked. The PDF is read back with PDFium for
  words, page order and page numbers. Samples were also checked by eye, and the DOCX opens in
  LibreOffice.
* Not yet done (the PDF fonts, page-foot notes, links, Word lists and PNG items are done in
  ADR-0035):
  * PNGs with alpha channels and 16-bit PNGs are not placed in PDFs.
  * PDF footnotes are endnotes, not page-bottom notes.
  * DOCX lists use a marker and a tab rather than Word numbering.
  * MLA and Chicago coverage is "basics", not every container case.
  * Hyperlinks in DOCX and PDF are plain text.
  * Fonts are not embedded in the PDF (standard 14 fonts), so non-Latin-1 characters print as "?".

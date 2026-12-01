# ADR-0035: Professional exports — embedded fonts, page-foot notes, live links, Word lists, every PNG

Status: accepted (built). Completes the gaps listed under "Not yet done" in ADR-0032.

## Context

ADR-0032's exports carried the right words but not yet the finish of a professional paper: the PDF
used the standard Times fonts (anything outside Latin-1 printed as "?"), footnotes were endnotes
on a final page, DOIs and URLs were plain text, Word lists were a typed marker and a tab, and PNGs
with transparency or 16-bit samples became placeholders. Folio stays offline and keeps its
dependencies permissive.

## Decision

All of it lives in `crates/export`; the layout model and `render` signature are unchanged apart
from two additions to the model (`Run.link`, `PKind::ListItem(ListMark)`) and
`Doc.number_title_page`.

1. **Embedded typeface.** The PDF embeds **Source Serif 4** (regular, italic, bold, bold italic;
   SIL OFL 1.1, from the `source-serif` 4.5.1 npm package, files and SHA-256 in
   `crates/export/THIRD_PARTY_NOTICES.md`, checked by a test). It is compiled in
   (`include_bytes!`), never fetched. `font.rs` reads `cmap`, `hmtx`, `head`, `hhea`, `OS/2`,
   `post`, `loca` and `glyf`, and subsets by keeping glyph numbers and dropping the outlines of
   unused glyphs (composite parts kept). Each face is a `Type0` font with `Identity-H`, a
   `CIDFontType2` descendant, a `CIDToGIDMap` stream, exact widths (`/W`) and a `ToUnicode` CMap.
   Each distinct character gets its own CID, so even a character the face lacks (CJK, Arabic…)
   keeps its Unicode value: it prints as the font's empty box but is searched and copied
   correctly. Page content streams are Flate-compressed. A sample paper is about 30 KB.
   Source Serif was chosen because Liberation Serif (Times-metric) was not obtainable through the
   reachable registries; the PDF computes its own line breaks with Source Serif's widths, so
   metric compatibility with Times New Roman (the DOCX face) is not needed.
2. **Notes at the foot of the page.** Footnotes and Chicago citation notes are placed on the page
   whose line refers to them: 10 pt, single-spaced, under a two-inch rule. A line moves to the next
   page with its notes when they do not fit, unless the line and its note's first lines fit — then
   the rest of a long note continues at the foot of the next page (in at most its lower half),
   before that page's own notes. No "Notes" page remains in PDF. Adjacent note numbers are shown
   as "3,4".
3. **Links.** The model marks web addresses (`http(s)://…`, trailing sentence punctuation
   excluded) and DOIs (`doi: 10.…` → `https://doi.org/…`) in every run, and honours TipTap `link`
   marks (http, https, mailto only). PDF: `/Link` annotations with `/URI` actions over the text,
   one rectangle per line piece; addresses may break after a single slash. DOCX: `w:hyperlink`
   with external relationships, in the document and in `footnotes.xml.rels`, character style
   `Hyperlink` (left unstyled, so print stays black). HTML: `<a href>`. Markdown: `<url>` or
   `[text](url)`.
4. **Word lists.** `numbering.xml` holds one bullet and one decimal abstract definition (nine
   levels: •/– and 1./a./i.); each list in the paper is its own `w:num`, so numbered lists restart,
   with a `startOverride` for lists that begin past 1. Items carry `w:numPr` with their depth.
   The PDF and plain text use the same markers.
5. **Every PNG in PDF.** PNGs are decoded with the `png` crate (pure safe Rust,
   `forbid(unsafe_code)`, MIT/Apache-2.0) to 8-bit grey or RGB plus alpha; alpha (and palette
   transparency) becomes an `/SMask`; 16-bit samples keep their high byte; interlaced files go through the same decoder (not yet
   tested with a sample).
   Limits: 40 million pixels and a 320 MB decoder allocation; past that, a labelled placeholder.
   **Note on ADR-0034:** pictures are otherwise decoded only in the extractor child. Here the
   decode runs in the exporting process, on images the student placed in their own paper (already
   checked on import), with a memory-safe decoder and caps. If the owner prefers strict
   isolation, the host can pre-decode through the extractor child and pass RGBA; the export
   crate would only need a second `Asset` form.
6. **Running heads.** APA 7 student paper: the page number alone, flush right, on every page
   including the title page; the running head appears only if the student sets one. MLA: "Surname
   N" flush right on every page, half an inch from the top. Chicago: the title page is counted but
   shows no number (DOCX: `w:titlePg` with an empty first-page header).

New dependencies: `miniz_oxide` 0.8 (MIT/Zlib/Apache-2.0) and `png` 0.18 (MIT/Apache-2.0), both
already in the lock file through other crates. Tests now read PDFs with `pdfium-render` directly
(one binding per test process) instead of through `extractor`.

## Consequences

* Tests (26 in `export`): PDFium reads back "Łódź", "naïve", "Ψ", "Ωmega", "Москва" and "北京"
  and the embedded subset fonts; a rendered page has the glyphs drawn; every footnote is on its
  reference's page and below it, at the foot, in APA and Chicago notes, and a long note continues
  on the next page below that page's text; link annotations exist for a link mark, a bare URL, a
  reference DOI, a reference URL and a DOI inside a footnote, and lie over their text; a
  half-transparent RGBA PNG renders white where transparent and blue where opaque, and a 16-bit
  PNG renders green; MLA headers read "Jensen N"; the Chicago title page has no number; DOCX
  numbering levels, restarts and start values; DOCX hyperlink relationships in the document and
  footnotes. Samples were rendered to PNG (PDF via Poppler; DOCX through LibreOffice) and checked
  by eye: lists numbered by Word numbering (c., d. for a nested list starting at 3), live links
  kept by LibreOffice, notes at the foot.
* Not done: kerning and ligatures (GSUB/GPOS) are not applied; no CJK/Arabic/Hebrew glyphs in the
  PDF (shown as boxes, text kept); no right-to-left layout; widows and orphans are not controlled;
  the HTML export still lists notes at the end and flattens nested lists.

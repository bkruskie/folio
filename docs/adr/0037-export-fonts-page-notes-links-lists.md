# ADR-0037: Professional exports — embedded fonts, page-foot notes, live links, Word lists, every PNG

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
5. **Every picture, decoded only in the sandbox.** *(Revised: the owner decided picture
   decoding must stay in the extractor child.)* The host reads each picture's stored bytes and
   sends them, one picture per child, to the limited extractor child (`mode: "picture"`); a
   Glass Screen figure sends its source with the region (and page). The child decodes PNG, JPEG
   and WebP with the `image` crate under ADR-0034's limits and returns **8-bit RGBA, at most
   2,000 px a side** (reduced, never enlarged; 16-bit samples scaled to 8 bits; palettes and
   `tRNS` expanded to alpha). The parent checks only that the answer is the size it says
   (`export::Picture::new`: exactly width × height × 4 samples, ≤ 40 MP) and never parses a
   picture file. `crates/export` receives `Asset::Picture` or `Asset::Unreadable(reason)`:
   PDF writes grey or RGB samples with Flate and alpha as an `/SMask` (only when some pixel is
   not opaque); DOCX and HTML embed a PNG that Folio writes from those samples (`img::encode_png`,
   filter "up", zlib) — the original file is never copied into the paper. A picture the child
   refuses, or whose child crashes or reaches a limit, prints "[Picture not shown: *alt*.
   *reason*.]" in that place in every format; the rest of the paper is written. The `png` crate
   is no longer a dependency of `export`.
6. **Running heads.** APA 7 student paper: the page number alone, flush right, on every page
   including the title page; the running head appears only if the student sets one. MLA: "Surname
   N" flush right on every page, half an inch from the top. Chicago: the title page is counted but
   shows no number (DOCX: `w:titlePg` with an empty first-page header).

New dependency: `miniz_oxide` 0.8 (MIT/Zlib/Apache-2.0), already in the lock file through other
crates (`png` 0.18 was used at first and removed when decoding moved to the child). Tests now read PDFs with `pdfium-render` directly
(one binding per test process) instead of through `extractor`.

## Consequences

* Tests (26 in `export`): PDFium reads back "Łódź", "naïve", "Ψ", "Ωmega", "Москва" and "北京"
  and the embedded subset fonts; a rendered page has the glyphs drawn; every footnote is on its
  reference's page and below it, at the foot, in APA and Chicago notes, and a long note continues
  on the next page below that page's text; link annotations exist for a link mark, a bare URL, a
  reference DOI, a reference URL and a DOI inside a footnote, and lie over their text; a
  half-transparent picture renders white where transparent and blue where opaque; an
  undecodable picture is a labelled placeholder in PDF, DOCX and HTML. Through the child
  (`app/tests/export_pictures.rs`): a hostile PNG (a 60,000² header over a few bytes) fails only
  its own picture and the app keeps answering; a half-transparent RGBA PNG and a 16-bit PNG
  print blue/white and green when the PDF is drawn; `extractor/tests/images.rs` checks alpha,
  16-bit scaling, palette transparency, JPEG/WebP and the 2,000 px cap; MLA headers read "Jensen N"; the Chicago title page has no number; DOCX
  numbering levels, restarts and start values; DOCX hyperlink relationships in the document and
  footnotes. Samples were rendered to PNG (PDF via Poppler; DOCX through LibreOffice) and checked
  by eye: lists numbered by Word numbering (c., d. for a nested list starting at 3), live links
  kept by LibreOffice, notes at the foot.
* Not done: kerning and ligatures (GSUB/GPOS) are not applied; no CJK/Arabic/Hebrew glyphs in the
  PDF (shown as boxes, text kept); no right-to-left layout; widows and orphans are not controlled;
  the HTML export still lists notes at the end and flattens nested lists.

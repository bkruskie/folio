# ADR-0047: Layout tools — formatting, named styles and presets, page setup and sections, tables, contents and cross-references

Status: accepted (built). (Renumbered to 0047 at the merge; 0044–0046 are originality, sandboxed pictures and the writing checker.)

## Context

Students expect the layout tools of Docs and Word. Folio's paper had bold, italic, underline,
three heading levels and one fixed page per citation style. Every new tool must be stored in the
document contract, checked by the core, recorded honestly in the process record, and come out the
same in DOCX, PDF and HTML. Old papers must open and export unchanged in meaning.

## Decision

1. **Contract (additive).** New marks: `strike`, `superscript`, `subscript`, `smallCaps`,
   `textStyle{fontFamily, fontSize, color}`, `highlight{color}`, `link{href}` (https/http/mailto
   or `#seg_…`/`#bookmark`). Paragraph/heading/caption attributes: `textAlign`, `lineHeight`
   (multiple of single), `spaceBefore/After`, `indentLeft/Right/First` (points; negative first =
   hanging), `keepNext`, `keepLines`, `pageBreakBefore`, `widowControl`, `bookmark`, `tabs`;
   paragraphs also `styleId`. Headings 1–6. Lists: `listStyle` (disc/circle/square/dash;
   decimal, `)` forms, alpha, roman, outline) and `continueNumbering`. Tables: `borders`,
   `borderColor`, `repeatHeader`, `tableTitle`; cells: `colspan/rowspan/colwidth`, `align`,
   `valign`, `background`. New nodes: `horizontalRule`, `sectionBreak{kind, setup}` (the one
   attribute allowed to be an object; a strict `SectionSetup`), `tableOfContents{kind
   contents|figures|tables, levels, title}`, inline `crossRef{targetId, show}` (the target must be
   a passage of the paper). `domain::layout` checks every value; refusals change nothing.
2. **Settings.** `DocumentSettings.layout` (`csm::layout::PaperLayout`, optional, omitted when
   absent): `preset` (style guide), `page` (first section's `SectionSetup`) and `styles` (changes
   to the named styles Normal, Title, Heading 1–6, Quote, Caption, Abstract, References, TOC).
   Presets live in `csm::layout` and are written to `ui/src/contracts/layout-presets.json` by a
   test, so window and export cannot drift. A style resolves like Word's "based on Normal": the
   guide's Normal with the student's changes, then what the guide sets differently for the style,
   then the student's changes to it. With no layout every paper is exactly its guide's student
   format (Times New Roman 12, double, half-inch indents, hanging references). Units are points.
3. **Provenance.** Formatting is not authorship. The window does not report mark/attribute-only
   transactions as typed. Each save diffs the shapes of passages: same words with different marks
   or attributes, and layout blocks added or removed, give one audited `document.formatted` event
   (passages, attributes changed, marks changed); no segment history. Settings changes to the
   layout give `document.layout_changed` (`preset`, `page`, `style:<id>`).
4. **Export.** The layout model carries each paragraph's style id and own formatting, run
   formatting, sections, tables with cells, rules, contents and cross-references (twips, half
   points, 240ths: exact). Figures and tables are numbered by order (as `paperfigures`).
   * **PDF** is rewritten as measure-then-place: lines, rows and pictures become items; items
     are placed into columns and pages honouring keep-with-next, keep-lines-together and widow /
     orphan control (a chain that does not fit moves to the next column whole), page break
     before, section page sizes/margins (mirrored, gutter), columns (balanced before a continuous
     break), headers and footers per section with first/even variants and `{page}`, `{pages}`,
     `{title}`, `{author}`, `{running_head}`, page number formats and restarts, line numbers,
     repeated table headers, internal links and named destinations. Contents lists and page
     cross-references take their numbers from a layout pass (repeated until stable). Notes keep
     their ADR-0037 behaviour.
   * **Fonts:** Liberation Serif/Sans/Mono 2.1.5 (SIL OFL 1.1, metrics of Times New Roman, Arial,
     Courier New; files and hashes in `THIRD_PARTY_NOTICES.md`, checked by a test) join Source
     Serif 4. Times New Roman (the guides' face, as DOCX always named it) now prints in PDF with
     Liberation Serif instead of Source Serif 4.
   * **DOCX:** real Word styles from the resolved styles, direct formatting only where set,
     `sectPr` per section with header/footer parts and fields, numbering per list (continued lists
     share an instance), `gridSpan`/`vMerge`/shading/borders, a TOC field and PAGEREF fields with
     the PDF's numbers cached, bookmarks for referenced places.
   * **HTML:** styles as classes, sections as pages of their size with columns and headers.
5. **Editor.** MIT TipTap only (no Pro): own marks/nodes for the above; menu bar and toolbar
   (`LayoutBar.tsx`), dialogs for paragraph, page setup (paper or the current section), styles and
   presets (update from selection, reset), table, link, bookmark, cross-reference, symbols, word
   count (with and without the reference list from `references.list`), shortcuts; ruler with
   indent sliders and tab stops; zoom; print layout (page width, margins, columns) or web layout.
   Contents lists and cross-references are drawn live from the paper. Document colours come from
   a token palette (`documentPalette`, contrast-checked) or a custom colour.

## Consequences

* Tests: csm 3 (presets complete and valid, refusals, section inheritance, presets file);
  domain `tests/layout.rs` (every feature kept, old papers accepted, 23 refusals, formatting
  events vs edits, settings layout checked and audited); export `tests_layout.rs` 7 + ignored
  sample (DOCX XML, HTML, and PDF read back with PDFium: colours by pixel, sizes, sub/superscript
  positions, centring, flush right, justification, indents, hanging, spacing, tab stops, widows
  and orphans, keep-with-next and keep-lines across many paginations, page break before, styles
  and inheritance, IEEE two columns, A4/landscape sections, first/even/odd headers, footers,
  mirrored margins, line numbers, balanced continuous section, list markers and continuation,
  tables with widths/spans/shading/repeated headers/captions, contents with correct page numbers,
  cross-references, internal destinations); UI `layout.test.tsx` 7 (two with axe). A sample was
  rendered (PDF with Poppler, DOCX with LibreOffice) and checked by eye: both paginate alike.
* The editor does not paginate live: print layout shows the page width, margins and columns and
  marks page and section breaks; exact pages are the export's.
* Not done: right/centre/decimal tab stops (left only); small capitals print as capitals in the
  PDF text layer (copy gives capitals); highlight colours in DOCX are cell shading (`w:shd`), not
  Word's named highlights; per-section columns are not drawn in the editor (the first section's
  are); balanced columns ignore keep rules; footnotes stay page-wide in multi-column sections;
  Word's TOC is refreshed by Word (F9) — Folio caches its own page numbers.

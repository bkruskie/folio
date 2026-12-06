# ADR-0076: PDF hyphenation, index layout and cross-references, endnotes per section, no tooltip over an open menu

Status: accepted (built). Follows ADR-0072, which left these as "not done": PDF hyphenation, index
letter headings and multi-column indexes, "See" entries and page ranges, endnotes at the end of
each section. Also fixes the ribbon tooltip that covered the first tile of a gallery.

## Decision

### 1. The PDF hyphenates with Liang's patterns

- `export::hyphen`: Frank Liang's algorithm (TeX's), Folio's own code (no new crate). Patterns
  and exceptions are parsed lazily from three **unmodified** hyph-utf8 files compiled into
  `export` (`crates/export/hyph/`): `hyph-en-us.tex` (FSF all-permissive), `hyph-en-gb.tex` (MIT),
  `hyph-es.tex` (MIT). Each licence was read from the file's own header and recorded in
  `crates/export/THIRD_PARTY_NOTICES.md` (with SHA-256, checked by a test) and `deny.toml`.
  Other hyph-utf8 files carry other licences; none is bundled without its own check.
- Minimums from the files: English 2 letters before the break and 3 after; Spanish 2 and 2.
  An exception (`\hyphenation{ta-ble}`) wins over the patterns.
- The paper names its language in `PaperLayout.language` (BCP 47; checked by `PaperLayout::check`);
  unset means English as the writing check reads it (US patterns). `en-GB`/`en-IE`/`en-AU`/`en-NZ`/
  `en-ZA`/`en-IN` use the British file, any other `en` the American, `es-*` the Spanish. Any other
  language: **no hyphenation in the PDF**, and the UI says so ("The PDF has no hyphenation patterns
  for French: words wrap whole there").
- Line breaking (`pdf::lines`) stays greedy: when a word does not fit, the last allowed break that
  leaves the first part plus a hyphen within the line is taken, and the rest goes on to the next
  line (and may break again). Only when the paper's hyphenation is Automatic, and only in body
  text, quotations, list items, captions and plain paragraphs; never in headings, title-page
  lines, references, contents/index lines, table cells or notes, nor in a paragraph with
  `noHyphen`. Within a paragraph a word is never broken when it is part of a citation
  (`Run.whole`), a link, a cross-reference or a page number; when it is all capitals; when it has
  digits, a hyphen, a slash, an at sign or an apostrophe; when it is shorter than five letters; or
  when a change of formatting, an equation or a note falls inside it.
- The editor's live pagination uses the PDF layout (ADR-0055), so pages on screen follow the
  hyphenated PDF. DOCX writes the paper's language in `w:docDefaults` (`w:lang`) so Word
  hyphenates in it; the HTML page's `lang` is the paper's language.
- Layout › Hyphenation ▾ gains **Hyphenation options** (automatic on/off, the paper's language)
  and a line saying what the PDF does for that language.

### 2. Index: letter headings, two columns, "See", page ranges

- The index block (`tableOfContents` of kind `index`) takes `columns` (1 or 2) and `letters`
  (bool); the core checks both. **Insert Index** opens the **Index** dialog (as Word): columns and
  letter headings, with a small preview; when the paper already has an index, OK changes it
  (one undoable step).
- `indexEntry.see` (up to 200 characters, no `"`): Mark Entry's **Options › Cross-reference:
  See …**. The entry then lists "Term. See Other" instead of a page ("See also" beside pages).
- Page ranges: consecutive arabic page numbers of one entry print as "3–5" (`model::page_ranges`);
  the range links to its first place. Roman or other numbers stay as they are.
- Letter headings: the first letter, capitalised without accents ("Ética" under E); digits and
  symbols under "#" (`model::index_letter`).
- **DOCX:** `INDEX \e ", " \c "N" [\h "A"]`; XE fields `XE "Term" \t "See Other"`; a letter heading
  in Word's "Index Heading" style in the cached result. A two-column index is set between two
  continuous section breaks (the first with two columns), as Word does when it inserts one; the
  title stays above, across the page. **PDF:** the same continuous sections (balanced columns,
  ADR-0047). **HTML:** the section's columns. Markdown and text: one column, letters as lines.
- Sections added around an index are flagged `Section::around_index` and do not count as the
  student's sections (endnotes per section, below).

### 3. Endnotes at the end of each section

- `EndnotePlace::EndOfSection` ("End of each section" in the Footnote and Endnote dialog). Numbering
  runs on through the paper (Word's default "Continuous").
- Model: each endnote remembers which of the student's sections it is in; `Block::SectionEndnotes`
  goes before each student section break whose section has endnotes, and one after the last
  section's text, **before the references** (the reference list is Folio's own matter; Chicago
  puts notes before the bibliography). PDF, HTML, Markdown and text print "Notes" ("Endnotes" when
  the paper also has footnotes) and the notes there, with no page break.
- DOCX: `w:endnotePr/w:pos="sectEnd"`; Word prints each section's endnotes itself. The last section
  ends where its notes are collected (before the references, as for "before the references"); the
  sections around a two-column index carry `w:noEndnote` so their notes wait for the student's
  section they belong to.
- On screen: each section's list is drawn before its section break (a widget), the last after the
  paper's last line.

### 4. No tooltip over an open menu or gallery

The chrome's tooltip layer (`TipLayer`, ADR-0065) showed the button's tooltip on focus and could
keep or re-show it while the button's gallery was open, covering its first tile (keyboard opening
never fired the `pointerdown` that hid it). Now a control whose `aria-expanded` is true shows no
tooltip; a `MutationObserver` on `aria-expanded` hides the tip the moment a menu opens, however it
was opened (mouse, Enter, KeyTip). CSS tooltips elsewhere follow the same rule
(`[data-tip][aria-expanded="true"]` shows none). `ui/e2e/ribbon.mjs` opens every ribbon menu on every
tab by mouse and by keyboard and fails if a tooltip overlaps the open menu.

## Consequences

- Contract: `PaperLayout.language`, `EndnotePlace::EndOfSection` (ts-rs regenerated);
  `tableOfContents.columns/letters`, `indexEntry.see` checked by the core. No migration: these
  live in the paper's settings and body.
- Fixed words in exports stay English ("Index", "Notes", "See"), as before.
- Not done: Word's "Hyphenation zone" and "Limit consecutive hyphens"; hyphenation in table cells
  and notes; a hyphenation "Manual" mode; patterns for other languages; localised "See"/"Notes" in
  exports of Spanish papers; per-section restart of endnote numbers; page ranges marked as a range
  (Word's XE `\r` bookmark ranges).

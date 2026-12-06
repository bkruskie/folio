# Citing {#citing}

Citations in Folio point at real things: a source, a page, or a saved passage. The reference list
is built from what you cited, in your style, and the citation check says what is still open for
each citation.

## Insert a citation {#cite}

![The Cite dialog: choose a source, add a page.](img/citing-dialog.webp)

Put the cursor where the citation goes and choose **Insert › Cite** or **References › Insert
citation**. Choose:

- a **source as a whole work**, with an optional page (`12` becomes "p. 12", `12-14` "pp. 12–14");
- or a **saved passage** ([Evidence](#evidence)), which carries its page and lets the check confirm a quote word
  for word.

The citation appears in the paper in your style, for example (Okonkwo, 2023, p. 4). Click it to
see what it points at. If a source has no details yet, the dialog says where to give them.

**Research › Cite this source** cites the source you are reading.

## Citation styles {#citation-styles}

**References › Citation style** chooses APA 7, MLA 9, Chicago 17 (notes or author-date) or IEEE.
If your assignment (in **File › Info › Project details**) asks for another style than the paper
uses, the citation check says so.

### Preview a style change {#style-change}

![The style-change preview: every citation and reference before and after.](img/citing-style-change.webp)

Choosing another style (or the ↘ on References › Citations) first shows a **preview**: every
in-text citation and every reference before → after, how many places change, what the new style
needs that your sources lack, and the layout changes (title page, headings, reference heading).
It also finds **citations typed by hand**, like "(Okonkwo, 2023, p. 4)", and offers to link each
one to its source so it follows the style from then on. Nothing changes until you choose
**Apply**; afterwards **Switch back** undoes it, and the change is in the record.

## Managing sources {#manage-sources}

**References › Manage sources** opens the [Source Manager](#source-manager). Check each source's details: a reference
is only as good as its author, title, date and identifiers. Values Folio detected are marked as
such until you confirm them.

## The reference list {#references-list}

![References tab: insert citation, style, bibliography, citation check.](img/citing-references.webp)

**References › Bibliography** shows the reference list exactly as the style writes it: every
source you cited, and only those. Exports put it at the end of the paper under the heading your
style uses (References, Works Cited, Bibliography).

## The citation check {#citation-check}

![The citation check: each citation with its six steps.](img/citing-check.webp)

**References › Citation check** looks at every citation in six steps:

1. **Source identified**: the citation points to a source in the project.
2. **Details verified**: author, title, date and so on are filled in and confirmed by you.
3. **Evidence extracted**: the exact passage is saved with its place.
4. **Linked to a claim**: the evidence supports a statement in your paper.
5. **Relevance reviewed**: you decided that it really supports the claim. Only you can do this
   step.
6. **Formatting validated**: the citation and reference follow the chosen style.

It also lists sources cited but missing from the references, references never cited, quotations
without a page, malformed DOIs and missing dates. A citation is never "verified" just because a
reference exists.

The check suggests; you decide. Each finding says what to do and where.

## Footnotes and notes styles {#notes}

In Chicago notes style, citations become numbered footnotes. **References › Insert footnote**
(**Ctrl+Alt+F**) adds your own note; **Next footnote ▾** moves to the next or previous footnote or
endnote.

## Endnotes {#endnotes}

**References › Insert endnote** (**Ctrl+Alt+D**) adds a note that is collected at the end of the
paper instead of the foot of the page. Endnotes are numbered on their own (i, ii, iii by default,
as in Word), so a paper can have both kinds.

- The ↘ launcher of the Footnotes group opens **Footnote and Endnote**: the numbering of each kind
  (1, 2, 3 · i, ii, iii · a, b, c…) and where endnotes go: **before the references** (Chicago's
  "Notes" page), **at the end of each section** (Word's "End of section": each section's endnotes
  follow its last line; the last section's come before the references), or **at the end of the
  document**, after them (Word's default).
- **Convert** turns every footnote into an endnote, every endnote into a footnote, or swaps them.
  A single note can be converted from the same dialog when the cursor is on it.
- The paper shows the endnotes after its last line (or, at the end of each section, before each
  section break), each with its number; click one to go to the place that refers to it. Numbering
  runs on through the paper.
- Exports keep them: real Word endnotes in DOCX (Word renumbers them as you edit), and a "Notes"
  page in PDF, web page, Markdown and plain text. When the paper also has footnotes, that page is
  called "Endnotes". At the end of each section, PDF, web page, Markdown and text print a short
  "Notes" list under each section's last line instead, and DOCX asks Word to do the same.

## Index {#index}

An index lists the paper's important words alphabetically with the pages where they appear.

1. Select a word or phrase and choose **References › Mark entry** (**Alt+Shift+X**). Change the
   entry if you like, and add a **subentry** to file it under the main word ("Photosynthesis ›
   light reactions"). **Mark all** marks every place the same words appear, in capitals or not; each entry keeps the
   words as you typed them. Spaces and punctuation around the selection are left out of the
   entry, and an entry of only punctuation is refused.
   Under **Options**, **Cross-reference: See …** points the entry at another one instead of a
   page ("Asphalt. See Pavement"; beside pages it reads "See also").
2. Put the cursor where the index should go (usually the end) and choose **Insert index**. The
   **Index** dialog sets it out: **Columns** 1 or 2, and **Letter headings** (A, B, C…) before
   each letter's entries. Choosing **Insert index** again when the paper has an index changes that
   index.
3. **Update index** brings it up to date after you edit. It also updates by itself as you type.

Pages that follow one another print as a range ("Light, 3–5"); the same term on one page is
listed once.

In print layout the index shows the page numbers from Folio's live pagination; in web layout,
where there are no pages, it shows "–" until you switch to print layout. A marked entry is
invisible in the paper except for a thin dotted mark you can hover to read.

Exports: in DOCX each mark is a Word **XE** field (a cross-reference carries `\t "See …"`) and the
index is an **INDEX** field with Word's switches (`\c "2"` for two columns, `\h "A"` for letter
headings), so Word's *Update field* rebuilds it; a two-column index sits between continuous
section breaks, as Word sets it. PDF, web page, Markdown and plain text print the index with the
pages of the PDF layout, in two columns where asked (PDF and web page).

## Lists of figures and tables {#captions}

**References › Table of figures** and **List of tables** insert lists built from the captions.
**Cross-reference** inserts a reference to a figure, table, equation or heading that updates when
numbers change.

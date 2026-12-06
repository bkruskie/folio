# Writing and layout {#writing}

The paper is a real page: margins, headers and footers, page numbers, a title page, tables,
figures, footnotes, equations and code. What you see is what Word or the PDF will get.

## Typing and saving {#typing}

Click the page and type. Folio saves a moment after you stop and when the window closes; the
status bar says **Saved**. If Folio could not save, it says **Not saved** and offers **Try again**.
**Ctrl+Z** undoes, **Ctrl+Y** redoes. Text pasted from elsewhere keeps its words but not its
fonts, colours or pictures from the web, and the record notes that it was pasted.

## Styles {#styles}

![Home › Styles: Normal, Title, Heading 1–3, Quote and more.](img/writing-styles.webp)

Use **Home › Styles** for headings and quotations rather than making text bigger by hand. Styles
give the paper its outline, its table of contents and a correct export. The ↘ launcher changes a
style for the whole paper. **Layout › Style** shows the rules of your citation style (for APA 7:
1-inch margins, double spacing, 12-point font) and applies them in one step.

## Page setup {#page-setup}

![Layout › Margins menu open.](img/writing-page-setup.webp)

**Layout** has **Margins**, **Orientation**, **Size**, **Columns**, **Breaks** and **Line numbers**.
The ↘ launcher opens Page setup with every setting at once. **View › Ruler** shows a ruler over the
page; drag its markers to set indents.

### Hyphenation {#hyphenation}

**Layout › Hyphenation ▾** chooses **None** (words are never broken, the default) or **Automatic**
(long words are broken at the end of a line where English allows, which evens out justified text).
**Don't hyphenate this paragraph** keeps the paragraph the cursor is in whole, whatever the
setting, as Word's paragraph option does.

- **Hyphenation options** (at the foot of the menu) turns automatic hyphenation on or off and
  sets the **language of the paper**: English as the writing check reads it (US or UK under
  **Review › Language**), English (United States), English (United Kingdom), Spanish, or another
  language.
- The paper hyphenates as you type, in that language.
- DOCX turns on Word's automatic hyphenation (and keeps your paragraph exceptions) and tells Word
  the paper's language; a web page hyphenates in the reader's browser, in the same language.
- **The PDF hyphenates too**, with the same patterns TeX uses (Liang's method), bundled with
  Folio: American and British English and Spanish. Words in body text, quotations, lists and
  captions break at the end of a line where the language allows, with at least two letters
  before the hyphen and three after it in English (two and two in Spanish). Headings, title-page
  lines, the reference list, citations, web addresses and words in capitals are never broken,
  nor is a paragraph set to **Don't hyphenate**.
- In any other language the PDF wraps words whole; the menu and the options say so ("The PDF has
  no hyphenation patterns for French").

## Headers, footers and page numbers {#headers-footers}

**Insert › Header**, **Footer** and **Page number** edit what repeats on every page. APA's running
head and page numbers come from the paper's style and title-page details; you can change them.

## Title page {#title-page}

![The title page shown above the paper.](img/writing-title-page.webp)

**Insert › Title page** fills in a title page from the project's details: title, author,
course, instructor and date (APA and Chicago use one; MLA puts a heading on the first page). It is
shown above the paper as page 1. Choose **Edit title page** to change its details.

## Tables {#tables}

![A table with the contextual Table tab.](img/writing-table.webp)

**Insert › Table** draws a grid: choose rows and columns. While the cursor is in the table, the
**Table** tab adds and removes rows and columns, merges cells and sets the header row. Give the
table a caption so it is numbered and listed (**References › List of tables**).

## Figures {#figures}

**Insert › Pictures › Your figures and pictures…** places a picture from your sources or a captured page. Write **alt text** for
readers who cannot see it: what the picture shows that matters to your argument. A model's reading
of a picture is offered only as a suggestion; it goes into the alt text only if you copy it. The
figure's credit comes from its source.

On the page a figure looks as it will print, in your citation style: in APA 7 the number in bold
("Figure 1"), the title in italics on the next line, then the picture and the note with its
credit; MLA, Chicago and IEEE put one caption under the picture. A missing credit or alt text is
shown under the picture as a quiet notice with a button, on screen only: it is never printed.

## Pictures from a file {#picture-from-file}

**Insert › Pictures › From a file…** opens your computer's file dialog for one picture (PNG, JPEG
or WebP). Folio copies it into the project, exactly as it is, and opens the **Place a figure**
dialog with a preview of the picture: give it a title and **alt text** (needed before you can
insert it), the page in the source if it has one, and choose its **Credit** (the source the
picture comes from). **Esc** closes the dialog and puts you back in the paper. With no
source the figure has no credit, and Folio says so; it never writes a credit it does not have. The
picture is recorded as *imported from your computer* in the paper's record. **Your figures and
pictures…** places a picture or a saved figure that is already in the project.

## Arranging a picture {#picture-arrange}

Select a picture and the **Picture Format** tab appears. **Wrap text** chooses *In line with
text* (the picture on its own line), *Square* (the words flow beside it) or *Top and bottom*.
A centred or full-width picture set to *Square* moves to the left at half the column, so there is
room for the words beside it.
**Left**, **Centre** and **Right** choose its side, and **Size** its width as a share of the
column. Word documents keep all three. PDF keeps the side and the width, and puts a square-wrapped
picture on its own lines. HTML keeps all three. Plain text and Markdown keep only the picture.

## Resize, crop and rotate a picture {#picture-resize-crop}

Select a picture and drag one of its eight square **handles** to resize it, as in Word. The
proportions always stay (Folio never stretches a figure out of shape); the size snaps to 25, 33,
50, 75 and 100 % of the column, and holding **Alt** while you drag turns the snapping off. From the
keyboard, type the size in the **Width** field on the **Picture Format** tab (the arrow keys change
it by 1, Shift+arrow by 10), or press **Alt+Shift+→** and **Alt+Shift+←** with the picture selected.

**Crop › Crop by dragging** shows the whole picture with black crop handles: drag them in to hide
the edges, then press **Enter** (or **Keep crop**); **Esc** cancels. **Crop › Crop margins…** sets
what is cut from each side in per cent, with a preview. **Rotate** turns the picture 90° right or
left and flips it vertically or horizontally. **Reset** puts it back as placed.

None of this changes the picture itself: the original stays in your project and the crop, turn and
size are settings of the picture in the paper, recorded as formatting (never as writing). Word
documents keep them as Word's own crop and rotation, so they can be undone in Word too; PDF and
HTML show the picture cropped and turned.

## Figure title, alt text and credit {#picture-figure}

Select a figure and use the **Picture Format** tab: **Edit title** opens the Caption dialog for its
title and position, **Alt text** describes the picture for readers who cannot see it (it cannot be
left empty), and **Credit** chooses the source it credits and the page as printed. Folio writes
the credit itself from the source's details, in your style, and shows how it will print; it never
invents a missing detail.

## Text boxes {#text-box}

**Insert › Text box** adds a bordered box after the paragraph you are in, with the cursor inside.
What you type in it is your writing like any other, recorded as typing. As in Word, paragraphs
in a text box have no first-line indent, on screen and in every export. In a Word document it is a
real Word text box, anchored to its paragraph with the words above and below, so it can be moved
and resized in Word (older readers get a simpler drawing of the same box). Word allows no
footnotes in a text box, so a box holding a note is written as a bordered one-cell table instead.
PDF and HTML draw it as a box with a border; plain text marks it with rules and Markdown as a
quotation.

## Captions {#insert-caption}

**References › Insert caption** (also on the **Picture Format** tab) labels the picture, table,
display equation or code block at or next to the cursor: choose **Figure**, **Table**, **Equation**
or **Listing**, write what it shows, and choose where the caption goes (where your citation style
puts it, above or below; a listing's label and caption always go above the code).
You never type the number: Folio numbers figures, tables, equations and listings by their place and
renumbers them when you move, add or remove one. A table's caption needs a title, because titled
tables are the ones numbered and listed. An equation's number goes beside it.

### Caption numbering with chapters {#caption-numbering}

**Numbering…** in the Caption dialog is Word's Caption Numbering, for the label chosen: tick
**Include chapter number** and choose the separator, **-** (hyphen) or **.** (period). The chapter
is counted from your **Heading 1** headings, and the numbers start again at 1 in each chapter:
Figure 2-1 is the first figure after the second Heading 1. Before the first Heading 1 the chapter is
0, as in Word. Cross-references, the lists of figures, tables and listings, the paper on screen and
every export use the same numbers. Equations stay (1), (2), (3).

### Captions for code listings {#listing-captions}

A code block with a caption is a numbered **Listing** ("Listing 3"), printed with its label and
caption above the code. **References › Table of contents › List of listings** inserts a list of
them that keeps itself up to date, like the lists of figures and tables, and a cross-reference can
point at a listing.

## Equations {#equations}

![A display equation and a code block in the paper.](img/writing-equation.webp)

**Insert › Equation** adds a display or inline equation written in LaTeX (for example
`\frac{a}{b}`), with common formulas ready to insert. A broken equation says what is wrong, for
example "A { has no matching }". Give an equation a label to refer to it (**Equation reference**).

While the cursor is in an equation, the **Equation** tab shows Word's structures — fraction, script,
radical, integral, large operator, bracket, function, accent, limit and log, operator and matrix —
each as a button with its picture. Its menu shows every variant drawn as it will print; choose one to
add it. **Equation ▾** has common equations (quadratic formula, Pythagorean and binomial theorems,
mean and standard deviation, and more).

## Chemistry and units {#equations-units}

Write chemistry the mhchem way: `\ce{2H2 + O2 -> 2H2O}` prints element symbols upright, counts as
subscripts, charges (`\ce{SO4^2-}`), states (`\ce{NaCl(aq)}`) and reaction arrows with conditions
(`\ce{CaCO3 ->[\Delta] CaO + CO2 ^}`). Write quantities the siunitx way: `\SI{9.81}{m/s^2}` or
`\qty{25}{\celsius}` put a thin space between number and unit, `\num{12345.6}` groups digits and
`\num{6.022e23}` writes the power of ten. The **Chemistry** and **Units** galleries on the Equation
tab have ready examples. Word, the PDF and the web page print them exactly as the editor shows them.

The equation editor compares the units of quantities that are added or set equal. If
`\SI{5}{kg} + \SI{3}{m}` adds a mass to a length, it says so under **Units to look at**. It is
only a suggestion: Folio never changes your equation.

## Charts from tables {#charts}

Put the cursor in a table and choose **Table › Chart**, then bar, stacked column, stacked bar,
line, scatter or pie. The chart goes under the table as a numbered figure. It is drawn from the
table's numbers and redraws as you edit them; empty cells are gaps, never zeros. Give it a title in
the chart itself. Exports print it as a picture with its label, title and a note naming the table
it comes from ("Data from Table 2"). If the table is deleted, the chart says so instead of showing
old numbers.

A pie shows one column as shares of the whole. Rows with no number, or with zero or less, cannot
be slices: the chart says how many it leaves out. Stacked charts add the columns in each row; values
below zero stack downwards (or to the left).

## Chart data and alt text {#chart-data}

Select a chart (or use its **Chart data** button) to see the **Chart** tab. **Chart data** opens a
dialog like Word's: choose the column with the categories or x values, which columns are series,
the kind of chart, the title, the axis titles and the alt text, with a preview drawn exactly as the
paper and the exports draw it. The table stays the data: to change a number, change it in the
table. These choices are recorded as formatting, not as writing.

Every chart needs **alt text**: a sentence on what it shows, for readers who cannot see it. Until
you write it, the chart shows **Alt text needed**. Folio suggests a sentence written from the data
(the highest and lowest values, or each slice's share). It is only a suggestion: it goes into the
alt text when you choose **Use this**, and you can change it before you apply. Turn on **Describe
the data for screen readers** to add the chart's data as a table that screen readers read; exports
add the same data in words to the picture's description.

Series colours come from Folio's palette. So that a chart printed in black and white still reads,
bars and slices after the first carry fine line patterns, line series have their own dashes, and
points their own shapes. You can turn patterns off in Chart data.

## Code {#code}

**Insert › Code** adds a code block with highlighting for many languages. Python, R and Julia
blocks can be **run** on this computer in a confined sandbox: no network, and writes only in the
run's own folder. The output and the code's fingerprint go into the record. Folio never downloads
an interpreter; it uses the one you installed.

Choose the language in the block (or **Code › Language**) for its highlighting, and turn **Line
numbers** on or off. **Put in text** next to printed output puts it in the paper as ordinary words
you can edit; your record notes them as the output of that run.

## Lean {#lean}

**Insert › Lean** adds a Lean 4 block. If Lean (through elan) is installed on this computer, Folio
can check the proof and record the result. If it is not installed, Folio says so plainly and
records nothing as checked.

## Footnotes, links and comments {#footnotes}

**Insert › Footnote** (or **References › Insert footnote**) adds a numbered note at the foot of
the page; **References › Insert endnote** collects the note at the end instead (see
[Endnotes](#endnotes)). **Insert › Link** links text to a heading, a bookmark or a web address. **Insert ›
Comment** leaves a comment in the margin beside the text; see [Comments in the margin](#comments).

## Versions and compare {#versions}

**Review › Versions** lists earlier versions of the paper. Open one to read it, **Compare** it with
today's, or bring it back (the current text is kept as a version first, so nothing is lost).

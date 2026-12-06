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

- The paper hyphenates as you type, using the paper's language (English, US or UK under
  **Review › Language**).
- DOCX turns on Word's automatic hyphenation (and keeps your paragraph exceptions); a web page
  hyphenates in the reader's browser.
- The PDF export does not hyphenate yet: words wrap whole there, so a justified PDF can have wider
  gaps than the paper on screen.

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

## Pictures from a file {#picture-from-file}

**Insert › Pictures › From a file…** opens your computer's file dialog for one picture (PNG, JPEG
or WebP). Folio copies it into the project, exactly as it is, and opens the figure form: give it a
title and **alt text**, and choose its **Credit** (the source the picture comes from). With no
source the figure has no credit, and Folio says so; it never writes a credit it does not have. The
picture is recorded as *imported from your computer* in the paper's record. **Your figures and
pictures…** places a picture or a saved figure that is already in the project.

## Arranging a picture {#picture-arrange}

Select a picture and the **Picture Format** tab appears. **Wrap text** chooses *In line with
text* (the picture on its own line), *Square* (the words flow beside it) or *Top and bottom*.
**Left**, **Centre** and **Right** choose its side, and **Size** its width as a share of the
column. Word documents keep all three. PDF keeps the side and the width, and puts a square-wrapped
picture on its own lines. HTML keeps all three. Plain text and Markdown keep only the picture.

## Text boxes {#text-box}

**Insert › Text box** adds a bordered box after the paragraph you are in, with the cursor inside.
What you type in it is your writing like any other, recorded as typing. Exports draw it as a box
with a border (in Word, a one-cell table); plain text marks it with rules and Markdown as a
quotation.

## Captions {#insert-caption}

**References › Insert caption** (also on the **Picture Format** tab) labels the picture, table or
display equation at or next to the cursor: choose **Figure**, **Table** or **Equation**, write what
it shows, and choose where the caption goes (where your citation style puts it, above or below).
You never type the number: Folio numbers figures, tables and equations by their place and
renumbers them when you move, add or remove one. A table's caption needs a title, because titled
tables are the ones numbered and listed. An equation's number goes beside it.

## Equations {#equations}

![A display equation and a code block in the paper.](img/writing-equation.webp)

**Insert › Equation** adds a display or inline equation written in LaTeX (for example
`\frac{a}{b}`), with common formulas ready to insert. A broken equation says what is wrong, for
example "A { has no matching }". Give an equation a label to refer to it (**Equation reference**).

## Code {#code}

**Insert › Code** adds a code block with highlighting for many languages. Python, R and Julia
blocks can be **run** on this computer in a confined sandbox: no network, and writes only in the
run's own folder. The output and the code's fingerprint go into the record. Folio never downloads
an interpreter; it uses the one you installed.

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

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

**Insert › Figure** places a picture from your sources or a captured page. Write **alt text** for
readers who cannot see it: what the picture shows that matters to your argument. A model's reading
of a picture is offered only as a suggestion; it goes into the alt text only if you copy it. The
figure's credit comes from its source.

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

Put the cursor in a table and choose **Table › Chart**, then bar, line or scatter. The chart goes
under the table as a numbered figure. It is drawn from the table's numbers and redraws as you edit
them; empty cells are gaps, never zeros. Give it a title and axis titles in the chart itself.
Exports print it as a picture with its label, title and a note naming the table it comes from
("Data from Table 2"). If the table is deleted, the chart says so instead of showing old numbers.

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

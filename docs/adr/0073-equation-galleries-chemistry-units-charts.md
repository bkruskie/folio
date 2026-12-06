# ADR-0073: Equation galleries, chemistry, units, charts from tables, run output in text

Status: accepted (built). Extends ADR-0049.

## Context

Students in the sciences need more than LaTeX typed by hand: Word's structure galleries, chemical
formulas and reactions, quantities with SI units, charts of their own tables, and a way to quote a
code run's printed result in their prose — all offline, all exporting as the editor shows them,
and all with the same provenance as everything else.

## Decision

1. **Equation tab galleries.** Word's eleven Structures (fraction, script, radical, integral,
   large operator, bracket, function, accent, limit and log, operator, matrix) are ribbon buttons
   whose picture is drawn by the paper's renderer (KaTeX), each opening a grid of tiles drawn the
   same way; plus **Equation ▾** (16 common equations: quadratic formula, Pythagorean and binomial
   theorems, Fourier and Taylor series, mean, standard deviation, normal distribution, Bayes…),
   **Chemistry** and **Units**. The LaTeX of every tile is one JSON file
   (`ui/src/app/chrome/equationGallery.json`) that a Rust test parses with the exporter, so every
   tile exports. Ribbon menus gained `grid`/`preview` (tiles, arrow keys by row and column) and
   `picture` (a drawn picture in place of the icon); labels in both languages.
2. **Chemistry and units** are written the mhchem and siunitx way (`\ce`, `\pu`, `\SI`, `\qty`,
   `\num`, `\si`, `\unit`, `\ang`) and expanded once into the LaTeX subset the exporter reads
   (`math::expand`, `crates/math/src/{chem,units}.rs`) before parsing, so OMML, MathML and the PDF
   all print them; Markdown gets the expanded LaTeX. The editor's preview runs the same expansion
   in TypeScript (`ui/src/app/paper/sciTex.ts`). Both implementations are held to one list of 64
   examples (`crates/math/tests/fixtures/sci-expand.json`), and every expansion is checked to draw
   in KaTeX. Chosen over KaTeX's mhchem extension: it would cover chemistry only in the preview, not
   units, and not the exports. Subset: species, coefficients, groups, charges, states, isotopes,
   hydrates, bonds, the electron, gas/precipitate marks, seven arrows with conditions; numbers with
   digit grouping (five or more digits), decimal comma, powers of ten and uncertainties; literal
   units (`m/s^2`, `J/(kg K)`) and macros with prefixes, `\per`, `\squared`…, degrees and °C.
3. **Unit check.** Each unit carries its dimension in SI base units. `math.check` also returns
   `units`: pairs of terms that are added, subtracted or set equal (across aligned rows too) whose
   known dimensions differ — from `\SI`/`\qty`/`\si`, numbers, products, quotients, `\frac`,
   parenthesised sums and integer powers. Terms with symbols are not judged. The equation editor
   shows them under "Units to look at" with both quantities drawn; it is a suggestion and nothing is
   changed.
4. **Charts from tables.** A new block node `chart{segmentId, table, kind: bar|line|scatter,
   figureTitle, xLabel, yLabel, alt, xColumn, series[]}` names its table by passage id — its data
   origin. **Table › Chart ▾** inserts one after the table. The editor draws it as SVG from the
   table's current cells (redrawn on every change); exports draw the same marks into a 1800×1080
   picture (`crates/export/src/chart.rs`: area-accumulation scan conversion, glyph outlines read
   from the bundled Liberation Sans — no picture library), placed as a figure in DOCX, PDF and
   HTML. Reading the table (header row, numbers as written: `1,234.5`, `1.234,5`, `12%`, `$40`,
   `−3`; empty or non-numeric cells are gaps, never zeros), round ticks and layout are the same in
   both, held to `crates/export/tests/fixtures/charts.json`. A chart counts as a figure (numbered,
   listed, cross-referenced); APA/Chicago print label and title above and "*Note.* Data from Table
   N." below, MLA/IEEE one line below. A chart whose table is gone prints why. Colours: the
   validated eight-hue order, with a marker shape per series and a legend for two or more series.
   The core validates the node; its segment history text is `[bar chart of table seg_…: title]`.
5. **Code blocks.** Prism's own grammars (MIT, bundled) for C, C++, Java, Rust, Go, TypeScript,
   MATLAB, Haskell, LaTeX, SQL, shell, JSON, HTML and CSS (they were generic C-like or Folio's
   rough grammars). **Put in text** beside a run's printed output inserts it as ordinary paragraphs
   with a new origin, `ChangeOrigin::RunOutput{run_id, output}`; the core refuses a run or output
   that is not in the project. It shows as "Run output" on the contribution timeline and counts as
   Folio's tools (not AI) in the statistics.

## Consequences

- Tests: math 5 integration (shared examples, gallery tiles export, dimensions, unit check);
  export 4 unit (chart readings, numbers, ticks, pixels) + 1 (chart in DOCX/HTML/PDF, missing
  table); domain 2 integration additions (chart contract and history; run output origin accepted,
  unknown output and malformed run refused); app 1 (math.check units); UI: sciTex 5, mathsci 5.
- No migration: the chart is a document node; the origin is a new variant of an existing JSON
  column. Contracts `ChangeOrigin` and `WritingOrigin` gained a variant.
- Not yet: pie and stacked charts; editing chart columns in a dialog (attributes exist); OMML for
  `\overset` arrows renders as Word's "limit" form; `\pu` handles a number and a unit only;
  siunitx options are skipped, not applied; the unit check does not convert or judge prefixes.

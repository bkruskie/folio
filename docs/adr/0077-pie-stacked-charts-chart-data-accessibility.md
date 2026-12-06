# ADR-0077: Pie and stacked charts, Chart data, chart alt text and greyscale

Status: accepted (built). Extends ADR-0075.

## Context

ADR-0075 drew bar, line and scatter charts from a table of the paper and left pie and stacked
charts, a dialog for the chart's columns, and chart accessibility for later. Students need the
common kinds Word has, a Word-like way to say which columns are charted, charts that every reader
can use, and charts that still read when the paper is printed in black and white.

## Decision

1. **New kinds.** `chart.kind` is `bar | stackedColumn | stackedBar | line | scatter | pie`
   (Word's names: a column stands up, a bar lies down). Stacked kinds add the series in each row;
   values below zero stack downwards (or to the left), and the value axis covers the largest sums
   either side of zero. Stacked segments have a 2-pixel gap where they meet. A pie shows the first
   chosen series as shares, clockwise from twelve o'clock, with a legend of each slice and its share
   in tenths of a percent (rounded the same way in both languages). Rows with no number, zero or
   less cannot be slices: they are counted and the editor says how many were left out; a pie with
   nothing above zero is not drawn ("no numbers to chart"), never guessed.
2. **One layout, held to one file.** The editor (`chart.ts`) and the exporter (`chart.rs`) compute
   the same marks; `crates/export/tests/fixtures/charts.json` now holds, per case, the reading, the
   value-axis ticks, the pie's slices, the data description and **every mark** (positions in tenths
   of a pixel). Both test suites must reproduce it exactly. The rasteriser gained polygons
   (slices), textures and dashes; no picture library.
3. **Chart data dialog.** From the chart's own **Chart data** button, the new **Chart** contextual
   tab (shown while a chart is selected: Chart data, Type ▾, Alt text) or the palette: choose the
   category/x column, the series (checkboxes; one radio for a pie), the kind, the figure title, the
   axis titles (labelled by where they print), the alt text, a data table and patterns, with a live
   preview drawn by the same code. Applying writes **attribute steps only**: the editor does not
   report it as writing, it is one undo step, and the core records it as `document.formatted`
   naming the attributes. The table is never changed: it remains the data origin. To make this true
   in the record, a chart's history text no longer contains its kind: `[chart of table seg_…:
   title]` (the title is the student's words). A chart saved before this shows one edit the first
   time it is saved again, because its history text changes form.
4. **Alt text is required, a suggestion is never silent.** A chart without alt text shows **Alt
   text needed** (a button opening the dialog at the alt text; also on the Chart tab). The dialog
   cannot apply without alt text. It shows a suggestion written from the data, in the window's
   language (the kind, the series, the highest and lowest of the first series; or each slice's
   share), apart from the field and labelled as a suggestion; it enters the alt text only when the
   student chooses **Use this**, and can be edited before applying. Exports keep falling back to the
   title when an older chart has no alt text.
5. **Data table for screen readers** (`dataTable: true`). The editor adds a visually hidden table
   (caption, column headers, row headers) after the chart. Exports append the same data in words to
   the picture's description (DOCX `descr`, HTML `alt`; the PDF is not tagged and has no alt
   text yet): a language-neutral line
   — column names, then each row, gaps as "—" — computed identically in both languages and held to
   the fixtures.
6. **Colour and greyscale.** Series colours, ink, grid and axis are now Folio tokens
   (`documentPalette.chart` in `ui/tokens/tokens.json`, exported as `chartColors`; a Rust test holds
   the exporter's constants to them). The eight hues keep their validated order (colour-vision and
   normal-vision separation pass the dataviz validator; four hues are under 3:1 on white). Because a
   printed paper is often black and white, filled marks after the first carry a texture inked a
   darker step of their own colour (lines at 45°, 135°, both; period 6 px), line series carry dashes
   (solid, 7–3, 2–3, 9–3–2–3), points keep their four marker shapes, and the legend shows the same
   swatches. Textures are on by default for papers (the dataviz guidance keeps them off by default
   on screens; a paper is a printed artefact) and can be turned off per chart (`patterns: false`).

## Consequences

- Tests: export 7 unit (shared fixtures with marks; tokens; dashes; pixels) + 1 integration (pie
  and stacked bar export; alt text and data in DOCX and HTML); domain compute +1 assertion block
  (new kinds accepted, attribute changes are `document.formatted` without a new history version,
  malformed kinds and flags refused); UI `charts2.test.tsx` 8 (tokens, textures, dashes, pie, alt
  flag, data table, suggestion text, dialog never fills silently and applies as formatting in one
  undo step, pie takes one column, Chart tab) and the fixture test in `mathsci.test.tsx`;
  `ui/e2e/mathsci.mjs` +5 screens (stacked charts, Chart tab, Chart data, pie with data table).
- No migration: attributes of an existing node. The core validates `dataTable`/`patterns` as
  booleans.
- Not yet: doughnut, area and 100% stacked kinds; data labels on bars; per-series colour choice;
  sorting slices; a pie of more than eight rows repeats colours (the legend and textures still
  name each slice).

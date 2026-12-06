# ADR-0073: Pictures from a file, text boxes, Insert caption and Picture Format › Arrange

Status: accepted (built). Closes four ribbon gaps against Word that were left out so there were no
dead buttons: Insert › Pictures › From a file, Insert › Text box, References › Insert caption, and
the Picture Format contextual tab's Arrange and Size groups.

## Decision

### 1. Pictures from a file go through the trusted import

- `insert_picture_dialog` (a new Tauri command, granted in `capabilities/main.json`) opens the
  system's open dialog filtered to PNG, JPEG and WebP. The path never reaches the window: the host
  (`app/src/host/pictures.rs`) refuses anything that is not a picture, queues the same
  `asset.import` task as any import (checked while streaming into the encrypted blob store,
  `asset.imported` recorded, duplicates linked), waits for it (up to two minutes,
  `tasks::result` reads the job's result) and emits `paper://picture` with the `AssetSummary`, or
  `{ok:false, summary}`, or `{ok:false, cancelled:true}`.
- The paper then opens the existing figure form (`FigurePicker`) with that picture chosen: title,
  page, alt text (the student's own words), and **Credit**: the source the library links the file
  to, another source of the project, or none. With none, the core writes no credit and says why
  (never invented). The figure is an ordinary structured figure (ADR-0042).
- **Recorded as imported.** A new declared origin `ChangeOrigin::Imported { asset_id }` (and
  `WritingOrigin::Imported`) is noted for the picture's passage. The core accepts it only on an
  `image` node in the saved body whose `assetId` is that file; on words or naming another file the
  save is refused. Each save emits one `document.picture_inserted` per picture new to the paper,
  with `origin`: `imported` (declared and checked), `figure` (from a saved Glass Screen figure) or
  `not_reported` (anything else; never guessed), plus its file, evidence and source ids.
- The screens bridge answers `insert_picture_dialog` with the newest picture in `fixtures/`.

### 2. Text box

- A `textBox` block (`content: paragraph+`, carries its `segmentId`), added to the document
  contract (`documents::BLOCKS`) and to `layout::LAYOUT_BLOCKS`: the box is layout (recorded in
  `document.formatted` as `layout_added`), its paragraphs are ordinary passages whose typing is
  recorded as typing (the origin tracker and `text_segments` follow nested text blocks).
- Export: DOCX and PDF draw it as a one-cell table with a box border (`text_box_table`), never
  numbered or listed as a table; HTML as a bordered `<div>`; plain text between `----` rules;
  Markdown as a quotation. Word users therefore see a bordered one-cell table, not a DrawingML text
  box (which Folio does not write).

### 3. References › Insert caption

- Word's Caption dialog: Label (Figure, Table, Equation), the caption's words, Position (where the
  citation style puts it, above, below). The number is shown, never typed: it is the object's place
  (ADR-0042), so captions renumber themselves. Only Arabic numbering by place is offered (IEEE
  tables keep their Roman numerals); no chapter numbers.
- The caption belongs to the picture, table or display equation selected or holding the cursor,
  else the top-level block just before or after the cursor's block. A picture becomes a structured
  figure (`figure: true`, `figureTitle`); a table gets `tableTitle` (a title is required: titled
  tables are the ones numbered and listed); an equation is numbered (`numbered: true`).
- `captionPosition: "above"|"below"` on `image` and `table` (absent: the style's place). For
  figures `FigureCaption.label_above` carries it; APA's note with the credit stays below the figure
  either way. Paper, DOCX, PDF, HTML, Markdown and text all honour it (figures through
  `paperfigures::expand`, tables in the export model).

### 4. Picture Format › Arrange and Size

- While a picture is selected (a NodeSelection) the contextual tab **Picture Format** shows Wrap
  text ▾ (in line / square / top and bottom), Left / Centre / Right, Size ▾ (25, 33, 50, 75, 100 %
  of the column, or as large as fits) and Insert caption. Kept as `image` attributes `wrap`,
  `align`, `width` (checked by `layout::check_attrs`; 10–100); a change is formatting
  (`document.formatted`, never authorship). Folio's pictures are blocks, so "in line" means a
  picture on its own line aligned like a paragraph.
- What each export keeps:
  - **DOCX**: all three. In line: `wp:inline` in a paragraph with that alignment. Square and top
    and bottom: `wp:anchor` positioned at the column's left/centre/right with `wp:wrapSquare` or
    `wp:wrapTopAndBottom`. Width exactly its share of the column (enlarged if needed), never taller
    than the page.
  - **PDF**: side and width. **No text flows beside a picture**: a square wrap is laid out like top
    and bottom.
  - **HTML**: all three (square wrap floats the picture; width in per cent).
  - **Markdown, plain text**: the picture only.
  - Without a width, pictures are as large as fits and never enlarged, as before.

## Consequences

- No migrations; no new core command (the import is `asset.import`, the save `document.save`), so
  no new `policy_audit` row. One new Tauri command (`insert_picture_dialog`).
- Not done: cropping, rotation, free positioning by dragging, resizing with handles, numbering
  formats other than 1, 2, 3, captions for code listings (they keep their own caption field), and a
  Credit control on the Picture Format tab after placement (the credit is chosen in the figure
  form; Source details still links a file to a source).

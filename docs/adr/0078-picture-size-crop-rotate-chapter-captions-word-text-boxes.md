# ADR-0078: Picture size, crop and rotation; caption numbering with chapters; listing captions; Word text boxes

Status: accepted (built, wave 17). Closes the "not done" list of ADR-0074 except free positioning
by dragging and numbering formats other than 1, 2, 3.

## Decision

### 1. Resize with handles and from the keyboard
- A selected picture shows Word's eight square handles. Dragging changes `width` (per cent of
  the column, 10–100), the only size attribute: the proportions always stay (Folio never
  distorts a figure; Shift therefore has no "free" meaning). Corners follow the larger pull,
  sides their own axis. The size snaps to 25/33/50/75/100 within 2 points, else whole per cents;
  Alt turns snapping off. One transaction on release.
- Keyboard: Picture Format › Size › Width field (arrows ±1, Shift ±10, typing on Enter/blur) and
  Alt+Shift+→/← (±5) with the picture selected.

### 2. Crop, rotate, flip: non-destructive attributes
- `image` attributes `cropTop|cropRight|cropBottom|cropLeft` (per cent of the original cut from
  that side, 0–90, at least 5 % left each way), `rotate` (0/90/180/270 clockwise), `flipH`,
  `flipV`. Checked in `layout::check_attrs`; a change is `document.formatted` (never authorship,
  no new `document.picture_inserted`). The file in the store never changes. Order everywhere:
  crop, mirror, then turn (Word's). A flip mirrors what is seen (the turn reverses with it).
- UI: Crop by dragging (whole upright picture, black crop handles, Enter keeps, Esc cancels),
  Crop margins… dialog with preview, Rotate ▾ (right, left, flip vertical/horizontal), Reset.
  Each change is its own undo step (`closeHistory`).
- Exports: DOCX embeds the whole original with `a:srcRect` and `a:xfrm rot/flipH/flipV`; the
  shape extent is the unturned size and `wp:effectExtent` holds the turned box, so Word users
  can undo the crop and turn. PDF and HTML draw a copy cropped/mirrored/turned from the decoded
  samples (`img::shown`). Text and Markdown: the picture only.

### 3. Caption numbering with chapters
- `PaperLayout.captions: {figure?, table?, listing?}` each a `ChapterSeparator` (`hyphen`/`period`);
  unset: 1, 2, 3. Chapter = count of Heading 1 so far (0 before the first, as Word); numbers of a
  label so numbered restart at each Heading 1. One counter, `csm::layout::CaptionCounter`, is
  used by `paperfigures::expand_numbered` (host passes the paper's setting), the export model
  (labels, cross-reference targets, lists, table labels, listing labels) and mirrored in the UI
  (`captionNumbers.ts`). `figure.caption` takes optional `chapter` and `separator`. A change is a
  settings change; `layout_changes` reports `captions`. IEEE tables: `TABLE 2-III`.
- Fix on the way: `paperfigures::expand` now counts charts as figures, as the export and the
  paper already did.

### 4. Listing captions and a List of Listings
- The Caption dialog's label Listing sets a code block's existing `caption` (label and caption
  above the code). Contents kind `listings` ("List of Listings") in the core, every export and
  the paper; listings are cross-reference targets.

### 5. Text boxes as Word text boxes
- DOCX: `mc:AlternateContent` with a `wps:wsp` text box (`txbx`, border, `spAutoFit`) anchored to
  its paragraph, centred, top-and-bottom wrap, and a VML `v:shape`/`v:textbox` fallback (without
  comments or index entries, so nothing counts twice). Word allows no footnotes/endnotes in a
  text box, so such a box keeps the bordered one-cell table (the one need found).
- Tests check the parts with quick-xml (dev-dependency, MIT): names bound, children in schema
  order for the drawing elements written, attribute kinds, unique `wp:docPr` ids; and, when
  LibreOffice is installed, a headless conversion to PDF must succeed and show the words and
  pictures.

## Consequences
- No migrations, no new commands or record kinds; no `policy_audit` change.
- Not done: free positioning by dragging, non-decimal caption formats, equations with chapters.

# ADR-0034: Glass Screen — pictures as sources, figures as evidence in three separate layers

Status: accepted (built, first slice).

## Context

"Glass Screen" is the owner's name for Folio's vision feature. Students cite charts, tables,
diagrams and scans. Text extraction cannot read them, and a vision model's description of a
figure is an interpretation, not a fact. The owner's rules: images are first-class evidence; what
a picture visibly contains is kept apart from what a model says it means; a model's reading is
never shown as fact; a figure cannot back a statistic unless the number is visibly there and the
student confirms it. Everything stays on this computer.

## Decision

1. **Pictures as sources.** PNG, JPEG and WebP import like any file: content-checked while the
   copy streams (signature, not the extension), 64 MB limit, original kept by hash. Pictures are
   decoded **only in the limited extractor child** (`image` crate, PNG/JPEG/WebP features only,
   16 384 px per side, 100 MP, allocation cap); the child returns format, size and a 320 px
   thumbnail. PDFs also report the pictures PDFium finds on each page (page + region as
   fractions) and their page count. A new extractor mode cuts a region of a picture or PDF page
   to PNG (small regions enlarged up to 3× for reading). Hostile pictures are refused in the
   child; the parent never decodes a picture. **This includes exports** (owner's decision,
   revising ADR-0037 §5): every picture and figure in an exported paper is decoded by its own
   child (`mode: "picture"`) into RGBA of at most 2,000 px a side; a picture the child refuses
   or that stops its child becomes a labelled placeholder in that paper only. Snips and screenshots from Folio Capture arrive as
   sealed PDFs (ADR-0029) with their capture time and are handled as PDF pages.
2. **OCR** uses a locally installed Tesseract (Apache-2.0), found through `FOLIO_TESSERACT` or the
   PATH, run by the **parent** as its own limited child (`tesseract stdin stdout`), because the
   extractor child may not start processes. The child draws a normalised PNG; Tesseract reads it.
   A picture's text is OCR text with no page; a PDF with no text layer is drawn page by page
   (up to 300 pages) and read, with **page locators**. Every asset records `text_origin`
   (`text_layer`, `ocr`, `none`) and the UI says OCR text is less certain than a text layer.
   Without Tesseract Folio says "OCR unavailable" and stores no words.
3. **Vision model.** The pinned llama.cpp build (commit 0c1e57098, vendored in
   llama-cpp-python 0.3.36; `libmtmd` ships with it) supports images on `/completion` with
   `prompt: {prompt_string, multimodal_data: [base64]}` and `--mmproj`. So no Ollama path was
   needed. A model is paired with its projector (an `mmproj` GGUF: architecture `clip` with a
   vision encoder, checked from its header) through a native file dialog only; loading that model
   passes `--mmproj`. The adapter asks the server's `/props` for its media marker (default
   `<__media__>`), removes any marker found in message text, and places one per picture at the
   start of the last user message. The server stays on 127.0.0.1 with a per-launch key.
4. **Figure evidence.** `figure.capture` (student) saves a region of a picture or PDF page as
   evidence of kind `figure`, labelled only by where it is ("Figure from x.pdf, page 3"). Its
   three layers live in separate places and are written by different actors:
   * **Visible** (`figure.visible`, Folio itself only): OCR text of the region, or why there is
     none. Observed.
   * **Model reads** (`figure.read`, assistant only, inside a session): appended to
     `figure_readings`, which can be neither edited nor deleted; carries the model and the session.
     Suggested, always shown as "Suggested, not a fact".
   * **Your description** (`figure.describe`, student). Declared.
   The window can write neither the visible layer nor a model reading. A figure's place is fixed
   and figures are never deleted.
5. **Statistics.** `figure.confirm_number` (student) accepts only a number found as a whole token
   in the visible OCR text; a table CHECK holds the stored number to the visible text, and a
   re-read that no longer shows it clears it. A statistic claim (or a supporting link to one, or
   accepting a proposed link) that cites a figure must state its confirmed number; otherwise it
   is refused with "A model's reading cannot become a statistic".
6. **UI.** When a picture or PDF is open, Glass Screen shows it (PDF pages drawn by the child),
   with drag-to-select (or "Select the whole picture", and the pictures PDFium found, for keyboard
   use) → "Save figure as evidence". Each figure shows Visible / Model reads / Your description
   apart, a confirm-number form, and "Ask Glass Screen", disabled with the reason when no vision
   model is set or loaded.

Migrations: project `vision_figures` (rebuilds `assets` to admit picture types and add
`text_origin`; adds `asset_visual`, `pdf_figures`, `figures`, `figure_readings`), app
`vision projectors` (`model_projectors`). Numbered after the merged ones; the integrator renumbers.

## Consequences

* No figure ever turns a model's words into evidence of a number; the student and the pixels do.
* OCR quality depends on the installed Tesseract and its languages (English by default).
* Scanned PDFs that mix text-layer and scanned pages are read from their text layer only; pages
  without text stay empty (not yet OCR'd page by page).
* AI session start/end records belong to the assistant module; a figure reading records its
  session id on the reading and in the audited command.

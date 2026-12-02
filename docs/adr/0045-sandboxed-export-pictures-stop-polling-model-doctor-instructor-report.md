# ADR-0045: Pictures decoded only in the sandbox at export, Stop on every OS, model readiness, the instructor report

Status: accepted (built). Revises ADR-0037 §5 and extends ADR-0034, ADR-0041 and ADR-0042.

## Context

ADR-0037 decoded PNGs in the exporting process (with the `png` crate and caps) and noted that the
owner might prefer strict isolation; the owner decided picture decoding must stay in the
sandbox. A Stop closed the model connection's socket, which does not always wake a pending read
on Windows. Students registering a real model had no way to see, before loading it, whether it
would work and for what. Instructors had to be sent four separate files.

## Decision

1. **Export pictures in the extractor child** — see ADR-0037 §5 (revised) and ADR-0034 §1.
   Extractor mode `picture` (whole picture, or region of a picture or PDF page) returns 8-bit
   RGBA ≤ 2,000 px a side; one child per picture; the parent checks only the sample count.
   `export::Asset` is `Picture(Picture)` or `Unreadable(reason)`; the export writes no picture
   file it did not encode itself, and an unreadable picture is "[Picture not shown: alt. reason.]"
   in its place only.
2. **Older figures converted** on the student's confirmation — ADR-0042 addendum
   (`document.old_figures`, `document.convert_figures`, event `figures.converted`).
3. **Stop polls.** `inference::http` sets every socket read timeout to `POLL` (100 ms); the
   request `timeout` is now the longest gap between bytes, counted by the reader. Between
   waits the reader checks the request's `Cancel`. Waits never lose bytes: response lines are
   kept as bytes until complete (a UTF-8 character split across packets survives), header lines
   accumulate across waits, and chunked framing is a resumable state machine (size line, data,
   CRLF, trailers). A Stop that closes the socket and reads as end-of-stream is still reported as
   `Cancelled`. `Cancel::mark_cancelled_only` (hidden) simulates a Stop that does not wake the
   read, for tests.
4. **`models.doctor {model_id}`** (query; `inference::doctor`, `app/src/host/doctor.rs`). Reads
   again, now: the model file's state; its GGUF header (version, name, quantisation, weights,
   architecture — known to the pinned runtime, an embedding architecture, or unknown; trained
   context and the context Folio would use; memory at that context against free memory; chat
   template present and its recognised family); the paired projector (file state, header,
   `clip.vision.projection_dim` equal to the model's embedding width, else "not made for each
   other"; absent width is unknown); the runtime (pinned llama.cpp commit and source, every file
   hashed against the build record). Each check is ok / warn / fail / unknown with a sentence;
   the report lists what will work and what will not, with reasons, and a one-line summary.
   Nothing is loaded or run. UI: "Check readiness" per registered model in the Models panel
   (`ModelDoctor.tsx`), states in words as well as colour.
5. **Instructor report** (`export::instructor_pdf`, host `export_instructor_report[_to]`,
   export dialog format `instructor`, button "Export instructor report (PDF)"). One PDF: a cover
   (paper, project, when, contents, what the report is and is not, the fingerprint and whether the
   chain checked out), the paper exactly as the PDF export writes it (pictures through the child),
   then on their own pages the citation check (`export::citation_report_blocks`: summary, what
   to fix, each citation's six steps in words, references), the AI use statement and the process
   summary (`provreport::*_parts` → `blocks_json`). Every page carries "Folio record
   fingerprint: <last audit hash>" at its foot (8 pt, below the notes) and a page number; report
   sections are single-spaced. The layout model gained `PKind::Plain`, `Doc.footer` and
   `Doc.single_spaced` (ranges).

## Consequences

* Tests: extractor `images.rs` +1 (alpha, 16-bit scaling, palette tRNS, JPEG/WebP, cap, through
  the child, hostile refused); export +2 (unreadable placeholder in PDF/DOCX/HTML; instructor
  PDF read back with PDFium: fingerprint and number on every page, section order, paper and
  picture present, broken record said on the cover) and unit tests for planes/PNG/soft mask;
  app `export_pictures.rs` (hostile PNG fails alone through the real child, transparent and
  16-bit PNGs drawn right, DOCX/HTML, instructor report read back through PDFium with the
  fingerprint on every page); inference `stop.rs` (6: hung stream and silent server end within
  250 ms of a Stop from another thread with the socket left open; split UTF-8 line; split chunk
  headers; gap timeout) and `doctor.rs` (5: tiny model, projector pairing, malformed headers, no
  template / unknown / embedding architecture, missing file / changed runtime / memory); app
  host doctor test (tiny model registered, real bundled runtime verified, damaged file).
* PDFs of photographs are larger than before (Flate samples instead of the original JPEG).
* Not done: DOCX/HTML instructor reports; kerning still absent; the architecture list is Folio's
  own and may lag the runtime (unknown, never "unsupported").

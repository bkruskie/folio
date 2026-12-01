# ADR-0019: PDF text extraction engine

- **Status:** approved
- **Source:** M0 spike T0.4 (spikes/pdf/REPORT.md); owner approval 2026-11-12
- **Closes:** -

## Context

W4 needs reliable text and page locators from PDFs, from untrusted files.

## Decision

PDFium via pdfium-render 0.9.5 (feature pdfium_7881), PDFium build 7999 from pdfium-binaries via the pinned pypdfium2 5.13.0 wheel; wheel and library SHA-256 pinned in tools/fetch_pdfium.py and re-checked by the app before use; loaded only in the sandboxed extractor process from the verified path. pdf_oxide stays the documented fallback.

## Alternatives considered

pdf-extract (82 panics on 330 corrupted files); pdf_oxide (3 panics; pure Rust, young project).

## Consequences

Native DLL to bundle and pin; zero panics in the spike; accuracy tied on the generated corpus. T3.5: 150 damaged PDFs through the real child process gave 0 parent crashes; PDF text without a text layer is refused, not guessed (no OCR yet).

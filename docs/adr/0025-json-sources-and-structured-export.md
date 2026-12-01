# ADR-0025: JSON sources and structured export

Status: accepted (built).

## Decision

- `.json` files import like any source: the original is kept, the text is checked to be valid
  JSON (refused with line and column otherwise) and stored exactly as written, so locators point
  into the original.
- Any source's extracted content can be exported as JSON (`folio.source/1`): the source's name,
  type and SHA-256, the full text, and every passage with its page, lines and character range.
  The window asks `asset.json`; saving to a file goes through the system save dialog
  (`export_source_json_dialog`), written beside its final name and renamed when complete.

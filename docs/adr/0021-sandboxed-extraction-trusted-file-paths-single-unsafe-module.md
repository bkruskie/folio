# ADR-0021: Sandboxed extraction, trusted file paths, single unsafe module

- **Status:** approved
- **Source:** M3 implementation (T3.3-T3.5)
- **Closes:** -

## Context

Imported files are untrusted input; parsers crash and can be exploited; the UI runs web content.

## Decision

Extraction runs as `folio --extract` under runtime::run_limited (bytes on stdin, timeout, output cap; Windows Job Object hard memory limit, CPU time, one process, kill-on-close); every locator verified before storing. File paths come only from the native dialog and drag-drop in Rust; asset.import is host-only. The Job Object code is the only unsafe module (windows-sys), allowed by a module-level exception in a crate that otherwise denies unsafe.

## Alternatives considered

win32job (soft working-set limit only); extraction in-process.

## Consequences

Crashes, hangs and floods are contained and reported. Linux enforces timeout and output cap only; memory and process limits are verified on Windows CI.

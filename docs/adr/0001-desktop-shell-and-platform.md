# ADR-0001: Desktop shell and platform

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-001, D-002

## Context

Folio needs local file, process and model access; the owner leaned to Tauri; target hardware has no dedicated GPU.

## Decision

Tauri 2 desktop application, Windows 10/11 x64 first, WebView2 renderer.

## Alternatives considered

Electron (higher memory use competes with local models); native WinUI (weakest fit for graph and motion work).

## Consequences

Smaller memory footprint; Rust core; WebView2 runtime is a dependency on Windows.

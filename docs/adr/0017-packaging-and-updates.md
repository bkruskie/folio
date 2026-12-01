# ADR-0017: Packaging and updates

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-016

## Context

Internal builds first; signing and channels come later.

## Decision

Tauri NSIS per-user installer; unsigned internal builds; manual updates until a release process is approved.

## Alternatives considered

Auto-update now.

## Consequences

Windows SmartScreen warnings on unsigned builds.

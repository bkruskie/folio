# ADR-0018: Contract type generation

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** OD-04 (partial)

## Context

Frontend and backend must not drift apart semantically.

## Decision

Rust types in the csm crate are the single source; TypeScript types and the IPC client are generated at build.

## Alternatives considered

Hand-written parallel TypeScript types.

## Consequences

A renamed field breaks the UI build, which is intended.

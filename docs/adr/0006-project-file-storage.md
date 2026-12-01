# ADR-0006: Project file storage

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-006

## Context

Evidence must keep pointing at the exact bytes it came from.

## Decision

Imports are copied into a per-project content-addressed store (SHA-256), read-only after write; original path kept as provenance.

## Alternatives considered

Reference files in place.

## Consequences

Disk use grows with imports; duplicates stored once.

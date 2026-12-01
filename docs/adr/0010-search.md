# ADR-0010: Search

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-014

## Context

Full-text search is needed for W4; semantic search is costly on CPU.

## Decision

SQLite FTS5 as a rebuildable projection; semantic search deferred until after W4 and then evaluated (SQLite vec1 or sqlite-vec).

## Alternatives considered

A separate vector database.

## Consequences

No semantic search in the first release.

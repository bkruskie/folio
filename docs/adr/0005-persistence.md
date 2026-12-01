# ADR-0005: Persistence

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-005, OD-06

## Context

Local-first storage with physical project isolation.

## Decision

SQLite (WAL): one database per project plus one app database; rusqlite with plain SQL and embedded numbered migrations; no ORM.

## Alternatives considered

Single shared database with project_id columns (isolation by convention only).

## Consequences

Cross-project queries require explicit, authorized multi-database access.

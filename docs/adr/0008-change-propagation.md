# ADR-0008: Change propagation

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** OD-07

## Context

Projections and UI must update reliably from canonical writes.

## Decision

Transactional outbox in each project database; in-process dispatcher; at-least-once, ordered per record; UI dedupes and re-queries on gaps.

## Alternatives considered

A message broker or event-bus library.

## Consequences

No second source of truth; consumers must be idempotent.

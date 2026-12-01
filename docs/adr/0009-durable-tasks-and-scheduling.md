# ADR-0009: Durable tasks and scheduling

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-015

## Context

Long CPU-bound work must survive restarts and respect limited resources.

## Decision

One task store and one scheduler/admission authority with resource classes (inference 1, extraction, indexing, io).

## Alternatives considered

A separate job-queue library.

## Consequences

Interrupted tasks are reconciled at start-up; nothing auto-resumes.

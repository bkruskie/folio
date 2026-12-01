# ADR-0013: Untrusted parsing and execution

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-012

## Context

Imported files are untrusted input.

## Decision

Extractors run in a worker process under a Windows Job Object (memory, CPU time, no child processes), reading one file only. No arbitrary code-execution tools before W5.

## Alternatives considered

In-process parsing.

## Consequences

Per-job process start-up cost (small).

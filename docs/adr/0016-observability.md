# ADR-0016: Observability

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-018

## Context

Diagnostics without data leaving the machine.

## Decision

Local structured JSON logs (tracing) with redaction, correlation IDs and rotation; no telemetry.

## Alternatives considered

Remote telemetry.

## Consequences

Support relies on user-exported diagnostic bundles.

# ADR-0002: Core language

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-003

## Context

Trusted services need memory safety and good process control.

## Decision

Rust for all trusted services.

## Alternatives considered

Node sidecar (second runtime, weaker isolation).

## Consequences

One trusted language; contributors need Rust.

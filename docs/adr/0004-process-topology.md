# ADR-0004: Process topology

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-004

## Context

A crashing parser or model must not take down the app.

## Decision

One app process (Rust core + WebView); llama-server as a supervised child; extractors in a limited worker process.

## Alternatives considered

Everything in-process.

## Consequences

Process supervision code is required; crashes are contained.

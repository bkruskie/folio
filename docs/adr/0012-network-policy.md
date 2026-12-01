# ADR-0012: Network policy

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-013

## Context

Local-first; no silent data egress.

## Decision

Default deny; only user-initiated, disclosed model downloads (after W4); one HTTP client with an allowlist; strict WebView CSP.

## Alternatives considered

Allow by default with warnings.

## Consequences

Remote providers are out of scope until separately approved.

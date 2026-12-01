# ADR-0011: Model runtime

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-011

## Context

Owner uses llama.cpp; inference must be cancellable and crash-isolated.

## Decision

llama-server as a supervised child: 127.0.0.1, random port, per-launch API key, -np 1, GGUF models, pinned release with recorded hash.

## Alternatives considered

Linking llama.cpp into the core.

## Consequences

Cancellation by aborting the request, then restarting the process if needed.

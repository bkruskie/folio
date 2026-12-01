# ADR-0003: UI stack

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-003

## Context

Rich, accessible UI with graph and motion needs.

## Decision

TypeScript + React + Vite; React Aria; TanStack Query/Router/Virtual; a small local store for UI-only state.

## Alternatives considered

Svelte or Solid (lighter, thinner accessibility and graph ecosystems).

## Consequences

Mature accessibility primitives; larger bundle than alternatives.

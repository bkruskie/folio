# ADR-0015: Backup, restore and migrations

- **Status:** approved
- **Source:** Stage 1 Architecture Reconciliation (approved by owner, 2026-11-11)
- **Closes:** D-017

## Context

Migrations must never risk user data.

## Decision

SQLite online-backup snapshot + blob manifest and hashes; automatic backup before every migration; restore rehearsed in tests.

## Alternatives considered

File copy of a live database.

## Consequences

Extra disk for backups; retention policy needed.

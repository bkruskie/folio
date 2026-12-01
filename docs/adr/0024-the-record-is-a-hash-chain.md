# ADR-0024: The record is a hash chain

Status: accepted (built).

## Context

Folio's defining feature is a trustworthy record of how a paper was made. Blueprint's audit log
was append-only inside the app (triggers refuse updates and deletes), but a database edited with
an outside tool could not be detected.

## Decision

Every audit row stores `prev_hash` and `hash` = SHA-256 over the previous hash and every field,
each length-prefixed. The first row's `prev_hash` is 64 zeros. `audit::verify_chain` recomputes
the chain and reports the first row that does not match; the window asks `record.verify`. The
last hash is the record's fingerprint, printed on the AI usage statement.

## Consequences

- Editing, removing or reordering any row with an outside tool is detected from that row on.
- A chain proves the record was not altered after the fact; it does not prove who typed what.
  Folio says so wherever the record is shown.

# ADR-0058: The record's data checked against its chain, anchors, and runs that write only in their folder

Status: accepted (built, security audit 2026-12; `docs/security/audit-2026-12.md`). Extends
ADR-0024 (hash chain), ADR-0030 (packages), ADR-0049 (sandboxed runs), ADR-0053 (review mode).

## Context

The audit found that the hash chain proved only that the audit rows were unchanged, while the
AI statement, the provenance report and the instructor PDF are built from the project's own
tables, which an SQLite tool could edit without touching a row of the chain. A whole record can
also be rebuilt consistently from scratch, offline, by anyone with Folio's source. Code runs were
cut off from the network but could write anywhere the student can.

## Decision

1. **Data bound to the chain** (`domain::integrity::check`): the structure (exactly the
   migrations' schema at the database's version), AI sessions and answers, passage history and
   declared origins, each paper's text (every save now records `body_sha256`), code runs,
   captures and evidence are compared with their events. Reports say "intact" only when the
   chain verifies **and** the data agrees, and name what differs. Query `record.check`.
2. **Anchors** (`audit::find_anchor`, query `record.anchor`, review banner): an earlier
   fingerprint kept outside the student's computer is found only if every row up to it is
   unchanged. This is the offline answer to a rebuilt record; per-project keys are not used,
   because any key Folio can use on the student's computer the student can use too.
3. **Packages** must hold exactly Folio's structure (no planted trigger or view, no guard
   removed), read with `trusted_schema=OFF`; a new sealed package needs an 8-character password
   (core-enforced).
4. **Runs write only in their own folder** on Linux (Landlock, hand-written, no dependency;
   plus `/dev/null` and `/dev/shm`), recorded as `limits.files_confined`; reading is unchanged.
5. A reviewed table of every command, its actors and whether the window reaches it
   (`app/src/host/policy_audit.rs`) must be updated whenever a command or grant changes.

## Consequences

- No new migration; `document.*` version events gain `body_sha256` (papers last saved earlier
  are counted as "not covered" until their next save).
- Appending invented events, cutting off the newest ones and changing the clock remain possible
  offline; checkpoints (fingerprints handed in) bound them. macOS and Windows runs are not yet
  confined for writing.

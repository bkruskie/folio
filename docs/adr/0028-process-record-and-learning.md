# ADR-0028: The process record, learning record and deterministic reports

Status: Accepted (first slice)

## Context

Folio's defining feature is showing *how* a paper was made: time actually spent working, what
was researched, how understanding and the argument developed, and what the assistant did. The
owner set firm limits: no keystroke logging, no monitoring of other programs, no hidden
clipboard or screen capture, no authorship detection from writing style, no AI-generated
percentages, and no claims that a student "understands" something. Unknown must stay unknown.

## Decision

1. **Work sessions from heartbeats.** The window sends `activity.heartbeat {kind}` (writing,
   reading, research, ai, citations, other) at most every 20 s while the student interacts.
   The core counts the gap since the previous heartbeat as active only if it is within the
   idle threshold (default 2 min, 30 s–30 min, changeable and itself recorded); otherwise the
   session ends at its last activity and a new one starts. Heartbeats are not audited one by
   one: only session start and end are events, so the record stays readable. Time is reported
   as "recorded activity", never as effort.
2. **Pause is a right, and always disclosed.** `recording.pause/resume` stop activity and
   research-activity recording (refused with a plain reason while paused). Pauses are kept in an
   append-only table and every report lists their count, length and any reason. The paper's
   own changes are still recorded during a pause, because they are the work itself.
3. **Milestones** are either marked by the student (declared) or found in the record as the
   first event of a kind (observed). Observed kinds cannot be marked by hand.
4. **Learning record** (`learning.rs`): entries are immutable (triggers); a change of mind is a
   new entry. A corrected misconception must say what the student used to think. Concepts keep
   every earlier definition. The assistant may only *suggest* that a position changed; the
   student answers yes or no, with an optional note. Nothing is scored.
5. **Timeline and trace** are read from the hash-chained audit log in its own order.
   A trace walks stored relationships (evidence → file → source, evidence ↔ claims) and marks
   each edge observed (checked by Folio) or declared (said by the student). Tables owned by
   the editor (`segment_history`, `documents`) and the assistant (`ai_sessions`,
   `ai_messages`, `ai_suggestions`) are read only when they exist; otherwise the trace and the
   reports say that part of the record is not available.
6. **Reports are deterministic.** The AI usage statement and the provenance report are built
   by code from records and events — no model writes them. Missing figures read "not
   reported"; with no sessions the statement says "No AI sessions recorded". Each report ends
   with the record's fingerprint and whether the chain is intact, and states that it is not a
   certification of authorship. Rendered as escaped Markdown and HTML; `blocks_json` gives the
   export crate a layout-ready structure for PDF.

## Consequences

- Migrations 9 (`provenance`) and 10 (`learning`) are added to the project list; the
  integrator renumbers if other branches add migrations first.
- New ID kinds: `wss` (work session), `rfl` (learning entry / suggestion), `mst` (milestone).
- The assistant branch should create `ai_sessions(model|model_name, model_version, backend,
  started_at, ended_at, input_tokens, output_tokens, mode)` and emit `ai.session.started`,
  `ai.suggestion.<outcome>` and `ai.suggestion.incorporated {segment_id}`; the editor branch
  should emit `segment.edited` with the segment id as record id. The reports pick these up
  without changes.

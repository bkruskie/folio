# ADR-0079: Combining copies that changed files, AI sessions, code runs, concepts, highlights and notes

Status: accepted (built). Extends ADR-0060 (combining copies) and ADR-0073 (carried layers).

## Context

Combining two group members' copies (ADR-0060) refused any copy whose new events touched another
kind of record: files and their readings, AI sessions, code runs, figures, concepts and
connections, highlights and source notes, reading events and exports. In practice almost every
member's copy does at least one of these, so most real combinations were refused and ended as
separate copies carried across by hand.

## Decision

Each kind is joined by what it is, never silently and never re-attributed. `merge::SPECS` lists
every table with its key, its kind (English words kept in the record, a stable `kind_key` for the
window's translation), how it is joined, which columns name record ids (to tell who changed a
row), and, for kinds whose removal is final, the removal columns.

1. **Files are content-addressed (`merge::join_files`, inside `prepare`).** A file the other copy
   holds with the same SHA-256 as one here is stored once, as this copy's; the other copy's file id
   is followed to this copy's in every row that names it (`asset_id`, `merged_asset`, the JSON
   lists `asset_ids`/`compared`) and in pictures of the paper taken from that copy
   (`apply_doc` → `follow_assets`). What Folio read from such a file (pages, OCR words, details,
   thumbnails) stays this copy's reading. Different names for the same file are shown under
   **Stays as it is in your copy**. Refused: one file id with two different contents (one was
   changed), a fingerprint that is not one. Files new to this copy are checked by the host in the
   received package (present, contents hash to the fingerprint) at plan time and copied into the
   project's store — hashed while copied — before `merge.apply`, which refuses if a kept file is
   missing from the store. The blob store is content-addressed, so nothing is ever overwritten.
2. **Anchors stay on their words.** A new highlight or piece of evidence of the other copy on a
   file Folio read differently in the two copies must point at the same words in this copy's
   reading: if the words at its offsets differ, it is placed again where those words are found
   exactly once (offsets and line numbers moved, listed in the record as `reanchored`); if they
   are found nowhere or more than once, the combination is refused with the reason and the next
   step (Look again in one copy so both read it the same way).
3. **Records only ever added to** — AI sessions, their messages and suggestions, code runs and
   their outputs, figure readings, reading activity, concept history, exports (events only) — are
   unioned by key with their own times, verbatim: a skewed clock stays as recorded. The other
   copy's events stay in `merged_events` in their chain positions; authors are read from those
   events' actors and listed per kind (`authors`), never rewritten; work Folio did in the background is credited through the request it answered when the record names it, and otherwise to no one (files imported in the background: the project record does not say who asked, so the dialog names no one rather than guess). A row both copies hold
   differently in a kind that is written once (code runs, file readings, work time) keeps this
   copy's version and is counted and listed as kept. An **AI session deleted in one copy and
   continued in the other is refused** (Folio will neither bring back what was deleted nor delete
   what was added): the reason names which copy did what and what to do. A deletion in one copy
   with no activity in the other is taken (session and emptied messages).
4. **Items** — sources, evidence, claims and links, concepts, questions, connections, suggested
   connections and position changes, highlights, source notes, figures, OCR confirmations — are
   joined by id: added if new, taken if only the other copy changed them, a decision showing both
   versions if both did. **Removals are final** where the store says so (highlights, notes,
   learning links, withdrawn claim links): removed here and changed there stays removed (listed
   as kept, with why); removed there and changed here is a decision ("Keep it, with your
   changes" / "Remove it, as in their copy") that applies only the removal columns. A
   **replacement of a row removed here** (a connection relabelled there, i.e. its `replaces`, or a
   claim link's `replaced_by`) is a decision too ("Keep it removed" / "Take their version"), via
   `RowOp::DecideInsert`. Note versions number under their note like comment replies; a note's
   new words go in after its earlier wordings, and when the other copy's words are chosen over
   this copy's, this copy's words are kept as the latest earlier wording (the store requires it).
   A suggested connection decided differently in both copies keeps this copy's decision (a
   decision is made once) and is listed as kept. Background-work bookkeeping (`task.*`) is taken
   in as recorded.
5. **What is still refused** is named with a next step: sources joined in the Source Manager,
   sources set aside or restored, highlight colour meanings, the learning review's sharing
   setting, figures converted in bulk, Folio Capture, writing-check, citation and code-run
   settings, the assignment, originality checks and instructor feedback written in that copy.
6. **Shown and recorded.** `MergePlan` gains `kept` (what stays as it is here, with why);
   `MergeItemCount` gains `kind_key`, `kept` and `authors`; `MergeItemConflict` gains `kind_key`
   and `removed_in`. The dialog shows a count per kind (added, taken, kept as they are, made by),
   the items changed in both with both versions and removal-aware choices, and the kept list
   (InfoTip → guide `combine-kinds`, en and es). `merge.recorded` lists each kind (`items`), the
   files stored once (`files`), the anchors moved (`reanchored`) and what was kept (`kept`); the
   group section of the provenance report says per combination what was taken in, kind by kind
   and by whom. `integrity::check` reads AI answers of combined copies from `merged_events`, so
   record.check agrees after combining AI sessions.

## Consequences

- Most real group combinations go through; what does not says exactly why and what to do.
- Blobs (thumbnails, code outputs) travel in rows as `{"$blob": hex}` and are written back as
  bytes.
- Tests: domain unit (files stored once and followed, one id with two contents, anchors moved or
  refused, AI sessions with a skewed clock, deleted-and-continued refused, deleted-only taken,
  concept conflict and one-sided edit, connection removed here and relabelled there both ways,
  highlight removal final and removal-there decision, bytes round trip, refusal list); app
  `tests/group.rs` (files + AI sessions + concepts combined end to end with record check, report
  and continuation; a new file whose contents no longer match its fingerprint refused, in the
  package and after unpacking); notes keeping every earlier wording; UI test; scenario 26 (three
  bridges).

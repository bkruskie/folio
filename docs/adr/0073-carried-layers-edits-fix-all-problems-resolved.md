# ADR-0073: Combining with key breaks and instructor feedback; edited replies and instructor edits; fix all; problems resolved by their fix

Status: accepted (built). Leftovers of the instructor workspace plan (Dec 3) and of ADR-0050,
0060, 0066, 0069 and 0070.

## Context

Four things were left half done. Combining two copies (ADR-0060) took key-break events in as
"member" events but dropped the `key_breaks` rows, so a break could vanish from the names in the
combined copy, and it refused any copy that had opened instructor feedback ("other project
settings"). Replies could not be edited, and an instructor who corrected a comment had no way to
send the correction. The problems list (ADR-0069) never noticed when its suggested step worked.
The writing check fixed one finding at a time, even when the same fix applied in ten places.

## Decision

1. **Layers carried across whole (`merge::prepare`).** Before computing a combination (at
   inspection, in the plan, and again inside `merge.apply`), the other copy's key breaks and
   instructor feedback are checked and carried, never mixed:
   - *Key breaks* (`key_breaks`, kept as recorded): each new one must match its signed
     `member.key_break` event in the other copy's record field for field, the event's previous
     hash must be the break's, and the signature must verify with the new key it names. Refused:
     a break the record does not show, one not signed by its key or not matching its record, the
     same break differing between copies, **two different breaks for one member**, or a break
     there and a confirmed replacement here. Carried breaks keep `group::continues`, the names
     ("… after a key break"), key history, replay and the report's Key breaks section working in
     the combined copy.
   - *Instructor feedback* (`feedback_imports`, `paper_comments` with `source =
     'instructor_feedback'`): each new import's signed content must verify with the instructor's
     key it names, be for this project, match its `feedback.imported` event (file hash, person,
     key fingerprint). One instructor with two keys (here or in the group) is refused. Every
     instructor comment's words, and every later edit of them, must be words a signed file placed
     on that comment, written by the instructor its import names. The same file opened in both
     copies is kept once (ours): the other copy's comments from it become ours (by the file's
     item ids), replies follow, its edits are dropped (ours hold them).
   - `takes_in` now accepts `feedback.imported`; specs added for `key_breaks`,
     `feedback_imports` and `paper_comment_reply_edits` (replies numbered again take their edits
     with them). `MergePlan.carried` (csm `MergeCarried`, kind `key_break | feedback`) lists them;
     `merge.recorded` and the apply result name them. The combine window shows them under
     **Kept as they are** (guide `combine-carried`).
2. **Edited replies (project migration 42, `paper_comment_reply_edits`).** `comment.reply_edit`
   (window, writer only, checked against the actor's person): the reply keeps its first words,
   every edit is kept (triggers refuse change and deletion), `comment.reply_edited` carries the
   words before. `Reply` gains `mine`, `original_text`, `edits`; exports use the latest words.
   Comment and reply cards say "edited" and open **Earlier words**.
3. **Instructor feedback edited only by its author.** `comment.edit` refuses an
   `instructor_feedback` comment for anyone (AuthDenied). The instructor edits in their store
   (`feedback.item.edit`; app migration 19 `feedback_item_edits` keeps the earlier words,
   `ItemView.earlier/edited_at`); the next `.folio-feedback` file carries `edited_at` per comment
   and highlight and is signed over it like everything else. On the student's side a later file
   from the same instructor does not place an item twice: changed words become the instructor's
   edit of the same margin comment (`paper_comment_edits` by the instructor's person, placement
   `updated`), unchanged items `unchanged`; `feedback.imported` counts `updated`.
4. **Problems resolved by their fix (app migration 18, `group_problems.fixed_by`).**
   `group.problem.fixed` (system, host-only) resolves the open problems a successful fix answers
   (`problems::answers`): combined / opened separate (receive or combine problems whose step was
   combine or open separate, this project), received (try again, compare fingerprints, ask a
   student), key confirmed (ask to confirm), name written (any project), passed (pass problems),
   imported (import problems with that file name). The host calls it right after the successful
   action — `merge_decide`, `accept_handoff`, `pass_handoff`, `import_package`, and the window
   commands `person.rename`, `member.key_confirm`, `member.key_confirm_signed` — never by polling.
   Each resolution emits `group.problem.resolved` with `fixed_by`; the Group window re-reads on
   `group.problem.*` and `merge.recorded` events and shows **Fixed** with what fixed it.
5. **Fix all in the writing check.** Findings with the same rule, the same words and the same
   first fix (two or more, not low-confidence) get **Fix all N**. A dialog lists every change in
   its sentence with a check box; nothing changes until **Apply**. The chosen fixes go in as one
   transaction (one Undo), later positions first, overlapping findings skipped, passages changed
   since the check skipped and said so. Each fix is declared on its own through `ORIGINS_META`
   as `writing_check { rule, flagged, fix, at }` (the new optional fields keep two fixes of the
   same words in one passage two records); never `typed`. Guide `writing-check-apply-all`.

## Consequences

- Migrations: project 42 (`paper_comment_reply_edits`), app 18 (`group_problems.fixed_by`), app
  19 (`feedback_item_edits`). The integrator renumbers.
- Commands reviewed in `policy_audit.rs`: `comment.reply_edit` (u, window), `group.problem.fixed`
  (s, host-only).
- Tests: domain unit tests for `prepare` (carried break and feedback; forged breaks: wrong key,
  changed reason, no event; two breaks; break vs confirmed replacement; forged feedback: wrong
  signature, changed content, other project, changed instructor words, other writer, no event;
  one instructor two keys; same file in both copies folded); domain test for reply edits and
  instructor comments; host tests (key break combined and shown; two breaks refused; instructor
  feedback carried with its signature; a later feedback file edits the comment; a problem
  resolved by combining); vitest for fix all, reply edits, carried layers and fixed problems.
- Not done: a combination still refuses copies that changed other kinds of records (files, AI
  sessions, code runs, concepts…), as before.

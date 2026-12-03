# ADR-0060: Group projects continued — new and lost keys, members who leave, combining two changed copies

Status: accepted (built). Continues ADR-0059 (hand-off between group members) with what it left
open: key rotation and loss, removing a member, Capture attribution and copies changed on both
sides. Extends ADR-0024 (hash chain), ADR-0031 (segments and origins), ADR-0058 (record data
checked against the chain; reviewed command table).

## Context

ADR-0059 refused two copies changed after they parted and could only offer a separate copy; a new
install was a new person with no tie to their old key; a member could not be recorded as gone; and
pages captured by Folio Capture were counted under "Folio". Group work needs all four, offline,
without ever mixing one student's work into another's silently.

## Decision

1. **A new key, signed with the old one.** `person.rekey` (app, host-only) makes a new Ed25519 pair
   and keeps the old one aside (`retired_keys`, app migration 14) only to sign the change. The next
   time a project opens here (`join_open_project`), `member.rekey` (host-only) records
   `member.key_rotated`: `folio.key/1` ‖ change id ‖ person ‖ old key ‖ new key ‖ time ‖ previous
   hash ‖ events before, signed **by the old key and by the new one**. A member's key in a record
   is the chain from the key they joined with through changes that each verify; a change that does
   not verify is an error, never skipped (`group::key_history`). `members.public_key` changes only
   with a matching `member_keys` row (trigger); `known_people` only with a `known_key_changes` row.
   A receiver whose computer knew an older key accepts the file if the record reaches the current
   key from it, shows the change (old → new fingerprint, signed by the old key), and follows it.
2. **A lost key** (computer stolen, reinstalled): the student on the new computer is a new person
   with a new key. After receiving the project they record that they continue a member
   (`member.replace_key`, host-only, signed with the new key; `key_replacements`). Nothing can sign
   it with the lost key, so it is shown as **not confirmed**: until then their work is counted
   apart, named "Ana Lima (new key, not yet confirmed as Ana Lima)". Another member (not the
   person, not the member) confirms after comparing the new fingerprint with them in person
   (`member.key_confirm`, window-reachable: a student's decision); from then on the new person's
   events count under the member. Receivers see every replacement and whether it is confirmed.
3. **Members who leave.** The owner records `member.depart` (`left` or `removed`, with a note;
   `member_departures`, kept). Recorded work stays under the member's name; the member cannot pass
   on a copy that records it (`handoff.pass` refuses), and a hand-off from them received after it
   is in either copy's record is refused with the departure in words (a separate copy is still
   offered, and combining is refused).
4. **Capture attribution.** `capture.record` carries `requested_by` (the person at this computer);
   the capture event counts under them (area Sources), as code runs and Glass Screen readings do.
5. **Combining two changed copies** (`merge.apply`, host-only), offered when a received file is
   `concurrent` (both copies changed after they shared the first *k* events):
   - **Both records whole.** This copy's chain continues; the other copy's *n* events after *k*
     are kept verbatim in `merged_events` and must link hash by hash from the shared event to the
     other copy's head, which must be its sender's signed `handoff.passed`. The combination is one
     event, `merge.recorded`, first in its command so its `prev_hash` is this copy's head; it names
     the base (*k*, hash), both heads and counts, every decision, and is signed by the combining
     student (`folio.merge/1`, decisions by SHA-256). Neither chain is rewritten.
   - **The paper, passage by passage.** For each paper in both copies, top-level blocks (by
     segment id) are compared three ways with the version both had at *k*: changed (or written,
     or deleted) on one side only → that side; changed on both sides, or changed on one and deleted
     on the other → **a decision**: keep yours, take theirs, or (for a paragraph or heading without
     citations, notes or figures) write your own words. A paper only in the other copy is taken in
     whole; title and settings changed on both sides are decisions too. Order: if this copy did not
     reorder what it kept, the other copy's order, with this copy's new passages after their
     predecessor; otherwise this copy's order. The other copy's papers must be the ones its record
     saved (`body_sha256`). The result is saved as a new version (`document.combined`) whose
     passages carry `ChangeOrigin::Combined{merge_id, side, from_person}`.
   - **Research items joined by id**: sources, source marks, evidence, claims and links, comments
     and replies (a reply number taken on both sides is added after), learning entries, members,
     hand-offs and receipts, key changes and departures, earlier combinations, milestones, work
     time and reading activity. A row only in the other copy is added; a row changed only in the
     other copy (by its record) is taken; a row changed on both sides is a decision.
   - **Refused whole**, with a plain list, when the other copy's new events include anything else
     (files and figures, AI sessions, code runs, concepts/questions/links, highlights and notes,
     assignment, settings…), when the sender left, or when this copy was passed on (read-only).
   - **Nothing without a decision**: the core recomputes the combination from both copies and
     refuses unless every needed decision, and nothing else, is given. This copy is backed up
     first; the hand-off is then recorded as received.
   - **Contributions stay per person**: the other copy's events count under their own people
     (`attributed` reads carried records after the combination's place); passages the combination
     carried over count as the combiner's "Members and hand-offs", not as their writing; words they
     wrote while choosing are theirs. Passage history names "Ben Okafor (combined by Ana Lima)".
   - **Continuing afterwards.** A file whose record combined the receiver's own copy (its head
     equals a combination's other head) *continues* that copy: every event of theirs is in it.
   - **Checking.** `merge::verify` runs on every received file: each combination's carried events
     link from its base to its other head, it follows the head it names (and, in the chain, sits
     where it says), it is signed by its member, and the other copy ended with its sender's signed
     hand-off. `integrity::check` counts carried events (except papers and passages, which the
     combined version covers).
6. **UI.** Group dialog: "Make a new key…" (asks first), "Lost the computer you used before? I am
   …", every member's key changes with "Confirm: I compared … in person", "Record that … left…"
   (owner, with a note); receive dialog: key changes (an unconfirmed replacement as a warning) and
   "Combine the copies…"; the merge view: each passage changed in both shown side by side (when
   the copies parted / your copy / theirs, with who changed each) as a fieldset with radios and an
   optional text field, items as fieldsets, one-sided passages listed, a live count of decisions,
   "Combine the copies" disabled until all are made. Native controls, labelled; tokens and
   `system.css`; palette entries for a new key, a lost key, a member who left and combining.

## Threat model (honest)

Protects against: a key change not signed by the earlier key (refused; the tables' guards refuse
it too); another copy's record altered after it was combined (its events no longer link); a
combination's decisions changed (its signature and the hand-off's fail); combining anything
without the student's decision; a departed member's later hand-off being taken in.

Does not protect against: a lost-key claim before confirmation (it is only a claim, shown as such
— the confirmation is a person comparing fingerprints, not cryptography); a confirmer who does not
actually compare; a stolen key used before its owner makes a new one (a new key stops future use;
earlier signatures stay valid); clocks (the record's order, not times, decides).

## Consequences

- Record kinds `mrg` (merge), `kch` (key change). App migration 14 (`retired_keys`,
  `known_key_changes`, guarded `known_people`), project migration 33 (`member_keys`,
  `key_replacements`, `member_departures`, `merges`, `merged_events`, guarded `members`).
- Events: `person.key_rotated`, `member.key_rotated`, `member.key_replaced`, `member.key_confirmed`,
  `member.departed`, `merge.recorded`, `document.combined`. `ChangeOrigin::Combined`,
  `WritingOrigin::Combined`.
- Commands (reviewed in `policy_audit.rs`): host-only `person.rekey`, `member.rekey`,
  `member.replace_key`, `merge.apply`; window `member.key_confirm`, `member.depart`. Tauri
  `person_new_key`, `member_replace_key`, `handoff_merge_plan`, `handoff_merge`.
- A passage is a top-level block: a list or table changed in both copies is chosen whole.
- Not yet: combining files, AI sessions, code runs, figures and concepts; real-time work.

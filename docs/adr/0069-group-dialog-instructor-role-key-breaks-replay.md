# ADR-0069: Group dialog, instructor role, key breaks and replay

Status: accepted (built). Section 3 and 5 of the instructor workspace plan (Dec 3). Extends
ADR-0059 (hand-offs), ADR-0060 (keys, departures, combining), ADR-0031 (segments and history),
ADR-0058 (reviewed command table).

## Context

Groups and instructors needed to see how each member's key came to be, what Folio refused and what
to do next, a teacher in the group who is not an author, a way out when a student lost their key
and no one else can vouch for the new one, and a way to watch the paper being written.

## Decision

1. **Key history** (`group.key_history`, `roles::key_histories`): per member, every step read from
   the record (and records carried by combinations): joined, instructor added, rotated (checked
   again: signed by old and new key), replaced (signed by the new key only), confirmed (by whom,
   and — for a signed confirmation — the confirmer's key), key break (with the reason). A member
   whose key chain does not verify is flagged.
2. **Problems and fixes** (app migration 16, `group_problems`): every refused receive, pass,
   import or key action on this computer is kept in the **app** database — never the project
   record — by Folio (`group.problem.record`, system, host-only; app event `group.problem.recorded`
   carries the kind and next step, not the reason). Each has the reason in plain words, the file
   name (never a path), who it was with, fingerprints to compare when keys differ, and one next
   step (`problems::next_step_for`, from the core's own reasons): compare fingerprints, open as a
   separate copy, combine, paste a confirmation, write your name, choose the file again, or none.
   The student may mark one dealt with (`group.problem.resolve`); rows are never deleted.
3. **Instructor role** (project migration 39 rebuilds `members` with `role IN
   ('owner','member','instructor')`, triggers recreated as in migration 33). An instructor gives
   the owner a **key card** (`folio-key/1:<person>:<public key>:<name>`, `people.key_card`); the
   owner compares the fingerprint aloud and adds them (`member.add_instructor`, host-only, owner
   only; event `member.instructor_added` is the instructor's first key in the key chain).
   Instructors review, comment and confirm keys; their actions are **never counted** in
   contributions or statistics; `handoff.pass` from an instructor is refused with the reason, and a
   received file closed by an instructor's hand-off is refused on inspection. They cannot replace
   or break a student's key, nor be replaced.
4. **Confirming a key from afar**: whoever may confirm (another member not departed, or an
   instructor; never the claimant or the member) signs `folio.key-confirm/1` ‖ project ‖
   replacement ‖ member ‖ new person ‖ new key ‖ confirmer ‖ time with their own key, shown as a
   `folio-confirm/1.` text (host `group_act confirm_code`; works in review mode: nothing is
   written). The student pastes it; `member.key_confirm_signed` (window-reachable: the signature is
   the authority) checks it against the confirmer's key **as the record gives it** and records
   `member.key_confirmed` with `signed_by_confirmer`. A confirmation is used once.
5. **Key break** (`member.key_break`, host-only, signed with the new key over `folio.key-break/1`
   ‖ break ‖ member ‖ new person ‖ new key ‖ reason ‖ time ‖ previous hash ‖ events before): allowed
   only when no other student member and no instructor could confirm (refused naming who can);
   needs a reason; once per member; kept in `key_breaks` (fixed by triggers). The new person then
   counts as the member (`group::continues`), but every name carries the break ("Ana Lima
   (continued under a new key on … after a key break; no one confirmed it)"), the provenance
   report has a **Key breaks** section first, the replay and key history show it, and
   `group.key_breaks` gives it to the overview. Never hidden, never removable.
6. **Replay** (`replay.timeline`): a paper's saved versions oldest first (who saved each, in a
   group), and markers for research, AI, hand-offs, checkpoints, code runs (this paper's) and key
   steps, each placed after the version current when it happened. The window (Review › Replay,
   the review banner's Replay) plays (1.4 s per version) or scrubs; pauses show the version beside
   the final paper through `document.compare`; Space, arrows, Home/End; each step announced;
   motion through the motion manager only (reduced/off: it steps, nothing animates).
7. **Passage story** (`passage.story`): segment history, who changed it, the sources and evidence
   its citations name, AI suggestions that went into it (by origin or segment) with their state,
   the student's version and later edits, and comments on it. In Replay (click a passage of the
   final paper) and in the paper's Passage history panel (also in review mode).
8. **UI.** Review › Group ↘ opens the Group dialog (tabs Key history, Problems and fixes,
   Instructor); palette entries; guide sections `group-key-history`, `key-breaks`,
   `problems-and-fixes`, `instructor-role`, `replay`; every string in en and es. One Tauri command,
   `group_act`, carries the three host actions.

## Threat model (honest)

A key break is a student's statement signed by a new key: it proves nothing about who they are; it
is shown as exactly that. A confirmation proves the confirmer's Folio signed it, not that they
compared in person. The problems list is local and editable by anyone with the computer; it is
help, not evidence. Combining copies whose new events include `member.instructor_added` or
`member.key_break` is refused whole (not yet combined).

## Consequences

- App migration 16 (`group_problems`); project migration 39 (`members` rebuilt, `key_breaks`).
- Commands: `member.add_instructor` (host), `member.key_break` (host), `member.key_confirm_signed`
  (window), `group.problem.record` (system, host), `group.problem.resolve` (window); reviewed in
  `policy_audit.rs`. Queries `people.key_card`, `group.key_history`, `group.key_breaks`,
  `group.problems`, `group.lost_key_options`, `replay.timeline`, `passage.story`.
- `MemberRole::Instructor`; csm `groupwork` types.
- Not yet: a problem is not auto-resolved when its fix succeeds; the instructor feedback file and
  overview page (other work) should show `group.key_breaks`.

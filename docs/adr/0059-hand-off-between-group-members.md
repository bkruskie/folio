# ADR-0059: Hand-off between group members — people, signed hand-offs, contributions per person

Status: accepted (built). Step (1) of the owner's collaboration decision: "solo for now; design the
record so that later we can add (1) hand-off between group members with each person's
contributions recorded under their name, then (2) real-time collaboration." Extends ADR-0024
(hash chain), ADR-0028 (process record), ADR-0030 (packages), ADR-0031 (segments), ADR-0053/0055
(review mode).

## Context

Group assignments are common. Students pass a project between computers by hand (USB stick,
shared drive, e-mail). The record must say who did what, under each person's own name, without
a server, an account or a network, and without guessing: the actor of every event was "the user",
and a `.folio` package without a password was consistent but not authentic (ADR-0030).

## Decision

1. **The local person.** Each install makes one person on first start (`person.ensure`, Folio's
   act, app migration 13): an id (`psn_…`), a display name the student gives (`person.rename`,
   1–60 characters) and an **Ed25519** key pair (`ed25519-dalek` 2, BSD-3-Clause, pure Rust; the
   seed from the OS random source). The secret key stays in the app database; it never enters a
   command payload, an event, a package or a log. A key is shown as a short fingerprint
   (`ab12-cd34-ef56-7890`, the first 8 bytes of its SHA-256) to compare aloud.
2. **The actor names the person.** `Actor::User { person? }`; the host's session is the local
   person. `person` is left out of the JSON when absent, so every older record keeps its exact
   bytes and its place in the hash chain. Events without a person belong to the **owner**.
3. **Members in the record** (project migration 32: `members`, kept for good, key and role fixed by
   triggers). Opening a project normally runs `member.join` (host-only) for this computer's person
   if needed; the first member is the `owner` (`member.joined` records `events_before`: the events
   made before people were recorded are theirs) and a later name change is `member.renamed`.
   Opening an old single-person project therefore adds one event and changes nothing else.
4. **A hand-off is a signed event in the chain.** `handoff.pass` (host-only): the host reads the
   chain's head and length, signs `folio.handoff/1` ‖ project ‖ hand-off id ‖ sender ‖ receiver
   (member or a name for someone new) ‖ note ‖ time ‖ previous hash ‖ events before (each
   length-prefixed), and the handler refuses unless the head is unchanged and the signature
   verifies with the sender's key **as the record gives it** (`member.joined`). The signature
   therefore vouches for the whole record up to the hand-off. The project is then written as an
   ordinary `.folio` package (optionally sealed) and this copy becomes read-only
   (`holdings.state = passed`; opening it opens it for review) until it comes back.
5. **Receiving checks before anything is added** (`inspect_handoff`): the package is verified as
   in ADR-0030; its last event must be a `handoff.passed` recorded by the person it names, whose
   `prev_hash` is the hash before it and whose signature verifies with the sender's key from the
   record; every member's key in the table must match the record; every key this computer saw
   before must match (trust on first use, `known_people`; a first contact is shown as such with
   the fingerprint to compare). **Continuity**: this computer's copy (the project itself, else the
   remembered place) must be a prefix of the package's chain, event for event (by hash): `new`,
   `continues`, `already_have`, or **`concurrent`** — both copies changed after they parted —
   which is refused with a plain explanation and an offer to **open it as a separate copy** (a new
   project id, nothing merged). Continuing keeps the old copy as a backup, puts the received one in
   its place under the same id, opens it, and records `handoff.received`.
6. **What changed since you had it**, per person and per passage: contributions in the new part of
   the record, the hand-offs in between (who held it), and every changed passage with each change
   and who made it, the words when the receiver last had it (from their own copy) and the words
   now.
7. **Contributions under each name are read from the record**, never estimated: each event belongs
   to the person whose Folio recorded it; an assistant's events to the person who started that
   session; Folio's own runs made at someone's request carry `requested_by` (code runs, Glass
   Screen readings); other Folio events to Folio. Counted by area (paper, sources, evidence,
   claims, comments, AI, code runs, learning, reading, work sessions, group). Shown in: the
   provenance report and the instructor PDF ("Contributions by person" and "Hand-offs"), the AI
   usage statement ("AI use by person"), the contribution timeline (`person` on each item, a
   person filter), the Insights timeline (a person filter), passage history (`by`), and the
   learning review one person at a time (`learning.review.person`). Counts of recorded actions —
   no percentages, no judgement of who wrote what; the reports say so.
8. **UI.** Group dialog (your name and key, members with fingerprints and last hand-off, who did
   what, "Pass to a group member…" with note and optional password), "Receive a project from a
   group member…" in the library and the palette, the receive dialog (signature, key to compare,
   note, continuity in words, who held it, per-person table, changed passages before/now, Continue
   / Open as a separate copy / Not now). Accessible (axe 0 in scenario 16), tokens and
   `system.css` only.

## Threat model (honest)

Protects against: any change to a hand-off file after it was signed (an event, a key, the
signature, an event added after it — refused even when the forger rebuilds every hash);
a file claiming to come from a member whose key this computer already knows but signed with
another key; two copies changed at once being silently mixed or overwritten.

Does not protect against: a forger at **first contact** (a self-consistent file signed with the
forger's own key under someone's name verifies; the receiver sees an unknown fingerprint and is
told to compare it); a member who copies their own project folder by hand and keeps working on
both copies (each copy's record is intact; only a later hand-off between them is refused as
concurrent); the secret key on a computer whose account is compromised (it is not encrypted at
rest, like the rest of the app data). Signatures say whose Folio recorded an action, not who sat
at the keyboard.

## Consequences

- New record kinds `psn` (person), `hof` (hand-off); app migration 13 (`local_person`,
  `known_people`, `holdings`), project migration 32 (`members`, `handoffs`, `handoff_receipts`).
- New events: `person.created`, `person.renamed`, `member.joined`, `member.renamed`,
  `handoff.passed`, `handoff.received`. `import_unpacked` accepts `handoff` (keeps the id) and
  `copy` (always a new id).
- Tauri commands `handoff_pass_dialog`, `handoff_receive_dialog`, `handoff_receive_unlock`,
  `handoff_decide`, `handoff_cancel`; queries `people.me`, `people.members`,
  `people.contributions`, `handoff.list`, `handoff.state`, `handoff.pending`,
  `learning.review.person`.
- Not yet (merging, key loss, removing a member and capture attribution: see ADR-0060): merging two changed copies and real-time collaboration (step 2); capture from the
  browser extension is attributed to Folio, not the person; key rotation or a lost key (a new
  install is a new person); removing a member.

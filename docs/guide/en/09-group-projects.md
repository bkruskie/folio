# Group projects {#group-projects}

A group project passes from one member to the next. Each member's Folio signs what they did, so
the record shows who did what, without anyone estimating it.

## Members and keys {#group}

![The group dialog: your name and key, the members and their parts.](img/group-dialog.webp)

**Review › Group** shows your name and your **key** (a short fingerprint like `ab12-cd34-ef56-7890`),
the members with their keys, and each person's part as recorded: paper, sources, evidence, claims,
comments, AI use and so on. Counts of recorded actions, never percentages.

Your key is made on this computer the first time Folio starts and never leaves it. Compare
fingerprints aloud the first time you receive from someone.

## Passing the project on {#hand-offs}

**Review › Pass to member** writes the project as a signed `.folio` file for the next member (you
can seal it with a password). Your copy becomes read-only until the project comes back, so two
people do not change it at once.

**Review › Receive** opens a file a member passed to you. Folio checks the signature and that it
continues your copy before adding anything, then shows **what changed since you had it**: by
person and by passage.

## When both copies changed {#combining}

If you and another member both changed the project after it parted, Folio refuses to treat one as
the continuation of the other and says why. You can open it as a **separate copy**, or **combine**
the two: search for **Combine a copy** in the command palette (**Ctrl+K**). Combining shows each
passage that differs, and you choose.

### Key breaks and instructor feedback in a combination {#combine-carried}

A copy can carry things that are never mixed into the paper: a **key break** (a member who
continued under a new key with no one to confirm it) and **instructor feedback** opened in that
copy. Combining lists them under **Kept as they are**. Folio checks each one first — the key
break against its signature by the new key and its place in the record, the feedback against the
instructor's signature and the words it placed — then carries it across whole. The break stays
visible in the combined record, the names and the reports; the feedback stays the instructor's,
with their signature. If both copies opened the same feedback file it is kept once, and replies
from both stay on the same comments. Folio refuses to combine only what it cannot settle: two
different key breaks for the same member (or a break in one copy and a confirmed new key in the
other), one instructor signing with two keys, or a break or feedback that does not match its
signature or record. The reason is shown, and you can still open the file as a separate copy.

### Files, AI sessions, concepts and notes in a combination {#combine-kinds}

Combining joins more than the paper. Each kind is counted in the dialog: what is **added** from
the other copy, what is **taken** because only they changed it, and what is **kept as it is** in
yours, with who made what was added.

- **Files** are stored by their contents. A file both copies hold is kept once; everything the
  other member did with it (sources, highlights, evidence, pictures in the paper) points to your
  copy's file. Each new highlight or piece of evidence must sit on the same words in your copy's
  reading of the file: Folio places it again where those words are found once, and stops with the
  reason if they are not.
- **AI sessions, code runs, reading and exports** are only ever added to: they come in with
  their own times and authors, exactly as recorded (even if a computer's clock was wrong). An AI
  session deleted in one copy and continued in the other stops the combination: delete it in the
  other copy too, or open the file as a separate copy.
- **Concepts, connections, claims, evidence, sources, highlights and notes** are joined by
  identity. The same item changed differently in both copies is shown with both versions, and you
  choose. When one copy removed an item the other changed, you choose between keeping it and
  removing it; a removal made in your copy is final, so it stays removed and is listed under
  **Stays as it is in your copy**.

Every choice, every file stored once and every highlight placed again is in the signed record of
the combination and in the group report. What Folio still cannot combine (for example sources
joined in the Source Manager, settings, or Folio Capture) is named, with what to do.

## Keys and members who leave {#group-keys}

- **New key**: if your key may have been seen by someone else, make a new one; the record notes
  the change and the old key stays valid for what it already signed.
- **Lost key**: on a new computer, record that your old key is lost.
- **A member left**: record it, so their part stays theirs and the project can carry on.

All three are in the command palette (**Ctrl+K**, type "key" or "member").

## Key history {#group-key-history}

The launcher ↘ on **Review › Group** opens the Group dialog. **Key history** lists every key each
member held, as the record gives it: the key they joined with, each new key (signed by the old key
and the new one), a key replaced without the old one (signed by the new key only, a claim until
someone confirms it), who confirmed it and when, and any key break. Each step shows its fingerprints
and which key signed it. If a change does not verify, the record was altered outside Folio and the
dialog says so.

## Lost key with no one to confirm it {#key-breaks}

On a new computer, record that your old key is lost (**Review › Group**, "Lost the computer you
used before?"). Then:

- **Another member** compares your new fingerprint with you in person and confirms it.
- **The instructor** (if one was added) compares it with you and chooses **Sign a confirmation**.
  They give you a short text starting with `folio-confirm/1.`; paste it under **Your new key** in
  Key history and choose **Record it**. Folio checks it against the instructor's key in the record.
- **No one left?** Choose **Continue under a new key…** and say what happened to the old key.
  Folio records a **key break**. Your later work counts under your name, with the break named next
  to it in contributions, the provenance report, the replay and the instructor's overview. It is
  never hidden and cannot be removed.

## Problems and fixes {#problems-and-fixes}

Every hand-off, import or key action Folio refused on this computer is kept under **Problems and
fixes**, with the reason in plain words and one next step as a button: **Compare fingerprints**,
**Open as separate copy…**, **Combine copies…**, **Paste a confirmation…** or **Choose the file
again…**. These are kept on this computer only, never in the project's record: a refused file
changed nothing. Mark one **Dealt with** when it is.

When the suggested step works — you combine the copies, open the file as a separate copy, receive
the project, get the key confirmed, write your name, pass the project on or import the file — the
problems it answers resolve by themselves, marked **Fixed** with what fixed them. Folio checks at
that moment, never by watching in the background.


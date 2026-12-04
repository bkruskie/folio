# Your record {#your-record}

Folio keeps a record of how your paper was made, on this computer, so you can show it. It is
transparency on your side, not surveillance.

## What is recorded {#record}

Every change in a project goes into the project's record, in order: a source imported, a passage
saved, a sentence typed or deleted, a paste and where it came from, a citation added, an assistant
suggestion accepted, rejected or changed, an export. Each entry is chained to the one before it
with a fingerprint, so if anything were changed afterwards, Folio would show where. **Record
intact** (the shield in the status bar) means the chain checks out.

## What is not recorded {#not-recorded}

- Nothing outside Folio: no screen, no other programs, no browsing, no clipboard outside the
  window.
- Not the content of your typing as keystrokes: the paper's saved versions and the changes between
  them, not every key.
- **Writing time** counts only active work. Folio notes that you are working (never what), and
  idle gaps are not counted. A document left open is not time spent writing.
- Nothing while recording is paused (the pause itself, and its length, are noted).

### Recording {#recording}

The **recording** control in the status bar shows that writing time is being observed. Click it to
pause and resume. A paused period is always disclosed in reports.

## Checkpoints and fingerprints {#checkpoints}

![The checkpoint dialog with the fingerprint in groups of four.](img/record-checkpoint.webp)

**Review › Checkpoint** shows the record's **fingerprint** as it stands now: a long code, grouped
in fours, with **Copy**. Hand it to your instructor with a draft. Later they can check that the
project you submit continues from that exact point: nothing before it was changed. A checkpoint
is refused if the record does not verify, because it would vouch for nothing.

## Passage history {#passage-history}

![Passage history: how the selected passage was written.](img/record-history.webp)

Select a passage and choose **Review › Passage history**. You see each change to it in order:
typed, pasted, from a source, from an assistant suggestion, revised. You can bring back an
earlier wording.

## Reports {#reports}

![Insights: the timeline of the project.](img/record-insights.webp)

- **Review › Provenance report**: how the paper was made, from the record: sessions and active
  time, sources read, evidence, revisions, AI use, exports, and the record's fingerprint.
- **Review › AI usage statement**: the models used, sessions, tokens where reported, the kinds of
  help, how much suggested text you kept and how you changed it, and the limits of the record.
- **Research › Insights**: the same facts on screen, with the timeline.

Reports count what was recorded. They never estimate who "really" wrote something, and they say
plainly what is not known.

## Statistics {#statistics}

**File › Info › Statistics** (or **Review › Statistics**) shows how the paper came to be, counted
from the record. In a group project each chart is drawn per person, with **Everyone** beside them.
There is no score and no single "AI %": every figure is a count, and every chart opens the entries
behind it (choose a part of a bar or column, or switch to **Table**).

### Final text by origin {#statistics-origin}

Every character of your papers as they are now, counted by where the record says it came from:
typed, pasted from outside, quoted from your evidence, an AI suggestion kept as given, AI-assisted
then revised, a writing-check fix or thesaurus word, copied within your papers, taken in from
another group copy, or restored from a version. Text moves with its origin when a paragraph is
split, joined or restored. Text saved with no origin, or not explained by the history (an older
project, an edit outside Folio), is **unclassified**. When one save declared several origins at once
(you typed and pasted before it saved), Folio splits off only the parts whose exact words it holds
(the AI suggestion, the evidence quoted); the rest is shown as **several origins in one save**, never
shared out by guesswork.

### Activity over time {#statistics-activity}

Recorded actions per day (per week for long projects): writing, reading, research, AI, comments
and code runs. These are actions, not time: having the project open is never counted as work.

### Pastes and imports {#statistics-pastes}

Every paste, quotation from evidence, copy between passages, text taken in from another copy and
file imported, with when, from where (the web address when the browser gave one) and a **Go to**
button to the place it went.

### Reading and annotation {#statistics-reading}

Sources opened, pages viewed, highlights by meaning, notes and evidence taken, as recorded. Time
with a source open is not counted as reading.

## Privacy {#privacy}

- Everything stays on this computer: projects, sources, the record, models. Folio sends nothing
  anywhere and needs no account.
- **Strict isolation** (on by default) blocks Folio from making any network connection.
- You choose where projects are stored and whether backups are made (**File › Files and
  backups**). A project can be saved as a sealed `.folio` file with a password.
- Deleting is yours to decide. Removing a highlight or a note keeps the fact in the record; a
  project can be deleted entirely.

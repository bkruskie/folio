# Instructors {#instructors}

A student can give you their paper, a `.folio` project file, a checkpoint fingerprint, and the
reports. You can check them in Folio without adding anything to your own projects.

## Review mode {#review-mode}

![A project open for review: read-only, with the record's check in the banner.](img/instructor-review.webp)

**File › Open › Review a .folio file** opens a project read-only. The banner says it is in review
mode and whether the record is intact. Every tool that reads stays: the paper, sources, evidence,
passage history, versions, compare, maps and reports. Nothing can be changed, and your notes are
not added to the student's record. Closing the review leaves nothing on your computer.

## The instructor role {#instructor-role}

A group can add you as its **instructor**. Open **Review › Group ↘ › Instructor**, copy **your key
card** and give it to the project's owner; they paste it, compare the fingerprint with you and add
you. As instructor you review, comment and confirm keys. You are not an author: nothing you do is
counted in contributions or statistics, and Folio refuses to let you pass the project on. When a
student lost their key, open their file for review, compare the new fingerprint with them, and
choose **Sign a confirmation** in Key history; give them the text it shows.

## Replay {#replay}

**Review › Replay** (also in the review banner) plays the paper's history version by version.
Markers show what happened after each version: research, AI sessions, hand-offs, checkpoints, code
runs and key changes. Pause on any version to see it beside the final paper, passage by passage;
click a passage of the final paper to see its story: who wrote it, the sources and evidence it
cites, and any AI suggestion and what the student did with it. **Space** plays or pauses, the
**arrow keys** step, **Home** and **End** jump. With reduced motion the replay steps without
animating, and each step is announced to screen readers.

## Checking a fingerprint {#fingerprint}

If the student gave you a checkpoint earlier, paste it into **Earlier fingerprint** in the banner
and choose **Compare**. Folio says whether the project continues from it ("Found at event N:
everything up to it is the record you saw then") or not. **Checkpoints recorded in this project**
lists every checkpoint the student made and whether each is still in the record.

## Checking a submitted file {#submitted-file}

**Check a submitted file** in the banner compares a Word or PDF file the student submitted with
every export Folio recorded in the project. An exact match says which paper, when, in which format
and which version. A file changed after it was exported matches nothing (re-saving a file changes
it). Folio reads the file only; it records nothing.

## The overview {#overview}

A project opened for review shows its **overview** first. A student sees the same page as
**Review › Overview** ("what my instructor will see"). It reads; it changes nothing.

### Record {#overview-record}

Whether the record is intact (every event's fingerprint checks out) or where the chain breaks,
whether the project's data agrees with it, the record's fingerprint, and each checkpoint the student
made with whether the record still continues from it. In a group project, combined copies are
checked too.

### Document health {#overview-health}

Citations, writing, originality (as the student last ran it) and accessibility (pictures without a
description, skipped heading levels, tables without a header row), each with its open issues;
**Go to** opens the spot.

### AI use {#overview-ai}

Sessions, models, suggestions and what became of them, and every passage with AI help: inserted,
still in the paper, and whether it was kept as given, changed or removed. **AI usage statement**
opens the full statement.

### Hand-offs {#overview-handoffs}

For group projects: members, who held the project when, whether each hand-off's signature verifies
with the sender's key, key changes and confirmations, combined copies, and what is still open.

## Class review {#class-review}

**File › Open › Review several…** reads every `.folio` file in a folder, in the background, with
progress and **Stop**. Each file is verified and read in its own temporary copy: nothing is added to
your library and nothing is written back. The class list shows the student or group, paper, words,
style, record status, checkpoint, open issues per check, AI sessions and the submitted-file match.
Sort by any column header, filter by name, or show only rows that need a look. **Open** opens a
submission on its overview; **Class list** brings you back.

**Match submitted files…** takes a folder of the papers students handed in and matches each file,
by its exact bytes, to the exports recorded in the projects.

### Checkpoints for a class {#class-review-checkpoints}

Type a student's fingerprint with **Enter…** in their row, or read many at once with **Checkpoints
from a file…**: a CSV or text file with one line per student (their name or file name, then the
fingerprint). Each is checked against that student's record: "Continues" or "Not in this record".

## Reports for instructors {#instructor-reports}

- **Provenance report** and **AI usage statement** (Review tab): what was recorded, including
  contributions by person in group projects.
- The **instructor report** (File › Export): one PDF with the paper, the record's check, the
  checkpoints and how to use them, and the reports.

What the reports can and cannot tell you: they show observed, recorded activity. They do not
claim to prove who wrote a sentence, and Folio never runs style-based "AI detection".

## Giving feedback {#feedback}

In review mode, **Give feedback** in the banner (or **Review › Feedback**) opens the Feedback
panel. What you write there is kept on your computer, for this submission only (the project and
its record's fingerprint when you reviewed it), so you can close Folio and come back. The
student's paper and record are never changed: your feedback reaches them only as a signed file.
The panel names you and your key's fingerprint; give your name first in **File › Info**.

## Comments and highlights {#feedback-comments}

Select words in the paper. The **Feedback** bar above the page highlights them with a meaning
(**Strong**, **Unclear**, **Needs a source**, **Check this**) or adds a **Comment** in the
margin (Ctrl+Alt+M works too). Your comments are drawn in the margin in your colour, beside the
student's own comments, which stay read-only. Edit or remove your own; rename the meanings, add
your own (up to twelve) or change how each is shown under **Highlight meanings**.

## Rubric {#feedback-rubric}

**From the instructions** drafts criteria from the assignment's instructions: each bullet or
numbered line, or each sentence that asks for something, becomes a criterion with four levels
(4, 3, 2, 1 points). It is a plain split, the same every time; edit the criteria, levels and
points. Add your own fields: text (an overall comment), a number (a late penalty; tick **Add to
total** to count it) or a check box. **Link selection** ties a criterion to the words selected
in the paper. **Save as template** keeps the rubric without any choices, to reuse for the whole
class. You choose every level; Folio only adds up the points you chose and never scores a paper.

## Questions for the student {#feedback-questions}

Folio suggests questions from what the record shows, each marked as a suggestion with the facts
it rests on: a conclusion that changed a lot near the end, a passage that came from an AI
suggestion and reads almost as suggested, a source cited but never opened in Folio, a citation
resting on evidence the student later rejected. **Keep**, **Edit** or **Discard** each one, and
add your own. None is a verdict; they ask the student to explain.

## Citation spot-check {#feedback-spot-check}

In review mode every citation in the paper is a button. Click it (or press Enter on it) to see
what it rests on: the evidence's words as they stand in the source, the page, whether Folio
found them word for word, the picture for a figure, and the citation's six steps.

## The feedback file {#feedback-file}

**Send › Save feedback file** writes a `.folio-feedback` file signed with your key and bound to
the submission. Seal it with a password (at least 8 characters) if it travels by e-mail, and tell
the student the password separately. Folio records the file's SHA-256 in your own record.

## Feedback PDF {#feedback-pdf}

**Send › Save PDF** writes the paper with your comments in the margin, the rubric with levels,
points and fields, your questions, and an overview: whether the record is intact, its
fingerprint, whether the project's data agrees with it, and counts from the citation check.

## Opening feedback (students) {#feedback-student}

**Review › Open feedback** (or the Feedback panel) opens the file your instructor sent. Folio
checks the signature, that the file is for this project, and that an instructor whose feedback
you already have still uses the same key; a changed or misdirected file is refused with the
reason. If you changed the paper since you submitted it, Folio says so and places each comment
by its words where it can; the rest are listed as "couldn't place". Comments appear in the
margin in your instructor's colour: reply and resolve them as usual. The rubric and questions
are in the panel, with the passages you changed since. Opening the file is recorded in your
project's record, with the instructor's key fingerprint.

If your instructor edits a comment and sends a new file, opening it does not add a second comment:
the same margin comment shows their new words as **edited**, with the earlier words kept. Comments
they did not change stay as they are. You cannot change your instructor's words yourself.

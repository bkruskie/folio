# ADR-0031: Documents, versions and writing provenance

Status: accepted (built, first slice).

## Context

The paper is where the student's work ends up, and Folio's defining promise is that any passage
of it can be traced: when it was written, how it changed, and where its words came from. The
editor must be a real word processor (not Markdown), MIT-licensed, and the record must be kept
by the core, not inferred by a model.

## Decision

1. **Contract.** The body is ProseMirror JSON. Allowed nodes: doc, paragraph, heading (1–3),
   text (bold/italic/underline), bulletList, orderedList, listItem, blockquote, table, tableRow,
   tableHeader, tableCell, image (`ast_` asset), caption, pageBreak, hardBreak, and the inline
   atoms `citation{citationId, claimId|null, evidenceIds[], sourceIds[], locator|null}` and
   `footnote{id, text}`. Every block carries `segmentId` (`seg_…`), unique in the document. The
   core validates each save (known nodes and marks only, unique ids, 4 MB / 60,000 nodes /
   depth 24) and refuses citations to claims, evidence or sources that are not in the project.
2. **Commands** (student only): `document.create/rename/archive/unarchive/settings.set/save/
   restore`. Saves name the revision they were based on; a stale save is refused. Settings hold
   the style (APA 7, MLA 9, Chicago 17, IEEE) and title-page fields; empty stays empty.
3. **Segment diff.** Each save is diffed over text blocks (wherever they sit): created, edited,
   moved (not in the longest common subsequence of surviving ids), split (a new id right after
   one whose old text equals the joined halves), merged, deleted. Each change is a
   `segment_history` row and an audited `segment.<change>` event.
4. **Origins are declared, never invented.** The window reports, per segment, what it saw:
   `typed`, `pasted_internal{evidence|document, ref_id}`, `pasted_external{url?}` (http(s) only,
   from the clipboard's `SourceURL` when present), `ai_inserted{suggestion_id}`. Only the core can
   write `restored{from_revision}`. A change with no report is kept with no origin and shown as
   "Origin not reported"; undo and drops are not reported.
5. **Versions.** Every revision (including renames and settings) writes a version row: the
   top-level block order plus the blocks that changed, and a full snapshot at revision 1 and every
   20th. Any version is rebuilt exactly from the nearest snapshot. Restore adds a new version;
   nothing is deleted (triggers forbid UPDATE/DELETE on versions and history, DELETE on
   documents).
6. **Editor.** TipTap 3 (MIT packages only; no Pro). A segment-id plugin mints ids for new or
   duplicated blocks (a split keeps the id on the first half; a paste renumbers unless it is a
   drag-move); citation/footnote ids are renumbered the same way. Autosave says "Saved" only once
   the core accepted; a stale revision stops autosave and offers the saved version.

## Consequences

- Provenance traces (ADR-0028) read `segment_history` and the citations in `documents.body`.
- Not yet: title-page settings UI, image/caption insertion in the editor, comments, track
  changes, export (DOCX/PDF) and style-aware citation labels (the citation engine's job); the
  `pasted_external` URL is not yet matched to a source (`capture::source_for_url` exists).

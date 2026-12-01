# ADR-0043: Source details in the window, claim links in words, figure credits on the source map

Status: accepted (built). Closes three gaps the end-to-end journey (`ui/e2e/journey.mjs`) had to
work around by sending commands directly.

## Context

The core could create, update and verify sources with per-field origin (ADR-0023), and link,
decide, re-kind and withdraw claims (ADR-0027), but the window had no form for either. The source
map counted citations only, while the citation check (ADR-0042) already counted a figure's
credited source as cited.

## Decision

1. **Source details panel** (`ui/src/app/SourceDetails.tsx`). "Source details" under each file in
   the Sources list opens the file's record above its reader (non-modal, so the original stays in
   view). Kind picker; the fields each kind offers (any field with a value is always shown);
   authors as a family/given list; per field its origin (from the file, fetched online, typed by
   you, suggested by the assistant) and "Mark verified" / "Undo" (`source.verify`), or "not saved
   yet" when changed; missing core elements per kind in words; a live reference preview in the
   project's required style (or any style) with the in-text form.
2. **Detected, never invented.** A PDF's document properties (title, author) are read by PDFium
   in the extractor child (`extractor::DocMeta`, length and control characters checked) and kept
   per file (project migration `asset_doc_meta`, version 21 on this branch). `source.detect
   {asset_id}` also finds the first DOI (form checked) and ISBN (check digit) in the file's text,
   with the page. Nothing is written: each value is offered with where it was found ("the file's
   document properties", "page 1 of the file's text"); authors show the file's words and how
   Folio reads them by one stated rule (`;`/` and `/` & ` separate people; "Family, Given" as
   written; else the last word is the family name). Using a value fills the form; on saving,
   `source.create` / `source.update` name it in `from_file`, and the core detects again and
   records it as `file` origin (unverified) only if the value is exactly what the file gives,
   otherwise refuses in words. Unchanged values keep their origin and check.
3. **`reference.preview {style, kind, fields}`** formats unsaved details with `crates/cite` and
   returns the style's missing fields, the kind's missing core elements and any value that would
   be refused (then no preview is drawn). Nothing is stored.
4. **Claims panel** (`ui/src/app/ClaimsPanel.tsx`, moved out of `App.tsx`). Every link is said in
   words with both ends: on claim X pointing at Y, "Y supports / challenges / qualifies X", and
   "X rests on Y" (X follows from Y, as `ClaimRelation::RestsOn` documents). "Link…" picks what
   bears on the claim (another claim or accepted evidence) and how, and shows the sentence before
   it is added (`claim.link`). The assistant's links are dashed, say they count for nothing until
   accepted, show its reason, and are accepted or rejected with a required reason
   (`claim.decide_link`); rejected links are counted, kept in the record. "Change kind" and
   "Accept the suggested kind" (`claim.set_kind`; the core still refuses a quotation not matched
   word for word). "Withdraw" asks first and says the claim stays in the record; withdrawn claims
   are listed apart.
5. **Source map counts figure credits.** A figure placed in the paper credits its `sourceId`
   (direct) or, without one, its evidence's source (through evidence); either is a use of that
   source in the figure's section, so the source is no longer "not cited". The section's detail
   says "· N figures credited" beside its citation count.

## Consequences

- The journey now makes every source and claim link through the window; screenshot
  `70a-source-details-from-the-file` added, 70–94 retaken (axe colour-contrast 0 problems).
- The citation check still counts only a figure's `sourceId` (its credit is written from it);
  the map also follows a figure's evidence to its source. A figure placed before its source
  existed credits nothing until placed again.
- Not yet: detection for Word or HTML files, DOI lookups (online, out of scope offline), editing
  links (they are added, accepted or rejected, never changed), withdrawing a single link.

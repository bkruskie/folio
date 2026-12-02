# ADR-0048: Detecting source details in every imported format, and rare, recorded updates

Status: accepted (built). Extends ADR-0023 (research store), ADR-0027 (claims), ADR-0039 (source
notes) and ADR-0043 (source details). The owner: "We need to make sure we detect all of that…
being able to update those things is important, while it should barely happen."

## Context

ADR-0043 offered a PDF's title and author and a DOI/ISBN from its text. Students also bring Word
files, slides, spreadsheets, EPUBs, saved web pages, pictures, notes with front matter and
reference-manager exports; much of what a reference needs is declared inside those files.
Separately, a few records could not be changed at all (a claim link, a note's wording) or could be
changed silently (a verified source field).

## Decision

1. **New import types**: `.docx`, `.pptx`, `.xlsx`, `.epub`, `.html/.htm/.xhtml`, `.bib`, `.ris`
   (content checked on import: ZIP signature for the containers, UTF-8 for the rest). `assets` is
   rebuilt to widen its type list (project migration `detected_details`). Their text is read in
   the extractor child: Word paragraphs; PowerPoint slides and Excel sheets as pages; EPUB
   chapters in spine order; HTML as the words a reader sees (scripts, styles, head skipped);
   reference files kept as written.
2. **Detection in the child, every format** (`extractor::details`): PDF document properties and
   XMP (plain or Flate-compressed packets; `dc:*`, `prism:*`, `pdfx:doi`); Office `core.xml`
   / `app.xml`; EPUB OPF Dublin Core (creator roles, `file-as`, `urn:isbn`); HTML Highwire
   `citation_*`, `DC.*`, PRISM, OpenGraph/`article:*`, schema.org JSON-LD (incl. `@graph`,
   `isPartOf` issue/volume/periodical), canonical link, `<title>`, byline; pictures' EXIF
   (Artist, Copyright, DateTimeOriginal, XP tags), XMP, IPTC-IIM, PNG text chunks, WebP chunks;
   Markdown/text YAML front matter and Pandoc title blocks; JSON keys; BibTeX, RIS and CSL-JSON
   entries (each listed on its own). Clues in the **first page** of the stored text — first DOI,
   arXiv id, PMID/PMCID, ISSN and ISBN (check digits), labelled volume/issue/pages lines and the
   journal before ", Vol", compact `47(2), 112–138`, labelled received/accepted/published dates —
   are taken in the parent from text already extracted (`text_clues`, no file is parsed there).
3. **Every value keeps its place and reliability**: `found_in` in words (property or tag, page),
   `page`, `raw` (a date as written when Folio normalised it), and `confidence` — high (declared
   for citing, or an identifier whose form/check digit is right), medium (general properties),
   low (a guess by a stated rule). Values from different places are all stored (`asset_details`);
   `source.detect` lists fields whose places disagree (`conflicts`) and never picks. Values Folio
   has no field for (ISSN, arXiv, rights, credit…) are shown for information; a value that would
   be refused as typed is shown but cannot be used.
4. **Defensive parsing**: own ZIP reader (central directory only; stored/deflate; per-part 32 MiB
   and per-file 192 MiB inflate limits; ZIP64 and encryption refused); own XML reader (DOCTYPE
   skipped whole, only predefined and numeric entities decoded, depth 64, 400k elements, 16 MiB);
   lenient HTML scanner (32 MiB, 1M tags, values ≤ 4,000 chars, ≤ 32 JSON-LD blocks of 512 KiB;
   serde_json's recursion limit); picture segments and IFD entries capped; details ≤ 300 per
   file, values ≤ 1,000 chars, entries ≤ 5,000. No network anywhere.
5. **Suggestions only**: `from_file` now accepts any detected place's value for a field;
   `source.create` takes `from_reference {asset_id, index}` — fields equal to the entry are
   recorded as from the file, changed ones as typed; entries already in the project are marked.
6. **Backfill**: `asset_detection` records when (and by which detector version) a file was read.
   When the project opens, files not read by the current version are queued as `asset.detect`
   tasks; the job reads the stored original (hash-checked) in the child in `detect` mode (no text
   extracted again, so locators never move) and replaces only detected values. `source.look_again`
   (student) asks for a fresh read. Sources are never touched. PDF properties kept by ADR-0043
   are carried over by the migration.
7. **Rare, recorded updates** (UI behind a "⋯" menu):
   - `claim.withdraw_link {reason, replace_with?}`: a link is withdrawn with a reason and kept
     (`withdrawn_at`, `withdraw_reason`, `replaced_by`; a trigger keeps it fixed afterwards and
     requires the reason); changing a relation is a withdrawal plus a new link in one step.
     Withdrawn links stop counting for standing, citation checks, maps and provenance, and are
     listed under the claim.
   - `source_note.edit`: a note's earlier wording is kept in `source_note_versions` (never changed
     or deleted); a trigger refuses a new wording unless the replaced one is the latest kept
     version; removed notes stay as they were. Notes show "(changed)" and their earlier wordings.
   - A verified source field cannot be changed by `source.update`: the student takes the check
     back first (`source.verify` with `verified: false`), then changes it; both events stand in the
     record. `source.history {source_id}` reads every change from the hash-chained record.

## Consequences

- Project migrations `detected_details`, `claim_link_withdrawal`, `source_note_history`.
- Not yet: macros in BibTeX (`@string`) are not expanded; XMP inside PDF object streams is not
  found; old-style `.doc`/`.ppt`/`.xls`, ODF and audio/video are not imported; dates written
  `03/04/2020` are ambiguous and give nothing; detection of a scanned PDF's clues uses its OCR
  text (marked OCR elsewhere, not per clue).

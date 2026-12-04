# ADR-0067: The Source Manager, the citation-style change preview, and reading made visible

Status: accepted (built). Extends ADR-0032 (citation styles and the six-step check), ADR-0043 and
ADR-0048 (source details and detection), ADR-0039 (highlights and notes) and ADR-0065 (the ribbon's
hooks `openSourceManager()` and `requestStyleChange()`). Numbered 0067 because the comments work
may take 0066; the integrator renumbers.

## Context

The owner asked for three things. First, a full window like Word's Manage Sources, but better:
every source with its checks, where it is used, its evidence and its reading, with duplicates,
several sources checked at once, and reference files in and out. Second, a way to see what a
citation-style change will do before it happens. Third, highlighting and reading that the student
can see and the record can show, without ever passing off time with a source open as time spent
reading.

## Decision

1. **Source Manager** (`ui/src/app/sources/SourceManager.tsx`). It opens from Research › Sources,
   that group's ↘, References › Citations › Manage sources, File › New and File › Export.
   - **Read in one query.** `sources.manager {style?}` (`domain::sourcemgr::manager`) returns each
     source with:
     - its year;
     - the six steps (steps 3–5 are the least finished state over the source's citations in the
       check; an uncited source "waits"; steps 2 and 6 come from the source and the style);
     - where it is used (citations and credited figures, each with its paragraph's first words);
     - its accepted evidence;
     - the date of the latest recorded reading action;
     - its file.
   - **A real grid.** `<table role="grid">` with one Tab stop and arrow keys, Home/End, Ctrl+Home
     and PageUp/PageDown. Enter uses a cell's control, Space ticks its box, and Esc leaves a cell's
     controls. Headers are sort buttons with `aria-sort`. It filters by words, by kind and by what
     needs doing (details to check, not cited, possible duplicates, with a caution). axe finds 0.
   - **The side pane** shows the chosen source's actions (Read, Edit details, Details beside the
     file, Cite at the caret, Merge with…), its six steps in words, where it is used (each place
     goes to its paragraph), and its reading summary.
2. **Duplicates are offered, never merged by Folio.** `likely_duplicates`:
   - The same DOI (without its resolver prefix, case ignored) counts.
   - The same ISBN counts, with ISBN-10 converted to ISBN-13. Between chapters it counts only
     when the titles are also similar, since chapters share their book's ISBN.
   - The same title counts, or a title sharing at least 80% of its words (folded, little words
     dropped) by the same first author, when the years agree.
   - Two different DOIs are never offered: an erratum or a reply is another work.

   **`source.merge`** is the student's only (`MergeSources`, with both revisions seen):
   - The kept source takes the fields the student ticks, and only fields it lacks. Taken fields
     keep their origin but are unchecked again.
   - The kept source also takes the file when it has none.
   - Evidence is re-pointed. So are concepts' sources.
   - Every paper's citations and figure credits are re-pointed. Each changed paper gets a new
     version (`document.sources_merged`, through `documents::write_rewritten`), so its record and
     its integrity check stay whole.
   - Sources that were merged into the merged one follow it.
   - The merged source is kept, marked in `source_merges` (never deleted; only its kept source may
     change later). It drops out of `research::sources()`, and therefore out of reference lists
     and checks.
   - Looking up a file's source (evidence, figures, Glass Screen) follows a merge
     (`sourcemgr::SOURCE_OF_ASSET`).
   - Both records' histories read it: `source.merged` on the kept one, with the counts, and
     `source.merged_into` on the other. Capture records stay sealed.
3. **Several checked at once.** The check dialog lists every unchecked detail of the chosen sources
   with its value. Nothing is ticked for the student. Each source is then marked with the existing
   `source.verify`, one after another, and a failure says how many were marked before it.
4. **Reference files.**
   - **Import** is the existing file import. BibTeX, RIS and CSL-JSON entries are added through
     `source.create {from_reference}` (ADR-0048).
   - **Export** goes through `crates/cite::exchange`, which writes:
     - BibTeX (biblatex-compatible, escaped, organisations braced, unique keys);
     - RIS (pages split SP/EP, dates with slashes);
     - CSL-JSON (date-parts, literal names);
     - the formatted reference list.

     Each writer is the inverse of Folio's own reader (`extractor::details`). A domain test writes
     five kinds of source in all three formats and reads them back field for field. Before
     exporting, Folio says what a format cannot hold (a handle, some kinds of source).
   - `sources.export` shows the text, and the host's `export_sources_dialog` writes the file where
     the student chooses. The window never names a path.
5. **"Change citation style" preview** (`StyleChangeDialog.tsx`). It opens from References ›
   Citations ↘, and every Style ▾ choice goes through `requestStyleChange()`.
   `citations.style_preview {document_id, style}` (`domain::stylechange::preview`) reads the paper
   as the export does, and lists:
   - every in-text citation before → after, formatted with `crates/cite` exactly as the export
     joins them. Each one is a button to its paragraph.
   - every reference before → after (IEEE numbered by first citation);
   - the count of places that change;
   - what the new style needs that sources lack, in the engine's words, and quotations cited with
     no page;
   - **citations typed by hand**, found by stated patterns only: "(Author[ et al.| and B| & B],
     Year[, p. N])" and "Author (Year)". Month names and words like Table are excluded. Candidate
     sources are those whose first author and year match. The student links each one they confirm
     (`document.link_typed_citation`). The core finds the same words at the same place again and
     replaces only them with a citation node, keeping a typed page as its locator, and the paper
     gets a new version.
   - layout changes, by key (reference heading, first page, citation form, heading levels, page
     header). Chicago notes and bibliography is not a paper style, and the window says Folio
     writes it on export.

   Apply runs `document.change_style`. The change is recorded in `style_changes` (never changed or
   deleted) and as `citations.style_changed`, with the style it replaced. The finished dialog
   offers "Switch back". Changes that rewrite the open paper go through the paper's
   `rewrite(run)` hook: the paper is saved first, the core sees the revision, and the paper is read
   again, so no edit is lost and there is no conflict.
6. **Highlight meanings.**
   - A fifth colour, lilac, is added. Project migration 37 rebuilds `highlights` to widen its check,
     with the same triggers.
   - The defaults are key point (gold), agree (sage), disagree (rose), question (sky) and
     definition (lilac). The student renames any of them per project (`highlight.meanings.set`,
     recorded in their words), and an empty name goes back to the default.
   - The source viewer's swatches are named by meaning.
7. **Reading summary and research timeline.**
   - `source.reading {source_id}` returns times opened, the pages viewed (as ranges, of the
     total), kept highlights by colour, notes, evidence by kind, claims resting on it, where it is
     used, and the first and last recorded dates. It also says whether recording was ever paused.
     The summary appears in the Source Manager and in source details.
   - `research.timeline {source_id?}` returns the moments when sources were opened, pages viewed
     (one moment per source per day), highlights made, notes written, evidence taken and concepts
     defined from a source. Each highlight made evidence and each piece of evidence lists what it
     fed: the claims resting on it and the paragraphs citing it, directly or through those claims.
     The newest 2,000 are kept. It is exposed for the learning review and the instructor overview.
   - The wording is always counts and dates of recorded actions: "time with a source open is not
     counted as reading".

## Consequences

- **Data and commands:**
  - Project migration 37 `source_manager` (highlights rebuilt, `highlight_meanings`,
    `source_merges`, `style_changes`).
  - Commands `source.merge`, `highlight.meanings.set`, `document.change_style` and
    `document.link_typed_citation`, all for the student only, each with a reviewed row in
    `policy_audit.rs`.
  - The Tauri command `export_sources_dialog`.
- **Tests:**
  - Domain: duplicates, merge re-pointing and recording, the preview with typed citations, link
    and change and switch back, the BibTeX/RIS/CSL-JSON round trip, and meanings, reading and
    timeline.
  - Units in `cite` and `sourcemgr`.
  - UI: grid keyboard, merge, check, export, preview and apply/switch back, all with axe.
  - `ribbon.mjs` now opens the manager from Research › Sources and its ↘, and the preview from
    References › Citations ↘ (0 findings).
  - Scenario 21.
- Research › Sources opens the manager. The sources panel is View › Sources panel, and the e2e
  helpers use it.
- **Not yet:**
  - A merge when both sources have files leaves the merged file without a source of its own in
    the sources panel (its evidence and future evidence go to the kept source).
  - A narrative typed citation ("Okafor (2021)") becomes a parenthetical citation, and the window
    says so.
  - BibTeX loses dictionary, encyclopedia, image, personal and social-post kinds, and every format
    loses handles; the window says so before exporting.
  - Undoing a merge.
  - The timeline is not yet drawn in the learning review or the instructor overview (the query is
    there).

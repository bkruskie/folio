# ADR-0063: Search everything in a project, search across projects, whole-article encyclopedia search and pictures, Word 97-2003 import

Status: accepted (built). Extends ADR-0026 (search projection, T3.6), ADR-0052/0055 (Reference
panel, ZIM files read in the extractor child), ADR-0045/0048 (extractor sandbox, source details).
Numbering: written as 0062 on the `agent/search` branch and renamed 0063 because the concepts
branch took 0062; the integrator renumbers migrations (project 34/35, app 15) on merge.

## Context

Search covered only source text, by passage. A student who remembers a phrase but not where it
was (their paper, a note, a claim, a comment, an AI answer, a code run's output) had to look in
each place. Students with several projects could not search across them. The encyclopedia index
held only each article's opening (3,000 characters), and article pictures were dropped. Legacy
Word `.doc` files could not be imported, and `.odt`/`.rtf`, though offered by the import dialog,
were refused by the asset table's type list (its CHECK was last widened before they were added).

## Decision

### 1. One search across the project (`domain::find`)

* **A projection, not a record.** `find_rows` (kind, record, part, source, asset, person, time,
  own/AI flags, place as JSON) + `find_fts` (FTS5, `unicode61 remove_diacritics 2`, prefix
  indexes 3 and 4), written only from the project's own tables and rebuildable at any time
  (`find::rebuild`, the existing `search.rebuild` host command rebuilds both indexes). Source text
  stays in the passage index (`search_index`, now also with prefix indexes), so 20,000 pages are
  not indexed twice.
* **Kept current by the dispatcher**: `FindProjection` collects the record ids named by a
  dispatch pass's events and rewrites each once in `flush` (a message names its session; a paper
  rewrites its blocks and appends the text new versions had). A test checks that following events
  gives exactly what a rebuild gives. An index built by an older Folio is rebuilt on open.
* **What is indexed**: the paper by block (`segmentId`), the text the paper's blocks had in earlier
  versions (from `segment_history`, each distinct text once; shown only when asked and never when
  equal to the text now), notes, highlights, evidence and quotations (rejected ones left out),
  claims (withdrawn left out), comments with replies (dismissed left out), concepts, questions,
  learning entries, source details, captured pages (their text is listed under captures), AI
  conversations (every message, labelled AI; the assistant's flagged `ai`) and code runs (code and
  output, capped at 20,000 characters).
* **Matching**: words anywhere; `"quoted words"` as a phrase; `word*` and the last word typed (3+
  letters) as a prefix; accents and case ignored. Nothing typed is FTS syntax (every term quoted).
* **Ranking**: BM25 within a group, the student's own material weighted ×1.5; groups in a fixed
  order with the student's own first (paper, notes, highlights, evidence, claims, comments,
  concepts, questions, learning; then source text, source details, captures, AI, code, earlier
  versions).
* **Filters**: kind, source (asset or source id), person (the first actor in the record:
  `psn_…`, `student`, `assistant`; the paper is shared text and has no person), date range,
  earlier versions. Each group has its true total; the best 8 (up to 50) hits are shown.
* **Exact places**: every hit carries where it opens: asset + page + characters, document +
  segment (+ revision), session, record.
* **Speed**: the passage index counts without reading text, ranks by rowid and score only, and
  reads snippets and places for the hits shown. `crates/domain/tests/find.rs` benchmarks 200
  sources × 100 pages × 250 words (5 million words) with notes, evidence, a 400-block paper and
  500 claims: the slowest query's median was 65 ms in a debug build (common word 23 ms, two
  common words 52 ms, prefix 36 ms, phrase 12 ms). Target 150 ms. The full run is
  `#[ignore]`d (about 5 s); a 2,000-page run is always on.

### 2. Across projects, from the library

Opt-in per project (`project.search.share`, app scope, student only, recorded; app table
`library_search`). `library.search` opens each included project's database **read-only** (never
migrated, hardened, busy timeout), searches papers, source details, source text and captures,
and matches project names (case and accents ignored). Nothing is copied between projects; a test
checks the database file is byte-identical after a search. A project last opened by an older
Folio is searched by its sources only, and says so.

### 3. Encyclopedias: whole articles and pictures

* The opening-words index now stores each article at its place in the file (rowid = place + 1);
  `reference.pack.fulltext` queues a background task (`reference.zim_fulltext`, Extract class)
  that asks the extractor child (`zim_texts` mode, file handle, limits) for whole articles in
  batches of about 16 million characters, each article cut at 200,000 characters, and replaces
  the openings in place. Progress is the task's; it can be cancelled from the task list between
  batches and continues where it stopped; it stops at 2 billion characters per encyclopedia
  (`capped`). The coverage line says how far it has come. An index from an older Folio is made
  again first (in the child).
* Pictures: `html_sections` lists `<img>` stored in the file (also in infobox tables; not icons
  under 40 px, not inside scripts or navigation; at most 60), resolved like links. Links out of the
  file are never pictures. `reference.article.picture` asks the child (`zim_picture`) to decode
  PNG/JPEG/WebP with the image limits and draw it again as PNG ≤ 640 px; the parent checks the PNG
  signature and size. GIF and SVG are refused in words. Nothing is fetched from the network.

### 4. Word 97-2003 `.doc`

`cfb` (MIT, already in the tree through Tauri's `infer`) opens the compound file; Folio reads
Word's own format in `extractor::worddoc` from [MS-DOC]: FIB → `ccpText` and `fcClx/lcbClx` →
piece table in `0Table`/`1Table` → 8-bit (Windows-1252) or UTF-16 pieces. Paragraph and line
ends become new lines, cells tabs; field codes are dropped and their results kept; object
anchors dropped. Properties from `SummaryInformation`/`DocumentSummaryInformation` become source
details (medium/low confidence). Encrypted and Word 95 files are refused with a reason; macros
are never read, only noticed; every length is checked against its stream; text capped at 20
million characters. A fuzz test damages a generated file 3,000 ways: no panic. Project migration
35 widens `assets.media_type` to `.odt`, `.rtf` and `.doc`.

### 5. Window

`Search everything in this project…` (Ctrl/⌘+Shift+E, command palette, `SearchPanel.tsx`): a
dialog with filters, groups with headings and totals, highlighted snippets (`<mark>`), AI badge,
the count announced politely, arrow keys from the box through the results, Enter/click opens the
exact place. The library shows `LibrarySearch.tsx` with the choice of included projects. The
Reference panel shows article pictures with their alternative text and offers "Index whole
articles". Styles use tokens only (`search.css`).

## Consequences

* Two more indexes per project database (student material is small; source text is not
  duplicated). The passage index is rebuilt once by the migration to gain prefix indexes.
* Person attribution comes from the record's first actor; group contributions per segment remain
  in provenance, not in search.
* Not done: headers, footnotes and comments of `.doc` files; `.xls`/`.ppt` 97-2003; GIF/SVG
  pictures; searching earlier versions across projects; the e2e scenario
  `ui/e2e/scenarios/18-search-everything.mjs` was written but not run here (it needs the built
  bridge).

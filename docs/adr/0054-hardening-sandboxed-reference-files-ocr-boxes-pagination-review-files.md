# ADR-0054: Hardening — reference files only in the sandbox, encyclopedia full text, OCR word boxes, live pagination, ODT/RTF, review without import

Status: accepted (built). Revises ADR-0052 §3–4 and extends ADR-0034, ADR-0047, ADR-0053 (R4, R7).

## Context

ADR-0052 parsed dictionary packs (SQLite) and Kiwix ZIM files in the main process, and had no
full-text search or links in encyclopedia articles. ADR-0053 left OCR crops at the whole picture
and review mode needing a project in the library. ADR-0047 left the editor without pages and
section columns. Students also hand in OpenDocument and Rich Text files.

## Decision

1. **Packs and ZIM files are parsed only in the extractor child.** `runtime::run_limited_file`
   hands the child an opened file as stdin (`folio --extract --file <request>`); the child never
   opens a path. Modes: `pack_verify` (the SQLite file loaded into memory read-only with
   `sqlite3_deserialize`, schema/integrity/manifest/content hash checked, ≤ 512 MB, ≤ 5 M
   entries; the answer is the manifest and every row), `zim_index` (the file's MD5 checksum on
   install, metadata, every title with redirects resolved — cycles and dangling redirects left out
   and counted — and each article's opening 3,000 characters for up to 40,000 articles / 2 GiB
   decompressed, clusters read in file order), `zim_article` (one article as text with its links
   and the file's UUID). The main process re-checks pack rows and writes **its own copy** with the
   publisher's exact rows and manifest (same fingerprint); for a ZIM it writes **its own index**
   (`<data>/reference/index/<id>.sqlite`: titles + FTS5) and compares the UUID of every article
   answer with the installed fingerprint (a swapped file is refused). Indexes missing for files
   installed earlier are built on first use. Limits: cluster ≤ 128 MiB decompressed (xz and zstd
   bombs stop there), redirects ≤ 8 with cycle detection, child output and time scaled to the
   file; on Linux every `run_limited` child now has `RLIMIT_DATA` = its memory limit.
2. **Full-text search** in Folio's own index (SQLite FTS5, `unicode61 remove_diacritics`,
   bm25 with titles weighted, the last word a prefix, every word required, query words only — no
   operators); snippets mark matched words. The Reference panel lists "Titles" and "Articles that
   use these words" and says what the index covers (a very large file is covered by title for all
   articles and by words for the first 40,000). The ZIM's own Xapian index is not read: no
   permissively licensed pure-Rust reader exists.
3. **Links inside articles**: relative links resolved against the article's path (old `../A/`
   style too), kept only when the file has that article, as character spans of a paragraph
   (`ArticleSection.links`). Following one opens it; Back returns along the trail.
4. **OCR word boxes**: Tesseract is run with `tsv`; the text is built from its words (spaces,
   line breaks, blank lines between paragraphs) and each word keeps its characters in the source
   text and its box as fractions (project migration 30, `ocr_words`, per page; pages joined after
   others are shifted). `evidence.ocr_crop` cuts the quotation's line(s) out of the picture or
   page in the child (box of the words + half a line of margin); the compare view shows it first,
   with the whole picture on request; files read earlier say they have no boxes. `ocr.region_words`
   names the words (and characters) of the text a Glass Screen region covers. A Tesseract that
   does not answer in TSV gives text without boxes.
5. **Live pagination**: `document_pages` (async Tauri command, also in the bridge) lays the
   editor's current paper out with the PDF export's own engine (pictures given their stored sizes
   as blank samples, never decoded) and returns where each page begins: passage, fraction of its
   printed text, after-a-non-passage flag, printed number, columns. The editor draws a dashed
   boundary with the page number at the nearest word (fonts differ slightly: close, not exact,
   said in the status line), asks again a moment after typing stops (longer for long papers).
   Sections with columns are drawn as columns: the paper is a column container with the widest
   section's count, and blocks of narrower sections span it (`column-span: all`; a paper mixing
   two- and three-column sections shows both at the wider count).
6. **OpenDocument text and Rich Text** are importable (`.odt`, `.rtf`): ODT from `content.xml`
   in order (the XML reader now keeps mixed content in order; tracked deletions, comments,
   footnote bodies and frames left out), details from `meta.xml` (initial creator as author, not
   the last saver); RTF by Folio's own reader (destinations skipped, `\uN` with fallback, cp1252,
   other code pages noted, `\info` for details, depth and `\bin` bounded). Legacy `.doc` is not
   read: no permissively licensed pure-Rust reader exists.
7. **Review a `.folio` file without bringing it in** (`review_package_dialog`, "Review a .folio
   file (read-only)…"): verified like any package, unpacked under its own id with a
   `.review-only` marker, attached in review mode, never registered, nothing recorded; the copy is
   removed when the review ends (close, open another, quit) or on the next start. A project
   already in the library under that id is not touched (the review is refused, with what to do).
8. **Writing panel**: clicking an issue brings its own underline (or, for information, its
   passage) into view; the old code scrolled the passage's parent for issues at a passage's start.

## Consequences

- New: project migration 30 (`ocr_words`); queries `reference.article.fulltext`,
  `evidence.ocr_crop`, `ocr.region_words`; Tauri commands `review_package_dialog`,
  `document_pages`; contracts `ArticleLink`, `ArticleTextSearch`, `ArticleTextHit`,
  `PageLayout`, `PageStartView`; `extractor::{zim, pack, rtf}`, `reference::zimindex`.
- `reference` no longer depends on `ruzstd`/`md-5` (moved to `extractor`); `extractor` gains
  `rusqlite` (feature `serialize`) and `sha2`.
- Not done: Xapian full-text, pictures in articles, `.doc`, line-exact (rather than
  word-nearest) page boundaries.

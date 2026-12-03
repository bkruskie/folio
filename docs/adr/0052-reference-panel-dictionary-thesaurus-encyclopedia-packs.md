# ADR-0052: Reference panel: dictionary, thesaurus, encyclopedia packs, slang look-ups and citable entries

Status: accepted (built, first slice). Extends ADR-0023 (research store), ADR-0029 (Capture),
ADR-0030 (strict isolation), ADR-0032 (citations), ADR-0050 (lexicon).

## Context

The owner wants an up-to-date dictionary, encyclopedia and thesaurus, and access to contested,
recent slang (Urban Dictionary) for papers that study language. Folio's code is MIT, its
libraries must be MIT-compatible, it is offline-first, and it has **no HTTP client** (ADR-0030,
proven by `app/tests/network.rs`). Reference data under other licences may only be optional,
separately distributed packs whose licence and attribution Folio shows.

## Decision

1. **New crate `crates/reference`** (MIT; deps: `lzma-rs`, `ruzstd`, `md-5`, all MIT/Apache, pure Rust).
   - **Built-in dictionary and thesaurus**: Princeton WordNet 3.1 (WordNet licence, kept in
     `data/LICENSE-WordNet.txt`), derived offline by `data/build_wordnet.py` into
     `data/wordnet.tsv.xz` (4.6 MB, 117,791 meanings), read on first use. `define`: WordNet's
     "morphy" (exception lists + regular endings), meanings per part of speech with examples,
     subject group, register/region/topic labels (WordNet's usage, region and topic domains:
     colloquialism, slang, trope, disparagement, United Kingdom…), synonyms, antonyms (direct and,
     for satellite adjectives, through their head), broader/narrower/similar/related words;
     inflections and US/UK spellings from Folio's SCOWL lexicon (`prose`), only forms the word
     list knows; near spellings when nothing is found.
   - **Thesaurus for the paper** (`thesaurus`): reads the selected word in its passage with
     Folio's tagger (`prose::context`, new and read-only), groups synonyms by meaning, writes each
     in the word's form and capitalisation ("ran" → "operated"), and gives cautions in words:
     another meaning of a polysemous word, another part of speech than in the sentence (not
     applicable), informal/regional labels, rare or unknown words, phrases, close-not-same
     meanings, US/UK spellings, a form Folio could not write. **Inside a quotation or block
     quotation nothing can be applied** (refusal stated; the UI disables every option and
     re-checks the words before replacing).
2. **Origin `thesaurus`**: `ChangeOrigin::Thesaurus { word, replacement, sense }` (validated by
   the core), `WritingOrigin::Thesaurus` in the contribution timeline: a dictionary choice by the
   student, never AI.
3. **Dictionary packs (`.folio-dict`)**: a SQLite file with `pack_manifest` and `entries` only
   (anything else, triggers included, is refused; opened read-only, `trusted_schema=OFF`).
   Manifest: format, id, name, version, licence, attribution (required), licence URL, language,
   publisher, source, entry URL template, data date, entry count and `content_sha256` (SHA-256
   of every entry in order). Fingerprint = SHA-256 of the manifest, shown to the student. Install
   copies the file into `<data>/reference/packs/`, verifies the copy (integrity, manifest, count,
   content hash) and only then records it. Honest limit: without a signing key this proves the
   file is unchanged since its manifest was written, not who wrote it; the fingerprint is what a
   publisher states beside the download. **Wiktionary** packs are made by the committed converter
   `data/build_wiktionary_pack.py` from kaikki.org's JSONL extract (CC BY-SA 4.0/GFDL; labels such
   as slang, informal, dated, regional, Internet; examples with their dated references; etymology).
   No Wiktionary data is committed; a small sample written for Folio (`tests/data/`) proves the
   script and the Rust reader agree. Entries that are only misspellings never count as known words.
4. **Encyclopedias = Kiwix ZIM files**, read by Folio's own reader (`zim.rs`): versions 5–6, old
   (`A`) and new (`C`) namespaces, plain/xz/zstd clusters (decompressed size capped at 128 MiB),
   redirects, metadata, title search (`X/listing/titleOrdered/v1` or the header index; no
   full-text search), articles as text sections (scripts, styles, tables, footnote markers and
   edit links dropped), and the file's own MD5 checksum, checked at install. ZIM files are read
   where they are (too large to copy); Folio notices if the file moves or changes size and
   checks its UUID on opening. The licence is the file's `License`, or CC BY-SA 4.0 for a
   Wikimedia file (by its name or creator), else "not stated". The article's revision is shown as
   unknown unless the file records one; the snapshot date is the file's `Date`.
5. **Online (Urban Dictionary, Wiktionary, Wikipedia, pack download pages)**: Folio builds the
   address from the term only and the student's own browser opens it (`reference.online.open`,
   recorded as `reference.online.requested` with service, term and address; **refused while
   strict isolation is on**). Folio itself still connects to nothing and gains no HTTP client.
   Urban Dictionary has no open licence for its definitions and its terms page could not be read
   from the build environment, so Folio neither bundles nor fetches it; the student keeps the page
   with Folio Capture and cites it. Results carry "crowd-sourced, informal and contested: cite
   with care". Pack "downloads" are the same: the page opens in the browser, then "Install from a
   file".
6. **Citing**: new source kinds `dictionary_entry` and `encyclopedia_entry` and field `edition`
   (edition, version or revision). `reference.cite` (host) writes a text copy of what Folio
   showed (with licence, attribution, address, data or snapshot date and the date kept), imports
   it like any file (so quotations become evidence with exact places) and creates the source with
   the details the data gives (origin "from the file", unverified). `crates/cite` formats them:
   APA 7 (`Title. (Date). In *Work* (edition, p.). Publisher. URL`, "Retrieved … from" for undated
   entries), MLA 9 (`“Title.” *Work*, edition, Publisher, Date, URL. Accessed …`), Chicago 17
   (`*Work*, s.v. “title,”` in notes and bibliography) and IEEE (`“Title,” in *Work*, …
   Accessed: … [Online]. Available: URL`). Extractor maps CSL `entry-dictionary`/`entry-encyclopedia`
   and RIS `DICT`/`ENCYC` to the new kinds, and reads `edition`/`ET`.
7. **Spelling**: per paper, the student may let an installed dictionary pack's words count as
   known (`reference.pack.spelling`, project migration 28, recorded); spelling issues for words
   the pack has are then dropped, in the live check and in recorded checks. Off by default.
8. **Records**: app migration 12 `reference_packs` (view, file, fingerprint); events
   `reference.pack.installed` (name, version, licence, fingerprint, file name, never a folder),
   `reference.pack.removed`, `reference.online.requested`, `reference.pack.spelling_on/off`.
   `reference.pack.install` is host-only (paths come from the native dialog).
9. **UI**: Reference tab in the right panel (search; dictionary and thesaurus; each pack's
   entries with labels; encyclopedia titles and articles; online buttons with cautions, disabled
   under strict isolation; "Keep as a source"; attribution on every entry), Packs screen
   (installed packs with licence, attribution, data date, entries, file, fingerprint, problems;
   remove with a confirmation; per-paper spelling switch; WordNet's licence; where to get packs),
   "Synonyms" in the paper toolbar and Shift+F7, "Look up" on a source selection. Icons from
   lucide, colours by token only, axe-clean, every control labelled.

## Consequences

- The decision to keep Folio without an HTTP client stands; in-app downloading and fetching
  (Wiktionary's API, pack downloads with progress) would need an owner decision to add one (and
  to update `app/tests/network.rs`).
- ZIM articles and packs are parsed in the main process (bounded, pure Rust), not in the
  extractor child; moving them there is a follow-up. **Done in ADR-0055** (child only; full-text
  index and links inside articles too).
- Not yet: pack signing keys, pictures in articles,
  other languages' WordNets, Open English WordNet (CC BY 4.0) as a fresher built-in.

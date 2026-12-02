# ADR-0044: The originality check — exact, explainable, judged from the record

Status: accepted (built, first slice).

## Context

The owner wants Folio to be better than Turnitin at integrity by being exact, explainable and on
the student's side, offline, against the student's own project files (no remote database), and
never by style-based "AI detection" or invented percentages. Folio already found quotations word
for word (`research::quote_found`), recorded where each passage's words came from (ADR-0031,
segment origins), which AI suggestions went into the paper (ADR-0035), and the citations in the
paper (ADR-0032). What was missing: comparing the paper's own words with the sources.

## Decision

1. **Matching engine** (`domain::originality::engine`, pure and deterministic).
   * Words are normalised before comparing: typographic forms (curly quotes, dashes, ligatures,
     full-width letters, odd spaces, zero-width characters, soft hyphens) mapped; lower case;
     accents folded; Cyrillic/Greek look-alike letters inside Latin words read as Latin; a hyphen
     between letters joins them, also across a line break (PDF hyphenation), on both sides.
     Every word keeps its exact bytes in the original.
   * **Exact / near-exact:** runs of ≥ 5 equal normalised words via a word 5-gram index, extended
     to full length, longest first, each paper word in one run. *Exact* when the two spans are
     equal by Folio's quotation rule (whitespace runs, typographic forms and line-break hyphens
     aside); otherwise *near-exact*, with the words that differ in form marked.
   * **Close paraphrase** per sentence with ≥ 6 content words (stop words out, a light stemmer):
     the stretch of each file holding most of the sentence's stems (sliding window of
     1.5 × content words + 3), then `shared` (multiset by stem) and `in_order` (LCS). *Edited
     copy*: shared ≥ 80 % and in_order ≥ 80 % of shared; *patchwriting*: shared ≥ 60 % and ≥ 5.
     A sentence already ≥ 80 % covered by long exact runs is not re-compared; a paraphrase match
     must add ≥ 5 shared words beyond its exact runs. The measure is stated in words on every
     match ("11 of the sentence's 14 content words …").
   * Corpus: every project file with text (`asset_segments`, joined with their page/line places)
     and the student's other papers. No synonym list: a paraphrase that changes nearly every word
     is not found, and the report says so.
2. **Judgement from the record**, in this order: another paper of the project → *own writing*;
   quoted (quotation marks or a block quotation, ≥ 80 % of the words) and cited → *quoted and
   cited*; exact/near-exact runs under 8 words or ≥ 60 % made of the bundled common academic
   phrases → *common phrase*; words that arrived through an accepted AI suggestion (found in the
   suggestion's text) or a paste (external, or of saved evidence) → *AI or paste*; quoted, not
   cited → *quoted, not cited*; cited, not quoted → *cited, but too close*; else *not cited*
   (with "this file has no source record yet" or "you cite it elsewhere" when true). A citation
   covers a match when it names the source (directly, through cited evidence, or through a
   cited claim's accepted evidence) in the sentences the match touches, or is the paragraph's
   next citation. Each judgement has plain words and a fix (quote, cite, paraphrase further —
   with a "How to paraphrase" learning note). Folio never rewrites.
3. **Report** (`OriginalityReport`, `originality.report`): words per category, each word counted
   once under the most serious category covering it, as shares of the paper's words; per source;
   every match with both texts, marks and the file's page/lines/characters; flags; what was
   compared and what was not (files without text); the measures; caveats ("not a measure of
   honesty", "Folio does not detect AI-written text"). No single score.
4. **Also flagged:** a citation whose page does not hold the matched words (evidence pages are
   file pages and compared exactly; a typed locator is compared as a file page and as counted
   from the source's first printed page); a quotation that is not word for word in the source it
   cites (ellipses and square brackets allowed) — with the diff when a near match exists — also
   added to the citation check's findings (`quotation_not_word_for_word`); a picture from a
   source placed without a credit, or a picture with no source record.
5. **Incremental, in the task queue.** Raw matches are cached per passage
   (`originality_cache`, key = engine version + files' fingerprint + other papers' fingerprint +
   the passage's text); the files' index stays in memory while the files are unchanged. Every
   accepted `document.save`/restore queues `originality.check` (Io class, one waiting per paper);
   the window can ask too. Budget test: a 5,088-word paper against 20 files × 30 pages (270,000
   words) runs cold in ~2.2 s in an unoptimised test build (budget 2 s for optimised builds,
   8 s unoptimised) and in ~40 ms after one passage changed. Reports and cache are derived data
   (project migration `originality`, version 22 on this branch), like the search index: not
   audited, recomputable, never evidence.
6. **Meaning-level matching** (`originality.meaning`): the embedding model assigned in Models
   (ADR-0041) compares each sentence of ≥ 8 words with every source passage (vectors cached as
   for retrieval); pairs at cosine ≥ 0.85 are shown in their own tab labelled with the model and
   never counted. Without a model it says so.
7. **Instructor report:** the stored report as a section of the project provenance report and
   as its own Markdown/HTML export with the record's fingerprint.

## Consequences

- The window has an Originality view (`ui/src/app/Originality.tsx`): counts, matches side by side
  with marked words, the paper with matches highlighted by category (label, tooltip and
  screen-reader words, never colour alone), per source, flags, meaning tab, instructor export.
  Journey screenshots 95–96 (axe colour contrast: 0 problems).
- Not yet: a synonym-aware measure, per-word (rather than per-passage) origins for pastes from
  outside Folio, checking against printed page numbers read from the PDF itself, and highlights
  inside the editor itself (the view is a read-only rendering of the saved paper).

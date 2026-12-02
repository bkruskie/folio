# ADR-0046: The writing checker

Status: accepted (built, first slice).

## Context

The owner wants Folio to help students write better than Grammarly does: offline, transparent,
and teaching rather than rewriting. The assistant (ADR-0033) is optional and probabilistic; the
checker must work without a model, give the same answer for the same text, explain itself, and
never change the paper on its own. It must never touch quoted words, and it should know what
Folio knows about evidence (citations, quotations).

## Decision

1. **Engine: a new crate `prose`**, fully offline and deterministic.
   - **Harper** (`harper-core` 3.2.0, Automattic, Apache-2.0, from crates.io; its curated English
     dictionary with US/UK/AU/CA/IN variants and its tagger models are bundled in the crate) is
     used for spelling (dictionary lookups and fuzzy suggestions) and, as a second "deep" pass,
     for its grammar rules (`LintGroup::new_curated`, with spelling and rules Folio replaces turned
     off). LanguageTool (LGPL, Java) and GPL code were not considered.
   - **Folio's own rules** (≈50, `prose::RULES`), each with a plain explanation and *why it matters
     academically*: grammar (a/an, its/it's, agreement, could of, then/than, affect/effect,
     less/fewer, comma splices, run-ons, fragments), punctuation and spacing, academic style
     (contractions, first person by style — off for APA 7 and IEEE, second person, informal words,
     vague "this/it", over-claiming, stacked hedges, wordiness, nominalisations, exclamation marks),
     consistency (US/UK spelling, hyphenation of the same term, abbreviations defined at first use,
     % vs percent, thousands separators, straight vs curly quotes, heading capitalisation — APA 7
     title case, other styles one pattern throughout, "et al.", APA's "&"), readability as
     information (long sentences, repeated openings, long paragraphs, passive share, a
     Flesch–Kincaid grade per paragraph shown as a rough guide only), and evidence checks tied to
     Folio (a statistic or quotation with no citation in the sentence, "studies show" without a
     citation, an uncited block quotation, a citation typed by hand).
   - **Quotations are never corrected**: any issue inside quotation marks or a block quotation is
     dropped unless the rule is about the quotation itself.
2. **Passes and speed.** The fast pass (Folio's rules + spelling + paper-wide consistency) runs
   per passage and is cached by passage text, so an edit re-checks one paragraph; the deep pass
   (Harper's grammar) runs after it, per passage, cached, in parallel on the computer's cores.
   Budget: a 5,000-word paper's fast pass < 300 ms from a cold cache (test
   `a_5000_word_paper_is_checked_in_under_300_ms`; Harper's crates are compiled with
   `opt-level = 3` in debug builds so tests measure realistic speed). Harper's full pass on 5,000
   new words takes about a second on two cores, which is why it is the second pass.
3. **In the editor.** The window sends its passages (citation U+E000, footnote U+E001, line break
   "\n" — one character each, so offsets are ProseMirror offsets) to the async Tauri command
   `writing_check` (off the window's thread; the core lock is held only to read settings).
   Underlines are decorations by category with a colour token and a distinct line style; a side
   panel lists issues, explains them and offers fixes. A fix is applied only by the student's
   click and is declared with the new origin `writing_check{rule}` in the passage history —
   distinct from `ai_inserted`. "Ignore once" hides one issue (rule + words + passage);
   "Turn off this rule" is per paper; "Add to dictionary" is per project; words appearing in
   the project's sources are accepted too.
4. **Records** (project migration `writing_checker`): `writing_settings`, `writing_ignores`,
   `writing_words`, `writing_checks` (append-only). Commands `writing.rule.set`,
   `writing.dialect.set`, `writing.issue.ignore`, `writing.word.add/remove`,
   `writing.check.record` (student only, audited). The record command makes the core check the
   *saved* paper and keep counts and issue keys per category, once per revision.
5. **Writing summary** (Project insights → Writing): per category, issues found, no longer
   flagged at the next recorded check, and fixed with an applied suggestion; ignores, words
   added, rules turned off. A learning record — never a grade, a score or a percentage.

## Consequences

- The checker can miss things and can flag correct text; the UI says so and every change is
  the student's.
- `prose` adds Harper's dependency tree (pure Rust, incl. a small `burn` CPU network used by
  Harper's chunker; no network code paths are used).
- Not yet: per-sentence grade display in the editor, a custom per-course rule list, checks
  inside footnote text, and checks for captions' credits (the citation check covers those).

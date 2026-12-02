# ADR-0050: Folio's own grammar and spelling engine (Harper optional)

Status: accepted (built, first slice). Extends ADR-0046.

## Context

ADR-0046 built the writing checker on harper-core 3.2 (Automattic, Apache-2.0): Harper's
dictionary for spelling and Harper's grammar rules as a second ("deep") pass, next to about fifty
of Folio's own rules. Harper brings zip 8.6 (eight advisories accepted as unreachable in
`deny.toml`) and a small burn/ndarray network. The owner (2026-12-02): keep Harper for now, "but
let's also eventually build up ours so we don't eventually rely on something that's not
supported." The goal of this ADR is an engine of Folio's own that is good enough for Harper to be
optional now and removable later — measured, not assumed.

## Decision

1. **Measure first.** A labelled corpus, written for Folio, in `crates/prose/tests/data/`:
   - `grammar_corpus.tsv` (development, 378 sentences): 210 sentences with exactly one error in one
     of 19 categories (spelling, agreement, a/an, its/it's, there/their/they're, your/you're,
     then/than, affect/effect, repeated words, articles, verb forms, pronoun number, comma
     splices, run-ons, fragments, countable/uncountable, double negatives, commonly confused
     words) and 168 correct academic sentences that must not be flagged (general prose,
     quotations containing errors, typed and inserted citations, equations and code, abbreviations,
     "et al.", hedged claims).
   - `grammar_heldout.tsv` (169 sentences: 100 errors, 69 correct), written **after** the rules
     were tuned on the development set and never used to tune them; its first-run numbers are the
     fairer estimate.
   - `tests/grammar_compare.rs` prints recall and precision per category for Folio's own engine,
     Harper alone, and both together (`cargo test -p prose --test grammar_compare -- --nocapture`),
     lists what each misses, and fails if Folio's own engine drops below its floors. Only
     spelling, grammar and punctuation findings count (style, evidence and readability notes are a
     different question). A flag away from the error, or on a correct sentence, counts against
     precision. "Harper alone" is Harper's dictionary plus Harper's curated rules **as Folio runs
     them** (ADR-0046 turns off Harper's a/an, repeated-word, spacing and style rules because
     Folio has its own), via `Checker::harper_only`, without Folio's rules winning overlaps.

2. **Folio's own engine** in `crates/prose` (no Harper type in its API: `Found::external` carries
   a category and severity, not Harper's `LintKind`):
   - **Tokenizer and sentence splitter** (`text.rs`, from ADR-0046): abbreviations, initials,
     "et al.", decimals, citations (U+E000), footnotes, links/DOIs/e-mails as one token.
   - **Lexicon** (`lexicon.rs`, `data/lexicon.tsv`, 93,542 word forms, 1.3 MB, built offline by
     `data/build_lexicon.py`): every form of SCOWL's en_US and en_GB-ise Hunspell dictionaries
     (size 60), each marked US-only / UK-only / both; parts of speech from WordNet 3.0 lemmas and
     the Hunspell affix that made the form (plural, -s, -ed, -ing, -er, -est, -ly…); a 0–99
     frequency score; 1,371 rarer WordNet lemmas accepted but never suggested (a rare word one or
     two slips from a commoner word, like "publically", is left out); a short supplement of
     academic terms written for Folio (`data/academic.txt`). Irregular verbs (132) are listed in
     code.
   - **Spelling** (`spell.rs`, `Dict` trait with Folio's and Harper's dictionaries): the lexicon,
     the project's dictionary and source words (unchanged), contractions, possessives, word
     formation (prefixes such as non-, re-, multi-, un- on the right kind of word; -ly, -ness,
     -less, -like), hyphenated parts; code-like words (`income_log`, `lm(`, `--oneline`) and one- or
     two-letter words are not checked. Suggestions: edit distance ≤ 2 with swaps (generated edits
     plus a same-first-letter scan with a bounded distance), nearest first, then by frequency,
     a capitalised name for a lower-case one, the irregular past for "writed"; words of the other
     variety are never offered. US/UK consistency works as before from the lexicon's marks.
   - **Part-of-speech tagger** (`tagger.rs`): rule-and-lexicon based, no trained model.
     Closed-class words from lists; open-class words get their possible tags from the lexicon and
     context picks one (after a determiner a noun, after a modal a verb, after "has" a participle,
     an adjective between a determiner and a noun, noun compounds before a verb, "et al."). We did
     not train an averaged perceptron: no tagged corpus with a compatible licence was reachable
     from this environment (the Penn Treebank sample and Brown corpus have unclear terms; UD
     English treebanks are CC BY-SA), and the rule tagger reaches the numbers below. If one is
     added later it must follow the rule below on data licences.
   - **Rules** (`grammar.rs`, new rule ids in the catalogue with plain explanations):
     agreement over a noun phrase (determiner, modifiers, head, "of …" phrases, "X and Y"; nouns
     like data/staff/committee left alone), `verb_form` (after modals, "do not", have/be; "must to";
     "writed"), `there_their`, `your_youre`, wider `its_its`, `then_than` (comparatives up to three
     words back, "than" as a sequence word), `affect_effect` (verb and noun uses; "effect change"
     and psychology's "positive affect" left alone), `article` (uncountable nouns with a/an, "the
     most of", "the both", a missing article in "is student at"), `pronoun_number` (plural
     subject then its/his/his or her; "each school … their"), `less_fewer` extended to
     amount/number, much/many, fewer + uncountable, `double_negative`, `confusable` (lose/loose,
     accept/except, principle/principal, complement/compliment, whether/weather, whose/who's,
     to/too, lead/led, past/passed, cite/site, discrete/discreet, elicit/illicit, proceed/precede,
     averse/adverse, advice/advise, breathe/breath, quiet/quite, counsel/council, every day),
     comma splices and fused sentences with the tagger, and verbless fragments. Every rule needs
     both the words and their tags to agree, and says nothing when unsure. "A"/"an" is decided by
     `sound.rs` (silent h, "uni-"/"eu-"/"one", letter-by-letter abbreviations), no longer Harper.

3. **Harper is optional.** Cargo feature `harper` (default **on**, so nothing regresses):
   `prose::Engine::{Own, WithHarper}`; with the feature off, `Engine::Own` is the only engine and
   no Harper crate is compiled (`cargo test -p prose --no-default-features` passes). Per paper, the
   switch `harper_engine` (listed in the rule settings as "Harper's second opinion", turned off
   with the existing `writing.rule.set`, audited) makes Folio's own engine the only engine; no new
   migration or command. Reports name the engine used (`ENGINE` / `ENGINE_OWN`). Folio's own rules
   run in both modes; with Harper, spelling uses Harper's dictionary and Harper's rules run as the
   deep pass, as before.

4. **Speed.** Folio's own engine, 5,000 words, cold cache: 40–60 ms; with 20 misspellings and
   grammar slips needing suggestions, about 70 ms (test
   `folios_own_engine_checks_5000_words_in_under_300_ms`, budget 300 ms). The existing 5,000-word
   test (with Harper) still passes.

5. **Data licences.** Only permissive data ships: SCOWL (Kevin Atkinson's MIT-like licence, with
   public-domain sources; `data/LICENSE-SCOWL.txt`), WordNet 3.0 (Princeton's permissive licence;
   `data/LICENSE-WordNet.txt`), taken from the npm packages `dictionary-en` 4.0.0 and
   `dictionary-en-gb` 3.0.0 ("(MIT AND BSD)") and the PyPI package `spacy-lookups-data` 1.0.5 (MIT;
   `data/LICENSE-spacy-lookups-data.txt`), whose `en_lexeme_prob` table is used only to derive the
   coarse frequency score — a statistic, not text. Rule for the future: no GPL/LGPL/CC BY-SA data
   in the binary; such data may be used only offline to derive non-copyrightable statistics (such
   as tag-transition counts or perceptron weights), and that use must be recorded in this ADR. The
   corpora are written for Folio.

## Measured (2026-12-02, `grammar_compare`)

Recall = errors found / errors; precision = correct flags / all flags (including flags on correct
sentences). "Before" is ADR-0046's own rules (with Harper's dictionary) before this work.

| corpus | engine | recall | precision | false flags on correct sentences |
|---|---|---|---|---|
| development (210 errors, 168 correct) | Folio's rules before this ADR | 36% | 94% | 2 |
| | Harper alone (as Folio runs it) | 36% | 88% | 6 |
| | **Folio's own engine** | **98%** | **100%** | **0** |
| | Folio + Harper (default) | 98% | 95% | 6 |
| held-out (100 errors, 69 correct), first run | Harper alone | 33% | 97% | 1 |
| | **Folio's own engine** | **89%** | **98%** | 1 |
| held-out after two general fixes found on the development set | Folio's own engine | 89% | 100% | 0 |
| | Folio + Harper | 91% | 99% | 1 |

Per category on the held-out set, Folio's own engine: a/an, agreement, countable, double
negatives, fragments, pronoun number, repeated words, spelling, then/than, there/their 100%;
confusables, verb forms 88–90%; affect/effect, articles, comma splices, its/it's 80%; run-ons 33%;
your/you're 25% (all at 100% precision). The development numbers are tuned and optimistic; the
held-out numbers are the honest ones, and they are small samples.

**What Harper's deep pass catches that Folio's own engine does not** (held-out): "Changes in diet
effect weight" (a verb "effect" after a plural noun phrase with a prepositional phrase) and
"will knowing" (not caught by Folio's modal rule yet). On the
development set, none after this work (before it: there/their, verb forms after have/be,
uncountable nouns with "an", several confusables). Harper's own false flags in this corpus come
from code and file names (`df`, `csv`, `r`), "data set", and "The WHO".

## Consequences

- Folio's own engine is already ahead of Harper on this corpus, so Harper can be turned off per
  paper today and the `harper` feature can be dropped later — which also drops zip 8.6 and its
  accepted advisories from `deny.toml`, and burn/ndarray. Before removing it: grow the held-out
  set (real student writing with consent, or a licensed learner corpus used only for measuring),
  and fix the weak categories above (run-ons, your/you're, its/it's before adverbs).
- The default stays Folio + Harper until the owner decides; the measured precision cost of Harper
  (code and file names) is shown above.
- The tagger is rules, not statistics: it is predictable and explainable but will mis-tag unusual
  sentences; each rule is written so a mis-tag means silence rather than a false flag.
- Not yet: a trained tagger, sentence-level grammar beyond these patterns, per-course rule lists,
  and suggestions for run-ons and fragments (they are explained, not rewritten).

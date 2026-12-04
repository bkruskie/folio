# ADR-0050: Folio's own grammar and spelling engine (Harper optional)

Status: accepted (built; reliability work and larger evaluation added 2026-12-02, §6–9; English
learners, context statistics and weak categories §10–12; a clause parser for sentence shape
2026-12-03, §13–14; fragments, verb frames, instructions and checked fixes 2026-12-03, §15–16).
Extends ADR-0046.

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

## 6. A larger, more honest evaluation (2026-12-02, second slice)

The corpora above were written by the same agent that tuned the rules, and are small. The owner
asked for a grammar engine that is "very reliable", so the engine is now measured on text it was
never written for.

- **Clean prose with permissive licences only** (committed): OpenStax *Life, Liberty, and the
  Pursuit of Happiness* and *Statistics* (CC BY 4.0), NIST SP 800-63-3/A/B/C (US Government
  work; NIST grants worldwide reuse) and GSA's plainlanguage.gov (CC0). Attribution and the
  statement of changes are in `tests/data/eval/LICENSES.txt` and in each file's header. The other
  OpenStax books on GitHub turned out to be CC BY-NC-SA 4.0; six of them (psychology, sociology,
  American government, philosophy, anthropology, writing guide) were used **on this computer
  only, to measure**, never committed (`build_eval.py --local-out`, `FOLIO_EVAL_LOCAL`). UD English
  treebanks (CC BY-SA) were not used: no tagger statistics were derived in this slice.
- **`crates/prose/eval/build_eval.py`** (fixed seed 20261202; inputs are git clones made by hand)
  extracts paragraphs, splits sentences, drops extraction leftovers (empty links, titles,
  references), splits **by document** into `tune` (may be looked at while improving the engine)
  and `test` (for reporting), keeps 1,800 untouched sentences per split as the must-not-flag clean
  copy (≈35,000 words each), and injects one error per sentence at a known UTF-16 span — 20 types,
  up to 160 sentences each per split: keyboard typos (substitution, deletion, insertion,
  transposition, doubling) and phonetic misspellings (ie/ei, -ance/-ence, -able/-ible, doubled
  letters…), never producing a dictionary word; subject–verb agreement (is/are, was/were,
  has/have, do/does, -s verbs after a determiner + noun, never near "data", "none", collective
  nouns, "or"); a/an; its/it's (and "it is" → "its"); your/you're; then/than; there/their/they're;
  affect/effect; 25 other confusable pairs; other real-word slips (from/form, were/where,
  of/off…); verb forms after modals, "do not" and have/be; "a/an" before uncountable nouns;
  missing articles; repeated words; prepositions after 45 common words; countable/uncountable;
  fragments (a subordinate clause or a ", which…" / ", including…" phrase cut off); comma splices
  and run-ons (two adjacent sentences of a paragraph joined). Nine sentences in the clean text
  that contain real slips found while reviewing are listed in the script (`ATTESTED`) and left
  out of the clean copy.
- **`tests/grammar_eval.rs`** reports, per category, recall and precision with 95% Wilson
  intervals, recall of findings shown as problems, and false flags per 1,000 clean words with a
  95% Poisson interval — all findings, and those shown as problems. Only spelling, grammar and
  punctuation findings count. It fails below golden per-category recall (−4 points), above 1.0
  high-confidence or 4.0 total false flags per 1,000 clean words, or below 88% precision.
  `FOLIO_EVAL_HARPER=1` adds Harper; `FOLIO_EVAL_SHOW=<category|clean>` lists misses and flags.
- **Caveats, stated plainly.** Injected errors are cleaner than real student errors (one per
  sentence, in otherwise edited prose); the injector was written by the same agent that improved
  the engine, so categories whose injector and rule share a word list (prepositions, confusable
  pairs, uncountable nouns) are optimistic by construction; the clean text is edited professional
  prose, not student writing. The `tune` split was used while improving the engine; `test` and the
  local set are the fairer numbers. Real student writing (with consent) is still the missing test.

## 7. Confidence on every finding

`WritingIssue.confidence` (`high` | `low`, csm `WritingConfidence`, serde default `high`).
Low-confidence findings are shown as **"worth a look"**: a thinner underline of the same style,
listed after the sure ones, marked in the panel and explained ("Folio is not sure here…"). Low:
a capitalised word not in the dictionary but one slip from a word (a name is likely); a lower-case
unknown word with no common word one slip away (a term or a foreign word); two known words written
as one ("lifecycle"); a/an before an abbreviation; agreement with "X and Y" subjects; "its/his"
after a plural noun; comma splices and run-ons except the clearest shapes (a whole sentence on each
side and a pronoun or linking adverb opening the second); verbless fragments; dangling modifiers;
`it's`/`you're`/`they're` before a noun after a verb; Harper's deep-pass findings (a second
opinion). A capitalised unknown word with nothing one slip away is no longer flagged at all (it is
almost always a name; names in the project's sources were already accepted).

## 8. What changed in the engine

Precision first: unknown names; regular plurals, verb forms, agent nouns (-er/-or), -ize, -ism/-ist/
-ian and "-or" spellings of listed "-er" words formed from the word list (never on uncountable
nouns, irregular verbs, "-ed" after "e", or undoubled consonant–vowel–consonant stems); prefixes in
hyphenated words; words after a digit, abbreviations in brackets, name particles; inline code and
mathematics (`…`, $…$) protected like quotations; the lexicon supplement adds Latin phrase words and
current research terms (rebuilt with `build_lexicon.py`; the rebuild was checked to reproduce the
previous file byte for byte before the additions). Agreement: subjects found after commas, "but",
linking adverbs and that-less complement verbs ("believed the legislature were"), never after a
preposition or "and/or"; "one/each of …" singular; possessive determiners; capitalised heads
(names) skipped except plural group names ("Americans"); noun/verb ambiguity resolved by what
follows; "if … were" subjunctive; "he/she/they/we/I" always subjects. Clause-aware comma splices
(a real clause before the comma, linking adverbs and opening phrases after it) and run-ons (relative
clauses without "that" recognised, auxiliaries looked through); verbless fragments that are not
instructions, references or titles. its/it's, your/you're, there/their/they're in possessive
positions (after a preposition or an object-taking verb); "into/in/took affect", "effected the";
whether/weather, principle/principal, passed/past patterns; a tagger fix (adjective after "is").
New rules: `preposition` (depend on, consistent with, responsible for, interested in, aware of,
prior to, comply with, discuss/emphasise + none…; only pairings wrong in every variety;
"different than", "based in", "consist in" are not flagged), `tense_shift` (information: one
sentence in another tense between two that agree; findings verbs exempt), `dangling_modifier`
(worth a look: an opening -ing/participle phrase followed by "it" or "there"). Regression safety:
`tests/properties.rs` — nothing flagged inside quotations, code, mathematics, citations or links;
a suggestion replaces only the flagged words (and stays short); findings unchanged by spaces
around the text. Speed: the 5,000-word budget tests still pass (own engine ≈130 ms in a debug
build).

## 9. Measured (2026-12-02, `grammar_eval`, debug build)

Clean-text false flags per 1,000 words (spelling, grammar, punctuation):

| set | engine | recall | precision | all flags /1k words | shown as problems /1k |
|---|---|---|---|---|---|
| test (3,122 errors; 1,800 clean sentences, 35,090 words) | Folio before this work (first run on an earlier build of the same set) | 62% | 81% | 11.9 | — (no confidence then) |
| | **Folio's own engine** | **69%** (67–71) | **91%** (89–92) | **3.31** (2.73–3.97) | **0.34** (0.18–0.60) |
| | Harper alone | 28% | 65% | 7.30 | 0.28 |
| | Folio + Harper | 71% | 83% | 6.98 | 0.46 |
| tune (3,153 errors; 34,406 words) | Folio's own engine | 69% | 90% | 2.27 | 0.20 |
| | Folio + Harper | 71% | 85% | 5.38 | 0.41 |
| local, never looked at while tuning (6,400 errors; 3,600 clean sentences, 74,076 words; not committed) | **Folio's own engine** | **67%** (66–68) | **84%** (83–85) | **7.36** | **1.21** (0.98–1.49) |
| | Harper alone | 29% | 60% | 8.63 | 0.76 |
| | Folio + Harper | 70% | 78% | 9.64 | 1.75 |
| old hand-written corpus: development / held-out | Folio's own engine | 97% / 88% | 100% / 100% | 0 false on 168 / 69 correct sentences | |

Per category, test split — Folio: recall (95% CI) / precision · Harper alone · Folio + Harper:

| category | n | Folio | Harper | Folio + Harper |
|---|---|---|---|---|
| a/an | 160 | 99% (97–100) / 94% | 1% / 5% | 99% / 90% |
| affect/effect | 82 | 68% (58–77) / 97% | 57% / 87% | 82% / 91% |
| agreement | 160 | 64% (57–71) / 94% | 8% / 43% | 64% / 87% |
| a/an before uncountable | 160 | 89% (84–93) / 95% | 78% / 84% | 91% / 88% |
| missing article | 160 | 8% (4–13) / 50% | 1% / 5% | 8% / 42% |
| comma splice | 160 | 26% (19–33) / 63% | 1% / 6% | 26% / 55% |
| confusable pairs | 160 | 46% (38–53) / 83% | 6% / 26% | 48% / 73% |
| countable/uncountable | 160 | 98% (95–99) / 91% | 0% / 0% | 98% / 85% |
| fragment | 160 | 91% (85–94) / 97% | 6% / 56% | 91% / 95% |
| its/it's | 160 | 76% (68–82) / 91% | 44% / 71% | 76% / 84% |
| preposition | 160 | 54% (46–61) / 90% | 2% / 14% | 55% / 81% |
| other real-word slips | 160 | 33% (26–41) / 82% | 2% / 8% | 34% / 65% |
| repeated word | 160 | 98% (95–99) / 92% | 11% / 38% | 98% / 85% |
| run-on | 160 | 14% (9–20) / 50% | 2% / 12% | 14% / 41% |
| spelling, keyboard | 160 | 98% (95–99) / 93% | 99% / 85% | 99% / 86% |
| spelling, phonetic | 160 | 96% (92–98) / 93% | 100% / 85% | 100% / 87% |
| then/than | 160 | 79% (72–84) / 93% | 49% / 77% | 79% / 88% |
| there/their/they're | 160 | 66% (59–73) / 94% | 48% / 79% | 78% / 89% |
| verb form | 160 | 92% (87–96) / 95% | 27% / 42% | 93% / 75% |
| your/you're | 160 | 83% (77–88) / 97% | 38% / 90% | 83% / 94% |

(Precision counts every counted flag in the sentence, including unrelated ones such as a name.)

**Reading the numbers.** On the committed test split the owner's target is met for what students
see as problems (0.34 high-confidence false flags per 1,000 words; < 1) while recall rose from 62%
to 69%. All findings including "worth a look" are 3.3 per 1,000 words, mostly spelling of rare
terms. On the untouched local set (other subjects, measured once at the end) the high-confidence
rate is **1.21 per 1,000 words — above the target**. Of its 90 high-confidence flags: 26 "missing
space" where extraction ran image credits into the text (`word.Name`, correct for the text as
extracted), 10 sentences starting with a numeral and 3 "et al." notes (APA conventions, arguably
right), 16 spelling, 15 agreement, 11 comma splices/run-ons, 9 others. Without the extraction
artefacts and the APA notes it is about 0.7 per 1,000 words; agreement and sentence shape on new
kinds of prose are where precision work should go next. Weak still: run-ons (9–14%), comma splices (16–26%),
missing articles (8–14%), other real-word slips (27–34%), confusable pairs (38–46%).

**Folio alone vs Folio + Harper.** Folio's own engine does **not** beat Folio + Harper on every
measure: Folio + Harper finds a little more (71% vs 69% test, 70% vs 67% local — Harper adds
affect/effect, there/their and some confusables), while Folio alone is more precise (91% vs 83%,
84% vs 78%) and flags half as often on clean text (3.3 vs 7.0, 7.4 vs 9.6 per 1,000 words). Folio
alone beats Harper alone on every set and nearly every category (not phonetic spelling). The
default stays Folio + Harper until the owner decides; the trade is recall +2 points for about
twice the false flags.


## 10. Second-language writers (2026-12-02, third slice)

The use-case scenario for an ESL graduate student (`ui/e2e/scenarios/02`) found slips Folio did
not flag: "Many study shows", "learners doesn't", "In other hand". The engine is now measured and
improved for writers whose first language is not English.

- **Evaluation set** `tests/data/eval/esl_{tune,test}.tsv`, built by `eval/build_esl.py` (seed
  20261203) from the same permissively licensed sources, extraction and split by document as §6:
  ten L2 patterns injected one per sentence at a known span — singular nouns after quantifiers and
  "one of the" (`esl_quantifier`), a singular verb after a plural subject (`esl_agreement`), a verb
  agreeing with the noun of an of-phrase (`esl_agreement_of`), plurals of uncountable nouns
  (`esl_uncountable`: informations, evidences, researches…), "a/an" before an uncountable noun
  (`esl_article_extra`), a dropped "a/an" (`esl_article_missing`), preposition idioms
  (`esl_idiom`: in other hand, discuss about, depend of, according with, related with, consist in,
  reach to…), verb patterns (`esl_verb_pattern`: suggest to do, avoid to use, make them to go),
  present for present perfect with since/for (`esl_since_for`) and question order in embedded
  questions (`esl_word_order`: "how can we improve" inside a statement). Edited prose rarely has
  sites for the last four, so they are small (4–28 sentences per split; read their intervals).
  `tests/grammar_eval.rs` scores it with "English learner tips" on and off, and checks the clean
  text with the tips on against the same ceilings.
- **Rules.** Findings Folio is sure of are ordinary rules, always on: `noun_number` (quantifier +
  singular countable noun, "one of the" + singular, every/each/another + plural, plurals of
  uncountable nouns — the spelling check leaves "informations" etc. to this rule so the
  explanation is about countability), `idiom` (a table of fixed expressions, each with a
  learner-oriented explanation: on the other hand, despite, mention, explain to me, listen to,
  lack as a verb, make a mistake, each other, another, go home, suffer from, participate in, cope
  with, look forward to + -ing) and `verb_pattern` (gerund verbs + "to", make/let + object + "to",
  allow/want/ask + object + bare verb, have/make/let/help + object + -s verb). Patterns that are
  usually but not always wrong are **English learner tips** (`learner_tip`, catalogue entry off by
  default for every style; a student turns it on per paper with the existing `writing.rule.set`,
  audited; no migration): related/similar/same/different with, consist in, reach to, explain about,
  contact with, comprise of, make research, according to me, in my point of view, as a
  conclusion; the present with since/for (suggesting the present perfect); question order inside a
  statement and statement order in a direct question ("What it means?"). Agreement now also finds
  subjects after after/before/until/where/whether/how/why, ", and", "which" after a preposition,
  and a bare plural after a complement verb; "all/most/such/certain/other", "a few" and "all the"
  are read as determiners; the subjunctive exemption after "that" holds only after mandative
  words (recommend, require, essential…), so "shows that feedback help" is flagged. A tagger fix:
  after "have", a word that can be a participle is one ("have found").

## 11. Context statistics for real-word errors and missing articles

- **Countability** (`Lexicon::countable`): a noun is countable when its plural is listed and is used
  at least about a twelfth as often as the singular (the lexicon's frequency score is Zipf × 10,
  from spaCy's MIT-licensed `en_lexeme_prob` table, §5); Folio's uncountable list wins.
- **`data/confusion.tsv`** (260 KB), built by `data/build_confusion.py` from the **tune**
  documents only of the CC BY 4.0 (OpenStax) and US-Government/CC0 (NIST, GSA) sources (25,731
  sentences, about 430,000 words), so the test split stays unseen: for 92 words in 46 confusion
  sets (from/form, were/where, of/off, now/know, though/through, an/and, are/our, then/than,
  their/there, its/it's, your/you're, affect/effect, the confusable pairs of §2 and a few more),
  counts of the word or word class one and two positions before and after (the 1,500 commonest
  words are kept as words, others become one of 12 classes from the lexicon); and for 1,605
  singular nouns, how often they end a noun phrase with no determiner. These are statistics, not
  text (no sentence can be rebuilt from them); the sources are credited in
  `tests/data/eval/LICENSES.txt`. Rebuilding reproduces the file.
- **Real-word errors** (`grammar/confusion.rs`): naive Bayes over the four context positions; the
  other word of the set is suggested only if it was seen in this context, the written one was not,
  it was seen at least 30 times, and the log-odds favour it by ≥ 4.5 ("worth a look") or ≥ 9
  (shown as a problem). Guards: "an" only before a vowel sound; "it's/you're" before an adjective
  or verb, possessives before a noun phrase, "too many", "lay off" and "if" are left alone. The
  thresholds were chosen on the tune split (a sweep in a Python prototype of the same model).
- **Missing articles**: after a word that takes a noun phrase (as, with, is, became, for, of…),
  optional adjectives, then a singular noun (noun only, not uncountable or abstract by suffix) that
  appears without a determiner at most 1 time in 8 in the statistics (seen ≥ 5 times), ending
  its phrase. Always "worth a look" (many nouns also have uncountable uses: "all communication
  is language").
- **Sentence shape.** Comma splices: a comma inside brackets, after a dash list, or after a
  "but/yet/since/because/although/if/unless/whereas" between the first verb and the comma is not
  a splice; "that" after a verb no longer counts as joining; names after "the" and plural subjects
  with a plain verb count as clauses. Run-ons: a clause may end on a predicative adjective or a
  participle, the second may open with a name or a bare plural, longer subjects are recognised
  with a plainly finite verb; "so … (that)" is left alone; the "many ands" heuristic now needs 40
  words and four "and/so/but". Gains here are small (below): the tagger cannot yet tell where an
  edited sentence's clauses begin often enough, and a boundary statistic (word classes that meet
  across sentence boundaries) was tried in a prototype and rejected (24 of 160 run-ons found for
  82 false flags on the clean test text).

## 12. Measured (2026-12-02, `grammar_eval`, debug build)

Before = §9 (the same sets, the build before this slice). Clean-text rates are flags per 1,000
words; "sure" = shown as problems.

| set | engine | recall before → after | precision before → after | all flags /1k | sure /1k |
|---|---|---|---|---|---|
| test (3,122 errors; 35,090 clean words) | Folio's own engine | 69% → **74%** (72–75) | 91% → 91% | 3.31 → 3.33 | 0.34 → **0.37** (0.20–0.63) |
| | Folio + Harper | 71% → 75% | 83% → 84% | 6.98 → 6.98 | 0.46 → 0.48 |
| tune (3,153 errors) | Folio's own engine | 69% → 75% | 90% → 91% | 2.27 → 2.09 | 0.20 → 0.17 |
| local, CC BY-NC-SA, never used for tuning or statistics (6,400 errors; 74,076 words) | Folio's own engine | 67% → **71%** | 84% → 84% | 7.36 → 7.52 | 1.21 → 1.21 |
| | Folio + Harper | 70% → 73% | 78% → 79% | 9.64 → 9.91 | 1.75 → 1.85 |
| ESL test (852 errors), learner tips on | Folio's own engine | 36% → **71%** (68–74) | 87% → 93% | (clean with tips on: 3.33) | 0.37 |
| | Harper alone / Folio + Harper, tips on | 20% / 72% | 64% / 87% | | |
| ESL test, tips off (the default) | Folio's own engine | 36% → 66% | 87% → 93% | | |
| ESL tune (924 errors), tips on | Folio's own engine | 40% → 75% | 85% → 91% | | |

Per category, test split, Folio's own engine (recall before → after; precision after):
the weak categories — run-on 14% → 16% (55%), comma splice 26% → 26% (64%, with 7 → 5 false flags
on clean text, 3 sure → 2), missing article 8% → **24%** (76%), other real-word slips 33% →
**62%** (89%), confusable pairs 46% → **72%** (88%); also there/their 66% → 77%, affect/effect
68% → 74%, its/it's 76% → 76%, your/you're 83% → 85%, then/than 79% → 81%, agreement 64% → 66%,
preposition 54% → 55%; the others unchanged (a/an 99, uncountable with a/an 89, countable 98,
fragment 91, repeated word 98, spelling 96–98, verb form 92). No category fell.

ESL test per category, tips on (before → after): quantifier 1% → 65%, agreement 58% → 78%,
of-phrase agreement (n = 4) 100% → 100%, uncountable plurals 78% → 96%, a/an before uncountable
81% → 81%, missing a/an 8% → 23%, idioms 41% → 98%, verb patterns (n = 21) 5% → 62%, since/for
(n = 7) 0% → 57%, question order (n = 12) 0% → 58%. With tips off, idioms are 79% and since/for
and question order 0% (they are tips by design).

**Reading the numbers.** Recall rose by 5 points on the test split and 4 on the untouched local
set at the same precision; the confident false-flag rate on the committed test split stays under
the target (0.37 per 1,000 words, ceiling 1.0) and is unchanged on the local set (1.21: the same
extraction artefacts and APA notes as §9, plus agreement and sentence shape on new kinds of
prose). The ESL numbers are the most optimistic in this ADR: the injector and the rules were
written together and share word lists (idioms, uncountable nouns, gerund verbs), and the small
categories are a handful of sentences. Run-ons and comma splices remain the weakest categories;
real student writing (with consent) is still the missing test.

## 13. A clause parser for sentence shape (2026-12-03, fourth slice)

Run-ons (16% recall) and comma splices (26%) were the weakest categories, and §11 concluded they
needed real clause analysis. `crates/prose/src/grammar/clause.rs` is a light, deterministic clause
parser over the tagger. It builds no tree; it answers the questions the sentence-shape rules ask.

- **Opaque spans.** Quotations, brackets, citations, footnotes and links are taken out of the
  sentence before parsing (`view`), so a comma inside them never joins anything; a short quotation
  used as a noun ("The “Port Huron Statement” reflects…") keeps its last word as a stand-in.
- **Chunks** (`chunks`): noun phrases (determiner or possessive, modifiers including coordinated
  adjectives, head), verb groups (modals, auxiliaries, "not"/adverbs inside, finite or not; a past
  form that is also a participle, or a base form, is "maybe finite"), prepositions, subordinators,
  relative words, conjunctions, adverbs, commas, and stops (";", ":", dashes).
- **Subjects** (`subject`): a personal pronoun, existential "there", "this/these/those" before a
  verb, a name (with a possessive or a following noun: "CIO unions"), a quantity ("tens of thousands
  of…", "about thirty"), a noun phrase with its prepositional phrases, a list closed by "and/or"
  ("careers in business, engineering, and law were…") and a ", which …," clause.
- **Independent clauses** (`ic_at`): a subject and a verb group that the words confirm: a plainly
  finite verb, or a "maybe" verb with an object after it, a pronoun or name subject, "he cut" (a
  base form that is its own past after a singular subject); a participle phrase inside the subject
  ("surveys mailed to households … may be") is looked through; contractions ("we're", "it's") count;
  the verb's number must not contradict the subject's; "the higher…, the less…" is not a clause.
- **Joins** (`joins`): for each segment between stops, the main clause is found first (not inside an
  opening subordinate clause, after opening phrases); then every comma and every place two words meet
  with no punctuation is tested. A comma does **not** join two clauses when the second opens with a
  conjunction, subordinator or relative word; when a subordinate clause, "that" or a question word
  before it is still open (no verb yet) or is a condition or time clause; after a reporting verb, in
  a parenthetical (", it seems,"), an appositive, a "not only…", "that is,"/"for example,"; in a
  series of three or more clauses before a closing ", and" (or with none), or a list of short
  clauses. Two words with no punctuation start a new sentence only after a word that can end a
  clause (a noun, pronoun, number, adverb, predicative adjective, participle after "be"/"have"), and
  not after a verb with a clause or indirect object ("told the students it was…", "make sure they"),
  a noun of time, manner or reason ("the way they work"), a conjunction still waiting for its verb, a
  title before a name, or when the second clause is a relative clause without "that": after a noun
  it must have no gap (an object or complement right after its verb, not a time phrase) and no
  later verb ("the evidence they found was weak", "a key it shares with the RP", "terms they think
  they might use"). An opening phrase between the two sentences ("…atrophied in the meantime, the
  AFL had…", "…in 1585, raising too few crops, they…") is covered by the finding, whose fixes put
  the full stop before or after it (a date first goes with the first sentence).
- **Findings.** Comma splices: the comma and the next word, with fixes "; next", ". Next" and ", and
  next" (not after a linking adverb). Run-ons: the two words that meet, with fixes "word. Next" and
  "word; next" (they used to be the whole sentence, without fixes). Confidence as before: sure only
  for a whole first sentence and a pronoun (or linking adverb) opening the second.
- **Fragments.** A sentence opened by a subordinator (also "Especially because…", "Even though…")
  is a fragment when the parser finds no main clause anywhere after it — a piece after a comma with a
  verb that can be finite or an instruction ("If you have questions, contact us", "If you are not
  sure, ask"), or a clause right after the subordinate clause's own words (a missing comma) — however
  long and with or without commas (long or comma-containing ones are "worth a look"); the old
  "≤ 15 words, no comma" rule now also needs that, so "When students read more they write better."
  is no longer flagged. "Because of…", "Especially after…" and an -ing phrase with no finite verb
  anywhere (a verb only after "which/who" does not count) are verbless fragments. A sentence starting
  with "Which" is flagged even with a quotation in it.
- **Agreement across relative clauses.** After a subject noun phrase, `verb_after_relative` skips a
  relative clause ("that the committee reviewed", "who attended the lecture", "in which the United
  States took a leading role", or one without a relative word after a noun phrase) to the sentence's
  own verb ("…was flawed"), unless the relative verb takes a clause; a subject relative's own verb
  must agree with its noun ("the studies that was reviewed"). Both are "worth a look".
- **Tagger fixes the parser exposed.** A bracketed aside is looked through for context ("The
  consumer price index (CPI) measures…"); a base form after a singular noun with a determiner
  continues a compound ("the consumer price index", "the cotton gin"; not after data/staff/police…,
  not "need/dare", not before an object); a plural whose stem is a verb is also that verb's -s form
  ("matters", "programs"); a verb after a subject and an adverb is a verb ("they also faced…"); a
  participle that is also a noun after "be" is a passive ("are classified"); an adjective opening the
  sentence before a noun ("Professional careers…"); a noun-like -ing word after a determiner before a
  new subject ("the high spending he…"); a base form after a comma before a determiner is an
  instruction ("…, reject the null hypothesis"); "this helps the reader" (a verb after a singular
  determiner, before an object); "one" before a noun is a number; "May" inside a sentence is the month.
- **Measuring.** Everything was tuned on the `tune` split and on sentences written for probing;
  `test` numbers were read only as totals. (Once, a parallel test run printed some test-split
  clean-text flags among the tune output; no change was made in response to them.) The hand-written
  corpus labelled each run-on with its first word (the old rule flagged whole sentences); the labels
  now name the two words where the sentences meet (seven rows, no sentence changed).
  `cargo test -p prose --lib clause` has unit tests; `FOLIO_CLAUSE_DEBUG=<file> cargo test -p prose
  --lib clause::tests::debug -- --ignored --nocapture` prints tags, chunks, clauses and joins.

## 14. Measured (2026-12-03, `grammar_eval`, debug build)

Before = the build before this slice (§12, re-measured). Recall / precision; clean-text rates are
flags per 1,000 words; "sure" = shown as problems.

| category / set | tune before → after | test before → after |
|---|---|---|
| comma splice | 21% / 51% → **41% / 72%** | 26% / 64% → **45%** (37–53) **/ 78%** |
| run-on | 15% / 44% → **32% / 64%** | 16% / 55% → **24%** (18–32) **/ 58%** |
| fragment | 88% / 99% → **94% / 99%** | 91% / 97% → **94% / 97%** |
| agreement | 59% / 88% → 60% / 86% | 66% / 92% → 66% / 90% |
| all categories | 75% / 91% → **77% / 92%** | 74% / 91% → **75% / 90%** |
| clean text, all flags /1k | 2.09 (72) → **1.89** (65) | 3.33 (117) → 3.53 (124) |
| clean text, sure /1k | 0.17 (6) → 0.17 (6) | 0.37 (13) → **0.28** (10) |
| clean flags from sentence-shape rules | comma 2, run-on 8, fragment 6 → 0, 4, 5 | comma 8, run-on 10, fragment 7 → 7, 10, 14 |

Other categories moved by at most one sentence either way (test: affect/effect 74 → 73, then/than
81 → 80, its/it's 76 → 77). The ESL sets are unchanged (test 71% / 92% with tips on); the
hand-written corpus: development comma splices 80% → 90%, run-ons 67% → 50% (the old rule's
whole-sentence flags overlapped any label; two of the three misses are long "and … and …" chains),
held-out comma splices 80% → 100%, run-ons 0 → 1 of 3; no new false flag on its 237 correct
sentences. Speed: own engine, 5,000 clean words 51 ms, with 20 slips 80 ms (debug build; budget 300
ms). Golden recall floors for comma splices, run-ons and fragments are raised to the new numbers.

**Reading the numbers.** Comma-splice recall roughly doubled and run-on recall rose by half on the
test split, with higher precision, and the confident false-flag rate fell (0.37 → 0.28 per 1,000
words; ceiling 1.0). The cost is on the test split's clean text: fragment flags went from 7 to 14
(all "worth a look" or the old short-sentence rule), so all findings rose from 3.33 to 3.53 per
1,000 words (ceiling 4.0); on the tune split every sentence-shape rule flags less than before. The
remaining misses are mostly where the tagger misreads a word (a noun read as a verb or the reverse),
run-ons whose second clause could be a relative clause without "that" (a pronoun subject and a
verb followed by a preposition: "…on older data it did not account for…" — the parser has no
transitivity data and stays silent), clause series ("A, B, and C"), and imperatives. Injected
run-ons are two edited sentences glued together, so real student run-ons (shorter, more pronoun
subjects) should be found more often than these numbers show; real student writing remains the
missing test.

## 15. Fragments on clean text, verb frames, instructions and checked fixes (2026-12-03, fifth slice)

§14 left four things open: fragment flags on the clean test text had doubled (7 → 14) and the cause
was not inspected; run-ons whose second clause could be a relative clause without "that" were
missed because the parser had no transitivity data; clause series and instructions; and fixes that
were not checked. As before, everything below was found and tuned on the `tune` split, on all
14,318 sentences of the tune documents (`build_eval.py`'s own extraction and split, permissive
sources only, dumped to a local file), on the hand-written corpora and on new sentences written
for probing; `test` and the ESL test set were read only as totals.

- **Measuring without looking.** `FOLIO_EVAL_SHOW` now lists misses and flags of the tune split
  only (test and local sets are scored with `evaluate_reported`, which never prints sentences).
  `FOLIO_EVAL_BY_MESSAGE=<rule>` counts a rule's clean-text flags by confidence and message, so the
  branch of a rule that fires can be counted on the test split without reading its sentences;
  `FOLIO_PROBE=<file>` (ignored test `probe`) prints findings and fixes for any file of sentences.
- **Why fragments doubled.** Counting branches (no sentences) showed the test-split clean flags were
  2 "no main clause after a subordinate clause" and 12 "verbless" (pre-parser: 7, all verbless): the
  parser slice's tagger changes had made more sentences look verbless, and its new
  subordinate-clause check added the rest. On the 14,318 tune sentences, fragment flags were 64 before
  the parser and 91 after it. The causes, reproduced on tune and probe sentences: (1) the new
  subordinate-clause and opener checks trusted the tagger's reading of the main verb, so a main
  verb read as a noun or adjective ("…the standard deviation of the mean *decreases*", "some *found*
  work", "the South *fell* to…", "*Confounding makes*…") made a fragment; (2) instructions after an
  elliptical clause ("If possible, avoid jargon", "When in doubt, leave it out") and inverted main
  clauses ("Only when … can we use…"); (3) the lexicon gives no part of speech to some lower-case
  inflected forms (about 4,800 lower-case forms have none) ("concerns", "activities", "associations"), so their sentences looked
  verbless; (4) the tagger read "own" in "adults own an automobile" as a determiner; (5) the old
  words-only fragment rule in `rules.rs` (≤ 15 words, no comma) still flagged sentences the parser
  had cleared ("Including the subscribers in the design improves usability", "Especially important
  is…"). Fixes: a fragment is reported only when **no** main clause is possible — a word the lexicon
  allows as a finite verb (an -s form, a past, an irregular past, a finite auxiliary) after a word
  that can end a subject counts, whatever its tag; an instruction after the comma counts (also when
  tagged a noun), but not a verb continuing the subordinate clause after an aside (", including
  several in the South, disagree…"); ", and" closing a list of noun phrases can carry the main
  verb; inversion counts; without a comma, a new clause right after a verb needs a plainly finite
  verb or a pronoun subject ("…supported the ideas *presented* in…" is one clause). Openers
  ("Including…", "Such as…", "Especially…", "Because of…", -ing) need a finite verb outside the
  clauses embedded in them (each subordinator or relative word owes one verb group, "how to" none, a
  comma settles the debt); "Including"/"Such as"/"Especially" phrases are flagged even when they
  look like titles. The tagger derives parts of speech of untagged inflected forms from the stem,
  reads "own" after a subject as a verb, knows "amid/amidst"; the splitter knows "avg." and "v." and
  does not end a sentence before "(" and a lower-case word; titles (half the words capitalised) are
  not fragments; the `rules.rs` fragment rule is gone (the parser covers its subordinators).
- **Verb frames** (`data/verbframes.tsv`, 7,586 verbs and prepositional verbs, 121 KB, built by
  `data/build_verbframes.py` from Princeton WordNet 3.1's verb frames — the WordNet licence already
  in `data/LICENSE-WordNet.txt`, which 3.1 shares; rebuilding reproduces the file): for each verb,
  the share of its senses, weighted by WordNet's sense tag counts, that take an object, no object, or
  a that-clause (`grammar/frames.rs`). The parser uses them where the words alone cannot decide:
  after a noun, a clause whose verb is mostly intransitive (or a prepositional verb such as "account
  for") followed by a preposition with its own object, an adverb or the end, has no gap, so it is a
  new sentence ("…on older data it did not account for the change…", "We collected the data the
  results were clear"), while a stranded preposition or a time phrase after it leaves a gap ("the
  survey the results came from", "a prospectus they had worked on a few months earlier"); a past form
  of a verb almost never used with an object (≤ 10% of senses) followed by a phrase or the end is
  finite, since such verbs have no passive participle; and inside an opening prepositional phrase, a
  clause whose verb mostly takes an object and has none before the comma is a relative clause, not
  the main clause ("Amid disputes over the direction the company should take, Jobs…"). Broader
  uses (an intransitive verb ending its clause before any noun phrase) were tried and dropped: they
  added false run-ons ("armed forces", "ran its course") on the 14,318 tune sentences. Findings that
  rest only on the frames are never shown as sure.
- **Instructions and series.** An instruction opens a clause even with a particle ("Write out all
  numbers"); after an instruction, a comma and another instruction ("…, round your answers…", "…,
  then follow with…") is a comma splice, except in a series closed by ", and" ("Open the file,
  select the text, and press Delete"), which the series rule now counts with instructions. A comma
  before "whose" never joins two sentences (seven false splices on the tune sentences, once frames
  confirmed more verbs).
- **Typed fixes, checked** (`src/fixes.rs`). Every finding offers at most three fixes, best first,
  without repeats or a fix equal to the flagged words. For grammar and punctuation findings Folio
  checks each fix before offering it: applied to the sentence, the sentence must no longer be
  flagged for that rule there, no other rule (grammar, punctuation) may find more than before, and
  every word of the fix must be in the dictionary or the project's words; a fix that fails is
  dropped, never shown. Splice fixes keep a capital on names the word list knows only capitalised
  ("; Americans", not "; americans"). `WritingIssue.previews` (csm; optional in TypeScript, serde
  default) holds, for each fix, the whole sentence it makes; the writing panel lists the fixes best
  first (the first as the primary button) with that sentence under each, tied to its button by
  `aria-describedby`. `tests/fixes.rs` applies every offered fix on the hand-written corpora, the
  tune split and the ESL tune set (3,180 grammar and punctuation findings, 3,544 fixes) and fails if
  one leaves its finding, makes a new finding of another rule (spelling included) or lacks a
  preview. Without the check, 30 of 3,579 fixes failed (mostly lower-cased names after a splice
  fix, a new agreement or run-on finding after a fix, a confusable after "less" → "many"). Speed:
  each sentence's findings before any fix are worked out once; 5,000 words with 20 slips 82 ms
  (debug build, alone on the machine; the original build 92 ms; budget 300 ms).

## 16. Measured (2026-12-03, `grammar_eval`, debug build)

Before = the build at the start of this slice (§14). Recall / precision; clean-text flags per
1,000 words ("sure" = shown as problems), with counts.

| set / category | before | after |
|---|---|---|
| test, all categories (3,122 errors) | 75% / 90% | 75% / 90% |
| test, comma splice | 45% / 78% | **46% / 78%** |
| test, run-on | 24% / 58% | **26% / 60%** |
| test, fragment | 94% / 97% | 93% / 97% |
| test, clean text, all flags | 3.53 (124) | **3.33 (117)** |
| test, clean text, sure | 0.28 (10) | 0.28 (10) |
| test, clean flags from sentence-shape rules (comma, run-on, fragment) | 7, 10, 14 | **5, 10, 9** |
| tune, all categories (3,153 errors) | 77% / 92% | 77% / 92% |
| tune, comma splice / run-on / fragment | 41% / 72%, 32% / 64%, 94% / 99% | **43% / 71%**, 32% / 63%, 94% / 99% |
| tune, clean text, all / sure | 1.89 (65) / 0.17 (6) | **1.80 (62)** / 0.17 (6) |
| tune, clean flags (comma, run-on, fragment) | 0, 4, 5 | 1, 4, **1** |
| all 14,318 tune sentences, flags (comma, run-on, fragment) | 60, 100, 91 (pre-parser 87, 102, 64) | 54, 100, **22** |
| ESL test, tips on (852) | 71% / 92% | 71% / 93% |
| ESL test, tips off | 66% / 92% | 66% / 92% |
| ESL tune, tips on (924) | 75% / 91% | 75% / 91% |

Other test categories moved by at most one point (agreement precision 90 → 89, confusable
precision 87 → 89, there/their 92 → 93, then/than and your/you're precision −1); the ESL categories
are unchanged except idioms' precision (+1). Hand-written corpora: development unchanged (97% /
99%, 0 false on 168 correct sentences); held-out run-ons 1 → 2 of 3 ("…on older data it did not
account for recent changes…", by the verb frames), comma splices 5 → 4 of 5 — the one lost
("Funding fell by a third, this forced…") was counted before only because the old -ing opener rule
flagged the whole sentence as a fragment, which overlapped the label; the parser still misreads
"fell" there. Held-out false flags on its 69 correct sentences: 1 before and after. Golden recall:
tune comma splices 43, test comma splices 46, run-ons 26.

**Reading the numbers.** Fragment flags on the clean test text fell from 14 to 9 — not back to the
pre-parser 7: by branch, the 9 are 1 subordinate clause with no main clause and 8 verbless
sentences, the same kinds as the 7 before the parser (titles and genuine fragments of the edited
text are the usual verbless ones on tune), and the test sentences themselves were not read. On all
14,318 tune sentences the fragment flags fell from 91 to 22 (64 before the parser), and most of the
22 are real fragments or titles of the source text. Fragment recall held (test 94% → 93%, within one
sentence of the golden). The verb frames and instructions moved run-ons and comma splices by one or
two points, at the same precision: most remaining misses are still tagger misreadings (a verb read as
a noun) and lower-case names injected at a join. Confident false flags stay at 0.28 per 1,000
words on the test split (ceiling 1.0). Real student writing remains the missing test.

## 17. Tagger disambiguation and run-ons at names, linking words and openers (2026-12-03, sixth slice)

§16 left run-ons as the weakest category (test recall 26%, precision 60%) and said most misses were
words the tagger misreads at the join and names at the join. As before, everything below was found
and tuned on the `tune` split, on all 14,318 sentences of the tune documents and on sentences written
for probing; `test` and the ESL test set were read only as totals and branch counts.

- **No statistical tagger, and why.** A small averaged-perceptron or HMM tagger needs gold
  part-of-speech text under a licence Folio can ship and rebuild from. None of adequate size was
  found: the Penn Treebank is LDC-restricted, the Brown corpus is distributed for non-commercial
  use, UD English EWT is CC BY-SA 4.0 and UD English GUM is CC BY-NC-SA 4.0 (checked on its UD page).
  Training on the tagger's own output would only copy its rules. So the tagger stays a deterministic
  rule-and-lexicon tagger with no new data files, and gets richer context rules instead.
- **Finding the causes.** `fused_join` and `comma_join` now return a reason when they decline; in
  unit tests the reasons (and where the main clause starts) are printed by the `debug` test
  (`FOLIO_CLAUSE_DEBUG`, "why: <position>:<reason>"). Grouping the tune misses by reason showed four
  kinds: the main clause of the first sentence was never found, the word before the join was read as
  a verb, the second sentence opened with a phrase or a linking word the parser did not expect, and
  names at the join.
- **Tagger rules** (`tagger.rs`). Inside a sentence a capitalised word that can be a noun is a name,
  not a verb ("the Iroquois League", "the Freedman's Aid Society"); a lower-case base form after a
  name inside a noun phrase continues it ("the Nixon camp", "changed American culture"); a base form
  before an adverb and a past or -s verb is a noun ("the cotton gin also helped"); a base form that is
  also its own past ("spread", "cut") is not swallowed into a compound; "the 10 percent level" (a
  number after a determiner); "not" after a conjunction or comma negates a phrase ("but not proof");
  "to" before a word that cannot be a verb is a preposition ("similar to nominal scale data"); "that"
  after "to" or a preposition before a noun is a determiner ("at that point", "to that effect"; not
  "in that students learn"); "so" before many/much/few, an adjective or an adverb after a word is an
  adverb ("of so many immigrants"; not ", so many students failed"); after "and" following a plural, a
  word that is a plural or an -s verb is a plural ("goods and services the…"), and before an object
  pronoun a verb ("and sells them"); an adjective before a noun and a verb ("independent groups
  consist"); an adjective after "is not" ("not present"); "I" after a capitalised name is a numeral
  ("World War I", "a Type I error"); name particles between capitalised words ("Marquis de
  Lafayette"); a lower-case word the word list knows only with a capital is a name ("freedom george
  Washington", four letters or more). Lexicon bits: a lower-case word no longer takes an acronym's
  parts of speech ("this led to", not "LED"); "-ing" nouns whose stem is no verb are not -ing forms
  ("king", "thing"); irregular pasts that are never participles lose the participle reading ("went",
  "came"), and irregular participles that equal the base gain it ("was run by").
- **Parser.** A linking adverb with its comma right after a word that can end a clause starts the
  second sentence ("…the Russian KGB however, she had…"), also before an opening phrase or a
  subordinate clause ("…populations therefore, if you…, you…"). The second sentence may open with a
  short dated phrase anywhere ("in late April 1919,"), a preposition, determiner and noun ("in the
  process,", "at that point,"), "between 1500 and 1650,", a time phrase ending in later/earlier/ago
  ("a year later,"), an -ing phrase before a pronoun subject, or an adverb in -ly with its comma. After
  a noun, a clause with nothing missing is a new sentence also when it is a passive ending the clause
  or followed by a phrase ("…the three women were arrested", not "the book the students were given"),
  "be" with a phrase ("…were on high alert"), an infinitive with nothing missing, a particle and its
  object ("took up their cause"). A capitalised name (or one written in lower case) after a lower-case
  noun or a predicative adjective can open the second sentence ("…a pitched battle Georgians over the
  border were…"), never after "the" and a number ("the 1778 Treaty"). Quantity words before a past
  verb ("…during the war many continued…"); "other" before a plural. Fused instructions ("…at the 10
  percent level assume that…") only with noun and prepositional phrases or "to + verb" between, never
  after have/let/make/help/see…, a verb taking a clause, or right after the instruction's own verb
  ("Let the students choose", "Use this lesson to have students analyze" — nine clean-text flags of
  the old engine on "Use this…" sentences are gone). Main clauses found where they were missed: after
  "As a result," and other subordinators used as prepositions before a comma, when a base verb after a
  plural closes a subordinate clause ("Once students find…,"), after "but/yet/so" (or "and" with a
  pronoun) when nothing before was a main clause, a subject with "…, meanwhile, …" before its verb, a
  subject with "to" and a noun phrase ("Signals to that effect were…"), "so many…", "the civil rights
  movement had…", "the owner" (not a comparative), and a past verb followed by a new subject and its
  verb ("…marched to the city hall the leaders were arrested"). Comma splices: a relative clause or a
  verbless phrase after a conjunction belongs to the piece before it; "I'm proud to say," is
  reported speech; "as … as possible," compares; a short noun phrase between two commas makes the
  next piece a list item; "The same day the bill was signed," and "Now that…" open subordinate
  clauses; "as a courier for…" before a comma is a phrase, not an open clause; an appositive with a
  participle after an opening phrase is not a clause ("…, an organizational method called…").
- **Tests.** `clause::tests::run_ons_at_linking_words_openers_and_names` (18 sentences written for it,
  one per new path) and `new_paths_leave_correct_sentences_alone` (31 must-not-flag sentences for the
  same paths, including the false flags met while tuning); `tagger::tests::ambiguous_words_in_context`
  (19 words, including readings that must not change). `tests/fixes.rs`: 3,211 grammar and
  punctuation findings, 3,598 fixes applied, 0 problems.

## 18. Measured (2026-12-03, `grammar_eval`, debug build)

Before = the build at the start of this slice (§16). Recall / precision; clean-text flags per
1,000 words ("sure" = shown as problems), with counts.

| set / category | before | after |
|---|---|---|
| test, run-on | 26% / 60% | **31%** (24–38) **/ 64%** |
| test, comma splice | 46% / 78% | **49% / 76%** |
| test, fragment | 93% / 97% | 93% / 97% |
| test, all categories (3,122 errors) | 75% / 90% | **76% / 90%** |
| test, clean text, all flags | 3.33 (117) | **3.22 (113)** |
| test, clean text, sure | 0.28 (10) | 0.28 (10) |
| test, clean flags from sentence-shape rules (comma, run-on, fragment) | 5, 10, 9 | **4, 6**, 10 |
| tune, run-on / comma splice | 32% / 63%, 43% / 71% | **48% / 75%, 54% / 77%** |
| tune, all categories (3,153 errors) | 77% / 92% | **79% / 92%** |
| tune, clean text, all / sure | 1.80 (62) / 0.17 (6) | 1.80 (62) / 0.17 (6) |
| all 14,318 tune sentences, flags (comma, run-on, fragment) | 54, 100, 22 | **49, 86**, 23 |
| … of which sure (comma, run-on) | 12, 8 | **8, 7** |
| ESL test, tips on (852) | 71% / 93% | 71% / 92% |
| ESL tune, tips on (924) | 75% / 91% | 75% / 92% |

Other categories moved by at most one point (test: agreement precision 89 → 90, affect/effect
precision 95 → 97, preposition precision 89 → 88, missing articles precision 75 → 73; ESL test
missing articles precision 74 → 73). The test split's extra clean fragment flag is one more
"no main verb" (by branch count: 9 verbless and 1 subordinate clause, from 8 and 1); its sentence was
not read. Hand-written corpora unchanged (development comma splices 90%, run-ons 50%; held-out
comma splices 80%, run-ons 67%); on the development corpus Folio now also finds the second join of
"The committee met in May it reviewed the evidence it then published…", which the label does not
mark. Speed: 5,000 clean words 41–56 ms, with 20 slips 72–112 ms (three runs each on a shared machine;
the build before this slice 49–57 and 83–92 ms in the same runs; budget 300 ms). Golden recall: tune
comma splices 54, run-ons 48; test comma splices 49, run-ons 31.

**Reading the numbers.** Run-on recall on the test split rose by five points and precision by four,
and the clean-text run-on flags fell from 10 to 6, with confident false flags unchanged (0.28 per
1,000 words; ceiling 1.0). The tune split gained far more (32% → 48%): many fixes answer kinds of
sentence seen there, and the test split is the fairer number. What is still missed: nouns read as
verbs in the middle of a noun phrase where only meaning decides ("the corresponding random variable
values the values…", "its author members of Congress respected…"), lower-case names that are also
common words ("congress agreed", "bacon played"), first sentences whose main clause the parser cannot
read (appositive subjects, free relatives, gerund subjects), and elliptical clauses ("only 9 percent
of whites do"). A trained tagger would help the first kind; it needs a permissively licensed gold
corpus, which remains the open question. Real student writing remains the missing test.

## 19. Folio's own engine is the default; Harper is opt-in (owner's decision, 2026-12-04)

On ~10,000 held-out sentences Folio's engine alone found 69% of errors with 91% precision, while Folio + Harper found 71% with 83% precision. The owner chose fewer wrong flags: `prose::Engine::default()` is now `Engine::Own`. Harper stays available as a second opinion that a student turns on per paper (`HARPER_SWITCH` in `rules_on`; the switch's `default_on` is false). Turning it off in `rules_off` still wins. Tests: `folios_own_engine_checks_alone_by_default`, and the deep-pass tests now turn Harper on explicitly. Harper remains a candidate for retirement once Folio's engine matches its recall.

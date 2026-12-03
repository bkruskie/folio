# ADR-0063: The interface in the student's language

Status: accepted (built; some screens still English, listed below).

## Context

Folio's interface was English only, written straight into the components. Many students write
in, or study in, another language. ADR-0051 listed "a translated UI" as not done. Folio is
offline, so translation cannot depend on any service, and the student's writing and sources must
never be translated. A paper's language (spelling and grammar, ADR-0050) is a different thing
from the language Folio speaks to the student in.

## Decision

1. **A small typed catalogue, in house.** `ui/src/i18n/` (about 300 lines): `en.ts` is the
   source catalogue (id → English), each language is a catalogue of the same ids (`es.ts`, typed
   `Catalog`, so a missing id fails the build). Messages use a subset of ICU MessageFormat
   (`{name}`, `{n, number}`, `{n, plural, =0 {…} one {…} other {…}}`, `{x, select, …}`) with plural
   rules from `Intl.PluralRules`; no library (the subset is all Folio needs, and the browser has
   `Intl`). Apostrophes are literal (unlike ICU) so "Folio's" reads as written. Components call
   `const t = useT()` and draw again when the language changes; tables built outside React use
   getters or functions so they are read in the current language. A message missing from a
   language shows in English and is reported (a warning in development, `missingMessages()` in
   tests). Dates, numbers and lists go through `formatDate`, `formatNumber`, `formatList`
   (`Intl`); the command palette's search ignores accents.
2. **Ids by area.** `area.name`, one area per screen or component family (app, shell, library,
   paper, layout, claims, assistant, reference, writing, people, integrity, guide, palette,
   settings, data, maplinks…), so a component that moves keeps its ids. The concept tools
   (ConceptDialog, ConceptLayer, ConceptPin, relations, ConceptTools, MapLinkEditor, linkEdit) are
   converted too. Sentences are whole messages with
   values, never joined from pieces; plurals and choices are in the message.
3. **English, Spanish and two pseudo-locales.** Spanish is complete (1,964 messages), neutral
   academic register, "tú". Pseudo-locales `qps-ploc` (accented, a third longer, inside `⟦…⟧`) and
   `qps-plocm` (the same, right to left) catch English left on screen, boxes that cut text off,
   and layout that does not mirror. They are in the picker in development builds only.
4. **Right to left.** `<html lang dir>` follow the language. Every stylesheet in `ui/src/app` and
   `ui/src/components` (including `system.css`) uses logical properties (`margin-inline-start`,
   `inset-inline-end`, `text-align: start`…); centred popovers keep their physical centring. The
   paper's page keeps its own direction (`dir="ltr" lang="en"`, the paper's language today).
5. **Settings › Language.** At the top of the Accessibility dialog (and the palette's "Interface
   language…"): Match system (Folio's best language for the system's, else English) or a
   language, kept on this computer (`localStorage` `folio.language.v1`, like the accessibility
   settings, so no new command). It says plainly that the paper's language is set per paper in
   the writing check and that the grammar engine checks English only; the writing check says so
   beside its "Paper's language: English" choice.
6. **Reports in the language.** `csm::lang::ReportLang` (`from_tag`, `tr`, `fill`, `translate`)
   with a phrase table keyed by Folio's English (gettext style; templates with `{}` holes take the
   values, a translation may reorder them with `{0}`). The citation report
   (`export::citation_report_in`, `citation_report_blocks_in`), the statement of AI use and the
   project report (`domain::provreport::{ai_statement_in, project_report_in, localize}`: headings,
   table headers, paragraphs and bullets of Folio's own words; table bodies are values) and the
   instructor report's cover (`export::instructor_pdf_in`) take a language; HTML reports carry
   `lang`. The window sends `lang` with `citations.report`, `provenance.ai_statement`,
   `provenance.report` and `export_document_dialog` (an optional argument of existing commands:
   no new command, no policy row). The student's and the sources' words are values and never pass
   through the table.
7. **Checked.** `i18n.test.ts` (formatter, Spanish completeness and the same values as English,
   no English left in Spanish, fallback reporting, system language, `Intl`, pseudo-locales);
   `hardcoded.test.ts` (a TypeScript-AST lint: JSX text, text attributes, string literals shown as
   children, outside the catalogue; an allowlist of words that are the same in every language and
   a list of screens not converted, which may only shrink); `screens.test.tsx` (the project screen,
   the palette and settings in Spanish; the pseudo-locale and right-to-left screens with no English
   word left; axe on each); `csm` lang tests, `export` Spanish citation report,
   `domain` `reports_are_written_in_the_interface_language` (every heading and table header of
   both reports has Spanish). `ui/e2e/locales.mjs` shoots the main screens in Spanish and both
   pseudo-locales against the real core with axe.

## Consequences

- New UI text goes into `en.ts` (and `es.ts`, or the build fails) and is read with `t`; the lint
  rejects text written into a component. `docs/translating.md` explains the syntax and how to add
  a language.
- Not translated yet: Project insights, Maps, the learning panel and review, source details, the
  source viewer, Glass Screen, the originality and citation-check views, OCR word boxes and the
  model role test; texts that come from the core (errors, writing-check rules, citation findings,
  import problems, milestone names and durations inside report sentences); the paper's own drawn
  labels ("Page break" in CSS, figure and table labels, which follow the citation style).
- The grammar engine stays English only; a paper in another language is a separate project.

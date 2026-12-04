# Translating Folio

Folio's interface speaks English and Spanish. This page explains how the translation works and
how to add a language. The design and its reasons are in ADR-0063.

## What is translated, and what never is

- **Translated:** every word Folio itself shows or says: menus, buttons, labels, tooltips,
  screen-reader names (`aria-label`), announcements, empty states, guidance, the command
  palette, settings, and the headings and fixed sentences of the reports Folio writes (citation
  check, statement of AI use, project report, instructor report).
- **Never translated:** the student's writing, their notes, claims and definitions, project and
  paper names, the sources and anything quoted from them. These are values, not interface text.
- **The paper's language is separate.** Settings › Language sets the interface language. A
  paper's language (for spelling and grammar) is set per paper in the writing check. Folio's
  grammar engine checks English only today. The settings dialog and the writing check say so.

## How it works

- `ui/src/i18n/en.ts` is the **source catalogue**: every message has an id (`area.name`, for
  example `paper.compareVersions`) and its English text. Ids are grouped by area (one area per
  screen or component family), so a component that moves keeps its ids.
- `ui/src/i18n/es.ts` gives the same ids in Spanish. Its type is `Catalog`, so a missing id is a
  build error (`npx tsc`).
- Components call `const t = useT();` and write `t("paper.compareVersions")`. Code outside
  React may call `t` from `ui/src/i18n/index.ts` directly. Never build a sentence by joining
  pieces: give the whole sentence one message, with values.
- The window's chrome (ribbon, title row, File page, panels, status bar; ADR-0065) is the
  `ribbon.*` area. `ui/src/app/chrome/ribbonStrings.ts` reads it as getters (`RS.paper.cite`),
  so code keeps one readable name per word. KeyTip letters (`RS.tabs.home.tip`) are keys and
  stay the same in every language.
- If a language has no text for a message, the English text is shown and the id is reported
  (a warning in development; `missingMessages()` in tests).
- Dates, numbers and lists go through `formatDate`, `formatNumber` and `formatList` in
  `ui/src/i18n/index.ts`, which use the browser's `Intl`. Do not call `toLocaleString()`
  directly.
- Folio works offline. Nothing is downloaded: catalogues are part of the app.

### Message syntax (a subset of ICU MessageFormat)

| Write | Means |
| --- | --- |
| `Open {name}` | a value, put in as it is |
| `{count, number} words` | a number in the interface language (`2,100` / `2100`) |
| `{n, plural, =0 {No sources} one {# source} other {# sources}}` | plural forms from `Intl.PluralRules`; `#` is the number |
| `{kind, select, quote {Quote} other {Figure}}` | one branch chosen by a value |

Braces cannot appear as literal text (pass them in a value), and apostrophes are ordinary
letters (unlike full ICU). A translation may use plural or select even where English does not,
but it must use the same value names as English (a test checks this). Every `plural` and
`select` needs an `other` branch.

### Reports written by the core

The core's reports take a language (`lang`, a BCP 47 tag such as `es`) from the window. Their
phrases live in `crates/csm/src/lang.rs`: the key is Folio's English exactly as the report
writes it, and a template's `{}` holes take the values (the translation may reorder them with
`{0}`, `{1}`). A phrase without a translation stays in English. Values (titles, notes, numbers,
quotations, file names) are never translated.

## Adding a language

1. Copy `ui/src/i18n/es.ts` to `ui/src/i18n/<tag>.ts` (for example `fr.ts`), rename the export,
   and translate every message. Keep the ids and the value names; adapt plurals to the language
   (Arabic needs `zero`, `one`, `two`, `few`, `many` and `other`).
2. Add it to `LOCALES` in `ui/src/i18n/index.ts`: id, its name in its own language, the `Intl`
   tag, and `dir: "rtl"` for a right-to-left language. The picker lists it, and it is chosen
   automatically when the system's language matches.
3. Add the language to the catalogue test in `ui/src/i18n/i18n.test.ts` (completeness and value
   names), as Spanish is.
4. For reports: add a variant to `ReportLang` in `crates/csm/src/lang.rs`, its tag in
   `from_tag`, and its phrase table, and a report test like
   `reports_are_written_in_the_interface_language` in `crates/domain/tests/provenance.rs`.
5. Run `npx tsc --noEmit -p .`, `npx vitest run` and `npm run check` in `ui/`, and the locale
   screenshots (below).

A partial catalogue may be typed `Partial<Catalog>` while it is being written; missing messages
then show in English and are listed by the tests.

## Checking

- `ui/src/i18n/i18n.test.ts`: the formatter, Spanish completeness and value names, fallback and
  reporting of missing messages, the system language, dates and lists, the pseudo-locales.
- `ui/src/i18n/hardcoded.test.ts`: no interface text written straight into a component (JSX
  text, text attributes such as `aria-label`, `title` and `placeholder`, and string literals
  shown as children). Words that are the same in every language (Folio, APA, PDF…) are listed in
  `ui/src/i18n/hardcoded.ts`; screens not converted yet are listed in the test and the list may
  only shrink. To see what is left in a file:
  `node --experimental-strip-types src/i18n/hardcoded.ts src/app/Maps.tsx`.
- `ui/src/i18n/screens.test.tsx`: the window in Spanish, in the accented pseudo-locale (no
  English word may be left) and right to left, each checked with axe.
- **Pseudo-locales.** `qps-ploc` shows every message accented and about a third longer, inside
  `⟦…⟧`: an English word left on screen, or a box that cuts its text off, stands out.
  `qps-plocm` does the same written right to left, with the window mirrored. They are offered in
  the picker in development builds.
- `ui/e2e/locales.mjs` shoots the main screens in Spanish and in both pseudo-locales against
  the real core, runs axe on each, and lists untranslated text it finds.

## Right-to-left layout

The window sets `<html dir>` from the language. Stylesheets use logical properties
(`margin-inline-start`, `padding-inline-end`, `inset-inline-start`, `text-align: start`), so
they mirror on their own; write new CSS the same way. The paper's page keeps its own direction
(`dir="ltr" lang="en"` today, as the paper's language is English). The ruler follows the page, and the
tooltip layer is placed at screen coordinates measured in script; those two are the only
physical left/right positions in the chrome.

## What is not translated yet

- Screens: none. Since ADR-0068 every screen is in the catalogue, and `hardcoded.test.ts` keeps
  it that way (its list of unconverted screens is empty).
- The guide (`docs/guide/`): Start here and The window are in Spanish; the other chapters are
  shown in English with a notice until `docs/guide/es/` has them (same file names and anchors).
- Texts that come from the core: error messages, the writing check's rule titles and
  explanations, citation-check findings and step details, import problems, file-type names,
  milestone names inside reports, and durations inside report sentences.
- The paper's own labels drawn into the page (for example the "Page break" marker drawn by CSS,
  figure and table labels such as "Figure 1", which follow the paper's citation style).

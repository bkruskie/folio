# Design review: every screen, one visual language

December 2026. The owner asked for everything polished: a warm cream academic workspace like Docs
and Word, serif documents, an ink-blue accent, calm; dark and high-contrast themes; icons always
with words. This review looked at every screen, wrote down what was inconsistent, fixed it, and
checked the window at the sizes students use and at 200% text. Decision record: ADR-0054.

How it was checked (all against the real core through the screens bridge, nothing staged):

- `ui/e2e/journey.mjs`: the student's journey, screenshots 70–134, axe (every WCAG 2.2 A/AA and
  best-practice rule plus colour contrast) on every screen in light, dark and high contrast.
- `ui/e2e/scenarios/run.mjs`: the 15 use-case scenarios (import problems, draft recovery, OCR
  comparison, review mode, 200 sources with filters, a screen-reader user…).
- `ui/e2e/viewports.mjs` (new): twelve screens at 1280×800, 1440×900 and 1920×1080, each at
  100% and 200% interface text, checked for a window that scrolls, a panel that needs sideways
  scrolling, controls past the window's edge, text cut off by its box, and controls drawn over
  each other; plus the Reference panel and Packs in light, dark and high contrast.

Pictures: `docs/screenshots/design-review/before-*.png` (the UI as it was) and `after-*.png`.

## What was wrong across the whole window

These were not one screen's problems; they came from each feature styling its own pieces.

| Piece | Before | Now |
|---|---|---|
| Buttons | Five looks for the same job: `.fo-primary` (6×12 px padding), `.fo-secondary` defined three times (ink text in one file, accent text and accent border in two others; which won depended on CSS load order), `.fo-ref-btn`, the paper's bordered toolbar buttons, and unclassed buttons styled per panel (comments, writing check, find bar, cite list, compare…). Heights from 22 to 34 px. A disabled primary was a faded blue that read as "loading". | One set in `src/components/system.css`: primary (the one main action of a place), secondary, quiet (tools in a row), link. All 28 px, icon before word, same radius and focus ring. Unclassed buttons in panels and dialogs are secondary buttons (zero specificity, so a feature's layout still wins). Disabled is flat and muted. |
| Links | `.fo-link` forced to 12 px, so a link inside a 13 px sentence shrank. | The size of the text around it; underline 1 px, 2 px on hover. |
| Tags and badges | `Badge` (icon + word) shared the `.fo-tag` class, and `app.css` loaded after `guide.css` reset it to `inline-block`: the icon touched the word with no gap on every evidence card, claim, Glass Screen layer and source-detail field. The Reference panel, the originality report and the component library each had their own tag. | One tag: 11 px, icon then word with a 4 px gap, tone tint; the four kinds share it. |
| Tabs | Five tab styles: the workspace tabs, the right panel tabs, Insights/Maps tabs (whose `.fo-tabs` class collided with the paper's tab bar and picked up its background band), originality tabs (accent text) and assistant modes (tabs that wrapped into two ragged rows). | One tab look (ink-soft words, the chosen tab in ink with an accent rule; hover draws a faint rule, not a filled box). The paper's own tab bar is `.fo-doctabs`. Assistant modes are chips that wrap cleanly. |
| Form fields | The same field style (border, radius, padding, paper background) written out 30 times, with small differences (4/6/7/9 px padding, `--fo-line` or `--fo-field-line` borders, some without a text colour). | One field rule; features keep only widths. |
| Headings | Page titles at 15, 18 and 20 px, serif or sans depending on the screen (Citation check 18 serif, Originality 20 serif, Source details 15 sans); section titles serif 15 in some screens, sans 15 in others. Paper dialogs' titles 15 px sans while the shared dialog used 18 px serif. | Page titles serif 18, section titles serif 15, panel labels 11 px uppercase, dialog titles serif 18 with a rule under them, everywhere. |
| Notices | Ten class names for "a sentence in a tinted box" with different padding, radius and size. | Three: information, caution, problem. |
| Class collision | `.fo-ref` was both the assistant's passage marker `[1]` (11 px, bold, info blue on an info tint) and the Reference panel's root: the whole panel was drawn as a blue-tinted 11 px block, so the dictionary's headings and definitions came out as small blue serif text. | The marker is `.fo-passref`, the panel `.fo-refpanel`. |

## Screen by screen

### Main workspace (top bar, project panel, status bar)

- Before: at 125% text the top bar wrapped and left the offline badge alone on a second row
  (before-top-bar-125.png); at 160% it took three rows. The project name, tagline and theme word
  never gave way.
- Now: one row. The project name shortens first, then the tagline, the word "Theme" and the
  words of Actions and Writing mode go (the buttons keep their names and tooltips); only a
  window narrower than 700 interface pixels wraps (after-top-bar-125.png).
- Next steps: the action ("Open the check") squeezed the step's words into three lines; it now
  sits under them, and the card's padding matches the other cards.
- The source list: "Source details" was a second underlined line under every source, so the
  list read as a column of links (before-source-details.png). Each source is now one row: its
  name with what was read under it, and a quiet "Details" button with an icon on the right (its
  name is still "Source details", described by the file name). The open source is tinted in the
  accent, not grey. A file Folio could not read keeps its reason under the row.
- The empty paper said "No paper yet." beside a button; it is now an empty state like every other
  panel: what the paper is for and "Start a paper" (after-new-project.png).

### Sources list, source viewer, filters, import problems

- Import problems and the filter fields now use the shared notice and fields; the filter fields
  line up at 28 px (after-source-filters.png, after-import-problems.png).
- Highlight chips in the reader use the secondary look instead of a grey pill with a faded
  disabled state.

### Source details

- The heading was 15 px sans, unlike every other page title; it is serif 18 with the file name as
  its subtitle. The card padding, field labels (12 px, ink-soft, above the field) and status tags
  match the rest (after-source-details.png).

### Claims and evidence

- Badges have their gap back (before-badges.png / after-badges.png). "Add claim" disabled is flat.

### Paper editor, menus, toolbars, dialogs

- Before: three rows of bordered buttons with letters for icons (B, I, U, "Sc", "Tx", "⯇", "≡",
  "☰", "⇤", "▮", "🖌", "¶…") and words with no icons (Cite…, Footnote…, Equation…, History…),
  every button boxed, so the bar read as a grid of keys (before-paper-toolbars.png).
- Now: quiet tools in groups split by hairlines, as in Word and Docs. Formatting has Lucide icons
  (bold, italic, underline, strikethrough, super/subscript, small capitals, text colour,
  highlight, clear formatting, format painter, alignment, indents, lists, table, link,
  paragraph, page setup, styles); inserting and reviewing tools have icon and word. A pressed
  tool is tinted. Every tool's name is unchanged and its tooltip now also shows on keyboard
  focus (it was a `title`, which keyboard users never see).
- When the paper's column is narrow (side panels open), the less used tools (undo, redo, find
  and the panel toggles) show their icon only, and below 620 px every tool does; the name stays
  on the button and in its tooltip. This is measured on the toolbar itself
  (`paper/toolbarFit.ts`), so each toolbar keeps to two rows at 1440×900 with both side panels
  open (after-paper-toolbars.png, after-dark-paper.png).
- The paper's dialogs (paragraph, page setup, styles, links, equations…) had 15 px sans titles
  and no rule above their buttons; they now match the shared dialog.
- The style and typeface selects were as wide as their longest option; they are sized to what
  they show.

### Glass Screen

- Its secondary buttons ("Ask Glass Screen", "Save description") had their own accent-bordered
  style; they are the shared secondary buttons. Layer headings and badges line up.

### Assistant, Models, model doctor

- Modes wrapped into a ragged second row of tabs (before-assistant.png); they are chips.
- Models: "Test connection" and "Add a model…" broke inside their buttons ("Test / connection")
  and the reachable badge broke in two (before-models.png); the row now wraps as a whole and
  nothing breaks inside a button or tag (after-models.png).

### Reference panel and Packs (new, never polished)

- Before: the panel inherited the passage marker's style (above): a blue tint behind everything,
  11 px bold text, the dictionary's headings and definitions as small blue serif text, a search
  button with no word (before-reference.png, before-reference-dark.png, before-packs.png).
- Now it reads like a printed dictionary: section labels like the other panels ("DICTIONARY AND
  THESAURUS · WORDNET 3.1"), the headword large and serif with its class in italics, numbered
  senses in serif, related words as chips, register labels as tags, "Look up" with icon and word
  (after-reference.png, after-reference-dark.png). The Packs dialog uses the same headings,
  buttons and notices, and scrolls inside the window instead of running past its bottom edge
  (after-packs.png).

### Writing check, originality, citation check

- Writing check: the filter chips are the same height as the other chips; the fix buttons are the
  shared primary and secondary buttons.
- Originality: its title was 20 px (every other page 18), its tabs accent-coloured (every other
  tab ink), its category tags pill-shaped and bold; all now shared.
- Citation check: its secondary buttons were accent-bordered by a rule in `citations.css` that
  also restyled Glass Screen's; now shared.

### Maps

- The source map's drawing was a fixed 1,100 px wide inside a ~990 px card at 1440×900, so the
  Sources column was cut off at the right with no visible scrollbar (before-source-map-1440.png).
  The drawing now scales to fit its card (down to 640 px, then it scrolls), so all three columns
  show (after-source-map-1440.png).

### Insights and the AI statement

- Tabs and header are shared. The statement inside the report frame is the exported document,
  drawn by the core; its look is the export's and was left as is.

### Project details, accessibility settings, command palette, tour, review mode

- Project details and Accessibility use the shared fields and dialog; long dialogs scroll inside
  the window at any text size.
- Settings › Accessibility: interface text now goes to 200% (WCAG 1.4.4), not 160%.
- Command palette, tour and review banner were already consistent; they pick up the shared
  buttons.

### Draft recovery, OCR compare, packages and backups, capture

- These use the shared buttons and notices; the OCR comparison dialog and the package forms got
  the shared fields. No layout changes were needed.

## Sizes and large text

Checked by `ui/e2e/viewports.mjs` on twelve screens.

| | Before | Now |
|---|---|---|
| 1440×900, source map | Sources column cut off | All columns show |
| 1440×900, paper with both panels open | Five rows of bordered buttons (three of formatting, two of tools) | Four rows of quiet tools (two and two); three with the right panel hidden |
| Largest interface text | 160% | 200% |
| 160%/200% on 1280×800 | The three panels wrapped under one another in no useful order: the right panel could come first, the page last, and the paper's toolbars took the whole height (before-paper-1280-160.png, before-source-1440-160.png) | Below 1000 interface pixels the page being worked on fills the window and the project and evidence panels follow it, full width; on a short window the paper's bars scroll with the page, so the page is never squeezed to nothing (after-paper-1280-200.png, after-source-1440-200.png, after-reference-1440-200.png) |
| Choosing a source or a tool at 200% | The page changed out of sight, above the panel | The page is brought into view (after-citation-check-1440-200.png) |
| Findings at 1280×800, 1440×900, 1920×1080 × 100%/200% | — | 0 (window scrolling, sideways panels, controls past the edge, cut-off text, overlapping controls) |

The journey's axe run (light, dark, high contrast): 0 findings. `npm run check`: every colour
from the tokens, every text pair at 4.5:1 (7:1 in high contrast).

## Before and after

| Before | After |
|---|---|
| ![](screenshots/design-review/before-reference.png) Reference panel drawn as small blue text | ![](screenshots/design-review/after-reference.png) Laid out like a dictionary |
| ![](screenshots/design-review/before-reference-dark.png) Reference panel, dark | ![](screenshots/design-review/after-reference-dark.png) Reference panel, dark |
| ![](screenshots/design-review/before-packs.png) Packs: runs past the window | ![](screenshots/design-review/after-packs.png) Packs: shared headings, scrolls inside |
| ![](screenshots/design-review/before-paper-toolbars.png) Paper: boxed letters and words | ![](screenshots/design-review/after-paper-toolbars.png) Paper: quiet tools with icons |
| ![](screenshots/design-review/before-dark-paper.png) Dark paper | ![](screenshots/design-review/after-dark-paper.png) Dark paper |
| ![](screenshots/design-review/before-source-details.png) Source details, link under every source | ![](screenshots/design-review/after-source-details.png) One row per source, page title like the others |
| ![](screenshots/design-review/before-badges.png) Badge icons touching their words | ![](screenshots/design-review/after-badges.png) Badges with their gap |
| ![](screenshots/design-review/before-source-map-1440.png) Source map cut off at 1440×900 | ![](screenshots/design-review/after-source-map-1440.png) Source map fits |
| ![](screenshots/design-review/before-models.png) Models: words broken inside buttons | ![](screenshots/design-review/after-models.png) Models: rows wrap whole |
| ![](screenshots/design-review/before-assistant.png) Assistant modes as ragged tabs | ![](screenshots/design-review/after-assistant.png) Modes as chips |
| ![](screenshots/design-review/before-top-bar-125.png) Top bar wraps at 125% | ![](screenshots/design-review/after-top-bar-125.png) One row at 125% |
| ![](screenshots/design-review/before-new-project.png) "No paper yet." beside a button | ![](screenshots/design-review/after-new-project.png) An empty state like the others |
| ![](screenshots/design-review/before-paper-1280-160.png) 160% (the old largest) on 1280×800 | ![](screenshots/design-review/after-paper-1280-200.png) 200% on 1280×800 |
| ![](screenshots/design-review/before-source-1440-160.png) 160% on 1440×900: panels in no order | ![](screenshots/design-review/after-source-1440-200.png) 200% on 1440×900: the page first |
| | ![](screenshots/design-review/after-reference-1440-200.png) The Reference panel at 200% |
| ![](screenshots/design-review/before-import-problems.png) Import problems | ![](screenshots/design-review/after-import-problems.png) Import problems |
| ![](screenshots/design-review/before-source-filters.png) 200 sources with filters | ![](screenshots/design-review/after-source-filters.png) 200 sources with filters |
| ![](screenshots/design-review/before-draft-recovery.png) Draft recovery | ![](screenshots/design-review/after-draft-recovery.png) Draft recovery |

## Left as recommendations

- (Done in ADR-0065: the paper opens with no side panel, and Auto zoom fits the page.)
- The AI statement and other reports are drawn by the core with their own fonts; they match the
  exports, not the window.
- (Done in ADR-0065: review mode's ribbon leaves the editing tools out.)
- The welcome card, tour and empty states are consistent; their words were not rewritten.

## Paper first: the ribbon and panels on demand (ADR-0065)

December 3. The owner: the project and side panels "get in the way"; the paper should come
first, with tools on top in a balance of Word's ribbon and Docs' compactness. Checked by
`ui/e2e/ribbon.mjs` against the real core (0 findings): axe on every screen, no window scrolling,
no ribbon overflow or clipped text or blank controls or shared icons on any tab from 1920 to
500 px, KeyTip chips at least 3 px from every word, icon and rule, the ruler on the page's edges
at four zooms, four widths, with panels and the outline, and Auto zoom fitting the page at 700
and 500 px. The journeys and the 17 scenarios run on the new window (`ui/e2e/ui.mjs`).

| Before | Now |
|---|---|
| Permanent project panel (projects, tools, Next steps, sources) and right panel (evidence, assistant, reference) at every moment; the page had about half of 1440×900 | The page alone on the canvas (screenshots/ribbon/01-writing-light.png, 02-writing-dark.png); sources, evidence, the assistant and the paper's panels open when a tool needs them, with pin and close, and close when the task is done |
| A top bar, the paper's menu bar and two toolbars, plus document tabs and a paper tab row | A title row ("Project › paper", Quick Access Toolbar, search, record, offline, Pass to member, Export) and the ribbon (03-tab-*.png); document tabs only while a source is open |
| Tools as words and boxes in one long row | Word's layout: big tools, small rows, group names, ▾ menus with an icon per entry, ↘ launchers only where the dialog does more |
| "Why?" links and paragraphs in panels | An ⓘ with one or two sentences and the guide; empty states as icon, one line, one button |
| Zoom and view in the paper's View menu | Word's status bar (page, words, proofing, saved, zoom with Auto); View is views only |
| A sidebar library of links | A start page like Word's File › Home (15-library.png) |
| Review mode showed the editing toolbars | Review mode leaves out every tool that changes the paper (14-review-mode.png) |

The ribbon folds to its tabs (11-collapsed.png) and shrinks one step at a time in narrow windows
(13-home-700.png); KeyTips show as chips (10-keytips-home.png); File › Info is Word's Info page
(08-file-info.png).

In the interface languages (ADR-0063), the ribbon, title row, File page, panels and status bar
read every word from the catalogue's `ribbon.*` area, with complete Spanish (Word's own Spanish
names where Word has the tool: Inicio, Disposición, Portapapeles, Copiar formato…). Checked in
`ribbon.mjs` in Spanish and in the right-to-left pseudo-locale on every tab, at 1440 and 900 px
(16-es-tab1.png, 16-qps-plocm-tab1.png, 16-es-900.png): nothing untranslated, cut off or
overflowing, the window mirrored and the ruler still on the page. Longer words (German-length
pseudo-locale) wrap in big buttons up to 16 characters; the title row gives way names first, then
the search box's words, then Pass to member's label.

# ADR-0054: One visual language, and the window at every size

Status: accepted (built).

## Context

ADR-0038 gave Folio one set of colour, type and spacing tokens and ADR-0051 shared components
for badges, icon buttons, panel headers and empty states. The pieces in between (buttons, links,
fields, tabs, tags, notices, headings, dialogs) were still styled by each feature, and the same
class could be defined in several files with different values, so which look won depended on the
order Vite bundled the CSS. The design review (`docs/design-review.md`) found five button styles,
five tab styles, field styles written out thirty times, page titles at three sizes, a badge whose
icon lost its gap, and a class name (`.fo-ref`) shared by the assistant's passage marker and the
whole Reference panel. The window had only been looked at in one size; at large text its three
columns wrapped under one another in no useful order, and the source map was cut off at
1440×900.

## Decision

1. **One stylesheet for shared pieces.** `ui/src/components/system.css`, imported last in
   `main.tsx`, is the single definition of buttons (primary, secondary, quiet, link), form
   fields, page and section headings, tabs, tags, notices, cards and table headers. A feature
   stylesheet lays its pieces out (widths, gaps, grids); it does not restyle them. Rules for
   elements without a class (an unclassed `button`, every `input`/`select`/`textarea`) are
   written inside `:where()`, so they have no specificity and any feature rule still wins.
2. **One look per job.** Every button is 28 px with its icon before its word; a disabled button
   is flat and muted, never a faded accent. Links take the size of their text. Tabs: ink-soft
   words, the chosen one in ink with an accent rule. Tags: 11 px, icon and word, tone tint.
   Page titles serif 18, section titles serif 15, panel labels 11 px uppercase, dialog titles
   serif 18 over a rule. Notices: information, caution, problem.
3. **Toolbars like Word and Docs.** The paper's tools are quiet buttons with Lucide icons; tools
   that insert or review keep their word. How much room a toolbar has is measured on the toolbar
   (`paper/toolbarFit.ts`, a ResizeObserver: a CSS container query would make the toolbar the
   containing block of the `position: fixed` dialogs drawn from it). With less room the less used
   tools show their icon only; their names and tooltips (now shown on keyboard focus too) stay.
4. **The window at every size.** Sizes are judged in interface pixels (the window's width after
   Settings › Accessibility's text size), with container queries on the window (`.fo-app`), not
   media queries. The top bar stays one row and gives up the project name, tagline and words of
   secondary buttons first. Below 1000 interface pixels the page being worked on fills the window
   and the side panels follow it, full width; below 620 px of height the paper's bars scroll with
   its page; choosing a source or a tool in the project panel brings the page back into view
   (`FollowPageWhenStacked`). Interface text goes to 200% (WCAG 1.4.4). Drawings that are wider than their card
   (the maps) scale to fit it down to a readable size, then scroll.
5. **Checked.** `ui/e2e/viewports.mjs` shoots twelve screens at 1280×800, 1440×900 and
   1920×1080, each at 100% and 200%, and fails when the window scrolls, a panel needs sideways
   scrolling, a control is past the window's edge, text is cut off by its box, or two controls
   are drawn over each other. The journey's axe run in three themes and `npm run check` stay as
   they were.

## Consequences

- New UI uses the shared classes (`fo-primary`, `fo-secondary`, `fo-quiet`, `fo-link`, `fo-tag`,
  the notice classes) or no class at all; a new look for a shared piece goes into
  `system.css`, not a feature file.
- Accessible names did not change, except the paper's "+ New paper" (now an icon and "New
  paper") and the Reference panel's search button, which now shows its word.
- Not done: the paper still opens with the Passage history panel (it hides part of the page at
  1440×900 with both side panels open); reports drawn by the core keep the export's look.

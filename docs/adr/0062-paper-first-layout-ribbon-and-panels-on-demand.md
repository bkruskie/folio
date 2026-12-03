# ADR-0062: Paper-first layout: the ribbon, and panels on demand

Status: accepted (built).

## Context

The owner (Dec 3): "the project panel and side panel really just get in the way… the area where
the paper is actually written should be the primary focus first." He asked for traditional
behaviour, a balance of Word's tabbed ribbon and Google Docs' compact menu and toolbar (the
references are in `docs/design/reference/`), with side panels only when they are truly needed.
While the work was under way he sent a series of critiques, all applied here:

- the ruler must line up with the page;
- the word "Paper" should not appear twice;
- zoom belongs in the status bar;
- the View tab is for views only;
- groups get Word's ↘ launchers;
- no blank or identical icons;
- no clipped dropdowns;
- Word-like Insert, Layout, References, Research and Review tabs;
- KeyTips that never cover a word;
- a Quick Access Toolbar;
- shrinking in Word's steps;
- icons doing most of the talking, with an ⓘ for explanations.

Before this, the window had a permanent project panel on the left (projects, tools, Next steps,
sources), a permanent right panel (evidence, assistant, reference), a top bar, the paper's own
menu bar and two toolbars, and the document tabs. At 1440×900 the page had about half of the
window.

## Decision

1. **The page is the window's centre.** By default the page sits alone on a calm canvas: no left
   panel and no right panel. Above it are a title row and the ribbon; below it, the status bar.
   Document tabs appear only when a source is open beside the paper, and they carry the
   documents' own names. With one paper, the title row carries its name
   ("Project › paper", each clickable to rename). A ▾ next to it switches papers or starts a new
   one.
2. **The ribbon** (`ui/src/app/chrome/Ribbon.tsx`, contents in `ribbonTabs.tsx`). File opens a
   Word-style File page (`Backstage.tsx`) with these sections:
   - Info: action cards and Properties (`InfoPage.tsx`), and Next steps.
   - New: paper, project, import, archive, archived papers.
   - Open: projects and review of a `.folio` file.
   - Export and Print.
   - Files and backups.
   - Options: accessibility, theme, contrast, Capture.
   - Help.

   The tabs are Home, Insert, Layout, References, Research, Review, View and Help, plus a
   contextual Table tab while the cursor is in a table. An Assistant button that is always there
   (and never pushy) sits at the right of the tab row.

   Tools are laid out as in Word:
   - two rows of small tools, and big tools (icon over word) spanning both rows;
   - group names underneath;
   - ▾ menus whose entries each have their own icon;
   - ↘ launchers only on groups whose dialog does more than the row: Font (a new dialog with a
     preview), Paragraph, Styles, Page setup, Citations and Proofing.

   Every tool is a **command** (App.tsx, the wiring files, `paperCommands.ts`): the ribbon and the
   command palette run the same thing, and a tool whose command is not available here is not
   drawn. No dead buttons. Every action of the old project panel, top bar and the paper's menus
   and toolbars has a place. The paper's tools reach the ribbon through `paperBridge.ts`: the open
   editor publishes itself, its settings, its view, its panel and what opens its dialogs. A paper
   rendered without the window (tests) keeps its own toolbars.
3. **Side panels open when an action needs them and close when it is done.** Examples:
   - Research › Sources opens the sources panel.
   - Reading a source opens the evidence panel beside it, and going back to the paper closes
     them.
   - The Assistant button opens the assistant.
   - Review › Writing check, Comments, Passage history, Versions and Compare open the paper's
     panels.

   Each panel (`PanelFrame.tsx`) has a head with its name, a pin and a close button. Esc closes
   it. Focus is never lost: a panel opened from the chrome takes the focus, and closing it puts
   the focus back where it was (or on the page). Only a **pinned** panel is remembered
   (`folio.pins.v1`). Project navigation moved to the File page and Research. Next steps moved to
   File › Info (and the palette).
4. **Status bar like Word's.**
   - Left: Page X of N, words (opens Word count), the proofing icon (opens the writing check; a
     dot when it has findings) and Saved.
   - Right: recording, the record's shield, ⓘ, saved-on-this-computer, and zoom (− slider + and
     a % menu with 50–200%, Fit the width and Whole page).

   Ctrl+scroll and Ctrl+=/− still zoom. View › Zoom has Word's Zoom group too.
5. **The ruler is drawn over the page.** It measures the sheet and its text column where they
   are on screen, so its ends are the page's edges at every zoom, text size and window width,
   with any panel open. The margins are shaded and 0 is the left margin. A **title page** (APA,
   Chicago) is shown above the paper as page 1, from the title-page details. It is read-only in
   place, with "Edit title page".
6. **Keyboard and accessibility.**
   - The tabs are a tab list (arrow keys choose, Down enters the tools).
   - Each tab's tools are a toolbar with one Tab stop and arrow keys; a text field keeps its
     arrows until the caret is at its end.
   - **KeyTips**: release Alt (or F10) and the tabs show letters, then the tools do. Alt+letter
     opens a tab directly. Letters are matched by physical key (`KeyboardEvent.code`), so
     Option+letter works on a Mac and no OS menu is involved (Tauri has no native menu bar here).
     Esc steps back and a click hides them.
   - The chips sit under their tab or tool, and the rows open up while they show, so no chip
     covers a word or an icon.
   - Every tooltip carries the key path ("Bold (Ctrl+B) · Alt, H, B"), and Help › KeyTips lists
     them all. Ctrl+F1 folds the ribbon.
   - Tooltips for the chrome are drawn in one layer above everything (`TipLayer.tsx`) and are
     kept inside the window.
   - F6 visits the title row, the ribbon, any open panel, the page and the status bar.
   - Disabled tools stay focusable (`aria-disabled`) and say why.
7. **Icons first, with ⓘ.** Ribbon tools show their icon; words appear on big tools and where an
   icon alone would be ambiguous, and the accessible name is always the full name. Explanations
   in the panels this work moved are a single ⓘ button (`InfoTip.tsx`): "About <tool>", one or
   two sentences, "Read more in the guide" (anchors `guide://sources`, `evidence`, `record`,
   `next-steps`, `writing-check`; they open File › Help until the illustrated guide exists).
   Empty states are an icon, one line and one action.
8. **Shrinking like Word.** One step at a time, least important groups first:
   1. small tools lose their words;
   2. big tools become small;
   3. the group becomes one button that opens it;
   4. it goes under a final "More" button.

   It grows back the same way.
9. **Quick Access Toolbar** in the title row: Undo, Redo, Save and Writing check to start with,
   with KeyTips 1–9. Right-click a tool (or Shift+F10) to add or remove it; the ▾ offers common
   tools. It is kept per user (`folio.qat.v1`). **Ribbon display options** (the ▾ at the right of
   the tab row) are Full-screen writing (title row and ribbon appear when the mouse reaches the
   top or focus enters them; Esc leaves), Show tabs only, Always show the ribbon, and the Quick
   Access Toolbar.
10. **Review mode** keeps the same chrome without the tools that change the paper or the project
    (commands marked `edits`). Tabs left with nothing go.
11. **Hooks for later work**: `requestStyleChange()` (a style-change preview dialog can take it
    over) and `openSourceManager()` (a fuller source manager; today it opens the sources panel).

## Consequences

- New UI actions are commands. They are drawn on a ribbon tab by id in `ribbonTabs.tsx`. Every
  word of the chrome is in the message catalogue (ADR-0063) under `ribbon.*` in `src/i18n/en.ts`
  and `es.ts`; `chrome/ribbonStrings.ts` reads them as getters (`RS.paper.cite`), so the ribbon
  follows the interface language whenever it is drawn. KeyTip letters stay the same in every
  language (they are keys, not words). The chrome's CSS uses logical properties, so the ribbon,
  title row and status bar mirror in a right-to-left language; the page and its ruler keep the
  paper's own direction.
- Concepts (from the concepts work) are on Research › Learning: Concept (mark the selected words
  in one step, `p-concept`), Learning review, Show concepts (the concept layer, a check box),
  Concepts and Question.
- `ui/e2e/ribbon.mjs` checks the window against the real core and fails on:
  - any axe finding, a window that scrolls, or a ribbon row that overflows;
  - a ruler more than 1 px off the page (at four zooms, four widths, with panels and the
    outline);
  - a blank control, cut-off text, or two tools on one tab with the same icon (every tab at
    1920–500 px);
  - a KeyTip covering a word or icon.
  - in Spanish and in the right-to-left pseudo-locale: words on any tab or in the title row and
    status bar that are not from the catalogue, cut-off or blank controls, a title row that
    overflows (1440 and 900 px), and a window that is not mirrored.

  The journeys and scenarios use `ui/e2e/ui.mjs` to reach tools and panels.
- The project panel is gone except as the library with no project open. Its source list, filters,
  import problems and source details are the sources panel.
- Not built (left out of the ribbon, rather than shown as dead buttons):
  - Insert: Picture from a file, Chart, Text box.
  - Layout: Hyphenation and the Arrange group (the editor cannot position pictures).
  - References: endnotes, Index, Table of authorities, Insert caption.
  - Review: Previous/Next/Delete comment, Apply all for grouped writing findings, and the
    Instructor report entry.
  - Editing the title page in place, and the Quick Access Toolbar under the ribbon.

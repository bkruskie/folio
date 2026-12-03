# ADR-0051: Guidance, icons, the command palette and accessibility settings

Status: accepted (built).

## Context

The owner (Dec 2): the UI must guide the user, and features, icons and accessibility must be at the
forefront, polished across every screen. Folio already had tokens, two themes checked at 4.5:1, a
focus ring and some Lucide icons (ADR-0038), but most actions were text links separated by "·",
empty panels said "Nothing saved yet", status tags were words on a tint, there was no way to find
an action by name, and only colour contrast was checked by axe in Chrome.

## Decision

1. **One icon set.** Lucide (`lucide-react`, ISC; notice in `ui/THIRD_PARTY_NOTICES.md`), imported
   one icon at a time so only those used are bundled. Every project tool, tab, panel header, banner,
   status-bar item and top-bar action has an icon beside its word. An icon-only button
   (`IconButton`) always has an accessible name and a tooltip that shows on hover *and* on keyboard
   focus (a `title` alone never shows for keyboard users); with a shortcut it carries
   `aria-keyshortcuts`.
2. **Status in a word with an icon.** `Badge` (`ui/src/components/guide.tsx`) maps a kind
   (verified, unverified, observed, declared, suggested, contested, from file, typed, AI, OCR, found
   word for word, not found, waiting, rejected) to an icon and a tone; the word carries the meaning.
   Evidence, claims, Glass Screen layers and source-detail fields use it.
3. **Guidance that never blocks.** A first-run welcome card in the empty page (not a modal) says how
   Folio works and offers a one-minute tour; the tour is a non-modal card at the bottom of the window
   that outlines one part at a time (the rest of the window keeps working; Esc ends it). Both are
   remembered (`localStorage` `folio.guide.v1`, like the panel sizes) and can be shown again from the
   palette or the shortcut sheet. Empty panels (`EmptyState`) say what the panel is for and the next
   step, with a button. "Why?" popovers (`HelpPopover`, texts in `ui/src/app/concepts.ts`) explain
   sources vs. evidence, claim kinds, observed/declared/suggested, the record, the six-step citation
   check and the originality categories in plain words.
4. **Next steps from real state.** Each project shows its next step (sources → evidence → claims →
   draft → citation check → originality → export) and, folded, all seven. A step is ticked only from
   what the core reports: file, evidence and claim counts, the active papers' words, `citations.check`
   in the project's style (no "problem" findings and at least one unit), an originality report that is
   not stale, and the record's `first_export` milestone. Exports are not written to the record today,
   so the export step is never ticked and says so rather than guessing.
5. **Every action by name and by key.** `commands.ts` holds every window action (id, words, group,
   shortcut, why it is unavailable). The command palette (Ctrl/⌘+K; Ctrl/⌘+Shift+K works inside the
   paper, where Ctrl/⌘+K inserts a link as in Word and Docs) lists and filters them and shows an
   unavailable action with its reason. The shortcut sheet (Ctrl/⌘+/) lists Folio's, the window's and
   the paper's keys. Shortcuts are written once as `Mod+…` and shown as Ctrl or ⌘; a key already used
   by the focused control is left to it. F6/Shift+F6 move between the parts of the window.
6. **Keyboard and screen readers.** Skip links; landmarks for every part, including the panel
   handles; one Tab stop per list with arrow keys, Home and End (`useRovingFocus`); arrow keys in tab
   lists; a polite/assertive live region (`announce`) for settings changes and failures; focusable
   scrollable regions (equations, run output, OCR text); paper dialogs no longer put `role=dialog`
   on a `form`, and the paper tab list holds only tabs.
7. **Settings › Accessibility** (`AccessibilitySettings.tsx`, `a11y.ts`): interface text size
   (90–200% since ADR-0054, CSS `zoom` on the window, which still fits the screen), paper and source page size
   (80–200%, on top of the paper's own zoom, screen only), contrast (match system / standard / high),
   theme and motion (saved by the core as before), Atkinson Hyperlegible (OFL, bundled from
   `@fontsource`) for the interface and optionally the pages on screen (exports keep the paper's
   fonts), underlined links, and 44 px targets. Presentation state of this window, kept in
   `localStorage` `folio.accessibility.v1` and applied as attributes on `<html>`.
8. **High contrast is a token set.** `tokens.json` `highContrast.light/dark` carry the same roles;
   `npm run check` requires 7:1 for every text role on every surface and every listed pair, 3:1 for
   focus and borders, including the light islands. It applies with `data-contrast="high"` or, with no
   choice saved, when the OS asks (`prefers-contrast: more`), on top of the light or dark theme.
9. **Checked on every screen.** The vitest setup runs axe on the screen every test leaves (any
   finding fails; landmark coverage only for whole windows; contrast is left to the token check and
   Chrome). `ui/e2e/journey.mjs` runs every WCAG 2.2 A/AA and best-practice rule plus contrast on
   every screen it shoots, in light, dark and high contrast, and fails on any finding. Target size
   (2.5.8) is met: controls that are not words in a sentence are at least 24 px, and checkboxes inside
   the paper (where the editor surrounds them) are 24 px.

## Consequences

- New panels use `PanelHeader`, `EmptyState`, `Badge` and `IconButton`; a new action is added to the
  command list in `App.tsx` so it is in the palette and on the sheet.
- A new colour role needs a high-contrast value too (the check fails otherwise).
- Archiving a paper asks first and can be undone; archived papers are listed and can be brought back
  (`document.unarchive`, already granted to the student).
- Not done: a translated UI, per-project memory of the folded "All steps", a tour step inside the
  paper's menus, and recording exports in the record (core).

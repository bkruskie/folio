# ADR-0038: Folio's design tokens, dark theme, writing mode and panels

Status: accepted (built).

## Context

The UI still carried Blueprint's token generator values (a dark "metal equipment" set) while the
app drew itself with ad-hoc hex colours in `app.css` and each feature's CSS. Folio's brief asks for
a warm cream default, a calm dark mode (deep charcoal, muted surfaces, soft off-white type, no
bright accents), a distraction-free writing mode, and collapsible, resizable side panels. Text must
reach 4.5:1 in both themes.

## Decision

1. **One token source.** `ui/tokens/tokens.json` holds Folio's colour roles for `light` and `dark`
   (same keys in both), type scale, spacing, radii, elevation and the motion values the motion
   manager uses. `npm run tokens` generates `src/tokens/tokens.css` (`--fo-<role>`,
   `--fo-type-*`, `--fo-space-*`, `--fo-radius-*`, `--fo-font-*`, `--fo-elev-*`) and `tokens.ts`.
   The role names keep the `--fo-*` names the features already used (`--fo-ink`, `--fo-line`,
   `--fo-accent`…), so feature CSS written against them follows the theme without change.
2. **Checked, not hoped.** `npm run check` fails when the generated files are stale, when any
   text role (`ink`, `ink-soft`, `muted`, `accent`, `ok`, `warn`, `danger`, `info`) is below
   4.5:1 on any surface (`bg`, `chrome`, `canvas`, `sunken`, `panel`, `paper`, `draft`,
   `tag-bg`) in either theme, when a listed pair (tone on tone background, inverse bar, accent
   button) fails, when the focus colour is below 3:1 on a surface, and when any CSS outside
   `src/tokens` uses a raw colour (`scripts/check-colours.mjs`). `ui/e2e/theme.mjs` also runs
   axe's colour-contrast rule in Chrome on six real screens in both themes.
3. **Theme selection.** Light is the default (`:root`). `<html data-theme="dark">` gives dark;
   no attribute means "system" and CSS follows `prefers-color-scheme` live. `appearance.ts` reads
   the core's saved `ThemePreference` (and applies its motion level to the motion manager),
   follows `settings.appearance.changed` from other windows, and saves a new choice through the
   core with the expected revision; a refused save says so and keeps what the core has. With no
   core (browser preview) nothing is saved and the OS decides. The core's default theme changed
   from Dark (Blueprint's owner decision) to Light, per Folio's brief.
4. **The page stays a page.** In dark mode the paper sheet, the source reading page and the
   report preview are *light islands* (`island.selectors`): every role inside them takes its light
   value, so the document looks as it will print, as in Word and Google Docs. The sheet itself is
   dimmed to `#EDE8DF` in dark mode to avoid glare; island text is contrast-checked on it.
5. **Layout is presentation state.** `layout.ts` keeps side-panel widths and collapse (stored in
   `localStorage` under `folio.panels.v1`, every access guarded, malformed values clamped or
   dropped) and writing mode (not stored: each start shows the full workspace). State is applied
   to `<html>` as `--fo-left-w`/`--fo-right-w` and `data-left`/`data-right`/`data-writing`;
   `layout.css` does the rest, so no panel component's logic changed. Panel handles are a hide/show
   button plus a focusable `separator` (drag, arrow keys, Shift for bigger steps, Home/End).
   Writing mode hides both panels, their handles, the workspace tabs, the paper's history panel
   and the status bar; Esc or the same button leaves it; leaving the project leaves it too.
6. **Focus and motion.** Every interactive control gets a 2px focus ring in `--fo-focus`. No CSS
   transitions or animations were added (the motion guard still holds); the saved motion level
   and the OS reduced-motion preference go to the motion manager.

## Consequences

- New CSS must use `var(--fo-…)`; a missing role is added to `tokens.json` (both themes) and gets
  checked. CSS merged from other branches with raw hex fails `npm run check` until converted.
- Blueprint's equipment/material tokens (`--eq-*`, `--c-*`) are gone; `src/components` was
  restyled on Folio tokens.
- The OS-native parts of form controls (select pop-ups, checkboxes) follow `color-scheme`.

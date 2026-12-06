// Build Folio's design tokens and check their contrast in both themes.
//   node scripts/tokens.mjs          -> writes src/tokens/tokens.css and src/tokens/tokens.ts
//   node scripts/tokens.mjs --check  -> verifies contrast and that generated files are current; exit 1 on failure
//
// Themes: light is the default (warm cream). Dark applies with <html data-theme="dark">, or with no
// data-theme attribute when the OS prefers dark ("system"). <html data-theme="light"> forces light.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const t = JSON.parse(readFileSync(join(root, "tokens/tokens.json"), "utf8"));
const THEMES = ["light", "dark"];

// ---- contrast (WCAG 2.x relative luminance) ------------------------------------------
function rgb(c) {
  const h = c.replace("#", "");
  if (!/^[0-9a-fA-F]{6}$/.test(h)) throw new Error(`contrast needs an opaque #RRGGBB colour, got ${c}`);
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16) / 255);
}
function lum(c) {
  const f = (v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
  const [r, g, b] = rgb(c).map(f);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
export function ratio(a, b) {
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

function checkContrast() {
  const failures = [];
  const rows = [];
  const k = t.contrast;
  const test = (label, fg, bg, min) => {
    if (!fg || !bg) { failures.push(`${label}: unknown token`); return; }
    const r = ratio(fg, bg);
    rows.push([label, r]);
    if (r < min) failures.push(`${label} = ${r.toFixed(2)}:1 (needs ${min}:1)`);
  };
  // Both themes carry exactly the same roles (a theme is a token swap).
  const keys = Object.keys(t.color.light).join(",");
  for (const theme of THEMES) {
    if (!t.color[theme]) { failures.push(`no ${theme} theme`); continue; }
    if (Object.keys(t.color[theme]).join(",") !== keys) failures.push(`${theme}: colour roles differ from light`);
  }
  for (const theme of THEMES) {
    const c = t.color[theme];
    for (const fg of k.text) for (const bg of k.surfaces) test(`${theme}: ${fg} on ${bg}`, c[fg], c[bg], k.minimum);
    for (const [fg, bg] of k.pairs) test(`${theme}: ${fg} on ${bg}`, c[fg], c[bg], k.minimum);
    for (const [fg, bg] of k.nonText) test(`${theme}: ${fg} (non-text) on ${bg}`, c[fg], c[bg], k.nonTextMinimum);
    // Light islands: light text roles on this theme's sheet.
    const light = t.color.light;
    const islandBg = (name) => (t.island.keep.includes(name) ? c[name] : light[name]);
    for (const fg of k.islandText) test(`${theme} island: ${fg} on sheet`, light[fg], islandBg("sheet"), k.minimum);
    for (const [fg, bg] of k.islandPairs) test(`${theme} island: ${fg} on ${bg}`, light[fg], islandBg(bg), k.minimum);
  }
  // High contrast (light and dark): the same roles, every text role and pair at 7:1 (AAA).
  const hc = t.highContrast ?? {};
  for (const theme of THEMES) {
    const c = hc[theme];
    if (!c) { failures.push(`no high-contrast ${theme} set`); continue; }
    if (Object.keys(c).join(",") !== keys) failures.push(`high contrast ${theme}: colour roles differ from light`);
    const min = k.highContrastMinimum;
    for (const fg of k.text) for (const bg of k.surfaces) test(`high contrast ${theme}: ${fg} on ${bg}`, c[fg], c[bg], min);
    for (const [fg, bg] of k.pairs) test(`high contrast ${theme}: ${fg} on ${bg}`, c[fg], c[bg], min);
    for (const [fg, bg] of k.nonText) test(`high contrast ${theme}: ${fg} (non-text) on ${bg}`, c[fg], c[bg], k.nonTextMinimum);
    for (const [fg, bg] of k.highContrastNonText) test(`high contrast ${theme}: ${fg} (border) on ${bg}`, c[fg], c[bg], k.nonTextMinimum);
    // Light islands in high contrast take the high-contrast light values.
    const islandBg = (name) => (t.island.keep.includes(name) ? c[name] : hc.light[name]);
    for (const fg of k.islandText) test(`high contrast ${theme} island: ${fg} on sheet`, hc.light[fg], islandBg("sheet"), min);
    for (const [fg, bg] of k.islandPairs) test(`high contrast ${theme} island: ${fg} on ${bg}`, hc.light[fg], islandBg(bg), min);
  }
  // The paper's palette: text colours on white, black text on highlights.
  for (const [n, c] of Object.entries(t.documentPalette.text)) test(`paper text ${n} on white`, c, "#FFFFFF", k.minimum);
  for (const [n, c] of Object.entries(t.documentPalette.highlight)) test(`black on paper highlight ${n}`, "#000000", c, k.minimum);
  return { failures, checked: rows.length, rows };
}

// ---- generation ---------------------------------------------------------------------
const vars = (obj, prefix, skip = []) =>
  Object.entries(obj).filter(([k]) => !skip.includes(k)).map(([k, v]) => `  --${prefix}${k}: ${v};`).join("\n");
const indent = (text, by) => text.split("\n").map((l) => (l ? by + l : l)).join("\n");

function css() {
  const shared = [
    vars(t.space, "fo-space-"),
    vars(t.radius, "fo-radius-"),
    vars(t.font, "fo-font-"),
    ...Object.entries(t.type).map(
      ([k, [size, lh, w]]) => `  --fo-type-${k}-size: ${size};\n  --fo-type-${k}-line: ${lh};\n  --fo-type-${k}-weight: ${w};`,
    ),
    ...Object.entries(t.motion.duration).map(
      ([k, [enter, exit]]) => `  --motion-${k}: ${enter}ms;\n  --motion-${k}-exit: ${exit}ms;`,
    ),
    vars(t.motion.easing, "ease-"),
  ].join("\n");
  const theme = (name) => [vars(t.color[name], "fo-"), vars(t.elevation[name], "fo-elev-")].join("\n");
  const island = t.island.selectors.join(", ");
  const islandBody = [
    "  color-scheme: light;",
    vars(t.color.light, "fo-", t.island.keep),
    "  color: var(--fo-ink);",
  ].join("\n");
  // High contrast: on with <html data-contrast="high">, or when the OS asks for more contrast and
  // no choice is saved (no data-contrast attribute). It follows the light or dark theme.
  const hcTheme = (name) => vars(t.highContrast[name], "fo-");
  const hcIsland = ["  color-scheme: light;", vars(t.highContrast.light, "fo-", t.island.keep), "  color: var(--fo-ink);"].join("\n");
  const hcBlocks = (p, by) => indent(`${p} {
  color-scheme: light;
${hcTheme("light")}
}
${p}[data-theme="dark"] {
  color-scheme: dark;
${hcTheme("dark")}
}
${p}[data-theme="dark"] :is(${island}) {
${hcIsland}
}
@media (prefers-color-scheme: dark) {
  ${p}:not([data-theme]) {
    color-scheme: dark;
${indent(hcTheme("dark"), "  ")}
  }
  ${p}:not([data-theme]) :is(${island}) {
${indent(hcIsland, "  ")}
  }
}`, by);
  return `/* GENERATED from tokens/tokens.json by scripts/tokens.mjs. Do not edit. */
:root {
${shared}
}
/* Light (warm cream) is the default theme. */
:root, :root[data-theme="light"] {
  color-scheme: light;
${theme("light")}
}
:root[data-theme="dark"] {
  color-scheme: dark;
${theme("dark")}
}
/* Theme "system": no data-theme attribute, so the OS preference decides. */
@media (prefers-color-scheme: dark) {
  :root:not([data-theme]) {
    color-scheme: dark;
${indent(theme("dark"), "  ")}
  }
}
/* Light islands: the paper stays a light page in dark mode. */
:root[data-theme="dark"] :is(${island}) {
${islandBody}
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme]) :is(${island}) {
${indent(islandBody, "  ")}
  }
}
/* High contrast, chosen in Settings › Accessibility. */
${hcBlocks(':root[data-contrast="high"]', "")}
/* High contrast asked for by the OS, when no choice is saved. */
@media (prefers-contrast: more) {
${hcBlocks(":root:not([data-contrast])", "  ")}
}
`;
}

function ts() {
  const names = Object.keys(t.color.light);
  return `// GENERATED from tokens/tokens.json by scripts/tokens.mjs. Do not edit.
export const themes = ${JSON.stringify(THEMES)} as const;
export type Theme = (typeof themes)[number];
export const colorTokens = ${JSON.stringify(names)} as const;
export type ColorToken = (typeof colorTokens)[number];
export const colors = ${JSON.stringify(t.color)} as const;
/** High-contrast colours (7:1 text), applied on top of the light or dark theme. */
export const highContrastColors = ${JSON.stringify(t.highContrast)} as const;
/** Elements that stay a light page in dark mode. */
export const lightIslands = ${JSON.stringify(t.island.selectors)} as const;
export const motionDurations = ${JSON.stringify(t.motion.duration)} as const;
export type MotionDuration = keyof typeof motionDurations;
export const easings = ${JSON.stringify(t.motion.easing)} as const;
export type Easing = keyof typeof easings;
/** Colours for text and highlights in the paper (document content, stored as #rrggbb). */
export const documentText = ${JSON.stringify(t.documentPalette.text)} as const;
export const documentHighlight = ${JSON.stringify(t.documentPalette.highlight)} as const;
/** Colours of charts drawn from the paper's tables (on white paper, as printed). */
export const chartColors = ${JSON.stringify(Object.fromEntries(Object.entries(t.documentPalette.chart).filter(([k]) => !k.startsWith("$"))))} as const;
`;
}

const out = { "src/tokens/tokens.css": css(), "src/tokens/tokens.ts": ts() };
const { failures, checked, rows } = checkContrast();
if (process.argv.includes("--report")) for (const [l, r] of rows) console.log(`${r.toFixed(2).padStart(6)}  ${l}`);
if (process.argv.includes("--check")) {
  const stale = [];
  for (const [p, content] of Object.entries(out)) {
    let current = "";
    try { current = readFileSync(join(root, p), "utf8"); } catch { /* missing */ }
    if (current !== content) stale.push(p);
  }
  if (stale.length) console.error(`Generated token files are out of date: ${stale.join(", ")}. Run npm run tokens.`);
  if (failures.length) console.error(`Contrast failures:\n  ${failures.join("\n  ")}`);
  console.log(`Checked ${checked} colour pairs in ${THEMES.join(" and ")}, standard and high contrast; ${failures.length} below the minimum.`);
  process.exit(stale.length || failures.length ? 1 : 0);
} else {
  mkdirSync(join(root, "src/tokens"), { recursive: true });
  for (const [p, content] of Object.entries(out)) writeFileSync(join(root, p), content);
  console.log(`Wrote ${Object.keys(out).join(", ")}. Contrast: ${checked} pairs, ${failures.length} failures.`);
  if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
}

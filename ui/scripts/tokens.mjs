// Build design tokens and check contrast (T1.8).
//   node scripts/tokens.mjs          -> writes src/tokens/tokens.css and src/tokens/tokens.ts
//   node scripts/tokens.mjs --check  -> verifies contrast and that generated files are current; exit 1 on failure
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const t = JSON.parse(readFileSync(join(root, "tokens/tokens.json"), "utf8"));

// ---- contrast (WCAG 2.x relative luminance) ------------------------------------------
function rgb(c) {
  const h = c.replace("#", "");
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
  let checked = 0;
  for (const theme of Object.keys(t.color)) {
    const c = t.color[theme];
    const pairs = [];
    for (const fg of t.contrast.foregrounds) for (const bg of t.contrast.backgrounds) pairs.push([fg, bg]);
    pairs.push(...t.contrast.extraPairs);
    for (const [fg, bg] of pairs) {
      const r = ratio(c[fg], c[bg]);
      checked += 1;
      if (r < t.contrast.minimum) failures.push(`${theme}: ${fg} on ${bg} = ${r.toFixed(2)}:1`);
    }
  }
  // Equipment materials: pairs inside each set, and core colours drawn on equipment surfaces.
  for (const [material, schemes] of Object.entries(t.equipment)) {
    for (const [scheme, eq] of Object.entries(schemes)) {
      const core = t.color[scheme];
      const pairs = [
        ...t.contrast.equipmentPairs.map(([fg, bg]) => [fg, eq[fg], bg, eq[bg]]),
        ...t.contrast.equipmentCross.map(([fg, bg]) => [fg, core[fg], bg, eq[bg]]),
      ];
      for (const [fgName, fg, bgName, bg] of pairs) {
        if (!fg || !bg) { failures.push(`${material}/${scheme}: unknown token in pair ${fgName} on ${bgName}`); continue; }
        const r = ratio(fg, bg);
        checked += 1;
        if (r < t.contrast.minimum) failures.push(`${material}/${scheme}: ${fgName} on ${bgName} = ${r.toFixed(2)}:1`);
      }
    }
  }
  // Every material set carries exactly the same keys, in both schemes (a theme is a token swap).
  const keys = Object.keys(t.equipment[t.materials.default].dark).join(",");
  for (const [material, schemes] of Object.entries(t.equipment)) {
    for (const scheme of Object.keys(t.color)) {
      if (!schemes[scheme]) failures.push(`${material}: no ${scheme} set`);
      else if (Object.keys(schemes[scheme]).join(",") !== keys) failures.push(`${material}/${scheme}: keys differ from ${t.materials.default}/dark`);
    }
  }
  return { failures, checked };
}

// ---- generation ---------------------------------------------------------------------
function css() {
  const vars = (obj, prefix) => Object.entries(obj).map(([k, v]) => `  --${prefix}${k}: ${v};`).join("\n");
  const theme = (name) =>
    [vars(t.color[name], "c-"), vars(t.elevation[name], "elev-")].join("\n");
  const shared = [
    vars(t.space, "space-"),
    vars(t.radius, "radius-"),
    vars(t.font, "font-"),
    ...Object.entries(t.type).map(
      ([k, [size, lh, w]]) => `  --type-${k}-size: ${size};\n  --type-${k}-line: ${lh};\n  --type-${k}-weight: ${w};`,
    ),
    ...Object.entries(t.motion.duration).map(
      ([k, [enter, exit]]) => `  --motion-${k}: ${enter}ms;\n  --motion-${k}-exit: ${exit}ms;`,
    ),
    vars(t.motion.easing, "ease-"),
  ].join("\n");
  // Equipment materials: `--eq-*`. The default material applies with no attribute; another built
  // material applies with <html data-material="name">. Light follows the same rules as colours.
  const indent = (text, by) => text.split("\n").map((l) => by + l).join("\n");
  const equipment = Object.entries(t.equipment).map(([name, schemes]) => {
    const sel = (extra) => (name === t.materials.default
      ? [`:root${extra}`, `:root${extra}[data-material="${name}"]`]
      : [`:root${extra}[data-material="${name}"]`]).join(", ");
    return `${sel("")} {
${vars(schemes.dark, "eq-")}
}
${sel('[data-theme="light"]')} {
${vars(schemes.light, "eq-")}
}
@media (prefers-color-scheme: light) {
  ${sel(":not([data-theme])")} {
${indent(vars(schemes.light, "eq-"), "  ")}
  }
}`;
  }).join("\n");
  return `/* GENERATED from tokens/tokens.json by scripts/tokens.mjs. Do not edit. */
:root {
${shared}
}
/* Dark is the default and the primary theme. */
:root, :root[data-theme="dark"] {
  color-scheme: dark;
${theme("dark")}
}
:root[data-theme="light"] {
  color-scheme: light;
${theme("light")}
}
/* "Follow Windows": no data-theme attribute set. */
@media (prefers-color-scheme: light) {
  :root:not([data-theme]) {
    color-scheme: light;
${theme("light").replaceAll("\n  ", "\n    ").replace(/^ {2}/, "    ")}
  }
}
${equipment}
`;
}

function ts() {
  const names = Object.keys(t.color.dark);
  return `// GENERATED from tokens/tokens.json by scripts/tokens.mjs. Do not edit.
export const colorTokens = ${JSON.stringify(names)} as const;
export type ColorToken = (typeof colorTokens)[number];
export const motionDurations = ${JSON.stringify(t.motion.duration)} as const;
export type MotionDuration = keyof typeof motionDurations;
export const easings = ${JSON.stringify(t.motion.easing)} as const;
export type Easing = keyof typeof easings;
export const colors = ${JSON.stringify(t.color)} as const;
/** Equipment materials: "built" have token sets; "planned" are reserved names without one yet. */
export const materials = ${JSON.stringify({ default: t.materials.default, built: Object.keys(t.equipment), planned: t.materials.planned })} as const;
export type Material = (typeof materials.built)[number];
export const equipmentTokens = ${JSON.stringify(Object.keys(t.equipment[t.materials.default].dark))} as const;
export type EquipmentToken = (typeof equipmentTokens)[number];
`;
}

const out = { "src/tokens/tokens.css": css(), "src/tokens/tokens.ts": ts() };
const { failures, checked } = checkContrast();
if (process.argv.includes("--check")) {
  let stale = [];
  for (const [p, content] of Object.entries(out)) {
    let current = "";
    try { current = readFileSync(join(root, p), "utf8"); } catch { /* missing */ }
    if (current !== content) stale.push(p);
  }
  if (stale.length) console.error(`Generated token files are out of date: ${stale.join(", ")}. Run npm run tokens.`);
  if (failures.length) console.error(`Contrast failures (minimum ${t.contrast.minimum}:1):\n  ${failures.join("\n  ")}`);
  console.log(`Checked ${checked} colour pairs; ${failures.length} below ${t.contrast.minimum}:1.`);
  process.exit(stale.length || failures.length ? 1 : 0);
} else {
  mkdirSync(join(root, "src/tokens"), { recursive: true });
  for (const [p, content] of Object.entries(out)) writeFileSync(join(root, p), content);
  console.log(`Wrote ${Object.keys(out).join(", ")}. Contrast: ${checked} pairs, ${failures.length} failures.`);
  if (failures.length) { console.error(failures.join("\n")); process.exit(1); }
}

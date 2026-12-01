// Colour guard: every colour in the UI comes from the Folio tokens (tokens/tokens.json ->
// src/tokens/tokens.css), so both themes stay complete and checked for contrast. Any raw hex,
// rgb()/rgba()/hsl() or named colour value in CSS outside src/tokens fails the build, as does a
// raw colour in an inline style in TS/TSX. Use var(--fo-<role>) instead; add a role to
// tokens.json if none fits.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const src = join(root, "src");
const allowed = [join(src, "tokens")];

function walk(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

const HEX = /#[0-9a-fA-F]{3,8}\b/;
const FN = /\b(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\s*\(/;
// Named colours most likely to slip in; system colours (Canvas, Highlight…) are allowed for
// forced-colors mode.
const NAMED = /:\s*[^;{}]*\b(white|black|red|green|blue|gray|grey|orange|yellow|purple|pink|brown|silver|navy|teal)\b/i;

const violations = [];
for (const file of walk(src)) {
  if (allowed.some((a) => file.startsWith(a))) continue;
  const rel = relative(root, file);
  if (file.endsWith(".css")) {
    const text = readFileSync(file, "utf8").replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, " "));
    text.split("\n").forEach((line, i) => {
      // Only look at declarations (property: value), not selectors such as #id or [data-x].
      for (const decl of line.split(/[;{}]/)) {
        const m = /^\s*([a-z-]+)\s*:(.*)$/i.exec(decl);
        if (!m) continue;
        const value = m[2];
        if (HEX.test(value) || FN.test(value) || NAMED.test(":" + value)) violations.push(`${rel}:${i + 1}: ${decl.trim()}`);
      }
    });
  } else if (/\.(ts|tsx)$/.test(file) && !/\.test\.tsx?$/.test(file)) {
    const text = readFileSync(file, "utf8");
    text.split("\n").forEach((line, i) => {
      if (/\b(color|background|backgroundColor|borderColor|border|fill|stroke|outline)\s*:\s*["'`][^"'`]*(#[0-9a-fA-F]{3,8}\b|rgba?\()/.test(line)) {
        violations.push(`${rel}:${i + 1}: ${line.trim().slice(0, 120)}`);
      }
    });
  }
}
if (violations.length) {
  console.error("Raw colours outside the Folio tokens (use var(--fo-…)):\n  " + violations.join("\n  "));
  process.exit(1);
}
console.log("Colour guard: every UI colour comes from the tokens.");

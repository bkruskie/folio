// Motion guard (T1.10): animation may only be defined in src/motion/ (the manager) and
// src/tokens/ (generated tokens). Any raw CSS transition/animation/@keyframes, or a direct
// element.animate() call, elsewhere in src/ fails the build.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(fileURLToPath(new URL(".", import.meta.url)), "..");
const src = join(root, "src");
const allowed = [join(src, "motion"), join(src, "tokens")];
const patterns = [
  { re: /(^|[\s;{])transition\s*:/m, what: "CSS transition" },
  { re: /(^|[\s;{])animation(-name)?\s*:/m, what: "CSS animation" },
  { re: /@keyframes/, what: "@keyframes" },
  { re: /\btransition\s*:\s*["'`]/, what: "inline style transition" },
  { re: /\.animate\s*\(/, what: "direct element.animate()" },
];

function walk(dir) {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

const violations = [];
for (const file of walk(src)) {
  if (allowed.some((a) => file.startsWith(a))) continue;
  if (!/\.(css|ts|tsx)$/.test(file) || file.endsWith(".test.ts") || file.endsWith(".test.tsx")) continue;
  const text = readFileSync(file, "utf8");
  for (const { re, what } of patterns) if (re.test(text)) violations.push(`${relative(root, file)}: ${what}`);
}
if (violations.length) {
  console.error("Motion must go through src/motion (useMotion / motion.play):\n  " + violations.join("\n  "));
  process.exit(1);
}
console.log("Motion guard: no raw animations outside src/motion.");

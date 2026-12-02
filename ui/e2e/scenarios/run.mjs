// Runs the use-case scenarios (docs/use-cases.md) against the real core through the screens
// bridge, each in a fresh data folder, and writes what they found to <out>/scenarios.json and
// <out>/scenarios.md: steps, problems (unexpected friction: the run fails), known limitations
// (written up as recommendations) and measured numbers.
//
// Needs: the UI built (`npm run build`), the bridge built
// (`cargo build -p folio --example screens_bridge`; or BRIDGE=<path>), Chrome (CHROME=<path>),
// python3 with reportlab and Pillow, qpdf.
// Usage (in ui/): node e2e/scenarios/run.mjs [<scenario name or number>…]   (OUT=<folder>)
import { execFileSync } from "node:child_process";
import { mkdirSync, readdirSync, writeFileSync, cpSync } from "node:fs";
import { join } from "node:path";
import { Scenario } from "./lib.mjs";

const here = new URL(".", import.meta.url).pathname;
const out = process.env.OUT || "/tmp/folio-scenarios";
mkdirSync(out, { recursive: true });
const wanted = process.argv.slice(2);
const files = readdirSync(here).filter((f) => /^\d\d-.*\.mjs$/.test(f)).sort()
  .filter((f) => !wanted.length || wanted.some((w) => f.startsWith(w) || f.includes(w)));

const fixtures = join(out, "fixtures");
execFileSync("python3", [join(here, "make_fixtures.py"), fixtures], { stdio: "inherit" });

const results = [];
for (const f of files) {
  const mod = await import(join(here, f));
  const name = f.replace(/\.mjs$/, "");
  console.log(`== ${name}: ${mod.persona}`);
  const s = new Scenario(name, out);
  cpSync(fixtures, s.fixtures, { recursive: true });
  const t0 = Date.now();
  let crashed = null;
  try { await mod.default(s); } catch (e) {
    crashed = e?.stack || String(e);
    console.error(crashed);
    for (const b of s.bridges) if (b.log) console.error(b.log.split("\n").slice(-20).join("\n"));
  }
  await s.close();
  results.push({ name, persona: mod.persona, seconds: Math.round((Date.now() - t0) / 1000), crashed, steps: s.steps, problems: s.problems, known: s.known, numbers: s.numbers });
}
writeFileSync(join(out, "scenarios.json"), JSON.stringify(results, null, 2));
const md = results.map((r) => [
  `## ${r.name} (${r.seconds} s)${r.crashed ? " — STOPPED" : r.problems.length ? " — PROBLEMS" : ""}`, "", `*${r.persona}*`, "",
  ...r.steps.map((x) => `- ${x}`),
  ...r.problems.map((x) => `- **Problem:** ${x}`),
  ...r.known.map((x) => `- *Known:* ${x}`),
  ...(Object.keys(r.numbers).length ? ["", "| Measure | Value |", "|---|---|", ...Object.entries(r.numbers).map(([k, v]) => `| ${k} | ${v.value} ${v.unit} |`)] : []),
  ...(r.crashed ? ["", "```", r.crashed.split("\n").slice(0, 8).join("\n"), "```"] : []), "",
].join("\n")).join("\n");
writeFileSync(join(out, "scenarios.md"), `# Scenario results\n\n${md}`);
const bad = results.filter((r) => r.crashed || r.problems.length);
console.log(`\n${results.length} scenarios, ${bad.length} with problems. Results: ${out}/scenarios.md`);
process.exit(bad.length ? 1 : 0);

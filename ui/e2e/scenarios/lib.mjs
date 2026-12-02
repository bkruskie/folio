// Shared helpers for the use-case scenarios (docs/use-cases.md). Each scenario runs the real UI
// against the real core through the screens bridge (app/examples/screens_bridge.rs), in a fresh
// data folder, and reports what it found: steps that passed, problems (friction a student would
// meet) and measured numbers. Nothing here stands in for the core.
//
// A scenario module exports `name`, `persona` and `default async function run(s)`, where `s` is
// the Scenario below. Run one: `node e2e/scenarios/run.mjs <name>`; all: `node e2e/scenarios/run.mjs`.
import { chromium } from "playwright";
import { spawn, execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
export const UI = join(here, "..", "..");
export const REPO = join(UI, "..");
export const BRIDGE = process.env.BRIDGE || join(REPO, "target", "debug", "examples", "screens_bridge");
export const DIST = process.env.DIST || join(UI, "dist");

/** RFC 9562 UUIDv7 (the core refuses other versions), as `ui/src/data/ids.ts`. */
export function uuidv7() {
  const b = new Uint8Array(16);
  crypto.getRandomValues(b);
  let ms = Date.now();
  for (let i = 5; i >= 0; i -= 1) { b[i] = ms % 256; ms = Math.floor(ms / 256); }
  b[6] = (b[6] & 0x0f) | 0x70;
  b[8] = (b[8] & 0x3f) | 0x80;
  const h = [...b].map((x) => x.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}
export const newId = (p) => `${p}_${uuidv7().replace(/-/g, "")}`;
export const command = (type, projectId, payload, target = null) => ({
  contract_version: "1.0", command_id: newId("cmd"), command_type: type, project_id: projectId,
  target, idempotency_key: null, correlation_id: uuidv7(), payload,
});

/** One running bridge: a "computer" with its own data folder. */
export class Bridge {
  constructor(data) { this.data = data; this.proc = null; this.url = null; }
  async start() {
    mkdirSync(this.data, { recursive: true });
    const portFile = join(this.data, "port");
    rmSync(portFile, { force: true });
    this.proc = spawn(BRIDGE, [this.data, DIST, portFile], { stdio: ["ignore", "ignore", "pipe"] });
    this.log = "";
    this.proc.stderr.on("data", (d) => { this.log += d; });
    for (let i = 0; i < 300 && !existsSync(portFile); i++) await sleep(100);
    if (!existsSync(portFile)) throw new Error(`the bridge did not start: ${this.log}`);
    await sleep(100);
    this.url = `http://127.0.0.1:${readFileSync(portFile, "utf8").trim()}`;
    return this;
  }
  /** As a crash or a power cut: no chance to finish anything. */
  kill9() { this.proc?.kill("SIGKILL"); this.proc = null; }
  async stop() {
    if (!this.proc) return;
    const p = this.proc; this.proc = null;
    p.kill("SIGTERM");
    await new Promise((r) => { p.on("exit", r); setTimeout(r, 3000); });
  }
  /** Straight to the core, without a page (as the page's own calls would). */
  async call(cmd, args = {}) {
    const r = await fetch(`${this.url}/invoke`, { method: "POST", body: JSON.stringify({ cmd, args }) });
    const j = await r.json();
    if ("err" in j) { const e = new Error(typeof j.err === "string" ? j.err : j.err?.summary ?? JSON.stringify(j.err)); e.envelope = j.err; throw e; }
    return j.ok;
  }
  query(name, args = {}) { return this.call("query", { name, args }); }
  execute(cmd) { return this.call("execute_command", { command: cmd }); }
}

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** What one scenario run found. */
export class Scenario {
  constructor(name, out) {
    this.name = name;
    this.out = out;
    this.steps = [];
    this.problems = [];
    this.known = [];
    this.numbers = {};
    this.bridges = [];
    this.browser = null;
    this.root = mkdtempSync(join(tmpdir(), `folio-scenario-${name}-`));
    this.fixtures = join(this.root, "shared-fixtures");
    mkdirSync(this.fixtures, { recursive: true });
  }

  // --- bridges, pages -------------------------------------------------------------------------
  /** A fresh computer (data folder) with the scenario's fixtures in `<data>/fixtures`. */
  async computer(label = "a") {
    const data = join(this.root, `computer-${label}`);
    mkdirSync(join(data, "fixtures"), { recursive: true });
    const b = await new Bridge(data).start();
    this.bridges.push(b);
    return b;
  }
  /** Put a fixture file into a computer's fixtures folder (where the student would pick it). */
  give(bridge, file, as) {
    copyFileSync(join(this.fixtures, file), join(bridge.data, "fixtures", as ?? file));
  }
  async page(bridge, opts = {}) {
    this.browser ??= await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
    const ctx = await this.browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: "light", ...opts });
    const page = await ctx.newPage();
    await page.addInitScript({ content: readFileSync(join(UI, "e2e", "tauri-shim.js"), "utf8") });
    page.on("pageerror", (e) => this.problem(`page error: ${e.message}`));
    await page.goto(bridge.url);
    page.invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
    return page;
  }

  // --- reporting ------------------------------------------------------------------------------
  step(text) { this.steps.push(text); console.log(`  [${this.name}] ${text}`); }
  /** Friction a student would meet (the run continues). */
  problem(text) { this.problems.push(text); console.log(`  [${this.name}] PROBLEM ${text}`); }
  /** A limitation Folio has today, written up in docs/use-cases.md as a recommendation. */
  limitation(text) { this.known.push(text); console.log(`  [${this.name}] KNOWN ${text}`); }
  /** Expectation: a failed one is a problem, not a crash. */
  expect(ok, text) { if (ok) this.step(`ok: ${text}`); else this.problem(`expected: ${text}`); return ok; }
  measure(key, value, unit = "ms") { this.numbers[key] = { value: Math.round(value * 10) / 10, unit }; console.log(`  [${this.name}] ${key} = ${this.numbers[key].value} ${unit}`); }
  /** Time `f` and record it. */
  async time(key, f) { const t = performance.now(); const r = await f(); this.measure(key, performance.now() - t); return r; }
  /** A performance budget: over it is a problem. */
  budget(key, max) {
    const n = this.numbers[key];
    if (n && n.value > max) this.problem(`${key} took ${n.value} ${n.unit}, over the budget of ${max} ${n.unit}`);
  }
  async shot(page, name) {
    mkdirSync(this.out, { recursive: true });
    await page.screenshot({ path: join(this.out, `${this.name}-${name}.png`) });
  }

  async close() {
    await this.browser?.close().catch(() => {});
    for (const b of this.bridges) await b.stop();
    if (!process.env.KEEP) rmSync(this.root, { recursive: true, force: true });
  }

  // --- the core, as the UI's data clients call it ---------------------------------------------
  async createProject(b, name) {
    const r = await b.execute(command("project.create", null, { name }));
    const id = r.id ?? r.project?.id ?? r.project_id;
    await b.execute(command("project.open", null, {}, { record_id: id, expected_revision: null }));
    return id;
  }
  /** Import fixtures (already in `<data>/fixtures`) and wait until every one is read or refused. */
  async importAndWait(b, names, timeoutMs = 180000) {
    const t0 = Date.now();
    await b.call("journey_import", { names });
    // Settled: nothing queued or running for a moment, and every file read or refused.
    // (tasks.list answers the newest 100 tasks only, so it cannot be counted on.)
    let quiet = 0;
    for (;;) {
      const busy = (await b.query("tasks.active")).length;
      const assets = await b.query("assets.list");
      const settled = assets.every((a) => !["pending", "running"].includes(String(a.extraction)));
      quiet = !busy && settled ? quiet + 1 : 0;
      if (quiet >= 3) return { assets, tasks: await b.query("tasks.list") };
      if (Date.now() - t0 > timeoutMs) return { assets, tasks: await b.query("tasks.list"), timedOut: true };
      await sleep(250);
    }
  }
  async newPaper(b, projectId, name = "Paper") {
    return b.execute(command("document.create", projectId, { name }));
  }
  async savePaper(b, projectId, view, body, origins = []) {
    return b.execute(command("document.save", projectId, { body, origins }, { record_id: view.summary.id, expected_revision: view.summary.revision }));
  }
}

// --- document bodies ---------------------------------------------------------------------------
export const seg = () => newId("seg");
export const para = (text) => ({ type: "paragraph", attrs: { segmentId: seg() }, content: text ? [{ type: "text", text }] : [] });
export const heading = (level, text) => ({ type: "heading", attrs: { level, segmentId: seg() }, content: [{ type: "text", text }] });
export const doc = (...content) => ({ type: "doc", content });

/** Deterministic academic-sounding filler for long papers (no copyrighted text). */
export function sentences(n, seed = 1) {
  const subj = ["The evidence", "This study", "Each participant", "The archive", "The model", "Our sample", "The second chapter", "Such a reading", "The committee", "The data set"];
  const verb = ["suggests", "shows", "implies", "records", "complicates", "supports", "questions", "documents", "extends", "qualifies"];
  const obj = ["a gradual change in practice", "the limits of the earlier account", "how responsibility is assigned", "a pattern across several regions", "the role of local institutions", "an unexpected rise in reported cases", "the weight of the oral testimony", "a link between policy and outcome", "the importance of careful measurement", "why the first estimate was too low"];
  const tail = ["over the period studied", "in most of the cases examined", "although the margin is small", "when the context is taken into account", "as the third section explains", "despite gaps in the record", "for reasons discussed below", "in line with prior work", "under the stated assumptions", "with some important exceptions"];
  let x = seed;
  const r = (k) => { x = (x * 1103515245 + 12345) % 2147483648; return x % k; };
  const out = [];
  for (let i = 0; i < n; i++) out.push(`${subj[r(10)]} ${verb[r(10)]} ${obj[r(10)]} ${tail[r(10)]}.`);
  return out;
}

/** A thesis-sized body: `words` words in chapters, sections and paragraphs of ~120 words. */
export function thesis(words) {
  const content = [];
  let count = 0, ch = 0, s = 7;
  while (count < words) {
    ch += 1;
    content.push(heading(1, `Chapter ${ch}`));
    for (let sec = 1; sec <= 5 && count < words; sec++) {
      content.push(heading(2, `${ch}.${sec} Section`));
      for (let p = 0; p < 8 && count < words; p++) {
        const text = sentences(10, s++).join(" ");
        count += text.split(/\s+/).length;
        content.push(para(text));
      }
    }
  }
  return { body: doc(...content), words: count };
}

export function run(cmd, args) { return execFileSync(cmd, args, { encoding: "utf8" }); }
export { writeFileSync, readFileSync, existsSync, join };

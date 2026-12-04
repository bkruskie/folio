// The main screens in other languages (ADR-0063), against the real core through the screens
// bridge: Spanish, the accented pseudo-locale (qps-ploc: every message accented and a third
// longer, so English left on screen and text cut off by its box stand out) and the right-to-left
// pseudo-locale (qps-plocm). Every screen is checked with axe (every WCAG 2.2 A/AA and
// best-practice rule plus contrast) and for untranslated text in the parts that are converted.
//
// Needs: the UI built (`npm run build`), the bridge built (`cargo build -p folio --example
// screens_bridge`; or BRIDGE=<path>), Chrome (CHROME=<path>), python3 with reportlab and Pillow.
// Usage (in ui/): node e2e/locales.mjs <out folder> [--locales=es,qps-ploc,qps-plocm]
import { chromium } from "playwright";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Bridge, UI } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/folio-locales";
const arg = (k) => process.argv.find((a) => a.startsWith(`--${k}=`))?.split("=")[1];
const locales = (arg("locales") ?? "es,qps-ploc,qps-plocm").split(",");
mkdirSync(out, { recursive: true });

const data = mkdtempSync(join(tmpdir(), "folio-locales-"));
execFileSync("python3", [join(UI, "e2e", "make_fixtures.py"), join(data, "fixtures")], { stdio: "ignore" });
const b = await new Bridge(data).start();
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const axeSource = readFileSync(join(UI, "node_modules", "axe-core", "axe.min.js"), "utf8");
const PROJECT = "Who Decides? Responsibility in Autonomous Cyber Defense";

// One project with a source, made once in English through the window.
{
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript({ content: readFileSync(join(UI, "e2e", "tauri-shim.js"), "utf8") });
  await page.addInitScript(() => localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true, tourDone: true })));
  await page.goto(b.url);
  await page.getByLabel("New project").fill(PROJECT);
  await page.getByRole("button", { name: "Create" }).click();
  await page.waitForSelector(".fo-ribbon");
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("journey_import", { names: ["lindqvist-2024.pdf"] }));
  await openSources(page);
  await page.waitForFunction(() => document.querySelectorAll(".fo-source-item").length > 0, null, { timeout: 30000 });
  await page.close();
}

/** View › Sources panel opens the sources panel (Research › Sources is the Source Manager,
 *  ADR-0067), found by the ribbon's ids in any language. */
async function openSources(page) {
  await page.locator("#fo-rb-tab-view").click();
  await page.locator('.fo-rb-btn[data-id="sources-panel"]').click();
}

/** Text left in English in the converted parts of the window (values are skipped). */
function untranslatedIn(page) {
  return page.evaluate((project) => {
    // Parts not converted yet, and values: the page of the paper and the source, names.
    const skip = "[aria-live], #fo-interface-language, .fo-sheet, .fo-source-page, .fo-nav-name, .fo-project-title, .fo-top-project, .fo-title-name, code, kbd, time, [translate=no], .fo-sv, .fo-insights, .fo-maps";
    const out = new Set();
    const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      if (!n.parentElement || n.parentElement.closest(skip) || n.parentElement.closest("[hidden], [aria-hidden=true]")) continue;
      const rest = (n.textContent ?? "").replace(project, "").replace(/\bFolio\b|\.pdf\b|lindqvist-2024/g, "").replace(/⟦[^⟧]*⟧/g, "");
      if (/\b[A-Za-z]{3,}\b/.test(rest)) out.add(n.textContent.trim());
    }
    return [...out];
  }, PROJECT);
}

async function axe(page) {
  await page.evaluate(axeSource);
  return page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return r.violations.map((v) => `${v.id}: ${v.help} (${v.nodes.slice(0, 3).map((x) => x.target.join(" ")).join("; ")})`);
  });
}

const report = [];
for (const lang of locales) {
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.addInitScript({ content: readFileSync(join(UI, "e2e", "tauri-shim.js"), "utf8") });
  await page.addInitScript((l) => {
    localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true, tourDone: true }));
    localStorage.setItem("folio.language.v1", JSON.stringify({ choice: l }));
  }, lang);
  page.on("pageerror", (e) => console.error("page error:", e.message));
  await page.goto(b.url);
  const shots = [];
  const shot = async (name, opened) => {
    await page.waitForTimeout(400);
    const file = `${lang}-${name}.png`;
    await page.screenshot({ path: join(out, file) });
    const found = { lang, screen: name, file, axe: await axe(page), untranslated: await untranslatedIn(page) };
    shots.push(found);
    console.log(`${lang} ${name}: axe ${found.axe.length}, untranslated ${found.untranslated.length}${opened ? "" : ""}`);
  };
  // The project made above may still be open: go back to the start page first (File › Open ›
  // all projects, the last action there).
  await page.waitForSelector(".fo-project-item, .fo-ribbon");
  if (await page.locator(".fo-ribbon").count()) {
    await page.locator(".fo-rb-file").click();
    await page.locator("#fo-bs-tab-open").click();
    await page.locator("#fo-bs-panel .fo-bs-action").last().click();
  }
  await page.waitForSelector(".fo-project-item");
  await shot("01-library");
  await page.locator(".fo-project-item .fo-nav").first().click();
  await page.waitForSelector(".fo-ribbon");
  await shot("02-project-paper");
  for (const tab of ["insert", "layout", "references", "research", "review", "view", "help"]) {
    await page.locator(`#fo-rb-tab-${tab}`).click();
    await shot(`02-ribbon-${tab}`);
  }
  await page.locator("#fo-rb-tab-home").click();
  await openSources(page);
  await page.waitForSelector(".fo-source-item");
  await shot("02-sources-panel");
  await page.locator("[data-tour='palette'] button").click();
  await page.waitForSelector("[role=dialog]");
  await shot("03-command-palette");
  await page.keyboard.press("Escape");
  await page.locator("[data-tour='a11y'] button").click();
  await page.waitForSelector("#fo-interface-language");
  await shot("04-settings");
  await page.keyboard.press("Escape");
  await page.locator(".fo-rb-assistant").click();
  await page.waitForSelector(".fo-right");
  await shot("05-assistant-panel");
  await page.locator(".fo-rb-file").click();
  await page.waitForSelector("#fo-bs-panel");
  await shot("06-file-info");
  await page.keyboard.press("Escape");
  report.push(...shots);
  await page.close();
}
await browser.close();
await b.stop();
writeFileSync(join(out, "report.json"), JSON.stringify(report, null, 1));
const axeFindings = report.filter((r) => r.axe.length);
const left = report.filter((r) => r.lang.startsWith("qps") && r.untranslated.length);
for (const r of axeFindings) console.log("axe", r.lang, r.screen, r.axe);
for (const r of left) console.log("untranslated", r.lang, r.screen, r.untranslated);
if (axeFindings.length || left.length) process.exitCode = 2;

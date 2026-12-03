// The paper-first window (ADR-0062) against the real core through the screens bridge: screenshots
// of every ribbon tab, panels opened by actions, the File page, KeyTips, the collapsed ribbon, a
// narrow window, dark mode and review mode; and checks that fail the run:
// - the ruler's ends are the page's edges (within 1 px) at several zooms, window widths, with a
//   side panel open and closed and with the outline shown;
// - the window never scrolls and the ribbon row never needs sideways scrolling;
// - axe (every WCAG 2.2 A/AA and best-practice rule) finds nothing on each screen.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/ribbon.mjs [out folder]
import { readFileSync } from "node:fs";
import { Scenario, para, heading, doc, sleep } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/ribbon-shots";
const s = new Scenario("ribbon", out);
const problems = [];
const axeSource = readFileSync(new URL("../node_modules/axe-core/axe.min.js", import.meta.url), "utf8");
let page;
async function check(label) {
  const over = await page.evaluate(() => document.scrollingElement.scrollHeight - innerHeight);
  if (over > 0) problems.push(`${label}: the window is ${over}px taller than the screen`);
  const row = await page.evaluate(() => { const r = document.querySelector(".fo-rb-row"); return r ? r.scrollWidth - r.clientWidth : 0; });
  if (row > 1) problems.push(`${label}: the ribbon row overflows by ${row}px`);
  await page.evaluate(axeSource);
  const found = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return r.violations.flatMap((x) => x.nodes.map((n) => `${x.id}: ${n.target.join(" ")}`));
  });
  for (const f of found) problems.push(`${label}: axe ${f}`);
}
async function shot(name) {
  await sleep(400);
  await page.screenshot({ path: `${out}/${name}.png` });
  console.log(`${out}/${name}.png`);
  await check(name);
}
/** The ruler's track against the page's sheet: both ends within 1 px. */
async function rulerOnPage(label) {
  await sleep(300);
  const d = await page.evaluate(() => {
    const t = document.querySelector(".fo-ruler-track")?.getBoundingClientRect();
    const p = document.querySelector(".fo-sheet-doc")?.getBoundingClientRect();
    return t && p ? { left: t.left - p.left, right: t.right - p.right } : null;
  });
  if (!d) { problems.push(`${label}: no ruler or page`); return; }
  if (Math.abs(d.left) > 1 || Math.abs(d.right) > 1) problems.push(`${label}: the ruler is ${d.left.toFixed(1)} px / ${d.right.toFixed(1)} px off the page's edges`);
  else console.log(`ok ruler on the page: ${label}`);
}
const tab = (name) => page.getByRole("tab", { name, exact: true }).click();

try {
  const b = await s.computer();
  const pid = await s.createProject(b, "Autonomous Cyber Defense");
  const v = await s.newPaper(b, pid, "Who decides when a machine defends");
  await s.savePaper(b, pid, v, doc(heading(1, "Who decides when a machine defends?"),
    para("Debates over autonomous systems inherited a vocabulary from kinetic weapons. This paper argues that the engineer who sets the threshold has made the decision."),
    heading(2, "Thresholds as decisions"), para("Lindqvist (2024) shows that response thresholds are set months before any incident."),
    heading(2, "Who is accountable"), para("The record of a configuration change is the record of a choice.")));
  page = await s.page(b, { viewport: { width: 1440, height: 900 } });
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });
  await page.locator(".fo-prose p").first().click();
  await tab("Home");
  await shot("01-writing-light");
  await rulerOnPage("1440, 100%");
  for (const [i, t] of ["Home", "Insert", "Layout", "References", "Research", "Review", "View"].entries()) {
    await tab(t);
    await shot(`03-tab-${String(i + 1).padStart(2, "0")}-${t.toLowerCase()}`);
  }
  // Zoom from the status bar, and the ruler follows.
  for (const z of ["150%", "75%", "100%"]) {
    await page.getByRole("button", { name: /^Zoom \d+%: choose a size/ }).click();
    await page.locator(".fo-zoom-menu").getByRole("button", { name: z, exact: true }).click();
    await rulerOnPage(`1440, ${z}`);
  }
  await tab("Review");
  await page.getByRole("button", { name: /^Writing check/ }).click();
  await shot("04-panel-writing-check");
  await rulerOnPage("1440, writing check open");
  await page.getByRole("button", { name: "Close this panel" }).click();
  await tab("Research");
  await page.getByRole("button", { name: "Sources panel" }).click();
  await shot("05-panel-sources");
  await rulerOnPage("1440, sources panel open");
  await page.getByRole("button", { name: "Assistant", exact: true }).click();
  await shot("06-panel-assistant");
  await rulerOnPage("1440, both panels open");
  await page.getByRole("button", { name: "Close the side panel" }).click();
  await page.getByRole("button", { name: "Close the sources panel" }).click();
  await page.getByRole("button", { name: "Show the outline" }).click();
  await shot("07-outline");
  await rulerOnPage("1440, outline shown");
  await page.getByRole("button", { name: "Hide the outline" }).click();
  await page.getByRole("button", { name: "File", exact: true }).click();
  await shot("08-file-info");
  await page.keyboard.press("Escape");
  await page.locator(".fo-prose p").first().click();
  await page.keyboard.down("Alt"); await page.keyboard.up("Alt");
  await shot("09-keytips-tabs");
  await page.keyboard.press("h");
  await shot("10-keytips-home");
  await page.keyboard.press("Escape"); await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Collapse the ribbon" }).click();
  await shot("11-collapsed");
  await tab("Insert");
  await shot("12-collapsed-peek");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Show the whole ribbon" }).click();
  for (const w of [1280, 1100, 900]) {
    await page.setViewportSize({ width: w, height: 800 });
    await rulerOnPage(`${w} px wide`);
  }
  await tab("Home");
  await shot("13-narrow-900");
  await page.setViewportSize({ width: 1440, height: 900 });
  await tab("View");
  await page.getByLabel("Theme").selectOption("dark");
  await tab("Home");
  await shot("02-writing-dark");
  await tab("View");
  await page.getByLabel("Theme").selectOption("light");
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("tab", { name: "Open" }).click();
  await page.getByRole("button", { name: "Close this project and show all projects" }).click();
  await page.locator(".fo-list[aria-label=Projects] .fo-nav").first().waitFor();
  await shot("15-library");
  await page.getByRole("button", { name: "Review options" }).click();
  await page.getByRole("button", { name: "Open for review (read-only)" }).click();
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });
  await shot("14-review-mode");
  await tab("Review");
  await shot("14-review-mode-review-tab");
} catch (e) {
  problems.push(`stopped: ${e?.message ?? e}`);
  await page?.screenshot({ path: `${out}/failed.png` }).catch(() => {});
} finally { await s.close(); }
for (const p of problems) console.log("PROBLEM", p);
console.log(`${problems.length} problems`);
process.exit(problems.length ? 1 : 0);

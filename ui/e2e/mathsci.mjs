// The Equation and Table contextual tabs (ADR-0075) against the real core through the screens
// bridge: the structure galleries drawn by the renderer, chemistry and units in the paper, a chart
// made from a table; every control has an icon or words, no text is cut off, the row does not
// overflow, and axe finds nothing with a gallery open.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/mathsci.mjs [out folder]
import { readFileSync } from "node:fs";
import { Scenario, para, doc, seg, sleep } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/mathsci-shots";
const s = new Scenario("mathsci", out);
const problems = [];
const axeSource = readFileSync(new URL("../node_modules/axe-core/axe.min.js", import.meta.url), "utf8");
let page;
async function check(label) {
  const row = await page.evaluate(() => { const r = document.querySelector(".fo-rb-row"); return r ? r.scrollWidth - r.clientWidth : 0; });
  if (row > 1) problems.push(`${label}: the ribbon row overflows by ${row}px`);
  const found = await page.evaluate(() => {
    const o = [];
    for (const el of document.querySelectorAll(".fo-rb-row button")) {
      if (!el.getClientRects().length || el.closest(".fo-rb-menu")) continue;
      if (!el.querySelector("svg, .katex") && !el.textContent.trim()) o.push(`blank control: ${el.getAttribute("aria-label")}`);
    }
    for (const el of document.querySelectorAll(".fo-rb-row .fo-rb-word")) if (el.getClientRects().length && el.scrollWidth > el.clientWidth + 1) o.push(`text cut off: ${el.textContent.trim()}`);
    return o;
  });
  for (const f of found) problems.push(`${label}: ${f}`);
  await page.evaluate(axeSource);
  const axe = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    return r.violations.flatMap((x) => x.nodes.map((n) => `${x.id}: ${n.target.join(" ")}`));
  });
  for (const f of axe) problems.push(`${label}: axe ${f}`);
}
async function shot(name) { await sleep(400); await page.screenshot({ path: `${out}/${name}.png` }); console.log(`${out}/${name}.png`); await check(name); }
const cell = (type, text) => ({ type, attrs: { segmentId: seg() }, content: [{ type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text }] }] });
const row = (type, cells) => ({ type: "tableRow", attrs: { segmentId: seg() }, content: cells.map((c) => cell(type, c)) });

try {
  const b = await s.computer();
  const pid = await s.createProject(b, "Reaction rates");
  const v = await s.newPaper(b, pid, "Temperature and rate");
  const t = seg();
  const t2 = seg();
  await s.savePaper(b, pid, v, doc(
    para("Hydrogen burns in oxygen."),
    { type: "mathBlock", attrs: { segmentId: seg(), latex: "\\ce{2H2 + O2 -> 2H2O}", label: null, numbered: true } },
    { type: "mathBlock", attrs: { segmentId: seg(), latex: "g = \\SI{9.81}{m/s^2}", label: null, numbered: true } },
    { type: "table", attrs: { segmentId: t, tableTitle: "Rate by temperature" }, content: [
      row("tableHeader", ["Temperature", "Rate"]), row("tableCell", ["20", "1.2"]), row("tableCell", ["30", "2.5"]), row("tableCell", ["40", "5.1"])] },
    { type: "chart", attrs: { segmentId: seg(), table: t, kind: "line", figureTitle: "Rate rises with temperature" } },
    para("The rate roughly doubles every ten degrees."),
    { type: "table", attrs: { segmentId: t2, tableTitle: "Energy by source" }, content: [
      row("tableHeader", ["Source", "2010", "2020"]), row("tableCell", ["Wind", "10", "45"]), row("tableCell", ["Solar", "2", "30"]), row("tableCell", ["Gas", "40", "25"])] },
    { type: "chart", attrs: { segmentId: seg(), table: t2, kind: "stackedColumn", figureTitle: "Energy by source", alt: "Stacked columns of energy by source in 2010 and 2020." } },
    { type: "chart", attrs: { segmentId: seg(), table: t2, kind: "stackedBar", figureTitle: "Energy by source, lying down", alt: "Stacked bars of energy by source.", xLabel: "Source", yLabel: "TWh" } },
    para("Wind grew fastest.")));
  page = await s.page(b, { viewport: { width: 1440, height: 900 } });
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });
  if (!(await page.locator(".fo-chart-svg svg polyline").count())) problems.push("the chart was not drawn from its table");
  if ((await page.locator(".fo-math-block .katex").count()) < 2) problems.push("chemistry and units were not drawn");
  if (await page.locator(".fo-math-error").count()) problems.push("an equation shows an error");
  await page.locator(".fo-math-block .fo-math-body").first().click();
  await page.getByRole("tab", { name: "Equation", exact: true }).waitFor({ timeout: 5000 });
  await page.getByRole("tab", { name: "Equation", exact: true }).click();
  await shot("01-equation-tab");
  await page.locator(".fo-ribbon").getByRole("button", { name: "Fraction", exact: true }).click();
  const tiles = await page.locator(".fo-rb-gallery .fo-rb-tile .katex").count();
  if (tiles < 8) problems.push(`the Fraction gallery shows ${tiles} drawn tiles`);
  await shot("02-fraction-gallery");
  await page.keyboard.press("Escape");
  await page.locator(".fo-ribbon").getByRole("button", { name: "Chemistry", exact: true }).click();
  await shot("03-chemistry-gallery");
  await page.keyboard.press("Escape");
  await page.locator(".fo-prose td").nth(1).click();
  await page.getByRole("tab", { name: "Table", exact: true }).click();
  await page.locator(".fo-ribbon").getByRole("button", { name: "Chart from this table" }).click();
  await shot("04-table-chart-menu");
  await page.getByRole("menuitem", { name: "Bar chart", exact: true }).click();
  await sleep(300);
  if ((await page.locator(".fo-chart").count()) !== 4) problems.push("Table › Chart › Bar chart did not add a chart");
  await page.locator(".fo-chart").first().scrollIntoViewIfNeeded();
  await shot("05-charts");
  const kinds = await page.evaluate(() => [...document.querySelectorAll(".fo-chart-kinds button")].slice(0, 3).map((b) => {
    const svg = b.querySelector("svg"); const r = svg?.getBoundingClientRect();
    return r?.width ?? 0;
  }));
  if (kinds.length !== 3 || kinds.some((w) => w < 12)) problems.push(`chart kind icons not drawn at full size: ${kinds.join(", ")}`);
  await page.locator(".fo-chart-kinds").first().screenshot({ path: `${out}/06-kinds.png` });
  // ADR-0077: stacked kinds with textures, the Chart tab, Chart data, a pie, alt text, data table.
  if (!(await page.locator(".fo-chart-svg pattern").count())) problems.push("no texture on a stacked chart's second series");
  const stacked = page.locator(".fo-chart").filter({ has: page.locator('input[value="Energy by source"]') });
  await stacked.scrollIntoViewIfNeeded();
  await shot("07-stacked-charts");
  if ((await page.locator(".fo-chart-alt-need").count()) < 1) problems.push("a chart without alt text is not flagged");
  const lineChart = page.locator(".fo-chart").first();
  await lineChart.scrollIntoViewIfNeeded();
  await lineChart.locator(".fo-chart-svg").click();
  await page.getByRole("tab", { name: "Chart", exact: true }).waitFor({ timeout: 5000 });
  await page.getByRole("tab", { name: "Chart", exact: true }).click();
  await shot("08-chart-tab");
  await page.locator(".fo-ribbon").getByRole("button", { name: "Chart data", exact: true }).click();
  const dlg = page.getByRole("dialog", { name: "Chart data" });
  await dlg.waitFor({ timeout: 5000 });
  if (!(await dlg.locator(".fo-chart-dialog-preview svg").count())) problems.push("Chart data shows no preview");
  if (await dlg.getByRole("textbox", { name: "Alt text" }).inputValue()) problems.push("the alt text was filled without the student");
  if (!(await dlg.getByRole("button", { name: "Apply" }).isDisabled())) problems.push("Apply is possible without alt text");
  await shot("09-chart-data");
  await dlg.getByRole("radio", { name: "Pie chart" }).check();
  await dlg.getByRole("button", { name: "Use this" }).click();
  await dlg.getByRole("checkbox", { name: /data table/ }).check();
  await shot("10-chart-data-pie");
  await dlg.getByRole("button", { name: "Apply" }).click();
  await sleep(300);
  if (!(await lineChart.locator(".fo-chart-svg polygon").count())) problems.push("the chart did not become a pie");
  if (await lineChart.locator(".fo-chart-alt-need").count()) problems.push("the alt text was not applied");
  if ((await lineChart.locator("table.fo-sr tbody tr").count()) !== 3) problems.push("the data table for screen readers is missing");
  await shot("11-pie");
} catch (e) {
  problems.push(`failed: ${e.stack ?? e}`);
} finally {
  await s.close();
}
for (const p of problems) console.log(`PROBLEM ${p}`);
console.log(`${problems.length} problems`);
process.exit(problems.length ? 1 : 0);

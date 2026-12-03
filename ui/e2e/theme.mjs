// Folio's light and dark themes, writing mode and collapsed panels, against the real core (through
// the screens bridge). The theme is chosen in the window and saved by the core's settings module.
// Usage: node e2e/theme.mjs <bridge url> <out folder>
import { chromium } from "playwright";
import { mkdirSync, readFileSync } from "node:fs";
import { ribbon, ribbonMenu, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile, theme as setTheme } from "./ui.mjs";

const [url, out] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: "light" });
await page.addInitScript({ content: readFileSync(new URL("./tauri-shim.js", import.meta.url), "utf8") });
page.on("pageerror", (e) => console.error("page error:", e.message));
const shot = async (name) => { await page.waitForTimeout(300); await page.screenshot({ path: `${out}/${name}.png` }); console.log("shot", name); };
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
// Text contrast as Chrome renders it (axe's color-contrast rule), so both themes are checked on
// the real page, not only in the token table.
const axeSource = readFileSync(new URL("../node_modules/axe-core/axe.min.js", import.meta.url), "utf8");
const problems = [];
const contrast = async (label) => {
  await page.evaluate(axeSource);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: ["color-contrast"] })).violations
    .flatMap((x) => x.nodes.map((n) => `${n.target.join(" ")}: ${n.any[0]?.message ?? ""}`)));
  console.log(`contrast ${label}: ${v.length} problems`);
  problems.push(...v.map((x) => `${label}: ${x}`));
};
const theme = async (value) => {
  // File › Options (ADR-0062).
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("tab", { name: "Options" }).click();
  await page.getByRole("combobox", { name: "Theme", exact: true }).selectOption(value);
  await page.keyboard.press("Escape");
  await page.waitForFunction((v) => (v === "system" ? !document.documentElement.hasAttribute("data-theme") : document.documentElement.dataset.theme === v), value);
};

await page.goto(url);
await page.getByLabel("New project").fill("Ethics of Autonomous Cyber Defense");
await page.getByRole("button", { name: "Create" }).click();
await sourcesPanel(page);
await invoke("journey_import", { names: ["lindqvist-2024.pdf", "field-notes.md"] });
await page.waitForFunction(() => !document.body.innerText.includes("Reading…") && document.querySelectorAll(".fo-nav").length >= 2, null, { timeout: 30000 });
await theme("light");

// Save one quotation as evidence: select it in the source.
await page.getByRole("button", { name: /lindqvist-2024\.pdf/ }).click();
await page.getByRole("region", { name: "Page 2" }).waitFor();
const words = "The engineer who sets the threshold has made the decision.";
// The page is wide (ADR-0062): pictures above the passage load first; then it is scrolled into view.
await page.waitForFunction(() => [...document.querySelectorAll(".fo-center img")].every((i) => i.complete && i.naturalWidth > 0)).catch(() => {});
await page.evaluate((w) => [...document.querySelectorAll("[data-start]")].find((p) => p.textContent.includes(w))?.scrollIntoView({ block: "center", behavior: "instant" }), words);
await page.waitForTimeout(300);
const r = await page.evaluate((w) => {
  for (const p of document.querySelectorAll("[data-start]")) {
    const t = p.firstChild; const i = t?.textContent.indexOf(w) ?? -1;
    if (i < 0) continue;
    p.scrollIntoView({ block: "center" });
    const range = document.createRange(); range.setStart(t, i); range.setEnd(t, i + w.length);
    const rs = [...range.getClientRects()]; const a = rs[0], b = rs[rs.length - 1];
    return { x1: a.left + 1, y1: a.top + a.height / 2, x2: b.right - 1, y2: b.top + b.height / 2 };
  }
  return null;
}, words);
await page.mouse.move(r.x1, r.y1); await page.mouse.down(); await page.mouse.move(r.x2, r.y2, { steps: 10 }); await page.mouse.up();
await page.getByRole("toolbar", { name: "Save the selected passage" }).getByRole("button", { name: "Quote" }).click();
await page.getByText("Found word for word").waitFor();
await page.mouse.click(5, 880);
await shot("60-light-reading-source");
await contrast("light source");

// The paper, in light.
await toPaper(page);
await page.getByRole("button", { name: "Start a paper" }).click();
const prose = page.locator(".fo-prose");
await prose.click();
await page.keyboard.type("Autonomous cyber defense raises a familiar worry: speed removes the human from the decision.");
await page.keyboard.press("Enter");
await page.keyboard.type("Lindqvist argues the opposite: responsibility is fixed earlier, when the response threshold is set.");
await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
await shot("61-light-paper");
await contrast("light paper");

// Dark: the workspace goes dark; the page stays a light page, as in Word or Google Docs.
await theme("dark");
await shot("62-dark-paper");
await contrast("dark paper");
await toSource(page);
await page.getByRole("region", { name: "Page 2" }).waitFor();
await page.getByRole("button", { name: "Assistant", exact: true }).click().catch(() => {});
await shot("63-dark-reading-source");
await contrast("dark source and assistant");
await ribbon(page, "Research", /^Evidence and claims panel/).catch(() => {});
// The other workspace views, checked in dark too.
await ribbon(page, "References", "Citation check");
await page.waitForTimeout(800);
await contrast("dark citation check");
await ribbon(page, "References", "Citation check");
await ribbon(page, "Research", "Project insights");
await page.waitForTimeout(800);
await shot("66-dark-project-insights");
await contrast("dark project insights");
await ribbon(page, "Research", "Project insights");

// Writing mode (dark), then out with Esc.
await toPaper(page);
await ribbon(page, "View", /^Writing mode/);
await shot("64-dark-writing-mode");
await contrast("dark writing mode");
await page.keyboard.press("Escape");
await page.getByRole("tab", { name: "View", exact: true }).waitFor();

// Back to light with the project panel hidden and the side panel widened.
await theme("light");
if (await page.getByRole("button", { name: "Close the sources panel" }).count()) await page.getByRole("button", { name: "Close the sources panel" }).click();
await evidencePanel(page);
const grip = page.getByRole("separator", { name: "Resize the side panel" });
await grip.focus();
for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowLeft");
await page.mouse.click(5, 880);
await shot("65-light-panel-hidden-and-resized");
await contrast("light panels");

await browser.close();
if (problems.length) { console.error(problems.join("\n")); process.exit(1); }

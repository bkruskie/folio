// The paper against the real core (through the screens bridge): write, paste from a web page,
// quote and cite saved evidence, then read a passage's history and the paper's versions.
// Usage: node e2e/paper.mjs <bridge url> <out folder>
import { chromium } from "playwright";
import { mkdirSync, readFileSync } from "node:fs";
import { ribbon, ribbonMenu, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile, theme as setTheme } from "./ui.mjs";

const [url, out] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
await page.addInitScript({ content: readFileSync(new URL("./tauri-shim.js", import.meta.url), "utf8") });
page.on("pageerror", (e) => console.error("page error:", e.message));
const shot = async (name) => { await page.waitForTimeout(300); await page.screenshot({ path: `${out}/${name}.png` }); console.log("shot", name); };
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const saved = () => page.locator("[data-save='saved']").waitFor({ timeout: 15000 });

await page.goto(url);
await page.getByLabel("New project").fill("Ethics of Autonomous Cyber Defense");
await page.getByRole("button", { name: "Create" }).click();
await sourcesPanel(page);
await invoke("journey_import", { names: ["lindqvist-2024.md"] });
await page.getByText(/\d+ passages?$/).first().waitFor({ timeout: 30000 });

// Save one quotation as evidence: select it in the source.
await page.getByRole("button", { name: /lindqvist-2024\.md/ }).click();
await page.locator("[data-start]").first().waitFor();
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

// The paper.
await toPaper(page);
await page.getByRole("button", { name: "Start a paper" }).click();
const prose = page.locator(".fo-prose");
await prose.click();
await page.keyboard.type("Autonomous cyber defense raises a familiar worry: speed removes the human from the decision.");
await page.keyboard.press("Enter");
await page.keyboard.type("Lindqvist argues the opposite. ");
await saved();
await shot("20-paper-typed-and-saved");

// Paste from a web page (the clipboard says where it came from).
await page.evaluate(() => {
  const dt = new DataTransfer();
  dt.setData("text/html", "Version:0.9\nSourceURL:https://example.org/policy-brief\n<p>Responsibility is fixed when thresholds are set.</p>");
  dt.setData("text/plain", "Responsibility is fixed when thresholds are set.");
  document.querySelector(".fo-prose").dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
});
await page.keyboard.press("Enter");
await page.keyboard.type("As she puts it, ");
await ribbon(page, "Insert", "Cite a claim or evidence");
await page.getByRole("dialog", { name: "Cite" }).waitFor();
await shot("21-cite-picker");
await page.getByRole("button", { name: "Quote and cite" }).click();
await saved();
await shot("22-quotation-cited");

// Edit the first paragraph, then look at its history.
await page.locator(".fo-prose p").first().click();
await page.keyboard.press("Control+Home");
await page.keyboard.type("In short: ");
await saved();
await page.locator(".fo-prose p").first().click();
// Papers open with no side panel: open the passage history.
await ribbon(page, "Review", "Passage history");
await page.getByRole("complementary", { name: "Passage history" }).getByText("Edited").waitFor();
await shot("23-passage-history-edited");
await page.locator(".fo-prose p").nth(1).click();
await page.getByRole("complementary", { name: "Passage history" }).getByText(/example\.org/).first().waitFor();
await shot("24-passage-history-pasted-from-web");
await page.locator(".fo-prose p").nth(2).click();
await page.getByText("From your saved evidence").first().waitFor();
await shot("25-passage-history-quoted-evidence");

await ribbon(page, "Review", "Versions");
await page.getByText("Restore this version").first().waitFor();
await shot("26-versions");
await ribbon(page, "Home", "Find in paper");
await page.getByRole("textbox", { name: "Find in paper" }).fill("threshold");
await page.keyboard.press("Enter");
await shot("27-find");
await browser.close();

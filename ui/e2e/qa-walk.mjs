// QA walk (wave 17): the start page (top and bottom), a project with nothing in it, every File
// page, the command palette and the guide, in light, a dark system setting, Spanish and at 900 and
// 700 px. Reports text cut off by its box and console errors/warnings (a font refused by the
// window's policy was found this way). Screenshots are for a person to look at.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/qa-walk.mjs <out folder>
import { mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Bridge, sleep, command } from "./scenarios/lib.mjs";
import { chromium } from "playwright";
const out = process.argv[2] || "/tmp/folio-qa-walk";
mkdirSync(out, { recursive: true });
const data = mkdtempSync(join(tmpdir(), "folio-qa-walk-"));
const b = await new Bridge(data).start();
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const errors = [];
async function open(opts = {}, lang = "en") {
  const ctx = await browser.newContext({ viewport: { width: opts.w || 1440, height: opts.h || 900 }, colorScheme: opts.dark ? "dark" : "light" });
  const page = await ctx.newPage();
  await page.addInitScript({ content: readFileSync(new URL("./tauri-shim.js", import.meta.url), "utf8") });
  await page.addInitScript((l) => localStorage.setItem("folio.language.v1", JSON.stringify({ choice: l })), lang);
  page.on("pageerror", (e) => errors.push(`pageerror ${e.message}`));
  page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") errors.push(`console.${m.type()}: ${m.text().replace(/data:[^'"]{60,}/g, "data:…").slice(0, 400)}`); });
  await page.goto(b.url);
  await sleep(1200);
  return page;
}
const shot = async (page, name, full = false) => { await sleep(300); await page.screenshot({ path: `${out}/${name}.png`, fullPage: full }); console.log("shot", name); };
const clipped = (page) => page.evaluate(() => {
  const r = [];
  for (const el of document.querySelectorAll("button, label, h1, h2, h3, h4, p, span, a, [role=tab], th, td, dt, dd")) {
    if (!el.getClientRects().length) continue;
    const cs = getComputedStyle(el);
    if (cs.visibility === "hidden") continue;
    if (el.closest(".fo-offline, .fo-sr-only") || el.clientWidth < 4) continue;
    if ((cs.overflow.includes("hidden") || cs.textOverflow === "ellipsis") && el.scrollWidth > el.clientWidth + 1 && el.textContent.trim()) r.push(`${el.tagName}.${el.className}: "${el.textContent.trim().slice(0, 60)}"`);
  }
  return r.slice(0, 30);
});
const report = {};
for (const [tag, o, lang] of [["light", {}, "en"], ["dark", { dark: true }, "en"], ["es", {}, "es"], ["w900", { w: 900 }, "en"], ["w700", { w: 700, h: 800 }, "en"], ["es700", { w: 700, h: 800 }, "es"]]) {
  const page = await open(o, lang);
  await shot(page, `start-${tag}`, true);
  report[`start-${tag}`] = await clipped(page);
  await page.evaluate(() => { for (const el of document.querySelectorAll("*")) if (el.scrollHeight > el.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(el).overflowY)) el.scrollTop = el.scrollHeight; });
  await shot(page, `start-bottom-${tag}`);
  // command palette on the start page
  await page.keyboard.press("Control+k"); await sleep(400);
  await shot(page, `palette-start-${tag}`);
  await page.keyboard.press("Escape");
  await page.close();
}
// A project with nothing in it.
const pid = (await b.execute(command("project.create", null, { name: "Empty states check" }))).result?.id;
console.log("project", pid);
for (const [tag, o, lang] of [["light", {}, "en"], ["dark", { dark: true }, "en"], ["es", {}, "es"], ["w900", { w: 900 }, "en"], ["w700", { w: 700, h: 800 }, "en"]]) {
  const page = await open(o, lang);
  const proj = page.locator(".fo-start-list .fo-nav").first();
  if (await proj.count()) { await proj.click(); await sleep(1500); }
  await shot(page, `project-empty-${tag}`);
  report[`project-empty-${tag}`] = await clipped(page);
  const fileBtn = page.locator(".fo-rb-file, button:has-text('File'), button:has-text('Archivo')").first();
  await fileBtn.click().catch(() => {}); await sleep(600);
  await shot(page, `file-info-${tag}`, true);
  report[`file-info-${tag}`] = await clipped(page);
  for (const t of await page.locator(".fo-bs-nav [role=tab]").all()) {
    const name = (await t.textContent()).trim().replace(/\W+/g, "_");
    await t.click(); await sleep(500);
    await shot(page, `file-${name}-${tag}`, true);
    report[`file-${name}-${tag}`] = await clipped(page);
  }
  await page.keyboard.press("Escape"); await sleep(300);
  // panels: sources, evidence, claims empty states via Research tab tools
  await page.keyboard.press("Control+k"); await sleep(400);
  await shot(page, `palette-project-${tag}`);
  await page.keyboard.type(lang === "es" ? "fuente" : "source"); await sleep(400);
  await shot(page, `palette-typed-${tag}`);
  await page.keyboard.press("Escape");
  await page.keyboard.press("F1"); await sleep(1000);
  await shot(page, `guide-${tag}`);
  report[`guide-${tag}`] = await clipped(page);
  await page.keyboard.press("Escape");
  await page.close();
}
console.log(JSON.stringify(report, null, 1));
console.log("ERRORS:\n" + [...new Set(errors)].join("\n"));
await browser.close(); await b.stop();
rmSync(data, { recursive: true, force: true });
process.exit(errors.length ? 1 : 0);

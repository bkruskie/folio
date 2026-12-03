// The window at the sizes students use, and at 200% interface text (WCAG 1.4.4), against the
// real core through the screens bridge. Every screen is shot at 1280×800, 1440×900 and 1920×1080,
// each at 100% and 200% text, and checked for what a person would see as broken:
//   - the window itself scrolls (only its panels should),
//   - text cut off by its box (overflow hidden without an ellipsis),
//   - two controls drawn over each other.
// The Reference panel and its Packs, which the journey does not reach, are shot here too, in the
// light, dark and high-contrast themes.
//
// Needs: the UI built (`npm run build`), the bridge built (`cargo build -p folio --example
// screens_bridge`; or BRIDGE=<path>), Chrome (CHROME=<path>), python3 with reportlab and Pillow.
// Usage (in ui/): node e2e/viewports.mjs <out folder> [--only=<screen>,…] [--sizes=1440x900,…]
import { chromium } from "playwright";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Bridge, UI, sleep } from "./scenarios/lib.mjs";

const out = process.argv[2] || "/tmp/folio-viewports";
const arg = (k) => process.argv.find((a) => a.startsWith(`--${k}=`))?.split("=")[1];
const only = arg("only")?.split(",");
const sizes = (arg("sizes") ?? "1280x800,1440x900,1920x1080").split(",").map((s) => s.split("x").map(Number));
const scales = (arg("scales") ?? "1,2").split(",").map(Number);
mkdirSync(out, { recursive: true });

const data = mkdtempSync(join(tmpdir(), "folio-viewports-"));
execFileSync("python3", [join(UI, "e2e", "make_fixtures.py"), join(data, "fixtures")], { stdio: "ignore" });
const b = await new Bridge(data).start();
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, colorScheme: "light" });
const page = await ctx.newPage();
await page.addInitScript({ content: readFileSync(join(UI, "e2e", "tauri-shim.js"), "utf8") });
// The welcome card and the tour are first-run guidance; they are shot by the journey.
await page.addInitScript(() => { try { localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true, tourDone: true })); } catch { /* */ } });
page.on("pageerror", (e) => console.error("page error:", e.message));
await page.goto(b.url);

// --- one project with sources, evidence, a claim and a paper -----------------------------------
await page.getByLabel("New project").fill("Who Decides? Responsibility in Autonomous Cyber Defense");
await page.getByRole("button", { name: "Create" }).click();
await page.getByText("No sources yet").waitFor();
await b.call("journey_import", { names: ["lindqvist-2024.pdf", "attribution-chart.png", "field-notes.md", "okafor-2025-oversight.docx", "review-of-thresholds.html", "reading-list.bib"] });
await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 6 && !document.body.innerText.includes("Reading…"), null, { timeout: 120000 });
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
await page.getByRole("button", { name: "Start a paper" }).click();
await page.locator(".fo-prose").click();
await page.keyboard.type("Autonomous cyber defense seems to take the human out of the decision: a defensive system acts within milliseconds, faster than any review. The engineer who sets the threshold has made the decision.");
await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
const projectName = "Who Decides? Responsibility in Autonomous Cyber Defense";
const reopen = async () => {
  await page.reload();
  // The window may reopen the last project by itself: wait until it has settled either way.
  await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 6 || document.querySelector(".fo-list[aria-label=Projects] .fo-nav"), null, { timeout: 30000 });
  await sleep(1500);
  if (!(await page.getByRole("button", { name: "All projects" }).count())) {
    await page.locator(".fo-list[aria-label=Projects] .fo-nav").first().click();
  }
  await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 6, null, { timeout: 30000 });
};

// --- the screens ---------------------------------------------------------------------------------
const left = () => page.getByRole("navigation", { name: "Project" });
const tool = async (name) => {
  const t = left().getByRole("button", { name, exact: true });
  if ((await t.getAttribute("aria-pressed")) !== "true") await t.click();
};
const home = async () => {
  await page.keyboard.press("Escape");
  for (const name of ["Project insights", "Maps", "Citation check", "Originality"]) {
    const t = left().getByRole("button", { name, exact: true });
    if ((await t.getAttribute("aria-pressed").catch(() => null)) === "true") await t.click();
  }
};
const rightTab = (name) => page.getByRole("tablist", { name: "Right panel" }).getByRole("tab", { name }).click();
const SCREENS = {
  source: async () => {
    await home();
    await rightTab("Evidence");
    await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click();
    await left().getByRole("button", { name: /lindqvist-2024\.pdf/ }).click();
    await page.locator(".fo-page").first().waitFor();
  },
  "source-details": async () => {
    await home();
    await page.getByRole("button", { name: "Source details", description: "lindqvist-2024.pdf" }).click();
    await page.getByRole("region", { name: "Source details" }).waitFor();
  },
  paper: async () => {
    await home();
    await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
    await page.locator(".fo-prose").waitFor();
  },
  reference: async () => {
    await home();
    await rightTab("Reference");
    const q = page.getByLabel("Look up", { exact: true }).first();
    await q.fill("contest");
    await page.getByRole("button", { name: "Look up" }).click();
    await page.getByRole("region", { name: /Dictionary and thesaurus/ }).waitFor({ timeout: 15000 }).catch(() => {});
  },
  packs: async () => {
    await rightTab("Reference");
    await page.getByRole("button", { name: /^Packs/ }).click();
    await page.getByRole("dialog", { name: "Reference packs" }).waitFor();
  },
  assistant: async () => {
    await home();
    await rightTab("Assistant");
  },
  maps: async () => { await home(); await tool("Maps"); await page.getByRole("tab", { name: "Source map" }).click(); },
  "citation-check": async () => { await home(); await tool("Citation check"); },
  originality: async () => { await home(); await tool("Originality"); },
  insights: async () => { await home(); await tool("Project insights"); },
  "project-details": async () => {
    await home();
    await left().getByRole("button", { name: "Project details" }).click();
    await page.getByRole("dialog").first().waitFor();
  },
  palette: async () => { await home(); await page.keyboard.press("Control+k"); await page.getByRole("dialog").first().waitFor(); },
};

const findings = [];
const check = async (label) => {
  await sleep(300);
  const f = await page.evaluate(() => {
    const found = [];
    const over = document.scrollingElement.scrollHeight - innerHeight;
    if (over > 1) found.push(`the window scrolls by ${over}px`);
    const overX = document.scrollingElement.scrollWidth - innerWidth;
    if (overX > 1) found.push(`the window scrolls sideways by ${overX}px`);
    // A panel should never need sideways scrolling (only wide things inside it may scroll).
    for (const sel of [".fo-left", ".fo-center", ".fo-right", ".fo-toolbar", ".fo-paper-main"]) {
      for (const el of document.querySelectorAll(sel)) {
        if (el.checkVisibility && !el.checkVisibility()) continue;
        const wide = el.scrollWidth - el.clientWidth;
        if (wide > 2) found.push(`${sel} is ${wide}px wider than its place`);
      }
    }
    const modal = [...document.querySelectorAll("[aria-modal=true], .bp-modal-overlay, .fo-dialog-backdrop, [role=dialog]")].pop();
    const seen = (el) => {
      if (el.checkVisibility && !el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return null;
      if (modal && !modal.contains(el)) return null;
      const b0 = el.getBoundingClientRect();
      // What is left of it inside the panels that scroll or clip it.
      const r = { left: b0.left, top: b0.top, right: b0.right, bottom: b0.bottom };
      for (let p = el.parentElement; p; p = p.parentElement) {
        const ps = getComputedStyle(p);
        if (ps.overflowX === "visible" && ps.overflowY === "visible") continue;
        const pr = p.getBoundingClientRect();
        r.left = Math.max(r.left, pr.left); r.top = Math.max(r.top, pr.top); r.right = Math.min(r.right, pr.right); r.bottom = Math.min(r.bottom, pr.bottom);
      }
      r.width = r.right - r.left; r.height = r.bottom - r.top;
      if (r.width < 2 || r.height < 2 || r.bottom < 0 || r.top > innerHeight || r.right < 0 || r.left > innerWidth) return null;
      const cs = getComputedStyle(el);
      if (cs.visibility === "hidden" || cs.opacity === "0") return null;
      return r;
    };
    const name = (el) => `${el.tagName.toLowerCase()}${el.className && typeof el.className === "string" ? "." + el.className.trim().split(/\s+/).join(".") : ""} “${(el.getAttribute("aria-label") || el.textContent || "").trim().slice(0, 40)}”`;
    // Text cut off by its own box.
    for (const el of document.querySelectorAll("button, a, label, h1, h2, h3, h4, legend, summary, [role=tab], .fo-tag, .fo-muted, span, p, li, td, th")) {
      if (!seen(el) || !el.textContent.trim()) continue;
      const cs = getComputedStyle(el);
      const clips = (cs.overflowX !== "visible" || cs.overflowY !== "visible") && !(cs.overflowX === "auto" || cs.overflowX === "scroll" || cs.overflowY === "auto" || cs.overflowY === "scroll");
      if (!clips || cs.textOverflow === "ellipsis" || el.matches(".fo-sr, .fo-sr-only, .fo-visually-hidden, .bp-sr-only") || cs.clip !== "auto" || cs.clipPath !== "none") continue;
      if (el.scrollWidth > el.clientWidth + 2 || el.scrollHeight > el.clientHeight + 2) found.push(`text cut off: ${name(el)}`);
    }
    // Controls cut off by the window's edge.
    for (const el of document.querySelectorAll("button, select, input:not([type=hidden]), [role=tab], .fo-toolbar, .fo-paper-main")) {
      const r = seen(el);
      if (r && el.getBoundingClientRect().right > innerWidth + 1 && r.right >= innerWidth - 1) found.push(`past the window's right edge: ${name(el)} (${Math.round(el.getBoundingClientRect().right)} of ${innerWidth})`);
    }
    // Controls drawn over each other.
    const ctrls = [...document.querySelectorAll("button, select, input:not([type=hidden]), textarea, a[href], [role=tab]")]
      .map((el) => [el, seen(el)]).filter(([, r]) => r);
    for (let i = 0; i < ctrls.length; i++) {
      for (let j = i + 1; j < ctrls.length; j++) {
        const [a, ra] = ctrls[i]; const [c, rc] = ctrls[j];
        if (a.contains(c) || c.contains(a)) continue;
        const w = Math.min(ra.right, rc.right) - Math.max(ra.left, rc.left);
        const h = Math.min(ra.bottom, rc.bottom) - Math.max(ra.top, rc.top);
        if (w > 3 && h > 3) {
          // Only if both are really on top where they meet (not one scrolled under a header).
          const x = Math.max(ra.left, rc.left) + w / 2, y = Math.max(ra.top, rc.top) + h / 2;
          const top = document.elementFromPoint(x, y);
          if (top && (a.contains(top) || c.contains(top))) found.push(`overlap: ${name(a)} and ${name(c)}`);
        }
      }
    }
    return [...new Set(found)];
  });
  if (process.env.DEBUG_WIDTHS) console.log(await page.evaluate((sel) => {
    const out = [];
    for (let el = document.querySelector(sel); el; el = el.parentElement) out.push(`${el.tagName}.${String(el.className).split(" ").join(".")} w=${el.getBoundingClientRect().width} sw=${el.scrollWidth} cw=${el.clientWidth}`);
    return out.join("\n");
  }, process.env.DEBUG_WIDTHS));
  if (f.length) findings.push({ label, findings: f });
  console.log(`${label}: ${f.length ? f.length + " findings" : "fine"}`);
  for (const x of f) console.log("   ", x);
};

for (const [w, hgt] of sizes) {
  for (const scale of scales) {
    await page.setViewportSize({ width: w, height: hgt });
    await page.evaluate((s) => { localStorage.setItem("folio.accessibility.v1", JSON.stringify({ uiScale: s })); }, scale);
    await reopen();
    for (const [name, go] of Object.entries(SCREENS)) {
      if (only && !only.includes(name)) continue;
      const label = `${name}-${w}x${hgt}-${Math.round(scale * 100)}`;
      try { await go(); } catch (e) { findings.push({ label, findings: [`could not reach the screen: ${String(e.message).split("\n")[0]}`] }); console.log(`${label}: not reached`); continue; }
      await check(label);
      await page.screenshot({ path: join(out, `${label}.png`) });
      await page.keyboard.press("Escape");
    }
  }
}

// The Reference panel and Packs in the three themes (the journey does not reach them).
await page.setViewportSize({ width: 1440, height: 900 });
for (const [theme, contrast] of [["light", "standard"], ["dark", "standard"], ["light", "high"], ["dark", "high"]]) {
  if (only && !only.some((o) => o === "reference" || o === "packs")) break;
  await page.evaluate(([t, c]) => {
    localStorage.setItem("folio.accessibility.v1", JSON.stringify({ uiScale: 1, contrast: c }));
    document.documentElement.dataset.theme = t;
  }, [theme, contrast]);
  await reopen();
  await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
  for (const name of ["reference", "packs"]) {
    await SCREENS[name]();
    await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
    await page.screenshot({ path: join(out, `${name}-${theme}-${contrast}.png`) });
    await page.keyboard.press("Escape");
  }
}

writeFileSync(join(out, "viewports.json"), JSON.stringify(findings, null, 1));
await browser.close();
await b.stop();
console.log(`\n${findings.length} screens with findings. Shots and viewports.json: ${out}`);
process.exit(findings.length ? 1 : 0);

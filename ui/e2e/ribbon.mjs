// The paper-first window (ADR-0065) against the real core through the screens bridge: screenshots
// of every ribbon tab, panels opened by actions, the File page, KeyTips, the collapsed ribbon, a
// narrow window, dark mode and review mode; and checks that fail the run:
// - the ruler's ends are the page's edges (within 1 px) at several zooms, window widths, with a
//   side panel open and closed and with the outline shown;
// - the window never scrolls and the ribbon row never needs sideways scrolling;
// - axe (every WCAG 2.2 A/AA and best-practice rule) finds nothing on each screen;
// - Review › Comments has New, Delete, Previous, Next and Show comments ▾; comments in the margin
//   sit right of the page without overlapping, the page and margin fit at Auto zoom, and the
//   margin, side panel and hidden modes switch from the menu (ADR-0066). The checks after that
//   run with comments on the paper.
// Usage (in ui/, after `npm run build` and building the bridge): node e2e/ribbon.mjs [out folder]
import { readFileSync } from "node:fs";
import { Scenario, para, heading, doc, sleep, command } from "./scenarios/lib.mjs";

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
  const title = await page.evaluate(() => { const r = document.querySelector(".fo-head > .fo-top"); return r ? r.scrollWidth - r.clientWidth : 0; });
  if (title > 1) problems.push(`${label}: the title row overflows by ${title}px`);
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
/** Every ribbon control on show has an icon or words; none has its text cut off; no two
 *  different tools on the tab share a picture (each icon shows its own action). */
async function ribbonControls(label) {
  const found = await page.evaluate(() => {
    const out = [];
    const shown = (el) => el.getClientRects().length > 0;
    for (const el of document.querySelectorAll(".fo-rb-row button, .fo-rb-row select")) {
      if (!shown(el) || el.closest(".fo-swatch-pop, .fo-rb-menu, [role=grid]")) continue;
      const name = el.getAttribute("aria-label") || el.textContent.trim();
      if (el.tagName === "BUTTON" && !el.querySelector("svg") && !el.textContent.trim()) out.push(`blank control: ${name}`);
      if (el.tagName === "SELECT" && !el.selectedOptions[0]?.textContent.trim()) out.push(`blank choice: ${name}`);
    }
    for (const el of document.querySelectorAll(".fo-rb-row .fo-rb-word, .fo-rb-row .fo-rb-btn, .fo-rb-glabel")) {
      if (shown(el) && el.scrollWidth > el.clientWidth + 1) out.push(`text cut off: ${el.textContent.trim()}`);
    }
    const byIcon = new Map();
    for (const el of document.querySelectorAll(".fo-rb-row .fo-rb-btn[data-id]:not([role=checkbox])")) {
      if (el.closest(".fo-rb-split")) continue; // a split button's ▾
      const svg = el.querySelector("svg");
      if (!svg || !shown(el)) continue;
      const k = svg.getAttribute("class") + svg.innerHTML;
      const id = el.dataset.id;
      if (byIcon.has(k) && byIcon.get(k) !== id) out.push(`same icon for ${byIcon.get(k)} and ${id}`);
      else byIcon.set(k, id);
    }
    return out;
  });
  for (const f of found) problems.push(`${label}: ${f}`);
}
/** No KeyTip chip covers a word or an icon of the ribbon (tabs, tools, labels). */
async function keytipsClear(label) {
  const found = await page.evaluate(() => {
    const boxes = [];
    const add = (r, what) => { if (r.width && r.height) boxes.push({ r, what }); };
    for (const el of document.querySelectorAll(".fo-head svg, .fo-rb-word, .fo-rb-glabel, .fo-head select, .fo-head input")) add(el.getBoundingClientRect(), el.textContent?.trim() || el.getAttribute("aria-label") || el.tagName);
    // Visible underlines and dividers (a tab's rule, the line under the tab row).
    for (const el of document.querySelectorAll(".fo-rb-tabs [role=tab], .fo-rb-file, .fo-rb-tabrow")) {
      const cs = getComputedStyle(el), w = parseFloat(cs.borderBottomWidth);
      if (w > 0 && cs.borderBottomColor !== "rgba(0, 0, 0, 0)" && cs.borderBottomStyle !== "none") { const r = el.getBoundingClientRect(); add({ left: r.left, right: r.right, top: r.bottom - w, bottom: r.bottom, width: r.width, height: w }, "a rule"); }
    }
    for (const t of document.querySelectorAll(".fo-rb-tabs [role=tab], .fo-rb-file, .fo-rb-assistant")) {
      const n = t.querySelector(".fo-rb-tablabel")?.firstChild ?? [...t.childNodes].find((x) => x.nodeType === 3 && x.textContent.trim());
      if (n) { const r = document.createRange(); r.selectNodeContents(n); add(r.getBoundingClientRect(), n.textContent.trim()); }
    }
    const out = [];
    for (const k of document.querySelectorAll(".fo-keytip")) {
      const a = k.getBoundingClientRect();
      if (!a.width || getComputedStyle(k).display === "none") continue;
      for (const { r, what } of boxes) {
        // At least 3 px of clear space between a chip and any word, icon or rule.
        const gap = 3;
        if (a.left < r.right + gap && a.right > r.left - gap && a.top < r.bottom + gap && a.bottom > r.top - gap) { out.push(`KeyTip ${k.textContent} is within ${gap} px of ${what}`); break; }
      }
    }
    return out;
  });
  for (const f of found) problems.push(`${label}: ${f}`);
}
const tab = (name) => page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name, exact: true }).click();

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
  for (const [i, t] of ["Home", "Insert", "Layout", "References", "Research", "Review", "View", "Help"].entries()) {
    await tab(t);
    await shot(`03-tab-${String(i + 1).padStart(2, "0")}-${t.toLowerCase()}`);
    await ribbonControls(`${t} tab`);
  }
  // Comments in the margin (ADR-0066): the Review › Comments group, the margin and its modes.
  {
    const d = await b.query("document.get", { document_id: v.summary.id });
    const segs = d.body.content.filter((n) => n.type === "paragraph").map((n) => n.attrs.segmentId);
    await b.execute(command("comment.add", pid, { document_id: d.summary.id, revision: d.summary.revision, segment_id: segs[0], start: 0, end: 18, text: "Which debates? Name two.", kind: "question" }));
    await b.execute(command("comment.add", pid, { document_id: d.summary.id, revision: d.summary.revision, segment_id: segs[1], start: 0, end: 17, text: "Good use of the source.", kind: "praise" }));
    await page.reload();
    await page.locator(".fo-margin").waitFor({ timeout: 15000 });
    await tab("Review");
    for (const n of [/^Comment on the selected words/, /^Delete comment/, /^Previous comment/, /^Next comment/, /^Show comments/]) {
      if (!(await page.locator(".fo-ribbon").getByRole("button", { name: n }).count())) problems.push(`Review › Comments has no ${n}`);
    }
    await shot("21-margin-comments");
    await rulerOnPage("1440, comments in the margin");
    const geo = await page.evaluate(() => {
      const sheet = document.querySelector(".fo-sheet-doc").getBoundingClientRect();
      const b = [...document.querySelectorAll(".fo-margin-item")].map((li) => li.getBoundingClientRect());
      const s = document.querySelector(".fo-paper-scroll");
      return { n: b.length, beside: b.every((r) => r.left >= sheet.right), overlap: b.some((r, i) => b.some((q, j) => i < j && r.top < q.bottom - 1 && q.top < r.bottom - 1)), side: s.scrollWidth - s.clientWidth };
    });
    if (geo.n !== 2 || !geo.beside || geo.overlap) problems.push(`margin comments: ${JSON.stringify(geo)}`);
    if (geo.side > 1) problems.push(`margin comments: the canvas needs ${geo.side}px of sideways scrolling`);
    await page.locator(".fo-ribbon").getByRole("button", { name: /^Next comment/ }).click();
    await shot("22-margin-comment-active");
    const menu = async (entry) => {
      await page.locator(".fo-ribbon").getByRole("button", { name: /^Show comments/ }).click();
      await page.getByRole("menu").locator("[role^=menuitem]", { hasText: entry }).first().click();
    };
    await menu("In the side panel");
    await page.locator(".fo-paper-panel").waitFor({ timeout: 5000 }).catch(() => problems.push("Show comments › In the side panel did not open the panel"));
    if (await page.locator(".fo-margin").count()) problems.push("the margin stayed with the side panel open");
    await shot("23-comments-side-panel");
    await menu("Hidden");
    if (await page.locator(".fo-margin, .fo-paper-panel").count()) problems.push("hidden comments still show a margin or panel");
    await menu("Colour by kind");
    await menu("In the margin");
    await page.locator(".fo-margin").waitFor({ timeout: 5000 }).catch(() => problems.push("Show comments › In the margin did not bring the margin back"));
    await tab("View");
    const showCheck = page.locator(".fo-ribbon").getByRole("checkbox", { name: /^Show comments/ });
    if (!(await showCheck.count())) problems.push("View › Show has no Comments check box");
    await tab("Home");
  }
  // No tooltip covers an open ribbon menu or gallery (ADR-0076): each menu button of every tab,
  // opened by mouse (after hovering it) and by keyboard (Enter on the focused button).
  for (const name of ["Home", "Insert", "Layout", "References", "Research", "Review", "View", "Help"]) {
    await tab(name);
    const count = await page.locator(".fo-rb-row button[aria-haspopup=menu], .fo-rb-row button[aria-haspopup=true]").count();
    for (let i = 0; i < count; i++) {
      const b = page.locator(".fo-rb-row button[aria-haspopup=menu], .fo-rb-row button[aria-haspopup=true]").nth(i);
      if (!(await b.isVisible()) || (await b.isDisabled()) || (await b.getAttribute("aria-disabled")) === "true") continue;
      const label = `${name}: ${(await b.getAttribute("aria-label")) ?? (await b.textContent())?.trim()}`;
      for (const how of ["mouse", "keyboard"]) {
        if (how === "mouse") { await b.hover(); await sleep(150); await b.click(); } else { await b.focus(); await page.keyboard.press("Enter"); }
        await sleep(250);
        const over = await page.evaluate(() => {
          const tip = document.querySelector(".fo-tiplayer");
          const open = document.querySelector(".fo-head [aria-expanded=true]");
          if (!tip || !open) return null;
          const menus = [...document.querySelectorAll(".fo-rb-menu, [role=menu], .fo-rb-fold, .fo-swatch-pop")].filter((m) => m.getClientRects().length);
          const t = tip.getBoundingClientRect();
          return menus.some((m) => { const r = m.getBoundingClientRect(); return t.left < r.right && t.right > r.left && t.top < r.bottom && t.bottom > r.top; }) ? tip.textContent : null;
        });
        if (over) problems.push(`${label} (${how}): the tooltip "${over}" covers the open menu`);
        await page.keyboard.press("Escape");
        await sleep(100);
        if (await page.locator(".fo-head [aria-expanded=true]").count()) await page.keyboard.press("Escape");
      }
    }
  }
  console.log("ok no tooltip over an open ribbon menu");
  await tab("Home");
  await page.locator(".fo-prose p").first().click();
  // A menu, a dialog launcher, the Info page.
  await tab("Layout");
  await page.getByRole("button", { name: "Margins", exact: true }).click();
  await shot("16-layout-margins-menu");
  await page.keyboard.press("Escape");
  await tab("Insert");
  await page.getByRole("button", { name: "Insert an equation" }).click();
  await shot("17-insert-equation-menu");
  await page.keyboard.press("Escape");
  await tab("Home");
  await page.getByRole("button", { name: "More font settings" }).click();
  await shot("18-font-dialog");
  await page.keyboard.press("Escape");
  // Zoom from the status bar, and the ruler follows.
  for (const z of ["150%", "75%", "100%"]) {
    await page.getByRole("button", { name: /^Zoom \d+%/ }).click();
    await page.locator(".fo-zoom-menu").getByRole("button", { name: z, exact: true }).click();
    await rulerOnPage(`1440, ${z}`);
  }
  await tab("Review");
  await page.locator(".fo-ribbon").getByRole("button", { name: /^Writing check: spelling/ }).click();
  await shot("04-panel-writing-check");
  await rulerOnPage("1440, writing check open");
  await page.getByRole("button", { name: "Close this panel" }).click();
  await tab("Insert");
  await page.locator(".fo-prose p").first().click();
  // Research › Sources is the Source Manager (ADR-0067), and so is its group's launcher.
  await tab("Research");
  await page.getByRole("button", { name: /^Sources: manage/ }).click();
  await page.getByRole("dialog", { name: "Source Manager" }).waitFor({ timeout: 10000 });
  await shot("05a-source-manager");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /^Source Manager: every source/ }).click();
  if (!(await page.getByRole("dialog", { name: "Source Manager" }).waitFor({ timeout: 10000 }).then(() => true, () => false))) problems.push("Research › Sources ↘ does not open the Source Manager");
  await page.keyboard.press("Escape");
  // References › Citations ↘: the citation-style change preview; Style ▾ goes through it too.
  await tab("References");
  await page.getByRole("button", { name: /^Change citation style: see what changes/ }).click();
  const preview = page.getByRole("dialog", { name: "Change citation style" });
  if (await preview.waitFor({ timeout: 10000 }).then(() => true, () => false)) {
    await preview.getByText(/places? changes?|Nothing changes/).first().waitFor({ timeout: 10000 }).catch(() => {});
    await shot("05b-style-change-preview");
    await page.keyboard.press("Escape");
  } else problems.push("References › Citations ↘ does not open the style-change preview");
  await tab("View");
  await page.getByRole("button", { name: /^Sources panel/ }).click();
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
  await keytipsClear("KeyTips on the tabs");
  await page.keyboard.press("h");
  await shot("10-keytips-home");
  await keytipsClear("KeyTips on Home");
  await page.keyboard.press("Escape"); await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /^Ribbon display options/ }).click();
  await page.getByRole("menuitemradio", { name: "Show tabs only" }).click();
  await shot("11-collapsed");
  await page.getByRole("button", { name: /^Customise the Quick Access Toolbar/ }).click();
  await shot("19-quick-access-menu");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /^Ribbon display options/ }).click();
  await shot("20-ribbon-display-options");
  await page.keyboard.press("Escape");
  await tab("Insert");
  await shot("12-collapsed-peek");
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /^Ribbon display options/ }).click();
  await page.getByRole("menuitemradio", { name: "Always show the ribbon" }).click();
  for (const w of [1280, 1100, 900]) {
    await page.setViewportSize({ width: w, height: 800 });
    await rulerOnPage(`${w} px wide`);
  }
  // Auto zoom (the default): the page always fits the window's width.
  await page.getByRole("button", { name: /^Zoom \d+%/ }).click();
  await page.locator(".fo-zoom-menu").getByRole("button", { name: /^Auto/ }).click();
  for (const w of [700, 500]) {
    await page.setViewportSize({ width: w, height: 800 });
    await sleep(400);
    const side = await page.evaluate(() => { const s = document.querySelector(".fo-paper-scroll"); return s ? s.scrollWidth - s.clientWidth : 0; });
    if (side > 1) problems.push(`Auto zoom at ${w} px: the page needs ${side}px of sideways scrolling`);
    else console.log(`ok auto zoom fits the page at ${w} px`);
    await rulerOnPage(`Auto zoom at ${w} px`);
  }
  // The ribbon shrinks step by step as the window narrows, on every tab.
  for (const w of [1920, 1440, 1280, 1100, 900, 700, 500]) {
    await page.setViewportSize({ width: w, height: 800 });
    for (const t of ["Home", "Insert", "Layout", "References", "Research", "Review", "View"]) {
      await tab(t);
      await sleep(150);
      await ribbonControls(`${t} at ${w} px`);
      const over = await page.evaluate(() => { const r = document.querySelector(".fo-rb-row"); return r ? r.scrollWidth - r.clientWidth : 0; });
      if (over > 1) problems.push(`${t} at ${w} px: the ribbon row overflows by ${over}px`);
    }
    if ([1440, 1100, 900, 700].includes(w)) { await tab("Home"); await sleep(200); await page.screenshot({ path: `${out}/13-home-${w}.png` }); console.log(`${out}/13-home-${w}.png`); }
  }
  await page.setViewportSize({ width: 900, height: 800 });
  await tab("Home");
  await shot("13-narrow-900");
  await page.setViewportSize({ width: 1440, height: 900 });
  const theme = async (t) => {
    await page.getByRole("button", { name: "File", exact: true }).click();
    await page.getByRole("tab", { name: "Options" }).click();
    await page.getByRole("combobox", { name: "Theme", exact: true }).selectOption(t);
    await page.keyboard.press("Escape");
  };
  await theme("dark");
  await tab("Home");
  await shot("02-writing-dark");
  await theme("light");
  // The ribbon in Spanish and in the right-to-left pseudo-locale (ADR-0063): every tab's words come
  // from the catalogue, nothing is cut off or blank, the window is mirrored, axe finds nothing.
  for (const [lang, label] of [["es", "Spanish"], ["qps-plocm", "right to left"]]) {
    await page.evaluate((c) => localStorage.setItem("folio.language.v1", JSON.stringify({ choice: c })), lang);
    await page.reload();
    await page.locator(".fo-rb-tabs [role=tab]").first().waitFor();
    await page.locator(".fo-prose").waitFor({ timeout: 15000 });
    const tabs = page.locator(".fo-rb-tabs [role=tab]");
    const n = await tabs.count();
    for (let i = 0; i < n; i += 1) {
      await tabs.nth(i).click();
      await sleep(150);
      await ribbonControls(`${label}, tab ${i + 1}`);
      const left = await page.evaluate((names) => {
        const out = [];
        for (const root of document.querySelectorAll(".fo-head, .fo-status")) {
          const w = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
          for (let t = w.nextNode(); t; t = w.nextNode()) {
            if (t.parentElement.closest("kbd, .fo-keytip, [aria-hidden=true] svg")) continue;
            let x = t.textContent;
            for (const v of names) x = x.replaceAll(v, "");
            x = x.replace(/\b(Folio|APA|MLA|IEEE|Chicago|Word|PDF|Lean|Alt|Ctrl|Esc)\b/g, "");
            if (/\b[A-Za-z]{3,}\b/.test(x) && t.parentElement.getClientRects().length) out.push(t.textContent.trim());
          }
        }
        return [...new Set(out)];
      }, ["Autonomous Cyber Defense", "Who decides when a machine defends", "Times New Roman", "Normal"]);
      if (lang !== "es") for (const w of left) problems.push(`${label}, tab ${i + 1}: words not from the catalogue: ${w}`);
      if (i === 0 || i === 2) await shot(`16-${lang}-tab${i + 1}`);
    }
    await page.setViewportSize({ width: 900, height: 800 });
    await tabs.first().click();
    await shot(`16-${lang}-900`);
    await page.setViewportSize({ width: 1440, height: 900 });
    if (lang === "qps-plocm") {
      const dir = await page.evaluate(() => document.documentElement.dir);
      const mirrored = await page.evaluate(() => {
        const f = document.querySelector(".fo-rb-file")?.getBoundingClientRect();
        const t = [...document.querySelectorAll(".fo-rb-tabs [role=tab]")].at(-1)?.getBoundingClientRect();
        return f && t ? f.left > t.left : false;
      });
      if (dir !== "rtl" || !mirrored) problems.push(`right to left: the window is not mirrored (dir ${dir})`);
      else console.log("ok right to left: the ribbon is mirrored");
      await rulerOnPage("right to left");
    }
  }
  await page.evaluate(() => localStorage.setItem("folio.language.v1", JSON.stringify({ choice: "en" })));
  await page.reload();
  await page.locator(".fo-prose").waitFor({ timeout: 15000 });
  await page.getByRole("button", { name: "File", exact: true }).click();
  await page.getByRole("tab", { name: "Open" }).click();
  await page.getByRole("button", { name: "Close this project and show all projects" }).click();
  await page.locator(".fo-list[aria-label=Projects] .fo-nav").first().waitFor();
  await shot("15-library");
  await page.getByRole("button", { name: /^Options for / }).first().click();
  await page.getByRole("button", { name: "Open for review (read-only)" }).click();
  // Review mode opens on its overview (ADR-0071); the paper is one button away.
  await page.getByRole("heading", { name: "Overview", exact: true }).waitFor({ timeout: 15000 });
  await shot("14-review-overview");
  await page.getByRole("button", { name: "Go to the paper" }).click();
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

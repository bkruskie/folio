// The guide's pictures (ADR-0068): real screenshots of the current app, taken against the real
// core through the screens bridge (as the scenarios are), in the light theme at 1440×900, with
// callout numbers drawn over them where the text refers to them. Run it on every release so the
// guide never shows an old window:
//
//   cd ui && npm run build && node e2e/guide-shots.mjs            # every picture, English and Spanish
//   node e2e/guide-shots.mjs start-window window-ribbon            # only some
//
// Needs the bridge (`cargo build -p folio --example screens_bridge`, or BRIDGE=<path>), Chrome
// (CHROME=<path>), python3 with reportlab and Pillow, and qpdf (for the fixtures). Pictures are
// written to docs/guide/img/<name>.webp (Spanish to docs/guide/img/es/), downscaled to at most
// 1200 px wide. Selectors are data attributes, never words, so the same steps work in Spanish.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, cpSync, copyFileSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Scenario, command, doc, heading, para, seg, newId, REPO, sleep } from "./scenarios/lib.mjs";

const OUT = join(REPO, "docs", "guide", "img");
const only = new Set(process.argv.slice(2));
const want = (name) => !only.size || only.has(name);
const tmp = mkdtempSync(join(tmpdir(), "folio-guide-shots-"));

/* ---------------------------------------------------------------------------- Pictures */

/** Numbered circles over elements (or at points), drawn into the page for one picture. */
async function callouts(page, items) {
  await page.evaluate((list) => {
    const layer = document.createElement("div");
    layer.id = "fo-shot-callouts";
    layer.setAttribute("aria-hidden", "true");
    Object.assign(layer.style, { position: "fixed", inset: "0", pointerEvents: "none", zIndex: "99999" });
    for (const [sel, n, where] of list) {
      const el = document.querySelector(sel);
      if (!el) continue;
      const r = el.getBoundingClientRect();
      const ring = document.createElement("div");
      Object.assign(ring.style, { position: "fixed", left: `${r.left - 3}px`, top: `${r.top - 3}px`, width: `${r.width + 6}px`, height: `${r.height + 6}px`,
        border: "2px solid #B8360B", borderRadius: "6px", boxSizing: "border-box" });
      const dot = document.createElement("div");
      const x = where === "right" ? r.right - 4 : where === "below" ? r.left + r.width / 2 - 13 : r.left - 13;
      const y = where === "below" ? r.bottom - 6 : r.top - 13;
      Object.assign(dot.style, { position: "fixed", left: `${Math.max(2, x)}px`, top: `${Math.max(2, y)}px`, width: "26px", height: "26px", borderRadius: "13px",
        background: "#B8360B", color: "#fff", font: "700 15px/26px system-ui, sans-serif", textAlign: "center", boxShadow: "0 0 0 2px #fff" });
      dot.textContent = String(n);
      layer.append(ring, dot);
    }
    document.body.append(layer);
  }, items);
}
const clearCallouts = (page) => page.evaluate(() => document.getElementById("fo-shot-callouts")?.remove());

let lang = "en";
const made = [];
/** Save a picture: the whole window, or a box around some elements (CSS selectors) with a margin. */
async function shot(page, name, opts = {}) {
  if (!want(name)) return;
  // Tooltips and the caret blink are not part of the picture.
  await page.mouse.move(1439, 899);
  await sleep(250);
  if (opts.callouts) await callouts(page, opts.callouts);
  let clip;
  if (opts.around) {
    const boxes = (await Promise.all(opts.around.map((s) => page.locator(s).first().boundingBox().catch(() => null)))).filter(Boolean);
    if (boxes.length) {
      const m = opts.margin ?? 12;
      const x0 = Math.max(0, Math.min(...boxes.map((b) => b.x)) - m), y0 = Math.max(0, Math.min(...boxes.map((b) => b.y)) - m);
      const x1 = Math.min(1440, Math.max(...boxes.map((b) => b.x + b.width)) + m), y1 = Math.min(900, Math.max(...boxes.map((b) => b.y + b.height)) + m);
      clip = { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
    }
  }
  if (opts.clip) clip = opts.clip;
  const png = join(tmp, `${name}.png`);
  await page.screenshot({ path: png, ...(clip ? { clip } : {}) });
  if (opts.callouts) await clearCallouts(page);
  const dir = lang === "en" ? OUT : join(OUT, lang);
  mkdirSync(dir, { recursive: true });
  execFileSync("python3", ["-I", "-c", [
    "import sys; from PIL import Image",
    "im = Image.open(sys.argv[1]).convert('RGB')",
    "w = im.width",
    "im = im.resize((1200, round(im.height * 1200 / w)), Image.LANCZOS) if w > 1200 else im",
    "im.save(sys.argv[2], 'WEBP', quality=82, method=6)",
  ].join("\n"), png, join(dir, `${name}.webp`)]);
  made.push(`${lang}/${name}`);
  console.log(`  ${lang}/${name}.webp`);
}

/* ------------------------------------------------------------------------ The window */

const tabOf = (page, id) => page.locator(`.fo-rb-tabs [data-tab="${id}"]`);
async function tab(page, id) { await tabOf(page, id).click(); await sleep(150); }
/** Click a ribbon tool (a command id, or m:<menu>) on the tab named. */
async function tool(page, tabId, id) {
  await dismissDialogs(page);
  await tab(page, tabId);
  await page.locator(`.fo-ribbon .fo-rb-row .fo-rb-btn[data-id="${id}"]`).first().click();
  await sleep(300);
}
/** Close any dialog left open (a stray click can open the title page's). */
async function dismissDialogs(page) {
  for (let i = 0; i < 4 && await page.locator(".fo-dialog-backdrop, [role=dialog][aria-modal=true]").count(); i++) {
    await page.keyboard.press("Escape");
    await sleep(200);
    const cancel = page.locator(".fo-dialog-backdrop button", { hasText: /^(Cancel|Cancelar)$/ }).first();
    if (await cancel.count()) await cancel.click().catch(() => {});
  }
}
async function escape(page, n = 1) { for (let i = 0; i < n; i++) { await page.keyboard.press("Escape"); await sleep(120); } }
async function closePanels(page) {
  for (const sel of [".fo-right .fo-panelframe-head .fo-iconbtn:last-of-type", "nav.fo-left .fo-panelframe-head .fo-iconbtn:last-of-type"]) {
    const b = page.locator(sel).first();
    if (await b.count() && await b.isVisible()) await b.click().catch(() => {});
  }
  await sleep(150);
}
/** Open the article from the sources panel: it is read in the middle with the evidence beside it. */
async function openSource(page) {
  await tool(page, "view", "sources-panel");
  await page.locator("nav.fo-left .fo-nav", { hasText: "okonkwo" }).first().click();
  await page.locator(".fo-reader").first().waitFor({ timeout: 15000 }).catch(() => {});
  await closeSources(page);
  await sleep(800);
}
async function closeSources(page) {
  const b = page.locator("nav.fo-left .fo-panelframe-head .fo-iconbtn:last-of-type").first();
  if (await b.count() && await b.isVisible()) await b.click().catch(() => {});
}
async function toPaper(page) {
  const tabs = page.locator(".fo-center-tabs [role=tab]");
  if (await tabs.count()) await tabs.first().click().catch(() => {});
}
/** Scroll the paper so its first page of text (after the title page) is in view. */
async function toText(page) {
  await page.evaluate(() => {
    const sheet = document.querySelector(".fo-sheet-doc");
    const scroller = sheet?.closest(".fo-paper-scroll") ?? sheet?.parentElement;
    if (sheet && scroller) scroller.scrollTop = sheet.getBoundingClientRect().top - scroller.getBoundingClientRect().top + scroller.scrollTop - 24;
  });
  await sleep(200);
}
async function caretAtEnd(page) {
  await page.locator(".fo-prose").first().click({ position: { x: 20, y: 20 } }).catch(() => {});
  await page.keyboard.press("Control+End");
}

/* ------------------------------------------------------------------------------ Data */

async function makeProject(s, b) {
  for (const f of ["okonkwo-2023-sleep.pdf", "review-source-01.pdf", "review-source-02.pdf", "review-source-03.pdf"]) s.give(b, f);
  const pid = await s.createProject(b, "Sleep and memory essay");
  const { assets } = await s.importAndWait(b, ["okonkwo-2023-sleep.pdf", "review-source-01.pdf", "review-source-02.pdf", "review-source-03.pdf"]);
  const pdf = assets.find((a) => a.name === "okonkwo-2023-sleep.pdf");
  const src = await b.execute(command("source.create", pid, { kind: "journal_article", asset_id: pdf.id, fields: {
    title: "Sleep and memory in first-year students", authors: [{ family: "Okonkwo", given: "C." }], issued: "2023",
    container_title: "Journal of Student Learning", volume: "12", issue: "3", pages: "41-58" } }));
  const text = (await b.query("asset.text", { asset_id: pdf.id })).text;
  const quote = (q) => { const i = text.indexOf(q); const start = [...text.slice(0, i)].length; return { start, end: start + [...q].length, ok: i >= 0 }; };
  const q1 = quote("Sleep supports the consolidation of newly learned material.");
  const q2 = quote("All-night study sessions are common in the first year of university.");
  const ev1 = q1.ok ? await b.execute(command("evidence.capture", pid, { asset_id: pdf.id, char_start: q1.start, char_end: q1.end, kind: "quote" })) : null;
  const ev2 = q2.ok ? await b.execute(command("evidence.capture", pid, { asset_id: pdf.id, char_start: q2.start, char_end: q2.end, kind: "paraphrase" })) : null;
  await b.execute(command("claim.create", pid, { text: "Sleep before an exam helps students remember what they studied", kind: "paraphrase", evidence: ev1 ? [ev1.id] : [] })).catch(() => {});
  await b.execute(command("claim.create", pid, { text: "All-night studying is a poor strategy for first-year students", kind: "argument", evidence: ev2 ? [ev2.id] : [] })).catch(() => {});
  const view = await s.newPaper(b, pid, "Essay");
  const cite = (evidence, locator) => ({ type: "citation", attrs: { citationId: newId("cit"), claimId: null, evidenceIds: evidence ? [evidence.id] : [], sourceIds: [src.id], locator } });
  const cell = (type, text) => ({ type, attrs: { segmentId: seg() }, content: [{ type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text }] }] });
  const body = doc(
    heading(1, "Sleep and Memory Before Exams"),
    { type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text: "Many first-year students study through the night before an exam. Research suggests this is a poor trade, because sleep helps the brain keep what it learned " }, cite(ev1, "p. 2"), { type: "text", text: "." }] },
    heading(2, "What the evidence shows"),
    para("Students who slept fewer than six hours recalled fewer items than those who slept eight. The effect is largest becuase memory is consolidated during deep sleep."),
    { type: "table", attrs: { segmentId: seg() }, content: [
      { type: "tableRow", attrs: { segmentId: seg() }, content: [cell("tableHeader", "Hours of sleep"), cell("tableHeader", "Items recalled")] },
      { type: "tableRow", attrs: { segmentId: seg() }, content: [cell("tableCell", "Fewer than 6"), cell("tableCell", "Fewer")] },
      { type: "tableRow", attrs: { segmentId: seg() }, content: [cell("tableCell", "8"), cell("tableCell", "More")] },
    ] },
    para("The mean number of items recalled in each group is"),
    { type: "mathBlock", attrs: { latex: "\\bar{x} = \\frac{1}{n} \\sum_{i=1}^{n} x_i", label: "eq:mean", numbered: true, segmentId: seg() } },
    heading(2, "Advice for students"),
    para("Plan revision across several days, and protect the night before the exam for sleep."),
  );
  const saved = await s.savePaper(b, pid, view, body, []);
  const cur = await b.query("document.get", { document_id: view.summary.id });
  await b.execute(command("document.settings.set", pid, { settings: { ...cur.settings, style: "apa7", title: "Sleep and Memory Before Exams", author: "Maya Lindqvist",
    course: "PSY 101: Introduction to Psychology", instructor: "Dr. R. Hale", date: "December 3, 2026", running_head: null } },
    { record_id: view.summary.id, expected_revision: saved.summary?.revision ?? cur.summary.revision }));
  return { pid, src, view };
}

/* ------------------------------------------------------------------------------- Run */

async function window(s, b, l) {
  lang = l;
  const page = await s.page(b);
  await page.addInitScript((choice) => {
    localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true, tourDone: true }));
    localStorage.setItem("folio.language.v1", JSON.stringify({ choice }));
  }, l);
  await page.reload();
  await page.locator(".fo-ribbon").waitFor({ timeout: 30000 });
  await page.locator(".fo-prose").first().waitFor({ timeout: 30000 });
  await sleep(800);
  await toText(page);
  return page;
}

async function main() {
  const s = new Scenario("guide-shots", tmp);
  const fixtures = join(tmp, "fixtures");
  execFileSync("python3", [join(REPO, "ui", "e2e", "scenarios", "make_fixtures.py"), fixtures], { stdio: "ignore" });
  cpSync(fixtures, s.fixtures, { recursive: true });
  try {
    // The start page, first run: the welcome card and a project already made.
    const lib = await s.computer("library");
    await s.createProject(lib, "Sleep and memory essay");
    await s.createProject(lib, "Lab report: pendulum");
    await lib.execute(command("session.close_project", null, {}));
    for (const l of ["en", "es"]) {
      lang = l;
      const page = await s.page(lib);
      await page.addInitScript((choice) => localStorage.setItem("folio.language.v1", JSON.stringify({ choice })), l);
      await page.reload();
      await page.locator(".fo-start").waitFor({ timeout: 30000 });
      await sleep(600);
      await shot(page, "start-library", { callouts: [[".fo-start-name, .fo-start input", 1]] });
      await page.context().close();
    }

    const b = await s.computer("student");
    const { pid, view } = await makeProject(s, b);
    // Spanish first: the English run goes on to add an equation and code to the paper.
    for (const l of ["es", "en"]) {
      const page = await window(s, b, l);
      const both = true; // pictures used by the Spanish chapters too
      const enOnly = l === "en";
      // Start here
      await shot(page, "start-window", { callouts: [[".fo-title-doc", 1], [".fo-rb-tabs", 2], [".fo-sheet-doc", 3], [".fo-status", 4], [".fo-rb-assistant", 5]] });
      if (enOnly) await shot(page, "window-whole");
      else await shot(page, "window-whole");
      await tool(page, "research", "m:import");
      await shot(page, "start-import", { around: [".fo-ribbon", ".fo-rb-menu"], margin: 8 });
      await escape(page);
      await openSource(page);
      await shot(page, "start-reader");
      await toPaper(page);
      await closePanels(page);
      await caretAtEnd(page);
      await tool(page, "insert", "p-cite");
      await page.getByRole("dialog").first().waitFor({ timeout: 8000 }).catch(() => {});
      await sleep(400);
      await shot(page, "start-cite");
      if (enOnly) await shot(page, "citing-dialog");
      await page.locator(".fo-citepick-head button").first().click().catch(() => {});
      // The window
      await tab(page, "home");
      await shot(page, "window-ribbon", { around: [".fo-head"], margin: 0, callouts: [[".fo-rb-file", 1], [".fo-rb-tabs", 2], [".fo-rb-group:nth-of-type(3)", 3], [".fo-rb-launch", 4], [".fo-rb-assistant", 5], [".fo-rb-display", 6]] });
      // Contextual Table tab: the caret in the table.
      await page.locator(".fo-prose td, .fo-prose th").nth(2).click().catch(() => {});
      await sleep(400);
      await shot(page, "window-contextual", { around: [".fo-head"], margin: 0 });
      if (enOnly) await shot(page, "writing-table");
      await caretAtEnd(page);
      // KeyTips: press and release Alt.
      await page.keyboard.press("Alt");
      await sleep(300);
      await shot(page, "window-keytips", { around: [".fo-head"], margin: 0 });
      await escape(page, 2);
      await shot(page, "window-qat", { around: [".fo-qat"], margin: 40 });
      await tool(page, "view", "sources-panel");
      await page.locator("nav.fo-left").waitFor({ timeout: 8000 }).catch(() => {});
      await sleep(400);
      await shot(page, "window-panels", { callouts: [["nav.fo-left .fo-panelframe-head", 1]] });
      if (enOnly) await shot(page, "research-sources");
      await closePanels(page);
      await shot(page, "window-status", { around: [".fo-status"], margin: 0 });
      await page.locator(".fo-rb-file").click();
      await page.locator(".fo-backstage").waitFor({ timeout: 8000 });
      await sleep(600);
      await shot(page, "window-file");
      await escape(page);
      if (!enOnly) { await page.context().close(); continue; }
      void both;

      // Writing and layout
      await tab(page, "home");
      await shot(page, "writing-styles", { around: [".fo-head", ".fo-page"], clip: { x: 0, y: 0, width: 1440, height: 420 } });
      await tool(page, "layout", "m:margins");
      await sleep(300);
      await shot(page, "writing-page-setup", { clip: { x: 0, y: 0, width: 1440, height: 520 } });
      await escape(page);
      await page.evaluate(() => { const sc = document.querySelector(".fo-paper-scroll"); if (sc) sc.scrollTop = 0; });
      await sleep(300);
      await shot(page, "writing-title-page", { callouts: [[".fo-titlesheet-edit", 1]] });
      await dismissDialogs(page);
      // An equation and a code block at the end.
      await caretAtEnd(page);
      await page.keyboard.press("Enter");
      await caretAtEnd(page);
      await page.keyboard.press("Enter");
      await tool(page, "insert", "p-code");
      await sleep(300);
      await page.keyboard.type("hours = [5, 6, 8]\nprint(sum(hours) / len(hours))");
      await sleep(600);
      await page.locator(".fo-prose pre, .fo-prose .fo-code, .fo-prose [data-type]").last().evaluate((el) => el.scrollIntoView({ block: "center" })).catch(() => {});
      await shot(page, "writing-equation");
      await escape(page);

      // Research
      await openSource(page);
      // Select words in the source so the save bar shows.
      await page.evaluate(() => {
        const root = document.querySelector(".fo-reader");
        const walker = root && document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
        for (let n = walker?.nextNode(); n; n = walker.nextNode()) {
          const i = n.textContent.indexOf("Students who slept");
          if (i >= 0) {
            const r = document.createRange(); r.setStart(n, i); r.setEnd(n, Math.min(n.textContent.length, i + 60));
            const sel = getSelection(); sel.removeAllRanges(); sel.addRange(r);
            n.parentElement.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
            break;
          }
        }
      });
      await sleep(500);
      await shot(page, "research-reader");
      await page.evaluate(() => getSelection()?.removeAllRanges());
      await tool(page, "research", "add-claim");
      await sleep(500);
      await page.locator(".fo-right [aria-label='Claims'], .fo-right .fo-claims").first().evaluate((el) => el.scrollIntoView({ block: "start" })).catch(() => {});
      await shot(page, "research-claims");
      await toPaper(page);
      await closePanels(page);
      await tool(page, "research", "m:maps");
      await page.locator(".fo-rb-menu [role^=menuitem]").first().click();
      await sleep(1200);
      await shot(page, "research-maps");
      await escape(page);
      await tool(page, "research", "m:maps");
      await page.locator(".fo-rb-menu [role^=menuitem]").first().click();
      await sleep(300);
      await page.keyboard.press("Control+Shift+E");
      await page.getByRole("dialog").first().waitFor({ timeout: 8000 }).catch(() => {});
      await page.keyboard.type("sleep");
      await sleep(1200);
      await shot(page, "research-search");
      await escape(page);
      // The Source Manager.
      await tool(page, "research", "source-manager");
      await page.locator("#fo-sm-title").waitFor({ timeout: 10000 }).catch(() => {});
      await page.locator("[role=grid] tbody tr").first().click().catch(() => {});
      await sleep(800);
      await shot(page, "research-manager");
      await escape(page, 2);
      await dismissDialogs(page);

      // Citing
      await tab(page, "references");
      await shot(page, "citing-references", { around: [".fo-head"], margin: 0 });
      await tool(page, "references", "cite");
      await sleep(1500);
      await shot(page, "citing-check");
      await tool(page, "references", "cite");

      // The style-change preview: References › Citation style ▾ › MLA.
      await toPaper(page);
      await tool(page, "references", "m:citeStyle");
      await page.locator(".fo-rb-menu [role^=menuitem]", { hasText: /MLA/ }).first().click().catch(() => {});
      await page.locator("#fo-sc-title").waitFor({ timeout: 10000 }).catch(() => {});
      await sleep(800);
      await shot(page, "citing-style-change");
      await escape(page);
      await dismissDialogs(page);

      // Comments in the margin: two comments on the paper's words.
      await toPaper(page);
      for (const [n, text] of [[0, "Cite the study here, not just the claim."], [2, "Good advice; keep it."]]) {
        await page.locator(".fo-prose > p").nth(n).click({ position: { x: 6, y: 8 } }).catch(() => {});
        await page.keyboard.press("Home");
        await page.keyboard.press("Shift+End");
        await tool(page, "review", "p-comment");
        await sleep(500);
        const box = page.locator(".fo-margin textarea, .fo-findbar textarea, .fo-findbar input").last();
        await box.click().catch(() => {});
        await box.fill(text).catch(() => {});
        await page.keyboard.press("Control+Enter");
        await sleep(800);
      }
      await toText(page);
      await sleep(600);
      await shot(page, "checking-comments");

      // Checking
      await toPaper(page);
      await tool(page, "review", "p-writing");
      await sleep(2500);
      await shot(page, "checking-writing");
      await closePanels(page);
      await tool(page, "review", "p-writing");
      await tool(page, "review", "originality");
      await sleep(800);
      const run = page.locator(".fo-originality button.fo-primary, [data-testid='originality'] button.fo-primary").first();
      if (await run.count()) { await run.click().catch(() => {}); await sleep(2500); }
      await shot(page, "checking-originality");
      await tool(page, "review", "originality");

      // The assistant
      await page.locator(".fo-rb-assistant").click();
      await sleep(800);
      await shot(page, "assistant-panel");
      const models = page.locator(".fo-right button", { hasText: /^Models$/ }).first();
      if (await models.count()) { await models.click(); await sleep(800); }
      await shot(page, "assistant-models");
      await escape(page);
      await closePanels(page);

      // Your record
      await tool(page, "review", "checkpoint");
      await page.getByRole("dialog").first().waitFor({ timeout: 8000 }).catch(() => {});
      await sleep(500);
      await shot(page, "record-checkpoint");
      await escape(page);
      await page.locator(".fo-prose p").nth(1).click({ position: { x: 40, y: 8 } }).catch(() => {});
      await tool(page, "review", "p-history");
      await sleep(1200);
      await shot(page, "record-history");
      await closePanels(page);
      await tool(page, "research", "insights");
      await sleep(1500);
      await shot(page, "record-insights");
      await tool(page, "research", "insights");

      // Group projects
      await tool(page, "review", "group");
      await page.getByRole("dialog").first().waitFor({ timeout: 8000 }).catch(() => {});
      await sleep(600);
      await shot(page, "group-dialog");
      await escape(page);

      // Keyboard shortcuts
      await page.locator(".fo-rb-tabs [data-tab='home']").focus();
      await page.keyboard.press("Control+K");
      await page.getByRole("dialog").first().waitFor({ timeout: 8000 }).catch(() => {});
      await page.keyboard.type("cite");
      await sleep(500);
      await shot(page, "shortcuts-palette");
      await escape(page);
      await page.context().close();
    }

    // Instructors: the project file opened for review on another computer.
    if (want("instructor-review")) {
      lang = "en";
      await b.call("export_package_dialog", { projectId: pid, password: null });
      const pkg = readdirSync(join(b.data, "exports")).find((f) => f.endsWith(".folio"));
      const h = await s.computer("instructor");
      copyFileSync(join(b.data, "exports", pkg), join(h.data, "fixtures", pkg));
      await h.call("review_package_dialog", {});
      const page = await s.page(h);
      await page.addInitScript(() => localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true, tourDone: true })));
      await page.reload();
      await page.locator("[data-review]").waitFor({ timeout: 30000 });
      await page.waitForFunction(() => /intact|altered/.test(document.querySelector("[data-review]")?.textContent ?? ""), null, { timeout: 10000 }).catch(() => {});
      await sleep(800);
      await shot(page, "instructor-review", { callouts: [["[data-review]", 1]] });
    }
    void view;
  } finally {
    await s.close();
    for (const p of s.problems) console.log(`  problem: ${p}`);
    rmSync(tmp, { recursive: true, force: true });
  }
  console.log(`${made.length} pictures written to ${OUT}`);
}

await main();

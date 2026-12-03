// One student's journey through Folio, against the real core (through the screens bridge): real
// imports (PDFium for the PDF, the limited child for the picture, Tesseract for its words), real
// evidence, claims, paper, citation check, maps, record and exports. Nothing on screen is staged.
//
// The one stand-in is the assistant's model: no real model runs here, so a scripted Ollama-like
// server on 127.0.0.1 (started below, model name "scripted-stand-in") returns a fixed answer.
// Everything Folio does with that answer (recording it, checking quotes word for word, labels,
// the AI statement) is the real core. Without a model the panel says so; that is shown first.
//
// Since ADR-0044–0049 it also imports a Word file, a web page and a BibTeX file (details found in
// each, with a disagreement), sets up the page and a style with the menus, adds a contents list,
// a two-column section, a titled table and a cross-reference, equations, a Python block run in
// the sandbox (its matplotlib picture placed in the paper), a Lean block (Lean is not installed
// here, and the window says so), the writing check, the originality report, the model doctor on
// the tiny test model, a withdrawn claim link, a reworded note, and the instructor report.
//
// Usage: node e2e/journey.mjs <bridge url> <out folder> [<data folder of the bridge>]
import { chromium } from "playwright";
import { copyFileSync, mkdirSync, readFileSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { execFileSync } from "node:child_process";

const [url, out, data] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
// The tiny random-weight test model (tools/make_test_model.py) is the model file the student
// "chooses" for the model doctor; the bridge takes it from the fixtures folder.
const tiny = new URL("../../target/test-model/tiny-llama.gguf", import.meta.url);
if (data && existsSync(tiny) && !existsSync(`${data}/fixtures/tiny-llama.gguf`)) copyFileSync(tiny, `${data}/fixtures/tiny-llama.gguf`);
const browser = await chromium.launch({ executablePath: process.env.CHROME || "/usr/bin/google-chrome", args: ["--no-sandbox"] });
const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1, colorScheme: "light" });
await page.addInitScript({ content: readFileSync(new URL("./tauri-shim.js", import.meta.url), "utf8") });
page.on("pageerror", (e) => console.error("page error:", e.message));
const shots = [];
// On a failure, keep a picture of where it stopped.
process.on("uncaughtException", async (e) => {
  console.error(e);
  await page.screenshot({ path: `${out}/failed.png` }).catch(() => {});
  await browser.close().catch(() => {});
  process.exit(1);
});
const layout = [];
const shot = async (name) => {
  await page.waitForTimeout(350);
  // The window itself never scrolls: only its panels do.
  const over = await page.evaluate(() => document.scrollingElement.scrollHeight - innerHeight);
  if (over > 0) layout.push(`${name}: the window is ${over}px taller than the screen`);
  // Nothing in the paper is drawn outside its page.
  const outside = await page.evaluate(() => {
    const sheet = document.querySelector(".fo-sheet-doc");
    if (!sheet) return 0;
    const r = sheet.getBoundingClientRect();
    return [...sheet.querySelectorAll(".fo-prose > *")].filter((e) => { const b = e.getBoundingClientRect(); return b.width > 0 && (b.left < r.left - 1 || b.right > r.right + 1); }).length;
  });
  if (outside > 0) layout.push(`${name}: ${outside} blocks of the paper are drawn outside its page`);
  await page.screenshot({ path: `${out}/${name}.png` }); shots.push(name); console.log("shot", name);
};
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const saved = () => page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
const step = (s) => console.log("--", s);

// Every screen shot here is checked with axe as Chrome renders it: text contrast (the
// color-contrast rule) and every WCAG 2.2 A/AA and best-practice rule (names, roles, landmarks,
// focusable content, headings…). Any finding fails the journey.
const axeSource = readFileSync(new URL("../node_modules/axe-core/axe.min.js", import.meta.url), "utf8");
const contrastReport = [];
const axeReport = [];
const contrast = async (label) => {
  await page.evaluate(axeSource);
  const found = await page.evaluate(async () => {
    const r = await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"] } });
    const words = (x) => x.nodes.map((n) => `${x.id}: ${n.target.join(" ")}: ${(n.any[0] ?? n.all[0] ?? n.none[0])?.message ?? x.help}`);
    return { contrast: r.violations.filter((x) => x.id === "color-contrast").flatMap(words), other: r.violations.filter((x) => x.id !== "color-contrast").flatMap(words) };
  });
  console.log(`axe ${label}: ${found.contrast.length} contrast problems, ${found.other.length} other findings`);
  for (const f of found.other) console.log("   ", f);
  contrastReport.push({ label, problems: found.contrast });
  axeReport.push({ label, problems: found.other });
};

/** Drag the mouse across exactly these words in the source, the way a person selects them. */
async function dragOver(words) {
  // Scroll it into view until it stays put (pictures above it may still be loading).
  await page.waitForFunction(() => !document.body.innerText.includes("Drawing the picture…") && [...document.querySelectorAll(".fo-center img")].every((i) => i.complete && i.naturalWidth > 0));
  for (let i = 0; i < 30; i++) {
    const p = (w) => [...document.querySelectorAll("[data-start]")].find((p) => p.textContent.includes(w));
    await page.evaluate(([w, f]) => { const p = new Function("w", `return (${f})(w)`)(w); p?.scrollIntoView({ block: "center", behavior: "instant" }); }, [words, p.toString()]);
    await page.waitForTimeout(250);
    const ok = await page.evaluate(([w, f]) => {
      const p = new Function("w", `return (${f})(w)`)(w);
      const r = p?.getBoundingClientRect();
      return !!r && r.top > 60 && r.top < innerHeight - 120;
    }, [words, p.toString()]);
    if (ok) break;
  }
  const r = await page.evaluate((w) => {
    for (const p of document.querySelectorAll("[data-start]")) {
      const i = p.textContent.indexOf(w);
      if (i < 0) continue;
      // Find the text nodes (the passage may already be cut by highlight marks).
      const at = (n) => {
        const tw = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
        for (let t = tw.nextNode(); t; t = tw.nextNode()) { if (n <= t.length) return [t, n]; n -= t.length; }
        return null;
      };
      const range = document.createRange(); range.setStart(...at(i)); range.setEnd(...at(i + w.length));
      const rects = [...range.getClientRects()].filter((x) => x.width > 0); const a = rects[0], b = rects[rects.length - 1];
      return { x1: a.left + 1, y1: a.top + a.height / 2, x2: b.right - 1, y2: b.top + b.height / 2 };
    }
    return null;
  }, words);
  if (!r) throw new Error(`not on screen: ${words}`);
  await page.mouse.move(r.x1, r.y1); await page.mouse.down();
  await page.mouse.move(r.x2, r.y2, { steps: 14 }); await page.mouse.up();
}
const pickbar = () => page.getByRole("toolbar", { name: "Save the selected passage" });

// ---------------------------------------------------------------------------------------------
step("project");
await page.goto(url);
// The first run: a welcome card in the empty page (not a blocking dialog).
await page.getByRole("region", { name: "Welcome to Folio" }).waitFor();
await shot("124-welcome-first-run");
await contrast("welcome");
await page.getByLabel("New project").fill("Who Decides? Responsibility in Autonomous Cyber Defense");
await page.getByRole("button", { name: "Create" }).click();
await page.getByText("No sources yet").waitFor();
await shot("125-new-project-empty-states-and-next-steps");
await contrast("new project, empty states");
await page.getByLabel("Theme").selectOption("light");

step("import");
// Same trusted import path as the native file picker (paths never come from the window).
await invoke("journey_import", { names: ["lindqvist-2024.pdf", "attribution-chart.png", "field-notes.md"] });
await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 3 && !document.body.innerText.includes("Reading…"), null, { timeout: 60000 });
await shot("70-three-sources-imported");
await contrast("sources imported");

// Each file's bibliographic details, in the Source details panel. For the PDF, Folio offers the
// title and author its document properties state; the student uses them (recorded as from the
// file, unverified), types the rest from the article's first page, and checks the title.
const details = () => page.getByRole("region", { name: "Source details" });
const openDetails = async (file) => {
  await page.getByRole("button", { name: "Source details", description: file }).click();
  await details().getByText(/No source details yet|What a reference to this file needs/).waitFor();
};
const saveDetails = async () => {
  await details().getByRole("button", { name: "Save source details" }).click();
  await details().getByText(/^Saved\./).waitFor();
};
await openDetails("lindqvist-2024.pdf");
const foundInFile = details().getByRole("group", { name: "Found in the file" });
await foundInFile.getByText("read as Lindqvist, A.", { exact: false }).waitFor();
await foundInFile.getByRole("button", { name: "Use the title found in the PDF's document properties (Title)" }).click();
await foundInFile.getByRole("button", { name: "Use the authors found in the PDF's document properties (Author)" }).click();
await details().getByLabel("Publication date").fill("2024");
await details().getByLabel("Journal", { exact: true }).fill("Journal of Illustrative Cyber Ethics");
await details().getByLabel("Volume").fill("3");
await details().getByLabel("Issue").fill("2");
await details().getByLabel("Pages").fill("1-2");
await details().getByTestId("reference-preview").getByText("Journal of Illustrative Cyber Ethics").waitFor();
await saveDetails();
await details().getByRole("button", { name: "Mark title verified" }).click();
await details().getByText("Verified by you").waitFor();
await page.locator(".fo-center").evaluate((e) => { e.scrollTop = 0; });
await shot("70a-source-details-from-the-file");
await contrast("source details");

await openDetails("attribution-chart.png");
await details().getByLabel("What kind of work is it?").selectOption("image");
await details().getByRole("button", { name: "Add an author" }).click();
await details().getByLabel("Family name or organisation (1)").fill("Hale");
await details().getByLabel("Given names (1)").fill("M.");
await details().getByLabel("Publication date").fill("2025");
await details().getByLabel("Title", { exact: true }).fill("Days to attribute an incident");
await details().getByLabel("Published by").fill("Illustrative Analyst Survey");
await saveDetails();

await openDetails("field-notes.md");
await details().getByLabel("What kind of work is it?").selectOption("personal");
await details().getByRole("button", { name: "Add an author" }).click();
await details().getByLabel("Family name or organisation (1)").fill("Rivera");
await details().getByLabel("Given names (1)").fill("S.");
await details().getByLabel("Date", { exact: true }).fill("2026-11-12");
await details().getByLabel("What it is").fill("Interview notes");
await saveDetails();
await details().getByRole("button", { name: "Close" }).click();

// ---------------------------------------------------------------------------------------------
step("more formats: Word, a web page, a reference file");
// A report saved from Word, a saved web page and a reference manager's BibTeX file, through the
// same import path. Folio reads each file's own statements of its details in the limited child.
await invoke("journey_import", { names: ["okafor-2025-oversight.docx", "review-of-thresholds.html", "reading-list.bib"] });
await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 6 && !document.body.innerText.includes("Reading…"), null, { timeout: 60000 });
await shot("100-word-web-page-and-reference-file-imported");
await contrast("more formats imported");

// Word: the document properties give the title, author and date; the first page prints a DOI.
await openDetails("okafor-2025-oversight.docx");
await foundInFile.getByText("doi.org", { exact: false }).or(foundInFile.getByText("10.5555/folio.2025.017")).first().waitFor();
await details().getByLabel("What kind of work is it?").selectOption("report");
await foundInFile.getByRole("button", { name: /^Use the title found in/ }).first().click();
await foundInFile.getByRole("button", { name: /^Use the authors found in/ }).first().click();
await foundInFile.getByRole("button", { name: /^Use the doi found in/i }).first().click();
await details().getByLabel("Publication date").fill("2025");
await saveDetails();
await details().evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("101-details-found-in-a-word-file");
await contrast("word details");

// The web page: its citation tags, its window title and its structured data; two places give
// different dates, and Folio lists both instead of choosing.
await openDetails("review-of-thresholds.html");
await foundInFile.locator(".fo-sd-conflict").first().waitFor();
await foundInFile.getByRole("button", { name: /^Use the title found in .*citation_title/ }).first().click();
await foundInFile.getByRole("button", { name: /^Use the authors found in .*citation_author/ }).first().click();
await details().evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("102-details-found-in-a-web-page-with-a-disagreement");
await contrast("web page details");

// The reference file: each entry listed on its own; the article already in the project is
// marked, the book is added as a source (recorded as from the file, not verified).
await openDetails("reading-list.bib");
const entries = details().getByRole("group", { name: "Entries in this reference file" });
await entries.waitFor();
await entries.getByRole("button", { name: /^Add “Who Answers for the Machine/ }).click();
await details().getByText(/^Added “Who Answers for the Machine/).waitFor();
await entries.evaluate((e) => e.scrollIntoView({ block: "center", behavior: "instant" }));
await shot("103-reference-file-entries-one-added");
await contrast("reference file entries");
await details().getByRole("button", { name: "Close" }).click();
if (process.env.STOP === "formats") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("read the PDF");
await page.getByRole("button", { name: /lindqvist-2024\.pdf/ }).click();
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click().catch(() => {});
await page.getByRole("region", { name: "Page 2" }).waitFor();

// Highlight a passage (not evidence yet), then note on page 1.
await dragOver("Responsibility need not be located at the moment of execution");
await pickbar().waitFor();
await pickbar().getByRole("button", { name: "Highlight gold" }).click();
await page.locator("mark.fo-mark").first().waitFor();
await page.locator("details.fo-marks > summary").click();
await page.locator("details.fo-marks .fo-note-form select").selectOption("1");
await page.locator("details.fo-marks .fo-note-form textarea").fill("Kinetic-weapons vocabulary: check whether the other sources share this assumption about time.");
await page.locator("details.fo-marks .fo-note-form").getByRole("button", { name: "Add note" }).click();
await page.getByRole("list", { name: "Notes on pages" }).waitFor();

// A quotation and a statistic, each saved at its exact place.
await dragOver("The engineer who sets the threshold has made the decision.");
await pickbar().getByRole("button", { name: "Quote" }).click();
await page.getByText("Found word for word").first().waitFor();
await dragOver("62 of 80 automated responses ran before an analyst saw an alert");
await pickbar().getByRole("button", { name: "Statistic" }).click();
await page.locator(".fo-ev").nth(1).waitFor();
await page.getByRole("button", { name: "Close", exact: true }).first().click().catch(() => {});
await page.locator("details.fo-marks").evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("71-pdf-highlight-note-quote-statistic");
await contrast("pdf reader");

if (process.env.STOP === "pdf") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("Glass Screen on the chart");
await page.getByRole("button", { name: /attribution-chart\.png/ }).click();
const glass = page.getByRole("region", { name: "Glass Screen" });
await glass.locator(".fo-glass-frame img").waitFor();
await glass.getByRole("button", { name: "Select the whole picture" }).click();
await page.locator("#fo-glass-desc").fill("Bar chart: days to attribute an incident fall each year, from 19 in 2021 to 11 in 2024.");
await glass.getByRole("button", { name: "Save figure as evidence" }).click();
const figure = page.getByRole("article", { name: "Figure" });
await figure.waitFor();
// Only a number Folio itself read in the picture can back a statistic; the student confirms it.
await figure.getByPlaceholder("e.g. 37%").fill("19");
await figure.getByRole("button", { name: "Confirm number" }).click();
await figure.getByText("Confirmed number:").waitFor();
await page.locator(".fo-glass-head").evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await page.locator("[aria-label='Figures from this source']").evaluate((e) => e.scrollIntoView({ block: "end", behavior: "instant" }));
await shot("72-glass-screen-visible-text-yours-no-vision-model");
await contrast("glass screen");

// ---------------------------------------------------------------------------------------------
step("claims");
await page.getByRole("status").getByRole("button", { name: "Dismiss" }).click().catch(() => {});
const addClaim = async (text, kind, rests) => {
  await page.getByLabel("New claim").fill(text);
  await page.getByLabel("What kind of statement is it?").selectOption(kind);
  for (const r of rests) await page.locator(".fo-rests label", { hasText: r }).getByRole("checkbox").check();
  await page.getByRole("button", { name: "Add claim" }).click();
  await page.locator(".fo-claims .fo-ev", { hasText: text.slice(0, 40) }).waitFor();
};
const QUOTE = "The engineer who sets the threshold has made the decision.";
await addClaim(QUOTE, "quotation", ["The engineer"]);
await addClaim("Responsibility is fixed when thresholds are set, yet attribution still takes days: the people who set thresholds answer for responses no one reviewed in time.", "synthesis", ["The engineer", "Figure from attribution-chart"]);
await addClaim("Faster attribution will not by itself bring a human back into the decision.", "hypothesis", []);
await addClaim("Thresholds cannot anticipate every adversary, so no one can answer in advance for what they trigger.", "argument", []);
// Link the objection to the synthesis: "the objection challenges the synthesis".
// A claim's card by its own words (another card's link sentences may quote them too).
const claimCard = (words) => page.locator(".fo-claims li.fo-ev").filter({ has: page.locator(":scope > .fo-ev-words", { hasText: words }) });
const linkClaims = async (on, relation, other) => {
  const card = claimCard(on);
  await card.getByRole("button", { name: "Link…" }).click();
  const form = card.getByRole("form", { name: "Link this claim" });
  const value = await form.getByLabel("What bears on it").locator("option", { hasText: other }).first().getAttribute("value");
  await form.getByLabel("What bears on it").selectOption(value);
  await form.getByLabel("How it bears on this claim").selectOption(relation);
  await form.getByText(/^Reads:/).waitFor();
  await form.getByRole("button", { name: "Add link" }).click();
  await form.waitFor({ state: "detached" });
};
await linkClaims("Responsibility is fixed when thresholds are set", "challenges", "Thresholds cannot");
await page.getByText("Contested").waitFor();
await page.locator(".fo-right").evaluate((el) => { el.scrollTop = el.querySelector(".fo-claims").offsetTop - 10; });
await shot("73-claims-kinds-and-an-unanswered-challenge");
await contrast("claims");

// The student answers the objection with a claim of their own, which challenges it.
await addClaim("A threshold can be reviewed after every incident; whoever reviews it answers for the next response.", "argument", []);
await linkClaims("Thresholds cannot anticipate every adversary", "challenges", "A threshold can be reviewed");
await page.waitForFunction(() => !document.body.innerText.includes("Answer or acknowledge the challenge from “Thresholds cannot"));
await page.locator(".fo-right").evaluate((el) => { el.scrollTop = el.querySelector(".fo-claims").offsetTop - 10; });
await shot("74-claims-challenge-answered");

// ---------------------------------------------------------------------------------------------
step("paper");
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
await page.getByRole("button", { name: "Start a paper" }).click();
await page.locator(".fo-prose").waitFor();
await page.getByRole("button", { name: "Title page and style" }).click();
const tp = page.getByRole("dialog", { name: "Title page and style" });
await tp.locator("select").first().selectOption("apa7");
await tp.getByRole("textbox", { name: "Title", exact: true }).fill("Who Decides? Responsibility in Autonomous Cyber Defense");
await tp.getByRole("textbox", { name: "Author", exact: true }).fill("Sam Rivera");
await tp.getByRole("textbox", { name: "Course", exact: true }).fill("PHIL 240: Ethics of Technology");
await tp.getByRole("textbox", { name: "Instructor", exact: true }).fill("Dr. Okafor");
await tp.getByRole("textbox", { name: /^Date/ }).fill("December 1, 2026");
await tp.getByRole("button", { name: "Save" }).click();
await tp.waitFor({ state: "detached" });

const prose = page.locator(".fo-prose");
// The editor takes focus back a frame after a toolbar or dialog action; type only once it has.
const inEditor = () => page.waitForFunction(() => !!document.activeElement?.closest(".ProseMirror"));
const style = async (v) => { await page.getByLabel("Paragraph style").selectOption(v); await inEditor(); };
const type = async (t) => { await inEditor(); await page.keyboard.type(t); };
await prose.click();
await style("heading1");
await type("Responsibility Before the Response");
await page.keyboard.press("Enter"); // a heading is followed by body text
await type("Autonomous cyber defense seems to take the human out of the decision: a defensive system acts within milliseconds, faster than any review. Lindqvist argues that responsibility moves rather than disappears. As she puts it, ");
await page.getByRole("button", { name: "Cite a claim or evidence" }).click();
await page.getByRole("dialog", { name: "Cite" }).getByRole("button", { name: "Quote and cite" }).first().click();
await type(" The speed is real: in one exercise, 62 of 80 automated responses ran before an analyst saw an alert ");
await page.getByRole("button", { name: "Cite a claim or evidence" }).click();
await page.getByRole("dialog", { name: "Cite" }).locator("li", { hasText: "62 of 80" }).getByRole("button", { name: "Cite", exact: true }).click();
await type(".");
await page.getByRole("button", { name: "Add a footnote" }).click();
await page.getByLabel("Footnote text").fill("The exercise is described in the article as an illustration; it is not a field study.");
await page.getByRole("button", { name: "Add footnote" }).click();
await inEditor();
await page.keyboard.press("Enter");
await style("heading1");
await type("Attribution Is Getting Faster");
await page.keyboard.press("Enter");
await type("The survey of analysts shows attribution taking fewer days each year (see Figure 1).");
await saved();

// The figure: the student's saved Glass Screen figure, with a title; the credit is the engine's.
await page.getByRole("button", { name: "Place a figure" }).click();
const fp = page.getByRole("dialog", { name: "Place a figure" });
await fp.getByRole("button", { name: "Choose" }).first().click();
await fp.getByLabel("Title", { exact: true }).fill("Days to Attribute an Incident, 2021–2024");
await fp.locator(".fo-figure-preview").waitFor();
await fp.getByRole("button", { name: "Insert figure" }).click();
await fp.waitFor({ state: "detached" });
await saved();

// A comment on the student's own words.
// Select the words with the mouse, as a person would.
const cr = await page.evaluate((w) => {
  for (const p of document.querySelectorAll(".fo-prose p")) {
    const i = p.textContent.indexOf(w);
    if (i < 0) continue;
    const at = (n) => {
      const tw = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
      for (let t = tw.nextNode(); t; t = tw.nextNode()) { if (n <= t.length) return [t, n]; n -= t.length; }
      return null;
    };
    p.scrollIntoView({ block: "center", behavior: "instant" });
    const range = document.createRange(); range.setStart(...at(i)); range.setEnd(...at(i + w.length));
    const rects = [...range.getClientRects()].filter((x) => x.width > 0); const a = rects[0], b = rects[rects.length - 1];
    return { x1: a.left + 1, y1: a.top + a.height / 2, x2: b.right - 1, y2: b.top + b.height / 2 };
  }
  return null;
}, "responsibility moves rather than disappears");
await page.mouse.move(cr.x1, cr.y1); await page.mouse.down(); await page.mouse.move(cr.x2, cr.y2, { steps: 12 }); await page.mouse.up();
await page.waitForTimeout(200);
await page.getByRole("button", { name: "Comment on the selected words" }).click();
await page.getByLabel("Comment", { exact: true }).fill("Say where it moves to. Is the reviewer the same person as the engineer?");
await page.getByRole("button", { name: "Add comment" }).click();
// Adding opens the comments beside the page.
await page.locator("button[aria-label='Comments'][aria-pressed='true']").waitFor();
await page.getByText("Say where it moves to.").first().waitFor();
await page.getByRole("status").getByRole("button", { name: "Dismiss" }).click().catch(() => {});
// The page and the comments beside it need the room the side panel takes: it folds away.
await page.getByRole("button", { name: "Hide the side panel" }).click();
for (const sel of [".fo-center", ".fo-paper-scroll"]) await page.locator(sel).evaluate((e) => { e.scrollTop = 0; e.scrollLeft = 0; });
await shot("75-paper-heading-quote-cited-footnote-comment");
await contrast("paper");
// Bring the figure (label, title, picture, credit) up under the toolbar.
await page.evaluate(() => {
  const label = [...document.querySelectorAll(".fo-prose *")].find((e) => e.textContent.trim() === "Figure 1");
  for (const sel of [".fo-paper-scroll", ".fo-center"]) {
    const box = document.querySelector(sel);
    box.scrollTop += label.getBoundingClientRect().top - box.getBoundingClientRect().top - 120;
  }
});
await shot("76-paper-figure-caption-and-credit");
await page.getByRole("button", { name: "Comments", exact: true }).click();

if (process.env.STOP === "paper") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("layout: page setup, a style, contents");
// The Word-like menus above the formatting bar.
const menu = async (top, item) => {
  await page.getByRole("menubar", { name: "Paper menus" }).getByRole("menuitem", { name: top, exact: true }).click();
  await page.getByRole("menu", { name: top }).getByRole("menuitem", { name: item, exact: true }).or(
    page.getByRole("menu", { name: top }).getByRole("menuitemcheckbox", { name: item, exact: true })).click();
};
const dialog = (title) => page.getByRole("dialog", { name: title });
/** A dialog's field by the words of its label (a wrapping label also holds the options' words). */
const field = (dlg, words) => dlg.locator("label").filter({ has: page.locator(":scope > span", { hasText: new RegExp(`^${words}( \\(changed\\))?$`) }) }).locator("select, input, textarea").first();
/** Bring a place in the paper to the top of the page view. */
const scrollPaperTo = async (fn, arg, offset = 40) => {
  await page.evaluate(([f, a, off]) => {
    const el = new Function("a", `return (${f})(a)`)(a);
    for (const sel of [".fo-paper-scroll", ".fo-center"]) {
      const box = document.querySelector(sel);
      box.scrollLeft = 0;
      box.scrollTop += el.getBoundingClientRect().top - box.getBoundingClientRect().top - off;
    }
  }, [fn.toString(), arg, offset]);
};
// The last place (a contents list repeats the headings at the top).
const byText = (t) => [...document.querySelectorAll(".fo-prose p, .fo-prose h1, .fo-prose h2, .fo-prose h3, .fo-prose td, .fo-prose th")].reverse().find((e) => e.textContent.includes(t));
/** Put the caret right after these words (their last place in the paper), by clicking there. */
const caretAfter = async (words) => {
  const at = await page.evaluate((w) => {
    for (const p of [...document.querySelectorAll(".fo-prose p, .fo-prose h1, .fo-prose h2, .fo-prose h3")].reverse()) {
      const i = p.textContent.lastIndexOf(w);
      if (i < 0) continue;
      p.scrollIntoView({ block: "center", behavior: "instant" });
      let n = i + w.length;
      const tw = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
      for (let t = tw.nextNode(); t; t = tw.nextNode()) {
        if (n <= t.length) {
          const r = document.createRange(); r.setStart(t, n - 1); r.setEnd(t, n);
          const b = r.getBoundingClientRect();
          return { x: b.right - 1, y: b.top + b.height / 2 };
        }
        n -= t.length;
      }
    }
    return null;
  }, words);
  if (!at) throw new Error(`not in the paper: ${words}`);
  await page.mouse.click(at.x, at.y);
  await page.keyboard.press("End");
  await inEditor();
};

// Page setup for the whole paper: A4 with 2.5 cm (72 pt) top/bottom and 2 cm (57 pt) sides.
await menu("File", "Page setup…");
await dialog("Page setup").getByLabel("Size").selectOption("a4");
await dialog("Page setup").getByLabel("Top", { exact: true }).fill("72");
await dialog("Page setup").getByLabel("Bottom", { exact: true }).fill("72");
await dialog("Page setup").getByLabel("Left", { exact: true }).fill("57");
await dialog("Page setup").getByLabel("Right", { exact: true }).fill("57");
await shot("104-page-setup-a4-margins");
await contrast("page setup");
await dialog("Page setup").getByRole("button", { name: "Apply" }).click();
await dialog("Page setup").waitFor({ state: "detached" });
await saved();

// A style change: Heading 1 in Arial, ink blue, for this paper only.
await caretAfter("Responsibility Before the Response");
await menu("Format", "Styles and presets…");
await field(dialog("Styles and presets"), "Style").selectOption("heading1");
await field(dialog("Styles and presets"), "Typeface").selectOption("arial");
const colour = field(dialog("Styles and presets"), "Colour");
await colour.selectOption({ label: "Ink blue" });
await shot("105-styles-heading-1-changed");
await contrast("styles");
await dialog("Styles and presets").getByRole("button", { name: "Save styles" }).click();
await dialog("Styles and presets").waitFor({ state: "detached" });
await saved();

if (process.env.STOP === "layout") { await browser.close(); process.exit(0); }
// ---------------------------------------------------------------------------------------------
step("equations");
const tools = page.getByRole("toolbar", { name: "Paper tools" });
const equation = async (latex, { inline = false, label = "" } = {}) => {
  await tools.getByRole("button", { name: "Insert an equation" }).click();
  const eq = page.getByRole("dialog", { name: "Insert equation" });
  if (inline) await eq.getByRole("radio", { name: "In the text" }).check();
  await eq.getByLabel("LaTeX").fill(latex);
  if (label) await eq.getByLabel("Label for references (optional)").fill(label);
  await eq.getByText("Word, PDF and web exports: ready.").waitFor();
  return eq;
};
// The end of the second section, after the figure.
// The figure ends the paper: the arrow keys step past it (a gap cursor), and typing starts a
// paragraph there.
await caretAfter("fewer days each year (see Figure 1).");
await page.keyboard.press("ArrowDown");
await page.keyboard.press("ArrowDown");
await page.keyboard.press("ArrowRight");
await page.keyboard.type("H");
await page.waitForFunction(() => [...document.querySelectorAll(".fo-prose > *")].pop()?.textContent === "H");
await page.keyboard.press("Backspace");
await style("heading1");
await type("How Much Faster?");
await page.keyboard.press("Enter");
await type("If the days fall by the same share each year, after ");
let eq = await equation("t", { inline: true });
await eq.getByRole("button", { name: "Insert", exact: true }).click();
await type(" years they are");
eq = await equation("d(t) = d_0 \\, r^{t}", { label: "eq:decay" });
await shot("107-equation-editor-numbered-with-a-label");
await contrast("equation editor");
await eq.getByRole("button", { name: "Insert", exact: true }).click();
await inEditor();
await type("With ");
eq = await equation("d_0 = 19", { inline: true });
await eq.getByRole("button", { name: "Insert", exact: true }).click();
await type(" days in 2021 and 11 in 2024, Equation ");
await tools.getByRole("button", { name: "Refer to a numbered equation" }).click();
await page.getByRole("group", { name: "Equation to refer to" }).getByRole("button", { name: /eq:decay/ }).click();
await type(" gives ");
eq = await equation("r = (11/19)^{1/3} \\approx 0.83", { inline: true });
await eq.getByRole("button", { name: "Insert", exact: true }).click();
await type(".");
await saved();
await scrollPaperTo(byText, "How Much Faster?", 30);
await shot("108-equations-inline-numbered-and-referred-to");
await contrast("equations");

if (process.env.STOP === "math") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("code: a Python block run in the sandbox");
await page.keyboard.press("Enter");
await type("The fit can be checked by running it:");
await page.keyboard.press("Enter");
await tools.getByRole("button", { name: "Insert a code block" }).click();
await inEditor();
const CODE = [
  "import matplotlib.pyplot as plt",
  "years = [2021, 2022, 2023, 2024]",
  "days = [19, 15, 13, 11]",
  "r = (days[-1] / days[0]) ** (1 / 3)",
  "fit = [days[0] * r ** (y - 2021) for y in years]",
  "print(f\"r = {r:.3f}\")",
  "print(\"year,observed,fitted\")",
  "print(\"\\n\".join(f\"{y},{d},{f:.1f}\" for y, d, f in zip(years, days, fit)))",
  "plt.figure(figsize=(5, 3))",
  "plt.plot(years, days, \"o\", label=\"survey\")",
  "plt.plot(years, fit, \"-\", label=\"d(t) = 19 r^t\")",
  "plt.xticks(years)",
  "plt.xlabel(\"Year\")",
  "plt.ylabel(\"Days to attribute\")",
  "plt.legend()",
];
for (const [i, line] of CODE.entries()) { await page.keyboard.type(line); if (i < CODE.length - 1) await page.keyboard.press("Enter"); }
const code = page.locator(".fo-code").first();
await code.getByLabel("Listing caption").fill("Fitting the yearly decline");
// Leave the block (Ctrl+Enter) and go on writing under it.
await caretAfter("The fit can be checked by running it:");
await page.keyboard.press("Control+End");
await saved();
await code.getByRole("button", { name: "Run", exact: true }).click();
const lastRun = code.getByRole("region", { name: "Last run" });
await lastRun.waitFor({ timeout: 120000 });
await scrollPaperTo((t) => document.querySelector(".fo-code"), null, 10);
await shot("109-python-run-in-the-sandbox");
await contrast("code run");

// Place the picture the run made, as a computed output, under the code.
const picture = lastRun.locator(".fo-run-output", { hasText: "Picture" });
if (await picture.count()) await picture.getByRole("button", { name: "Insert in paper" }).click();
else await lastRun.locator(".fo-run-output", { hasText: "Printed output" }).getByRole("button", { name: "Insert in paper" }).click();
const computed = page.locator(".fo-computed").first();
await computed.locator(".fo-computed-head", { hasText: "Listing 1" }).waitFor();
await saved();
await scrollPaperTo(() => document.querySelector(".fo-computed"), null, 10);
await shot("110-computed-output-placed-with-its-run");
await contrast("computed output");

if (process.env.STOP === "code") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("a table with a title, a cross-reference to it, and a Lean block");
// After the computed output: the arrow keys step past it, as past the figure.
await page.locator(".fo-computed").first().click({ position: { x: 20, y: 6 } });
await page.keyboard.press("ArrowDown");
await page.keyboard.type("T");
await page.waitForFunction(() => [...document.querySelectorAll(".fo-prose > *")].pop()?.textContent === "T");
await page.keyboard.press("Backspace");
await inEditor();
await type("The fitted values are set beside the survey's in");
await page.keyboard.press("Enter");
const tableAt = await page.evaluate(() => document.querySelectorAll(".fo-prose table").length);
await page.getByRole("button", { name: "Insert table" }).click();
await page.getByRole("grid").getByRole("gridcell", { name: "4 by 3" }).click();
await page.waitForFunction((n) => document.querySelectorAll(".fo-prose table").length > n, tableAt);
await inEditor();
const cells = ["Year", "Observed (days)", "Fitted, Equation 1 (days)", "2021", "19", "19.0", "2022", "15", "15.8", "2023", "13", "13.2"];
for (const [i, c] of cells.entries()) { await page.keyboard.type(c); if (i < cells.length - 1) await page.keyboard.press("Tab"); }
await page.getByRole("button", { name: "Table properties" }).click();
await field(dialog("Table"), 'Title \\(numbered like figures: "Table 1"\\)').fill("Days to Attribute an Incident, Observed and Fitted");
await dialog("Table").getByRole("button", { name: "Apply" }).click();
await dialog("Table").waitFor({ state: "detached" });
// Back to the sentence above it, and the cross-reference.
await caretAfter("set beside the survey's in");
await type(" ");
await menu("Insert", "Cross-reference…");
const xref = dialog("Cross-reference");
const tableOption = await field(xref, "Refer to").locator("option", { hasText: "Table 1" }).first().getAttribute("value");
await field(xref, "Refer to").selectOption(tableOption);
await xref.getByRole("button", { name: "Insert" }).click();
await xref.waitFor({ state: "detached" });
await inEditor();
await type("; the fit stays within a day of the survey.");
await saved();
await scrollPaperTo(byText, "set beside the survey", 60);
await shot("111-table-with-a-title-and-a-cross-reference");
await contrast("table and cross-reference");

// A Lean block: Folio checks proofs with the Lean on this computer and never downloads one.
// Under the table: the arrow keys step past it.
await page.locator(".fo-prose table td").last().click();
await page.keyboard.press("ArrowDown");
await page.keyboard.press("ArrowDown");
await page.keyboard.type("L");
await page.waitForFunction(() => [...document.querySelectorAll(".fo-prose > *")].pop()?.textContent === "L");
await page.keyboard.press("Backspace");
await type("The subtraction behind the claim that attribution fell by eight days can be checked by Lean:");
await page.keyboard.press("Enter");
await tools.getByRole("button", { name: "Insert a code block" }).click();
await inEditor();
const lean = page.locator(".fo-code").nth(1);
await lean.getByLabel("Code language").selectOption("lean");
await lean.locator("code").click();
await page.keyboard.type("example : (19 : Nat) - 11 = 8 := by decide");
const breaksBefore = await page.evaluate(() => document.querySelectorAll(".fo-prose [data-type='pageBreak'], .fo-prose .fo-pagebreak, .fo-prose hr[data-page-break]").length);
// Ctrl+Enter leaves the code block.
await page.keyboard.press("Control+Enter");
await page.waitForTimeout(300);
const breaksAfter = await page.evaluate(() => document.querySelectorAll(".fo-prose [data-type='pageBreak'], .fo-prose .fo-pagebreak, .fo-prose hr[data-page-break]").length);
if (breaksAfter !== breaksBefore) console.log(`BUG: Ctrl+Enter in a code block also added ${breaksAfter - breaksBefore} page break(s)`);
await saved();
await lean.getByRole("button", { name: "Check", exact: true }).click();
await lean.locator(".fo-code-problem, [aria-label='Lean check']").first().waitFor({ timeout: 60000 });
await scrollPaperTo(() => document.querySelectorAll(".fo-code")[1], null, 60);
await shot("112-lean-block-lean-not-installed");
await contrast("lean");

if (process.env.STOP === "table") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("a section in two columns, contents, and a paragraph to check");
// The student's own section on who reviews thresholds: one sentence follows Lindqvist's words
// too closely (cited, but patchwriting), and the paragraph has slips for the writing check.
await page.locator(".fo-code").nth(1).locator("code").click();
await page.keyboard.press("Control+Enter");
await inEditor();
await style("heading1");
await type("Who Reviews the Thresholds?");
await page.keyboard.press("Enter");
await type("Responsibility does not have to be located at the moment of execution; it can be fixed, documented and audited at the moment the thresholds are set ");
await tools.getByRole("button", { name: "Cite a claim or evidence" }).click();
await page.getByRole("dialog", { name: "Cite" }).locator("li", { hasText: "The engineer who sets" }).getByRole("button", { name: "Cite", exact: true }).first().click();
await type(". Analysts recieve the alert only after the response has run, and studies show that few teams review a threshold more than once a year.");
await saved();

// The last section is set in two columns: a continuous section break, then page setup for it.
await page.keyboard.press("Enter");
await menu("Insert", "Section break (continuous)");
await inEditor();
await style("heading1");
await type("Limits of This Account");
await page.keyboard.press("Enter");
await type("The survey is small and illustrative, and the exercise was not a field study. A threshold that is reviewed often is still a threshold: it fixes in advance what the system will do, and so who answers for it.");
await page.keyboard.press("Enter");
await type("Faster attribution helps the review, not the response. The people who set and review thresholds remain the ones who decide.");
await menu("Format", "Page setup, columns, headers and footers…");
const ps = dialog("Page setup");
await field(ps, "Apply to").selectOption("section");
await field(ps, "Columns").selectOption("2");
await shot("113-section-in-two-columns-page-setup");
await contrast("section page setup");
await ps.getByRole("button", { name: "Apply" }).click();
await ps.waitFor({ state: "detached" });
await saved();

// A table of contents at the top of the paper (Insert menu), drawn live from the headings.
// The caret at the very start of the first heading.
const h1 = await page.locator(".fo-prose h1").first().evaluate((h) => {
  h.scrollIntoView({ block: "center", behavior: "instant" });
  const r = document.createRange(); r.setStart(h.firstChild, 0); r.setEnd(h.firstChild, 1);
  const b = r.getBoundingClientRect(); return { x: b.left + 1, y: b.top + b.height / 2 };
});
await page.mouse.click(h1.x, h1.y);
await page.keyboard.press("Home");
await inEditor();
await menu("Insert", "Table of contents");
await page.locator(".fo-prose .fo-toc").waitFor();
await saved();
for (const sel of [".fo-paper-scroll", ".fo-center"]) await page.locator(sel).evaluate((e) => { e.scrollTop = 0; e.scrollLeft = 0; });
await shot("106-contents-and-heading-1-in-the-changed-style");
await contrast("contents");
await scrollPaperTo(() => document.querySelector(".fo-prose .fo-sectionbreak"), null, 260);
await shot("114-section-break-before-the-two-column-section");

if (process.env.STOP === "sections") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("writing check");
// Folio's own rules on this computer (not AI): underlines by kind, the side panel explains, and
// a fix changes the paper only when the student applies it.
await tools.getByRole("button", { name: /^Writing check/ }).click();
const wc = page.getByRole("complementary", { name: "Writing check" });
await wc.getByText(/things? to look at/).waitFor({ timeout: 60000 });
await wc.getByText("Grammar checked in depth.", { exact: false }).waitFor({ timeout: 60000 }).catch(() => {});
const recieve = wc.locator(".fo-wc-item", { hasText: "recieve" }).first();
await recieve.getByRole("button").first().click();
await page.waitForTimeout(300);
await scrollPaperTo(byText, "Who Reviews the Thresholds?", 30);
await shot("115-writing-check-underlines-and-panel");
await contrast("writing check");
await recieve.getByRole("button", { name: /^Use “receive”/ }).click();
await wc.getByText("Changed to “receive”.", { exact: false }).waitFor();
await saved();
const studies = wc.locator(".fo-wc-item", { hasText: /studies show/i }).first();
if (await studies.count()) await studies.getByRole("button").first().click();
await page.waitForTimeout(300);
await scrollPaperTo(byText, "Who Reviews the Thresholds?", 30);
await shot("116-writing-check-fix-applied");
await contrast("writing check applied");
await tools.getByRole("button", { name: /^Writing check/ }).click();

if (process.env.STOP === "writing") { await browser.close(); process.exit(0); }





// ---------------------------------------------------------------------------------------------
step("citation check");
await page.getByRole("button", { name: "Show the side panel" }).click();
await page.getByRole("button", { name: "Citation check" }).click();
const cc = page.locator("section.fo-cc");
await cc.getByRole("heading", { name: "References preview" }).waitFor();
await page.waitForFunction(() => !document.body.innerText.includes("Checking…"));
// Relevance is the student's call alone: they read the first one and decide.
await cc.getByRole("button", { name: "It supports it" }).first().click();
await cc.getByText(/1 fully checked|1 waiting|· 4 waiting/).first().waitFor().catch(() => {});
await page.waitForTimeout(500);
await shot("77-citation-check-apa");
await contrast("citation check apa");
await cc.locator("#fo-cc-style").selectOption("mla9");
await page.waitForTimeout(600);
await page.waitForFunction(() => !document.body.innerText.includes("Checking…"));
await cc.getByRole("heading", { name: "References preview" }).evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("78-citation-check-mla-works-cited");
await contrast("citation check mla");

// Exports, from the citation check (the bridge saves where the save dialog would have asked).
await cc.locator("#fo-cc-style").selectOption("apa7");
for (const [label, ext, file] of [["Word (.docx)", "docx", "Paper\\.docx"], ["PDF", "pdf", "Paper\\.pdf"], ["instructor report (PDF)", "instructor", "Paper - instructor report\\.pdf"]]) {
  await cc.getByRole("button", { name: `Export ${label}`, exact: true }).click();
  await cc.getByRole("group", { name: "Export your paper" }).getByText(new RegExp(`Saved ${file}`)).waitFor({ timeout: 120000 });
  await cc.getByRole("group", { name: "Export your paper" }).evaluate((e) => e.scrollIntoView({ block: "end", behavior: "instant" }));
  await shot(ext === "instructor" ? "117-exported-instructor-report" : `79-exported-${ext}`);
}
await page.getByRole("button", { name: "Citation check" }).click();

// ---------------------------------------------------------------------------------------------
step("originality");
// Each save queued a check; the last one is read here.
await page.getByRole("button", { name: "Originality" }).click();
const orig = page.locator("section.fo-or");
await orig.getByText(/words are in a match/).waitFor({ timeout: 60000 });
await shot("95-originality-check");
await contrast("originality check");
await orig.getByRole("tab", { name: "In the paper" }).click();
await orig.locator(".fo-or-paper").waitFor();
await shot("96-originality-in-the-paper");
await contrast("originality in the paper");
// The patchwriting: cited, but the sentence keeps Lindqvist's words and order, side by side with
// the differing words marked.
await orig.getByRole("tab", { name: /^Matches/ }).click().catch(() => {});
const close = orig.locator(".fo-or-match", { hasText: "Cited, but too close to the source" }).first();
await close.waitFor();
await close.evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("118-originality-patchwriting-side-by-side");
await contrast("originality patchwriting");
await page.getByRole("button", { name: "Originality" }).click();

// ---------------------------------------------------------------------------------------------
step("maps");
await page.getByRole("button", { name: "Maps" }).click();
// More room for the drawings: both side panels fold away (the buttons beside them).
await page.getByRole("button", { name: "Hide the project panel" }).click();
await page.getByRole("button", { name: "Hide the side panel" }).click();
const maps = page.getByRole("tablist", { name: "Maps" });
for (const [tab, name] of [["Evidence map", "80-map-evidence"], ["Argument map", "81-map-argument"], ["Source map", "82-map-sources"], ["Contribution timeline", "83-map-contribution-timeline"]]) {
  await maps.getByRole("tab", { name: tab }).click();
  await page.waitForFunction(() => !document.body.innerText.includes("Reading the record…"));
  await page.locator("#fo-map-panel .fo-map-svg, #fo-map-panel .fo-map-notes").first().waitFor();
  // The argument map's four columns need about 1,420 px: this one is taken in a wider window.
  if (tab === "Argument map") await page.setViewportSize({ width: 1720, height: 900 });
  await shot(name);
  await contrast(tab);
  if (tab === "Argument map") await page.setViewportSize({ width: 1440, height: 900 });
}
await page.getByRole("button", { name: "Back to the paper" }).click();
await page.getByRole("button", { name: "Show the project panel" }).click();
await page.getByRole("button", { name: "Show the side panel" }).click();

// ---------------------------------------------------------------------------------------------
step("assistant");
await page.getByRole("tab", { name: "Assistant" }).click();
const panel = page.getByRole("region", { name: "Assistant" });
await panel.waitFor();
const QUESTION = "Who has made the decision when an automated response follows a threshold?";
await page.locator("#fo-ask").fill(QUESTION);
await panel.getByRole("button", { name: "Ask", exact: true }).click();
await panel.getByRole("alert").waitFor();
await shot("84-assistant-no-model-assigned");
await contrast("assistant no model");

// The stand-in: an Ollama-like server on 127.0.0.1:11434 that answers from a fixed script. It
// reads the numbered passages Folio sent and cites the one holding the quotation; its third
// statement misquotes on purpose, to show Folio's word-for-word check refusing it.
const stand = createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    const j = body ? JSON.parse(body) : {};
    const send = (o) => { res.setHeader("Content-Type", "application/json"); res.end(JSON.stringify(o)); };
    if (req.url === "/api/tags") return send({ models: [{ name: "scripted-stand-in", digest: "sha256:scripted" }] });
    if (req.url === "/api/show") return send({});
    if (req.url !== "/api/chat") { res.statusCode = 404; return send({ error: "not found" }); }
    const user = (j.messages ?? []).filter((m) => m.role === "user").map((m) => m.content).join("\n");
    const passages = [...user.matchAll(/<<<PASSAGE (\d+) — [^>]*>>>\n([\s\S]*?)\n<<<END \1>>>/g)].map((m) => ({ n: Number(m[1]), text: m[2] }));
    const p = passages.find((x) => x.text.includes("The engineer who sets the threshold"));
    const answer = !p ? { statements: [], not_found: true, suggestion: "" } : {
      statements: [
        { text: "Lindqvist places the decision with the person who sets the response threshold.", label: "documented", passages: [p.n], quote: "The engineer who sets the threshold has made the decision." },
        { text: "On this reading, responsibility is fixed before the response runs, so a fast response does not remove it.", label: "inference", passages: [p.n], quote: "" },
        { text: "Lindqvist also says every threshold is reviewed.", label: "interpretation", passages: [p.n], quote: "Every threshold is reviewed by a second engineer." },
      ],
      not_found: false,
      suggestion: "Lindqvist locates responsibility at the moment a threshold is set, not at the moment the system responds.",
    };
    const content = JSON.stringify(answer);
    if (!j.stream) return send({ model: "scripted-stand-in", message: { content: "ready" }, done: true, done_reason: "stop" });
    res.setHeader("Content-Type", "application/x-ndjson");
    for (let i = 0; i < content.length; i += 40) res.write(JSON.stringify({ model: "scripted-stand-in", message: { content: content.slice(i, i + 40) }, done: false }) + "\n");
    // No token counts: a script has none to report, so Folio shows them as not reported.
    res.end(JSON.stringify({ model: "scripted-stand-in", message: { content: "" }, done: true, done_reason: "stop" }) + "\n");
  });
});
await new Promise((ok, fail) => stand.once("error", fail).listen(11434, "127.0.0.1", ok));

await panel.getByRole("alert").evaluate(() => {}).catch(() => {});
await panel.getByRole("button", { name: "Models" }).click();
const models = page.getByRole("region", { name: "Models" });
await models.locator(".fo-conn", { hasText: "Ollama" }).getByRole("button", { name: "Test connection" }).click();
await models.getByText("1 model on port 11434").waitFor();
await models.locator("#fo-role-writing").selectOption("ollama");
await models.locator("#fo-role-writing-model").fill("scripted-stand-in");
await models.getByRole("button", { name: "Save roles" }).click();
await models.getByRole("status").getByText("Saved").waitFor();
await shot("85-models-writing-role-scripted-stand-in");
await contrast("models");
// A model file for Folio's own runtime: the tiny test model (random weights, not a real model),
// added with "Add a model…" (the bridge picks it where the file dialog would ask), then checked.
if (data && existsSync(`${data}/fixtures/tiny-llama.gguf`)) {
  await models.getByRole("button", { name: "Add a model…" }).click();
  const check = models.getByRole("button", { name: /^Check readiness: / }).first();
  await check.waitFor({ timeout: 60000 });
  await check.click();
  const ready = models.getByRole("status", { name: /^Readiness: / }).first();
  await ready.waitFor({ timeout: 60000 });
  await ready.evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await shot("119-model-doctor-on-the-tiny-test-model");
  await contrast("model doctor");
} else console.log("no tiny test model in the fixtures: model doctor not shown");
await models.getByRole("button", { name: "Back to the assistant" }).click();
await page.locator("#fo-ask").fill(QUESTION);
await panel.getByRole("button", { name: "Ask", exact: true }).click();
await panel.locator(".fo-answer").first().waitFor({ timeout: 60000 });
await page.waitForFunction(() => !document.body.innerText.includes("Asking…"));
await shot("86-assistant-answer-checked-by-folio");
await contrast("assistant answer");

// ---------------------------------------------------------------------------------------------
step("rare, recorded changes: a withdrawn link and a reworded note");
// The student withdraws the reply link (it answers a different objection); the link stays in the
// claim's history, marked withdrawn, with the reason.
await page.getByRole("tab", { name: "Evidence" }).click();
const objection = claimCard("Thresholds cannot anticipate every adversary");
const replyLink = objection.locator(".fo-claim-link", { hasText: "A threshold can be reviewed" }).first();
await replyLink.getByRole("button", { name: "More for this link" }).click();
await replyLink.getByRole("button", { name: "Withdraw this link…" }).click();
const wf = replyLink.getByRole("form", { name: "Withdraw this link" });
await wf.getByLabel("Why (kept in the record)").fill("The reply answers a different objection; I will write a better one.");
await wf.getByRole("button", { name: "Withdraw link" }).click();
await wf.waitFor({ state: "detached" });
await objection.getByText(/withdrawn/i).first().waitFor();
await objection.locator("summary", { hasText: /withdrawn/ }).first().click();
await objection.evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("120-claim-link-withdrawn-with-its-reason");
await contrast("withdrawn link");

// The page note is reworded; the earlier wording is kept and shown.
await page.getByRole("button", { name: /lindqvist-2024\.pdf/ }).click();
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click().catch(() => {});
await page.locator("details.fo-marks > summary").waitFor();
if (!(await page.locator("details.fo-marks").evaluate((d) => d.open))) await page.locator("details.fo-marks > summary").click();
const note = page.locator("details.fo-marks li.fo-note", { hasText: "Kinetic-weapons vocabulary" }).first();
await note.getByRole("button", { name: "More for this note" }).click();
await note.getByRole("button", { name: "Change the wording…" }).click();
await note.getByLabel("New wording").fill("Kinetic-weapons vocabulary: Okafor and Mensah also assume a person stands between detection and response. Check whether anyone does not.");
await note.getByRole("button", { name: "Save wording" }).click();
const reworded = page.locator("details.fo-marks li.fo-note", { hasText: "Okafor and Mensah" }).first();
await reworded.getByText("(changed)").waitFor();
await reworded.getByRole("button", { name: "More for this note" }).click();
await reworded.getByRole("button", { name: /^Show earlier wordings/ }).click();
await reworded.getByRole("list", { name: "Earlier wordings" }).waitFor();
await page.locator("details.fo-marks").evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
await shot("121-note-reworded-earlier-wording-kept");
await contrast("note history");
await page.getByRole("status").getByRole("button", { name: "Dismiss" }).click().catch(() => {});

// ---------------------------------------------------------------------------------------------
step("insights");
await page.getByRole("tab", { name: "Evidence" }).click();
await page.getByRole("button", { name: "Project insights" }).click();
const ins = page.getByRole("region", { name: "Project insights" }).or(page.locator("[aria-label='Project insights']")).first();
await page.getByRole("tab", { name: "AI statement" }).click();
await page.waitForFunction(() => !document.body.innerText.includes("Writing the statement from the record…"));
await shot("87-insights-ai-usage-statement");
await contrast("ai statement");
await page.getByRole("tab", { name: "Research & evidence" }).click();
await page.waitForTimeout(800);
await shot("88-insights-research-and-evidence");
await contrast("research and evidence");
await page.getByRole("tab", { name: "Activity timeline" }).click();
await page.waitForTimeout(800);
await shot("89-insights-activity-timeline");
await contrast("activity timeline");

// Learning (ADR-0056): a concept in the student's own words, an uncertainty, the connections
// Folio found in the sources (with why), and the learning review — never a score — which the
// student chooses to include in the reports. Then the knowledge map draws them.
await page.getByRole("tab", { name: "Learning", exact: true }).click();
await page.getByRole("button", { name: "Add a concept", exact: true }).click();
const conceptDialog = page.getByRole("dialog", { name: "Mark as a concept" });
await conceptDialog.getByRole("textbox", { name: "Term", exact: true }).fill("accountability");
await conceptDialog.getByLabel("Your definition, in your own words").fill("Having to answer for a decision, whether or not anyone is blamed.");
await conceptDialog.getByRole("button", { name: "Save concept" }).click();
await conceptDialog.waitFor({ state: "detached" });
await page.getByRole("heading", { name: "accountability", exact: true }).waitFor();
await page.getByLabel("Something I am unsure about").check();
await page.getByLabel("New uncertainty").fill("Is accountability the same as responsibility?");
await page.getByRole("button", { name: "Add uncertainty" }).click();
await page.getByText("Is accountability the same as responsibility?").first().waitFor();
await page.getByRole("region", { name: "Connections" }).waitFor();
await shot("135-learning-concepts-questions-connections");
await contrast("learning");
await page.getByRole("tab", { name: "Learning review" }).click();
await page.getByRole("region", { name: "What have I learned so far?" }).waitFor();
await page.getByLabel("Include this review in my provenance and instructor reports").check();
await page.getByText("Included. Your reflections are included too.").waitFor();
await shot("136-learning-review");
await contrast("learning review");
await page.getByRole("button", { name: "Maps" }).click();
await page.getByRole("button", { name: "Hide the project panel" }).click();
await page.getByRole("button", { name: "Hide the side panel" }).click();
await page.getByRole("tablist", { name: "Maps" }).getByRole("tab", { name: "Knowledge map" }).click();
await page.locator("#fo-map-panel .fo-map-svg").first().waitFor();
await page.getByRole("button", { name: /^Concept: accountability/ }).focus();
await shot("137-map-knowledge");
await contrast("knowledge map");
await page.getByRole("button", { name: "Back to the paper" }).click();
await page.getByRole("button", { name: "Show the project panel" }).click();
await page.getByRole("button", { name: "Show the side panel" }).click();
await page.getByRole("button", { name: "Project insights" }).click();

// ---------------------------------------------------------------------------------------------
step("dark");
await page.getByLabel("Theme").selectOption("dark");
await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
await page.getByRole("tab", { name: "AI statement" }).click();
await page.waitForTimeout(600);
await shot("90-dark-ai-usage-statement");
await contrast("dark ai statement");
await page.getByRole("button", { name: "Project insights" }).click();
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
await page.locator(".fo-prose").waitFor();
await shot("91-dark-paper");
await contrast("dark paper");
await page.getByRole("button", { name: "Maps" }).click();
await page.getByRole("tablist", { name: "Maps" }).getByRole("tab", { name: "Evidence map" }).click();
await page.locator("#fo-map-panel svg").first().waitFor();
await shot("92-dark-evidence-map");
await contrast("dark evidence map");
await page.getByRole("button", { name: "Back to the paper" }).click();
await page.getByRole("button", { name: /attribution-chart\.png/ }).click();
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click().catch(() => {});
await page.getByRole("article", { name: "Figure" }).waitFor();
await page.locator("[aria-label='Figures from this source']").evaluate((e) => e.scrollIntoView({ block: "end", behavior: "instant" }));
await shot("93-dark-glass-screen");
await contrast("dark glass screen");
await page.getByLabel("Theme").selectOption("light");
await page.waitForFunction(() => document.documentElement.dataset.theme === "light");

// ---------------------------------------------------------------------------------------------
step("guidance and accessibility");
await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click().catch(() => {});
await page.locator(".fo-prose").waitFor();
// Next steps, ticked from the project: sources, evidence, claims, the draft, the citation check,
// originality and the first export are all in the record by now.
await page.locator("[data-tour='next-steps'] .fo-next-all > summary").click();
await page.locator("[data-tour='next-steps']").scrollIntoViewIfNeeded();
await page.locator("[data-tour='next-steps']").screenshot({ path: `${out}/126-next-steps-from-the-project.png` }); shots.push("126-next-steps-from-the-project");
// A "Why?" explanation beside a panel header.
await page.getByRole("tab", { name: "Evidence" }).click().catch(() => {});
await page.getByRole("button", { name: "Why? Evidence, not just sources" }).click();
await page.getByRole("note", { name: "Evidence, not just sources" }).waitFor();
await shot("127-why-evidence-explained");
await contrast("why popover");
await page.keyboard.press("Escape");
// The command palette, from the keyboard.
await page.keyboard.press("Control+K");
await page.getByRole("combobox", { name: "Search actions" }).fill("check");
await shot("128-command-palette");
await contrast("command palette");
await page.keyboard.press("Escape");
await page.keyboard.press("Control+/");
await page.getByRole("dialog", { name: "Keyboard shortcuts" }).waitFor();
await shot("129-keyboard-shortcuts");
await contrast("keyboard shortcuts");
await page.keyboard.press("Escape");
// Settings › Accessibility: high contrast, larger text, Atkinson Hyperlegible.
await page.getByRole("button", { name: "Accessibility settings" }).click();
const a11y = page.getByRole("dialog", { name: "Accessibility" });
await a11y.getByRole("radio", { name: /^High contrast/ }).check();
await a11y.getByRole("radio", { name: /^Atkinson Hyperlegible/ }).check();
await a11y.getByLabel("Interface text size").selectOption("1.25");
await shot("130-accessibility-settings-high-contrast");
await contrast("accessibility settings, high contrast");
await a11y.getByRole("button", { name: "Done" }).click();
await shot("131-high-contrast-paper-larger-text");
await contrast("high contrast paper, larger text");
await page.getByRole("button", { name: "Citation check" }).click();
await page.getByRole("heading", { name: "Citation check" }).waitFor();
await page.waitForTimeout(600);
await shot("132-high-contrast-citation-check");
await contrast("high contrast citation check");
await page.getByRole("button", { name: "Citation check" }).click();
await page.getByLabel("Theme").selectOption("dark");
await page.waitForFunction(() => document.documentElement.dataset.theme === "dark");
await page.getByRole("button", { name: /attribution-chart\.png/ }).click();
await page.getByRole("article", { name: "Figure" }).waitFor();
await shot("133-high-contrast-dark-glass-screen");
await contrast("high contrast dark glass screen");
await page.getByLabel("Theme").selectOption("light");
await page.getByRole("button", { name: "Accessibility settings" }).click();
await page.getByRole("dialog", { name: "Accessibility" }).getByRole("button", { name: "Reset to defaults" }).click();
await page.getByRole("dialog", { name: "Accessibility" }).getByRole("button", { name: "Done" }).click();
// The tour, which points at one part at a time and never covers the window.
await page.keyboard.press("Control+K");
await page.getByRole("combobox", { name: "Search actions" }).fill("tour");
await page.keyboard.press("Enter");
await page.getByRole("dialog", { name: "Projects and sources" }).waitFor();
await page.getByRole("button", { name: "Next", exact: true }).click();
await page.getByRole("button", { name: "Next", exact: true }).click();
await shot("134-tour-step");
await contrast("tour");
await page.keyboard.press("Escape");

stand.close();
await browser.close();

// The exported PDF's first page, drawn by Poppler (pdftoppm), when the bridge's data folder is given.
if (data) {
  for (const [file, prefix] of [["Paper.pdf", "122-exported-pdf-page"], ["Paper - instructor report.pdf", "123-instructor-report-page"]]) {
    const pdf = `${data}/exports/${file}`;
    if (existsSync(pdf)) {
      execFileSync("pdftoppm", ["-png", "-r", "80", pdf, `${out}/${prefix}`]);
      console.log("rendered", pdf);
    } else console.log("no exported PDF at", pdf);
  }
}
console.log(JSON.stringify({ shots, layout, contrast: contrastReport, axe: axeReport.filter((a) => a.problems.length) }, null, 1));
if (contrastReport.some((c) => c.problems.length) || axeReport.some((c) => c.problems.length) || layout.length) process.exitCode = 2;

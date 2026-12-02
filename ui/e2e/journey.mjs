// One student's journey through Folio, against the real core (through the screens bridge): real
// imports (PDFium for the PDF, the limited child for the picture, Tesseract for its words), real
// evidence, claims, paper, citation check, maps, record and exports. Nothing on screen is staged.
//
// The one stand-in is the assistant's model: no real model runs here, so a scripted Ollama-like
// server on 127.0.0.1 (started below, model name "scripted-stand-in") returns a fixed answer.
// Everything Folio does with that answer (recording it, checking quotes word for word, labels,
// the AI statement) is the real core. Without a model the panel says so; that is shown first.
//
// Usage: node e2e/journey.mjs <bridge url> <out folder> [<data folder of the bridge>]
import { chromium } from "playwright";
import { mkdirSync, readFileSync, existsSync } from "node:fs";
import { createServer } from "node:http";
import { execFileSync } from "node:child_process";

const [url, out, data] = process.argv.slice(2);
mkdirSync(out, { recursive: true });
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
  await page.screenshot({ path: `${out}/${name}.png` }); shots.push(name); console.log("shot", name);
};
const invoke = (cmd, args) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [cmd, args]);
const saved = () => page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
const step = (s) => console.log("--", s);

// Text contrast as Chrome renders it (axe's color-contrast rule), on every screen shot here.
const axeSource = readFileSync(new URL("../node_modules/axe-core/axe.min.js", import.meta.url), "utf8");
const contrastReport = [];
const contrast = async (label) => {
  await page.evaluate(axeSource);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: ["color-contrast"] })).violations
    .flatMap((x) => x.nodes.map((n) => `${n.target.join(" ")}: ${n.any[0]?.message ?? ""}`)));
  console.log(`contrast ${label}: ${v.length} problems`);
  contrastReport.push({ label, problems: v });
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
await page.getByLabel("New project").fill("Who Decides? Responsibility in Autonomous Cyber Defense");
await page.getByRole("button", { name: "Create" }).click();
await page.getByText("No files yet").waitFor();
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
await style("h1");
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
await style("h1");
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
for (const sel of [".fo-center", ".fo-paper-scroll"]) await page.locator(sel).evaluate((e) => { e.scrollTop = 0; });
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

if (process.env.STOP === "paper") { await browser.close(); process.exit(0); }

// ---------------------------------------------------------------------------------------------
step("citation check");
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
for (const [label, ext] of [["Word (.docx)", "docx"], ["PDF", "pdf"]]) {
  await cc.getByRole("button", { name: `Export ${label}`, exact: true }).click();
  await cc.getByRole("group", { name: "Export your paper" }).getByText(new RegExp(`Saved Paper\\.${ext}`)).waitFor({ timeout: 60000 });
  await cc.getByRole("group", { name: "Export your paper" }).evaluate((e) => e.scrollIntoView({ block: "end", behavior: "instant" }));
  await shot(`79-exported-${ext}`);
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
await models.getByRole("button", { name: "Back to the assistant" }).click();
await page.locator("#fo-ask").fill(QUESTION);
await panel.getByRole("button", { name: "Ask", exact: true }).click();
await panel.locator(".fo-answer").first().waitFor({ timeout: 60000 });
await page.waitForFunction(() => !document.body.innerText.includes("Asking…"));
await shot("86-assistant-answer-checked-by-folio");
await contrast("assistant answer");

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

stand.close();
await browser.close();

// The exported PDF's first page, drawn by Poppler (pdftoppm), when the bridge's data folder is given.
if (data) {
  const pdf = `${data}/exports/Paper.pdf`;
  if (existsSync(pdf)) {
    execFileSync("pdftoppm", ["-png", "-r", "80", pdf, `${out}/94-exported-pdf-page`]);
    console.log("rendered", pdf);
  } else console.log("no exported PDF at", pdf);
}
console.log(JSON.stringify({ shots, layout, contrast: contrastReport }, null, 1));
if (contrastReport.some((c) => c.problems.length) || layout.length) process.exitCode = 2;

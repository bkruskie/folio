// Amara is a first-year psychology student. She meets terms in a reading, in a lecture and in her
// own thinking, marks them as concepts where she met them (one step), turns on the concept layer
// to see them in her draft, links them on the knowledge map with the keyboard (and changes a
// link's relation), and reads the learning review: which concepts she used in the paper and where
// she met them, which she has not used, and which links she drew herself (ADR-0062).
// The paper's saved text must not change when the concept layer is on; every link change is in
// the record; the map's links say who drew them.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { UI, command, doc, para } from "./lib.mjs";
import { ribbonMenu, sourcesPanel, toPaper, tool } from "../ui.mjs";
export const persona = "First-year student linking concepts on the knowledge map with the keyboard";

const axe = readFileSync(join(UI, "node_modules", "axe-core", "axe.min.js"), "utf8");
async function audit(s, page, label) {
  await page.evaluate(axe);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } })).violations
    .map((x) => ({ id: x.id, impact: x.impact, n: x.nodes.length, where: x.nodes.slice(0, 2).map((n) => n.target.join(" ")) })));
  s.measure(`axe violations: ${label}`, v.reduce((a, x) => a + x.n, 0), "nodes");
  for (const x of v) s.problem(`${label}: ${x.id} (${x.impact}) on ${x.n} element(s), e.g. ${x.where.join(", ")}`);
}

/** Select `words` in the source viewer with the mouse, as a student would. */
async function dragOver(page, words) {
  // Scroll it into view until it stays put (the page picture above it may still be loading).
  await page.waitForFunction(() => [...document.querySelectorAll(".fo-center img")].every((i) => i.complete && i.naturalWidth > 0));
  for (let i = 0; i < 30; i++) {
    const ok = await page.evaluate((w) => {
      const p = [...document.querySelectorAll("[data-start]")].find((x) => x.textContent.includes(w));
      p?.scrollIntoView({ block: "center", behavior: "instant" });
      const r = p?.getBoundingClientRect();
      return !!r && r.top > 60 && r.top < innerHeight - 120;
    }, words);
    await page.waitForTimeout(250);
    if (ok) break;
  }
  const r = await page.evaluate((w) => {
    for (const p of document.querySelectorAll("[data-start]")) {
      const i = p.textContent.indexOf(w);
      if (i < 0) continue;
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
  await page.mouse.move(r.x2, r.y2, { steps: 10 }); await page.mouse.up();
}

/** Research › Learning › Show concepts: the concept layer, a check box on the ribbon (ADR-0062). */
let showConcepts;

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(b, "Sleep, memory and study habits");
  await s.importAndWait(b, ["okonkwo-2023-sleep.pdf"]);
  const page = await s.page(b, { reducedMotion: "reduce" });
  showConcepts = async () => {
    await page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name: "Research", exact: true }).click();
    await page.locator('.fo-rb-btn[data-id="concept-layer"]').click();
  };
  await sourcesPanel(page);
  await page.getByRole("button", { name: /okonkwo-2023-sleep\.pdf/ }).first().click();
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Source" }).click().catch(() => {});
  await page.locator(".fo-page [data-start]").first().waitFor();

  // 1. One step: select a term in the reading and mark it as a concept, where she met it.
  const bar = page.getByRole("toolbar", { name: "Save the selected passage" });
  for (let i = 0; i < 3 && !(await bar.isVisible()); i++) {
    await dragOver(page, "consolidation");
    await bar.waitFor({ timeout: 4000 }).catch(() => {});
  }
  await bar.getByRole("button", { name: "Mark as a concept" }).click();
  await page.locator(".fo-concept-toast").getByText(/Marked “consolidation” as a concept, with where you met it/).waitFor();
  const pin = page.getByRole("button", { name: "Concept “consolidation”: you first met it here. Open the concept." });
  await pin.waitFor();
  s.expect(true, "a term selected in the source becomes a concept in one step, and a mark appears at the passage");
  await s.shot(page, "source-concept-mark");
  let view = await b.query("learning.view");
  const cons = view.concepts.find((c) => c.term === "consolidation");
  s.expect(cons?.origin?.type === "source" && cons.origin_basis === "observed" && cons.definition === "",
    "the concept keeps the passage it was met in (observed) and waits for her own definition");

  // 2. A term from a lecture and an idea of her own (declared), and one defined in her words.
  const add = (payload) => b.execute(command("learning.concept.add", pid, payload));
  const night = await add({ term: "all-night study", definition: "Staying up all night to revise.", origin: { type: "lecture", note: "Week 4 lecture on study habits" } });
  const recall = await add({ term: "recall", definition: "Getting something back out of memory when you need it.", origin: { type: "own_idea" } });
  view = await b.query("learning.view");
  s.expect(view.concepts.find((c) => c.term === "all-night study")?.origin_words === "a lecture: Week 4 lecture on study habits", "a lecture is kept in her words (declared)");

  // 3. Her draft, then the concept layer: terms underlined, definition and origin on hover.
  const made = await s.newPaper(b, pid, "Essay");
  const body = doc(para("All-night study feels productive, but sleep supports consolidation."), para("Without sleep, recall drops before the exam."));
  await s.savePaper(b, pid, made, body);
  const before = JSON.stringify((await b.query("document.get", { document_id: made.summary.id })).body);
  await toPaper(page);
  await page.locator(".fo-prose").waitFor();
  await showConcepts();
  await page.locator(".fo-prose .fo-concept-term").first().waitFor();
  const terms = await page.locator(".fo-prose .fo-concept-term").allInnerTexts();
  s.expect(terms.length === 3, `the concept layer underlines the three terms in the paper (${terms.join(", ")})`);
  await page.locator(".fo-prose .fo-concept-term", { hasText: "consolidation" }).hover();
  const tip = page.getByRole("tooltip");
  await tip.waitFor();
  s.expect((await tip.innerText()).includes("checked by Folio"), "hovering a term shows where she met it");
  await s.shot(page, "paper-concept-layer");
  await page.waitForTimeout(2500);
  const after = JSON.stringify((await b.query("document.get", { document_id: made.summary.id })).body);
  s.expect(before === after, "the paper's saved text is unchanged with the concept layer on");
  await showConcepts();

  // 4. Knowledge map, keyboard only: L on a concept, arrows to another, Enter, choose how.
  await ribbonMenu(page, "Research", "Maps", "Knowledge map");
  await page.getByRole("tablist", { name: "Maps" }).getByRole("tab", { name: "Knowledge map" }).click();
  await page.locator("#fo-map-panel .fo-map-svg").waitFor();
  const first = page.getByRole("button", { name: /^Concept: all-night study/ });
  await first.focus();
  await page.keyboard.press("l");
  await page.getByRole("status").filter({ hasText: "Drawing a link from “all-night study”" }).waitFor();
  // Move along the concepts column (up first, then down) until "consolidation".
  let ok = false;
  for (const key of ["ArrowUp", "ArrowUp", "ArrowDown", "ArrowDown", "ArrowDown", "ArrowDown"]) {
    if (ok) break;
    await page.keyboard.press(key);
    ok = await page.evaluate(() => /consolidation.*Can be linked/.test(document.activeElement?.getAttribute("aria-label") ?? ""));
  }
  s.expect(ok, "the arrow keys reach another concept while drawing a link");
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Draw a link" });
  await dialog.waitFor();
  await dialog.getByLabel("“all-night study” is related to “consolidation”").focus();
  await page.keyboard.press("ArrowDown"); // is a kind of
  await page.keyboard.press("ArrowDown"); // is part of
  await page.keyboard.press("ArrowDown"); // is an example of
  await page.keyboard.press("ArrowDown"); // causes
  await page.keyboard.press("ArrowDown"); // depends on
  await page.keyboard.press("ArrowDown"); // contrasts with
  await dialog.getByLabel("Why (optional)").fill("Staying up cuts the sleep that consolidation needs");
  await dialog.getByRole("button", { name: "Save link" }).click();
  const list = page.getByRole("region", { name: "Links you can change" });
  await list.getByRole("listitem").filter({ hasText: "all-night study contrasts with consolidation" }).waitFor();
  s.expect(true, "a typed link drawn with the keyboard appears on the map and in the list");
  await s.shot(page, "knowledge-map-link-drawn");
  await audit(s, page, "knowledge map with link editing");

  // 5. Change its relation from the list (the earlier link is kept, removed with the reason).
  const item = list.getByRole("listitem").filter({ hasText: "all-night study contrasts with consolidation" });
  s.expect((await item.innerText()).includes("drawn by you"), "the list says who drew the link");
  await item.getByLabel(/Change how it links/).selectOption("causes");
  await item.getByRole("button", { name: "Change" }).click();
  await list.getByRole("listitem").filter({ hasText: "all-night study causes consolidation" }).waitFor();
  view = await b.query("learning.view");
  const links = view.concepts.find((c) => c.id === night.id).links;
  const live = links.filter((l) => l.removed_at == null);
  const old = links.find((l) => l.removed_at != null);
  s.expect(live.length === 1 && live[0].relation === "causes" && live[0].replaces === old?.id && /Relabelled: contrasts with → causes/.test(old?.removed_reason ?? ""),
    "relabelling keeps the earlier link, removed with the reason, and names it on the new one");
  const check = await b.query("record.check");
  s.expect(check.broken_at == null && check.agrees === true, `the record is intact and the data agrees with it after the map edits (${check.summary})`);

  // 6. A link drawn with the list form (the same as drawing it, for a screen reader).
  await list.getByLabel("From", { exact: true }).selectOption({ label: "recall" });
  await list.getByLabel("To", { exact: true }).selectOption({ label: "consolidation" });
  await list.getByLabel("How", { exact: true }).selectOption({ label: "“recall” depends on “consolidation”" });
  await list.getByRole("button", { name: "Add link" }).click();
  await list.getByRole("listitem").filter({ hasText: "recall depends on consolidation" }).waitFor();
  s.expect(true, "the list form adds a typed link without the drawing");

  // 7. The learning review: used and unused concepts, links she drew.
  await tool(page, "Project insights");
  await page.getByRole("tab", { name: "Learning review" }).click();
  const used = page.locator("[data-topic='concepts_used']");
  await used.waitFor();
  const usedText = await used.innerText();
  s.expect(/3 of 3 concepts are in your paper/.test(usedText), "the review counts the concepts used in the paper");
  s.expect(/met in page 1 of okonkwo-2023-sleep\.pdf \(checked by Folio\)|met in page \d of/.test(usedText), "the review says where each was met");
  s.expect(await used.getByRole("button", { name: /Show “consolidation” in your paper/ }).count() === 1, "each used concept opens the paper at its first use");
  const own = await page.locator("[data-topic='own_links']").innerText();
  s.expect(/2 links you drew yourself/.test(own), "the review lists the links she drew herself");
  await used.evaluate((e) => e.scrollIntoView({ block: "start", behavior: "instant" }));
  await s.shot(page, "learning-review-concepts-and-links");
  await audit(s, page, "learning review");
  void recall;
}

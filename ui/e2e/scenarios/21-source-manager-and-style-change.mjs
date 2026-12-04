// Maya has twenty sources gathered over a month, two of them the same article imported twice. Her
// instructor now wants MLA instead of APA, and some of her early citations were typed by hand.
// She opens the Source Manager (Research › Sources), moves through the grid with the keyboard,
// merges the duplicate (both records kept), checks several sources' details at once, names her
// highlight colours, then previews the style change (References › Citations ↘): every citation
// before and after, what MLA needs that is missing, the citations she typed by hand (she links
// one), the layout changes; she applies it and switches back (ADR-0067).
import { command, doc, para, newId, seg } from "./lib.mjs";
export const persona = "Student switching from APA to MLA with a messy source list";

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "note-001.md");
  s.give(b, "note-002.md");
  const pid = await s.createProject(b, "Local records and memory");
  const { assets } = await s.importAndWait(b, ["note-001.md", "note-002.md"]);
  const a1 = assets.find((a) => a.name === "note-001.md").id;
  const lindqvist = { title: "Local records and public memory", authors: [{ family: "Lindqvist", given: "Maja" }], issued: "2024",
    container_title: "Journal of Archival Studies", volume: "12", issue: "3", pages: "40-61", doi: "10.5555/jas.2024.12" };
  const s1 = await b.execute(command("source.create", pid, { kind: "journal_article", fields: lindqvist, asset_id: a1 }));
  // The same article typed in again later, with fewer details.
  const dup = await b.execute(command("source.create", pid, { kind: "journal_article", fields: { ...lindqvist, title: "Local Records and Public Memory", pages: null, volume: null } }));
  const okafor = await b.execute(command("source.create", pid, { kind: "book", fields: { title: "Machines and memory", authors: [{ family: "Okafor", given: "Ada" }], issued: "2021" } }));
  await b.execute(command("research.activity", pid, { type: "source_opened", asset_id: a1 }));
  for (const page of [1, 2]) await b.execute(command("research.activity", pid, { type: "page_viewed", asset_id: a1, page }));
  const cite = (ids, locator) => ({ type: "citation", attrs: { citationId: newId("cit"), claimId: null, evidenceIds: [], sourceIds: ids, locator } });
  const v = await s.newPaper(b, pid, "Records essay");
  const typedSeg = seg();
  await s.savePaper(b, pid, v, doc(
    { type: "paragraph", attrs: { segmentId: seg() }, content: [{ type: "text", text: "Archives shape what a town remembers " }, cite([dup.id], "44"), { type: "text", text: "." }] },
    { type: "paragraph", attrs: { segmentId: typedSeg }, content: [{ type: "text", text: "Machines change that, as the record shows (Okafor, 2021, p. 9)." }] },
    para("The rest of the argument follows.")));

  const page = await s.page(b, { viewport: { width: 1440, height: 900 } });
  await page.locator(".fo-prose").waitFor({ timeout: 30000 });
  const tab = (name) => page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name, exact: true }).click();

  // The Source Manager.
  await tab("Research");
  await page.getByRole("button", { name: /^Sources: manage/ }).click();
  const mgr = page.getByRole("dialog", { name: "Source Manager" });
  if (!s.expect(await mgr.waitFor({ timeout: 10000 }).then(() => true, () => false), "Research › Sources opens the Source Manager")) return;
  const grid = mgr.getByRole("grid", { name: "Sources" });
  await grid.waitFor({ timeout: 10000 });
  s.expect((await grid.getByRole("row").count()) === 4, "the grid lists the three sources under its header");
  s.expect(await mgr.getByText(/1 pair may be the same work/).isVisible(), "the duplicate is offered, not merged");
  await s.shot(page, "01-source-manager");
  // Keyboard: one Tab stop into the grid, arrows between cells.
  await grid.locator("[tabindex='0']").focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowRight");
  await page.waitForTimeout(150);
  const focused = await page.evaluate(() => document.activeElement?.closest("[role=grid]") != null && document.activeElement?.tagName);
  s.expect(focused === "TD", "arrow keys move between the grid's cells");
  // The reading summary says counts and dates, never time spent.
  const lind = grid.getByRole("row").filter({ hasText: "Local records and public memory" }).first();
  await lind.locator("td").nth(1).click();
  s.expect(await mgr.getByText(/time with a source open is not counted as reading/).isVisible(), "the reading summary says counts, not time");
  s.expect(await mgr.getByText(/^1–2$/).isVisible().catch(() => false) || await mgr.getByText("1–2").first().isVisible(), "pages viewed are listed");
  await s.shot(page, "02-reading-summary");

  // Merge the duplicate, keeping the record with the file.
  await mgr.getByRole("button", { name: /^Review:/ }).click();
  const merge = page.getByRole("dialog", { name: "Merge two sources" });
  await merge.waitFor();
  await merge.getByRole("radio", { name: "Local records and public memory", exact: true }).check();
  await s.shot(page, "03-merge");
  await merge.getByRole("button", { name: "Merge", exact: true }).click();
  await mgr.getByText(/Both records are kept/).waitFor({ timeout: 10000 });
  const after = await b.query("sources.manager", {});
  s.expect(after.merged.length === 1 && after.sources.length === 2, "one source merged; both records kept in the project");
  const body = (await b.query("document.get", { document_id: v.summary.id })).body;
  s.expect(JSON.stringify(body).includes(s1.id) && !JSON.stringify(body).includes(dup.id), "the paper's citation now names the kept source");

  // Check several at once: nothing is ticked for her.
  await grid.getByRole("checkbox", { name: "Select every source shown" }).check();
  await mgr.getByRole("button", { name: /^Check 2 selected/ }).click();
  const check = page.getByRole("dialog", { name: "Check several sources" });
  await check.waitFor();
  const boxes = check.getByRole("checkbox");
  s.expect(!(await boxes.first().isChecked()), "no detail is ticked for the student");
  await boxes.first().check();
  await check.getByRole("button", { name: /^Mark 1 checked/ }).click();
  await mgr.getByText(/1 detail marked checked/).waitFor({ timeout: 10000 });
  s.step("ok: one detail checked from the Source Manager");

  // Highlight meanings.
  await mgr.getByRole("button", { name: "Highlight meanings" }).click();
  const mean = page.getByRole("dialog", { name: "Highlight meanings" });
  await mean.getByRole("textbox", { name: "Meaning of Sky" }).fill("Ask in class");
  await s.shot(page, "04-highlight-meanings");
  await mean.getByRole("button", { name: "Save" }).click();
  const m = await b.query("highlight.meanings", {});
  s.expect(m.find((x) => x.colour === "sky")?.name === "Ask in class", "the colour's meaning is kept for the project");

  // Export formats, and the file the core writes.
  await mgr.getByRole("button", { name: /^Export/ }).click();
  s.expect((await mgr.getByRole("menuitem").count()) === 4, "BibTeX, RIS, CSL-JSON and the formatted list are offered");
  await s.shot(page, "05-export-menu");
  await page.keyboard.press("Escape");
  const bib = await b.query("sources.export", { format: "bibtex" });
  s.expect(bib.text.includes("@article{lindqvist2024local,") && bib.text.includes("doi = {10.5555/jas.2024.12}"), "the BibTeX file holds the kept source");
  await page.keyboard.press("Escape");

  // The style change, previewed first.
  await tab("References");
  await page.getByRole("button", { name: /^Change citation style: see what changes/ }).click();
  const sc = page.getByRole("dialog", { name: "Change citation style" });
  if (!s.expect(await sc.waitFor({ timeout: 10000 }).then(() => true, () => false), "References › Citations ↘ opens the preview")) return;
  await sc.getByText(/places? changes?/).first().waitFor({ timeout: 10000 });
  s.expect(await sc.getByText("(Lindqvist 44)").isVisible(), "the citation reads as it will in MLA");
  s.expect(await sc.getByText("(Okafor, 2021, p. 9)", { exact: true }).isVisible(), "the citation typed by hand is found");
  s.expect(await sc.getByText(/Reference heading: “References” → “Works Cited”/).isVisible(), "the layout change is said");
  await s.shot(page, "06-style-preview");
  await sc.getByRole("button", { name: "Link", exact: true }).click();
  await sc.getByText(/Citations typed by hand/).waitFor({ state: "detached", timeout: 10000 }).catch(() => {});
  const linked = JSON.stringify((await b.query("document.get", { document_id: v.summary.id })).body);
  s.expect(linked.includes(okafor.id) && !linked.includes("(Okafor, 2021, p. 9)"), "linking turns the typed citation into a citation of the source");
  await sc.getByRole("button", { name: "Apply MLA 9" }).click();
  const done = page.getByRole("dialog", { name: "The paper now uses MLA 9." });
  await done.waitFor({ timeout: 10000 });
  await s.shot(page, "07-style-applied");
  const now = await b.query("document.get", { document_id: v.summary.id });
  s.expect(now.settings.style === "mla9", "the paper's style is MLA 9");
  await done.getByRole("button", { name: "Switch back to APA 7" }).click();
  await done.waitFor({ state: "detached", timeout: 10000 });
  const changes = await b.query("document.style_changes", { document_id: v.summary.id });
  s.expect(changes.length === 2 && changes[0].to === "apa7", "both changes are recorded and the paper is back in APA 7");
  await page.locator(".fo-prose").waitFor();
  s.expect(!(await page.getByText("Open the saved version").count()), "the open paper read the changes without a conflict");
}

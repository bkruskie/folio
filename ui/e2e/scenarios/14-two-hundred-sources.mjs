// Marcus keeps a reading note per source: 200 of them, imported at once. Opening the project,
// listing the sources, searching and the citation check must stay quick.
import { command } from "./lib.mjs";
import { sourcesPanel } from "../ui.mjs";
export const persona = "Student with 200 sources in one project";

export default async function run(s) {
  const b = await s.computer();
  const names = Array.from({ length: 200 }, (_, i) => `note-${String(i + 1).padStart(3, "0")}.md`);
  for (const n of names) s.give(b, n);
  const pid = await s.createProject(b, "Two hundred sources");
  const r = await s.time("import 200 Markdown notes", () => s.importAndWait(b, names, 600000));
  s.expect(r.assets.length === 200 && r.assets.every((a) => a.extraction === "extracted"), `all 200 were read (${r.assets.filter((a) => a.extraction === "extracted").length})`);
  s.budget("import 200 Markdown notes", 300000);
  // Close and open again, as the next day.
  await b.execute(command("session.close_project", null, {}));
  await s.time("open a project with 200 sources (core)", () => b.execute(command("project.open", null, {}, { record_id: pid, expected_revision: null })));
  s.budget("open a project with 200 sources (core)", 3000);
  await s.time("list 200 sources", () => b.query("assets.list", {}));
  const hits = await s.time("search 200 sources", () => b.query("search.query", { text: "local records" }));
  s.expect(hits.hits.length > 0, `search found ${hits.hits.length}${hits.truncated ? "+" : ""} passages`);
  await s.time("citation check with 200 files", () => b.query("citations.check", { style: "apa7" }));
  await b.execute(command("session.close_project", null, {}));
  const page = await s.page(b);
  const t0 = performance.now();
  await page.getByRole("button", { name: "Two hundred sources" }).first().click();
  await sourcesPanel(page);
  await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 200, null, { timeout: 60000 });
  s.measure("open the project in the window until 200 sources are listed", performance.now() - t0);
  s.budget("open the project in the window until 200 sources are listed", 10000);
  // R3: find one file among 200, by keyboard.
  const search = page.getByRole("searchbox", { name: /Search sources/ });
  if (s.expect(await search.waitFor({ timeout: 15000 }).then(() => true, () => false), "a long sources list has a search box, filters and a sort")) {
    const t1 = performance.now();
    await search.focus();
    await page.keyboard.type("note-137");
    await page.waitForFunction(() => document.querySelectorAll(".fo-list[aria-label=Sources] .fo-nav").length === 1, null, { timeout: 10000 }).catch(() => {});
    s.measure("filter 200 sources to one by name", performance.now() - t1);
    const shown = await page.locator(".fo-list[aria-label=Sources] .fo-nav").allInnerTexts();
    s.expect(shown.length === 1 && shown[0].includes("note-137.md"), `typing a name leaves one file (${shown.length})`);
    s.expect(/1 of 200 files/.test(await page.getByRole("search", { name: "Find a source" }).innerText()), "it says how many of the 200 match");
    await page.keyboard.press("Escape");
    const tools = page.getByRole("search", { name: "Find a source" });
    await tools.getByLabel("Sort").selectOption("name");
    await tools.getByLabel("Evidence", { exact: true }).selectOption("without");
    const sorted = await page.locator(".fo-list[aria-label=Sources] .fo-nav-name").allInnerTexts();
    s.expect(sorted.length === 200 && sorted[0] === "note-001.md" && sorted[199] === "note-200.md", "sorted by name, filtered to files with no evidence yet");
    await s.shot(page, "find-a-source");
  }
}

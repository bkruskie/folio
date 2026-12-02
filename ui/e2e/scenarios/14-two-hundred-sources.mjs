// Marcus keeps a reading note per source: 200 of them, imported at once. Opening the project,
// listing the sources, searching and the citation check must stay quick.
import { command } from "./lib.mjs";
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
  await page.getByRole("button", { name: "Two hundred sources" }).click();
  await page.waitForFunction(() => document.querySelectorAll(".fo-nav").length >= 200, null, { timeout: 60000 });
  s.measure("open the project in the window until 200 sources are listed", performance.now() - t0);
  s.budget("open the project in the window until 200 sources are listed", 10000);
  s.limitation("the sources list has no filter or sort: finding one file among 200 means scrolling (search finds passages, not files)");
}

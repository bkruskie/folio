// Priya remembers a phrase but not where she wrote or read it: in a note, a source, her paper or
// an answer from the assistant? She searches everything at once (Ctrl+Shift+E), moves through
// the results with the keyboard, and opens one exactly where it was found. Later, from the
// library, she searches only the projects she chose to include (ADR-0064).
import { command } from "./lib.mjs";
export const persona = "Student who remembers a phrase but not where it was";

export default async function run(s) {
  const b = await s.computer();
  const names = Array.from({ length: 12 }, (_, i) => `note-${String(i + 1).padStart(3, "0")}.md`);
  for (const n of names) s.give(b, n);
  const pid = await s.createProject(b, "Local history essay");
  await s.importAndWait(b, names);
  await b.execute(command("claim.create", pid, { text: "Local records outlast national archives", kind: "hypothesis", evidence: [] }));
  const r = await s.time("search everything (core)", () => b.query("search.everything", { query: { text: "local records" } }));
  const kinds = r.groups.map((g) => g.kind);
  s.expect(kinds[0] === "claim" && kinds.includes("source_text"), `her own claim comes before source text (${kinds.join(", ")})`);
  s.budget("search everything (core)", 150);
  const phrase = await b.query("search.everything", { query: { text: "\"records matter\"" } });
  s.expect(phrase.total >= 12, `a quoted phrase matches as a phrase (${phrase.total})`);

  const page = await s.page(b);
  await page.locator(".fo-project-title").waitFor({ timeout: 30000 });
  await page.locator("#fo-main").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Control+Shift+E");
  const dialog = page.getByRole("dialog", { name: "Search this project" });
  if (s.expect(await dialog.waitFor({ timeout: 10000 }).then(() => true, () => false), "Ctrl+Shift+E opens the search")) {
    await page.keyboard.type("local records");
    await dialog.getByRole("heading", { name: /Source text/ }).waitFor({ timeout: 10000 });
    const said = await page.getByTestId("announcer").innerText();
    s.expect(/results? in \d+ groups?/.test(said), `the number of results is announced (“${said.trim()}”)`);
    s.expect(await dialog.getByRole("heading", { name: /Claims/ }).isVisible(), "results are grouped by kind");
    await s.shot(page, "results");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("ArrowDown");
    const focused = await page.evaluate(() => document.activeElement?.className ?? "");
    s.expect(focused.includes("fo-find-hit"), "the arrow keys move from the box through the results");
    await dialog.getByRole("heading", { name: /Source text/ }).locator("xpath=..").locator(".fo-find-hit").first().click();
    await page.getByRole("tab", { name: "Source", selected: true }).waitFor({ timeout: 10000 }).then(
      () => s.step("ok: a source-text result opens the source"),
      () => s.problem("expected: a source-text result opens the source"));
    await s.shot(page, "opened");
  }

  // From the library: nothing is searched until she includes a project.
  await b.execute(command("session.close_project", null, {}));
  const none = await b.query("library.search", { text: "local records" });
  s.expect(none.projects.length === 0 && none.not_shared === 1, "a project not included is not searched from the library");
  await b.execute(command("project.search.share", null, { shared: true }, { record_id: pid, expected_revision: null }));
  const found = await b.query("library.search", { text: "local records" });
  s.expect(found.projects[0]?.project_id === pid && found.projects[0].total > 0, "an included project is searched, read-only");
}

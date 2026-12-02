// Kofi's laptop crashes (battery, kill -9) in the middle of a session: while typing, and while a
// long PDF is being read. When he opens Folio again he expects his paper as it was last saved,
// the record intact, the half-done import explained, and a backup he can restore.
import { command, doc, para, sleep } from "./lib.mjs";
export const persona = "Student whose laptop crashes mid-session (recovery and backups)";

export default async function run(s) {
  let b = await s.computer();
  s.give(b, "long-book.pdf");
  s.give(b, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(b, "Crash test essay");
  await s.importAndWait(b, ["okonkwo-2023-sleep.pdf"]);
  let page = await s.page(b);
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
  await page.getByRole("button", { name: "Start a paper" }).click();
  await page.locator(".fo-prose").click();
  await page.keyboard.type("This paragraph was saved before the crash.");
  await page.locator("[data-save='saved']").waitFor({ timeout: 15000 });
  await page.keyboard.type(" These words were typed in the second before it.");
  // The core dies (kill -9) while the window still has unsaved words.
  b.kill9();
  await page.waitForTimeout(2500);
  const label = await page.locator("[data-save]").innerText();
  s.expect(/Not saved/.test(label), `the window says the words are not saved (“${label}”)`);
  const retry = page.getByRole("button", { name: "Try again" });
  s.expect(await retry.isVisible().catch(() => false), "it offers to try again");

  // Folio starts again on the same data folder.
  const t0 = performance.now();
  b = await b.start();
  s.measure("restart after kill -9", performance.now() - t0);
  // A crash takes the window with it: open a new one.
  await page.close();
  page = await s.page(b);
  const projects = await b.query("projects.list", {});
  s.expect(projects.some((p) => p.id === pid), "the project is there after the crash");
  await b.execute(command("project.open", null, {}, { record_id: pid, expected_revision: null }));
  const v = await b.query("record.verify", {});
  s.expect(v.broken_at == null, `the record is intact after the crash (${v.events} events)`);
  const docs = await b.query("documents.list", {});
  const paper = await b.query("document.get", { document_id: docs[0].id });
  const body = JSON.stringify(paper.body);
  s.expect(body.includes("saved before the crash"), "what was saved is there");
  if (!body.includes("typed in the second before")) s.limitation("words typed in the last second before a crash (before autosave's pause) are lost when the whole app dies: no local draft journal yet");

  // A crash while a 300-page PDF is being read.
  await b.call("journey_import", { names: ["long-book.pdf"] });
  for (let i = 0; i < 100; i++) {
    const a = await b.query("assets.list");
    if (a.some((x) => x.name === "long-book.pdf")) break;
    await sleep(100);
  }
  b.kill9();
  b = await b.start();
  await b.execute(command("project.open", null, {}, { record_id: pid, expected_revision: null }));
  await sleep(3000);
  const assets = await b.query("assets.list");
  const book = assets.find((a) => a.name === "long-book.pdf");
  const tasks = await b.query("tasks.list");
  const states = tasks.filter((t) => t.label.includes("long-book")).map((t) => `${t.label}: ${t.state}${t.error ? ` (${t.error})` : ""}`);
  s.step(`after the second crash: ${book ? `the book is ${book.extraction}` : "the book is not in the project"}; tasks: ${states.join("; ")}`);
  let settled = book?.extraction === "extracted";
  for (let i = 0; i < 120 && !settled; i++) {
    await sleep(500);
    const a = (await b.query("assets.list")).find((x) => x.name === "long-book.pdf");
    settled = a?.extraction === "extracted";
    if (a && ["failed", "pending"].includes(a.extraction) && i > 20) break;
  }
  const now = (await b.query("assets.list")).find((x) => x.name === "long-book.pdf");
  if (now) s.expect(settled || now.extraction === "failed", `the interrupted reading resumes or says it stopped (${now.extraction}${now.extraction_error ? `: ${now.extraction_error}` : ""})`);
  else s.expect(states.some((x) => /interrupted|failed/.test(x)), "an import interrupted before the file was copied says so");
  s.expect((await b.query("record.verify", {})).broken_at == null, "the record is still intact");

  // Backups: one now, then restore it as a new project beside the live one.
  const back = await b.call("back_up_now", { projectId: pid });
  s.expect(back.ok, `a backup was made (${back.backup?.bytes} bytes)`);
  const list = await b.query("backups.list", { project_id: pid }).catch((e) => ({ error: e.message }));
  s.step(`backups listed: ${Array.isArray(list) ? list.length : JSON.stringify(list).slice(0, 80)}`);
  const restored = await b.call("restore_backup", { projectId: pid, file: back.backup.file });
  s.expect(restored.ok, "the backup was restored as a new project (the live one untouched)");
  const after = await b.query("projects.list", {});
  s.expect(after.filter((p) => p.status === "active").length === 2, "two projects now: the live one and the restored copy");
}

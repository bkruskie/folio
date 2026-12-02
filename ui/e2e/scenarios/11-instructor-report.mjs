// Rosa shares her finished project with her instructor: she exports the instructor report (one
// PDF) and the project file. Her instructor, Dr. Hale, opens the project file on his own computer
// and checks that the record is intact and is the same record the report names.
import { command, doc, para, heading } from "./lib.mjs";
import { readFileSync, copyFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
export const persona = "Student sharing a project with an instructor; the instructor checks the record";

export default async function run(s) {
  const a = await s.computer("student");
  s.give(a, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(a, "Sleep essay for Dr. Hale");
  await s.importAndWait(a, ["okonkwo-2023-sleep.pdf"]);
  const view = await s.newPaper(a, pid, "Final essay");
  await s.savePaper(a, pid, view, doc(heading(1, "Sleep and exams"), para("Students who sleep less remember less.")), []);
  await a.call("export_document_dialog", { documentId: view.summary.id, format: "instructor" });
  // The export itself is in the record (document.exported), so the fingerprint is taken after it.
  const fp = (await a.query("record.verify", {})).fingerprint;
  const pdfName = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".pdf"));
  s.expect(!!pdfName, `the instructor report was saved as one PDF (${pdfName})`);
  const pdf = readFileSync(join(a.data, "exports", pdfName));
  s.expect(pdf.subarray(0, 5).toString() === "%PDF-", "it is a PDF");
  s.measure("instructor report size", pdf.length / 1024, "KB");
  await a.call("export_package_dialog", { projectId: pid, password: null });
  const pkg = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".folio"));
  s.expect(!!pkg, `the project file was saved (${pkg})`);

  // The instructor's computer.
  const h = await s.computer("instructor");
  copyFileSync(join(a.data, "exports", pkg), join(h.data, "fixtures", pkg));
  const page = await s.page(h);
  await h.call("import_package_dialog", {});
  const projects = await h.query("projects.list", {});
  if (!s.expect(projects.length === 1, "the instructor opened the student's project file as a project of his own")) return;
  // R4: he opens it for review, read-only.
  await h.execute(command("session.review_project", null, {}, { record_id: projects[0].id, expected_revision: null }));
  s.expect((await h.query("session.review", {})).review === true, "the project is open for review (read-only)");
  const v = await h.query("record.verify", {});
  s.expect(v.broken_at == null, "the record is intact on the instructor's computer");
  s.expect(v.fingerprint === fp, `the instructor's copy has the same record fingerprint as the student's (${fp.slice(0, 12)}…)`);
  s.expect(v.events >= 1, `the record has ${v.events} events`);
  const stmt = await h.query("provenance.ai_statement", {});
  s.expect(/no AI|not used|No assistant/i.test(stmt.markdown ?? JSON.stringify(stmt)), "the AI statement says no AI was used, from the record");
  // Nothing he does changes the student's record.
  const docs = await h.query("documents.list", {});
  const refused = await h.execute(command("document.save", projects[0].id, { body: doc(para("An instructor's edit.")), origins: [] }, { record_id: docs[0].id, expected_revision: docs[0].revision })).then(() => null, (e) => e.message);
  s.expect(/open for review/.test(refused ?? ""), `a change is refused in review mode (“${refused}”)`);
  const note = await h.execute(command("evidence.observe", projects[0].id, { text: "Instructor's note" })).then(() => null, (e) => e.message);
  s.expect(!!note, "his own notes are not added to the student's record");
  await page.reload();
  const banner = page.locator("[data-review]");
  s.expect(await banner.waitFor({ timeout: 10000 }).then(() => true, () => false), "the window says it is in review mode");
  const said = await banner.innerText().catch(() => "");
  s.expect(/read-only/.test(said) && /intact/.test(said), `with the record's check (“${said.replace(/\s+/g, " ").slice(0, 120)}”)`);
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
  const editable = await page.locator(".fo-prose").getAttribute("contenteditable", { timeout: 10000 }).catch(() => null);
  s.expect(editable === "false", "the paper cannot be typed into");
  await s.shot(page, "review-mode");
  const after = await h.query("record.verify", {});
  s.expect(after.fingerprint === fp && after.events === v.events, "after reviewing, the record is exactly as the student sent it");
}

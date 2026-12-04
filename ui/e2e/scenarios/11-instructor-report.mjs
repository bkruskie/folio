// Rosa shares her finished project with her instructor: she exports the instructor report (one
// PDF) and the project file. Her instructor, Dr. Hale, opens the project file for review on his own
// computer, without adding it to his projects, and checks that the record is intact and is the
// same record the report names. Halfway through, Rosa hands Dr. Hale a checkpoint (the record's
// fingerprint then); in review he checks the project still continues from it, and that the Word
// file she submitted is exactly one Folio exported (audit 2026-12, O3/O4).
import { command, doc, para, heading } from "./lib.mjs";
import { ribbon, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile } from "../ui.mjs";
import { readFileSync, copyFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
export const persona = "Student sharing a project with an instructor; the instructor checks the record";

export default async function run(s) {
  const a = await s.computer("student");
  s.give(a, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(a, "Sleep essay for Dr. Hale");
  await s.importAndWait(a, ["okonkwo-2023-sleep.pdf"]);
  const view = await s.newPaper(a, pid, "Final essay");
  const saved = await s.savePaper(a, pid, view, doc(heading(1, "Sleep and exams"), para("Students who sleep less remember less.")), []);
  // A checkpoint with the outline: the fingerprint of the record so far, handed to Dr. Hale.
  const before = await a.query("record.verify", {});
  const cp = await a.execute(command("record.checkpoint", pid, { note: "handed in with the outline" }));
  s.expect(cp.fingerprint === before.fingerprint && cp.events === before.events,
    `a checkpoint shows the record's fingerprint as it stood (${cp.fingerprint.slice(0, 12)}…, ${cp.events} events)`);
  await s.savePaper(a, pid, saved,
    doc(heading(1, "Sleep and exams"), para("Students who sleep less remember less."), para("The effect is largest before exams.")), []);
  await a.call("export_document_dialog", { documentId: view.summary.id, format: "docx" });
  await a.call("export_document_dialog", { documentId: view.summary.id, format: "instructor" });
  // The export itself is in the record (document.exported), so the fingerprint is taken after it.
  const fp = (await a.query("record.verify", {})).fingerprint;
  const pdfName = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".pdf"));
  s.expect(!!pdfName, `the instructor report was saved as one PDF (${pdfName})`);
  const pdf = readFileSync(join(a.data, "exports", pdfName));
  const docxName = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".docx"));
  s.expect(!!docxName, `the paper was exported as Word (${docxName}), the file she submits`);
  s.expect(pdf.subarray(0, 5).toString() === "%PDF-", "it is a PDF");
  s.measure("instructor report size", pdf.length / 1024, "KB");
  await a.call("export_package_dialog", { projectId: pid, password: null });
  const pkg = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".folio"));
  s.expect(!!pkg, `the project file was saved (${pkg})`);

  // The instructor's computer.
  const h = await s.computer("instructor");
  copyFileSync(join(a.data, "exports", pkg), join(h.data, "fixtures", pkg));
  const page = await s.page(h);
  // R4 (ADR-0054): he opens the file for review, read-only, without adding it to his projects.
  await h.call("review_package_dialog", {});
  const state = await h.query("session.review", {});
  s.expect(state.review === true && !!state.package, "the file is open for review (read-only), straight from the file");
  s.expect((await h.query("projects.list", {})).length === 0, "nothing was added to his own projects");
  const projects = [state.package];
  if (!s.expect(!!projects[0], "the reviewed project is named")) return;
  const v = await h.query("record.verify", {});
  s.expect(v.broken_at == null, "the record is intact on the instructor's computer");
  s.expect(v.fingerprint === fp, `the instructor's copy has the same record fingerprint as the student's (${fp.slice(0, 12)}…)`);
  s.expect(v.events >= 1, `the record has ${v.events} events`);
  // O3: the checkpoint she handed him is still in the record, unchanged up to that point.
  const anchor = await h.query("record.anchor", { fingerprint: cp.fingerprint });
  s.expect(anchor.found_at === cp.events, `the checkpoint is found at event ${anchor.found_at} of ${anchor.events}: the project continues from it`);
  const listed = await h.query("record.checkpoints", {});
  s.expect(listed.length === 1 && listed[0].still_in_record && listed[0].note === "handed in with the outline", "the record lists the checkpoint she made, still in the record");
  // O4: the Word file she submitted is exactly an export the record holds; an edited copy is not.
  copyFileSync(join(a.data, "exports", docxName), join(h.data, "fixtures", docxName));
  const checked = await h.call("check_submitted_file_dialog", { name: docxName });
  const m = checked.check?.matches ?? [];
  s.expect(m.length === 1 && m[0].paper === "Final essay" && m[0].format === "docx",
    `the submitted file matches its recorded export (${m.map((x) => `${x.paper}, ${x.format}`).join("; ") || "no match"})`);
  writeFileSync(join(h.data, "fixtures", "edited.docx"), Buffer.concat([readFileSync(join(a.data, "exports", docxName)), Buffer.from([0])]));
  const edited = await h.call("check_submitted_file_dialog", { name: "edited.docx" });
  s.expect(edited.ok && edited.check.matches.length === 0, "a file changed after exporting matches no export");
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
  // The record's check arrives a moment after the banner: wait for it rather than read too early.
  await page.waitForFunction(() => /intact|altered/.test(document.querySelector("[data-review]")?.textContent ?? ""), null, { timeout: 10000 }).catch(() => {});
  const said = await banner.innerText().catch(() => "");
  s.expect(/read-only/.test(said) && /intact/.test(said), `with the record's check (“${said.replace(/\s+/g, " ").slice(0, 120)}”)`);
  await toPaper(page);
  // Review mode gives the paper a caret and selection for keyboard users (to comment on words),
  // but refuses every change: typing must leave the text exactly as it was.
  // Review mode opens on the overview (ADR-0071); go to the paper first.
  const goPaper = page.getByRole("button", { name: "Go to the paper" });
  if (await goPaper.waitFor({ timeout: 10000 }).then(() => true, () => false)) await goPaper.click();
  const prose = page.locator(".fo-prose");
  await prose.waitFor({ timeout: 15000 });
  // Compare the words only: the live page labels ("Page 2") may appear as layout finishes.
  const words = async () => (await prose.innerText()).split("\n").filter((l) => !/^Page \d+$/.test(l.trim())).join("\n");
  const textBefore = await words();
  await prose.click();
  await page.keyboard.type("zzq typed in review ");
  await page.keyboard.press("Backspace");
  await page.keyboard.press("Enter");
  const textAfter = await words();
  s.expect(textBefore === textAfter && !textAfter.includes("zzq"), "the paper cannot be typed into");
  // In the window: the earlier fingerprint, the submitted-file check, the recorded checkpoints.
  await page.getByLabel(/Earlier fingerprint/).fill(cp.fingerprint);
  await page.getByRole("button", { name: "Compare", exact: true }).click();
  const found = await page.getByText(/Found at event/).first().innerText({ timeout: 10000 }).catch(() => "");
  s.expect(/everything up to it is the record you saw then/.test(found), `the banner finds the checkpoint (“${found}”)`);
  s.expect(await page.getByRole("button", { name: /Check a submitted file/ }).isVisible().catch(() => false), "the banner offers to check a submitted file");
  await page.getByRole("button", { name: /Checkpoints recorded in this project/ }).click();
  const dialog = page.getByRole("dialog", { name: /Checkpoints in this project/ });
  await dialog.getByText(/handed in with the outline/).waitFor({ timeout: 10000 }).catch(() => {});
  const dtext = await dialog.innerText({ timeout: 10000 }).catch(() => "");
  s.expect(/handed in with the outline/.test(dtext) && /no checkpoint can be made here/.test(dtext), "the checkpoints dialog lists hers and makes none in review");
  await s.shot(page, "review-checkpoints");
  await page.keyboard.press("Escape");
  await s.shot(page, "review-mode");
  const after = await h.query("record.verify", {});
  s.expect(after.fingerprint === fp && after.events === v.events, "after reviewing, the record is exactly as the student sent it");
  // Closing the review leaves nothing behind on his computer.
  await h.execute(command("session.close_project", null, {}));
  s.expect((await h.query("session.review", {})).review === false, "closing ends the review");
  s.expect((await h.query("projects.list", {})).length === 0, "and his projects are as they were");
  const left = readdirSync(join(h.data, "projects")).filter((n) => !n.startsWith("."));
  s.expect(left.length === 0, `Folio's copy of the file is gone (${left.join(", ") || "none left"})`);
}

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
  const fp = (await a.query("record.verify", {})).fingerprint;
  await a.call("export_document_dialog", { documentId: view.summary.id, format: "instructor" });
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
  await h.execute(command("project.open", null, {}, { record_id: projects[0].id, expected_revision: null }));
  const v = await h.query("record.verify", {});
  s.expect(v.broken_at == null, "the record is intact on the instructor's computer");
  s.expect(v.fingerprint === fp, `the instructor's copy has the same record fingerprint as the student's (${fp.slice(0, 12)}…)`);
  s.expect(v.events >= 1, `the record has ${v.events} events`);
  const stmt = await h.query("provenance.ai_statement", {});
  s.expect(/no AI|not used|No assistant/i.test(stmt.markdown ?? JSON.stringify(stmt)), "the AI statement says no AI was used, from the record");
  s.limitation("the instructor has no read-only 'review' mode: the student's project opens as an ordinary project he could change (his changes would be recorded as his, but the report does not separate them)");
}

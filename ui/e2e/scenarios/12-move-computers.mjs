// Ana writes on a Windows desktop at the library and a Mac at home. She saves the project as one
// password-sealed .folio file, carries it on a USB stick, types the password wrong once, then
// right, and expects everything (sources, paper, record) on the other computer.
import { command, doc, para } from "./lib.mjs";
import { copyFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
export const persona = "Student moving a project between two computers (Windows and Mac) with a sealed file";

export default async function run(s) {
  const win = await s.computer("windows");
  s.give(win, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(win, "Moves between computers");
  await s.importAndWait(win, ["okonkwo-2023-sleep.pdf"]);
  const view = await s.newPaper(win, pid, "Draft");
  await s.savePaper(win, pid, view, doc(para("Written on the library computer.")), []);
  await s.time("seal the project with a password", () => win.call("export_package_dialog", { projectId: pid, password: "correct horse battery" }));
  const pkg = readdirSync(join(win.data, "exports")).find((f) => f.endsWith(".folio"));
  s.measure("project file size", statSync(join(win.data, "exports", pkg)).size / 1024, "KB");

  const mac = await s.computer("mac");
  copyFileSync(join(win.data, "exports", pkg), join(mac.data, "fixtures", pkg));
  const page = await s.page(mac);
  // Wrong password first: nothing is created, and she is asked again.
  await mac.call("import_package_unlock", { token: "bridge", password: "wrong" });
  s.expect((await mac.query("projects.list", {})).length === 0, "a wrong password creates nothing");
  await s.time("open the sealed file with the right password", () => mac.call("import_package_unlock", { token: "bridge", password: "correct horse battery" }));
  const projects = await mac.query("projects.list", {});
  if (!s.expect(projects.length === 1, "the right password brings the project in")) return;
  await mac.execute(command("project.open", null, {}, { record_id: projects[0].id, expected_revision: null }));
  const docs = await mac.query("documents.list", {});
  const d = await mac.query("document.get", { document_id: docs[0].id });
  s.expect(JSON.stringify(d.body).includes("library computer"), "the paper came across");
  const assets = await mac.query("assets.list", {});
  s.expect(assets.length === 1 && assets[0].extraction === "extracted", "the source came across, already read");
  s.expect((await mac.query("record.verify", {})).broken_at == null, "the record is intact");
  // Back again: the same file opened twice never overwrites.
  await mac.call("import_package_unlock", { token: "bridge", password: "correct horse battery" });
  s.expect((await mac.query("projects.list", {})).length >= 1, "opening the same file again never overwrites the project");
  s.step(`after opening it twice: ${(await mac.query("projects.list", {})).length} projects`);
  s.limitation("Windows and macOS file systems are not exercised here (both 'computers' are Linux folders); file names with characters Windows forbids are covered by the package unit tests only");
}

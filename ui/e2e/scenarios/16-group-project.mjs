// Ana and Ben write a group report on two computers (two bridges, two data folders, two people
// with their own keys). Ana passes the project to Ben with a note; Ben sees who passed it, the
// key to compare, and what changed, continues, edits Ana's paragraph and passes it back; Ana
// sees Ben's change under his name and continues. A file changed after it was signed is refused;
// the record, the reports and the timeline show each person's contributions, counted, never
// estimated (ADR-0059).
import { copyFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { command, doc, para, UI } from "./lib.mjs";
import { ribbon, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile } from "../ui.mjs";
export const persona = "Two students handing one group project back and forth between their own computers";

const axe = readFileSync(join(UI, "node_modules", "axe-core", "axe.min.js"), "utf8");
async function audit(s, page, label) {
  await page.evaluate(axe);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } })).violations
    .map((x) => ({ id: x.id, impact: x.impact, n: x.nodes.length, where: x.nodes.slice(0, 2).map((n) => n.target.join(" ")) })));
  s.measure(`axe violations: ${label}`, v.reduce((a, x) => a + x.n, 0), "nodes");
  for (const x of v) s.problem(`${label}: ${x.id} (${x.impact}) on ${x.n} element(s), e.g. ${x.where.join(", ")}`);
}

async function name(b, who) {
  const me = await b.query("people.me");
  await b.execute(command("person.rename", null, { display_name: who }, { record_id: me.id, expected_revision: me.revision }));
  return (await b.query("people.me"));
}

async function paper(b) {
  const docs = await b.query("documents.list");
  return b.query("document.get", { document_id: docs[0].id });
}

/** Give `from`'s newest exported hand-off to `to` (as a USB stick would). */
function carry(from, to, file) {
  copyFileSync(join(from.data, "exports", `${file}.folio`), join(to.data, "fixtures", `${file}.folio`));
}

export default async function run(s) {
  const ana = await s.computer("ana");
  const ben = await s.computer("ben");
  const anaMe = await name(ana, "Ana Lima");
  const benMe = await name(ben, "Ben Okafor");
  s.expect(anaMe.fingerprint !== benMe.fingerprint, `each computer made its own key (${anaMe.fingerprint} / ${benMe.fingerprint})`);

  // Ana starts the report.
  const pid = await s.createProject(ana, "Group report on river health");
  const view = await s.newPaper(ana, pid, "Report");
  const intro = para("Ana opens the introduction: the river was sampled at dawn.");
  await s.savePaper(ana, pid, view, doc(intro));
  const anaPage = await s.page(ana);
  await ribbon(anaPage, "Review", /^Group: members/);
  await anaPage.getByRole("dialog").getByText("Ana Lima", { exact: true }).waitFor();
  await audit(s, anaPage, "group dialog");
  await s.shot(anaPage, "group-dialog");
  await anaPage.keyboard.press("Escape");

  // 1. Ana → Ben.
  const p1 = await s.time("sign and save the hand-off", () => ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "Ben Okafor", note: "Methods are yours; I left the intro rough.", fileName: "for-ben-1" }));
  if (!s.expect(p1.ok, `Ana passed it on (${p1.summary ?? p1.passed?.file_name})`)) return;
  s.expect((await ana.query("session.review")).review === true, "Ana's copy is read-only once passed on");
  carry(ana, ben, "for-ben-1");

  const benPage = await s.page(ben);
  await benPage.getByRole("button", { name: /Receive (a project )?from a group member/ }).click();
  const dlg = benPage.getByRole("dialog");
  await dlg.getByText("Signed by the sender's key", { exact: false }).waitFor();
  s.expect(await dlg.getByText(anaMe.fingerprint).count() > 0, "Ben sees Ana's key fingerprint to compare with her");
  s.expect(await dlg.getByText("the first time this computer sees it", { exact: false }).count() > 0, "a first contact says so");
  s.expect(await dlg.getByText("Methods are yours", { exact: false }).count() > 0, "Ana's note is shown");
  await audit(s, benPage, "receive dialog");
  await s.shot(benPage, "receive-first");
  await dlg.getByRole("button", { name: "Continue from it" }).click();
  await benPage.getByRole("status").getByText("You hold the project now", { exact: false }).waitFor();
  s.expect((await ben.query("projects.list")).some((p) => p.id === pid), "Ben has the project under the same identity");

  // Ben adds the methods and tightens Ana's paragraph, then passes it back.
  let d = await paper(ben);
  const body = d.body.content.map((b) => b.attrs.segmentId === intro.attrs.segmentId
    ? { ...b, content: [{ type: "text", text: "Ana opens the introduction: the river was sampled at dawn on 3 March." }] } : b);
  body.push(para("Ben's methods: twelve sites, three samples each."));
  await ben.execute(command("document.save", pid, { body: { type: "doc", content: body }, origins: [] }, { record_id: d.summary.id, expected_revision: d.summary.revision }));
  const p2 = await ben.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Methods done; I dated your intro.", fileName: "for-ana-1" });
  s.expect(p2.ok, "Ben passed it back to Ana, chosen from the members");
  carry(ben, ana, "for-ana-1");

  // 2. Ana sees what changed, per person and per passage, and continues.
  const seen = await anaPage.invoke("handoff_receive_dialog", {});
  const i = seen.inspection;
  if (!s.expect(seen.ok && i.continuity === "continues" && i.signature_verified, `Ana's copy is continued exactly (${seen.summary ?? i.explanation})`)) return;
  const benPart = i.by_person.find((p) => p.name === "Ben Okafor");
  s.expect(benPart && benPart.passages.length === 2, "the change list shows Ben's two passages under his name");
  const edited = i.passages.find((p) => p.segment_id === intro.attrs.segmentId);
  s.expect(edited && edited.before?.includes("at dawn.") && edited.now?.includes("3 March") && edited.changes.every((c) => c.name === "Ben Okafor"),
    "Ana's own paragraph shows her words, Ben's words now, and that Ben changed it");
  const back = anaPage.getByRole("dialog");
  await back.getByText("Passages of the paper").waitFor();
  s.expect(await back.getByText("Ben Okafor changed it", { exact: false }).count() > 0, "the window names who changed Ana's paragraph");
  await audit(s, anaPage, "receive dialog with changes");
  await s.shot(anaPage, "receive-back");
  await back.getByRole("button", { name: "Continue from it" }).click();
  await anaPage.getByRole("status").getByText("You hold the project now", { exact: false }).waitFor();
  s.expect((await ana.query("session.review")).review === false, "Ana works in it again");
  d = await paper(ana);
  s.expect(JSON.stringify(d.body).includes("twelve sites"), "Ben's methods are in Ana's paper");

  // 3. A file changed after it was signed is refused (one byte in the middle, as a careless copy).
  const p3 = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: benMe.id, toName: "Ben Okafor", note: "Round two.", fileName: "for-ben-2" });
  s.expect(p3.ok, "Ana passed it on again");
  const bytes = readFileSync(join(ana.data, "exports", "for-ben-2.folio"));
  bytes[Math.floor(bytes.length / 2)] ^= 0xff;
  writeFileSync(join(ben.data, "fixtures", "for-ben-2.folio"), bytes);
  const bad = await ben.call("handoff_receive_dialog");
  s.expect(!bad.ok, `a damaged hand-off is refused: ${bad.summary}`);
  carry(ana, ben, "for-ben-2");
  const good = await ben.call("handoff_receive_dialog");
  s.expect(good.ok && good.inspection.continuity === "continues" && !good.inspection.first_contact, "the real file continues Ben's copy; Ana's key is known now");
  await ben.call("handoff_decide", { token: good.inspection.token, separate: false });

  // Contributions under each name, counted from the record.
  const report = await ben.query("provenance.report");
  s.expect(report.markdown.includes("Contributions by person") && report.markdown.includes("Ana Lima") && report.markdown.includes("Ben Okafor"),
    "the provenance report lists contributions per person and the hand-offs");
  const tl = await ben.query("maps.timeline", { writing_limit: 200 });
  s.expect((tl.people ?? []).length === 2, "the contribution timeline can be filtered by person");
  s.expect((await ben.query("record.verify")).broken_at == null, "the record is intact on Ben's computer");
  s.limitation("Two people changing their copies at the same time are combined passage by passage with the student's choices (scenario 17, ADR-0060); real-time work is not built yet");
  s.limitation("The first time a person's key is seen it can only be trusted by comparing the fingerprint with them (shown in both windows)");
}

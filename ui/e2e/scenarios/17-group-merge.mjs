// Ana, Ben and Cam write a group report on three computers (ADR-0060). Ana passes one copy to both
// Ben and Cam; both change it. Cam's comes back first and Ana continues from it; Ben's has changed
// at the same time, so Folio offers to combine: the passage changed only by Ben is taken, the one
// only Cam changed is kept, and the passage both changed is shown side by side until Ana writes
// her own words. Both records are kept whole and the combination is signed. Ana then makes a new
// key (signed with the old one) and passes the project on; Ben's Folio follows the new key and his
// own copy, combined into hers, continues. Finally Ana records that Cam left; Cam's earlier work
// stays under her name.
import { copyFileSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { command, doc, para, UI } from "./lib.mjs";
import { ribbon, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile } from "../ui.mjs";
export const persona = "Three students whose copies of one group report changed at the same time, combined passage by passage";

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
  return b.query("people.me");
}

async function paper(b) {
  const docs = await b.query("documents.list");
  return b.query("document.get", { document_id: docs[0].id });
}

/** Save the paper with some passages' words changed and new ones added. */
async function change(b, pid, edits, added = []) {
  const d = await paper(b);
  const body = d.body.content.map((x) => edits[x.attrs.segmentId] ? { ...x, content: [{ type: "text", text: edits[x.attrs.segmentId] }] } : x);
  body.push(...added);
  await b.execute(command("document.save", pid, { body: { type: "doc", content: body }, origins: [] }, { record_id: d.summary.id, expected_revision: d.summary.revision }));
}

function carry(from, to, file) {
  copyFileSync(join(from.data, "exports", `${file}.folio`), join(to.data, "fixtures", `${file}.folio`));
}

async function receiveAndContinue(b, label) {
  const r = await b.call("handoff_receive_dialog");
  if (!r?.ok) return r;
  return b.call("handoff_decide", { token: r.inspection.token, separate: false }).then(() => r);
}

export default async function run(s) {
  const ana = await s.computer("ana");
  const ben = await s.computer("ben");
  const cam = await s.computer("cam");
  const anaMe = await name(ana, "Ana Lima");
  const benMe = await name(ben, "Ben Okafor");
  await name(cam, "Cam Reyes");

  const pid = await s.createProject(ana, "River health report");
  const view = await s.newPaper(ana, pid, "Report");
  const x = para("X: the river was sampled.");
  const y = para("Y: twelve sites.");
  const z = para("Z: results pending.");
  await s.savePaper(ana, pid, view, doc(x, y, z));
  const p0 = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "", note: "Ben: methods. Cam: sites.", fileName: "for-both" });
  if (!s.expect(p0.ok, "Ana passed one copy for both of them")) return;
  carry(ana, ben, "for-both");
  carry(ana, cam, "for-both");
  s.expect((await receiveAndContinue(ben))?.ok, "Ben continues from it");
  s.expect((await receiveAndContinue(cam))?.ok, "Cam continues from it");

  // Both change it at the same time.
  const b = para("B: Ben's methods paragraph.");
  await change(ben, pid, { [x.attrs.segmentId]: "X: the river was sampled at dawn (Ben).", [z.attrs.segmentId]: "Z: nitrate fell by a third (Ben)." }, [b]);
  const c = para("C: Cam's discussion paragraph.");
  await change(cam, pid, { [y.attrs.segmentId]: "Y: twelve sites, three samples each (Cam).", [z.attrs.segmentId]: "Z: phosphate rose (Cam)." }, [c]);
  s.expect((await cam.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Sites done.", fileName: "cam-back" })).ok, "Cam passed it back");
  carry(cam, ana, "cam-back");
  s.expect((await receiveAndContinue(ana))?.ok, "Ana continues from Cam's copy");
  s.expect((await ben.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Methods done.", fileName: "ben-back" })).ok, "Ben passed his back too");
  carry(ben, ana, "ben-back");

  // Ana's window: both copies changed, so Folio offers to combine them.
  const page = await s.page(ana);
  await page.getByRole("tab", { name: "Review", exact: true }).waitFor();
  const seen = await page.invoke("handoff_receive_dialog", {});
  if (!s.expect(seen.ok && seen.inspection.continuity === "concurrent" && seen.inspection.can_merge, `both copies changed and can be combined (${seen.summary ?? seen.inspection?.explanation})`)) return;
  const recv = page.getByRole("dialog");
  await recv.getByRole("button", { name: "Combine the copies…" }).click();
  const merge = page.getByRole("dialog", { name: "Combine Ben Okafor's copy with yours" });
  await merge.getByRole("status").waitFor();
  s.expect((await merge.getByRole("status").textContent()).includes("0 of 1"), "one decision is needed: the passage both changed");
  const combine = merge.getByRole("button", { name: "Combine the copies" });
  s.expect(await combine.isDisabled() || (await combine.getAttribute("aria-disabled")) === "true", "nothing can be combined before the choice");
  const conflict = merge.getByRole("group", { name: "Passage 1: changed in both copies" });
  s.expect(await conflict.getByText("Z: nitrate fell by a third (Ben).").count() > 0 && await conflict.getByText("Z: phosphate rose (Cam).").count() > 0,
    "the passage both changed is shown side by side, with who changed each");
  await merge.getByText(/passages? changed in one copy only/).click();
  s.expect(await merge.getByText(/Changed in Ben Okafor's copy only: taken from it/).count() > 0, "Ben's one-sided change is listed as taken");
  // Keyboard only: reach the choice, then type.
  await conflict.getByLabel("Write your own words").focus();
  await page.keyboard.press("Space");
  const words = conflict.getByLabel(/Your words for passage 1/);
  await words.fill("Z: nitrate fell by a third and phosphate rose (Ana, from both).");
  await audit(s, page, "combine view");
  await s.shot(page, "combine-view");
  await combine.click();
  await page.getByRole("status").getByText("Combined Ben Okafor's copy with yours", { exact: false }).waitFor();
  const t = JSON.stringify((await paper(ana)).body);
  s.expect(t.includes("at dawn (Ben)") && t.includes("three samples each (Cam)") && t.includes("Ana, from both") && t.includes("Ben's methods") && t.includes("Cam's discussion"),
    "the combined paper has Ben's and Cam's one-sided changes, both additions and Ana's own words");
  s.expect((await ana.query("record.verify")).broken_at == null, "Ana's record is intact after combining");
  s.expect((await ana.query("record.check")).agrees === true, "the project's data agrees with its record");
  const report = (await ana.query("provenance.report")).markdown;
  s.expect(report.includes("Combined copies") && report.includes("combined Ben Okafor's copy"), "the provenance report lists the combination");
  const people = await ana.query("people.contributions");
  const bens = people.find((p) => p.name === "Ben Okafor");
  s.expect(bens && bens.passages.includes(b.attrs.segmentId) && bens.passages.includes(x.attrs.segmentId), "Ben's passages still count under his name");
  s.expect(!people.find((p) => p.name === "Ana Lima").passages.includes(b.attrs.segmentId), "combining Ben's words is not counted as Ana's writing");

  // A new key, signed with the old one.
  await ribbon(page, "Review", /^Group: members/);
  const group = page.getByRole("dialog");
  await group.getByRole("button", { name: "Make a new key…" }).click();
  await group.getByRole("button", { name: "Make the new key" }).click();
  await page.getByRole("status").getByText("Your new key is", { exact: false }).waitFor();
  const newMe = await ana.query("people.me");
  s.expect(newMe.fingerprint !== anaMe.fingerprint, `Ana has a new key (${anaMe.fingerprint} → ${newMe.fingerprint})`);
  await group.getByText(/made a new key .* signed with the old one/).first().waitFor();
  await audit(s, page, "group dialog after a new key");
  await s.shot(page, "group-new-key");
  await page.keyboard.press("Escape");
  const p2 = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: benMe.id, toName: "Ben Okafor", note: "Combined, with my new key.", fileName: "combined" });
  s.expect(p2.ok, "Ana passed the combined project to Ben, signed with her new key");
  carry(ana, ben, "combined");
  const r2 = await ben.call("handoff_receive_dialog");
  s.expect(r2.ok && r2.inspection.continuity === "continues", `Ben's own copy, combined into Ana's, continues (${r2.summary ?? r2.inspection?.explanation})`);
  s.expect(r2.ok && r2.inspection.sender_fingerprint === newMe.fingerprint && r2.inspection.key_changes.some((k) => k.kind === "rotated" && k.signed_by_old_key),
    "Ben sees Ana's key change, signed with her old key");
  if (r2.ok) await ben.call("handoff_decide", { token: r2.inspection.token, separate: false });
  s.expect((await ben.query("record.verify")).broken_at == null, "Ben's record is intact");

  // Back to Ana; she records that Cam left. Cam's work stays hers.
  s.expect((await ben.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Back.", fileName: "to-ana" })).ok, "Ben passed it back");
  carry(ben, ana, "to-ana");
  const back = await page.invoke("handoff_receive_dialog", {});
  s.expect(back.ok && !back.inspection.first_contact, "Ana's Folio knows Ben's key");
  await page.getByRole("dialog").getByRole("button", { name: "Continue from it" }).click();
  await page.getByRole("status").getByText("You hold the project now", { exact: false }).waitFor();
  await ribbon(page, "Review", /^Group: members/);
  const g2 = page.getByRole("dialog");
  await g2.getByRole("button", { name: /Record that Cam Reyes left/ }).click();
  const form = g2.getByRole("form", { name: "Record that Cam Reyes left the project" });
  await form.getByLabel("Note (kept in the record)").fill("Cam moved to another class.");
  await audit(s, page, "record that a member left");
  await form.getByRole("button", { name: "Record it" }).click();
  await g2.getByText("Left", { exact: true }).waitFor();
  await s.shot(page, "member-left");
  const members = await ana.query("people.members");
  s.expect(members.find((m) => m.display_name === "Cam Reyes")?.departed?.how === "left", "Cam is recorded as having left");
  const after = await ana.query("people.contributions");
  s.expect(after.find((p) => p.name === "Cam Reyes")?.passages.includes(c.attrs.segmentId), "Cam's earlier passages stay under her name");
  s.limitation("Combining also takes in files, AI sessions, code runs, figures, concepts, highlights and notes (scenario 26, ADR-0079); a copy that changed settings, joined sources or Folio Capture is refused with a list and can be opened as a separate copy (covered by app/tests/group.rs)");
  s.limitation("A passage is a top-level block: a list or table changed in both copies is chosen whole; a passage with citations or notes is chosen, not rewritten");
}

// Ana, Ben and Cam's copies of one group project changed more than the paper (ADR-0079): both Ben
// and Cam imported the same river notes (under different names), Ben also a lake file and a
// highlight, each started an AI session, and both defined the same concept differently while Ben
// added another. Combining stores the river file once (Ben's highlight follows it onto the same
// words), brings Ben's lake file with its contents, keeps both AI sessions as recorded under their
// own people, and asks Ana to choose between the two definitions. The dialog counts each kind,
// says who made what was added and lists what stays as it is; the record lists each kind.
import { readFileSync, writeFileSync } from "node:fs";
import { copyFileSync } from "node:fs";
import { join } from "node:path";
import { command, doc, para, UI } from "./lib.mjs";
export const persona = "Three students whose copies changed files, AI sessions and concepts at the same time, combined kind by kind";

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

function carry(from, to, file) {
  copyFileSync(join(from.data, "exports", `${file}.folio`), join(to.data, "fixtures", `${file}.folio`));
}

async function receiveAndContinue(b) {
  const r = await b.call("handoff_receive_dialog");
  if (!r?.ok) return r;
  return b.call("handoff_decide", { token: r.inspection.token, separate: false }).then(() => r);
}

async function concept(b, id) {
  return (await b.query("learning.view")).concepts.find((c) => c.id === id);
}

const RIVER = "# River notes\n\nNitrate fell by a third after the storm.\n\nPhosphate rose at two sites.\n";

export default async function run(s) {
  const ana = await s.computer("ana");
  const ben = await s.computer("ben");
  const cam = await s.computer("cam");
  const anaMe = await name(ana, "Ana Lima");
  await name(ben, "Ben Okafor");
  await name(cam, "Cam Reyes");

  const pid = await s.createProject(ana, "Lake and river study");
  const view = await s.newPaper(ana, pid, "Report");
  await s.savePaper(ana, pid, view, doc(para("Shared start: what we measured.")));
  const added = await ana.execute(command("learning.concept.add", pid, { term: "eutrophication", definition: "Too many nutrients in water.", source_ids: [] }));
  const cpt = added.id;
  const p0 = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "", note: "Ben: river. Cam: lake.", fileName: "for-both" });
  if (!s.expect(p0.ok, "Ana passed one copy for both of them")) return;
  carry(ana, ben, "for-both");
  carry(ana, cam, "for-both");
  s.expect((await receiveAndContinue(ben))?.ok, "Ben continues from it");
  s.expect((await receiveAndContinue(cam))?.ok, "Cam continues from it");

  // Both import the same river notes, under different names; Ben also a lake file.
  writeFileSync(join(s.fixtures, "river.md"), RIVER);
  writeFileSync(join(s.fixtures, "lake.md"), "# Lake\n\nThe lake froze in January.\n");
  s.give(ben, "river.md", "river-ben.md");
  s.give(ben, "lake.md");
  s.give(cam, "river.md", "river-cam.md");
  const bi = await s.importAndWait(ben, ["river-ben.md", "lake.md"]);
  await s.importAndWait(cam, ["river-cam.md"]);
  const bensRiver = bi.assets.find((a) => a.name === "river-ben.md");
  const at = RIVER.indexOf("Nitrate");
  await ben.execute(command("highlight.add", pid, { asset_id: bensRiver.id, char_start: at, char_end: at + 7, colour: "gold" }));
  // Each starts an AI session (a local model is named; nothing is asked of it).
  for (const b of [ben, cam]) {
    const roles = await b.query("models.roles", {});
    await b.execute(command("settings.model_roles.set", null, { writing: { backend: "ollama", model: "qwen-local", port: 9 }, reasoning: null, vision: null, embeddings: null }, { record_id: "model_roles", expected_revision: roles.revision }));
    await b.execute(command("assistant.start", pid, { mode: "research" }));
  }
  // Both define the concept differently; Ben adds another.
  for (const [b, words] of [[ben, "Algae bloom from fertiliser runoff (Ben)."], [cam, "Nutrient overload in lakes (Cam)."]]) {
    const c = await concept(b, cpt);
    await b.execute(command("learning.concept.update", pid, { term: "eutrophication", definition: words, source_ids: [] }, { record_id: cpt, expected_revision: c.revision }));
  }
  await ben.execute(command("learning.concept.add", pid, { term: "hypoxia", definition: "Too little oxygen.", source_ids: [] }));

  s.expect((await cam.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Lake done.", fileName: "cam-back" })).ok, "Cam passed it back");
  carry(cam, ana, "cam-back");
  s.expect((await receiveAndContinue(ana))?.ok, "Ana continues from Cam's copy");
  s.expect((await ben.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "River done.", fileName: "ben-back" })).ok, "Ben passed his back too");
  carry(ben, ana, "ben-back");

  const page = await s.page(ana);
  await page.getByRole("tab", { name: "Review", exact: true }).waitFor();
  const seen = await page.invoke("handoff_receive_dialog", {});
  if (!s.expect(seen.ok && seen.inspection.continuity === "concurrent" && seen.inspection.can_merge,
    `copies that changed files, AI sessions and concepts can be combined (${seen.summary ?? seen.inspection?.merge_refusal ?? seen.inspection?.explanation})`)) return;
  await page.getByRole("dialog").getByRole("button", { name: "Combine the copies…" }).click();
  const merge = page.getByRole("dialog", { name: "Combine Ben Okafor's copy with yours" });
  await merge.getByRole("status").waitFor();
  s.expect((await merge.getByRole("status").textContent()).includes("0 of 1"), "one decision is needed: the concept both defined");
  const table = merge.getByRole("table");
  const row = (k) => table.getByRole("row", { name: new RegExp(`^${k}`) });
  s.expect(await table.getByRole("columnheader", { name: "Kept as they are" }).count() === 1, "the counts show what is kept as it is");
  s.expect((await row("Files").textContent()).includes("1") && !(await row("Files").textContent()).includes("Ana Lima"), "a new file is counted, and never attributed to the student combining");
  s.expect((await row("AI sessions").textContent()).includes("Ben Okafor"), "Ben's AI session is counted under him");
  s.expect(await row("Highlights").count() === 1 && await row("Concepts").count() === 1, "highlights and concepts are counted");
  const kept = merge.getByRole("region", { name: /Stays as it is in your copy/ });
  s.expect(await kept.getByText(/river-ben\.md/).count() > 0, "the river file both imported is stored once, and the other name is shown");
  const choice = merge.getByRole("group", { name: /Concepts: “eutrophication”/ });
  s.expect(await choice.getByText(/\(Cam\)/).count() > 0 && await choice.getByText(/\(Ben\)/).count() > 0, "both definitions are shown");
  await audit(s, page, "combine view with other kinds");
  await s.shot(page, "combine-kinds");
  await choice.getByLabel(/Take Ben Okafor's/).focus();
  await page.keyboard.press("Space");
  await merge.getByRole("button", { name: "Combine the copies" }).click();
  await page.getByRole("status").getByText("Combined Ben Okafor's copy with yours", { exact: false }).waitFor();

  const assets = await ana.query("assets.list");
  s.expect(assets.filter((a) => a.name.startsWith("river")).length === 1, "one river file after combining");
  s.expect(assets.some((a) => a.name === "lake.md" && a.extraction === "extracted"), "Ben's lake file came with its contents");
  s.expect((await concept(ana, cpt))?.definition?.includes("(Ben)"), "Ana's choice: Ben's definition");
  s.expect((await ana.query("learning.view")).concepts.some((c) => c.term === "hypoxia"), "Ben's new concept is in");
  const sessions = await ana.query("ai.sessions");
  s.expect(sessions.length === 2, `both AI sessions are kept (${sessions.length})`);
  s.expect((await ana.query("record.verify")).broken_at == null, "Ana's record is intact after combining");
  s.expect((await ana.query("record.check")).agrees === true, "the project's data agrees with its record");
  const report = (await ana.query("provenance.report")).markdown;
  s.expect(report.includes("Taken in:") && report.includes("AI sessions 1 added (made by Ben Okafor)"), "the report lists each kind taken in, and who made it");
  s.expect((await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "Ben Okafor", note: "Combined.", fileName: "combined" })).ok, "Ana passed the combined project on");
  carry(ana, ben, "combined");
  const r2 = await ben.call("handoff_receive_dialog");
  s.expect(r2.ok && r2.inspection.continuity === "continues", `Ben's copy, combined into Ana's, continues (${r2.summary ?? r2.inspection?.explanation})`);
  s.limitation("Sources joined in the Source Manager, settings, Folio Capture and sources set aside are still refused with a reason; an AI session deleted in one copy and continued in the other is refused too (covered by app/tests/group.rs and the domain tests)");
}

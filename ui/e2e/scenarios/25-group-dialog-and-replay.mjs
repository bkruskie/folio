// Ana's laptop is stolen halfway through a solo paper her instructor follows (ADR-0069). Ana had
// added Dr Reyes as the project's instructor from Reyes's key card. On a new laptop Ana receives
// her paper and records that her old key is lost; Reyes opens a copy for review, compares the new
// fingerprint with Ana and signs a confirmation, which Ana pastes into the Group dialog's key
// history. A broken file Ana tries to receive is kept under Problems and fixes with a next step.
// Reyes cannot pass the project on. Both replay the paper version by version, with markers and a
// passage's story, from the keyboard. Axe on every screen.
import { copyFileSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { command, doc, para, UI } from "./lib.mjs";
export const persona = "A student who lost her laptop, and her instructor confirming her new key and replaying the paper";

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
function newest(dir) {
  return readdirSync(dir).filter((f) => f.endsWith(".folio")).sort().pop();
}
async function closeDialog(page) {
  const d = page.getByRole("dialog").last();
  await d.getByRole("button", { name: "Close", exact: true }).last().click();
  await page.getByRole("dialog").first().waitFor({ state: "hidden", timeout: 10000 }).catch(() => {});
}
async function groupLauncher(page) {
  await page.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name: "Review", exact: true }).click();
  await page.locator(".fo-ribbon").getByRole("button", { name: /Key history, problems and instructors/ }).first().click();
  await page.getByRole("dialog", { name: "Group: keys and problems" }).waitFor();
  return page.getByRole("dialog", { name: "Group: keys and problems" });
}

export default async function run(s) {
  const ana = await s.computer("ana");
  const reyes = await s.computer("reyes");
  const anaMe = await name(ana, "Ana Lima");
  const reyesMe = await name(reyes, "Dr Rosa Reyes");

  // Ana writes in three saves, with a source between them.
  const pid = await s.createProject(ana, "River nitrate essay");
  let view = await s.newPaper(ana, pid, "Essay");
  const intro = para("Rivers carry nitrate from farms.");
  view = await s.savePaper(ana, pid, view, doc(intro));
  await ana.execute(command("source.create", pid, { kind: "book", fields: { title: "Rivers of Europe", authors: [{ family: "Okafor", given: "N." }], issued: "2021", publisher: "Field Press" } }));
  const body = doc({ ...intro, content: [{ type: "text", text: "Rivers carry nitrate from farms, most of it in spring." }] }, para("Sampling at twelve sites shows the pattern."));
  view = await s.savePaper(ana, pid, view, body);

  // Reyes gives Ana a key card; Ana adds her as instructor.
  const card = (await reyes.query("people.key_card")).card;
  s.expect(card.startsWith("folio-key/1:"), "the instructor's Folio shows a key card to give the owner");
  await ana.call("group_act", { action: "add_instructor", args: { card } });
  const ms = await ana.query("people.members");
  s.expect(ms.some((m) => m.role === "instructor" && m.fingerprint === reyesMe.fingerprint), "Dr Reyes is a member of kind instructor, with her own key");

  const anaPage = await s.page(ana);
  let dlg = await groupLauncher(anaPage);
  await dlg.getByText(/Added as instructor with key/).first().waitFor();
  s.expect(await dlg.getByText(/Recorded by Ana Lima/).count() > 0, "key history says who recorded each key");
  await audit(s, anaPage, "group dialog: key history");
  await s.shot(anaPage, "key-history");
  await dlg.getByRole("tab", { name: "Instructor" }).click();
  await dlg.getByText("Dr Rosa Reyes", { exact: true }).waitFor();
  await audit(s, anaPage, "group dialog: instructor");
  await s.shot(anaPage, "instructor");
  await closeDialog(anaPage);

  // The laptop is stolen. Ana passes the project to herself on the new laptop (as she did before
  // the theft, to a USB stick).
  const p1 = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "Ana on her new laptop", note: "Backup before travelling.", fileName: "ana-backup" });
  s.expect(p1.ok, "Ana kept a signed copy");
  const ana2 = await s.computer("ana2");
  await name(ana2, "Ana Lima");
  copyFileSync(join(ana.data, "exports", "ana-backup.folio"), join(ana2.data, "fixtures", "ana-backup.folio"));
  const got = await ana2.call("handoff_receive_dialog");
  if (!s.expect(got.ok && got.inspection.can_continue, `the new laptop takes the copy (${got.summary ?? got.inspection?.explanation})`)) return;
  await ana2.call("handoff_decide", { token: got.inspection.token, separate: false });
  const r = await ana2.call("member_replace_key", { personId: anaMe.id });
  s.expect(!r.confirmed, "her new key is recorded as a claim, not confirmed");
  const opts = await ana2.query("group.lost_key_options", { member: anaMe.id });
  s.expect(opts.instructors.includes("Dr Rosa Reyes") && !opts.students.length, "the instructor is who can confirm it");
  let refused = null;
  try { await ana2.call("group_act", { action: "key_break", args: { member: anaMe.id, reason: "Laptop stolen" } }); } catch (e) { refused = e; }
  s.expect(refused, "a key break is refused while the instructor can confirm");

  // Reyes reviews a copy, compares the new fingerprint with Ana in person and signs.
  await ana2.call("export_package_dialog", { projectId: pid });
  const exported = newest(join(ana2.data, "exports"));
  copyFileSync(join(ana2.data, "exports", exported), join(reyes.data, "fixtures", "for-review.folio"));
  const reyesPage = await s.page(reyes);
  await reyesPage.invoke("review_package_dialog", {});
  await reyesPage.locator("[data-review]").waitFor();
  dlg = await groupLauncher(reyesPage);
  await dlg.getByText(/Key replaced without the old one/).first().waitFor();
  await dlg.getByRole("button", { name: "Sign a confirmation" }).click();
  const codeBox = dlg.getByLabel(/Confirmation for Ana Lima/);
  await codeBox.waitFor();
  const code = await codeBox.inputValue();
  s.expect(code.startsWith("folio-confirm/1."), "the instructor signed a confirmation as text, from review mode");
  await audit(s, reyesPage, "group dialog: signing a confirmation in review");
  await s.shot(reyesPage, "sign-confirmation");
  await closeDialog(reyesPage);

  // Ana pastes it.
  const ana2Page = await s.page(ana2);
  dlg = await groupLauncher(ana2Page);
  const paste = dlg.getByLabel("Paste the confirmation you were given");
  await paste.fill(code);
  await dlg.getByRole("button", { name: "Record it" }).click();
  await dlg.getByText(/confirmed by Dr Rosa Reyes/).first().waitFor();
  s.expect(await dlg.getByText(/Signed by the confirmer's key/).count() > 0, "the confirmation shows it was signed by the instructor's key");
  await audit(s, ana2Page, "group dialog: confirmed");
  await s.shot(ana2Page, "confirmed");
  await closeDialog(ana2Page);
  const people = await ana2.query("people.contributions");
  s.expect(people.some((p) => p.name === "Ana Lima") && people.every((p) => !p.name.includes("Reyes")), "the instructor is not counted as an author; Ana's work is under her name");

  // A damaged file is refused and kept with a next step.
  const bytes = readFileSync(join(ana.data, "exports", "ana-backup.folio"));
  bytes[Math.floor(bytes.length / 2)] ^= 0xff;
  writeFileSync(join(ana2.data, "fixtures", "zz-damaged.folio"), bytes);
  const bad = await ana2.call("handoff_receive_dialog");
  s.expect(!bad.ok, "the damaged file is refused");
  // The window shows the refusal in the receive dialog; close it.
  const shown = ana2Page.getByRole("dialog");
  await shown.first().waitFor({ timeout: 5000 }).catch(() => {});
  if (await shown.count()) { await s.shot(ana2Page, "refused-receive"); await closeDialog(ana2Page); }
  dlg = await groupLauncher(ana2Page);
  await dlg.getByRole("tab", { name: /Problems and fixes/ }).click();
  await dlg.getByText("zz-damaged.folio", { exact: false }).waitFor();
  s.expect(await dlg.getByRole("button", { name: "Choose the file again…" }).count() > 0, "the refusal offers a next step as a button");
  await audit(s, ana2Page, "group dialog: problems and fixes");
  await s.shot(ana2Page, "problems");
  await closeDialog(ana2Page);

  // Reyes cannot pass it on.
  const rp = await reyes.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "", fileName: "nope" }).catch((e) => ({ ok: false, summary: String(e) }));
  s.expect(!rp.ok, "an instructor cannot pass the project on");

  // Replay, in review (Reyes) and in the paper (Ana).
  await reyesPage.locator("[data-review]").getByRole("button", { name: "Replay" }).click();
  const rdlg = reyesPage.getByRole("dialog", { name: "Replay" });
  await rdlg.getByText(/^Version \d+ \(v\d+\)$/).waitFor();
  const play = rdlg.getByRole("button", { name: /^Play/ });
  await play.focus();
  await reyesPage.keyboard.press("Home");
  await rdlg.getByText("Version 1 (v1)").waitFor();
  await reyesPage.keyboard.press("ArrowRight");
  await rdlg.getByText("Version 2 (v2)").waitFor();
  s.expect(await rdlg.getByText(/Research: Rivers of Europe/).count() > 0, "the research marker sits after the version saved before it");
  await audit(s, reyesPage, "replay in review");
  await s.shot(reyesPage, "replay");
  await rdlg.getByRole("button", { name: /Changed after this version: Rivers carry nitrate/ }).click();
  await rdlg.getByText(/Written by Ana Lima/).waitFor();
  await audit(s, reyesPage, "passage story");
  await s.shot(reyesPage, "passage-story");
  // Reduced motion: the replay still steps (and nothing animates).
  const reduced = await s.page(ana2, { reducedMotion: "reduce" });
  await reduced.getByRole("tablist", { name: "Ribbon" }).getByRole("tab", { name: "Review", exact: true }).click();
  await reduced.locator(".fo-ribbon").getByRole("button", { name: /^Replay/ }).first().click();
  const rd = reduced.getByRole("dialog", { name: "Replay" });
  await rd.getByRole("button", { name: /^Play/ }).focus();
  await reduced.keyboard.press("Home");
  await reduced.keyboard.press("Space");
  await rd.getByText(/^Version [2-9]/).first().waitFor({ timeout: 10000 });
  s.step("ok: with reduced motion the replay steps forward when playing");
  s.expect((await ana2.query("record.verify")).broken_at == null, "Ana's record is intact");
  const d = await paper(ana2);
  s.expect(JSON.stringify(d.body).includes("twelve sites"), "the paper came through whole");
}

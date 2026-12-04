// Ana hands in her essay as a .folio file. Dr Rivera reviews it read-only and gives feedback:
// highlights a passage as "Needs a source", writes a comment in the margin, drafts a rubric from
// the assignment's instructions and chooses levels, keeps a question, spot-checks a citation, and
// saves a signed .folio-feedback file and a feedback PDF. Nothing in the reviewed project changes.
// Ana opens the feedback: Folio checks it, puts the comments in the margin under Dr Rivera's name,
// shows the rubric and the question, and records the import; she replies and resolves (ADR-0070).
import { copyFileSync, mkdirSync, readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { command, doc, heading, para, UI } from "./lib.mjs";
import { ribbon } from "../ui.mjs";
export const persona = "An instructor who reviews a submission, gives signed feedback with a rubric, and the student who opens it";

const SHOTS = process.env.SHOTS || join(process.env.OUT || "/tmp/folio-scenarios", "shots-feedback");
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
async function shot(page, file) {
  mkdirSync(SHOTS, { recursive: true });
  await page.mouse.move(720, 860);
  await page.waitForTimeout(200);
  await page.screenshot({ path: join(SHOTS, file) });
}
/** Select the first `n` characters of the paper's paragraph number `i`. */
async function select(page, i, n) {
  await page.locator(".fo-prose p").nth(i).click({ position: { x: 4, y: 6 } });
  await page.keyboard.press("Home");
  for (let k = 0; k < n; k++) await page.keyboard.press("Shift+ArrowRight");
}

export default async function run(s) {
  const ana = await s.computer("ana");
  const prof = await s.computer("prof");
  await name(ana, "Ana Lima");
  const rivera = await name(prof, "Dr Rivera");

  // Ana's essay, with the assignment's instructions.
  const pid = await s.createProject(ana, "Energy essay");
  await ana.execute(command("assignment.set", pid, { details: { instructions: "Write a short essay on renewable energy.\n- State a clear thesis\n- Support claims with sources\n- End with a conclusion", research_question: "", discipline: "", citation_style: null, formatting: "" }, expected_revision: 0 }));
  const view = await s.newPaper(ana, pid, "Essay");
  const p1 = para("Renewable energy has become an essential part of the global conversation about sustainability.");
  const p2 = para("Solar power is now the cheapest source of new electricity in many countries.");
  const p3 = para("Renewables can replace fossil fuels within a generation if storage keeps improving.");
  await s.savePaper(ana, pid, view, doc(heading(1, "Introduction"), p1, p2, heading(1, "Conclusion"), p3));
  const handed = await ana.call("export_package_dialog", { projectId: pid, password: "" });
  void handed;
  const pkg = readdirSync(join(ana.data, "exports")).find((f) => f.endsWith(".folio"));
  if (!s.expect(!!pkg, "Ana saves her project as a .folio file to hand in")) return;
  copyFileSync(join(ana.data, "exports", pkg), join(prof.data, "fixtures", pkg));

  // Dr Rivera reviews it read-only.
  await prof.call("review_package_dialog");
  const before = await prof.query("record.verify");
  const page = await s.page(prof);
  await page.getByRole("region", { name: /Review mode/ }).waitFor({ timeout: 30000 });
  // Review opens on the overview (ADR-0071): give feedback from there, then go to the paper.
  const toPaper = page.getByRole("button", { name: "Go to the paper" });
  if (await toPaper.waitFor({ timeout: 15000 }).then(() => true, () => false)) {
    s.expect(await page.locator(".fo-overview").getByRole("button", { name: "Give feedback" }).count() === 1, "the overview offers Give feedback");
    await page.locator(".fo-overview").getByRole("button", { name: "Give feedback" }).click();
    await toPaper.click();
  } else await page.getByRole("button", { name: "Give feedback" }).first().click();
  await page.locator(".fo-prose p").first().waitFor({ timeout: 30000 });
  const panel = page.getByRole("region", { name: "Feedback" }).first();
  await panel.waitFor({ timeout: 10000 });
  s.expect(await panel.getByText(`Giving feedback as Dr Rivera · key ${rivera.fingerprint}`).count() === 1, "the panel names the instructor and their key");

  // A highlight with a meaning and a comment in the margin.
  const bar = page.getByRole("toolbar", { name: "Feedback on the selected words" });
  await select(page, 1, 11);
  await bar.getByRole("button", { name: "Needs a source" }).click();
  const margin = page.getByRole("region", { name: "Comments" });
  await margin.getByRole("button", { name: "Comment 1 by Dr Rivera" }).waitFor({ timeout: 10000 }).then(
    () => s.step("ok: the highlight is balloon 1 in the margin, under Dr Rivera's name"), () => s.problem("the highlight did not appear in the margin"));
  await select(page, 0, 16);
  await bar.getByRole("button", { name: "Comment" }).click();
  const draft = page.getByRole("group", { name: /New comment on/ });
  if (s.expect(await draft.waitFor({ timeout: 10000 }).then(() => true, () => false), "Comment opens a new balloon in the margin")) {
    await draft.getByRole("button", { name: "Suggestion" }).click();
    await draft.getByRole("textbox", { name: "New comment" }).fill("Good opening. Add one figure to show the scale.");
    await draft.getByRole("button", { name: "Comment", exact: true }).click();
    await margin.getByText("Good opening.", { exact: false }).waitFor({ timeout: 10000 });
    s.step("ok: the comment is in the margin");
  }
  s.expect(await margin.locator(".fo-cmt-src", { hasText: "Instructor feedback" }).nth(1).waitFor({ timeout: 5000 }).then(() => true, () => false), "both say they are instructor feedback");
  await audit(s, page, "feedback in the margin");
  await shot(page, "01-instructor-margin.png");

  // The rubric from the instructions; levels chosen.
  await panel.getByRole("tab", { name: /Rubric/ }).click();
  await panel.getByRole("button", { name: "From the instructions" }).click();
  const radios = panel.getByRole("radio", { name: /Good/ });
  await radios.first().waitFor({ timeout: 10000 });
  s.expect(await radios.count() === 3, `three criteria drafted from the instructions (${await radios.count()})`);
  await radios.nth(0).check();
  await panel.getByRole("radio", { name: /Excellent/ }).nth(1).check();
  await panel.getByRole("button", { name: "Save rubric" }).click();
  await panel.getByText("Levels chosen: 7 of 12 points", { exact: false }).waitFor({ timeout: 10000 }).then(
    () => s.step("ok: the rubric adds up the levels the instructor chose (7 of 12)"), () => s.problem("the rubric total was not shown"));
  await audit(s, page, "rubric");
  await shot(page, "02-rubric.png");

  // A question of the instructor's own (suggestions are offered when the record shows something).
  await panel.getByRole("tab", { name: /Questions/ }).click();
  await panel.getByRole("textbox", { name: "Your own question" }).fill("Which source supports the claim about solar costs?");
  await panel.getByRole("button", { name: "Add question" }).click();
  await panel.getByText("1 question you will send").waitFor({ timeout: 10000 });
  s.step("ok: the question is kept");
  await audit(s, page, "questions");
  await shot(page, "03-questions.png");

  // Send: the signed file and the PDF.
  await panel.getByRole("tab", { name: /Send/ }).click();
  await panel.getByRole("button", { name: "Save feedback file" }).click();
  await panel.getByText(/Saved feedback\.folio-feedback/).waitFor({ timeout: 15000 }).then(
    () => s.step("ok: the signed feedback file is saved"), () => s.problem("the feedback file was not saved"));
  await panel.getByRole("button", { name: "Save PDF" }).click();
  await panel.getByText("Saved feedback.pdf.").waitFor({ timeout: 30000 }).then(
    () => s.step("ok: the feedback PDF is saved"), () => s.problem("the feedback PDF was not saved"));
  const exportsP = join(prof.data, "exports");
  const pdfSize = statSync(join(exportsP, "feedback.pdf"), { throwIfNoEntry: false })?.size ?? 0;
  s.expect(pdfSize > 2000 && readFileSync(join(exportsP, "feedback.pdf")).subarray(0, 4).toString() === "%PDF", `the PDF is a PDF (${pdfSize} bytes)`);
  await audit(s, page, "send");
  await shot(page, "04-send.png");
  const after = await prof.query("record.verify");
  s.expect(after.events === before.events && after.fingerprint === before.fingerprint, "the reviewed project's record is exactly as handed in");

  // Ana opens the feedback.
  copyFileSync(join(exportsP, "feedback.folio-feedback"), join(ana.data, "fixtures", "feedback.folio-feedback"));
  const apage = await s.page(ana);
  await apage.locator(".fo-prose p").first().waitFor({ timeout: 30000 });
  await ribbon(apage, "Review", /^Open feedback/);
  const recv = apage.getByRole("region", { name: "Feedback from your instructor" });
  await recv.getByText("From Dr Rivera").first().waitFor({ timeout: 20000 }).then(
    () => s.step("ok: the feedback is checked and opened"), () => s.problem("the feedback did not open"));
  const state = (await recv.locator(".fo-fb-state").first().textContent()) ?? "";
  s.expect(/has not changed|changed since your instructor reviewed it/.test(state), `it says plainly whether the project changed since the review ("${state.trim()}")`);
  s.expect(await recv.getByText("Which source supports the claim about solar costs?").count() === 1, "the question is shown");
  s.expect(await recv.getByText(/Total: 7/).count() >= 1, "the rubric and its total are shown");
  const amargin = apage.getByRole("region", { name: "Comments" });
  await amargin.getByRole("button", { name: /by Dr Rivera/ }).first().waitFor({ timeout: 15000 }).then(
    () => s.step("ok: the instructor's comments are in Ana's margin under Dr Rivera's name"), () => s.problem("the instructor's comments are not in the margin"));
  await audit(s, apage, "student's feedback");
  await shot(apage, "05-student-margin.png");

  // Ana replies and resolves.
  const item = amargin.getByRole("listitem").filter({ hasText: "Good opening." });
  await item.getByRole("button", { name: "Reply" }).click();
  await item.getByRole("textbox", { name: "Reply" }).fill("Added the IEA figure.");
  await item.locator("form").getByRole("button", { name: "Reply" }).click();
  await item.getByText("Added the IEA figure.").waitFor({ timeout: 10000 });
  await item.getByRole("button", { name: "Resolve" }).click();
  await apage.waitForFunction(() => document.querySelectorAll(".fo-margin-item").length === 1, null, { timeout: 10000 }).then(
    () => s.step("ok: Ana replies and resolves"), () => s.problem("the resolved comment stayed in the margin"));
  await shot(apage, "06-student-resolved.png");

  const tl = await ana.query("provenance.timeline", { after: 0, limit: 2000 });
  const types = tl.entries.map((e) => e.entry);
  const imp = types.find((e) => e.event_type === "feedback.imported");
  s.expect(!!imp && JSON.stringify(imp).includes(rivera.fingerprint), "the import is recorded with the instructor's key fingerprint");
  s.expect(types.some((e) => e.event_type === "comment.replied") && types.some((e) => e.event_type === "comment.resolved"), "the reply and the resolve are recorded");
  s.expect((await ana.query("record.verify")).broken_at == null, "Ana's record is intact");
}

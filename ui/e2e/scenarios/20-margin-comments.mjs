// Ana writes a short paper and passes it to Ben, a group member, for feedback. Ben selects words
// and presses Ctrl+Alt+M: the new comment opens in the margin, he marks it a suggestion; he adds
// a question that mentions Ana and passes the project back. Ana sees Ben's comments as numbered
// balloons in the margin beside their words, under his name, coloured by author (then by kind),
// walks them with Review › Next, replies, resolves one, and exports a DOCX with real Word
// comments (and a PDF with balloons in the margin). Nothing of this changes the paper's text or
// its passage history (ADR-0066).
import { copyFileSync, mkdirSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { execFileSync } from "node:child_process";
import { command, doc, para, UI } from "./lib.mjs";
import { ribbon, ribbonMenu, theme } from "../ui.mjs";
export const persona = "A student who gets feedback from a group member in the margin, replies, resolves and exports it";

const SHOTS = process.env.SHOTS || join(process.env.OUT || "/tmp/folio-scenarios", "shots-comments");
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
const paper = async (b) => b.query("document.get", { document_id: (await b.query("documents.list"))[0].id });
const carry = (from, to, file) => copyFileSync(join(from.data, "exports", `${file}.folio`), join(to.data, "fixtures", `${file}.folio`));
async function receive(b) {
  const r = await b.call("handoff_receive_dialog");
  if (!r.ok) throw new Error(r.summary);
  await b.call("handoff_decide", { token: r.inspection.token, separate: false });
}
/** The text parts of a DOCX (a ZIP), by name. */
function read_stored_names(file) {
  const out = execFileSync("python3", ["-I", "-c", "import zipfile,json,sys\nz=zipfile.ZipFile(sys.argv[1])\nprint(json.dumps({n: z.read(n).decode('utf8','replace') for n in z.namelist() if n.endswith('.xml')}))", file], { encoding: "utf8", maxBuffer: 64 << 20 });
  return JSON.parse(out);
}
async function shot(page, file) {
  mkdirSync(SHOTS, { recursive: true });
  await page.mouse.move(720, 860);
  await page.waitForTimeout(150);
  await page.screenshot({ path: join(SHOTS, file) });
}

export default async function run(s) {
  const ana = await s.computer("ana");
  const ben = await s.computer("ben");
  const anaMe = await name(ana, "Ana Lima");
  await name(ben, "Ben Okafor");

  // Ana's paper.
  const pid = await s.createProject(ana, "Renewable energy essay");
  const view = await s.newPaper(ana, pid, "Essay");
  const p1 = para("Renewable energy has become an essential part of the global conversation about sustainability. As the effects of climate change become more visible, many countries are looking for cleaner and more reliable sources of power.");
  const p2 = para("One major benefit of renewable energy is its ability to reduce dependence on fossil fuels. Fossil fuels are finite resources, and their use contributes significantly to pollution.");
  const p3 = para("Despite the many advantages, there are also challenges to consider. The initial cost of infrastructure can be high, and some renewable sources depend on the weather.");
  await s.savePaper(ana, pid, view, doc(p1, p2, p3));
  const before = await paper(ana);
  const historyBefore = (await ana.query("segment.history", { document_id: before.summary.id, segment_id: p1.attrs.segmentId })).versions.length;
  const passed = await ana.call("handoff_pass_dialog", { projectId: pid, toPerson: null, toName: "Ben Okafor", note: "Comments welcome.", fileName: "for-ben" });
  if (!s.expect(passed.ok, "Ana passes the essay to Ben")) return;
  carry(ana, ben, "for-ben");
  await receive(ben);

  // Ben comments in the window: select words, Ctrl+Alt+M, a suggestion.
  const benPage = await s.page(ben);
  await benPage.locator(".fo-prose p").first().waitFor({ timeout: 30000 });
  await benPage.locator(".fo-prose p").first().click({ position: { x: 4, y: 6 } });
  await benPage.keyboard.press("Home");
  for (let i = 0; i < 16; i++) await benPage.keyboard.press("Shift+ArrowRight");
  await benPage.keyboard.press("Control+Alt+m");
  const draft = benPage.getByRole("group", { name: /New comment on “Renewable energy”/ });
  if (s.expect(await draft.waitFor({ timeout: 10000 }).then(() => true, () => false), "Ctrl+Alt+M opens a new comment in the margin for the selected words")) {
    await draft.getByRole("button", { name: "Suggestion" }).click();
    await draft.getByRole("textbox", { name: "New comment" }).fill("Good opening! Consider adding a hook or a relevant statistic here.");
    await draft.getByRole("button", { name: "Comment", exact: true }).click();
    await benPage.getByRole("button", { name: "Comment 1 by Ben Okafor" }).waitFor({ timeout: 10000 });
    s.step("ok: Ben's comment is balloon 1 in the margin, under his name");
  }
  // A question that mentions Ana, and a must-fix (through the core, as the window sends them).
  let d = await paper(ben);
  const add = (seg, start, end, text, kind, mentions = []) => ben.execute(command("comment.add", pid,
    { document_id: d.summary.id, revision: d.summary.revision, segment_id: seg, start, end, text, kind, mentions }));
  await add(p3.attrs.segmentId, 29, 66, "@Ana Lima could you suggest possible solutions here?", "question", [anaMe.id]);
  await add(p2.attrs.segmentId, 0, 39, "Cite a source for this benefit.", "must_fix");
  await audit(s, benPage, "margin comments (Ben)");
  const back = await ben.call("handoff_pass_dialog", { projectId: pid, toPerson: anaMe.id, toName: "Ana Lima", note: "Three comments for you.", fileName: "for-ana" });
  s.expect(back.ok, "Ben passes it back with his comments");
  carry(ben, ana, "for-ana");
  await receive(ana);

  // Ana sees Ben's comments in the margin.
  const page = await s.page(ana);
  await page.locator(".fo-prose p").first().waitFor({ timeout: 30000 });
  const margin = page.getByRole("region", { name: "Comments" });
  await margin.waitFor({ timeout: 15000 });
  const items = margin.getByRole("listitem");
  s.expect(await items.count() === 3, `three balloons in the margin (${await items.count()})`);
  s.expect(await margin.getByRole("button", { name: "Comment 1 by Ben Okafor" }).count() === 1, "numbered and named: Comment 1 by Ben Okafor");
  s.expect(await margin.getByText("From a group member").count() >= 1, "they say they come from a group member");
  s.expect(await margin.getByText("Suggestion").count() === 1 && await margin.getByText("Question").count() === 1 && await margin.getByText("Must fix").count() === 1,
    "each shows its kind in words with an icon");
  s.expect(await margin.getByText("Ana Lima", { exact: false }).count() >= 1, "the mention of Ana is shown");
  const geo = await page.evaluate(() => {
    const sheet = document.querySelector(".fo-sheet-doc").getBoundingClientRect();
    const boxes = [...document.querySelectorAll(".fo-margin-item")].map((li) => li.getBoundingClientRect());
    const overlap = boxes.some((a, i) => boxes.some((b, j) => i < j && a.top < b.bottom - 1 && b.top < a.bottom - 1));
    return { right: sheet.right, left: Math.min(...boxes.map((b) => b.left)), overlap, scroll: document.documentElement.scrollWidth > window.innerWidth };
  });
  s.expect(geo.left > geo.right && !geo.overlap, `the balloons are right of the page and do not overlap (${JSON.stringify(geo)})`);
  s.expect(!geo.scroll, "the window does not scroll sideways: the canvas makes room");
  const label = await page.locator(".fo-prose .fo-sr-only").first().textContent();
  s.expect(/comment 1 by Ben Okafor/.test(label ?? ""), `a screen reader hears "${label?.trim()}" at the end of the highlight`);
  await audit(s, page, "margin comments (Ana)");
  // The paper's text (after the APA title page) with its margin.
  await page.locator(".fo-sheet-doc").evaluate((el) => el.scrollIntoView({ block: "start" }));
  await shot(page, "margin-light-by-author.png");

  // Review › Next walks the comments; Esc returns to the text.
  await ribbon(page, "Review", /^Next comment/);
  const focused = await page.evaluate(() => document.activeElement?.getAttribute("aria-label") ?? "");
  s.expect(/Comment 1 by Ben Okafor/.test(focused), `Next goes to the first comment's balloon (${focused})`);
  await page.keyboard.press("Escape");
  const esc = await page.evaluate(() => ({ inPaper: !!document.activeElement?.closest(".fo-prose"), what: `${document.activeElement?.tagName}.${document.activeElement?.className}` }));
  s.expect(esc.inPaper, `Esc returns to the commented words in the paper (${esc.what})`);
  await ribbon(page, "Review", /^Next comment/);
  await ribbon(page, "Review", /^Next comment/);

  // Ana replies to Ben's suggestion and resolves the question.
  const first = items.nth(0);
  await first.getByRole("button", { name: "Reply" }).click();
  await first.getByRole("textbox", { name: "Reply" }).fill("Added the IEA figure from the 2025 report.");
  await first.locator("form").getByRole("button", { name: "Reply" }).click();
  await first.getByText("Added the IEA figure", { exact: false }).waitFor({ timeout: 10000 });
  s.step("ok: Ana's reply is in the thread");
  // She corrects her reply (ADR-0073): marked edited, the first words kept under Earlier words.
  await first.getByRole("button", { name: "Edit your reply" }).click();
  await first.getByRole("textbox", { name: "Your reply" }).fill("Added the IEA figure from the 2024 report.");
  await first.getByRole("button", { name: "Save" }).click();
  await first.getByText("2024 report", { exact: false }).waitFor({ timeout: 10000 }).then(
    () => s.step("ok: Ana edits her own reply"), () => s.problem("the reply edit did not show"));
  s.expect(await first.getByText(/Earlier words/).count() > 0, "the reply shows Earlier words");
  await shot(page, "thread.png");
  const q = margin.getByRole("listitem").filter({ hasText: "possible solutions" });
  await q.getByRole("button", { name: "Resolve" }).click();
  await page.waitForFunction(() => document.querySelectorAll(".fo-margin-item").length === 2, null, { timeout: 10000 }).then(
    () => s.step("ok: the resolved comment leaves the margin"), () => s.problem("the resolved comment stayed in the margin"));

  // Colour by kind; then the dark theme.
  await ribbonMenu(page, "Review", /^Show comments/, "Colour by kind");
  await page.waitForTimeout(300);
  await shot(page, "margin-light-by-kind.png");
  await theme(page, "dark");
  await page.waitForTimeout(400);
  await shot(page, "margin-dark-by-kind.png");
  await audit(s, page, "margin comments, dark");
  await ribbonMenu(page, "Review", /^Show comments/, "Colour by author");
  await page.waitForTimeout(300);
  await shot(page, "margin-dark-by-author.png");
  await theme(page, "light");

  // The record: every action recorded with the person; the paper and its history untouched.
  const tl = await ana.query("provenance.timeline", { after: 0, limit: 2000 });
  const byType = (k) => tl.entries.map((e) => e.entry).filter((e) => e.event_type === k);
  s.expect(["comment.added", "comment.replied", "comment.resolved"].every((k) => byType(k).length), "adding, replying and resolving are in the record");
  s.expect(byType("comment.added").every((e) => e.actor.person && e.actor.person !== anaMe.id), "Ben's comments are recorded as Ben's");
  s.expect(byType("comment.replied").every((e) => e.actor.person === anaMe.id), "Ana's reply is recorded as hers");
  s.expect(byType("comment.reply_edited").length === 1 && byType("comment.reply_edited").every((e) => e.actor.person === anaMe.id), "Ana's reply edit is recorded as hers");
  const after = await paper(ana);
  s.expect(JSON.stringify(after.body) === JSON.stringify(before.body), "the paper's text is exactly as before");
  const historyAfter = (await ana.query("segment.history", { document_id: after.summary.id, segment_id: p1.attrs.segmentId })).versions.length;
  s.expect(historyAfter === historyBefore, `the passage history is unchanged (${historyBefore} → ${historyAfter})`);
  s.expect((await ana.query("record.verify")).broken_at == null, "the record is intact");

  // Export: DOCX with Word comments, PDF with balloons in the margin; a clean DOCX without.
  await page.invoke("export_document_dialog", { documentId: after.summary.id, format: "docx", comments: "author" });
  const exports = join(ana.data, "exports");
  const docx = readdirSync(exports).find((f) => f.endsWith(".docx"));
  if (s.expect(!!docx, "the DOCX with comments is written")) {
    const parts = read_stored_names(join(exports, docx));
    const comments = parts["word/comments.xml"] ?? "";
    s.expect(comments.includes("w:author=\"Ben Okafor\"") && comments.includes("w:author=\"Ana Lima\""), "comments.xml names Ben and Ana (the reply)");
    s.expect(comments.includes("Suggestion: ") && comments.includes("Must fix: "), "each comment carries its kind");
    s.expect((parts["word/commentsExtended.xml"] ?? "").includes("paraIdParent"), "Ana's reply is threaded under Ben's comment");
    s.expect((parts["word/commentsExtended.xml"] ?? "").includes("w15:done=\"1\""), "the resolved comment is marked done");
    s.expect((parts["word/document.xml"] ?? "").includes("commentRangeStart"), "the comments are anchored on their words");
    try {
      const out = execFileSync("python3", ["-c", "import docx,sys\nd=docx.Document(sys.argv[1])\nprint(len(list(d.comments)))", join(exports, docx)], { encoding: "utf8" }).trim();
      s.expect(out === "4", `python-docx reads ${out} Word comments (three and a reply)`);
    } catch { s.limitation("python-docx is not installed here; the DOCX was checked part by part"); }
  }
  await page.invoke("export_document_dialog", { documentId: after.summary.id, format: "pdf", comments: "author" });
  const pdf = readdirSync(exports).find((f) => f.endsWith(".pdf"));
  if (s.expect(!!pdf, "the PDF with comments in the margin is written")) {
    try {
      execFileSync("pdftoppm", ["-r", "80", "-png", "-f", "2", "-l", "2", join(exports, pdf), join(SHOTS, "pdf-with-comments")]);
      s.step("ok: the PDF's first page of text is drawn for a look (pdf-with-comments-2.png)");
    } catch { s.limitation("pdftoppm is not installed here"); }
  }
  s.limitation("Replies cannot be edited or withdrawn yet; a comment can (ADR-0066)");
}

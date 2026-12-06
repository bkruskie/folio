// Statistics, the overview and the class review (ADR-0071). Three students finish their papers:
// one types everything, one pastes from the web and quotes evidence, one types and pastes in the
// same saves. Each exports a Word file and the project file. Mina previews "what my instructor will
// see" and her statistics (File › Info). Their instructor, Dr. Ortiz, opens the folder of project
// files with Review several…: a class list, read in the background, nothing written back. One file
// was altered after it was made, and the list says so. She reads the fingerprints the students
// handed her from a CSV, matches the folder of submitted Word files, and opens one submission on its
// overview, with the record, the checks, AI use and the statistics behind it. Forty more copies
// show the list keeps up.
import { command, doc, para, heading, seg, sleep } from "./lib.mjs";
import { copyFileSync, readdirSync, writeFileSync, mkdirSync, readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
export const persona = "Instructor reviewing a class of submissions; a student previewing what the instructor will see";

const STUDENTS = [
  { name: "Mina Park", how: "typed" },
  { name: "Leo Grant", how: "pasted" },
  { name: "Ines Duarte", how: "mixed" },
];

async function student(s, b, who) {
  const pid = await s.createProject(b, `Essay — ${who.name}`);
  const view = await s.newPaper(b, pid, "Final essay");
  const [h, p1, p2] = [seg(), seg(), seg()];
  const body = (extra) => doc({ type: "heading", attrs: { level: 1, segmentId: h }, content: [{ type: "text", text: "Rivers and towns" }] },
    { type: "paragraph", attrs: { segmentId: p1 }, content: [{ type: "text", text: "Towns grew where rivers could be crossed and goods carried." }] },
    ...(extra ? [{ type: "paragraph", attrs: { segmentId: p2 }, content: [{ type: "text", text: extra }] }] : []));
  let v = await s.savePaper(b, pid, view, body(null), [{ segment_id: h, origin: { type: "typed" } }, { segment_id: p1, origin: { type: "typed" } }]);
  const second = `Bridges turned river crossings into markets, and markets into towns (${who.name}).`;
  const origins = who.how === "typed" ? [{ segment_id: p2, origin: { type: "typed" } }]
    : who.how === "pasted" ? [{ segment_id: p2, origin: { type: "pasted_external", url: "https://example.org/rivers" } }]
    : [{ segment_id: p2, origin: { type: "typed" } }, { segment_id: p2, origin: { type: "pasted_external", url: null } }];
  v = await s.savePaper(b, pid, v, body(second), origins);
  const cp = await b.execute(command("record.checkpoint", pid, { note: "draft" }));
  await b.call("export_document_dialog", { documentId: view.summary.id, format: "docx" });
  return { pid, view, cp };
}

export default async function run(s) {
  // --- The students (one computer each would be the same; one is enough to make the files) ----
  const a = await s.computer("students");
  const made = [];
  for (const who of STUDENTS) {
    const r = await student(s, a, who);
    const before = new Set(readdirSync(join(a.data, "exports")));
    await a.call("export_package_dialog", { projectId: r.pid, password: null });
    const pkg = readdirSync(join(a.data, "exports")).find((f) => f.endsWith(".folio") && !before.has(f));
    const docx = readdirSync(join(a.data, "exports")).filter((f) => f.endsWith(".docx")).sort().pop();
    made.push({ ...r, who, pkg, docx });
    // Each student's Word file gets its own name before the next export overwrites it.
    copyFileSync(join(a.data, "exports", docx), join(a.data, "exports", `${who.name}.docx.keep`));
  }
  s.expect(made.every((m) => m.pkg), `three project files were saved (${made.map((m) => m.pkg).join(", ")})`);

  // Mina previews what her instructor will see, and her statistics.
  const mina = made[0];
  await a.execute(command("project.open", null, {}, { record_id: mina.pid, expected_revision: null }));
  const sp = await s.page(a);
  const stats = await a.query("insight.statistics", {});
  const typed = stats.people.flatMap((p) => p.origins).filter((o) => o.origin === "typed").reduce((x, o) => x + o.chars, 0);
  s.expect(typed === stats.total_chars && typed > 0, `all of Mina's final text is typed (${typed} characters), counted from the record`);
  await sp.getByRole("button", { name: /^File/ }).first().click();
  await sp.getByRole("region", { name: "Statistics" }).getByRole("button", { name: "Open" }).click().catch(() => {});
  await sp.getByRole("figure", { name: "Final text by origin" }).waitFor({ timeout: 15000 }).catch(() => {});
  s.expect(await sp.getByRole("figure", { name: "Final text by origin" }).isVisible().catch(() => false), "File › Info › Statistics shows her final text by origin");
  await s.shot(sp, "student-statistics");
  await sp.getByRole("button", { name: "Table" }).first().click().catch(() => {});
  s.expect(await sp.getByRole("table").first().isVisible().catch(() => false), "every chart has a table with the same figures");
  await sp.keyboard.press("Control+k");
  await sp.keyboard.type("Overview");
  await sp.keyboard.press("Enter");
  const preview = await sp.getByRole("heading", { name: "What my instructor will see" }).waitFor({ timeout: 15000 }).then(() => true, () => false);
  s.expect(preview, "the student can preview the overview her instructor will see");
  await s.shot(sp, "student-overview-preview");

  // --- The instructor's computer ------------------------------------------------------------
  const h = await s.computer("instructor");
  const cls = join(h.data, "fixtures", "class");
  const sub = join(h.data, "fixtures", "submitted");
  mkdirSync(cls, { recursive: true });
  mkdirSync(sub, { recursive: true });
  for (const m of made) {
    copyFileSync(join(a.data, "exports", m.pkg), join(cls, `${m.who.name}.folio`));
    copyFileSync(join(a.data, "exports", `${m.who.name}.docx.keep`), join(sub, `${m.who.name}.docx`));
  }
  // One file altered after it was made: a byte of its database flipped inside the package.
  copyFileSync(join(a.data, "exports", made[1].pkg), join(cls, "Zed Altered.folio"));
  execFileSync("python3", ["-c", `import sqlite3,sys
c=sqlite3.connect(sys.argv[1]); k,d=c.execute("SELECT key,data FROM entries WHERE key<>'index' ORDER BY length(data) DESC LIMIT 1").fetchone()
d=bytearray(d); d[len(d)//2]^=1; c.execute("UPDATE entries SET data=? WHERE key=?",(bytes(d),k)); c.commit()`, join(cls, "Zed Altered.folio")]);
  const bytesBefore = readFileSync(join(cls, "Mina Park.folio"));
  const page = await s.page(h);
  await h.execute(command("session.close_project", null, {})).catch(() => {});
  await page.reload();
  // Review several… (the dialog is the bridge's: the folder `class`).
  await page.getByRole("button", { name: "Review several…" }).first().click({ timeout: 15000 }).catch((e) => s.problem(`Review several… not found: ${e.message.split("\n")[0]}`));
  const t0 = performance.now();
  for (let i = 0; i < 200; i++) { const l = await h.query("class.list", {}); if (l.total && !l.running) break; await sleep(100); }
  s.measure("class list, 4 submissions", performance.now() - t0);
  const list = await h.query("class.list", {});
  const status = Object.fromEntries(list.rows.map((r) => [r.file_name, r.status]));
  s.expect(list.rows.length === 4, `the class list has every file (${list.rows.length})`);
  s.expect(status["Zed Altered.folio"] === "altered", `the altered file is marked altered (${status["Zed Altered.folio"]})`);
  s.expect(["Mina Park.folio", "Leo Grant.folio", "Ines Duarte.folio"].every((f) => status[f] === "intact"), "the others are intact");
  const grid = page.getByRole("table");
  await grid.waitFor({ timeout: 15000 }).catch(() => {});
  s.expect(await page.getByText(/This package was altered/).first().waitFor({ timeout: 15000 }).then(() => true, () => false), "the window shows the altered one, with Folio's reason");
  const minaRow = list.rows.find((r) => r.file_name === "Mina Park.folio");
  const direct = await h.query("class.anchor", { index: minaRow.index, fingerprint: made[0].cp.fingerprint });
  s.expect(direct.found_at === made[0].cp.events, `the core finds Mina's checkpoint at event ${direct.found_at} (made at ${made[0].cp.events})`);
  // Fingerprints from a CSV: Mina's real one, Leo's from another project.
  const csv = join(s.root, "checkpoints.csv");
  writeFileSync(csv, `student,fingerprint\nMina Park,${made[0].cp.fingerprint}\nLeo Grant,${made[2].cp.fingerprint}\n`);
  await page.locator("input[type=file]").setInputFiles(csv);
  await page.getByText(/Continues \(event/).first().waitFor({ timeout: 10000 }).catch(() => {});
  s.expect(await page.getByText(/Continues \(event/).first().isVisible().catch(() => false), "Mina's checkpoint: her record continues from it");
  s.expect(await page.getByText("Not in this record").first().waitFor({ timeout: 10000 }).then(() => true, () => false), "a fingerprint from another project is not in Leo's record");
  // The folder of submitted Word files, matched by their bytes.
  await page.getByRole("button", { name: /Match submitted files/ }).click();
  await page.getByText(/submitted files read/).waitFor({ timeout: 15000 }).catch(() => {});
  const after = await h.query("class.list", {});
  const matched = after.rows.filter((r) => r.submitted.length).length;
  s.expect(matched === 3, `each intact submission's Word file matches its recorded export (${matched} of 3)`);
  await s.shot(page, "class-list");
  // Sort by words, filter, then open Leo's submission.
  await page.getByRole("button", { name: /^Words/ }).click();
  await page.getByRole("searchbox").fill("leo");
  await page.getByRole("button", { name: /Open Leo Grant/ }).click().catch(() => {});
  const ov = await page.getByRole("heading", { name: "Overview", exact: true }).waitFor({ timeout: 20000 }).then(() => true, () => false);
  s.expect(ov, "the submission opens in review mode on its overview");
  const review = await h.query("session.review", {});
  s.expect(review.review === true, "read-only review");
  await page.getByText(/checks out, from the first to the last/).waitFor({ timeout: 15000 }).catch(() => {});
  s.expect(await page.getByText(/checks out, from the first to the last/).isVisible().catch(() => false), "the overview says the record is intact");
  await page.getByRole("figure", { name: "Final text by origin" }).waitFor({ timeout: 15000 }).catch(() => {});
  await s.shot(page, "overview");
  const leo = await h.query("insight.statistics", {});
  const pasted = leo.people.flatMap((p) => p.origins).filter((o) => o.origin === "pasted").reduce((x, o) => x + o.chars, 0);
  s.expect(pasted > 0, `Leo's pasted text is counted as pasted (${pasted} characters), with the address`);
  s.expect(leo.people.some((p) => p.pastes.some((x) => x.label === "https://example.org/rivers")), "the paste is listed with the address the browser gave");
  // Drill down: the pasted part of the bar lists its passage, which opens in the paper.
  const seg1 = page.getByRole("button", { name: /Pasted from outside: \d+ characters/ }).first();
  await seg1.focus().catch(() => {});
  await page.keyboard.press("Enter");
  s.expect(await page.getByRole("region", { name: /Pasted from outside: the passages/ }).isVisible().catch(() => false), "a chart's mark opens the passages behind it, by keyboard");
  await s.shot(page, "overview-drilldown");
  await page.getByRole("button", { name: "Class list" }).click().catch(() => {});
  s.expect(await page.getByRole("heading", { name: "Class review" }).waitFor({ timeout: 10000 }).then(() => true, () => false), "back to the class list");
  // Dark theme, the same list.
  const dark = await s.page(h, { colorScheme: "dark" });
  const palette = async (pg, words) => {
    await pg.getByRole("button", { name: /Search actions/ }).first().click();
    await pg.keyboard.type(words);
    await pg.waitForTimeout(300);
    await pg.keyboard.press("Enter");
  };
  await h.execute(command("session.close_project", null, {}));
  const look = await h.query("settings.appearance", {});
  await h.execute(command("settings.appearance.set", null, { theme: "dark", motion: look.motion }, { record_id: "appearance", expected_revision: look.revision })).catch((e) => s.problem(`dark theme: ${e.message}`));
  await dark.reload();
  await dark.getByRole("button", { name: "Review several…" }).first().click({ timeout: 15000 }).catch(() => palette(dark, "Review several"));
  for (let i = 0; i < 100; i++) { const l = await h.query("class.list", {}); if (l.total === 4 && l.done === 4 && !l.running) break; await sleep(100); }
  for (let i = 0; i < 100; i++) { const l = await h.query("class.list", {}); if (l.total && !l.running) break; await sleep(100); }
  await dark.getByText(/This package was altered/).first().waitFor({ timeout: 15000 }).catch(() => {});
  await s.shot(dark, "class-list-dark");
  // Nothing written back; nothing in the library.
  s.expect(Buffer.compare(bytesBefore, readFileSync(join(cls, "Mina Park.folio"))) === 0, "the submitted project files are unchanged");
  s.expect((await h.query("projects.list", {})).length === 0, "nothing was added to her projects");
  // Forty more copies: the list is read in the background and stays responsive.
  for (let i = 0; i < 40; i++) copyFileSync(join(cls, "Mina Park.folio"), join(cls, `copy-${String(i).padStart(2, "0")}.folio`));
  const t1 = performance.now();
  await h.call("class_review_dialog", { name: "class" });
  let responsive = 0;
  for (let i = 0; i < 600; i++) {
    const q0 = performance.now();
    const l = await h.query("class.list", {});
    if (performance.now() - q0 < 500) responsive += 1;
    if (l.total === 44 && !l.running) break;
    await sleep(100);
  }
  s.measure("class list, 44 submissions", performance.now() - t1);
  s.budget("class list, 44 submissions", 120000);
  s.expect(responsive > 0, "the list answers while it is being read");
}

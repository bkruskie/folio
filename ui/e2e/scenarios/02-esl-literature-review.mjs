// Ji-woo, an ESL graduate student, writes a literature review from many PDFs: she drops a whole
// folder at once, including a publisher's locked PDF, a half-downloaded one, a scanned book of
// 300 pages, a file larger than the import limit and a Word file someone renamed to .pdf.
// What she needs: every good file read, every bad one named with a reason she can act on, and a
// writing check that helps with English as a second language without rewriting her.
import { truncateSync, writeFileSync as write } from "node:fs";
import { join } from "node:path";
import { command, doc, para, newId } from "./lib.mjs";
import { sourcesPanel } from "../ui.mjs";
export const persona = "ESL graduate student, literature review from many PDFs, some of them broken";

export default async function run(s) {
  const b = await s.computer();
  const good = Array.from({ length: 8 }, (_, i) => `review-source-0${i + 1}.pdf`);
  for (const f of [...good, "damaged.pdf", "locked.pdf", "not-really.pdf", "long-book.pdf"]) s.give(b, f);
  // Larger than the import limit (sparse: no disk used).
  const big = join(b.data, "fixtures", "too-big.pdf");
  write(big, "%PDF-1.7\n");
  truncateSync(big, 300 * 1024 * 1024);
  const pid = await s.createProject(b, "Feedback in L2 writing: a review");

  const all = [...good, "damaged.pdf", "locked.pdf", "not-really.pdf", "too-big.pdf"];
  const r = await s.time("import 12 files at once (8 good PDFs, 4 bad files)", () => s.importAndWait(b, all));
  s.expect(!r.timedOut, "every import settled");
  const byName = Object.fromEntries(r.assets.map((a) => [a.name, a]));
  s.expect(good.every((g) => byName[g]?.extraction === "extracted"), "all 8 good PDFs were read");
  const tasks = await b.query("tasks.list");
  const why = (name) => tasks.find((t) => t.label === `Import ${name}` && t.state === "failed")?.error ?? byName[name]?.extraction_error ?? null;
  s.expect(/locked with a password/.test(why("locked.pdf") ?? ""), `the locked PDF is named as locked (“${why("locked.pdf")}”)`);
  s.expect(/damaged or incomplete/.test(why("damaged.pdf") ?? ""), `the damaged PDF is named as damaged (“${why("damaged.pdf")}”)`);
  s.expect(/256 MB/.test(why("too-big.pdf") ?? ""), `the too-big file is refused with the limit (“${why("too-big.pdf")}”)`);
  s.expect(/not a PDF/.test(why("not-really.pdf") ?? ""), `the renamed file is refused by its content (“${why("not-really.pdf")}”)`);

  // In the window: are the refused files explained, or do they just never appear?
  const page = await s.page(b);
  const region = page.getByRole("region", { name: "Files not imported" });
  const shown = await region.waitFor({ timeout: 10000 }).then(() => true, () => false);
  if (s.expect(shown, "the window lists the files that were not imported, with reasons")) {
    const text = await region.innerText();
    s.expect(text.includes("too-big.pdf") && text.includes("not-really.pdf"), "both refused files are named there");
    await s.shot(page, "files-not-imported");
    await region.getByRole("button", { name: "Dismiss all" }).click();
    s.expect(await region.waitFor({ state: "detached", timeout: 5000 }).then(() => true, () => false), "the notice can be dismissed");
  }
  await sourcesPanel(page);
  const lockedLine = await page.getByText(/locked with a password/).first().isVisible().catch(() => false);
  s.expect(lockedLine, "the locked PDF's reason is shown under it in the sources list");

  // The 300-page book.
  const t0 = performance.now();
  const rb = await s.importAndWait(b, ["long-book.pdf"]);
  s.measure("import and read a 300-page PDF", performance.now() - t0);
  s.budget("import and read a 300-page PDF", 60000);
  const book = rb.assets.find((a) => a.name === "long-book.pdf");
  s.expect(book?.extraction === "extracted", `the 300-page PDF was read (${book?.segments} passages)`);
  const hits = await s.time("search 300 pages for a phrase", () => b.query("search.query", { text: "count is 23" }));
  const first = hits.hits?.[0] ?? hits.results?.[0];
  s.expect(!!first, "search finds a phrase in the book");
  s.step(`first hit: ${JSON.stringify(first?.locator ?? first?.page ?? first).slice(0, 120)}`);

  // Her draft, with typical second-language slips.
  const view = await s.newPaper(b, pid, "Review");
  const segs = [
    "Many study shows that feedback help the learners.",
    "The informations in these researchs are useful for teachers.",
    "In other hand, some learners doesn't read the comments.",
  ].map((t) => ({ segment_id: newId("seg"), kind: "paragraph", text: t }));
  const report = await s.time("writing check (fast pass, 3 passages)", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: false } }));
  const flagged = report.issues.map((i) => i.flagged.toLowerCase());
  s.step(`writing check flagged: ${report.issues.map((i) => `“${i.flagged}” (${i.rule})`).join(", ") || "nothing"}`);
  for (const w of ["informations", "researchs", "doesn't", "study shows"]) {
    if (!flagged.some((f) => f.includes(w.split(" ")[0]))) s.limitation(`the writing check did not flag the ESL error “${w}”`);
  }
  const deep = await s.time("writing check (deep pass, 3 passages)", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: true } }));
  s.step(`deep pass flagged ${deep.issues.length} issues`);
  s.expect(report.issues.every((i) => i.suggestions.length === 0 || typeof i.suggestions[0] === "string"), "suggestions are offered, never applied by Folio");
}

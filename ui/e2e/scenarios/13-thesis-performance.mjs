// Elif submits a 30,000-word thesis. Folio must stay responsive: typing in the editor, saving,
// the writing check, the originality check, the citation check and exports, with the numbers
// recorded. (The bridge is a debug build: release builds are several times faster, so the
// budgets here are generous ceilings, not targets.)
import { command, thesis, sleep } from "./lib.mjs";
import { ribbon, toPaper, toSource, sourcesPanel, evidencePanel, fileInfo, closeFile } from "../ui.mjs";
export const persona = "Graduate student with a 30,000-word thesis (performance)";

export default async function run(s) {
  const b = await s.computer();
  const pid = await s.createProject(b, "Thesis");
  const view = await s.newPaper(b, pid, "Thesis");
  const { body, words } = thesis(30000);
  s.step(`a thesis body of ${words} words in ${body.content.length} blocks`);
  const saved = await s.time("first save of a 30,000-word paper (core)", () => s.savePaper(b, pid, view, body, []));
  s.budget("first save of a 30,000-word paper (core)", 15000);
  // An edit in one paragraph, saved again (what autosave does after each pause).
  const edited = structuredClone(body);
  edited.content[5].content[0].text += " One more sentence.";
  const again = await s.time("save after a one-paragraph edit (core)", () => s.savePaper(b, pid, saved, edited, []));
  s.budget("save after a one-paragraph edit (core)", 5000);
  await s.time("read the paper back (document.get)", () => b.query("document.get", { document_id: view.summary.id }));

  const segs = edited.content.filter((n) => n.type === "paragraph" || n.type === "heading")
    .map((n) => ({ segment_id: n.attrs.segmentId, kind: n.type === "heading" ? "heading" : "paragraph", level: n.attrs.level ?? null, text: n.content?.[0]?.text ?? "" }));
  const fast = await s.time("writing check, fast pass, whole thesis", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: false } }));
  s.budget("writing check, fast pass, whole thesis", 10000);
  s.step(`fast pass: ${fast.issues.length} issues, ${fast.checked} passages checked`);
  const reuse = await s.time("writing check again, nothing changed (cache)", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: false } }));
  s.step(`second pass reused ${reuse.reused} passages`);
  await s.time("writing check, deep pass, whole thesis", () => b.call("writing_check", { request: { document_id: view.summary.id, segments: segs, deep: true } }));
  s.budget("writing check, deep pass, whole thesis", 60000);

  // Originality: queued after every save; time until the report is for the latest revision.
  const t0 = performance.now();
  let fresh = null;
  for (let i = 0; i < 600; i++) {
    const r = await b.query("originality.report", { document_id: view.summary.id }).catch(() => null);
    if (r && r.revision === again.summary.revision && r.stale === false) { fresh = r; break; }
    await sleep(250);
  }
  s.measure("waiting for the originality report of the latest save", performance.now() - t0);
  if (s.expect(!!fresh, "the originality check finished for the latest version (not left out of date by an older check)")) {
    s.measure("originality check of the latest save, as the report times it", fresh.duration_ms);
    s.budget("originality check of the latest save, as the report times it", 30000);
  }
  await s.time("citation check, whole project", () => b.query("citations.check", { style: "apa7" }));
  for (const f of ["docx", "pdf"]) {
    await s.time(`export ${f}, 30,000 words`, () => b.call("export_document_dialog", { documentId: view.summary.id, format: f }));
  }
  s.budget("export pdf, 30,000 words", 60000);

  // The editor: open the thesis, type at the end, and measure each keystroke.
  const page = await s.page(b);
  const tOpen = performance.now();
  await toPaper(page);
  await page.locator(".fo-prose").waitFor({ timeout: 120000 });
  await page.waitForFunction(() => document.querySelectorAll(".fo-prose p").length > 200, null, { timeout: 120000 });
  s.measure("open the 30,000-word paper in the editor", performance.now() - tOpen);
  s.budget("open the 30,000-word paper in the editor", 20000);
  await page.evaluate(() => {
    window.__long = [];
    new PerformanceObserver((l) => { for (const e of l.getEntries()) window.__long.push(e.duration); }).observe({ type: "longtask", buffered: false });
  });
  await page.locator(".fo-prose p").last().click();
  await page.keyboard.press("End");
  const text = " The results hold across every chapter of this thesis.";
  const lat = [];
  for (const ch of text) {
    const t = performance.now();
    await page.keyboard.type(ch);
    await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => r())));
    lat.push(performance.now() - t);
  }
  lat.sort((x, y) => x - y);
  s.measure("typing latency, median (key to next frame)", lat[Math.floor(lat.length / 2)]);
  s.measure("typing latency, 95th percentile", lat[Math.floor(lat.length * 0.95)]);
  s.budget("typing latency, median (key to next frame)", 100);
  const long = await page.evaluate(() => window.__long);
  s.measure("long tasks while typing (over 50 ms)", long.length, "tasks");
  if (long.length) s.measure("longest task while typing", Math.max(...long));
  const tSave = performance.now();
  await page.locator("[data-save='saved']").waitFor({ timeout: 120000 });
  s.measure("autosave after typing (pause + save), 30,000 words", performance.now() - tSave);
  s.budget("autosave after typing (pause + save), 30,000 words", 15000);
  const latest = await b.query("document.get", { document_id: view.summary.id });
  s.expect(JSON.stringify(latest.body).includes("every chapter of this thesis"), "the typed words were saved");
}

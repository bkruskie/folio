// Start-up self-test, UI half (run only when the shell was started with --smoke-test).
// Uses the real desktop transport end to end: read settings, save one change, wait for the
// core's event, read again, then report. The core re-checks the result itself before passing.
import type { ProjectsSource } from "../data/projects.ts";
import type { SettingsSource } from "../data/settings.ts";
import type { SourcesApi } from "../data/sources.ts";
import { smokeImportFixture, smokeReport } from "../data/tauri.ts";

export async function runSmoke(settings: SettingsSource, projects: ProjectsSource, sources: SourcesApi | null): Promise<void> {
  const report: Record<string, unknown> = { ok: false, shell_rendered: !!document.querySelector(".shell") };
  try {
    if (settings.kind !== "core") throw new Error("core not connected");
    const before = await settings.load();
    let eventSeen = false;
    let resolveSeen = () => {};
    const seen = new Promise<void>((r) => { resolveSeen = r; });
    const sub = settings.watch(() => { eventSeen = true; resolveSeen(); });
    await sub.ready; // listening before we save, so the event cannot be missed
    const saved = await settings.save({ theme: "dark", motion: "reduced" }, before.revision);
    await Promise.race([seen, new Promise((r) => setTimeout(r, 5000))]);
    sub();
    const after = await settings.load();
    let staleRefused = false;
    try { await settings.save({ theme: "light", motion: "off" }, before.revision); } catch (e) {
      staleRefused = (e as { code?: string }).code === "CONFLICT_STALE_REVISION";
    }
    Object.assign(report, { before, saved, after, event_seen: eventSeen, stale_save_refused: staleRefused });
    const settingsOk = !!report.shell_rendered && eventSeen && staleRefused &&
      after.revision === before.revision + 1 && after.theme === "dark" && after.motion === "reduced";
    report.projects = await smokeProjects(projects);
    report.sources = await smokeSources(projects, sources);
    report.ok = settingsOk && (report.projects as { ok: boolean }).ok && (report.sources as { ok: boolean }).ok;
  } catch (e) {
    report.error = e instanceof Error ? e.message : JSON.stringify(e);
  }
  await smokeReport(report);
}

/** Project lifecycle through the real window: create, open, close, typed delete, restore. */
async function smokeProjects(projects: ProjectsSource): Promise<Record<string, unknown>> {
  if (projects.kind !== "core") return { ok: false, error: "core not connected" };
  const r: Record<string, unknown> = { ok: false };
  const created = await projects.create("Self-test project");
  const opened = await projects.open(created.id);
  r.current_after_open = await projects.current();
  r.first_visit = (await projects.activity()).since === null;
  let deleteWhileOpenRefused = false;
  try { await projects.remove(opened, opened.name); } catch { deleteWhileOpenRefused = true; }
  await projects.close();
  let wrongNameRefused = false;
  const latest = (await projects.list()).find((p) => p.id === created.id)!;
  try { await projects.remove(latest, "self-test project"); } catch { wrongNameRefused = true; }
  const removed = await projects.remove(latest, latest.name);
  const listedAfterDelete = (await projects.list()).some((p) => p.id === created.id);
  const backups = await projects.deleted();
  const restored = await projects.restore(removed.backup_id);
  Object.assign(r, {
    delete_while_open_refused: deleteWhileOpenRefused,
    wrong_name_refused: wrongNameRefused,
    gone_after_delete: !listedAfterDelete,
    backup_listed: backups.some((b) => b.backup_id === removed.backup_id),
    restored_same_id: restored.id === created.id,
  });
  r.ok = r.current_after_open === created.id && r.first_visit === true && deleteWhileOpenRefused &&
    wrongNameRefused && !listedAfterDelete && r.backup_listed === true && r.restored_same_id === true;
  return r;
}

/** Sources through the real window: import a fixture (trusted path), wait for the real extractor
 *  child process, search, open the hit and check its locator gives back exactly the matched text. */
async function smokeSources(projects: ProjectsSource, sources: SourcesApi | null): Promise<Record<string, unknown>> {
  if (projects.kind !== "core" || !sources) return { ok: false, error: "core not connected" };
  const r: Record<string, unknown> = { ok: false };
  const p = await projects.create("Self-test sources");
  await projects.open(p.id);
  await smokeImportFixture();
  const deadline = Date.now() + 30_000;
  let assets = await sources.list();
  const settled = () => assets.length === 2 && assets.every((x) => ["extracted", "failed"].includes(x.extraction));
  while (Date.now() < deadline && !settled()) {
    await new Promise((res) => setTimeout(res, 100));
    assets = await sources.list();
  }
  r.extraction = Object.fromEntries(assets.map((x) => [x.name, x.extraction_error ?? x.extraction]));
  if (assets.length !== 2 || !assets.every((x) => x.extraction === "extracted")) return r;
  const results = await sources.search("sediment");
  const hit = results.hits[0];
  r.hits = results.hits.length;
  if (!hit) return r;
  const doc = await sources.text(hit.asset_id);
  const span = Array.from(doc.text).slice(hit.locator.char_start, hit.locator.char_end).join("");
  r.span = span;
  r.locator_exact = span === doc.segments.find((s) => s.seq === hit.seq)?.text && span.includes("sediment");
  const tasks = await sources.tasks();
  r.tasks = tasks.map((t) => `${t.kind}:${t.state}`);
  r.import_progress_counted = tasks.some((t) => t.kind === "asset.import" && t.progress_total !== null && t.progress_done === t.progress_total);
  // The PDF: found by its words, on the right page, with an exact locator.
  const pdfHit = (await sources.search("coring")).hits[0];
  if (pdfHit) {
    const pdfDoc = await sources.text(pdfHit.asset_id);
    const pdfSpan = Array.from(pdfDoc.text).slice(pdfHit.locator.char_start, pdfHit.locator.char_end).join("");
    r.pdf_hit = { name: pdfHit.asset_name, page: pdfHit.locator.page, span: pdfSpan };
    r.pdf_ok = pdfHit.asset_name === "permit.pdf" && pdfHit.locator.page === 2 && pdfSpan.includes("coring at three stations");
  }
  r.ok = r.locator_exact === true && r.import_progress_counted === true && r.pdf_ok === true;
  await projects.close();
  return r;
}

// Ama is new to Folio and does not like to guess. She opens the guide with F1, searches it,
// follows an ⓘ "Read more" to the right section, reads Start here in Spanish (her first
// language), and takes every tour chapter from Help › Tour while she keeps typing in her paper.
// Every step must light up a real control on the window she has; nothing may block her typing;
// Esc pauses and Help › Tour › Resume picks the tour up (ADR-0068).
import { readFileSync, mkdirSync, copyFileSync } from "node:fs";
import { join } from "node:path";
import { UI, command, doc, heading, para, sleep } from "./lib.mjs";
export const persona = "New student who reads the guide and takes the tours";

const axe = readFileSync(join(UI, "node_modules", "axe-core", "axe.min.js"), "utf8");
async function axeCheck(s, page, label) {
  await page.evaluate(axe);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa"] } }))
    .violations.map((x) => ({ id: x.id, n: x.nodes.length, where: x.nodes[0]?.target?.join(" ") })));
  s.expect(v.length === 0, `axe finds nothing on ${label}${v.length ? ` (${v.map((x) => `${x.id} ×${x.n} at ${x.where}`).join("; ")})` : ""}`);
}

// Steps that legitimately have no control on a project window: the start page's project list
// (no project open), and review mode's banner (falls back to the title row, so it is shown).
const EXPECTED_SKIPS = new Set(["start/projects"]);
const SHOTS = process.env.SHOTS || join(process.env.OUT || "/tmp/folio-scenarios", "shots-guide");

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "okonkwo-2023-sleep.pdf");
  const pid = await s.createProject(b, "Sleep and memory essay");
  await s.importAndWait(b, ["okonkwo-2023-sleep.pdf"]);
  const view = await s.newPaper(b, pid, "Essay");
  await s.savePaper(b, pid, view, doc(heading(1, "Sleep and memory"), para("Students who sleep less remember less.")), []);
  void command;

  const page = await s.page(b, { reducedMotion: "reduce" });
  await page.addInitScript(() => localStorage.setItem("folio.guide.v1", JSON.stringify({ welcomeDismissed: true })));
  await page.reload();
  await page.locator(".fo-prose").first().waitFor({ timeout: 30000 });
  const shot = async (name) => { await s.shot(page, name); mkdirSync(SHOTS, { recursive: true }); copyFileSync(join(s.out, `${s.name}-${name}.png`), join(SHOTS, `${name}.png`)); };

  // F1 opens the guide; search finds a section; Enter opens it at its heading.
  await page.locator(".fo-prose").first().click();
  await page.keyboard.press("F1");
  const guide = page.getByRole("dialog", { name: "Folio guide" });
  if (s.expect(await guide.waitFor({ timeout: 10000 }).then(() => true, () => false), "F1 opens the guide")) {
    s.expect(await guide.getByRole("button", { name: /Start here/ }).count() > 0, "the guide lists its chapters");
    await shot("guide-start-here");
    await axeCheck(s, page, "the guide");
    await page.getByRole("searchbox", { name: "Search the guide" }).fill("fingerprint compare");
    await guide.locator(".fo-guide-hit").first().waitFor({ timeout: 5000 });
    s.expect(await guide.locator(".fo-guide-hit").count() > 0, "search finds sections");
    await shot("guide-search");
    await page.keyboard.press("ArrowDown");
    await page.keyboard.press("Enter");
    const focusedId = await page.evaluate(() => document.activeElement?.id ?? "");
    s.expect(focusedId.startsWith("guide-"), `a result opens its section with the focus on its heading (${focusedId})`);
    const shots = await guide.locator("img.fo-guide-shot").evaluateAll((imgs) => imgs.map((i) => ({ alt: i.alt, ok: i.complete && i.naturalWidth > 0 })));
    s.expect(shots.every((x) => x.alt.length > 8), "every picture on the page has alt text");
    await page.keyboard.press("Escape");
    s.expect(await guide.count() === 0, "Esc closes the guide");
  }

  // An ⓘ in the status bar: "Read more in the guide" opens the guide at the record.
  const tip = page.locator(".fo-status .fo-infotip-btn").first();
  if (await tip.count()) {
    await tip.click();
    await page.getByRole("button", { name: "Read more in the guide" }).click();
    await guide.waitFor({ timeout: 10000 });
    await page.waitForFunction(() => document.activeElement?.id === "guide-record", null, { timeout: 5000 }).then(
      () => s.step("ok: the ⓘ opens the guide at the record's section"),
      () => s.problem("expected: the ⓘ opens the guide at the record's section"));
    await shot("guide-from-infotip");
    // All pictures of the chapter load (bundled, offline).
    await guide.locator("img.fo-guide-shot").first().scrollIntoViewIfNeeded().catch(() => {});
    await sleep(500);
    const broken = await guide.locator("img.fo-guide-shot").evaluateAll((imgs) => imgs.filter((i) => i.complete && i.naturalWidth === 0).map((i) => i.alt));
    s.expect(broken.length === 0, `the chapter's pictures load offline${broken.length ? ` (broken: ${broken.join("; ")})` : ""}`);
    await page.keyboard.press("Escape");
  } else s.problem("expected: an ⓘ in the status bar");

  // Every tour chapter, from Help › Tour ▾, with typing in the paper between steps.
  const chapters = ["Getting started", "Research", "Citing", "Checking", "Your record", "Group projects", "For instructors"];
  let typed = 0;
  for (const name of chapters) {
    await page.locator(".fo-rb-tabs [data-tab='help']").click();
    await page.locator(".fo-ribbon .fo-rb-btn[data-id='m:tour']").click();
    await page.getByRole("menu").locator("[role^=menuitem]", { hasText: name }).first().click();
    const card = page.locator(".fo-tour");
    if (!s.expect(await card.waitFor({ timeout: 5000 }).then(() => true, () => false), `the ${name} tour starts`)) continue;
    const chapter = await card.getAttribute("data-chapter");
    const all = (await card.getAttribute("data-steps") ?? "").split(" ").filter(Boolean);
    const seen = [];
    for (let i = 0; i < 20; i++) {
      await sleep(350);
      const step = await card.getAttribute("data-step");
      seen.push(step);
      const spot = await page.locator("[data-testid='tour-spot']").boundingBox().catch(() => null);
      if (!spot || spot.width < 4) s.problem(`expected: ${chapter}/${step} lights a control`);
      if (chapter === "start" && i === 2) await shot("tour-step");
      // She keeps typing in her paper: the tour never takes the keys away.
      if (i === 1) {
        await page.locator(".fo-prose p").last().click();
        await page.keyboard.press("End");
        await page.keyboard.type(" Tour");
        typed += 1;
      }
      const done = page.locator(".fo-tour").getByRole("button", { name: "Done" });
      if (await done.count()) { await done.click(); break; }
      await page.locator(".fo-tour").getByRole("button", { name: /^Next/ }).click();
    }
    s.step(`${name}: ${seen.length} of ${all.length} steps shown (${seen.join(", ")})`);
    const skipped = all.filter((x) => !seen.includes(x) && !EXPECTED_SKIPS.has(`${chapter}/${x}`));
    s.expect(skipped.length === 0, `every ${name} step found its control on this window${skipped.length ? ` (missing: ${skipped.join(", ")})` : ""}`);
    s.expect(await page.locator(".fo-tour").count() === 0, `${name} ends with Done`);
  }
  const words = await page.locator(".fo-prose").first().innerText();
  s.expect(typed > 0 && (words.match(/Tour/g) ?? []).length >= typed, "typing in the paper during the tours went into the paper");
  const progress = await page.evaluate(() => JSON.parse(localStorage.getItem("folio.tour.v2") ?? "{}"));
  s.expect((progress.done ?? []).length === chapters.length, `every chapter is remembered as taken (${(progress.done ?? []).join(", ")})`);

  // Esc pauses; Help › Tour › Resume picks it up at the same step; reduced motion: nothing moves.
  await page.locator(".fo-rb-tabs [data-tab='help']").click();
  await page.locator(".fo-ribbon .fo-rb-btn[data-id='m:tour']").click();
  await page.getByRole("menu").locator("[role^=menuitem]", { hasText: "Research" }).first().click();
  await page.locator(".fo-tour").getByRole("button", { name: /^Next/ }).click();
  await sleep(300);
  const before = await page.locator(".fo-tour").getAttribute("data-step");
  const transition = await page.locator("[data-testid='tour-spot']").evaluate((el) => getComputedStyle(el).transitionDuration);
  s.expect(transition === "0s", `the spotlight does not animate (${transition})`);
  await axeCheck(s, page, "a tour step");
  await page.locator(".fo-tour").focus();
  await page.keyboard.press("Escape");
  s.expect(await page.locator(".fo-tour").count() === 0, "Esc pauses the tour");
  await page.locator(".fo-rb-tabs [data-tab='help']").click();
  await page.locator(".fo-ribbon .fo-rb-btn[data-id='m:tour']").click();
  const resume = page.getByRole("menu").locator("[role^=menuitem]", { hasText: /^Resume/ });
  if (s.expect(await resume.count() > 0, "Help › Tour offers Resume")) {
    await resume.first().click();
    await sleep(300);
    s.expect(await page.locator(".fo-tour").getAttribute("data-step") === before, `the tour resumes at the same step (${before})`);
    await page.locator(".fo-tour").getByRole("button", { name: "Skip" }).click();
  }

  // In Spanish: every chapter is translated, so none shows the "not translated" notice.
  await page.evaluate(() => localStorage.setItem("folio.language.v1", JSON.stringify({ choice: "es" })));
  await page.reload();
  await page.locator(".fo-prose").first().waitFor({ timeout: 30000 });
  await page.locator(".fo-prose").first().click();
  await page.keyboard.press("F1");
  const guia = page.getByRole("dialog", { name: "Guía de Folio" });
  if (s.expect(await guia.waitFor({ timeout: 10000 }).then(() => true, () => false), "F1 opens the guide in Spanish")) {
    await guia.getByRole("button", { name: /Empieza aquí/ }).click();
    s.expect(await guia.getByRole("heading", { level: 1, name: "Empieza aquí" }).count() === 1, "Start here is in Spanish");
    await shot("guide-es-start-here");
    await guia.getByRole("button", { name: /Citar/ }).click();
    s.expect(await guia.getByRole("heading", { level: 1, name: /Citar/ }).count() === 1, "Citing is in Spanish");
    s.expect(await guia.getByText(/no está traducido/).count() === 0, "no chapter says it is untranslated");
    await axeCheck(s, page, "the guide in Spanish");
  }
}

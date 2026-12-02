// Lena is blind and uses a screen reader. She works with the keyboard only. Every control she
// needs must have a name, the start screen must be reachable without a mouse, and the main
// screens must pass the automated accessibility rules (axe, all WCAG A/AA rules, not only contrast).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { UI } from "./lib.mjs";
export const persona = "Blind student using a screen reader and the keyboard only";

const axe = readFileSync(join(UI, "node_modules", "axe-core", "axe.min.js"), "utf8");

async function audit(s, page, label) {
  await page.evaluate(axe);
  const v = await page.evaluate(async () => (await window.axe.run(document, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"] } })).violations
    .map((x) => ({ id: x.id, impact: x.impact, n: x.nodes.length, where: x.nodes.slice(0, 2).map((n) => n.target.join(" ")) })));
  s.measure(`axe violations: ${label}`, v.reduce((a, x) => a + x.n, 0), "nodes");
  for (const x of v) s.problem(`${label}: ${x.id} (${x.impact}) on ${x.n} element(s), e.g. ${x.where.join(", ")}`);
}

export default async function run(s) {
  const b = await s.computer();
  s.give(b, "okonkwo-2023-sleep.pdf");
  const page = await s.page(b, { reducedMotion: "reduce" });
  await audit(s, page, "start screen");
  // Keyboard only: Tab to the new-project field, type, Enter.
  let reached = false;
  for (let i = 0; i < 40 && !reached; i++) {
    await page.keyboard.press("Tab");
    reached = await page.evaluate(() => document.activeElement?.id === "fo-new-name");
  }
  if (s.expect(reached, "the new-project field is reachable with Tab")) {
    await page.keyboard.type("Sleep and memory");
    await page.keyboard.press("Enter");
    await page.getByText("No files yet").first().waitFor();
    s.step("created a project with the keyboard only");
  }
  await page.invoke("journey_import", { names: ["okonkwo-2023-sleep.pdf"] });
  await page.waitForFunction(() => !document.body.innerText.includes("Reading…") && document.querySelectorAll(".fo-nav").length >= 1);
  await audit(s, page, "project with a source");
  await page.getByRole("tablist", { name: "Workspace" }).getByRole("tab", { name: "Paper" }).click();
  await page.getByRole("button", { name: "Start a paper" }).click();
  await page.locator(".fo-prose").waitFor();
  await page.keyboard.type("Typing goes into the paper when it opens.");
  const typed = await page.locator(".fo-prose").innerText();
  s.expect(typed.includes("Typing goes into the paper"), "after Start a paper, focus is in the paper (typing lands there)");
  await audit(s, page, "paper editor");
  const status = await page.locator("[data-save]").getAttribute("aria-live");
  s.expect(status === "polite", "the save state is announced politely");
  const unnamed = await page.evaluate(() => [...document.querySelectorAll("button")].filter((b) => !(b.getAttribute("aria-label") || b.textContent.trim() || b.getAttribute("title"))).length);
  s.expect(unnamed === 0, `every button has a name (${unnamed} without one)`);
}

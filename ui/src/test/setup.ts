import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import axe from "axe-core";
import { afterEach, vi } from "vitest";

// Every screen a test leaves on the page is checked with axe before it is cleared: any finding
// fails the test. Colour contrast is checked on the tokens (npm run check) and in Chrome
// (e2e/journey.mjs), since jsdom draws nothing. "Every part of the page is in a landmark" only
// applies to whole windows (a test that renders the app, with its <main>), not to one panel
// rendered on its own.
export async function axeFindings(root: Element = document.body): Promise<string[]> {
  const whole = !!root.querySelector("main, [role=main]");
  const r = await axe.run(root, { iframes: false, rules: { "color-contrast": { enabled: false }, region: { enabled: whole } } });
  return r.violations.map((v) => `${v.id} (${v.impact}): ${v.help} — ${v.nodes.slice(0, 4).map((n) => n.target.join(" ")).join(" ; ")}`);
}

afterEach(async () => {
  let findings: string[] = [];
  if (document.body.textContent?.trim()) {
    vi.useRealTimers();
    findings = await axeFindings();
  }
  cleanup();
  vi.useRealTimers();
  // Each test starts as a fresh window: no layout or per-project state from a previous test.
  try { localStorage.clear(); } catch { /* unavailable */ }
  if (findings.length) throw new Error(`Accessibility (axe) findings on the screen this test left:\n  ${findings.join("\n  ")}`);
});

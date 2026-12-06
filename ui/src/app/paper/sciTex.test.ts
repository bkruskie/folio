// Chemistry and units in the editor's preview: the same expansions as the exporter
// (`crates/math/tests/fixtures/sci-expand.json`, shared with the Rust tests), and KaTeX draws
// every one of them.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import katex from "katex";
import { expandSci, SciTexError, unit, usesSci } from "./sciTex.ts";
import { renderTex } from "./mathcode.ts";

const fixture = JSON.parse(readFileSync(join(process.cwd(), "../crates/math/tests/fixtures/sci-expand.json"), "utf8")) as
  { cases: { in: string; out?: string; error?: boolean }[] };

describe("chemistry and units", () => {
  test("every example expands exactly as the exporter does", () => {
    const wrong: string[] = [];
    for (const c of fixture.cases) {
      if (c.error) {
        try { expandSci(c.in); wrong.push(`${c.in}: expected an error`); } catch (e) { expect(e).toBeInstanceOf(SciTexError); }
        continue;
      }
      let got: string;
      try { got = expandSci(c.in); } catch (e) { got = `ERROR ${String(e)}`; }
      if (got !== c.out) wrong.push(`${c.in}\n   want ${c.out}\n   got  ${got}`);
    }
    expect(wrong.join("\n")).toBe("");
    expect(fixture.cases.length).toBeGreaterThan(50);
  });

  test("KaTeX draws every expansion without an error", () => {
    for (const c of fixture.cases.filter((x) => !x.error)) {
      expect(() => katex.renderToString(c.out!, { throwOnError: true, strict: "ignore" }), c.in).not.toThrow();
      expect(renderTex(c.in, true).error, c.in).toBeNull();
    }
  });

  test("the preview names what it cannot read", () => {
    expect(renderTex("\\num{abc}", false).error).toMatch(/not a number/);
    expect(renderTex("\\si{\\nosuch}", false).error).toMatch(/not a unit/);
  });

  test("units carry dimensions; only Folio's commands are expanded", () => {
    expect(unit("kg.m/s^2").dim).toEqual([1, 1, -2, 0, 0, 0, 0]);
    expect(unit("\\newton").dim).toEqual([1, 1, -2, 0, 0, 0, 0]);
    expect(usesSci("\\sin x + \\sinh y")).toBe(false);
    expect(usesSci("\\SI{3}{m}")).toBe(true);
    expect(expandSci("\\sinh x \\simeq \\units")).toBe("\\sinh x \\simeq \\units");
  });
});

describe("the Equation tab's galleries", () => {
  test("every tile and button picture draws, and every tile has a name in both languages", async () => {
    const { STRUCTURES, COMMON, CHEMISTRY, UNITS } = await import("../chrome/equationGallery.tsx");
    const { en } = await import("../../i18n/en.ts");
    const { es } = await import("../../i18n/es.ts");
    const groups = [...STRUCTURES, COMMON, CHEMISTRY, UNITS];
    expect(STRUCTURES.map((g) => g.id)).toEqual(["fraction", "script", "radical", "integral", "large", "bracket", "function", "accent", "limit", "operator", "matrix"]);
    for (const g of groups) {
      expect(renderTex(g.icon, false).error, g.icon).toBeNull();
      for (const e of g.entries) {
        expect(renderTex(e.tex, false).error, e.tex).toBeNull();
        const key = `mathsci.g.${g.id}.${e.id}` as keyof typeof en;
        expect(en[key], key).toBeTruthy();
        expect((es as Record<string, string>)[key], key).toBeTruthy();
      }
    }
  });
});

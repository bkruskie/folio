// No interface text written straight into a converted component (ADR-0063): every word a person
// reads or hears comes from the catalogue. Screens not converted yet are listed; a listed file
// that becomes clean must be taken off the list, so the list only shrinks.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, test } from "vitest";
import { findHardcoded } from "./hardcoded.ts";

const SRC = join(__dirname, "..");

/** Screens still in English only (see docs/translating.md, "What is not translated yet"). */
const NOT_YET_TRANSLATED = new Set([
  "app/CitationCheck.tsx", "app/GlassScreen.tsx", "app/Insights.tsx", "app/Maps.tsx", "app/OcrWords.tsx",
  "app/Originality.tsx", "app/RoleTest.tsx", "app/SourceDetails.tsx", "app/SourceMarks.tsx", "app/SourceViewer.tsx",
  "app/learning/LearningPanel.tsx", "app/learning/LearningReview.tsx",
]);

function components(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return components(p);
    return p.endsWith(".tsx") && !p.endsWith(".test.tsx") ? [p] : [];
  });
}

const files = [...components(join(SRC, "app")), ...components(join(SRC, "components"))].map((p) => relative(SRC, p).replaceAll("\\", "/"));

describe("interface text comes from the catalogue", () => {
  test.each(files.filter((f) => !NOT_YET_TRANSLATED.has(f)))("%s has no hard-coded text", (f) => {
    const found = findHardcoded(f, readFileSync(join(SRC, f), "utf8")).map((x) => `${f}:${x.line} [${x.where}] ${x.text}`);
    expect(found).toEqual([]);
  });

  test("the list of screens not translated yet only names files that still need it", () => {
    for (const f of NOT_YET_TRANSLATED) {
      expect(files, `${f} no longer exists`).toContain(f);
      expect(findHardcoded(f, readFileSync(join(SRC, f), "utf8")).length, `${f} is clean: take it off the list`).toBeGreaterThan(0);
    }
  });

  test("the check finds text, text attributes and literals shown as children", () => {
    const src = `export const X = () => <div title="Hello there" aria-label={"Close it"}><p>Some words</p>{ok ? "Yes please" : t("a.b")}<b>Folio</b><i>{"·"}</i></div>;`;
    expect(findHardcoded("x.tsx", src).map((f) => f.text)).toEqual(["Hello there", "Close it", "Some words", "Yes please"]);
  });
});

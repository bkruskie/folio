// The message catalogue (ADR-0063): the formatter, Spanish completeness and consistency with
// English, fallback and reporting of missing messages, the system language, the pseudo-locales.
import { afterEach, describe, expect, test } from "vitest";
import { en, type MessageId } from "./en.ts";
import { es } from "./es.ts";
import { argNames, format, parse } from "./format.ts";
import { LOCALES, clearMissingMessages, formatDate, formatList, formatNumber, locale, missingMessages, setLocale, systemLocale, t } from "./index.ts";
import { looksUntranslated, pseudo, pseudoMirrored } from "./pseudo.ts";

afterEach(() => { setLocale("en"); clearMissingMessages(); });

describe("format", () => {
  const f = (src: string, p?: Record<string, string | number>, intl = "en") => format(src, p, { intl });
  test("values, numbers, plurals, exact matches and choices", () => {
    expect(f("Hello {name}", { name: "Ana" })).toBe("Hello Ana");
    expect(f("{n, number} words", { n: 2100 })).toBe("2,100 words");
    expect(f("{n, number} palabras", { n: 2100 }, "es")).toBe("2100 palabras");
    expect(f("{n, number} palabras", { n: 21000 }, "es")).toBe("21.000 palabras");
    const src = "{n, plural, =0 {No sources} one {# source} other {# sources}}";
    expect([0, 1, 2, 1500].map((n) => f(src, { n }))).toEqual(["No sources", "1 source", "2 sources", "1,500 sources"]);
    expect(f("{kind, select, quote {Quote} other {Other}}", { kind: "quote" })).toBe("Quote");
    expect(f("{kind, select, quote {Quote} other {Other}}", { kind: "figure" })).toBe("Other");
    expect(f("{a} and {n, plural, one {# {b}} other {# {b}s}}", { a: "x", n: 3, b: "cat" })).toBe("x and 3 cats");
  });
  test("apostrophes are words, not ICU quotes; a broken message is shown as written", () => {
    expect(f("Folio's {x}", { x: "record" })).toBe("Folio's record");
    expect(f("Broken {", {})).toBe("Broken {");
    expect(() => parse("{n, plural, one {x}}")).toThrow(/other/);
  });
  test("the message's words can be transformed without touching values", () => {
    expect(format("Open {name}", { name: "Essay" }, { intl: "en", literal: (s) => s.toUpperCase() })).toBe("OPEN Essay");
  });
});

describe("Spanish catalogue", () => {
  const ids = Object.keys(en) as MessageId[];
  test("every English message has a Spanish text", () => {
    expect(ids.filter((id) => typeof es[id] !== "string" || !es[id].trim())).toEqual([]);
    expect(Object.keys(es).filter((id) => !(id in en))).toEqual([]);
  });
  test("every message parses, and Spanish uses the same values as English", () => {
    const wrong: string[] = [];
    for (const id of ids) {
      expect(() => parse(en[id]), id).not.toThrow();
      expect(() => parse(es[id]), id).not.toThrow();
      const a = argNames(en[id]).join(","), b = argNames(es[id]).join(",");
      if (a !== b) wrong.push(`${id}: en {${a}} es {${b}}`);
    }
    expect(wrong).toEqual([]);
  });
  test("Spanish texts are translations, not English left in place", () => {
    // Messages that are the same in both languages (names, formats, codes) are allowed.
    const names = new Set(["shell.folioCapture", "guide.concept.glass.title", "settings.atkinsonHyperlegible", "glass.title"]);
    const same = ids.filter((id) => !names.has(id) && es[id] === en[id] && /[a-z]{4,} [a-z]{3,}/i.test(en[id]));
    expect(same).toEqual([]);
  });
});

describe("choosing the language", () => {
  test("the system's language is used when Folio has it, else English", () => {
    expect(systemLocale(["es-MX", "en"])).toBe("es");
    expect(systemLocale(["fr-FR", "es"])).toBe("es");
    expect(systemLocale(["fr-FR", "de"])).toBe("en");
    expect(systemLocale([])).toBe("en");
    expect(systemLocale(["qps-ploc"])).toBe("en");
  });
  test("a choice is applied to the window and kept on this computer", () => {
    setLocale("es");
    expect(locale().id).toBe("es");
    expect(document.documentElement.lang).toBe("es");
    expect(document.documentElement.dir).toBe("ltr");
    expect(JSON.parse(localStorage.getItem("folio.language.v1")!)).toEqual({ choice: "es" });
    expect(t("app.allProjects")).toBe("Todos los proyectos");
    expect(t("app.sourcesEvidenceClaims", { assetsCount: 1, evidenceCount: 3, claimsCount: 0 })).toBe("1 fuente · 3 evidencias · 0 afirmaciones");
    setLocale("system");
    expect(localStorage.getItem("folio.language.v1")).toBeNull();
  });
  test("a missing message falls back to English and is reported", () => {
    LOCALES.push({ id: "xx", name: "Test", intl: "en", dir: "ltr", messages: { "app.create": "Krea" } });
    try {
      setLocale("xx");
      expect(t("app.create")).toBe("Krea");
      expect(t("app.allProjects")).toBe("All projects");
      expect(missingMessages()).toEqual(["xx:app.allProjects"]);
    } finally { LOCALES.pop(); }
  });
  test("dates, numbers and lists follow the interface language", () => {
    const d = Date.UTC(2026, 11, 1, 12);
    setLocale("es");
    expect(formatDate(d, { dateStyle: "long", timeZone: "UTC" })).toBe("1 de diciembre de 2026");
    expect(formatNumber(1234.5)).toBe("1234,5");
    expect(formatList(["fuentes", "evidencias", "afirmaciones"])).toBe("fuentes, evidencias y afirmaciones");
    setLocale("en");
    expect(formatList(["sources", "evidence", "claims"])).toBe("sources, evidence, and claims");
  });
});

describe("pseudo-locales", () => {
  test("accented, about a third longer, punctuation kept, values untouched", () => {
    const p = pseudo("Save the paper.");
    expect(p).toMatch(/^Šàṽé ţĥé þàþéŕ·+\.$/);
    expect(p.length).toBeGreaterThan("Save the paper.".length * 1.25);
    expect(looksUntranslated(p)).toBe(false);
    expect(looksUntranslated("Save the paper.")).toBe(true);
    setLocale("qps-ploc");
    expect(t("library.backupsOf", { name: "Essay" })).toMatch(/^⟦Ɓàçķûþš öƒ··+ Essay⟧$/);
  });
  test("the mirrored one is written right to left", () => {
    setLocale("qps-plocm");
    expect(document.documentElement.dir).toBe("rtl");
    expect(pseudoMirrored("Open")).toBe("‮Öþéñ·‬");
    expect(t("app.create").startsWith("⟦‮")).toBe(true);
  });
});

// The guide inside Folio and the tour (ADR-0068): every anchor the code links to is in the guide,
// every picture has alt text and exists, every link inside the guide resolves, the Spanish
// chapters have the same anchors as the English, search finds sections in either language, the
// shortcut tables come from the real commands (with the student's own keys), the guide passes
// axe on every chapter, and every tour step names a control that is on its ribbon tab.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { afterEach, describe, expect, test } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Bold, Search } from "lucide-react";
import GuideView from "./GuideView.tsx";
import { chapterOf, guideAnchors, guideChapters, pictureUrl, renderChapter, searchGuide } from "./content.ts";
import { TOUR_CHAPTERS } from "./Tour.tsx";
import { ribbonTabs } from "../chrome/ribbonTabs.tsx";
import type { Command } from "../commands.ts";
import { setLocale } from "../../i18n/index.ts";
import { axeFindings } from "../../test/setup.ts";
import { withCustomKeys } from "../chrome/shortcuts.tsx";

const SRC = join(__dirname, "..", "..");
afterEach(() => setLocale("en"));

function sourceFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((f) => {
    const p = join(dir, f);
    if (statSync(p).isDirectory()) return sourceFiles(p);
    return /\.(ts|tsx)$/.test(p) && !/\.test\.tsx?$/.test(p) ? [p] : [];
  });
}

describe("the guide's content", () => {
  test("every anchor the interface links to is a section of the guide", () => {
    const anchors = guideAnchors();
    const used = new Map<string, string>();
    for (const f of sourceFiles(SRC)) {
      const text = readFileSync(f, "utf8");
      for (const m of text.matchAll(/anchor="([a-z0-9-]+)"|openGuide\("([a-z0-9-]+)"\)|guide:\/\/([a-z0-9-]+)/g)) {
        const a = m[1] ?? m[2] ?? m[3]!;
        used.set(a, relative(SRC, f));
      }
    }
    expect(used.size).toBeGreaterThanOrEqual(15);
    expect([...used].filter(([a]) => !anchors.has(a)).map(([a, f]) => `${a} (${f})`)).toEqual([]);
  });

  test("twelve chapters, each with one title, unique anchors, and only links that resolve", () => {
    const chapters = guideChapters("en");
    expect(chapters.map((c) => c.id)).toEqual(["start-here", "the-window", "writing", "research", "citing", "checking", "the-assistant",
      "your-record", "group-projects", "instructors", "keyboard-shortcuts", "troubleshooting"]);
    const seen = new Set<string>();
    for (const c of chapters) {
      expect(c.sections.filter((s) => s.level === 1), c.id).toHaveLength(1);
      for (const s of c.sections) {
        expect(seen.has(s.id), `anchor ${s.id} used twice`).toBe(false);
        seen.add(s.id);
      }
      for (const m of c.markdown.matchAll(/\]\(#([a-z0-9-]+)\)/g)) expect(seen.has(m[1]!) || guideAnchors().has(m[1]!), `${c.id} links to #${m[1]}`).toBe(true);
      // A heading without an anchor cannot be linked to.
      for (const line of c.markdown.split("\n")) if (/^#{1,3} /.test(line)) expect(line, c.id).toMatch(/\{#[a-z0-9-]+\}\s*$/);
      // No raw HTML and no addresses outside the guide: it is text, offline.
      expect(c.markdown, c.id).not.toMatch(/<[a-z][^>]*>|\]\(https?:/i);
    }
  });

  test("every picture has alt text and is bundled", () => {
    const missing: string[] = [];
    let count = 0;
    for (const c of guideChapters("en")) {
      for (const p of c.pictures) {
        count += 1;
        expect(p.alt.trim().length, `${c.id}: ${p.src} has no alt text`).toBeGreaterThan(8);
        if (!pictureUrl(p.src)) missing.push(`${c.id}: ${p.src}`);
      }
    }
    expect(count).toBeGreaterThanOrEqual(25);
    expect(missing).toEqual([]);
    // Every chapter but the shortcuts list has at least one picture.
    for (const c of guideChapters("en")) expect(c.pictures.length, c.id).toBeGreaterThan(0);
  });

  test("Spanish chapters have the same anchors; untranslated chapters fall back to English", () => {
    const en = guideChapters("en");
    const es = guideChapters("es");
    const translated = es.filter((c) => !c.fallback).map((c) => c.id);
    // Every chapter is translated: Spanish readers never meet an English chapter.
    expect(translated).toEqual(en.map((c) => c.id));
    const esAnchors = new Set(es.flatMap((c) => c.sections.map((s) => s.id)));
    for (const c of es) {
      const e = en.find((x) => x.id === c.id)!;
      expect(c.sections.map((s) => s.id), c.id).toEqual(e.sections.map((s) => s.id));
      expect(c.sections.map((s) => s.level), c.id).toEqual(e.sections.map((s) => s.level));
      // The same pictures in the same order, each bundled, each with Spanish alt text.
      expect(c.pictures.map((p) => p.src), c.id).toEqual(e.pictures.map((p) => p.src));
      for (const p of c.pictures) {
        expect(pictureUrl(p.src, "es"), `${c.id}: ${p.src}`).not.toBeNull();
        expect(p.alt.trim().length, `${c.id}: ${p.src} has no alt text`).toBeGreaterThan(8);
      }
      // Same place for the generated shortcut tables; links resolve; no raw HTML or web addresses.
      expect(c.markdown.includes(":::shortcuts"), c.id).toBe(e.markdown.includes(":::shortcuts"));
      for (const m of c.markdown.matchAll(/\]\(#([a-z0-9-]+)\)/g)) expect(esAnchors.has(m[1]!), `${c.id} links to #${m[1]}`).toBe(true);
      for (const line of c.markdown.split("\n")) if (/^#{1,3} /.test(line)) expect(line, c.id).toMatch(/\{#[a-z0-9-]+\}\s*$/);
      expect(c.markdown, c.id).not.toMatch(/<[a-z][^>]*>|\]\(https?:/i);
      if (c.fallback) expect(c.lang).toBe("en"); else expect(c.lang).toBe("es");
    }
  });

  test("a chapter missing in Spanish falls back to English, chapter by chapter", () => {
    // Anchors resolve in Spanish to the Spanish chapter, and the guide opens in Spanish.
    expect(chapterOf("trouble-unsigned", "es")?.lang).toBe("es");
    expect(chapterOf("feedback-rubric", "es")?.title).toBe("Docentes");
    // A language with no chapters of its own gets every chapter in English, marked as fallback.
    const xx = guideChapters("xx");
    expect(xx.every((c) => c.fallback && c.lang === "en")).toBe(true);
  });

  test("search finds sections by any of their words, headings first, accents ignored", () => {
    const hits = searchGuide("keytips alt");
    expect(hits[0]!.section.id).toBe("keytips");
    expect(searchGuide("fingerprint compare").some((h) => h.section.id === "fingerprint")).toBe(true);
    expect(searchGuide("zzzz qqqq")).toEqual([]);
    // "cinta" finds "Cinta de opciones" in Spanish, typed without accents ("pestanas" finds "pestañas").
    expect(searchGuide("pestanas", "es").length).toBeGreaterThan(0);
  });

  test("headings get their anchors; links stay inside the guide; pictures are bundled", () => {
    const html = renderChapter(chapterOf("keytips")!).map((p) => ("html" in p ? p.html : "")).join("");
    expect(html).toContain('id="guide-keytips"');
    expect(html).not.toContain("{#");
    expect(html).toMatch(/<img [^>]*alt="KeyTips[^"]*"/);
    const start = renderChapter(chapterOf("first-paper")!).map((p) => ("html" in p ? p.html : "")).join("");
    expect(start).toMatch(/data-anchor="importing"/);
    // The shortcuts chapter has a place for the generated tables.
    expect(renderChapter(chapterOf("shortcut-tables")!).some((p) => "generated" in p)).toBe(true);
  });
});

const commands: Command[] = [
  { id: "bold", label: "Bold", group: "Paper", icon: Bold, shortcut: "Mod+B", run: () => {} },
  { id: "search", label: "Search everything", group: "Go to", icon: Search, shortcut: "Mod+Shift+E", run: () => {} },
];

describe("the guide's window", () => {
  test("opens at an anchor, moves between chapters, searches, and Esc closes it", async () => {
    const user = userEvent.setup();
    let closed = 0;
    render(<GuideView open anchor="guide://keytips" commands={commands} onClose={() => { closed += 1; }} />);
    const dialog = screen.getByRole("dialog", { name: "Folio guide" });
    await waitFor(() => expect(document.getElementById("guide-keytips")).toHaveFocus());
    expect(within(dialog).getByRole("button", { name: /The window/ })).toHaveAttribute("aria-current", "page");
    expect(await axeFindings()).toEqual([]);
    await user.click(within(dialog).getByRole("button", { name: /^\d*\s*Citing$/ }));
    expect(within(dialog).getByRole("heading", { level: 1, name: "Citing" })).toBeInTheDocument();
    // A link inside the guide goes to its section in another chapter.
    await user.click(within(dialog).getAllByRole("link", { name: /Evidence/ })[0]!);
    await waitFor(() => expect(document.getElementById("guide-evidence")).toHaveFocus());
    await user.type(within(dialog).getByRole("searchbox", { name: "Search the guide" }), "checkpoint fingerprint");
    const results = within(dialog).getByRole("region", { name: "Search results" });
    expect(within(results).getByRole("status")).toHaveTextContent(/found/);
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement).toHaveClass("fo-guide-hit");
    await user.keyboard("{Enter}");
    expect(within(dialog).queryByRole("region", { name: "Search results" })).toBeNull();
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(closed).toBe(1);
  });

  test.each(["en", "es"])("every chapter passes axe (%s)", async (lang) => {
    act(() => setLocale(lang));
    const { rerender } = render(<GuideView open anchor={null} commands={commands} onClose={() => {}} />);
    for (const c of guideChapters(lang)) {
      rerender(<GuideView open anchor={c.id} commands={commands} onClose={() => {}} />);
      await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent(c.title));
      expect(await axeFindings(), `${lang}: ${c.id}`).toEqual([]);
    }
  }, 60_000);

  test("the shortcut tables come from the commands, with the student's own keys", () => {
    const mine = withCustomKeys(commands, { bold: "Mod+Shift+B" });
    render(<GuideView open anchor="shortcut-tables" commands={mine} onClose={() => {}} />);
    const tables = screen.getByTestId("guide-shortcuts");
    const paper = within(tables).getByRole("table", { name: "Paper" });
    expect(within(paper).getByRole("rowheader", { name: "Bold" }).closest("tr")).toHaveTextContent("Ctrl+Shift+B");
    const go = within(tables).getByRole("table", { name: "Go to" });
    expect(within(go).getByRole("rowheader", { name: "Search everything" }).closest("tr")).toHaveTextContent("Ctrl+Shift+E");
  });

  test("in Spanish: every chapter opens in Spanish, with no not-translated notice", async () => {
    act(() => setLocale("es"));
    const { rerender } = render(<GuideView open anchor="start-here" commands={commands} onClose={() => {}} />);
    expect(screen.getByRole("dialog", { name: "Guía de Folio" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Empieza aquí");
    expect(screen.queryByText(/no está traducido/)).toBeNull();
    rerender(<GuideView open anchor="citing" commands={commands} onClose={() => {}} />);
    await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Citar"));
    expect(screen.queryByText(/no está traducido/)).toBeNull();
    expect(screen.getByRole("article")).toHaveAttribute("lang", "es");
    rerender(<GuideView open anchor="trouble-checksum" commands={commands} onClose={() => {}} />);
    await waitFor(() => expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("Solución de problemas"));
    expect(await axeFindings()).toEqual([]);
  });
});

describe("the tour", () => {
  test("every step on a ribbon tab names a tool that is on that tab", () => {
    const dummy = { label: "x", short: "x", icon: Bold, entries: () => [] };
    const tabs = ribbonTabs({ paper: null, research: { importMenu: { menu: "import", ...dummy }, mapsMenu: { menu: "maps", ...dummy }, languageMenu: { menu: "language", ...dummy } } });
    const problems: string[] = [];
    for (const c of TOUR_CHAPTERS) {
      for (const s of c.steps) {
        for (const sel of s.targets) {
          const m = /data-id="(m:)?([a-z0-9-]+)"/i.exec(sel);
          if (!m) continue;
          const tab = tabs.find((t) => t.id === s.tab);
          if (!tab) { problems.push(`${c.id}/${s.id}: no tab ${s.tab}`); continue; }
          const items = tab.groups.flatMap((g) => g.items);
          const has = items.some((it) => (m[1] ? "menu" in it && it.menu === m[2] : "cmd" in it && it.cmd === m[2]));
          if (!has) problems.push(`${c.id}/${s.id}: ${m[1] ?? ""}${m[2]} is not on ${s.tab}`);
        }
      }
    }
    expect(problems).toEqual([]);
  });

  test("every step has its words in English and Spanish, and chapters are short", async () => {
    const { en } = await import("../../i18n/en.ts");
    const { es } = await import("../../i18n/es.ts");
    for (const c of TOUR_CHAPTERS) {
      expect(c.steps.length, c.id).toBeLessThanOrEqual(12);
      expect(en[`tour.chapter.${c.id}` as keyof typeof en], c.id).toBeTruthy();
      for (const s of c.steps) {
        for (const k of ["title", "text"]) {
          const id = `tour.${c.id}.${s.id}.${k}` as keyof typeof en;
          expect(en[id], id).toBeTruthy();
          expect(es[id], id).toBeTruthy();
        }
        // One short line.
        expect(en[`tour.${c.id}.${s.id}.text` as keyof typeof en].length, `${c.id}/${s.id}`).toBeLessThanOrEqual(130);
      }
    }
  });
});

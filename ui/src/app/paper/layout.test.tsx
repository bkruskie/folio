// Layout tools in the editor (ADR-0047): styles resolve as the export resolves them, formatting
// lands in the document as the core's contract has it and is not reported as writing, contents
// lists and cross-references follow the paper, and the menus, toolbar and dialogs work and are
// accessible.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { pendingOrigins } from "./extensions.ts";
import { resolvePage, resolveStyles, stylesCss, styleFromParagraph } from "./layout.ts";
import { clearFormatting, copyFormat, pasteFormat, refreshLayout, setBlockAttrs, setParentAttrs, targets, type LayoutStorage } from "./layoutExtensions.ts";
import { LayoutBar, countText, type View } from "./LayoutBar.tsx";
import { fitFor } from "./toolbarFit.ts";
import type { DocumentSettings } from "../../contracts/DocumentSettings";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });

const seg = (n: number) => `seg_01a232ba910774afa1d223b5757c9f${n.toString(16).padStart(2, "0")}`;
const para = (n: number, text: string, attrs: Record<string, unknown> = {}): JSONContent =>
  ({ type: "paragraph", attrs: { segmentId: seg(n), ...attrs }, content: text ? [{ type: "text", text }] : [] });
const base: DocumentSettings = { style: "apa7", title: "T", author: "A", course: "", instructor: "", date: "", running_head: null };

function make(content: JSONContent[]): Editor {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}

describe("styles and page setup", () => {
  test("resolve as the export does: Normal's changes reach every style that does not set its own", () => {
    const apa = resolveStyles(base);
    expect(apa.normal).toMatchObject({ font: "times", size: 12, line_spacing: 2, indent_first: 36 });
    expect(apa.heading1).toMatchObject({ align: "center", bold: true, indent_first: 0, keep_next: true });
    expect(apa.references).toMatchObject({ indent_left: 36, indent_first: -36 });
    const changed = resolveStyles({ ...base, layout: { page: {}, styles: { normal: { font: "arial", size: 11 }, heading1: { align: "left", color: "#7A2418" } } } });
    expect(changed.heading1).toMatchObject({ font: "arial", size: 11, align: "left", color: "#7A2418", bold: true });
    expect(changed.quote.font).toBe("arial");
    expect(resolveStyles({ ...base, style: "ieee" }).heading1.align).toBe("left");
    expect(resolvePage({ ...base, layout: { page: { size: "a4", columns: 2 }, styles: {} } })).toMatchObject({ size: "a4", columns: 2, margin_left: 72 });
    const css = stylesCss(base, ".x");
    expect(css).toContain(".x h1{");
    expect(css).toContain("line-height:2.3");
    // Wave 16: a text box's paragraphs never take the body's first-line indent (Word's way).
    expect(css).toContain(".x .fo-textbox p:not([data-style]){text-indent:0}");
    expect(styleFromParagraph({ textAlign: "right", spaceAfter: 6 }, { fontFamily: "courier", bold: true }))
      .toEqual({ align: "right", space_after: 6, font: "courier", bold: true });
  });
});

describe("formatting in the document", () => {
  test("marks and paragraph settings are stored in the core's contract and are not reported as writing", async () => {
    const e = make([para(1, "Hello world")]);
    await new Promise((r) => setTimeout(r, 0));
    e.commands.setTextSelection({ from: 1, to: 6 });
    e.chain().setMark("textStyle", { fontFamily: "arial", fontSize: 14, color: "#B42318" }).setMark("highlight", { color: "#F5DF9E" })
      .toggleMark("superscript").toggleStrike().toggleMark("smallCaps").run();
    setBlockAttrs(e, { textAlign: "justify", lineHeight: 1.5, indentFirst: -36, keepNext: true, tabs: [72] });
    expect(pendingOrigins(e)).toEqual([]);
    const p = e.getJSON().content![0]!;
    expect(p.attrs).toMatchObject({ textAlign: "justify", lineHeight: 1.5, indentFirst: -36, keepNext: true, tabs: [72] });
    const marks = p.content![0]!.marks!.map((m) => m.type).sort();
    expect(marks).toEqual(["highlight", "smallCaps", "strike", "superscript", "textStyle"]);
    expect(p.content![0]!.marks!.find((m) => m.type === "textStyle")!.attrs).toEqual({ fontFamily: "arial", fontSize: 14, color: "#B42318" });
    // Typing is still reported.
    e.commands.setTextSelection(12);
    e.commands.insertContent("!");
    expect(pendingOrigins(e).map((o) => o.origin.type)).toEqual(["typed"]);
    // Format painter: copy this look onto another paragraph; clear formatting takes it off.
    e.commands.insertContentAt(e.state.doc.content.size, para(2, "Second"));
    e.commands.setTextSelection(2);
    const f = copyFormat(e);
    const at = e.state.doc.child(0).nodeSize;
    e.commands.setTextSelection({ from: at + 1, to: at + 7 });
    pasteFormat(e, f);
    const second = e.getJSON().content![1]!;
    expect(second.attrs).toMatchObject({ textAlign: "justify", lineHeight: 1.5 });
    expect(second.content![0]!.marks!.length).toBe(5);
    clearFormatting(e);
    const cleared = e.getJSON().content![1]!;
    expect(cleared.attrs).toMatchObject({ textAlign: null, lineHeight: null });
    expect(cleared.content![0]!.marks ?? []).toEqual([]);
    // Lists take a marker style and may continue numbering.
    e.commands.setTextSelection(2);
    e.commands.toggleOrderedList();
    setParentAttrs(e, "orderedList", { listStyle: "upperRoman", continueNumbering: true });
    expect(e.getJSON().content![0]).toMatchObject({ type: "orderedList", attrs: { listStyle: "upperRoman", continueNumbering: true } });
  });

  test("contents lists and cross-references follow the paper's order and style", async () => {
    const table = (n: number, title: string): JSONContent => ({ type: "table", attrs: { segmentId: seg(n), tableTitle: title }, content: [
      { type: "tableRow", attrs: { segmentId: seg(n + 1) }, content: [{ type: "tableCell", attrs: { segmentId: seg(n + 2) }, content: [para(n + 3, "c")] }] }] });
    const e = make([
      { type: "tableOfContents", attrs: { segmentId: seg(90), kind: "tables", levels: 3, title: null } },
      { type: "heading", attrs: { segmentId: seg(1), level: 1 }, content: [{ type: "text", text: "Method" }] },
      { type: "paragraph", attrs: { segmentId: seg(2) }, content: [{ type: "text", text: "See " }, { type: "crossRef", attrs: { targetId: seg(30), show: "label" } }] },
      table(20, "First"), table(30, "Second"),
    ]);
    (e.storage as unknown as { crossRef: LayoutStorage }).crossRef.style = "apa7";
    refreshLayout(e);
    const xref = () => e.view.dom.querySelector(".fo-xref")!.textContent;
    const toc = () => [...e.view.dom.querySelectorAll(".fo-toc-entry")].map((x) => x.textContent);
    expect(xref()).toBe("Table 2");
    expect(toc()).toEqual(["Table 1. First", "Table 2. Second"]);
    expect(targets(e.state.doc, "ieee").find((t) => t.segmentId === seg(30))!.label).toBe("TABLE II");
    // Delete the first table: the reference renumbers.
    let from = 0;
    let size = 0;
    e.state.doc.forEach((n, off) => { if (n.attrs.segmentId === seg(20)) { from = off; size = n.nodeSize; } });
    e.view.dispatch(e.state.tr.delete(from, from + size));
    await waitFor(() => expect(xref()).toBe("Table 1"));
    expect(toc()).toEqual(["Table 1. Second"]);
    // The core's plain text: a cross-reference is not words.
    expect(countText(e).words).toBe(3);
  });
});

function bar(over: Partial<{ settings: DocumentSettings; onSettings: (s: DocumentSettings) => Promise<void> }> = {}) {
  const e = make([para(1, "Some words here."), para(2, "More.")]);
  const onSettings = over.onSettings ?? vi.fn(async () => {});
  const view: View = { print: true, zoom: 1, ruler: true };
  const onView = vi.fn();
  const commands = { find: vi.fn(), cite: vi.fn(), note: vi.fn(), figure: vi.fn(), comment: vi.fn(), titlePage: vi.fn(), save: vi.fn() };
  const r = render(<LayoutBar editor={e} settings={over.settings ?? base} onSettings={onSettings} view={view} onView={onView} commands={commands} />);
  return { e, r, onSettings, onView, commands };
}

describe("menus, toolbar and dialogs", () => {
  test("a menu bar like Word's, by keyboard, with no accessibility violations", async () => {
    const { r, onView, commands } = bar();
    const menubar = screen.getByRole("menubar", { name: "Paper menus" });
    const names = within(menubar).getAllByRole("menuitem").map((b) => b.textContent);
    expect(names).toEqual(["File", "Edit", "View", "Insert", "Format", "Tools"]);
    fireEvent.keyDown(screen.getByRole("menuitem", { name: "View" }), { key: "ArrowDown" });
    const menu = await screen.findByRole("menu", { name: "View" });
    expect(within(menu).getByRole("menuitemcheckbox", { name: /Print layout/ })).toHaveAttribute("aria-checked", "true");
    fireEvent.click(within(menu).getByRole("menuitemcheckbox", { name: /Web layout/ }));
    expect(onView).toHaveBeenCalledWith({ print: false, zoom: 1, ruler: true });
    fireEvent.click(screen.getByRole("menuitem", { name: "Insert" }));
    fireEvent.click(await screen.findByRole("menuitem", { name: /Footnote/ }));
    expect(commands.note).toHaveBeenCalled();
    expect(screen.getByRole("toolbar", { name: "Text and paragraph formatting" })).toBeInTheDocument();
    const res = await axe.run(r.container, { rules: { "color-contrast": { enabled: false } } });
    expect(res.violations.map((v) => v.id)).toEqual([]);
  });

  test("toolbar sets styles, typeface, size, alignment and spacing; shortcuts work", () => {
    const { e } = bar();
    e.commands.setTextSelection({ from: 1, to: 5 });
    fireEvent.change(screen.getByLabelText("Typeface"), { target: { value: "courier" } });
    fireEvent.change(screen.getByLabelText("Font size in points"), { target: { value: "13.5" } });
    fireEvent.click(screen.getByRole("button", { name: "Justify" }));
    fireEvent.change(screen.getByLabelText("Line spacing"), { target: { value: "1.15" } });
    fireEvent.change(screen.getByLabelText("Paragraph style"), { target: { value: "abstract" } });
    const p = e.getJSON().content![0]!;
    expect(p.attrs).toMatchObject({ textAlign: "justify", lineHeight: 1.15, styleId: "abstract" });
    expect(p.content![0]!.marks![0]!.attrs).toMatchObject({ fontFamily: "courier", fontSize: 13.5 });
    fireEvent.change(screen.getByLabelText("Paragraph style"), { target: { value: "heading4" } });
    expect(e.getJSON().content![0]).toMatchObject({ type: "heading", attrs: { level: 4 } });
    fireEvent.keyDown(e.view.dom, { key: "e", ctrlKey: true, shiftKey: true });
    expect(e.getJSON().content![0]!.attrs!.textAlign).toBe("center");
    fireEvent.keyDown(e.view.dom, { key: "/", ctrlKey: true });
    expect(screen.getByRole("dialog", { name: "Keyboard shortcuts" })).toBeInTheDocument();
  });

  test("page setup and styles are saved in the paper's settings; paragraph settings in the paragraph", async () => {
    const onSettings = vi.fn(async (_s: DocumentSettings) => {});
    const { e } = bar({ onSettings });
    fireEvent.click(screen.getByRole("button", { name: "Page setup" }));
    const dlg = screen.getByRole("dialog", { name: "Page setup" });
    const pa = await axe.run(dlg, { rules: { "color-contrast": { enabled: false } } });
    expect(pa.violations.map((v) => v.id)).toEqual([]);
    fireEvent.change(within(dlg).getByLabelText("Size"), { target: { value: "a4" } });
    fireEvent.change(within(dlg).getByLabelText("Orientation"), { target: { value: "landscape" } });
    fireEvent.change(within(dlg).getByLabelText("Columns"), { target: { value: "2" } });
    fireEvent.change(within(dlg).getByLabelText("Header, right"), { target: { value: "Page {page} of {pages}" } });
    fireEvent.click(within(dlg).getByLabelText(/Line numbers/));
    fireEvent.submit(dlg.querySelector("form")!);
    await waitFor(() => expect(onSettings).toHaveBeenCalled());
    expect(onSettings.mock.calls[0]![0].layout!.page).toMatchObject({ size: "a4", orientation: "landscape", columns: 2, line_numbers: true,
      header: { left: "", center: "", right: "Page {page} of {pages}" } });

    fireEvent.click(screen.getByRole("button", { name: "Styles" }));
    const st = screen.getByRole("dialog", { name: "Styles and presets" });
    fireEvent.change(within(st).getByLabelText("Style guide preset"), { target: { value: "ieee_conference" } });
    fireEvent.submit(st.querySelector("form")!);
    await waitFor(() => expect(onSettings).toHaveBeenCalledTimes(2));
    expect(onSettings.mock.calls[1]![0].layout).toMatchObject({ preset: "ieee", page: { columns: 2 } });

    e.commands.setTextSelection(2);
    fireEvent.click(screen.getByRole("button", { name: "Paragraph settings" }));
    const pd = screen.getByRole("dialog", { name: "Paragraph" });
    fireEvent.change(within(pd).getByLabelText("Space before"), { target: { value: "12" } });
    fireEvent.change(within(pd).getByLabelText("Special"), { target: { value: "hanging" } });
    fireEvent.change(within(pd).getByLabelText("Keep with next"), { target: { value: "yes" } });
    fireEvent.change(within(pd).getByLabelText("Tab stops"), { target: { value: "72, 216" } });
    const res = await axe.run(pd, { rules: { "color-contrast": { enabled: false } } });
    expect(res.violations.map((v) => v.id)).toEqual([]);
    fireEvent.submit(pd.querySelector("form")!);
    expect(e.getJSON().content![0]!.attrs).toMatchObject({ spaceBefore: 12, indentFirst: -36, keepNext: true, tabs: [72, 216] });
  });

  test("links, bookmarks, cross-references, symbols and the word count", () => {
    const { e } = bar();
    e.commands.setTextSelection(2);
    fireEvent.click(screen.getByRole("menuitem", { name: "Insert" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Bookmark/ }));
    fireEvent.change(screen.getByLabelText(/Name/), { target: { value: "key-point" } });
    fireEvent.submit(screen.getByRole("dialog", { name: "Bookmark this passage" }).querySelector("form")!);
    expect(e.getJSON().content![0]!.attrs!.bookmark).toBe("key-point");
    e.commands.setTextSelection({ from: 1, to: 5 });
    fireEvent.keyDown(e.view.dom, { key: "k", ctrlKey: true });
    const ld = screen.getByRole("dialog", { name: "Link" });
    fireEvent.change(within(ld).getByLabelText("Address"), { target: { value: "javascript:alert(1)" } });
    fireEvent.submit(ld.querySelector("form")!);
    expect(within(ld).getByRole("alert")).toHaveTextContent(/https/);
    fireEvent.change(within(ld).getByLabelText("Address"), { target: { value: "https://example.org" } });
    fireEvent.submit(ld.querySelector("form")!);
    expect(JSON.stringify(e.getJSON())).toContain("\"href\":\"https://example.org\"");
    const at = e.state.doc.child(0).nodeSize + 2;
    e.commands.setTextSelection(at);
    fireEvent.click(screen.getByRole("menuitem", { name: "Insert" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Cross-reference/ }));
    fireEvent.submit(screen.getByRole("dialog", { name: "Cross-reference" }).querySelector("form")!);
    expect(JSON.stringify(e.getJSON())).toContain(`"targetId":"${seg(1)}"`);
    fireEvent.click(screen.getByRole("menuitem", { name: "Insert" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Symbol/ }));
    fireEvent.click(screen.getByRole("button", { name: /Insert § / }));
    expect(e.state.doc.textContent).toContain("§");
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Tools" }));
    fireEvent.click(screen.getByRole("menuitem", { name: /Word count/ }));
    const wc = screen.getByRole("dialog", { name: "Word count" });
    expect(within(wc).getByText("Words (text, without references)").nextSibling).toHaveTextContent(String(countText(e).words));
    expect(countText(e).words).toBeGreaterThanOrEqual(4);
  });
});

describe("table titles in the editor", () => {
  const table = (seg: string, title: string | null): JSONContent => ({
    type: "table", attrs: { segmentId: seg, tableTitle: title },
    content: [{ type: "tableRow", content: [{ type: "tableCell", content: [{ type: "paragraph", content: [{ type: "text", text: "x" }] }] }] }],
  });
  test("a titled table shows its label and title above it, numbered as the export numbers tables", () => {
    const e = make([table("seg_01a232ba910774afa1d223b5757c0a01", null), table("seg_01a232ba910774afa1d223b5757c0a02", "Days, observed and fitted")]);
    const shown = [...e.view.dom.querySelectorAll(".fo-table-title")].map((d) => d.textContent);
    // The untitled table counts but prints no label (as in DOCX/PDF/HTML).
    expect(shown).toEqual(["Table 2Days, observed and fitted"]);
    // Drawn only: the title is not part of the paper's text.
    expect(e.state.doc.textContent).not.toContain("Days, observed");
  });
});

describe("breaks and contents inserted from the menus", () => {
  test("typing after a section break, a page break or a contents list never replaces it", async () => {
    const { insertBlockAtCaret } = await import("./mathcode.ts");
    for (const [type, attrs] of [["sectionBreak", { kind: "continuous", setup: null }], ["pageBreak", {}], ["tableOfContents", { kind: "contents", levels: 3, title: null }]] as const) {
      const e = make([para(1, "The end of a section.")]);
      e.commands.setTextSelection(1 + "The end of a section.".length);
      insertBlockAtCaret(e, type, attrs);
      e.commands.insertContent("Next");
      const kinds = (e.getJSON().content ?? []).map((n) => n.type);
      expect(kinds, type).toEqual(["paragraph", type, "paragraph"]);
      expect(e.state.doc.lastChild?.textContent).toBe("Next");
    }
  });
});

describe("toolbar fit", () => {
  test("a wide bar shows every word; a narrower one folds the less used tools, then every tool, to icons", () => {
    expect(fitFor(1400)).toBe("full");
    expect(fitFor(1180)).toBe("full");
    expect(fitFor(1179)).toBe("compact");
    expect(fitFor(620)).toBe("compact");
    expect(fitFor(619)).toBe("icons");
    // Not measured yet (hidden, or no layout as in tests): every word shows.
    expect(fitFor(0)).toBe("full");
  });

  test("folded tools keep their names: every format-bar button is named", () => {
    const { r } = bar();
    const toolbar = r.getByRole("toolbar", { name: "Text and paragraph formatting" });
    const unnamed = [...toolbar.querySelectorAll("button")].filter((b) => !b.getAttribute("aria-label") && !b.textContent?.trim());
    expect(unnamed).toHaveLength(0);
    // Icon-only tools show their name as a tooltip on hover and on keyboard focus.
    expect(within(toolbar).getByRole("button", { name: "Bold" }).getAttribute("data-tip")).toMatch(/^Bold \(/);
  });
});

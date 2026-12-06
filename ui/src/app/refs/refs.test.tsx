// Endnotes, the index, hyphenation and their ribbon tools (ADR-0072): notes numbered apart and
// listed at the end of the paper, converted both ways in one undoable step; index entries
// marked after the selected words and listed alphabetically with live pages; hyphenation in the
// paper's language; the dialogs save through the paper's settings and pass axe.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "../paper/Paper.tsx";
import { pagesKey } from "../paper/pagination.ts";
import { publishPaper, type PaperChrome } from "../chrome/paperBridge.ts";
import { ribbonTabs } from "../chrome/ribbonTabs.tsx";
import { paperCommands } from "../chrome/paperCommands.ts";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import { convertNotes, formatNumber, goToNote, insertNote, noteSetup, notesIn, setNoteSetup, withNotes } from "./notes.ts";
import { cleanTerm, entryProblem, indexLetter, indexLines, insertIndex, markEntry, pageRanges, trimmedSelection } from "./indexing.ts";
import { applyHyphenation, hyphenationOf, languageName, paperLang, pdfHyphenates, toggleParagraphHyphenation, withHyphenation, withLanguage } from "./hyphenation.ts";
import { endnoteGroups } from "./notes.ts";
import { RefsDialogs, openRefsDialog } from "./RefsDialogs.tsx";
import { canUndoDelete, forgetDeleted, paperEdited, redoDelete, rememberDeleted, undoDelete, type Step } from "../comments/undo.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  Range.prototype.getBoundingClientRect = () => ({ x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) }) as DOMRect;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; publishPaper(null); forgetDeleted(); document.body.replaceChildren(); });

const seg = (n: number) => `seg_01a232ba910774afa1d223b5757c9f${n.toString(16).padStart(2, "0")}`;
const text = (t: string): JSONContent => ({ type: "text", text: t });
const note = (id: string, words: string, kind: string | null = null): JSONContent => ({ type: "footnote", attrs: { id, text: words, kind } });
const para = (n: number, content: JSONContent[]): JSONContent => ({ type: "paragraph", attrs: { segmentId: seg(n) }, content });
const base: DocumentSettings = { style: "chicago17", title: "T", author: "A", course: "", instructor: "", date: "", running_head: null };

function make(content: JSONContent[]): Editor {
  const element = document.createElement("div");
  document.body.appendChild(element);
  const e = new Editor({ element, extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}

describe("endnotes", () => {
  test("numbers in Word's formats, and settings keep only what differs from Word's defaults", () => {
    expect([1, 4, 9, 14, 40].map((n) => formatNumber(n, "lower_roman"))).toEqual(["i", "iv", "ix", "xiv", "xl"]);
    expect(formatNumber(27, "upper_letter")).toBe("AA");
    expect(formatNumber(3, "decimal")).toBe("3");
    expect(noteSetup(base)).toEqual({ footnotes: "decimal", endnotes: "lower_roman", place: "before_references" });
    const s = withNotes(base, { footnotes: "decimal", endnotes: "decimal", place: "end_of_document" });
    expect(s.layout?.notes).toEqual({ endnote_format: "decimal", endnote_place: "end_of_document" });
    expect(withNotes(s, noteSetup(base)).layout?.notes).toBeUndefined();
  });

  test("an endnote is a note of kind endnote, numbered apart and listed after the paper's last line", () => {
    const e = make([para(1, [text("Leaves are green."), note("fn_1", "A footnote.")]), para(2, [text("Roots drink.")])]);
    e.commands.setTextSelection(12);
    expect(insertNote(e, "endnote", "  Chlorophyll reflects green light. ")).toBe(true);
    e.commands.setTextSelection(e.state.doc.content.size - 1);
    insertNote(e, "endnote", "Water moves up the xylem.");
    const notes = notesIn(e.state.doc).map((n) => [n.kind, n.n, n.node.attrs.text]);
    expect(notes).toEqual([["endnote", 1, "Chlorophyll reflects green light."], ["footnote", 1, "A footnote."], ["endnote", 2, "Water moves up the xylem."]]);
    const first = (e.getJSON().content![0]!.content ?? []) as JSONContent[];
    expect(first.find((c) => c.type === "footnote" && c.attrs?.kind === "endnote")?.attrs).toMatchObject({ kind: "endnote" });
    const list = e.view.dom.querySelector(".fo-endnotes")!;
    expect(list.getAttribute("aria-label")).toBe("The paper's endnotes");
    expect(list.querySelector(".fo-endnotes-title")!.textContent).toContain("Endnotes"); // the paper has a footnote too
    expect([...list.querySelectorAll("li")].map((li) => li.textContent)).toEqual(["i. Chlorophyll reflects green light.", "ii. Water moves up the xylem."]);
    expect(e.view.dom.querySelectorAll("sup.fo-en")).toHaveLength(2);
    // The numbering follows the settings; the marks' counter style too.
    setNoteSetup(e, { footnotes: "lower_letter", endnotes: "decimal", place: "end_of_document" });
    expect([...e.view.dom.querySelectorAll(".fo-endnotes li button")].map((b) => b.textContent)).toEqual(["1.", "2."]);
    expect((e.view.dom as HTMLElement).style.getPropertyValue("--fo-en-style")).toBe("decimal");
    expect((e.view.dom as HTMLElement).style.getPropertyValue("--fo-fn-style")).toBe("lower-alpha");
    expect(e.view.dom.querySelector(".fo-endnotes-where")!.textContent).toBe("Printed after the references");
    // Clicking an endnote goes to its mark.
    fireEvent.click(e.view.dom.querySelector(".fo-endnotes li:last-child button")!);
    expect(e.state.selection.from).toBe(notesIn(e.state.doc).at(-1)!.pos);
  });

  test("converting changes only the kind, all at once or one note, in one undoable step", () => {
    const e = make([para(1, [text("A"), note("fn_1", "one"), text("B"), note("fn_2", "two", "endnote"), text("C"), note("fn_3", "three")])]);
    expect(convertNotes(e, "swap")).toBe(3);
    expect(notesIn(e.state.doc).map((n) => n.kind)).toEqual(["endnote", "footnote", "endnote"]);
    e.commands.undo();
    expect(notesIn(e.state.doc).map((n) => n.kind)).toEqual(["footnote", "endnote", "footnote"]);
    expect(convertNotes(e, "toEnd")).toBe(2);
    expect(convertNotes(e, "toEnd")).toBe(0);
    const second = notesIn(e.state.doc)[1]!;
    expect(convertNotes(e, "swap", second.pos)).toBe(1);
    expect(notesIn(e.state.doc).map((n) => [n.kind, n.node.attrs.id, n.node.attrs.text])).toEqual([["endnote", "fn_1", "one"], ["footnote", "fn_2", "two"], ["endnote", "fn_3", "three"]]);
    // Next and previous by kind.
    e.commands.setTextSelection(1);
    expect(goToNote(e, "endnote", 1)).toBe(true);
    expect(e.state.selection.from).toBe(notesIn(e.state.doc)[0]!.pos);
    expect(goToNote(e, "endnote", 1)).toBe(true);
    expect(e.state.selection.from).toBe(notesIn(e.state.doc)[2]!.pos);
    expect(goToNote(e, "endnote", 1)).toBe(false);
    expect(goToNote(e, "footnote", -1)).toBe(true);
    expect(e.state.selection.from).toBe(notesIn(e.state.doc)[1]!.pos);
  });
});

describe("index", () => {
  test("entries are checked, marked after the words (or everywhere), and listed as the export lists them", () => {
    expect(entryProblem(" ", "")).toBe("Write the main entry.");
    expect(entryProblem("A: B", "")).toMatch(/colon/);
    expect(entryProblem("A", "x".repeat(201))).toMatch(/200/);
    expect(entryProblem("Photosynthesis", "light")).toBeNull();
    const e = make([para(1, [text("Photosynthesis feeds plants. Chlorophyll helps photosynthesis.")]), para(2, [text("Photosynthesis again.")])]);
    e.commands.setTextSelection({ from: 1, to: 15 });
    expect(markEntry(e, "Photosynthesis", null, false)).toBe(1);
    const atoms = () => { const out: { pos: number; term: string; sub: unknown }[] = []; e.state.doc.descendants((n, pos) => { if (n.type.name === "indexEntry") out.push({ pos, term: n.attrs.term, sub: n.attrs.sub }); }); return out; };
    expect(atoms()).toEqual([{ pos: 15, term: "Photosynthesis", sub: null }]);
    expect(e.state.doc.textContent).toBe("Photosynthesis feeds plants. Chlorophyll helps photosynthesis.Photosynthesis again."); // no text of its own
    // Mark all: every place the same words appear (case as typed).
    const from = e.state.doc.textContent.indexOf("Chlorophyll") + 2;
    e.commands.setTextSelection({ from, to: from + "Chlorophyll".length });
    expect(markEntry(e, "chlorophyll", "pigments", true)).toBe(1);
    const p2 = (() => { let at = 0; e.state.doc.descendants((n, pos) => { if (n.attrs.segmentId === seg(2)) at = pos; }); return at; })();
    e.commands.setTextSelection({ from: p2 + 1, to: p2 + 15 });
    // Case ignored (wave 16): "photosynthesis." in the first passage is marked too.
    expect(markEntry(e, "Photosynthesis", null, true)).toBe(3);
    const lines = indexLines(e.state.doc).map((l) => [l.term, l.sub, l.positions.length]);
    expect(lines).toEqual([["chlorophyll", null, 0], ["chlorophyll", "pigments", 1], ["Photosynthesis", null, 4]]);
    // The marks are in the saved document (the core's contract).
    expect(JSON.stringify(e.getJSON())).toContain('"type":"indexEntry","attrs":{"term":"chlorophyll","sub":"pigments","see":null}');
  });

  test("a selection's spaces and punctuation stay out of the entry; punctuation alone is refused; Mark all ignores case, keeps the typed term, matches whole words", () => {
    expect(cleanTerm("  heat. ")).toBe("heat");
    expect(cleanTerm("\u201cUrban heat\u201d,")).toBe("Urban heat");
    expect(cleanTerm("C++")).toBe("C++");
    expect(entryProblem(".", "")).toBe("An index entry needs words, not only punctuation or spaces.");
    expect(entryProblem("—", "")).toMatch(/only punctuation/);
    expect(entryProblem("Heat", "…")).toMatch(/only punctuation/);
    const e = make([para(1, [text("Heat rises. The heat island heats streets; heat.")])]);
    // "heat." selected with its full stop: the entry follows "heat", not the stop.
    const at = e.state.doc.textContent.lastIndexOf("heat.") + 1;
    const sel = trimmedSelection(e.state.doc, at, at + 5);
    expect(sel).toMatchObject({ from: at, to: at + 4, words: "heat" });
    e.commands.setTextSelection({ from: at, to: at + 5 });
    // The term is shown as typed ("Heat"); every "heat" in any case is marked, but not "heats".
    expect(markEntry(e, "Heat", null, true)).toBe(3);
    const marks: { pos: number; term: string }[] = [];
    e.state.doc.descendants((n, pos) => { if (n.type.name === "indexEntry") marks.push({ pos, term: n.attrs.term }); });
    expect(marks.map((m) => m.term)).toEqual(["Heat", "Heat", "Heat"]);
    const words = e.state.doc.textBetween(0, e.state.doc.content.size, "", "|");
    expect(words).toBe("Heat| rises. The heat| island heats streets; heat|.");
    expect(indexLines(e.state.doc).map((l) => l.term)).toEqual(["Heat"]);
  });

  test("an index block lists the entries with live pages in print layout and a dash without pages", () => {
    const e = make([para(1, [text("Alpha"), { type: "indexEntry", attrs: { term: "Alpha", sub: null } }, text(" first.")]),
      para(2, [text("Beta"), { type: "indexEntry", attrs: { term: "Beta", sub: null } }, { type: "indexEntry", attrs: { term: "Alpha", sub: "second" } }, text(" second.")]),
      { type: "tableOfContents", attrs: { segmentId: seg(3), kind: "index", levels: 3, title: null } }]);
    const box = () => e.view.dom.querySelector("nav.fo-index")!;
    expect(box().getAttribute("aria-label")).toBe("Index");
    expect([...box().querySelectorAll(".fo-index-entry")].map((p) => p.textContent)).toEqual(["Alpha, –", "second, –", "Beta, –"]);
    // Pages arrive from the live pagination: the second passage starts page 3.
    act(() => { e.view.dispatch(e.state.tr.setMeta(pagesKey, { on: true, columns: 1, starts: [
      { number: "2", segment_id: seg(1), at: 0, after: false, columns: 1 }, { number: "3", segment_id: seg(2), at: 0, after: false, columns: 1 }] })); });
    expect([...box().querySelectorAll(".fo-index-entry")].map((p) => p.textContent)).toEqual(["Alpha, 2", "second, 3", "Beta, 3"]);
    expect(box().querySelector("[data-sub]")!.textContent).toBe("second, 3");
  });
});

describe("hyphenation", () => {
  test("the paper hyphenates in its language; a paragraph can refuse; settings hold only Automatic", () => {
    const e = make([para(1, [text("One")]), para(2, [text("Two")])]);
    applyHyphenation(e, "automatic", paperLang("uk"));
    expect(e.view.dom.getAttribute("data-hyphenate")).toBe("automatic");
    expect(e.view.dom.getAttribute("lang")).toBe("en-GB");
    expect(paperLang(null)).toBe("en");
    e.commands.setTextSelection(2);
    expect(toggleParagraphHyphenation(e)).toBe(true);
    expect(e.getJSON().content![0]!.attrs).toMatchObject({ noHyphen: true });
    expect(e.view.dom.querySelector("p[data-nohyphen]")!.textContent).toBe("One");
    expect(toggleParagraphHyphenation(e)).toBe(false);
    expect(e.getJSON().content![0]!.attrs!.noHyphen).toBeNull();
    const on = withHyphenation(base, "automatic");
    expect(hyphenationOf(on)).toBe("automatic");
    expect(withHyphenation(on, "none").layout?.hyphenation).toBeUndefined();
  });
});

function chrome(e: Editor, settings: DocumentSettings, onSettings = vi.fn(async (_s: DocumentSettings) => {})): PaperChrome {
  return {
    editor: e as never, documentId: "doc_1", name: "Paper", settings, onSettings, view: { print: true, zoom: 1, ruler: false }, onView: () => {},
    readOnly: false, panel: null, setPanel: () => {}, writing: false, synonyms: false, painter: false, applyPainter: () => {},
    act: { find() {}, cite() {}, note() {}, figure() {}, comment() {}, titlePage() {}, save() {}, dialog() {}, font() {}, writingSettings() {}, equation() {}, equationInline() {}, equationRef() {}, code() {}, formula() {} },
  };
}

describe("ribbon and dialogs", () => {
  test("References has Insert Endnote, the ↘ dialog and Next ▾, and an Index group; Layout has Hyphenation ▾", () => {
    const e = make([para(1, [text("Hi")])]);
    const tabs = ribbonTabs({ paper: chrome(e, base), research: {} });
    const refs = tabs.find((t) => t.id === "references")!;
    const notes = refs.groups.find((g) => g.id === "footnotes")!;
    expect(notes.launcher?.cmd).toBe("p-notes-dialog");
    expect(notes.items.map((i) => ("cmd" in i ? i.cmd : "menu" in i ? i.menu : ""))).toEqual(["p-footnote", "p-endnote", "nextNote"]);
    expect(refs.groups.find((g) => g.id === "index")!.items.map((i) => ("cmd" in i ? i.cmd : ""))).toEqual(["p-mark-entry", "p-insert-index", "p-update-index"]);
    const setup = tabs.find((t) => t.id === "layout")!.groups.find((g) => g.id === "setup")!;
    const hy = setup.items.find((i) => "menu" in i && i.menu === "hyphenation") as { entries: () => { label: string; checked?: boolean; disabled?: boolean }[] };
    expect(hy.entries().map((x) => x.label)).toEqual(["None", "Automatic", "", "Don't hyphenate this paragraph", "", "Hyphenation options", "The PDF hyphenates in English (as the writing check reads it)"]);
    expect(hy.entries()[0]!.checked).toBe(true);
    // Every tool is a command with a reason when it cannot run; the comment tools have keys.
    const cmds = paperCommands(chrome(e, base));
    for (const id of ["p-endnote", "p-notes-dialog", "p-mark-entry", "p-insert-index", "p-update-index", "p-hyph-none", "p-hyph-automatic", "p-hyph-para", "p-hyph-options"]) expect(cmds.some((c) => c.id === id)).toBe(true);
    expect(cmds.find((c) => c.id === "p-update-index")!.unavailable).toBe("This paper has no index yet. Insert one first.");
    expect(Object.fromEntries(cmds.filter((c) => c.id.startsWith("p-comment-") || ["p-footnote", "p-endnote", "p-mark-entry"].includes(c.id)).map((c) => [c.id, c.shortcut])))
      .toEqual({ "p-footnote": "Mod+Alt+F", "p-endnote": "Mod+Alt+D", "p-mark-entry": "Alt+Shift+X", "p-comment-delete": "Alt+Delete", "p-comment-prev": "Alt+PageUp", "p-comment-next": "Alt+PageDown" });
    const none = paperCommands(null).find((c) => c.id === "p-endnote")!;
    expect(none.unavailable).toBeTruthy();
    // Insert Index (from its dialog) adds the block; Update Index is then available.
    insertIndex(e);
    expect(paperCommands(chrome(e, base)).find((c) => c.id === "p-update-index")!.unavailable).toBeUndefined();
  });

  test("Footnote and Endnote saves numbering and place, converts notes, and passes axe", async () => {
    const e = make([para(1, [text("A"), note("fn_1", "one"), text("B")])]);
    const onSettings = vi.fn(async (_s: DocumentSettings) => {});
    publishPaper(chrome(e, base, onSettings));
    const { container } = render(<RefsDialogs />);
    act(() => openRefsDialog("notes"));
    const dlg = await screen.findByRole("dialog", { name: "Footnote and Endnote" });
    expect(within(dlg).getByText("This paper has 1 footnote and no endnotes.", { exact: false })).toBeTruthy();
    fireEvent.click(within(dlg).getByRole("button", { name: "All footnotes to endnotes" }));
    expect(notesIn(e.state.doc)[0]!.kind).toBe("endnote");
    fireEvent.change(within(dlg).getByRole("combobox", { name: "Where endnotes go" }), { target: { value: "end_of_document" } });
    expect((within(dlg).getByRole("combobox", { name: "Footnote numbering" }) as HTMLSelectElement).value).toBe("decimal");
    fireEvent.change(within(dlg).getByRole("combobox", { name: "Endnote numbering" }), { target: { value: "upper_roman" } });
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(within(dlg).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(onSettings).toHaveBeenCalled());
    expect(onSettings.mock.calls[0]![0].layout?.notes).toEqual({ endnote_format: "upper_roman", endnote_place: "end_of_document" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  test("Insert endnote and Mark Index Entry work from their dialogs", async () => {
    const e = make([para(1, [text("Stomata open by day.")])]);
    publishPaper(chrome(e, base));
    render(<RefsDialogs />);
    e.commands.setTextSelection(8);
    act(() => openRefsDialog("endnote"));
    let dlg = await screen.findByRole("dialog", { name: "Insert endnote" });
    fireEvent.change(within(dlg).getByRole("textbox", { name: /Note text/ }), { target: { value: "Guard cells swell." } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Insert" }));
    await waitFor(() => expect(notesIn(e.state.doc).map((n) => [n.kind, n.node.attrs.text])).toEqual([["endnote", "Guard cells swell."]]));
    e.commands.setTextSelection({ from: 1, to: 8 });
    act(() => openRefsDialog("mark"));
    dlg = await screen.findByRole("dialog", { name: "Mark Index Entry" });
    expect((within(dlg).getByRole("textbox", { name: "Main entry" }) as HTMLInputElement).value).toBe("Stomata");
    fireEvent.change(within(dlg).getByRole("textbox", { name: "Subentry (optional)" }), { target: { value: "opening: day" } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Mark" }));
    expect(within(dlg).getByRole("alert").textContent).toMatch(/colon/);
    fireEvent.change(within(dlg).getByRole("textbox", { name: "Subentry (optional)" }), { target: { value: "opening" } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Mark" }));
    await waitFor(() => expect(indexLines(e.state.doc).map((l) => [l.term, l.sub])).toEqual([["Stomata", null], ["Stomata", "opening"]]));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // Only the full stop selected: the dialog says an entry needs words, and marks nothing.
    let dot = -1;
    e.state.doc.descendants((n, pos) => { if (dot < 0 && n.isText && n.text?.includes(".")) dot = pos + n.text.indexOf("."); });
    e.commands.setTextSelection({ from: dot, to: dot + 1 });
    act(() => openRefsDialog("mark"));
    dlg = await screen.findByRole("dialog", { name: "Mark Index Entry" });
    expect((within(dlg).getByRole("textbox", { name: "Main entry" }) as HTMLInputElement).value).toBe("");
    fireEvent.click(within(dlg).getByRole("button", { name: "Mark" }));
    expect(within(dlg).getByRole("alert").textContent).toBe("An index entry needs words, not only punctuation or spaces.");
    expect(indexLines(e.state.doc)).toHaveLength(2);
  });
});

describe("wave 17: endnotes per section, index layout and See, hyphenation options (ADR-0076)", () => {
  const sectionBreak = (n: number): JSONContent => ({ type: "sectionBreak", attrs: { segmentId: seg(n), kind: "nextPage", setup: null } });

  test("End of each section lists each section's endnotes before its break, the last after the last line", () => {
    const e = make([para(1, [text("One"), note("fn_1", "First.", "endnote")]), sectionBreak(2), para(3, [text("Two")]), sectionBreak(4),
      para(5, [text("Three"), note("fn_2", "Second.", "endnote"), note("fn_3", "Third.", "endnote")])]);
    expect(endnoteGroups(e.state.doc, "before_references").map((g) => g.notes.length)).toEqual([3]);
    expect(endnoteGroups(e.state.doc, "end_of_section").map((g) => [g.notes.map((n) => n.node.attrs.text), g.last])).toEqual([[["First."], false], [["Second.", "Third."], true]]);
    setNoteSetup(e, { footnotes: "decimal", endnotes: "lower_roman", place: "end_of_section" });
    const lists = [...e.view.dom.querySelectorAll(".fo-endnotes")];
    expect(lists).toHaveLength(2);
    expect(lists[0]!.classList.contains("fo-endnotes-section")).toBe(true);
    // The first list sits before the first section break; numbering runs on (i, then ii, iii).
    const brk = e.view.dom.querySelector(".fo-sectionbreak")!;
    expect(lists[0]!.compareDocumentPosition(brk) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect([...lists[1]!.querySelectorAll("li")].map((li) => li.textContent)).toEqual(["ii. Second.", "iii. Third."]);
    expect(lists[0]!.querySelector(".fo-endnotes-where")!.textContent).toBe("Printed at the end of this section");
    expect(withNotes(base, { footnotes: "decimal", endnotes: "lower_roman", place: "end_of_section" }).layout?.notes).toEqual({ endnote_place: "end_of_section" });
  });

  test("the index dialog sets columns and letter headings; pages in a row print as a range; See entries", async () => {
    expect(pageRanges(["1", "2", "3", "5", "7", "8", "iv"])).toEqual(["1\u20133", "5", "7\u20138", "iv"]);
    expect([indexLetter("Ética"), indexLetter("3D"), indexLetter("algae")]).toEqual(["E", "#", "A"]);
    const e = make([para(1, [text("Algae"), { type: "indexEntry", attrs: { term: "Algae", sub: null } }, text(" and energy grow.")])]);
    publishPaper(chrome(e, base));
    const { container } = render(<RefsDialogs />);
    // Mark Entry with a cross-reference: "Energy. See Light".
    const at = e.state.doc.textContent.indexOf("energy") + 1;
    e.commands.setTextSelection({ from: at + 1, to: at + 7 });
    act(() => openRefsDialog("mark"));
    let dlg = await screen.findByRole("dialog", { name: "Mark Index Entry" });
    fireEvent.change(within(dlg).getByRole("textbox", { name: "Main entry" }), { target: { value: "Energy" } });
    const seeBox = within(dlg).getByRole("textbox", { name: "Entry the cross-reference points to" }) as HTMLInputElement;
    expect(seeBox.disabled).toBe(true);
    fireEvent.click(within(dlg).getByRole("radio", { name: /Cross-reference/ }));
    fireEvent.click(within(dlg).getByRole("button", { name: "Mark" }));
    expect(within(dlg).getByRole("alert").textContent).toBe("Write the entry the cross-reference points to.");
    fireEvent.change(seeBox, { target: { value: "Light" } });
    fireEvent.click(within(dlg).getByRole("button", { name: "Mark" }));
    await waitFor(() => expect(indexLines(e.state.doc).map((l) => [l.term, l.see, l.positions.length])).toEqual([["Algae", [], 1], ["Energy", ["Light"], 0]]));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    // Insert Index opens its dialog: two columns with letter headings.
    e.commands.setTextSelection(e.state.doc.content.size - 1);
    act(() => openRefsDialog("index"));
    dlg = await screen.findByRole("dialog", { name: "Index" });
    fireEvent.change(within(dlg).getByRole("combobox", { name: "Columns" }), { target: { value: "2" } });
    fireEvent.click(within(dlg).getByRole("checkbox", { name: "Letter headings (A, B, C…)" }));
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(within(dlg).getByRole("button", { name: "Insert" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const box = () => e.view.dom.querySelector("nav.fo-index")!;
    expect(box().getAttribute("data-columns")).toBe("2");
    expect([...box().querySelectorAll(".fo-index-letter, .fo-index-entry")].map((p) => p.textContent)).toEqual(["A", "Algae, –", "E", "Energy. See Light"]);
    expect(JSON.stringify(e.getJSON())).toContain('"kind":"index","levels":3,"title":null,"columns":2,"letters":true');
    // Opened again, it changes the index that is there (one column, no headings).
    act(() => openRefsDialog("index"));
    dlg = await screen.findByRole("dialog", { name: "Index" });
    expect(within(dlg).getByText("This paper has an index. OK sets it out as chosen here.")).toBeTruthy();
    fireEvent.change(within(dlg).getByRole("combobox", { name: "Columns" }), { target: { value: "1" } });
    fireEvent.click(within(dlg).getByRole("checkbox", { name: "Letter headings (A, B, C…)" }));
    fireEvent.click(within(dlg).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(box().getAttribute("data-columns")).toBe("1"));
    expect(box().querySelector(".fo-index-letter")).toBeNull();
  });

  test("Hyphenation options save Automatic and the paper's language and say what the PDF can hyphenate", async () => {
    expect([pdfHyphenates(""), pdfHyphenates("en-GB"), pdfHyphenates("es"), pdfHyphenates("fr")]).toEqual([true, true, true, false]);
    expect(languageName("es")).toBe("Spanish");
    expect(languageName("en-AU")).toBe("en-AU");
    expect(withLanguage(withLanguage(base, "es"), "").layout?.language).toBeUndefined();
    const e = make([para(1, [text("Hola")])]);
    const onSettings = vi.fn(async (_s: DocumentSettings) => {});
    publishPaper(chrome(e, base, onSettings));
    const { container } = render(<RefsDialogs />);
    act(() => openRefsDialog("hyph"));
    const dlg = await screen.findByRole("dialog", { name: "Hyphenation options" });
    fireEvent.click(within(dlg).getByRole("checkbox", { name: "Hyphenate the paper automatically" }));
    const lang = within(dlg).getByRole("combobox", { name: "Language of the paper" });
    fireEvent.change(lang, { target: { value: "fr" } });
    expect(within(dlg).getByRole("status").textContent).toContain("The PDF has no hyphenation patterns for French");
    fireEvent.change(lang, { target: { value: "es" } });
    expect(within(dlg).getByRole("status").textContent).toContain("The PDF hyphenates in Spanish");
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(within(dlg).getByRole("button", { name: "Apply" }));
    await waitFor(() => expect(onSettings).toHaveBeenCalled());
    expect(onSettings.mock.calls[0]![0].layout).toMatchObject({ hyphenation: "automatic", language: "es" });
  });
});

describe("undo after deleting a comment", () => {
  test("Undo brings it back only while it was the last thing done; Redo deletes it again", async () => {
    const log: string[] = [];
    const del: Step = async () => { log.push("delete"); return back; };
    const back: Step = async () => { log.push("restore"); return del; };
    rememberDeleted(back);
    expect(canUndoDelete()).toBe(true);
    expect(undoDelete()).toBe(true);
    await waitFor(() => expect(log).toEqual(["restore"]));
    expect(undoDelete()).toBe(false);
    expect(redoDelete()).toBe(true);
    await waitFor(() => expect(log).toEqual(["restore", "delete"]));
    await waitFor(() => expect(canUndoDelete()).toBe(true));
    paperEdited();
    expect(undoDelete()).toBe(false);
    expect(log).toEqual(["restore", "delete"]);
  });
});

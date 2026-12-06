// Insert › Picture › From a file, Insert › Text box, References › Insert caption and Picture
// Format › Arrange (ADR-0074), against a real editor and fake cores.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { drawCaption } from "./review.ts";
import { pendingOrigins } from "./extensions.ts";
import { insertPlacement } from "./FigurePicker.tsx";
import { CaptionDialog } from "./CaptionDialog.tsx";
import { AltTextDialog, CreditDialog } from "./FigureDialogs.tsx";
import { FigurePicker } from "./FigurePicker.tsx";
import type { ImageStorage } from "./review.ts";
import { arrangePicture, captionLabelAt, captionTargets, insertTextBox, selectedPicture, setCaption } from "./insertObjects.ts";
import { contextual } from "../chrome/contextTabs.tsx";
import { paperCommands } from "../chrome/paperCommands.ts";
import { ribbonTabs } from "../chrome/ribbonTabs.tsx";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import type { FigureCaption, Placement } from "../../data/review.ts";
import { documentsFrom } from "../../data/documents.ts";
import type { CoreTransport, PictureImported } from "../../data/transport.ts";
import { subscription } from "../../data/transport.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});
let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });

const id = (n: number) => `seg_01a232ba910774afa1d223b5757c${String(n).padStart(4, "0")}`;
const ASSET = "ast_01a232ba910774afa1d223b5757c9fff";
const para = (n: number, text: string): JSONContent => ({ type: "paragraph", attrs: { segmentId: id(n) }, content: [{ type: "text", text }] });
const pic = (n: number, extra: Record<string, unknown> = {}): JSONContent => ({ type: "image", attrs: { segmentId: id(n), assetId: ASSET, alt: "Harbour", ...extra } });
const table = (n: number, title: string | null): JSONContent => ({ type: "table", attrs: { segmentId: id(n), tableTitle: title }, content: [
  { type: "tableRow", attrs: { segmentId: id(n + 1) }, content: [{ type: "tableCell", attrs: { segmentId: id(n + 2) }, content: [para(n + 3, "cell")] }] }] });
function editor(content: JSONContent[]): Editor {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}
const posOf = (e: Editor, type: string, nth = 0) => {
  let at = -1, k = 0;
  e.state.doc.descendants((n, p) => { if (at < 0 && n.type.name === type) { if (k === nth) at = p; k += 1; } return at < 0; });
  return at;
};

describe("text boxes", () => {
  test("go after the cursor's paragraph with the cursor inside, and typing there is recorded as typing", () => {
    const e = editor([para(1, "Before."), para(2, "After.")]);
    e.commands.setTextSelection(3);
    expect(insertTextBox(e)).toBe(true);
    const json = e.getJSON();
    expect(json.content?.map((b) => b.type)).toEqual(["paragraph", "textBox", "paragraph"]);
    e.commands.insertContent("Key term");
    const box = e.getJSON().content![1]! as JSONContent;
    expect(box.content?.[0]?.content?.[0]?.text).toBe("Key term");
    const inner = box.content![0]!.attrs!.segmentId as string;
    expect(inner).toMatch(/^seg_/);
    expect(box.attrs?.segmentId).toMatch(/^seg_/);
    expect(pendingOrigins(e).some((o) => o.segment_id === inner && o.origin.type === "typed")).toBe(true);
    expect(e.view.dom.querySelector(".fo-textbox")?.getAttribute("aria-label")).toBe("Text box");
  });
});

describe("pictures from a file", () => {
  test("are placed as a figure recorded as imported, with the credit the student chose", () => {
    const e = editor([para(1, "Text.")]);
    const placement: Placement = { asset_id: ASSET, evidence_id: null, source_id: null, alt: "", label: "Figure 1", missing: [], note: null, credit: null,
      nodes: [{ type: "image", attrs: { segmentId: id(50), assetId: ASSET, alt: "", figure: true, figureTitle: "Dawn", figurePage: null } }] } as unknown as Placement;
    e.commands.setTextSelection(2);
    insertPlacement(e, placement, "A harbour at dawn", { imported: true, sourceId: "src_01a232ba910774afa1d223b5757c9fff" });
    const img = e.getJSON().content![1]!;
    expect(img.attrs).toMatchObject({ figure: true, alt: "A harbour at dawn", sourceId: "src_01a232ba910774afa1d223b5757c9fff" });
    expect(pendingOrigins(e)).toContainEqual({ segment_id: id(50), origin: { type: "imported", asset_id: ASSET } });
    // A library picture placed the usual way is not called imported.
    insertPlacement(e, { ...placement, nodes: [{ type: "image", attrs: { segmentId: id(51), assetId: ASSET, alt: "" } }] } as unknown as Placement, "");
    expect(pendingOrigins(e).some((o) => o.segment_id === id(51))).toBe(false);
  });

  test("the documents client waits for the core's answer: the file, nothing when closed, or why not", async () => {
    let cb: ((r: PictureImported) => void) | null = null;
    let next: PictureImported = { ok: true, asset: { id: ASSET, name: "harbour.png" } as never };
    const t = {
      insertPictureDialog: vi.fn(async () => { cb?.(next); }),
      onPictureImported: (f: (r: PictureImported) => void) => { cb = f; return subscription(() => { cb = null; }); },
    } as unknown as CoreTransport;
    const api = documentsFrom(t);
    expect((await api.pictureFromFile!())?.id).toBe(ASSET);
    next = { ok: false, cancelled: true };
    expect(await api.pictureFromFile!()).toBeNull();
    next = { ok: false, summary: "Choose a picture (PNG, JPEG or WebP). Nothing was imported." };
    await expect(api.pictureFromFile!()).rejects.toThrow("Choose a picture");
    // Without the desktop's dialog there is no "From a file".
    expect(documentsFrom({} as CoreTransport).pictureFromFile).toBeUndefined();
  });
});

function chrome(e: Editor, more: Partial<PaperChrome> = {}): PaperChrome {
  return { editor: e, documentId: "doc_1", name: "Paper", settings: { style: "apa7", title: "", author: "", course: "", instructor: "", date: "", running_head: null },
    onSettings: async () => {}, view: { print: true, zoom: 1, ruler: false }, onView: () => {}, readOnly: false, panel: null, setPanel: () => {}, writing: false, synonyms: false,
    act: { find() {}, cite() {}, note() {}, figure() {}, comment() {}, titlePage() {}, save() {}, dialog() {}, font() {}, writingSettings() {}, equation() {}, equationInline() {}, equationRef() {}, code() {}, formula() {},
      picture: vi.fn(), caption: vi.fn() },
    painter: false, applyPainter: () => {}, ...more } as PaperChrome;
}

describe("the ribbon", () => {
  test("Insert › Pictures offers a file only in the desktop app; Text box and Insert caption are there", () => {
    const e = editor([para(1, "Text.")]);
    const web = chrome(e);
    const cmds = paperCommands(web);
    expect(cmds.find((c) => c.id === "p-picture-file")?.unavailable).toBe("Pictures from a file can be inserted in the desktop app.");
    const desk = chrome(e, { pictureFile: true });
    const pf = paperCommands(desk).find((c) => c.id === "p-picture-file")!;
    expect(pf.unavailable).toBeUndefined();
    pf.run();
    expect(desk.act.picture).toHaveBeenCalled();
    const tabs = ribbonTabs({ paper: desk, research: {} });
    const insert = tabs.find((x) => x.id === "insert")!;
    const menu = insert.groups.find((g) => g.id === "illustrations")!.items[0] as { entries: () => { label: string; disabled?: boolean }[] };
    expect(menu.entries().map((x) => x.label)).toEqual(["From a file…", "Your figures and pictures…"]);
    expect(menu.entries()[0]!.disabled).toBe(false);
    const webMenu = ribbonTabs({ paper: web, research: {} }).find((x) => x.id === "insert")!.groups.find((g) => g.id === "illustrations")!.items[0] as { entries: () => { disabled?: boolean }[] };
    expect(webMenu.entries()[0]!.disabled).toBe(true);
    expect(insert.groups.find((g) => g.id === "text")!.items.some((i) => "cmd" in i && i.cmd === "p-textbox")).toBe(true);
    const refs = tabs.find((x) => x.id === "references")!;
    expect(refs.groups.find((g) => g.id === "captions")!.items[0]).toMatchObject({ cmd: "p-caption", big: true });
  });

  test("Picture Format appears while a picture is selected; wrapping, side and width are kept on it", () => {
    const e = editor([para(1, "Text."), pic(2)]);
    const at = posOf(e, "image");
    e.view.dispatch(e.state.tr.setSelection(NodeSelection.create(e.state.doc, at)));
    const ctx = { kind: "picture" as const, pos: at, wrap: "inline" as const, align: "center" as const, width: null };
    const { commands, tabs } = contextual(chrome(e), ctx);
    expect(tabs[0]!.label).toBe("Picture Format");
    expect(tabs[0]!.groups.map((g) => g.id)).toEqual(["arrange", "size", "caption"]);
    commands.find((c) => c.id === "pic-align-right")!.run();
    const wrap = tabs[0]!.groups[0]!.items[0] as { entries: () => { label: string; run: () => void }[] };
    wrap.entries().find((x) => x.label === "Square")!.run();
    const size = tabs[0]!.groups[1]!.items[0] as { entries: () => { label: string; run: () => void }[] };
    expect(size.entries().map((x) => x.label)).toEqual(["25% wide", "33% wide", "50% wide", "75% wide", "100% wide", "As large as fits"]);
    size.entries()[2]!.run();
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ wrap: "square", align: "right", width: 50 });
    // Still selected, and drawn as arranged.
    expect(selectedPicture(e)?.pos).toBe(at);
    const dom = e.view.dom.querySelector<HTMLElement>(".fo-figure")!;
    expect([dom.dataset.wrap, dom.dataset.align, dom.style.width]).toEqual(["square", "right", "50%"]);
    // Back to in line and centred: the attributes are cleared (the defaults).
    arrangePicture(e, at, { wrap: null, align: null, width: null });
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ wrap: null, align: null, width: null });
  });
});

describe("captions", () => {
  test("find the picture, table or equation at or next to the cursor and number it by place", () => {
    const e = editor([pic(1), para(10, "Between."), table(20, "Counts"), table(30, null), para(40, "After.")]);
    const between = posOf(e, "paragraph") + 1;
    const t = captionTargets(e.state.doc, { from: between, to: between });
    expect(t.figure).toBe(0);
    expect(t.table).toBe(posOf(e, "table"));
    // Inside the second table: that one (the cursor's own) wins.
    const inner = posOf(e, "table", 1) + 4;
    expect(captionTargets(e.state.doc, { from: inner, to: inner }).table).toBe(posOf(e, "table", 1));
    expect(captionLabelAt(e.state.doc, posOf(e, "table", 1), "apa7")).toBe("Table 2");
    expect(captionLabelAt(e.state.doc, posOf(e, "table", 1), "ieee")).toBe("TABLE II");
    expect(captionLabelAt(e.state.doc, 0, "mla9")).toBe("Fig. 1");
    // A picture becomes a numbered figure with the words and the chosen position.
    expect(setCaption(e, 0, "  Harbour traffic ", "below")).toBe(true);
    expect(e.getJSON().content![0]!.attrs).toMatchObject({ figure: true, figureTitle: "Harbour traffic", captionPosition: "below" });
    setCaption(e, posOf(e, "table", 1), "Ships", "below");
    expect(e.getJSON().content![3]!.attrs).toMatchObject({ tableTitle: "Ships", captionPosition: "below" });
  });

  test("the dialog: label, words, position; the number is shown, never typed; a table needs words", async () => {
    const e = editor([para(1, "Text."), table(20, null), pic(2)]);
    const inCell = posOf(e, "table") + 4;
    e.view.dispatch(e.state.tr.setSelection(TextSelection.create(e.state.doc, inCell)));
    const onClose = vi.fn();
    const { container } = render(<CaptionDialog editor={e} style="apa7" onClose={onClose} />);
    const label = screen.getByRole("combobox", { name: "Label" }) as HTMLSelectElement;
    // The cursor is in a table: the dialog starts there (the picture after it can be chosen too).
    expect(label.value).toBe("table");
    expect(screen.getByText("Table 1")).toBeTruthy();
    fireEvent.change(label, { target: { value: "equation" } });
    expect(screen.getByRole("status").textContent).toContain("There is no display equation");
    fireEvent.change(label, { target: { value: "table" } });
    const ok = screen.getByRole("button", { name: "OK" }) as HTMLButtonElement;
    expect(ok.disabled).toBe(true);
    expect(screen.getByText(/needs a title/)).toBeTruthy();
    fireEvent.change(screen.getByRole("textbox", { name: "What the table shows" }), { target: { value: "Port calls" } });
    fireEvent.click(screen.getByRole("radio", { name: "Below" }));
    expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(ok);
    expect(onClose).toHaveBeenCalled();
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ tableTitle: "Port calls", captionPosition: "below" });
  });

  test("a chosen position moves a figure's label on screen; APA's note stays below", () => {
    const above = document.createElement("div");
    const below = document.createElement("div");
    const c: FigureCaption = { label: "Figure 1", title: "Dawn", credit_runs: [{ text: "Note. From X.", italic: false }], credit: "", missing: [], note: null, above: true, by_reference: false };
    drawCaption(c, above, below, "below");
    expect(above.textContent).toBe("");
    expect(below.textContent).toBe("Figure 1DawnNote. From X.");
    drawCaption({ ...c, label: "Fig. 1.", above: false }, above, below, "above");
    expect(above.textContent).toBe("Fig. 1. Dawn. Note. From X.");
    expect(below.textContent).toBe("");
  });
});

describe("figures on the page (wave 16)", () => {
  const bold = (t: string) => ({ type: "text", text: t, marks: [{ type: "bold" }] });
  const ital = (t: string) => ({ type: "text", text: t, marks: [{ type: "italic" }] });
  const apa: FigureCaption = { label: "Figure 1", title: "Shade and pavement", credit_runs: [{ text: "Note", italic: true }, { text: ". From Carver (2020).", italic: false }],
    credit: "Note. From Carver (2020).", missing: [], note: null, above: true, label_above: true, by_reference: false,
    above_blocks: [{ type: "caption", content: [bold("Figure 1"), { type: "hardBreak" }, ital("Shade and pavement")] }],
    below_blocks: [{ type: "caption", content: [ital("Note"), { type: "text", text: ". From Carver (2020)." }] }] };
  const storage = (e: Editor) => (e.storage as unknown as { image: ImageStorage }).image;

  test("print as the style prints them: APA's bold label and italic title above, the picture, the note below; no editing links", async () => {
    const e = editor([para(1, "Text."), pic(2, { figure: true, figureTitle: "Shade and pavement", sourceId: "src_1" })]);
    storage(e).caption = async () => apa;
    for (const v of storage(e).views) v();
    const fig = e.view.dom.querySelector<HTMLElement>(".fo-figure")!;
    await waitFor(() => expect(fig.querySelector("strong")?.textContent).toBe("Figure 1"));
    const order = [...fig.children].filter((c) => c.textContent || c.querySelector("img")).map((c) => c.className);
    expect(order).toEqual(["fo-figure-caption", "fo-figure-body", "fo-figure-status", "fo-figure-caption"]);
    const [top, , , bottom] = [...fig.children] as HTMLElement[];
    expect(top!.querySelector("p[data-caption] strong + br + em")?.textContent).toBe("Shade and pavement");
    expect(bottom!.textContent).toBe("Note. From Carver (2020).");
    expect(bottom!.querySelector("em")?.textContent).toBe("Note");
    expect(fig.textContent).not.toContain("Edit title");
    expect(fig.querySelector(".fo-link, a")).toBeNull();
    // A credit is there and the picture has alt text: no notices.
    expect(fig.querySelector(".fo-figure-notice")).toBeNull();
    // MLA, label chosen below: the caption the core sends goes under the picture.
    storage(e).caption = async () => ({ ...apa, above: false, label_above: false, above_blocks: [],
      below_blocks: [{ type: "caption", content: [{ type: "text", text: "Fig. 1. Shade and pavement. Carver, Ann." }] }] });
    for (const v of storage(e).views) v();
    await waitFor(() => expect((fig.children[3] as HTMLElement).textContent).toBe("Fig. 1. Shade and pavement. Carver, Ann."));
    expect((fig.children[0] as HTMLElement).textContent).toBe("");
  });

  test("a missing credit or alt text is a quiet screen-only notice with a button that opens Picture Format's dialog", async () => {
    const e = editor([para(1, "Text."), pic(2, { figure: true, figureTitle: "Dawn", alt: "" })]);
    const onCredit = vi.fn();
    const onAlt = vi.fn();
    storage(e).onCredit = onCredit;
    storage(e).onAlt = onAlt;
    storage(e).caption = async () => ({ ...apa, credit_runs: null, credit: null, note: "This picture has no source record.", below_blocks: [] });
    for (const v of storage(e).views) v();
    const fig = e.view.dom.querySelector<HTMLElement>(".fo-figure")!;
    await waitFor(() => expect(fig.querySelectorAll(".fo-figure-notice")).toHaveLength(2));
    const [credit, alt] = [...fig.querySelectorAll<HTMLElement>(".fo-figure-notice")];
    expect(credit!.textContent).toContain("No credit yet: this picture has no source.");
    expect(credit!.querySelector("svg")).not.toBeNull();
    expect(credit!.querySelector("span")!.title).toBe("This picture has no source record.");
    fireEvent.click(within(credit!).getByRole("button", { name: "Add credit" }));
    expect(onCredit).toHaveBeenCalledWith(posOf(e, "image"));
    fireEvent.click(within(alt!).getByRole("button", { name: "Add alt text" }));
    expect(onAlt).toHaveBeenCalledWith(posOf(e, "image"));
    // Notices are never part of the caption lines (which are what prints).
    expect([...fig.querySelectorAll(".fo-figure-caption")].map((c) => c.textContent).join("")).not.toContain("No credit");
  });

  test("square wrap floats a centred picture to the left at half the column so the next paragraph flows beside it", () => {
    const e = editor([para(1, "Text."), pic(2), para(3, "Words that flow beside the picture.")]);
    const at = posOf(e, "image");
    arrangePicture(e, at, { wrap: "square" });
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ wrap: "square", align: "left", width: 50 });
    const fig = e.view.dom.querySelector<HTMLElement>(".fo-figure")!;
    expect(fig.hasAttribute("data-float")).toBe(true);
    expect(fig.style.width).toBe("50%");
    // A side the student chose is kept; in line again, the figure stops floating.
    arrangePicture(e, at, { wrap: "square", align: "right", width: 33 });
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ align: "right", width: 33 });
    arrangePicture(e, at, { wrap: null });
    expect(fig.hasAttribute("data-float")).toBe(false);
    expect(fig.style.width).toBe("");
    expect(fig.querySelector<HTMLElement>(".fo-figure-frame")!.style.width).toBe("33%");
  });

  test("Picture Format edits the figure: Edit title (the Caption dialog), Alt text and Credit", () => {
    const e = editor([para(1, "Text."), pic(2, { figure: true, figureTitle: "Dawn" })]);
    const at = posOf(e, "image");
    const p = chrome(e);
    p.act.altText = vi.fn();
    p.act.credit = vi.fn();
    const { commands, tabs } = contextual(p, { kind: "picture", pos: at, wrap: "inline", align: "center", width: null, figure: true });
    const group = tabs[0]!.groups.find((g) => g.id === "caption")!;
    expect(group.label).toBe("Figure");
    expect(group.items.map((i) => ("short" in i ? i.short : ""))).toEqual(["Edit title", "Alt text", "Credit"]);
    commands.find((c) => c.id === "pic-alt")!.run();
    commands.find((c) => c.id === "pic-credit")!.run();
    expect(p.act.altText).toHaveBeenCalled();
    expect(p.act.credit).toHaveBeenCalled();
    // A plain picture (not yet a figure) offers Insert caption.
    const plain = contextual(p, { kind: "picture", pos: at, wrap: "inline", align: "center", width: null, figure: false });
    expect((plain.tabs[0]!.groups.find((g) => g.id === "caption")!.items[0] as { short: string }).short).toBe("Insert caption");
  });

  test("the Alt text dialog needs words, saves them on the picture, and Esc closes it", async () => {
    const e = editor([para(1, "Text."), pic(2, { alt: "" })]);
    const at = posOf(e, "image");
    const onClose = vi.fn();
    const { container, unmount } = render(<AltTextDialog editor={e} pos={at} onClose={onClose} />);
    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    expect(screen.getByRole("status").textContent).toBe("Alt text is needed: write what the picture shows for readers who cannot see it.");
    fireEvent.change(screen.getByRole("textbox", { name: "What the picture shows" }), { target: { value: "  Bar chart of four surfaces " } });
    expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(save);
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ alt: "Bar chart of four surfaces" });
    expect(onClose).toHaveBeenCalledTimes(1);
    expect(selectedPicture(e)?.pos).toBe(at);
    unmount();
    render(<AltTextDialog editor={e} pos={at} onClose={onClose} />);
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });

  test("the Credit dialog chooses the source and page; the credit is the core's, previewed", async () => {
    const e = editor([para(1, "Text."), pic(2, { figure: true, figureTitle: "Dawn" })]);
    const at = posOf(e, "image");
    const src = { id: "src_01a232ba910774afa1d223b5757c9f77", fields: { title: "Ports of the north", authors: [{ family: "Carver" }] } };
    const figureCaption = vi.fn(async (_s: string, _n: number, a: Record<string, unknown>) => ({ ...({} as FigureCaption), label: "Figure 1", title: "Dawn", missing: [],
      credit: a.sourceId ? `Note. From Ports of the north, by Carver${a.figurePage ? `, p. ${String(a.figurePage)}` : ""}.` : null,
      note: a.sourceId ? null : "This picture has no source record.", credit_runs: null, above: true, by_reference: false }));
    const onClose = vi.fn();
    const { container } = render(<CreditDialog editor={e} pos={at} style="apa7" onClose={onClose} api={{ figureCaption, sources: async () => [src] as never }} />);
    const select = await screen.findByRole("combobox", { name: "Credit (the source of this picture)" });
    await screen.findByRole("option", { name: "Ports of the north (Carver)" });
    await screen.findByText("This picture has no source record.");
    fireEvent.change(select, { target: { value: src.id } });
    fireEvent.change(screen.getByRole("textbox", { name: "Page in the source, as printed (optional)" }), { target: { value: "12" } });
    await screen.findByText("Note. From Ports of the north, by Carver, p. 12.");
    expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(e.getJSON().content![1]!.attrs).toMatchObject({ sourceId: src.id, figurePage: "12" });
    expect(onClose).toHaveBeenCalled();
  });

  test("Place a figure is a centred dialog with a preview of the picture; alt text is required; Esc closes and the paper has the keyboard again", async () => {
    const e = editor([para(1, "Text.")]);
    e.commands.setTextSelection(2);
    const preset = { id: ASSET, name: "trees.png", media_type: "image/png" } as never;
    const placement = { asset_id: ASSET, evidence_id: null, source_id: null, alt: "", label: "Figure 1", missing: [], note: "No source.", credit: null,
      nodes: [{ type: "image", attrs: { segmentId: id(60), assetId: ASSET, alt: "", figure: true, figureTitle: "", figurePage: null } }] };
    const api = { figures: async () => [], pictures: async () => [], sources: async () => [], readings: async () => [],
      placement: vi.fn(async () => placement), figureCaption: vi.fn(async () => ({}) as FigureCaption),
      imageUrl: vi.fn(async () => "data:image/png;base64,iVBORw0KGgo=") } as never;
    const onDone = vi.fn();
    const focus = vi.spyOn(e.view, "focus");
    const { container } = render(<FigurePicker api={api} editor={e} evidence={[]} style="apa7" preset={preset} onDone={onDone} onProblem={() => {}} />);
    const dialog = screen.getByRole("dialog", { name: "Place a figure" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    await waitFor(() => expect(within(dialog).getByRole("figure", { name: "Preview of the picture" }).querySelector("img")?.getAttribute("src")).toMatch(/^data:image\/png/));
    const insert = await within(dialog).findByRole("button", { name: "Insert figure" }) as HTMLButtonElement;
    expect(insert.disabled).toBe(true);
    expect(within(dialog).getByText("Alt text is needed: write what the figure shows for readers who cannot see it.")).toBeTruthy();
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Alt text (for readers who cannot see the picture)" }), { target: { value: "Four bars" } });
    await waitFor(() => expect(insert.disabled).toBe(false));
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeTruthy();
    expect((await axe.run(container)).violations.map((v) => v.id)).toEqual([]);
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(onDone).toHaveBeenCalled();
    expect(focus).toHaveBeenCalled();
  });
});

void waitFor;

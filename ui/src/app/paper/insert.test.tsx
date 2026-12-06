// Insert › Picture › From a file, Insert › Text box, References › Insert caption and Picture
// Format › Arrange (ADR-0074), against a real editor and fake cores.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { drawCaption } from "./review.ts";
import { pendingOrigins } from "./extensions.ts";
import { insertPlacement } from "./FigurePicker.tsx";
import { CaptionDialog } from "./CaptionDialog.tsx";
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

void waitFor;

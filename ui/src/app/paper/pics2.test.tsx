// Picture Format › Size, Crop and Rotate, caption numbering with chapters and captions for code
// listings (wave 17), against a real editor.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { CaptionDialog } from "./CaptionDialog.tsx";
import { CropDialog, PictureWidthField } from "./PictureDialogs.tsx";
import { captionLabelAt, captionTargets, setCaption } from "./insertObjects.ts";
import { captionNumbers, numberText, withCaptionNumbering } from "./captionNumbers.ts";
import { cropOf, cropOk, cropPicture, flipPicture, paintTransform, resetPicture, rotatePicture, shownSize, snapWidth, stepWidth } from "./pictureTransform.ts";
import { setCropping, type ImageStorage } from "./review.ts";
import { targets, tableTitleWidgets, type LayoutStorage } from "./layoutExtensions.ts";
import { numberDocument } from "./mathcode.ts";
import { contextual } from "../chrome/contextTabs.tsx";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import type { DocumentSettings } from "../../contracts/DocumentSettings";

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
const h1 = (n: number, text: string): JSONContent => ({ type: "heading", attrs: { segmentId: id(n), level: 1 }, content: [{ type: "text", text }] });
const h2 = (n: number, text: string): JSONContent => ({ type: "heading", attrs: { segmentId: id(n), level: 2 }, content: [{ type: "text", text }] });
const pic = (n: number, extra: Record<string, unknown> = {}): JSONContent => ({ type: "image", attrs: { segmentId: id(n), assetId: ASSET, alt: "Harbour", ...extra } });
const table = (n: number, title: string | null): JSONContent => ({ type: "table", attrs: { segmentId: id(n), tableTitle: title }, content: [
  { type: "tableRow", attrs: { segmentId: id(n + 1) }, content: [{ type: "tableCell", attrs: { segmentId: id(n + 2) }, content: [para(n + 3, "cell")] }] }] });
const code = (n: number, caption: string | null): JSONContent => ({ type: "codeBlock", attrs: { segmentId: id(n), language: "python", caption }, content: [{ type: "text", text: "print(1)" }] });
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
const select = (e: Editor, pos: number) => e.view.dispatch(e.state.tr.setSelection(NodeSelection.create(e.state.doc, pos)));
const settings = (captions?: Record<string, string>): DocumentSettings => ({ style: "apa7", title: "", author: "", course: "", instructor: "", date: "", running_head: null,
  ...(captions ? { layout: { page: {}, styles: {}, captions } } : {}) } as DocumentSettings);

function chrome(e: Editor, more: Partial<PaperChrome> = {}): PaperChrome {
  return { editor: e, documentId: "doc_1", name: "Paper", settings: settings(),
    onSettings: async () => {}, view: { print: true, zoom: 1, ruler: false }, onView: () => {}, readOnly: false, panel: null, setPanel: () => {}, writing: false, synonyms: false,
    act: { find() {}, cite() {}, note() {}, figure() {}, comment() {}, titlePage() {}, save() {}, dialog() {}, font() {}, writingSettings() {}, equation() {}, equationInline() {}, equationRef() {}, code() {}, formula() {},
      picture: vi.fn(), caption: vi.fn(), crop: vi.fn() },
    painter: false, applyPainter: () => {}, ...more } as PaperChrome;
}

describe("caption numbering with chapters", () => {
  const body = () => [h1(1, "Method"), pic(2), table(10, "Counts"), code(20, "Load"), h1(30, "Results"), pic(31), h2(32, "Sub"), pic(33), table(40, "Totals"), code(50, null), code(51, "Fit")];

  test("numbers restart at each Heading 1 for the labels that ask, as Word and the export do", () => {
    const e = editor(body());
    const n = captionNumbers(e.state.doc, { figure: "hyphen", listing: "period" });
    const at = (type: string, k: number) => numberText(n.get(posOf(e, type, k))!);
    expect([at("image", 0), at("image", 1), at("image", 2)]).toEqual(["1-1", "2-1", "2-2"]);
    // Tables are not numbered with chapters here: 1, 2 through the paper.
    expect([at("table", 0), at("table", 1)]).toEqual(["1", "2"]);
    // A code block without a caption is not a listing.
    expect(n.get(posOf(e, "codeBlock", 1))).toBeUndefined();
    expect([at("codeBlock", 0), at("codeBlock", 2)]).toEqual(["1.1", "2.1"]);
    // Without the setting: 1, 2, 3.
    const plain = captionNumbers(e.state.doc);
    expect(numberText(plain.get(posOf(e, "image", 2))!)).toBe("3");
  });

  test("labels, cross-reference targets, lists, table titles and listing labels follow the setting", () => {
    const e = editor(body());
    const setup = { figure: "hyphen", table: "period", listing: "hyphen" } as const;
    const all = targets(e.state.doc, "apa7", setup);
    expect(all.filter((t) => t.kind === "figure").map((t) => t.label)).toEqual(["Figure 1-1", "Figure 2-1", "Figure 2-2"]);
    expect(all.filter((t) => t.kind === "table").map((t) => t.label)).toEqual(["Table 1.1", "Table 2.1"]);
    expect(all.filter((t) => t.kind === "listing").map((t) => [t.label, t.text])).toEqual([["Listing 1-1", "Load"], ["Listing 2-1", "Fit"]]);
    expect(targets(e.state.doc, "ieee", { table: "hyphen" }).filter((t) => t.kind === "table").map((t) => t.label)).toEqual(["TABLE 1-I", "TABLE 2-I"]);
    const titles = tableTitleWidgets(e.state.doc, "apa7", setup).map((d) => (d.spec as { key: string }).key);
    expect(titles[1]).toContain("Table 2.1");
    expect([...numberDocument(e.state.doc, setup).listings.values()]).toEqual(["1-1", "2-1"]);
    expect(captionLabelAt(e.state.doc, posOf(e, "image", 2), "mla9", setup)).toBe("Fig. 2-2");
    // The paper redraws contents lists with the new numbers.
    (e.storage as unknown as { crossRef: LayoutStorage }).crossRef.captions = setup;
    e.commands.setTextSelection(1);
    e.commands.insertContentAt(0, { type: "tableOfContents", attrs: { segmentId: id(90), kind: "listings", levels: 3, title: null } });
    const list = e.view.dom.querySelector(".fo-toc")!;
    expect(list.textContent).toContain("List of Listings");
    expect(list.textContent).toContain("Listing 2-1. Fit");
  });

  test("the setting is kept in the paper's layout and removed when back to 1, 2, 3", () => {
    const s = withCaptionNumbering(settings(), "figure", "period");
    expect(s.layout?.captions).toEqual({ figure: "period" });
    expect(withCaptionNumbering(s, "figure", null).layout?.captions).toBeUndefined();
  });

  test("the Caption dialog's Numbering… saves Word's choice for the label and the dialog shows the new number", async () => {
    const e = editor(body());
    select(e, posOf(e, "image", 2));
    const onSettings = vi.fn(async () => {});
    const { container, rerender } = render(<CaptionDialog editor={e} style="apa7" settings={settings()} onSettings={onSettings} onClose={() => {}} />);
    expect(container.querySelector(".fo-caption-sample")?.textContent).toContain("Figure 3");
    fireEvent.click(screen.getByRole("button", { name: "Numbering…" }));
    expect(screen.getByRole("heading", { name: /Caption numbering/ })).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Include chapter number"));
    fireEvent.click(screen.getByLabelText(". (period)"));
    expect(screen.getByText("Example: Figure 2.1")).toBeTruthy();
    expect(screen.getByText("Heading 1")).toBeTruthy();
    expect((await axe.run(container)).violations).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    await waitFor(() => expect(onSettings).toHaveBeenCalled());
    expect((onSettings.mock.calls[0] as unknown as [DocumentSettings])[0].layout?.captions).toEqual({ figure: "period" });
    rerender(<CaptionDialog editor={e} style="apa7" settings={settings({ figure: "period" })} onSettings={onSettings} onClose={() => {}} />);
    await waitFor(() => expect(container.querySelector(".fo-caption-sample")?.textContent).toContain("Figure 2.2"));
  });
});

describe("captions for code listings", () => {
  test("the Caption dialog labels the code block at the cursor as a Listing and sets its caption", async () => {
    const e = editor([para(1, "Text."), code(2, null), code(3, "Second")]);
    e.commands.setTextSelection(posOf(e, "codeBlock", 0) + 2);
    expect(captionTargets(e.state.doc, { from: e.state.selection.from, to: e.state.selection.to }).listing).toBe(posOf(e, "codeBlock", 0));
    // Numbered where it stands, before the captioned one after it.
    expect(captionLabelAt(e.state.doc, posOf(e, "codeBlock", 0), "apa7")).toBe("Listing 1");
    const onClose = vi.fn();
    render(<CaptionDialog editor={e} style="apa7" settings={settings()} onSettings={async () => {}} onClose={onClose} />);
    expect((screen.getByLabelText("Label") as HTMLSelectElement).value).toBe("listing");
    expect(screen.getByText("A listing's label and caption go above the code.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "OK" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("What the code does"), { target: { value: "Loading the data" } });
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    expect(onClose).toHaveBeenCalled();
    expect(e.state.doc.nodeAt(posOf(e, "codeBlock", 0))!.attrs.caption).toBe("Loading the data");
    expect([...numberDocument(e.state.doc).listings.values()]).toEqual([1, 2]);
    expect(setCaption(e, posOf(e, "codeBlock", 1), "  ", null)).toBe(true);
    expect(e.state.doc.nodeAt(posOf(e, "codeBlock", 1))!.attrs.caption).toBeNull();
  });

  test("Picture Format and References offer a List of listings", async () => {
    const { ribbonTabs } = await import("../chrome/ribbonTabs.tsx");
    const e = editor([para(1, "Text.")]);
    const refs = ribbonTabs({ paper: chrome(e), research: {} }).find((x) => x.id === "references")!;
    const toc = refs.groups.flatMap((g) => g.items).find((i) => "menu" in i && i.menu === "toc") as { entries: () => { label: string; run: () => void }[] };
    const lol = toc.entries().find((x) => x.label === "List of listings")!;
    e.commands.setTextSelection(2);
    lol.run();
    expect(e.getJSON().content!.some((b) => b.type === "tableOfContents" && b.attrs?.kind === "listings")).toBe(true);
  });
});

describe("resize, crop and rotate", () => {
  test("sizes snap to Word's steps unless Alt is held, and the keyboard steps by five", () => {
    expect([snapWidth(49), snapWidth(31.2), snapWidth(61.4), snapWidth(5), snapWidth(130)]).toEqual([50, 33, 61, 10, 100]);
    expect(snapWidth(49.3, true)).toBe(49.3);
    expect([stepWidth(50, 1), stepWidth(52, 1), stepWidth(52, -1), stepWidth(12, -1), stepWidth(98, 1), stepWidth(40, 1, true)]).toEqual([55, 55, 50, 10, 100, 50]);
  });

  test("crop, turn and mirror are attributes, one undo step each, and the picture as shown is cropped then turned", () => {
    const e = editor([para(1, "Text."), pic(2)]);
    const at = posOf(e, "image");
    select(e, at);
    expect(cropPicture(e, at, { top: 10, right: 0, bottom: 0, left: 25 })).toBe(true);
    expect(e.state.doc.nodeAt(at)!.attrs).toMatchObject({ cropTop: 10, cropLeft: 25, cropRight: null, cropBottom: null, assetId: ASSET });
    expect(cropOk({ top: 50, right: 0, bottom: 46, left: 0 })).toBe(false);
    expect(cropPicture(e, at, { top: 50, right: 0, bottom: 46, left: 0 })).toBe(false);
    rotatePicture(e, at, "right");
    expect(e.state.doc.nodeAt(at)!.attrs.rotate).toBe(90);
    rotatePicture(e, at, "left");
    rotatePicture(e, at, "left");
    expect(e.state.doc.nodeAt(at)!.attrs.rotate).toBe(270);
    // A mirror on a turned picture mirrors what is seen: the turn reverses with it.
    flipPicture(e, at, "h");
    expect(e.state.doc.nodeAt(at)!.attrs).toMatchObject({ rotate: 90, flipH: true });
    expect(shownSize(400, 200, e.state.doc.nodeAt(at)!.attrs)).toEqual([180, 300]);
    expect(e.state.selection instanceof NodeSelection && e.state.selection.from === at).toBe(true);
    // Undo takes back the mirror alone.
    e.commands.undo();
    expect(e.state.doc.nodeAt(at)!.attrs).toMatchObject({ rotate: 270, flipH: null });
    resetPicture(e, at);
    expect(cropOf(e.state.doc.nodeAt(at)!.attrs)).toEqual({ top: 0, right: 0, bottom: 0, left: 0 });
    expect(e.state.doc.nodeAt(at)!.attrs.rotate).toBeNull();
  });

  test("the paper draws the picture cropped, mirrored and turned, as the exports do", () => {
    const box = document.createElement("span");
    const clip = document.createElement("span");
    const img = document.createElement("img");
    paintTransform(box, clip, img, { cropLeft: 25, cropTop: 10, rotate: 90, flipH: true }, [400, 200], true);
    expect(box.style.aspectRatio).toBe("180 / 300");
    expect(clip.style.transform).toBe("translate(-50%, -50%) rotate(90deg) scale(-1, 1)");
    expect(img.style.left).toBe("-33.33333333333333%");
    expect(img.style.width).toBe("133.33333333333331%");
    paintTransform(box, clip, img, {}, [400, 200], true);
    expect(box.style.aspectRatio).toBe("");
    expect(clip.getAttribute("style")).toBeNull();
  });

  test("Picture Format has Rotate, Crop, a Width field and Reset; Alt+Shift+arrows resize from the keyboard", () => {
    const e = editor([para(1, "Text."), pic(2, { width: 50 })]);
    const at = posOf(e, "image");
    select(e, at);
    const p = chrome(e);
    const { commands, tabs } = contextual(p, { kind: "picture", pos: at, wrap: "inline", align: "center", width: 50, changed: true });
    const ids = tabs[0]!.groups.flatMap((g) => g.items.map((i) => ("cmd" in i ? i.cmd : "menu" in i ? i.menu : i.custom)));
    expect(ids).toEqual(expect.arrayContaining(["pic-rotate", "pic-width", "pic-width-field", "pic-crop-menu", "pic-reset"]));
    commands.find((c) => c.id === "pic-rotate-right")!.run();
    expect(e.state.doc.nodeAt(at)!.attrs.rotate).toBe(90);
    commands.find((c) => c.id === "pic-crop-margins")!.run();
    expect(p.act.crop).toHaveBeenCalled();
    // Nothing to reset on a picture as placed: the command says why.
    const fresh = contextual(p, { kind: "picture", pos: at, wrap: "inline", align: "center", width: null, changed: false });
    expect(fresh.commands.find((c) => c.id === "pic-reset")!.unavailable).toBe("The picture is as placed: there is nothing to reset.");
    // The keyboard: 5 points wider, then narrower.
    select(e, at);
    e.view.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", altKey: true, shiftKey: true, bubbles: true }));
    expect(e.state.doc.nodeAt(at)!.attrs.width).toBe(55);
    e.view.dom.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowLeft", altKey: true, shiftKey: true, bubbles: true }));
    expect(e.state.doc.nodeAt(at)!.attrs.width).toBe(50);
  });

  test("the Width field changes the size with the arrow keys and by typing", () => {
    const e = editor([para(1, "Text."), pic(2, { width: 40 })]);
    const at = posOf(e, "image");
    select(e, at);
    render(<PictureWidthField editor={e} pos={at} />);
    const field = screen.getByLabelText(/Picture width in per cent of the column/) as HTMLInputElement;
    expect(field.value).toBe("40");
    fireEvent.keyDown(field, { key: "ArrowUp" });
    expect(e.state.doc.nodeAt(at)!.attrs.width).toBe(41);
    fireEvent.keyDown(field, { key: "ArrowDown", shiftKey: true });
    expect(e.state.doc.nodeAt(at)!.attrs.width).toBe(31);
    fireEvent.change(field, { target: { value: "75" } });
    fireEvent.keyDown(field, { key: "Enter" });
    expect(e.state.doc.nodeAt(at)!.attrs.width).toBe(75);
  });

  test("Crop margins… crops by per cent, refuses too much, and No crop takes it off", async () => {
    const e = editor([para(1, "Text."), pic(2, { cropTop: 10 })]);
    const at = posOf(e, "image");
    select(e, at);
    const onClose = vi.fn();
    const { container } = render(<CropDialog editor={e} pos={at} onClose={onClose} />);
    expect((screen.getByLabelText("Top") as HTMLInputElement).value).toBe("10");
    // Any value is accepted (a crop dragged to 10.9 % must not make the form invalid).
    expect(screen.getByLabelText("Left").getAttribute("step")).toBe("any");
    fireEvent.change(screen.getByLabelText("Left"), { target: { value: "60" } });
    fireEvent.change(screen.getByLabelText("Right"), { target: { value: "40" } });
    expect(screen.getByRole("alert").textContent).toBe("Leave at least 5% of the picture each way.");
    expect((screen.getByRole("button", { name: "OK" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Right"), { target: { value: "15" } });
    expect((await axe.run(container)).violations).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "OK" }));
    expect(onClose).toHaveBeenCalled();
    expect(e.state.doc.nodeAt(at)!.attrs).toMatchObject({ cropTop: 10, cropLeft: 60, cropRight: 15 });
  });

  test("Crop by dragging shows the crop handles; Esc leaves the picture as it was, Enter keeps the crop", () => {
    const e = editor([para(1, "Text."), pic(2)]);
    const at = posOf(e, "image");
    select(e, at);
    (e.storage as unknown as { image: ImageStorage }).image.cropping = null;
    setCropping(e, at);
    const fig = e.view.dom.querySelector<HTMLElement>(".fo-figure")!;
    expect(fig.dataset.cropping).toBe("");
    expect(fig.querySelectorAll(".fo-crop-handle")).toHaveLength(8);
    expect(fig.querySelector(".fo-crop-bar")?.textContent).toContain("Keep crop");
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(fig.dataset.cropping).toBeUndefined();
    expect(e.state.doc.nodeAt(at)!.attrs.cropTop).toBeNull();
    setCropping(e, at);
    expect(e.view.dom.querySelector<HTMLElement>(".fo-figure")!.dataset.cropping).toBe("");
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    expect(e.view.dom.querySelector<HTMLElement>(".fo-figure")!.dataset.cropping).toBeUndefined();
    // The image keeps the same file throughout.
    expect(e.state.doc.nodeAt(at)!.attrs.assetId).toBe(ASSET);
  });

  test("a selected picture has Word's eight resize handles, hidden from screen readers", () => {
    const e = editor([para(1, "Text."), pic(2)]);
    select(e, posOf(e, "image"));
    const handles = e.view.dom.querySelectorAll(".fo-figure-handle");
    expect(handles).toHaveLength(8);
    expect([...handles].every((h) => h.getAttribute("aria-hidden") === "true")).toBe(true);
  });
});

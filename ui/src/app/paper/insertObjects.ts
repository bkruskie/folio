// Insert › Text box, References › Insert caption and Picture Format › Arrange (ADR-0074), on
// TipTap/ProseMirror (MIT):
// - `textBox`: a bordered box holding paragraphs. The box is layout; the words in it are the
//   student's passages like any other (each paragraph keeps its segment id and its typing is
//   recorded as typing). Export draws it as a one-cell table with a box border.
// - captions: where a caption can go (the picture, table or equation at or next to the cursor),
//   the label and number it gets (the paper's own numbering, ADR-0042), and setting it.
// - a picture's wrapping, alignment and width, kept as attributes of its `image` node.
import { Node, mergeAttributes, type Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { NodeSelection, TextSelection } from "@tiptap/pm/state";
import { t } from "../../i18n/index.ts";
import { figurePlace } from "./review.ts";
import { roman } from "./layoutExtensions.ts";
import { numberAt, numberText } from "./captionNumbers.ts";
import type { CaptionSetup } from "../../contracts/CaptionSetup";

export const TextBox = Node.create({
  name: "textBox",
  group: "block",
  content: "paragraph+",
  defining: true,
  isolating: true,
  parseHTML: () => [{ tag: "div[data-text-box]" }],
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { "data-text-box": "", class: "fo-textbox", role: "group", "aria-label": t("insert.textBox.aria") }), 0];
  },
});

/** Insert an empty text box after the block holding the cursor, and put the cursor in it. */
export function insertTextBox(editor: Editor): boolean {
  const { state } = editor;
  const box = state.schema.nodes.textBox;
  const para = state.schema.nodes.paragraph;
  if (!box || !para) return false;
  const at = figurePlace(state.doc, state.selection.to);
  const tr = state.tr.insert(at, box.create(null, para.create()));
  tr.setSelection(TextSelection.create(tr.doc, at + 2));
  editor.view.dispatch(tr.scrollIntoView());
  editor.view.focus();
  return true;
}

// ---------------------------------------------------------------------------------------------
// Pictures: Picture Format › Arrange

export type Wrap = "inline" | "square" | "topBottom";
export type Align = "left" | "center" | "right";
export const WRAPS: Wrap[] = ["inline", "square", "topBottom"];
export const ALIGNS: Align[] = ["left", "center", "right"];
/** Widths offered (per cent of the column); `null` is "as large as fits". */
export const WIDTHS: (number | null)[] = [25, 33, 50, 75, 100, null];

/** The picture the cursor has selected, with its position. */
export function selectedPicture(editor: Editor): { pos: number; node: PMNode } | null {
  const sel = editor.state.selection;
  return sel instanceof NodeSelection && sel.node.type.name === "image" ? { pos: sel.from, node: sel.node } : null;
}

/** Change a picture's arrangement; keeps it selected. A layout change, recorded as formatting. */
export function arrangePicture(editor: Editor, pos: number, attrs: { wrap?: Wrap | null; align?: Align | null; width?: number | null }): void {
  const node = editor.state.doc.nodeAt(pos);
  if (!node || node.type.name !== "image") return;
  const next: Record<string, unknown> = { ...node.attrs, ...attrs };
  // Square wrapping lets the words flow beside the picture, so (as Word does with a picture
  // that fills the column) a centred or full-width picture moves to the left at half the
  // column: otherwise nothing could sit beside it, on screen or in the exports.
  if (attrs.wrap === "square") {
    if (attrs.align === undefined && (next.align == null || next.align === "center")) next.align = "left";
    if (attrs.width === undefined && (next.width == null || Number(next.width) >= 100)) next.width = 50;
  }
  const tr = editor.state.tr.setNodeMarkup(pos, undefined, next);
  tr.setSelection(NodeSelection.create(tr.doc, pos));
  editor.view.dispatch(tr);
}

// ---------------------------------------------------------------------------------------------
// Captions: References › Insert caption

export type CaptionLabel = "figure" | "table" | "equation" | "listing";
export const CAPTION_LABELS: CaptionLabel[] = ["figure", "table", "equation", "listing"];

const kindOf = (n: PMNode): CaptionLabel | null =>
  n.type.name === "image" ? "figure" : n.type.name === "table" ? "table" : n.type.name === "mathBlock" ? "equation" : n.type.name === "codeBlock" ? "listing" : null;

/** The nearest picture, table and display equation to the cursor: the one selected or holding
 *  the cursor, else the block just before the cursor's block, else the one just after. */
export function captionTargets(doc: PMNode, selection: { from: number; to: number; node?: PMNode | null }): Partial<Record<CaptionLabel, number>> {
  const out: Partial<Record<CaptionLabel, number>> = {};
  // Selected or containing the cursor.
  if (selection.node) {
    const k = kindOf(selection.node);
    if (k) out[k] = selection.from;
  }
  const $f = doc.resolve(selection.from);
  for (let d = $f.depth; d > 0; d -= 1) {
    const k = kindOf($f.node(d));
    if (k && out[k] == null) out[k] = $f.before(d);
  }
  // The top-level blocks just before and just after the cursor's block.
  if (!selection.node && $f.depth >= 1) {
    const index = $f.index(0);
    const before = $f.before(1);
    const after = $f.after(1);
    const prev = index > 0 ? doc.child(index - 1) : null;
    const next = index + 1 < doc.childCount ? doc.child(index + 1) : null;
    const pk = prev ? kindOf(prev) : null;
    if (prev && pk && out[pk] == null) out[pk] = before - prev.nodeSize;
    const nk = next ? kindOf(next) : null;
    if (next && nk && out[nk] == null) out[nk] = after;
  }
  return out;
}

/** The kind of object selected or holding the cursor, if any (the caption dialog starts there). */
export function captionHere(doc: PMNode, selection: { from: number; node?: PMNode | null }): CaptionLabel | null {
  if (selection.node) return kindOf(selection.node);
  const $f = doc.resolve(selection.from);
  for (let d = $f.depth; d > 0; d -= 1) {
    const k = kindOf($f.node(d));
    if (k) return k;
  }
  return null;
}

/** The label the object at `pos` has (or would have) in the paper's style: "Figure 3", "Fig. 3",
 *  "Table 2", "TABLE II", "Listing 1", "(4)". Numbered by place, as the paper and its export
 *  number them, with the chapter where the paper's caption numbering asks (wave 17). */
export function captionLabelAt(doc: PMNode, pos: number, style: string, setup: CaptionSetup = {}): string {
  const node = doc.nodeAt(pos);
  if (!node) return "";
  if (node.type.name === "mathBlock") {
    let n = 0;
    doc.descendants((x, p) => {
      if (p > pos) return false;
      if (x.type.name === "mathBlock" && (x.attrs.numbered !== false || p === pos)) n += 1;
      return true;
    });
    return `(${n})`;
  }
  const c = numberAt(doc, pos, setup);
  if (node.type.name === "image") return style === "mla9" || style === "ieee" ? t("insert.caption.labelFig", { n: numberText(c) }) : t("insert.caption.labelFigure", { n: numberText(c) });
  if (node.type.name === "table") return style === "ieee" ? t("insert.caption.labelTableIeee", { n: numberText(c, (k) => roman(k).toUpperCase()) }) : t("insert.caption.labelTable", { n: numberText(c) });
  return t("insert.caption.labelListing", { n: numberText(c) });
}

/** What the caption of the object at `pos` says now: its title and chosen position. */
export function captionOf(doc: PMNode, pos: number): { title: string; position: "above" | "below" | null; numbered: boolean } {
  const n = doc.nodeAt(pos);
  if (!n) return { title: "", position: null, numbered: false };
  const position = (n.attrs.captionPosition as "above" | "below" | null) ?? null;
  if (n.type.name === "image") return { title: (n.attrs.figureTitle as string | null) ?? "", position, numbered: !!n.attrs.figure };
  if (n.type.name === "table") return { title: (n.attrs.tableTitle as string | null) ?? "", position, numbered: !!((n.attrs.tableTitle as string | null) ?? "").trim() };
  if (n.type.name === "codeBlock") return { title: (n.attrs.caption as string | null) ?? "", position: null, numbered: !!((n.attrs.caption as string | null) ?? "").trim() };
  return { title: "", position: null, numbered: n.attrs.numbered !== false };
}

/** Set the caption: a picture becomes a numbered figure with this title; a table gets this title
 *  (a titled table is numbered); a display equation is numbered. `position` null: the style's. */
export function setCaption(editor: Editor, pos: number, title: string, position: "above" | "below" | null): boolean {
  const n = editor.state.doc.nodeAt(pos);
  if (!n) return false;
  const clean = title.trim().slice(0, 500);
  let attrs: Record<string, unknown>;
  if (n.type.name === "image") attrs = { ...n.attrs, figure: true, figureTitle: clean, captionPosition: position };
  else if (n.type.name === "table") attrs = { ...n.attrs, tableTitle: clean, captionPosition: position };
  else if (n.type.name === "mathBlock") attrs = { ...n.attrs, numbered: true };
  // A listing's caption is its code block's caption (printed with "Listing N" above the code).
  else if (n.type.name === "codeBlock") attrs = { ...n.attrs, caption: clean || null };
  else return false;
  editor.view.dispatch(editor.state.tr.setNodeMarkup(pos, undefined, attrs));
  editor.view.focus();
  return true;
}

// Picture Format › Size, Crop and Rotate (wave 17), on TipTap/ProseMirror (MIT). A picture's
// width, crop, quarter turn and mirroring are attributes of its `image` node; the picture file
// itself is never changed (the original stays in the project's store). Every change is one
// transaction, so one undo step, and the core records it as formatting, never authorship.
// The paper draws the picture as the exports do: cropped, mirrored, then turned clockwise.
import type { Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { NodeSelection } from "@tiptap/pm/state";
import { closeHistory } from "@tiptap/pm/history";

export type Side = "top" | "right" | "bottom" | "left";
export const SIDES: Side[] = ["top", "right", "bottom", "left"];
const KEY: Record<Side, string> = { top: "cropTop", right: "cropRight", bottom: "cropBottom", left: "cropLeft" };
/** What is cut from each side, in per cent of the original picture. */
export type Crop = Record<Side, number>;
export const NO_CROP: Crop = { top: 0, right: 0, bottom: 0, left: 0 };
/** The widths Word-like dragging snaps to (per cent of the column). */
export const SNAP_STEPS = [25, 33, 50, 75, 100];

export function cropOf(a: Record<string, unknown>): Crop {
  const v = (k: string) => { const n = Number(a[k] ?? 0); return Number.isFinite(n) ? Math.min(90, Math.max(0, n)) : 0; };
  return { top: v(KEY.top), right: v(KEY.right), bottom: v(KEY.bottom), left: v(KEY.left) };
}

/** A crop the core accepts: 0–90 per cent a side, at least 5 per cent left each way. */
export function cropOk(c: Crop): boolean {
  return SIDES.every((s) => c[s] >= 0 && c[s] <= 90) && c.top + c.bottom <= 95 && c.left + c.right <= 95;
}

export function rotationOf(a: Record<string, unknown>): 0 | 90 | 180 | 270 {
  const r = Number(a.rotate ?? 0);
  return r === 90 || r === 180 || r === 270 ? r : 0;
}

/** Whether the picture is cropped, turned or mirrored. */
export function transformed(a: Record<string, unknown>): boolean {
  const c = cropOf(a);
  return SIDES.some((s) => c[s] > 0) || rotationOf(a) !== 0 || !!a.flipH || !!a.flipV;
}

/** The size the picture is shown at, in the original's pixels: cropped, then turned. */
export function shownSize(nw: number, nh: number, a: Record<string, unknown>): [number, number] {
  const c = cropOf(a);
  const w = Math.max(1, nw * (1 - (c.left + c.right) / 100));
  const h = Math.max(1, nh * (1 - (c.top + c.bottom) / 100));
  const r = rotationOf(a);
  return r === 90 || r === 270 ? [h, w] : [w, h];
}

/** Snap a width dragged to `pct` of the column: to 25, 33, 50, 75 or 100 within 2 points, else
 *  to whole per cents; `free` (Alt held) turns the snapping off. Always 10–100. */
export function snapWidth(pct: number, free = false): number {
  const p = Math.min(100, Math.max(10, pct));
  if (free) return Math.round(p * 10) / 10;
  const near = SNAP_STEPS.find((s) => Math.abs(s - p) <= 2);
  return near ?? Math.round(p);
}

/** The next width from the keyboard: 5 points (or `big` 10) up or down, from `current`. */
export function stepWidth(current: number, dir: 1 | -1, big = false): number {
  const step = big ? 10 : 5;
  const next = dir > 0 ? Math.floor(current / step) * step + step : Math.ceil(current / step) * step - step;
  return Math.min(100, Math.max(10, next));
}

function change(editor: Editor, pos: number, attrs: Record<string, unknown>): boolean {
  const node = editor.state.doc.nodeAt(pos);
  if (!node || node.type.name !== "image") return false;
  const tr = editor.state.tr.setNodeMarkup(pos, undefined, { ...node.attrs, ...attrs });
  tr.setSelection(NodeSelection.create(tr.doc, pos));
  // Each Picture Format change is its own undo step, however quickly they follow each other.
  editor.view.dispatch(closeHistory(tr));
  return true;
}

/** Picture Format › Size: the width as a share of the column (null: as large as fits). */
export function resizePicture(editor: Editor, pos: number, width: number | null): boolean {
  return change(editor, pos, { width: width == null ? null : Math.min(100, Math.max(10, Math.round(width * 10) / 10)) });
}

/** Picture Format › Crop: what is cut from each side (all zero: no crop). */
export function cropPicture(editor: Editor, pos: number, c: Crop): boolean {
  if (!cropOk(c)) return false;
  const r = (n: number) => (n > 0 ? Math.round(n * 10) / 10 : null);
  return change(editor, pos, { cropTop: r(c.top), cropRight: r(c.right), cropBottom: r(c.bottom), cropLeft: r(c.left) });
}

/** Picture Format › Rotate: a quarter turn right (clockwise) or left. */
export function rotatePicture(editor: Editor, pos: number, dir: "right" | "left"): boolean {
  const node = editor.state.doc.nodeAt(pos);
  if (!node) return false;
  const r = (rotationOf(node.attrs) + (dir === "right" ? 90 : 270)) % 360;
  return change(editor, pos, { rotate: r || null });
}

/** Picture Format › Rotate › Flip: mirrored as the picture is seen now. The mirror is applied
 *  before the turn (Word's order), so a turned picture's turn is reversed with it. */
export function flipPicture(editor: Editor, pos: number, axis: "h" | "v"): boolean {
  const node = editor.state.doc.nodeAt(pos);
  if (!node) return false;
  const r = (360 - rotationOf(node.attrs)) % 360;
  const k = axis === "h" ? "flipH" : "flipV";
  return change(editor, pos, { rotate: r || null, [k]: node.attrs[k] ? null : true });
}

/** Picture Format › Reset: as placed (no crop, no turn, no mirror, as large as fits). */
export function resetPicture(editor: Editor, pos: number): boolean {
  return change(editor, pos, { width: null, cropTop: null, cropRight: null, cropBottom: null, cropLeft: null, rotate: null, flipH: null, flipV: null });
}

/** The picture's width now, in per cent of the column: its own, or what it is drawn at. */
export function currentWidth(editor: Editor, pos: number, node: PMNode): number {
  const w = node.attrs.width as number | null;
  if (w != null) return w;
  const dom = editor.view.nodeDOM(pos) as HTMLElement | null;
  const box = dom?.querySelector<HTMLElement>(".fo-figure-frame");
  const col = columnWidth(editor);
  const bw = box?.getBoundingClientRect().width ?? 0;
  return bw > 0 && col > 0 ? Math.min(100, Math.max(10, (bw / col) * 100)) : 100;
}

/** The width of the paper's column in screen pixels. */
export function columnWidth(editor: Editor): number {
  const el = editor.view.dom as HTMLElement;
  const cs = typeof getComputedStyle === "function" ? getComputedStyle(el) : null;
  const pad = cs ? (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0) : 0;
  return Math.max(0, el.clientWidth - pad);
}

/** Draw a picture cropped, mirrored and turned (the paper's view of the export): `box` gets the
 *  shown proportions, `clip` holds the cropped picture turned about its centre, `img` the whole
 *  original placed so only the kept part shows. `natural` is the original's size in pixels. */
export function paintTransform(box: HTMLElement, clip: HTMLElement, img: HTMLImageElement, a: Record<string, unknown>, natural: [number, number] | null,
  autoWidth: boolean): void {
  const reset = () => {
    box.style.aspectRatio = "";
    clip.removeAttribute("style");
    img.style.position = ""; img.style.left = ""; img.style.top = ""; img.style.width = ""; img.style.height = ""; img.style.maxWidth = ""; img.style.maxHeight = "";
    delete box.dataset.transformed;
  };
  if (!transformed(a) || !natural) { reset(); return; }
  const [nw, nh] = natural;
  const [vw, vh] = shownSize(nw, nh, a);
  const c = cropOf(a);
  const r = rotationOf(a);
  const sideways = r === 90 || r === 270;
  box.dataset.transformed = "";
  box.style.aspectRatio = `${vw} / ${vh}`;
  // As large as fits (never enlarged, at most 6 inches tall), unless a width is set: the box
  // holds only positioned layers, so it is given its width.
  if (autoWidth) box.style.width = `min(100%, ${Math.round(vw)}px, ${Math.round((576 * vw) / vh)}px)`;
  const cw = 100 - c.left - c.right;
  const ch = 100 - c.top - c.bottom;
  Object.assign(clip.style, {
    position: "absolute", overflow: "hidden", left: "50%", top: "50%",
    width: sideways ? `${(vh / vw) * 100}%` : "100%", height: sideways ? `${(vw / vh) * 100}%` : "100%",
    transform: `translate(-50%, -50%) rotate(${r}deg) scale(${a.flipH ? -1 : 1}, ${a.flipV ? -1 : 1})`,
  });
  Object.assign(img.style, {
    position: "absolute", maxWidth: "none", maxHeight: "none",
    width: `${(100 / cw) * 100}%`, height: `${(100 / ch) * 100}%`,
    left: `${(-c.left / cw) * 100}%`, top: `${(-c.top / ch) * 100}%`,
  });
}

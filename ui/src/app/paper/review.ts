// The paper's review parts on TipTap/ProseMirror (MIT):
// - `image` and `caption` nodes matching the core's contract (`image{assetId, alt}` plus the
//   figure's `evidenceId` and credited `sourceId` when it came from Glass Screen);
// - comment ranges: positions in the editor ↔ the core's plain-text offsets of a passage (code
//   points; citations read "[citation]", notes "[note]", line breaks "\n"), so a comment names
//   exactly the words the core reads back from the saved paper;
// - highlights of commented words, drawn as decorations (the document is not changed).
import { Extension, Node, mergeAttributes } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { NodeSelection, Plugin, PluginKey } from "@tiptap/pm/state";
import type { Editor } from "@tiptap/core";
import { columnWidth, cropOf, currentWidth, paintTransform, snapWidth, stepWidth, type Crop } from "./pictureTransform.ts";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { FigureCaption } from "../../data/review.ts";
import { t } from "../../i18n/index.ts";
import type { CaptionSetup } from "../../contracts/CaptionSetup";
import type { ChapterSeparator } from "../../contracts/ChapterSeparator";
import { captionNumbers } from "./captionNumbers.ts";

export interface ImageAttrs {
  assetId: string; alt: string; evidenceId: string | null; sourceId: string | null;
  /** A figure stored as structure: numbered by its place, credited in the paper's style. */
  figure: boolean; figureTitle: string | null; figurePage: string | null;
  /** Picture Format › Arrange (ADR-0074): wrapping, side and width (per cent of the column). */
  wrap?: "inline" | "square" | "topBottom" | null; align?: "left" | "center" | "right" | null; width?: number | null;
  /** References › Insert caption: where the label goes (null: the paper's style decides). */
  captionPosition?: "above" | "below" | null;
  /** Picture Format › Crop and Rotate (wave 17): per cent cut from each side of the original,
   *  a clockwise quarter turn and mirroring (the picture file is never changed). */
  cropTop?: number | null; cropRight?: number | null; cropBottom?: number | null; cropLeft?: number | null;
  rotate?: number | null; flipH?: boolean | null; flipV?: boolean | null;
}
/** How the paper turns an image's ids into something to show, and a figure's structure into
 *  its label and credit (set by the paper; the core renders both). */
export interface ImageStorage {
  resolve: ((a: ImageAttrs) => Promise<string>) | null;
  caption: ((a: ImageAttrs, number: number, chapter?: { chapter: number; separator: ChapterSeparator } | null) => Promise<FigureCaption>) | null;
  /** Figure views to redraw when the order of figures or the paper's style changes. */
  views: Set<() => void>;
  /** The screen-only notices' buttons: Picture Format › Credit and Alt text for the picture at
   *  `pos` (set by the paper; the picture is selected first). */
  onCredit?: ((pos: number) => void) | null;
  onAlt?: ((pos: number) => void) | null;
  /** Picture Format › Crop by dragging: the picture being cropped (its position), if any. */
  cropping?: number | null;
}

/** Start (or, with null, end) cropping a picture by dragging its crop handles. */
export function setCropping(editor: Editor, pos: number | null): void {
  const s = (editor.storage as unknown as { image: ImageStorage }).image;
  s.cropping = pos;
  for (const v of s.views) v();
}

type Inline = { type?: string; text?: string; marks?: { type?: string }[]; attrs?: Record<string, unknown> };

/** One caption block (as export writes it) as a paragraph of the page: the words with their
 *  bold and italics, line breaks, and a citation drawn with the paper's own label. */
function captionLine(block: { content?: Inline[] }, cite: (a: Record<string, unknown>) => string): HTMLElement {
  const p = document.createElement("p");
  p.className = "fo-caption fo-figure-line";
  p.setAttribute("data-caption", "");
  for (const n of block.content ?? []) {
    if (n.type === "hardBreak") { p.appendChild(document.createElement("br")); continue; }
    if (n.type === "citation") {
      const c = document.createElement("span");
      c.className = "fo-cite";
      c.textContent = cite(n.attrs ?? {});
      p.appendChild(c);
      continue;
    }
    if (n.type !== "text" || !n.text) continue;
    let node: globalThis.Node = document.createTextNode(n.text);
    for (const m of n.marks ?? []) {
      const tag = m.type === "bold" ? "strong" : m.type === "italic" ? "em" : m.type === "underline" ? "u" : null;
      if (!tag) continue;
      const w = document.createElement(tag);
      w.appendChild(node);
      node = w;
    }
    p.appendChild(node);
  }
  return p;
}

/** The figure's label and credit as the page prints them, in the paper's style. When the core
 *  sends the caption blocks export writes (`above_blocks`, `below_blocks`), those are drawn, so
 *  screen and export agree word for word and place for place (APA 7: the bold label, the italic
 *  title on the next line, the picture, then the note; MLA, Chicago, IEEE: one caption below,
 *  or where the student chose). Without them (older cores), the same order from the fields. */
export function drawCaption(c: FigureCaption, above: HTMLElement, below: HTMLElement, position: "above" | "below" | null = null,
  cite: (a: Record<string, unknown>) => string = () => "[#]"): void {
  above.replaceChildren();
  below.replaceChildren();
  if (c.above_blocks || c.below_blocks) {
    for (const b of c.above_blocks ?? []) above.appendChild(captionLine(b as { content?: Inline[] }, cite));
    for (const b of c.below_blocks ?? []) below.appendChild(captionLine(b as { content?: Inline[] }, cite));
    return;
  }
  const line = (into: HTMLElement) => {
    const p = document.createElement("p");
    p.className = "fo-caption fo-figure-line";
    p.setAttribute("data-caption", "");
    into.appendChild(p);
    return p;
  };
  const runs = (el: HTMLElement) => {
    for (const r of c.credit_runs ?? []) {
      const n = r.italic ? document.createElement("em") : document.createElement("span");
      n.textContent = r.text;
      el.appendChild(n);
    }
  };
  // The student's chosen position (References › Insert caption, ADR-0074) moves the label; APA's
  // note with the credit stays below the figure.
  const labelAbove = position ? position === "above" : (c.label_above ?? c.above);
  if (c.above) {
    const head = line(labelAbove ? above : below);
    const label = document.createElement("strong");
    label.textContent = c.label;
    head.appendChild(label);
    if (c.title) { head.appendChild(document.createElement("br")); const t = document.createElement("em"); t.textContent = c.title; head.appendChild(t); }
    if (c.credit_runs?.length) runs(line(below));
    return;
  }
  const one = line(labelAbove ? above : below);
  const head = `${c.label} ${c.title ? `${c.title.replace(/\.$/, "")}. ` : ""}`;
  if (c.by_reference && c.credit_runs) one.append(`${head}${t("paper.figure.reproducedFrom")} ${cite({})}.`);
  else if (c.credit_runs?.length) { one.append(head); runs(one); }
  else one.append(head.trimEnd());
}

/** Draw every picture that has not been drawn yet (after the paper sets `resolve`). */
export function refreshImages(s: ImageStorage): void {
  for (const draw of s.views) draw();
}

const SVG = "http://www.w3.org/2000/svg";
/** Word's eight selection handles: corners and sides. */
const HANDLES = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

/** A crop as `image` attributes (zero sides unset). */
function cropAttrs(c: Crop): Record<string, number | null> {
  const r = (n: number) => (n > 0.05 ? Math.round(n * 10) / 10 : null);
  return { cropTop: r(c.top), cropRight: r(c.right), cropBottom: r(c.bottom), cropLeft: r(c.left) };
}
/** A small "info" icon (Lucide's shape) for the screen-only notices. */
function infoIcon(): SVGElement {
  const svg = document.createElementNS(SVG, "svg");
  for (const [k, v] of Object.entries({ width: "14", height: "14", viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", "stroke-width": "2", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true", focusable: "false" })) svg.setAttribute(k, v);
  const circle = document.createElementNS(SVG, "circle");
  circle.setAttribute("cx", "12"); circle.setAttribute("cy", "12"); circle.setAttribute("r", "10");
  const a = document.createElementNS(SVG, "path");
  a.setAttribute("d", "M12 16v-4M12 8h.01");
  svg.append(circle, a);
  return svg;
}

/** A quiet notice under a picture, on screen only (never printed or exported): an icon, one line
 *  and one button. */
function notice(text: string, button: string, onPress: (() => void) | null, why?: string): HTMLElement {
  const n = document.createElement("div");
  n.className = "fo-figure-notice";
  n.setAttribute("role", "note");
  n.appendChild(infoIcon());
  const words = document.createElement("span");
  words.textContent = text;
  if (why) words.title = why;
  n.appendChild(words);
  if (onPress) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "fo-secondary fo-figure-notice-btn";
    b.textContent = button;
    b.addEventListener("click", (e) => { e.preventDefault(); onPress(); });
    n.appendChild(b);
  }
  return n;
}

export const FigureImage = Node.create<object, ImageStorage>({
  name: "image",
  group: "block",
  atom: true,
  draggable: true,
  selectable: true,
  addStorage() {
    return { resolve: null, caption: null, views: new Set<() => void>(), onCredit: null, onAlt: null, cropping: null };
  },
  addAttributes() {
    const plain = (name: string, html: string, fallback: string | null) => ({
      default: fallback,
      parseHTML: (el: HTMLElement) => el.getAttribute(html) ?? fallback,
      renderHTML: (a: Record<string, unknown>) => (a[name] != null ? { [html]: a[name] } : {}),
    });
    const num = (name: string) => ({
      default: null,
      parseHTML: (el: HTMLElement) => { const v = Number(el.getAttribute(`data-${name.toLowerCase()}`)); return el.hasAttribute(`data-${name.toLowerCase()}`) && Number.isFinite(v) ? v : null; },
      renderHTML: (a: Record<string, unknown>) => (a[name] != null ? { [`data-${name.toLowerCase()}`]: String(a[name]) } : {}),
    });
    const flag = (name: string) => ({
      default: null,
      parseHTML: (el: HTMLElement) => (el.hasAttribute(`data-${name.toLowerCase()}`) ? true : null),
      renderHTML: (a: Record<string, unknown>) => (a[name] ? { [`data-${name.toLowerCase()}`]: "" } : {}),
    });
    return {
      assetId: plain("assetId", "data-asset", null),
      alt: plain("alt", "alt", ""),
      evidenceId: plain("evidenceId", "data-evidence", null),
      sourceId: plain("sourceId", "data-source", null),
      figure: {
        default: false,
        parseHTML: (el: HTMLElement) => el.hasAttribute("data-figure"),
        renderHTML: (a: Record<string, unknown>) => (a.figure ? { "data-figure": "" } : {}),
      },
      figureTitle: plain("figureTitle", "data-figure-title", null),
      figurePage: plain("figurePage", "data-figure-page", null),
      wrap: plain("wrap", "data-wrap", null),
      align: plain("align", "data-align", null),
      width: {
        default: null,
        parseHTML: (el: HTMLElement) => { const w = Number(el.getAttribute("data-width")); return Number.isFinite(w) && w > 0 ? w : null; },
        renderHTML: (a: Record<string, unknown>) => (a.width != null ? { "data-width": String(a.width) } : {}),
      },
      captionPosition: plain("captionPosition", "data-caption-position", null),
      cropTop: num("cropTop"), cropRight: num("cropRight"), cropBottom: num("cropBottom"), cropLeft: num("cropLeft"), rotate: num("rotate"),
      flipH: flag("flipH"), flipV: flag("flipV"),
    };
  },
  parseHTML() {
    return [{ tag: "img[data-asset]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["img", mergeAttributes(HTMLAttributes, { class: "fo-figure-img" })];
  },
  // The keyboard way to resize (wave 17): with the picture selected, Alt+Shift+→ and ← make it
  // 5 points of the column wider or narrower (Picture Format's Width field does the same).
  addKeyboardShortcuts() {
    const step = (dir: 1 | -1) => () => {
      const sel = this.editor.state.selection;
      if (!(sel instanceof NodeSelection) || sel.node.type.name !== "image" || !this.editor.isEditable) return false;
      const w = stepWidth(currentWidth(this.editor, sel.from, sel.node), dir);
      const tr = this.editor.state.tr.setNodeMarkup(sel.from, undefined, { ...sel.node.attrs, width: w });
      tr.setSelection(NodeSelection.create(tr.doc, sel.from));
      this.editor.view.dispatch(tr);
      return true;
    };
    return { "Alt-Shift-ArrowRight": step(1), "Alt-Shift-ArrowLeft": step(-1) };
  },
  addProseMirrorPlugins() {
    const storage = this.storage;
    // When the paper changes, every figure's number may change: redraw them.
    return [new Plugin({
      key: new PluginKey("folioFigureNumbers"),
      view: () => ({
        update: (view, prev) => { if (!view.state.doc.eq(prev.doc)) for (const v of storage.views) v(); },
      }),
    })];
  },
  addNodeView() {
    // The figure as the page prints it (WYSIWYG): its caption lines where the paper's style puts
    // them, the picture at its side and width, a square wrap floating it so the next paragraphs
    // flow beside it. Editing is on Picture Format (title, alt text, credit); only quiet notices
    // with a button sit under a picture that lacks a credit or alt text, on screen only.
    return ({ node: initial, editor, getPos }) => {
      let node = initial;
      const storage = (editor.storage as unknown as { image: ImageStorage }).image;
      const cite = (a: Record<string, unknown>) => {
        const c = (editor.storage as unknown as { citation?: { label: (x: never) => string } }).citation;
        return c ? c.label({ citationId: a.citationId ?? null, claimId: a.claimId ?? null, evidenceIds: a.evidenceIds ?? [], sourceIds: a.sourceIds ?? [], locator: a.locator ?? null } as never) : "[#]";
      };
      const dom = document.createElement("div");
      dom.className = "fo-figure";
      dom.setAttribute("data-segment-id", String(node.attrs.segmentId ?? ""));
      const above = document.createElement("div");
      above.className = "fo-figure-caption";
      const frame = document.createElement("div");
      frame.className = "fo-figure-body";
      const box = document.createElement("span");
      box.className = "fo-figure-frame";
      // The cropped picture, turned about its centre (Picture Format › Crop and Rotate).
      const clip = document.createElement("span");
      clip.className = "fo-figure-clip";
      const img = document.createElement("img");
      img.className = "fo-figure-img";
      img.draggable = false;
      clip.appendChild(img);
      box.appendChild(clip);
      // Word's selection handles: drag to resize (the proportions stay), snapping to the size steps.
      const handles = HANDLES.map((h) => {
        const el = document.createElement("span");
        el.className = "fo-figure-handle";
        el.dataset.h = h;
        el.setAttribute("aria-hidden", "true");
        el.contentEditable = "false";
        box.appendChild(el);
        return el;
      });
      const live = document.createElement("span");
      live.className = "fo-figure-size";
      live.setAttribute("aria-live", "polite");
      live.contentEditable = "false";
      box.appendChild(live);
      // Crop by dragging: the whole picture with the kept part outlined and black crop handles.
      const cropLayer = document.createElement("span");
      cropLayer.className = "fo-crop-layer";
      cropLayer.contentEditable = "false";
      const cropRect = document.createElement("span");
      cropRect.className = "fo-crop-rect";
      cropLayer.appendChild(cropRect);
      for (const h of HANDLES) {
        const el = document.createElement("span");
        el.className = "fo-crop-handle";
        el.dataset.h = h;
        el.title = t("insert.crop.handle");
        cropRect.appendChild(el);
      }
      const cropBar = document.createElement("div");
      cropBar.className = "fo-crop-bar";
      cropBar.contentEditable = "false";
      frame.appendChild(box);
      frame.appendChild(cropBar);
      const below = document.createElement("div");
      below.className = "fo-figure-caption";
      const status = document.createElement("div");
      status.className = "fo-figure-status";
      status.dataset.role = "picture-status";
      const notices = document.createElement("div");
      notices.className = "fo-figure-notices";
      notices.contentEditable = "false";
      dom.append(above, frame, status, below, notices);

      const a = () => node.attrs as ImageAttrs;
      const position = () => (typeof getPos === "function" ? getPos() : undefined);
      const press = (f: ((pos: number) => void) | null | undefined) => {
        if (!f) return null;
        return () => { const pos = position(); if (pos != null) f(pos); };
      };
      let caption: FigureCaption | null = null;
      let captionNote: string | null = null;
      const drawNotices = () => {
        notices.replaceChildren();
        if (captionNote) notices.appendChild(notice(captionNote, "", null));
        if (a().figure && caption) {
          if (caption.note) notices.appendChild(notice(t("paper.figure.noCredit"), t("paper.figure.addCredit"), press(storage.onCredit), caption.note));
          else if (caption.missing.length) notices.appendChild(notice(t("paper.figure.creditMissing", { fields: caption.missing.join(", ") }), t("paper.figure.credit"), press(storage.onCredit)));
        }
        if (!(a().alt ?? "").trim()) notices.appendChild(notice(t("paper.figure.noAlt"), t("paper.figure.addAlt"), press(storage.onAlt)));
      };
      let drawn = "";
      const drawCaptionNow = () => {
        if (!a().figure) { above.replaceChildren(); below.replaceChildren(); caption = null; captionNote = null; drawNotices(); return; }
        const pos = position();
        // Numbered as the export numbers it: by place, with the chapter where the paper asks.
        const setup = (editor.storage as unknown as { crossRef?: { captions?: CaptionSetup } }).crossRef?.captions ?? {};
        const c = pos == null ? null : captionNumbers(editor.state.doc, setup).get(pos) ?? null;
        const number = c?.n ?? (pos == null ? 1 : figureNumberAt(editor.state.doc, pos));
        const chapter = c && c.chapter != null && c.separator ? { chapter: c.chapter, separator: c.separator } : null;
        const key = `${number}:${JSON.stringify(chapter)}:${JSON.stringify(a())}`;
        if (!storage.caption) { captionNote = t("paper.figure.captionsDesktop"); drawNotices(); return; }
        if (key === drawn) return;
        drawn = key;
        storage.caption(a(), number, chapter).then(
          (c) => { if (drawn === key) { caption = c; captionNote = null; drawCaption(c, above, below, a().captionPosition ?? null, cite); drawNotices(); } },
          () => { if (drawn === key) { caption = null; captionNote = t("paper.figure.captionFailed"); drawNotices(); } },
        );
      };
      const redraw = () => { drawn = ""; drawCaptionNow(); };
      // Picture Format › Arrange (ADR-0074): the side, the wrapping and the width, as the export
      // keeps them. A square wrap at a side floats the figure (picture and caption) so the words
      // flow beside it; otherwise the picture has its own lines at its side and the caption runs
      // the column's width, as exported.
      const arrange = () => {
        const wrap = a().wrap ?? "inline";
        const align = a().align ?? "center";
        dom.dataset.wrap = wrap;
        dom.dataset.align = align;
        const floats = wrap === "square" && align !== "center";
        dom.dataset.float = floats ? "" : undefined as unknown as string;
        if (!floats) delete dom.dataset.float;
        const w = a().width;
        dom.style.width = floats ? `${w ?? 50}%` : "";
        box.style.width = !floats && w != null ? `${w}%` : "";
        const cropping = storage.cropping != null && storage.cropping === position();
        if (cropping) paintCrop();
        else {
          cropLayer.remove();
          cropBar.replaceChildren();
          delete dom.dataset.cropping;
          paintTransform(box, clip, img, a() as unknown as Record<string, unknown>, natural, !floats && w == null);
        }
      };
      // The original's size, once the picture has loaded (crop and turn need its proportions).
      let natural: [number, number] | null = null;
      img.addEventListener("load", () => { natural = img.naturalWidth && img.naturalHeight ? [img.naturalWidth, img.naturalHeight] : null; arrange(); });

      // ---- Resizing with the handles -------------------------------------------------------
      const commitWidth = (pct: number) => {
        const pos = position();
        if (pos == null) return;
        const n = editor.state.doc.nodeAt(pos);
        if (!n || n.type.name !== "image") return;
        const tr = editor.state.tr.setNodeMarkup(pos, undefined, { ...n.attrs, width: pct });
        tr.setSelection(NodeSelection.create(tr.doc, pos));
        editor.view.dispatch(tr);
      };
      for (const el of handles) {
        el.addEventListener("pointerdown", (e) => {
          if (!editor.isEditable || storage.cropping != null) return;
          e.preventDefault();
          e.stopPropagation();
          const h = el.dataset.h ?? "se";
          const start = box.getBoundingClientRect();
          const col = columnWidth(editor) || frame.getBoundingClientRect().width || 1;
          const aspect = start.width / Math.max(1, start.height);
          const floats = dom.dataset.float != null;
          let pct = (start.width / col) * 100;
          el.setPointerCapture?.(e.pointerId);
          const move = (m: PointerEvent) => {
            const dx = (m.clientX - e.clientX) * (h.includes("w") ? -1 : 1);
            const dy = (m.clientY - e.clientY) * (h.includes("n") ? -1 : 1);
            // Corners follow the larger pull; sides their own direction. The height follows.
            const grow = h.length === 2 ? Math.max(dx, dy * aspect) : h === "n" || h === "s" ? dy * aspect : dx;
            pct = snapWidth(((start.width + grow) / col) * 100, m.altKey);
            if (floats) dom.style.width = `${pct}%`; else box.style.width = `${pct}%`;
            live.textContent = t("insert.resize.live", { n: Math.round(pct) });
            dom.dataset.resizing = "";
          };
          const up = () => {
            window.removeEventListener("pointermove", move);
            window.removeEventListener("pointerup", up);
            delete dom.dataset.resizing;
            live.textContent = "";
            if (Math.abs(pct - (start.width / col) * 100) >= 0.5) commitWidth(pct); else arrange();
          };
          window.addEventListener("pointermove", move);
          window.addEventListener("pointerup", up);
        });
      }

      // ---- Cropping by dragging ------------------------------------------------------------
      let crop: Crop = cropOf(a() as unknown as Record<string, unknown>);
      const placeRect = () => {
        Object.assign(cropRect.style, { top: `${crop.top}%`, right: `${crop.right}%`, bottom: `${crop.bottom}%`, left: `${crop.left}%` });
      };
      const endCrop = (keep: boolean) => {
        document.removeEventListener("keydown", cropKeys, true);
        const pos = position();
        storage.cropping = null;
        if (keep && pos != null) {
          const n = editor.state.doc.nodeAt(pos);
          if (n) {
            const tr = editor.state.tr.setNodeMarkup(pos, undefined, { ...n.attrs, ...cropAttrs(crop) });
            tr.setSelection(NodeSelection.create(tr.doc, pos));
            editor.view.dispatch(tr);
          }
        }
        for (const v of storage.views) v();
        editor.view.focus();
      };
      const cropKeys = (e: KeyboardEvent) => {
        if (storage.cropping == null || storage.cropping !== position()) return;
        if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); endCrop(true); }
        else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); endCrop(false); }
      };
      const paintCrop = () => {
        if (!cropLayer.isConnected) {
          crop = cropOf(a() as unknown as Record<string, unknown>);
          box.appendChild(cropLayer);
          document.addEventListener("keydown", cropKeys, true);
          const hint = document.createElement("span");
          hint.className = "fo-crop-hint";
          hint.textContent = t("insert.crop.modeHint");
          const keepBtn = document.createElement("button");
          keepBtn.type = "button";
          keepBtn.className = "fo-primary";
          keepBtn.textContent = t("insert.crop.keep");
          keepBtn.addEventListener("click", (e) => { e.preventDefault(); endCrop(true); });
          const cancelBtn = document.createElement("button");
          cancelBtn.type = "button";
          cancelBtn.className = "fo-secondary";
          cancelBtn.textContent = t("insert.crop.cancel");
          cancelBtn.addEventListener("click", (e) => { e.preventDefault(); endCrop(false); });
          cropBar.replaceChildren(hint, keepBtn, cancelBtn);
        }
        dom.dataset.cropping = "";
        // The whole original, upright, so every side can be pulled in or let out.
        paintTransform(box, clip, img, {}, null, false);
        if (natural) box.style.aspectRatio = `${natural[0]} / ${natural[1]}`;
        placeRect();
      };
      cropRect.addEventListener("pointerdown", (e) => {
        const el = e.target instanceof HTMLElement ? e.target : null;
        const h = el?.dataset.h;
        if (!h) return;
        e.preventDefault();
        e.stopPropagation();
        const r = box.getBoundingClientRect();
        const from = { ...crop };
        const move = (m: PointerEvent) => {
          const dx = ((m.clientX - e.clientX) / Math.max(1, r.width)) * 100;
          const dy = ((m.clientY - e.clientY) / Math.max(1, r.height)) * 100;
          const next = { ...from };
          if (h.includes("n")) next.top = Math.min(90, Math.max(0, from.top + dy));
          if (h.includes("s")) next.bottom = Math.min(90, Math.max(0, from.bottom - dy));
          if (h.includes("w")) next.left = Math.min(90, Math.max(0, from.left + dx));
          if (h.includes("e")) next.right = Math.min(90, Math.max(0, from.right - dx));
          if (next.top + next.bottom > 95) { if (h.includes("n")) next.top = 95 - next.bottom; else next.bottom = 95 - next.top; }
          if (next.left + next.right > 95) { if (h.includes("w")) next.left = 95 - next.right; else next.right = 95 - next.left; }
          crop = next;
          placeRect();
        };
        const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
        window.addEventListener("pointermove", move);
        window.addEventListener("pointerup", up);
      });
      const drawAll = () => {
        arrange();
        img.alt = a().alt ?? "";
        drawCaptionNow();
        drawNotices();
      };

      // The picture: asked for once the paper has set `resolve` (a reopened paper draws its
      // figures before that, so a later redraw asks again).
      let asked = false;
      const load = () => {
        if (asked) return;
        if (!storage.resolve) { status.textContent = t("paper.figure.picturesDesktop"); return; }
        asked = true;
        status.textContent = t("paper.loadingThePicture");
        storage.resolve(a()).then(
          (url) => { img.src = url; status.remove(); },
          () => { status.textContent = t("paper.figure.pictureFailed"); },
        );
      };
      const redrawAll = () => { load(); redraw(); arrange(); drawNotices(); };
      load();
      drawAll();
      storage.views.add(redrawAll);
      return {
        dom,
        update: (next) => {
          if (next.type !== node.type || next.attrs.assetId !== node.attrs.assetId || next.attrs.evidenceId !== node.attrs.evidenceId
            || !!next.attrs.figure !== !!node.attrs.figure) return false;
          node = next;
          drawAll();
          return true;
        },
        stopEvent: (e) => e.target instanceof Element && ((notices.contains(e.target) && e.target.closest("button") != null)
          || e.target.closest(".fo-figure-handle, .fo-crop-layer, .fo-crop-bar") != null),
        ignoreMutation: () => true,
        destroy: () => { storage.views.delete(redrawAll); document.removeEventListener("keydown", cropKeys, true); },
      };
    };
  },
});

export const Caption = Node.create({
  name: "caption",
  group: "block",
  content: "inline*",
  parseHTML() {
    return [{ tag: "p[data-caption]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["p", mergeAttributes(HTMLAttributes, { "data-caption": "", class: "fo-caption" }), 0];
  },
});

// ---------------------------------------------------------------------------------------------
// Offsets: the core's plain text of a passage

const units = (s: string) => Array.from(s).length;

/** The plain text the core reads for an inline node. */
export function plainOf(n: PMNode): string {
  if (n.isText) return n.text ?? "";
  switch (n.type.name) {
    case "hardBreak": return "\n";
    case "citation": return "[citation]";
    case "footnote": return "[note]";
    default: return "";
  }
}

/** The core's plain text of a text block. */
export function plainText(block: PMNode): string {
  let out = "";
  block.forEach((c) => { out += plainOf(c); });
  return out;
}

/** Plain-text offset of a position inside a text block (offset counted from the block's start). */
export function plainOffset(block: PMNode, pmOffset: number): number {
  let acc = 0;
  block.forEach((child, offset) => {
    if (offset >= pmOffset) return;
    if (child.isText) acc += units((child.text ?? "").slice(0, Math.min(child.nodeSize, pmOffset - offset)));
    else acc += units(plainOf(child));
  });
  return acc;
}

/** Position inside a text block (from its start) of a plain-text offset. */
export function pmOffset(block: PMNode, plain: number): number {
  let acc = 0;
  let result: number | null = null;
  block.forEach((child, offset) => {
    if (result !== null) return;
    const t = plainOf(child);
    const n = units(t);
    if (plain <= acc) { result = offset; return; }
    if (plain < acc + n) {
      // Inside a text node: count its code points; inside an atom: just after it.
      result = child.isText ? offset + Array.from(t).slice(0, plain - acc).join("").length : offset + child.nodeSize;
      return;
    }
    acc += n;
  });
  return result ?? block.content.size;
}

export interface Selected { segmentId: string; start: number; end: number; quote: string }

/** The selected words as the core will read them, or why there are none. */
export function selectedRange(doc: PMNode, from: number, to: number): Selected | string {
  if (from === to) return "Select the words you want to comment on.";
  const $f = doc.resolve(from);
  const $t = doc.resolve(to);
  if (!$f.sameParent($t) || !$f.parent.isTextblock) return "Select words within one passage.";
  const seg = $f.parent.attrs.segmentId as string | null;
  if (!seg) return "This passage is not saved yet.";
  const start = plainOffset($f.parent, $f.parentOffset);
  const end = plainOffset($f.parent, $t.parentOffset);
  const quote = Array.from(plainText($f.parent)).slice(start, end).join("");
  if (!quote.trim()) return "Select some words, not only spaces.";
  return { segmentId: seg, start, end, quote };
}

/** Editor positions of a plain-text range in a passage, or null when the passage is not there. */
export function rangeOf(doc: PMNode, segmentId: string, start: number, end: number): { from: number; to: number } | null {
  let out: { from: number; to: number } | null = null;
  doc.descendants((n, pos) => {
    if (out) return false;
    if (n.isTextblock && n.attrs.segmentId === segmentId) {
      out = { from: pos + 1 + pmOffset(n, start), to: pos + 1 + pmOffset(n, end) };
      return false;
    }
    return true;
  });
  return out;
}

// ---------------------------------------------------------------------------------------------
// Comment highlights

export interface Mark {
  id: string; segmentId: string; start: number; end: number; active: boolean; suggested: boolean;
  /** The comment's colour (a token, ADR-0066) and the words a screen reader hears at its end
   *  ("comment 2 by Ana Lima"). */
  colour?: string | undefined; label?: string | undefined;
}
export const commentKey = new PluginKey<Mark[]>("folioComments");

export const CommentMarks = Extension.create({
  name: "commentMarks",
  addProseMirrorPlugins() {
    return [new Plugin<Mark[]>({
      key: commentKey,
      state: {
        init: () => [],
        apply: (tr, v) => (tr.getMeta(commentKey) as Mark[] | undefined) ?? v,
      },
      props: {
        decorations(state) {
          const marks = commentKey.getState(state) ?? [];
          if (!marks.length) return null;
          const decos: Decoration[] = [];
          for (const m of marks) {
            const r = rangeOf(state.doc, m.segmentId, m.start, m.end);
            if (!r || r.from >= r.to) continue;
            // A class per comment as well: two comments on the same words share one span.
            const cls = `fo-comment-mark fo-c-${m.id}${m.active ? " fo-comment-active" : ""}${m.suggested ? " fo-comment-suggested" : ""}${m.colour ? " fo-comment-coloured" : ""}`;
            decos.push(Decoration.inline(r.from, r.to, { class: cls, "data-comment": m.id, ...(m.colour ? { style: `--fo-c: ${m.colour}` } : {}) }));
            if (m.label) {
              const label = m.label;
              decos.push(Decoration.widget(r.to, () => {
                const s = document.createElement("span");
                s.className = "fo-sr-only";
                s.textContent = ` [${label}] `;
                return s;
              }, { side: -1, key: `cl-${m.id}-${label}`, ignoreSelection: true }));
            }
          }
          return DecorationSet.create(state.doc, decos);
        },
      },
    })];
  },
});

// ---------------------------------------------------------------------------------------------
// Placing a figure

/** A figure's number at `pos`: the pictures before it, plus one (counted, never stored). */
export function figureNumberAt(doc: PMNode, pos: number): number {
  let n = 0;
  doc.descendants((node, p) => {
    if (p >= pos) return false;
    if (node.type.name === "image" || node.type.name === "chart") n += 1;
    return true;
  });
  return n + 1;
}

/** Where a figure goes: after the top-level block holding the cursor. */
export function figurePlace(doc: PMNode, selectionTo: number): number {
  const $to = doc.resolve(selectionTo);
  return $to.depth >= 1 ? $to.after(1) : doc.content.size;
}

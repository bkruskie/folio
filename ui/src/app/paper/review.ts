// The paper's review parts on TipTap/ProseMirror (MIT):
// - `image` and `caption` nodes matching the core's contract (`image{assetId, alt}` plus the
//   figure's `evidenceId` and credited `sourceId` when it came from Glass Screen);
// - comment ranges: positions in the editor ↔ the core's plain-text offsets of a passage (code
//   points; citations read "[citation]", notes "[note]", line breaks "\n"), so a comment names
//   exactly the words the core reads back from the saved paper;
// - highlights of commented words, drawn as decorations (the document is not changed).
import { Extension, Node, mergeAttributes } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { FigureCaption } from "../../data/review.ts";

export interface ImageAttrs {
  assetId: string; alt: string; evidenceId: string | null; sourceId: string | null;
  /** A figure stored as structure: numbered by its place, credited in the paper's style. */
  figure: boolean; figureTitle: string | null; figurePage: string | null;
  /** Picture Format › Arrange (ADR-0074): wrapping, side and width (per cent of the column). */
  wrap?: "inline" | "square" | "topBottom" | null; align?: "left" | "center" | "right" | null; width?: number | null;
  /** References › Insert caption: where the label goes (null: the paper's style decides). */
  captionPosition?: "above" | "below" | null;
}
/** How the paper turns an image's ids into something to show, and a figure's structure into
 *  its label and credit (set by the paper; the core renders both). */
export interface ImageStorage {
  resolve: ((a: ImageAttrs) => Promise<string>) | null;
  caption: ((a: ImageAttrs, number: number) => Promise<FigureCaption>) | null;
  /** Figure views to redraw when the order of figures or the paper's style changes. */
  views: Set<() => void>;
}

/** The figure's label and credit as DOM: APA above (label, title) and below (note); other
 *  styles one line below. The words are the core's (crates/cite). */
export function drawCaption(c: FigureCaption, above: HTMLElement, below: HTMLElement, position: "above" | "below" | null = null): void {
  above.replaceChildren();
  below.replaceChildren();
  // The student's chosen position (References › Insert caption, ADR-0074) moves the label; APA's
  // note with the credit stays below the figure.
  const labelAbove = position ? position === "above" : (c.label_above ?? c.above);
  if (c.above && !labelAbove) {
    const head = document.createElement("div");
    const label = document.createElement("strong");
    label.textContent = c.label;
    head.appendChild(label);
    if (c.title) { head.appendChild(document.createElement("br")); const t = document.createElement("em"); t.textContent = c.title; head.appendChild(t); }
    below.appendChild(head);
  }
  const statusTo = below;
  if (!c.above && labelAbove) {
    const swap = above;
    above = below;
    below = swap;
  }
  const runs = (el: HTMLElement) => {
    for (const r of c.credit_runs ?? []) {
      const n = r.italic ? document.createElement("em") : document.createElement("span");
      n.textContent = r.text;
      el.appendChild(n);
    }
  };
  if (c.above && labelAbove) {
    const label = document.createElement("strong");
    label.textContent = c.label;
    above.appendChild(label);
    if (c.title) {
      above.appendChild(document.createElement("br"));
      const t = document.createElement("em");
      t.textContent = c.title;
      above.appendChild(t);
    }
    runs(below);
  } else if (c.above) {
    runs(below);
  } else {
    below.append(`${c.label} ${c.title ? `${c.title.replace(/\.$/, "")}. ` : ""}`);
    if (c.by_reference && c.credit_runs) below.append("Reproduced from [reference number].");
    else runs(below);
  }
  if (c.note) {
    const n = document.createElement("div");
    n.className = "fo-figure-status";
    n.textContent = c.note;
    statusTo.appendChild(n);
  } else if (c.missing.length) {
    const n = document.createElement("div");
    n.className = "fo-figure-status";
    n.textContent = `The source has no ${c.missing.join(", ")}; the credit leaves it out.`;
    statusTo.appendChild(n);
  }
}

/** Draw every picture that has not been drawn yet (after the paper sets `resolve`). */
export function refreshImages(s: ImageStorage): void {
  for (const draw of s.views) draw();
}

export const FigureImage = Node.create<object, ImageStorage>({
  name: "image",
  group: "block",
  atom: true,
  draggable: true,
  selectable: true,
  addStorage() {
    return { resolve: null, caption: null, views: new Set<() => void>() };
  },
  addAttributes() {
    const plain = (name: string, html: string, fallback: string | null) => ({
      default: fallback,
      parseHTML: (el: HTMLElement) => el.getAttribute(html) ?? fallback,
      renderHTML: (a: Record<string, unknown>) => (a[name] != null ? { [html]: a[name] } : {}),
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
    };
  },
  parseHTML() {
    return [{ tag: "img[data-asset]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["img", mergeAttributes(HTMLAttributes, { class: "fo-figure-img" })];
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
    return ({ node: initial, editor, getPos }) => {
      let node = initial;
      const storage = (editor.storage as unknown as { image: ImageStorage }).image;
      const dom = document.createElement("div");
      dom.className = "fo-figure";
      dom.setAttribute("data-segment-id", String(node.attrs.segmentId ?? ""));
      const above = document.createElement("div");
      above.className = "fo-figure-caption";
      const img = document.createElement("img");
      img.className = "fo-figure-img";
      const below = document.createElement("div");
      below.className = "fo-figure-caption";
      const status = document.createElement("div");
      status.className = "fo-figure-status";
      status.dataset.role = "picture-status";
      const alt = document.createElement("div");
      alt.className = "fo-figure-status";
      const tools = document.createElement("div");
      tools.className = "fo-figure-tools";
      dom.append(above, img, status, alt, below, tools);

      const a = () => node.attrs as ImageAttrs;
      const position = () => (typeof getPos === "function" ? getPos() : undefined);
      let drawn = "";
      const drawCaptionNow = () => {
        if (!a().figure) { above.replaceChildren(); below.replaceChildren(); return; }
        const pos = position();
        const number = pos == null ? 1 : figureNumberAt(editor.state.doc, pos);
        const key = `${number}:${JSON.stringify(a())}`;
        if (!storage.caption) { below.textContent = "Captions are shown in the desktop app."; return; }
        if (key === drawn) return;
        drawn = key;
        storage.caption(a(), number).then(
          (c) => { if (drawn === key) drawCaption(c, above, below, a().captionPosition ?? null); },
          () => { if (drawn === key) below.textContent = "Folio could not write this figure's caption."; },
        );
      };
      const redraw = () => { drawn = ""; drawCaptionNow(); };
      // Picture Format › Arrange (ADR-0074): the side, the wrapping and the width, as the export
      // keeps them (a square wrap floats the picture so the words flow beside it).
      const arrange = () => {
        dom.dataset.wrap = a().wrap ?? "inline";
        dom.dataset.align = a().align ?? "center";
        dom.style.width = a().width != null ? `${a().width}%` : "";
      };
      const drawAll = () => {
        arrange();
        img.alt = a().alt ?? "";
        alt.textContent = a().alt ? "" : "No alt text yet: describe the figure in Glass Screen (Your description) and place it again.";
        drawCaptionNow();
      };
      // The student's title is edited here; the label and credit are never typed.
      if (node.attrs.figure) {
        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "fo-link";
        edit.textContent = "Edit title";
        edit.addEventListener("click", () => {
          const input = document.createElement("input");
          input.className = "fo-figure-title-input";
          input.setAttribute("aria-label", "Figure title");
          input.maxLength = 500;
          input.value = a().figureTitle ?? "";
          const done = (save: boolean) => {
            const pos = position();
            if (save && pos != null && input.value.trim() !== (a().figureTitle ?? "")) {
              editor.view.dispatch(editor.state.tr.setNodeAttribute(pos, "figureTitle", input.value.trim()));
            }
            tools.replaceChildren(edit);
          };
          input.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); done(true); } if (e.key === "Escape") done(false); });
          input.addEventListener("blur", () => done(true));
          tools.replaceChildren(input);
          input.focus();
        });
        tools.appendChild(edit);
      }

      // The picture: asked for once the paper has set `resolve` (a reopened paper draws its
      // figures before that, so a later redraw asks again).
      let asked = false;
      const load = () => {
        if (asked) return;
        if (!storage.resolve) { status.textContent = "Pictures are shown in the desktop app."; return; }
        asked = true;
        status.textContent = "Loading the picture…";
        storage.resolve(a()).then(
          (url) => { img.src = url; status.remove(); },
          () => { status.textContent = "This picture could not be shown."; },
        );
      };
      const redrawAll = () => { load(); redraw(); };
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
        stopEvent: (e) => e.target instanceof HTMLInputElement || (e.target instanceof HTMLButtonElement && tools.contains(e.target)),
        ignoreMutation: () => true,
        destroy: () => { storage.views.delete(redrawAll); },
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

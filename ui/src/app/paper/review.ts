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

export interface ImageAttrs { assetId: string; alt: string; evidenceId: string | null; sourceId: string | null }
/** How the paper turns an image's ids into something to show (set by the paper). `views` draws
 *  again every picture still waiting, since a paper opened with figures draws them before that. */
export interface ImageStorage { resolve: ((a: ImageAttrs) => Promise<string>) | null; views: Set<() => void> }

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
    return { resolve: null, views: new Set<() => void>() };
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
    };
  },
  parseHTML() {
    return [{ tag: "img[data-asset]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["img", mergeAttributes(HTMLAttributes, { class: "fo-figure-img" })];
  },
  addNodeView() {
    return ({ node, editor }) => {
      const a = node.attrs as ImageAttrs;
      const dom = document.createElement("div");
      dom.className = "fo-figure";
      dom.setAttribute("data-segment-id", String(node.attrs.segmentId ?? ""));
      const img = document.createElement("img");
      img.alt = a.alt ?? "";
      img.className = "fo-figure-img";
      dom.appendChild(img);
      const status = document.createElement("div");
      status.className = "fo-figure-status";
      status.textContent = "Loading the picture…";
      dom.appendChild(status);
      if (!a.alt) {
        const warn = document.createElement("div");
        warn.className = "fo-figure-status";
        warn.textContent = "No alt text yet: describe the figure in Glass Screen (Your description) and place it again.";
        dom.appendChild(warn);
      }
      const s = (editor.storage as unknown as { image: ImageStorage }).image;
      let asked = false;
      const draw = () => {
        if (asked) return;
        if (!s.resolve) { status.textContent = "Pictures are shown in the desktop app."; return; }
        asked = true;
        s.views.delete(draw);
        s.resolve(a).then(
          (url) => { img.src = url; status.remove(); },
          () => { status.textContent = "This picture could not be shown."; },
        );
      };
      s.views.add(draw);
      draw();
      return { dom, destroy: () => { s.views.delete(draw); } };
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

export interface Mark { id: string; segmentId: string; start: number; end: number; active: boolean; suggested: boolean }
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
            const cls = `fo-comment-mark${m.active ? " fo-comment-active" : ""}${m.suggested ? " fo-comment-suggested" : ""}`;
            decos.push(Decoration.inline(r.from, r.to, { class: cls, "data-comment": m.id }));
          }
          return DecorationSet.create(state.doc, decos);
        },
      },
    })];
  },
});

// ---------------------------------------------------------------------------------------------
// Placing a figure

/** The number the next figure gets when placed at `pos`: the pictures before it, plus one. */
export function figureNumberAt(doc: PMNode, pos: number): number {
  let n = 0;
  doc.descendants((node, p) => {
    if (p >= pos) return false;
    if (node.type.name === "image") n += 1;
    return true;
  });
  return n + 1;
}

/** Where a figure goes: after the top-level block holding the cursor. */
export function figurePlace(doc: PMNode, selectionTo: number): number {
  const $to = doc.resolve(selectionTo);
  return $to.depth >= 1 ? $to.after(1) : doc.content.size;
}

// Layout in the editor (ADR-0047), on MIT TipTap/ProseMirror only: formatting marks (strike,
// superscript, subscript, small capitals, typeface/size/colour, highlight, links), paragraph
// settings (alignment, spacing, indents, keep options, page break before, widow control, named
// style, bookmark, tab stops), list marker styles and continued numbering, table borders,
// shading, cell alignment and titles, and the layout nodes: section break, contents lists and
// cross-references. Every value is what the core checks on save and the export writes.
import { captionNumbers, numberText, type CaptionNumber } from "./captionNumbers.ts";
import type { CaptionSetup } from "../../contracts/CaptionSetup";
import { Extension, Mark, Node, mergeAttributes, type Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { paintIndex } from "../refs/indexing.ts";

const TEXT_BLOCKS = ["paragraph", "heading", "caption"];

/** A null-default attribute that is not written into the editor's HTML. */
const plain = (def: unknown = null) => ({ default: def, renderHTML: () => ({}), parseHTML: () => def });

/** Paragraph settings and their look in the editor. */
export const ParagraphLayout = Extension.create({
  name: "paragraphLayout",
  addGlobalAttributes() {
    return [{
      types: TEXT_BLOCKS,
      attributes: {
        textAlign: plain(), lineHeight: plain(), spaceBefore: plain(), spaceAfter: plain(), indentLeft: plain(),
        indentRight: plain(), indentFirst: plain(), keepNext: plain(), keepLines: plain(), pageBreakBefore: plain(),
        widowControl: plain(), bookmark: plain(), tabs: plain(),
      },
    }, {
      types: ["paragraph"],
      attributes: {
        styleId: {
          default: null,
          parseHTML: (el: HTMLElement) => el.getAttribute("data-style"),
          renderHTML: (a: Record<string, unknown>) => (a.styleId ? { "data-style": a.styleId } : {}),
        },
      },
    }];
  },
  addProseMirrorPlugins() {
    // The paragraph's own settings are drawn as inline styles (from the node, so they follow
    // every change; the saved document holds the values, not the CSS).
    return [new Plugin({
      key: new PluginKey("folioParagraphLook"),
      props: {
        decorations: (state) => {
          const decos: Decoration[] = [];
          state.doc.descendants((n, pos) => {
            if (!TEXT_BLOCKS.includes(n.type.name)) return true;
            const css = paragraphCss(n.attrs);
            const extra: Record<string, string> = {};
            if (css) extra.style = css;
            if (n.attrs.pageBreakBefore) extra["data-break-before"] = "";
            if (n.attrs.bookmark) extra["data-bookmark"] = String(n.attrs.bookmark);
            if (Object.keys(extra).length) decos.push(Decoration.node(pos, pos + n.nodeSize, extra));
            return false;
          });
          return DecorationSet.create(state.doc, decos);
        },
      },
    })];
  },
});

export function paragraphCss(a: Record<string, unknown>): string {
  const n = (k: string) => (typeof a[k] === "number" ? (a[k] as number) : null);
  const out: string[] = [];
  if (typeof a.textAlign === "string") out.push(`text-align:${a.textAlign}`);
  if (n("lineHeight") !== null) out.push(`line-height:${Math.round(n("lineHeight")! * 1.15 * 1000) / 1000}`);
  if (n("spaceBefore") !== null) out.push(`margin-top:${n("spaceBefore")}pt`);
  if (n("spaceAfter") !== null) out.push(`margin-bottom:${n("spaceAfter")}pt`);
  if (n("indentLeft") !== null) out.push(`margin-left:${n("indentLeft")}pt`);
  if (n("indentRight") !== null) out.push(`margin-right:${n("indentRight")}pt`);
  if (n("indentFirst") !== null) out.push(`text-indent:${n("indentFirst")}pt`);
  return out.join(";");
}

const simpleMark = (name: string, tag: string, cls?: string) => Mark.create({
  name,
  excludes: name === "superscript" ? "subscript" : name === "subscript" ? "superscript" : undefined,
  // A footnote is a <sup> too: it stays a footnote.
  parseHTML: () => [{ tag: cls ? `${tag}.${cls}` : tag, getAttrs: (el: HTMLElement) => (el.hasAttribute("data-footnote") ? false : null) }],
  renderHTML: ({ HTMLAttributes }) => [tag, mergeAttributes(HTMLAttributes, cls ? { class: cls } : {}), 0],
});
export const Superscript = simpleMark("superscript", "sup");
export const Subscript = simpleMark("subscript", "sub");
export const SmallCaps = simpleMark("smallCaps", "span", "fo-smallcaps");

/** Typeface, size (points) and colour (#rrggbb) of text. */
export const TextStyle = Mark.create({
  name: "textStyle",
  addAttributes() {
    return {
      fontFamily: { default: null, parseHTML: (el) => el.getAttribute("data-font"), renderHTML: (a) => (a.fontFamily ? { "data-font": a.fontFamily } : {}) },
      fontSize: { default: null, parseHTML: (el) => Number(el.getAttribute("data-size")) || null, renderHTML: (a) => (a.fontSize ? { "data-size": a.fontSize } : {}) },
      color: { default: null, parseHTML: (el) => el.getAttribute("data-color"), renderHTML: (a) => (a.color ? { "data-color": a.color } : {}) },
    };
  },
  parseHTML: () => [{ tag: "span[data-font]" }, { tag: "span[data-size]" }, { tag: "span[data-color]" }],
  renderHTML({ HTMLAttributes, mark }) {
    const a = mark.attrs as { fontFamily: string | null; fontSize: number | null; color: string | null };
    const css = [a.fontFamily ? `font-family:${fontStack(a.fontFamily)}` : "", a.fontSize ? `font-size:${a.fontSize}pt` : "", a.color ? `color:${a.color}` : ""]
      .filter(Boolean).join(";");
    return ["span", mergeAttributes(HTMLAttributes, css ? { style: css } : {}), 0];
  },
});
const STACKS: Record<string, string> = {
  times: "\"Times New Roman\", \"Liberation Serif\", Times, serif", source_serif: "\"Source Serif 4\", Georgia, serif",
  arial: "Arial, \"Liberation Sans\", Helvetica, sans-serif", courier: "\"Courier New\", \"Liberation Mono\", monospace",
};
const fontStack = (f: string) => STACKS[f] ?? STACKS.times!;

export const Highlight = Mark.create({
  name: "highlight",
  addAttributes() {
    return { color: { default: "#F5DF9E", parseHTML: (el) => el.getAttribute("data-highlight"), renderHTML: (a) => ({ "data-highlight": a.color }) } };
  },
  parseHTML: () => [{ tag: "mark[data-highlight]" }],
  renderHTML: ({ HTMLAttributes, mark }) => ["mark", mergeAttributes(HTMLAttributes, { class: "fo-hl", style: `background:${mark.attrs.color as string}` }), 0],
});

/** List marker styles and continued numbering; table borders, title and cell layout. */
export const ListTableLayout = Extension.create({
  name: "listTableLayout",
  // A titled table shows its label and title above it, numbered as the export numbers it
  // (every table counts; only titled ones print a label). Drawn, not part of the paper's text.
  addProseMirrorPlugins() {
    const editor = this.editor;
    return [new Plugin({
      key: new PluginKey("folioTableTitles"),
      props: {
        decorations: (state) => {
          const s = (editor.storage as unknown as { crossRef?: LayoutStorage }).crossRef;
          return DecorationSet.create(state.doc, tableTitleWidgets(state.doc, s?.style ?? "apa7", s?.captions ?? {}));
        },
      },
    })];
  },
  addGlobalAttributes() {
    return [
      { types: ["bulletList", "orderedList"], attributes: { listStyle: { default: null, parseHTML: (el: HTMLElement) => el.getAttribute("data-list-style"), renderHTML: (a: Record<string, unknown>) => (a.listStyle ? { "data-list-style": a.listStyle } : {}) } } },
      { types: ["orderedList"], attributes: { continueNumbering: plain() } },
      { types: ["table"], attributes: {
        borders: { default: null, parseHTML: (el: HTMLElement) => el.getAttribute("data-borders"), renderHTML: (a: Record<string, unknown>) => (a.borders ? { "data-borders": a.borders } : {}) },
        borderColor: plain(), repeatHeader: plain(), tableTitle: plain(),
        // References › Insert caption (ADR-0074): above (every style's place) or below.
        captionPosition: plain(),
      } },
      { types: ["tableCell", "tableHeader"], attributes: {
        align: plain(), valign: plain(),
        background: { default: null, parseHTML: (el: HTMLElement) => el.getAttribute("data-bg"), renderHTML: (a: Record<string, unknown>) => (a.background ? { "data-bg": a.background, style: `background:${a.background as string}` } : {}) },
      } },
    ];
  },
});

/** The label and title drawn above each titled table ("Table 2", "TABLE II" in IEEE). */
export function tableTitleWidgets(doc: PMNode, style: string, setup: CaptionSetup = {}): Decoration[] {
  const out: Decoration[] = [];
  const numbers = captionNumbers(doc, setup);
  doc.descendants((n, pos) => {
    if (n.type.name !== "table") return true;
    const title = ((n.attrs.tableTitle as string | null) ?? "").trim();
    if (!title) return false;
    const label = tableLabel(style, numbers.get(pos) ?? { chapter: null, separator: null, n: 1 });
    const below = n.attrs.captionPosition === "below";
    out.push(Decoration.widget(below ? pos + n.nodeSize : pos, () => {
      const d = document.createElement("div");
      d.className = "fo-table-title";
      d.contentEditable = "false";
      const b = document.createElement("strong");
      b.textContent = label;
      const t = document.createElement("em");
      t.textContent = title;
      d.append(b, t);
      return d;
    }, { side: below ? 1 : -1, key: `table-title:${label}:${title}:${below ? "b" : "a"}`, ignoreSelection: true }));
    return false;
  });
  return out;
}

/** Where a section starts and its page setup (only what changes from the section before). */
export const SectionBreak = Node.create({
  name: "sectionBreak",
  group: "block",
  atom: true,
  addAttributes() {
    return { kind: { default: "nextPage" }, setup: { default: null, renderHTML: () => ({}), parseHTML: () => null } };
  },
  parseHTML: () => [{ tag: "div[data-section-break]" }],
  renderHTML({ HTMLAttributes, node }) {
    const words: Record<string, string> = { nextPage: "next page", continuous: "continuous", oddPage: "odd page", evenPage: "even page" };
    return ["div", mergeAttributes(HTMLAttributes, { "data-section-break": node.attrs.kind, class: "fo-sectionbreak", role: "separator",
      "aria-label": `Section break (${words[node.attrs.kind as string] ?? "next page"})` }), `Section break (${words[node.attrs.kind as string] ?? "next page"})`];
  },
});

export interface Target { segmentId: string; kind: "heading" | "figure" | "table" | "listing" | "bookmark"; label: string; text: string; level: number }

/** "Figure 3", "Fig. 2-1" (MLA, IEEE), as the export labels a figure. */
export function figureLabel(style: string, c: CaptionNumber): string {
  return style === "mla9" || style === "ieee" ? `Fig. ${numberText(c)}` : `Figure ${numberText(c)}`;
}
/** "Table 2", "TABLE 1-II" (IEEE), as the export labels a table. */
export function tableLabel(style: string, c: CaptionNumber): string {
  return style === "ieee" ? `TABLE ${numberText(c, (k) => roman(k).toUpperCase())}` : `Table ${numberText(c)}`;
}

/** Headings, figures, tables, captioned listings and bookmarked passages, numbered as the export
 *  numbers them (with chapters where the paper asks, wave 17). */
export function targets(doc: PMNode, style: string, setup: CaptionSetup = {}): Target[] {
  const out: Target[] = [];
  const numbers = captionNumbers(doc, setup);
  const words = (n: PMNode) => n.textContent.trim();
  doc.descendants((n, pos) => {
    const seg = n.attrs.segmentId as string | null;
    const c = numbers.get(pos);
    if ((n.type.name === "image" || n.type.name === "chart") && c) {
      if (seg) out.push({ segmentId: seg, kind: "figure", label: figureLabel(style, c), text: (n.attrs.figureTitle as string | null) ?? "", level: 1 });
    } else if (n.type.name === "table" && c) {
      if (seg) out.push({ segmentId: seg, kind: "table", label: tableLabel(style, c), text: (n.attrs.tableTitle as string | null) ?? "", level: 1 });
    } else if (n.type.name === "codeBlock" && c) {
      if (seg) out.push({ segmentId: seg, kind: "listing", label: `Listing ${numberText(c)}`, text: ((n.attrs.caption as string | null) ?? "").trim(), level: 1 });
      return false;
    } else if (n.type.name === "heading" && seg) {
      out.push({ segmentId: seg, kind: "heading", label: words(n), text: words(n), level: n.attrs.level as number });
    } else if (n.isTextblock && seg && n.attrs.bookmark) {
      out.push({ segmentId: seg, kind: "bookmark", label: words(n).slice(0, 80), text: words(n).slice(0, 80), level: 1 });
    }
    return true;
  });
  return out;
}

export function roman(n: number): string {
  const t: [number, string][] = [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]];
  let s = "";
  for (const [v, r] of t) while (n >= v) { s += r; n -= v; }
  return s;
}

export interface LayoutStorage { style: string; views: Set<() => void>; captions?: CaptionSetup }

function layoutStorage(editor: Editor): LayoutStorage {
  return (editor.storage as unknown as { crossRef: LayoutStorage }).crossRef;
}

/** Redraw contents lists and cross-references (after any change, or a change of style). */
export function refreshLayout(editor: Editor) {
  for (const v of layoutStorage(editor).views) v();
}

/** A cross-reference to a heading, figure, table or bookmarked passage, drawn from the paper as
 *  it is now (its number follows the order; the page is filled in at export). */
export const CrossRef = Node.create<object, LayoutStorage>({
  name: "crossRef",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addStorage: () => ({ style: "apa7", views: new Set<() => void>() }),
  addAttributes() {
    return {
      targetId: { default: null, parseHTML: (el) => el.getAttribute("data-xref"), renderHTML: (a) => ({ "data-xref": a.targetId }) },
      show: { default: "label", parseHTML: (el) => el.getAttribute("data-show"), renderHTML: (a) => ({ "data-show": a.show }) },
    };
  },
  parseHTML: () => [{ tag: "span[data-xref]" }],
  renderHTML: ({ HTMLAttributes }) => ["span", mergeAttributes(HTMLAttributes, { class: "fo-xref" }), "cross-reference"],
  addNodeView() {
    return ({ node, editor, getPos }) => {
      const dom = document.createElement("span");
      dom.className = "fo-xref";
      dom.setAttribute("data-xref", String(node.attrs.targetId));
      const paint = () => {
        const s = layoutStorage(editor);
        const t = targets(editor.state.doc, s.style, s.captions).find((x) => x.segmentId === node.attrs.targetId);
        const show = node.attrs.show as string;
        dom.textContent = !t ? "[missing cross-reference]"
          : show === "text" ? (t.text || t.label)
          : show === "page" ? "#"
          : show === "labelPage" ? `${t.label} on page #` : t.label;
        dom.title = show.includes("page") || show === "page" ? "The page number is filled in when you export." : "";
        void getPos;
      };
      paint();
      layoutStorage(editor).views.add(paint);
      return { dom, destroy: () => { layoutStorage(editor).views.delete(paint); } };
    };
  },
  renderText: () => "",
});

/** A contents list, list of figures or list of tables: drawn from the paper as it is now
 *  (refreshed on every change); page numbers are filled in at export. */
export const TableOfContents = Node.create({
  name: "tableOfContents",
  group: "block",
  atom: true,
  addAttributes() {
    // An index's columns (1 or 2) and letter headings (ADR-0076); unset on other lists.
    return { kind: { default: "contents" }, levels: { default: 3 }, title: { default: null }, columns: { default: null }, letters: { default: null } };
  },
  parseHTML: () => [{ tag: "nav[data-toc]" }],
  renderHTML: ({ HTMLAttributes }) => ["nav", mergeAttributes(HTMLAttributes, { "data-toc": "" })],
  addNodeView() {
    return ({ node, editor }) => {
      const dom = document.createElement("nav");
      dom.className = "fo-toc";
      dom.setAttribute("aria-label", "Contents list");
      const paint = () => {
        const kind = node.attrs.kind as string;
        // An index (References › Insert Index, ADR-0072) is drawn from the marked entries.
        if (kind === "index") { paintIndex(dom, editor, node); return; }
        const s = layoutStorage(editor);
        const all = targets(editor.state.doc, s.style, s.captions);
        const listed = (k: Target["kind"]) => all.filter((t) => t.kind === k).map((t) => ({ ...t, label: t.text ? `${t.label}. ${t.text}` : t.label }));
        const entries = kind === "figures" ? listed("figure") : kind === "tables" ? listed("table") : kind === "listings" ? listed("listing")
          : all.filter((t) => t.kind === "heading" && t.level <= (node.attrs.levels as number));
        // The paper's own words (as the export prints them), in the paper's language.
        const title = node.attrs.title ?? (kind === "figures" ? "List of Figures" : kind === "tables" ? "List of Tables" : kind === "listings" ? "List of Listings" : "Contents");
        dom.replaceChildren();
        if (title) { const h = document.createElement("p"); h.className = "fo-toc-title"; h.textContent = title; dom.append(h); }
        if (!entries.length) { const e = document.createElement("p"); e.className = "fo-toc-entry fo-muted"; e.textContent = kind === "contents" ? "No headings yet." : kind === "figures" ? "No figures yet." : kind === "listings" ? "No listings yet." : "No tables yet."; dom.append(e); }
        for (const e of entries) {
          const p = document.createElement("p");
          p.className = "fo-toc-entry";
          p.style.paddingLeft = `${(e.level - 1) * 1.5}em`;
          p.textContent = e.label;
          dom.append(p);
        }
      };
      paint();
      layoutStorage(editor).views.add(paint);
      return { dom, destroy: () => { layoutStorage(editor).views.delete(paint); } };
    };
  },
});

/** Keep contents lists and cross-references current as the paper changes. */
export const LayoutRefresh = Extension.create({
  name: "layoutRefresh",
  onTransaction({ transaction }) {
    if (transaction.docChanged) refreshLayout(this.editor);
  },
});

/** Format painter: copy a passage's look, then apply it to the next selection. */
export interface PaintedFormat { marks: { type: string; attrs: Record<string, unknown> }[]; attrs: Record<string, unknown> }
export const FORMAT_ATTRS = ["textAlign", "lineHeight", "spaceBefore", "spaceAfter", "indentLeft", "indentRight", "indentFirst", "keepNext", "keepLines", "widowControl", "styleId"];
export const FORMAT_MARKS = ["bold", "italic", "underline", "strike", "superscript", "subscript", "smallCaps", "textStyle", "highlight"];

export function copyFormat(editor: Editor): PaintedFormat {
  const { $from } = editor.state.selection;
  const marks = ($from.marks().length ? $from.marks() : editor.state.storedMarks ?? [])
    .filter((m) => FORMAT_MARKS.includes(m.type.name)).map((m) => ({ type: m.type.name, attrs: { ...m.attrs } }));
  const block = $from.parent;
  const attrs: Record<string, unknown> = {};
  for (const k of FORMAT_ATTRS) if (k in block.attrs) attrs[k] = block.attrs[k];
  return { marks, attrs };
}

export function pasteFormat(editor: Editor, f: PaintedFormat) {
  const { from, to } = editor.state.selection;
  const tr = editor.state.tr;
  for (const name of FORMAT_MARKS) { const t = editor.schema.marks[name]; if (t) tr.removeMark(from, to, t); }
  for (const m of f.marks) { const t = editor.schema.marks[m.type]; if (t) tr.addMark(from, to, t.create(m.attrs)); }
  editor.state.doc.nodesBetween(from, to, (n, pos) => {
    if (!n.isTextblock) return true;
    for (const [k, v] of Object.entries(f.attrs)) if (k in n.attrs && !(k === "styleId" && n.type.name !== "paragraph")) tr.setNodeAttribute(pos, k, v);
    return false;
  });
  editor.view.dispatch(tr);
}

/** Clear formatting: marks off the selection and the paragraphs back to their style. */
export function clearFormatting(editor: Editor) {
  const { from, to } = editor.state.selection;
  const tr = editor.state.tr;
  for (const name of FORMAT_MARKS) { const t = editor.schema.marks[name]; if (t) tr.removeMark(from, to, t); }
  editor.state.doc.nodesBetween(from, to, (n, pos) => {
    if (!n.isTextblock) return true;
    for (const k of FORMAT_ATTRS) if (k in n.attrs && k !== "styleId" && n.attrs[k] !== null) tr.setNodeAttribute(pos, k, null);
    return false;
  });
  editor.view.dispatch(tr);
}

/** Set an attribute on every text block in the selection. */
export function setBlockAttrs(editor: Editor, attrs: Record<string, unknown>) {
  const { from, to } = editor.state.selection;
  const tr = editor.state.tr;
  editor.state.doc.nodesBetween(from, Math.max(to, from), (n, pos) => {
    if (!n.isTextblock) return true;
    for (const [k, v] of Object.entries(attrs)) if (k in n.attrs) tr.setNodeAttribute(pos, k, v);
    return false;
  });
  editor.view.dispatch(tr);
}

/** Set an attribute on the nearest enclosing node of a type (a list, a table). */
export function setParentAttrs(editor: Editor, type: string | string[], attrs: Record<string, unknown>): boolean {
  const types = Array.isArray(type) ? type : [type];
  const { $from } = editor.state.selection;
  for (let d = $from.depth; d > 0; d -= 1) {
    const n = $from.node(d);
    if (types.includes(n.type.name)) {
      const tr = editor.state.tr;
      for (const [k, v] of Object.entries(attrs)) tr.setNodeAttribute($from.before(d), k, v);
      editor.view.dispatch(tr);
      return true;
    }
  }
  return false;
}

/** The look of the selection: its paragraph's attributes and the marks there. */
export function selectionLook(editor: Editor) {
  const { $from } = editor.state.selection;
  const marks = $from.marks();
  const ts = marks.find((m) => m.type.name === "textStyle")?.attrs ?? {};
  const hl = marks.find((m) => m.type.name === "highlight")?.attrs ?? {};
  return { block: $from.parent.attrs as Record<string, unknown>, blockType: $from.parent.type.name, textStyle: ts as Record<string, unknown>, highlight: hl as Record<string, unknown> };
}

export const layoutExtensions = () => [ParagraphLayout, Superscript, Subscript, SmallCaps, TextStyle, Highlight, ListTableLayout, SectionBreak, CrossRef, TableOfContents, LayoutRefresh];

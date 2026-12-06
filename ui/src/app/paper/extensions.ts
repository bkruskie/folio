// The editor's Folio-specific parts, all on MIT TipTap/ProseMirror:
// - every block carries a segment id (`seg_…`), unique in the document; a split keeps the id on
//   the first half and the second half gets a new one, so a passage's history follows it;
// - pasted blocks lose their ids (a copy is a new passage) unless the paste is a drag-move;
// - citation and footnote inline atoms and a page break, matching the core's document contract;
// - an origin tracker that notes, per passage, where each change came from, as observed here:
//   typed, pasted from Folio, pasted from elsewhere (with the page's address when the clipboard
//   gives one). It never guesses: undo, drops and anything it cannot see stay unreported.
import { Extension, Node, mergeAttributes, type Editor } from "@tiptap/core";
import { Fragment, Slice, type Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState, type Transaction } from "@tiptap/pm/state";
import { AddMarkStep, AttrStep, RemoveMarkStep } from "@tiptap/pm/transform";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import type { SegmentOriginReport } from "../../contracts/SegmentOriginReport";
import { newId } from "../../data/ids.ts";

/** Block node types that carry a segment id (the core's contract). */
export const BLOCK_TYPES = [
  "paragraph", "heading", "bulletList", "orderedList", "listItem", "blockquote",
  "table", "tableRow", "tableHeader", "tableCell", "pageBreak", "image", "caption",
  // Layout (ADR-0047).
  "horizontalRule", "sectionBreak", "tableOfContents",
  // Equations, code and computed outputs (ADR-0049).
  "mathBlock", "codeBlock", "computedOutput",
  // Charts from tables (ADR-0075).
  "chart",
  // A bordered text box holding paragraphs (ADR-0074).
  "textBox",
];
const IDS_META = "folioIds";
/** Transactions with this meta carry the origin of what they insert (e.g. a quotation). */
export const ORIGIN_META = "folioOrigin";
/** Transactions with this meta carry one origin per change, each for its own passage (ADR-0073:
 *  the writing check's "apply all" is one undo step whose fixes are recorded one by one). */
export const ORIGINS_META = "folioOrigins";
/** Transactions with this meta insert something whose origin Folio cannot name (left unreported). */
export const UNREPORTED_META = "folioUnreported";

/** A transaction giving every block without an id, or with an id seen earlier, a new one. */
export function ensureSegmentIds(state: EditorState): Transaction | null {
  const seen = new Set<string>();
  const fix: [number, string, string][] = [];
  // Citations and footnotes must be unique too (a pasted copy is a new one).
  const keyOf = (t: string): [string, string] | null =>
    BLOCK_TYPES.includes(t) ? ["segmentId", "seg"] : t === "citation" ? ["citationId", "cit"] : t === "footnote" ? ["id", "fn"] : null;
  state.doc.descendants((node, pos) => {
    const k = keyOf(node.type.name);
    if (!k) return true;
    const id = node.attrs[k[0]] as string | null;
    if (!id || seen.has(id)) fix.push([pos, k[0], k[1]]);
    else seen.add(id);
    return true;
  });
  if (!fix.length) return null;
  const tr = state.tr;
  for (const [pos, attr, prefix] of fix) tr.setNodeAttribute(pos, attr, newId(prefix));
  return tr.setMeta(IDS_META, true).setMeta("addToHistory", false);
}

function stripIds(fragment: Fragment): Fragment {
  const out: PMNode[] = [];
  fragment.forEach((n) => {
    const attrs = "segmentId" in n.attrs ? { ...n.attrs, segmentId: null } : n.attrs;
    out.push(n.isText ? n : n.type.create(attrs, stripIds(n.content), n.marks));
  });
  return Fragment.from(out);
}

export const SegmentIds = Extension.create({
  name: "segmentIds",
  addGlobalAttributes() {
    return [{
      types: BLOCK_TYPES,
      attributes: {
        segmentId: {
          default: null,
          keepOnSplit: false,
          parseHTML: (el: HTMLElement) => el.getAttribute("data-segment-id"),
          renderHTML: (a: Record<string, unknown>) => (a.segmentId ? { "data-segment-id": a.segmentId } : {}),
        },
      },
    }];
  },
  onCreate() {
    const tr = ensureSegmentIds(this.editor.state);
    if (tr) this.editor.view.dispatch(tr);
  },
  addProseMirrorPlugins() {
    return [new Plugin({
      key: new PluginKey("folioSegmentIds"),
      props: {
        // Windows' HTML clipboard header ("Version:… SourceURL:…") is not part of the text.
        transformPastedHTML: (html) => html.replace(/^(?:[A-Za-z]+:[^\n<]*\r?\n)+/, ""),
        // A paste is new text; a drag that moves text keeps its passage (and its history).
        transformPasted: (slice, view) =>
          view.dragging?.move ? slice : new Slice(stripIds(slice.content), slice.openStart, slice.openEnd),
      },
      appendTransaction: (trs, _old, state) => (trs.some((t) => t.docChanged) ? ensureSegmentIds(state) : null),
    })];
  },
});

/** What a paste was, from the clipboard as the browser hands it to the page. Folio's own copies
 *  carry `data-segment-id` (from a paper) or `data-folio-source="evidence:evd_…"`; anything
 *  else came from outside Folio. A `SourceURL:` header (Windows HTML clipboard) gives the page. */
export function pasteOrigin(html: string): ChangeOrigin {
  const ev = /data-folio-source="evidence:(evd_[0-9a-f]{32})"/.exec(html);
  if (ev) return { type: "pasted_internal", from: "evidence", ref_id: ev[1] ?? null };
  const seg = /data-segment-id="(seg_[0-9a-f]{32})"/.exec(html);
  if (seg) return { type: "pasted_internal", from: "document", ref_id: seg[1] ?? null };
  const url = /SourceURL:\s*(https?:\/\/[^\s<>"]{1,1990})/i.exec(html)?.[1] ?? null;
  return { type: "pasted_external", url };
}

interface TrackerStorage {
  pending: Map<string, ChangeOrigin[]>;
  nextPaste: ChangeOrigin | null;
}

/** Segment ids of the text blocks a transaction touched, in the document after it. */
export function touchedSegments(tr: Transaction, doc: PMNode): string[] {
  const out = new Set<string>();
  tr.mapping.maps.forEach((map, i) => {
    map.forEach((_os, _oe, ns, ne) => {
      const rest = tr.mapping.slice(i + 1);
      const from = Math.min(rest.map(ns, -1), doc.content.size);
      const to = Math.min(Math.max(rest.map(ne, 1), from + 1), doc.content.size);
      doc.nodesBetween(from, to, (n) => {
        // Display equations and computed outputs are followed like text (ADR-0049).
        if ((n.isTextblock || n.type.name === "mathBlock" || n.type.name === "computedOutput") && n.attrs.segmentId) {
          out.add(n.attrs.segmentId as string);
        }
        return true;
      });
    });
  });
  return [...out];
}

export const OriginTracker = Extension.create<object, TrackerStorage>({
  name: "originTracker",
  addStorage() {
    return { pending: new Map(), nextPaste: null };
  },
  addProseMirrorPlugins() {
    const storage = this.storage;
    return [new Plugin({
      key: new PluginKey("folioPasteOrigin"),
      props: {
        handlePaste: (_view, event) => {
          storage.nextPaste = pasteOrigin(event.clipboardData?.getData("text/html") ?? "");
          return false; // the editor inserts it as usual
        },
      },
    })];
  },
  onTransaction({ transaction: tr }) {
    // Formatting is not authorship: a change of marks or settings only is not reported (the core
    // records it as formatting).
    if (isFormatting(tr)) return;
    if (!tr.docChanged || tr.getMeta(IDS_META) || tr.getMeta("history$") || tr.getMeta(UNREPORTED_META)) return;
    const each = tr.getMeta(ORIGINS_META) as SegmentOriginReport[] | undefined;
    if (each) {
      for (const r of each) recordOrigin(this.storage.pending, r.segment_id, r.origin);
      return;
    }
    const ui = tr.getMeta("uiEvent") as string | undefined;
    let origin: ChangeOrigin | null = (tr.getMeta(ORIGIN_META) as ChangeOrigin | undefined) ?? null;
    if (!origin && ui === "paste") origin = this.storage.nextPaste ?? { type: "pasted_external", url: null };
    if (ui === "paste") this.storage.nextPaste = null;
    if (!origin && !ui) origin = { type: "typed" };
    if (!origin) return; // a drop or something unseen: left unreported, never guessed
    for (const seg of touchedSegments(tr, this.editor.state.doc)) recordOrigin(this.storage.pending, seg, origin);
  },
});

/** A transaction that only changes how text looks (marks, attributes), not the words. */
export function isFormatting(tr: Transaction): boolean {
  return tr.steps.length > 0 && tr.steps.every((s) => s instanceof AddMarkStep || s instanceof RemoveMarkStep || s instanceof AttrStep);
}

export function recordOrigin(pending: Map<string, ChangeOrigin[]>, seg: string, o: ChangeOrigin) {
  const list = pending.get(seg) ?? [];
  if (!list.some((x) => JSON.stringify(x) === JSON.stringify(o))) list.push(o);
  pending.set(seg, list);
}

/** Note one origin for one passage directly (a picture is not a text block, so the tracker does
 *  not see it): used for a picture imported from the computer (ADR-0074). */
export function noteOrigin(editor: Editor, segmentId: string, o: ChangeOrigin): void {
  const s = (editor.storage as unknown as { originTracker: TrackerStorage }).originTracker;
  recordOrigin(s.pending, segmentId, o);
}

/** The origins noted since the last save, to send with it. */
export function pendingOrigins(editor: Editor): SegmentOriginReport[] {
  const s = (editor.storage as unknown as { originTracker: TrackerStorage }).originTracker;
  return [...s.pending].flatMap(([segment_id, os]) => os.map((origin) => ({ segment_id, origin })));
}

/** After a save the core accepted: forget what it was told (later changes stay pending). */
export function forgetOrigins(editor: Editor, sent: SegmentOriginReport[]) {
  const s = (editor.storage as unknown as { originTracker: TrackerStorage }).originTracker;
  for (const r of sent) {
    const left = (s.pending.get(r.segment_id) ?? []).filter((o) => JSON.stringify(o) !== JSON.stringify(r.origin));
    if (left.length) s.pending.set(r.segment_id, left);
    else s.pending.delete(r.segment_id);
  }
}

export interface CitationAttrs {
  citationId: string;
  claimId: string | null;
  evidenceIds: string[];
  sourceIds: string[];
  locator: string | null;
}

/** How a citation reads in the paper; set by the paper from the project's claims and evidence. */
/** `label` is set by the paper once it knows the evidence and claims; `views` repaints every
 *  citation on the page, since a paper opened with citations draws them before that. */
export interface CitationStorage { label: (a: CitationAttrs) => string; views: Set<() => void> }

/** Repaint every citation with the current label (after the paper sets or changes it). */
export function refreshCitations(s: CitationStorage): void {
  for (const paint of s.views) paint();
}

export const Citation = Node.create<object, CitationStorage>({
  name: "citation",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addStorage() {
    return { label: () => "cite", views: new Set<() => void>() };
  },
  addAttributes() {
    const json = (name: string, fallback: unknown) => ({
      default: fallback,
      parseHTML: (el: HTMLElement) => { try { return JSON.parse(el.getAttribute(`data-${name}`) ?? "null") ?? fallback; } catch { return fallback; } },
      renderHTML: (a: Record<string, unknown>) => ({ [`data-${name}`]: JSON.stringify(a[name.replace(/-(\w)/g, (_, c: string) => c.toUpperCase())]) }),
    });
    return {
      citationId: { default: null, parseHTML: (el) => el.getAttribute("data-citation"), renderHTML: (a) => ({ "data-citation": a.citationId }) },
      claimId: { default: null, parseHTML: (el) => el.getAttribute("data-claim") || null, renderHTML: (a) => (a.claimId ? { "data-claim": a.claimId } : {}) },
      evidenceIds: json("evidence-ids", []),
      sourceIds: json("source-ids", []),
      locator: { default: null, parseHTML: (el) => el.getAttribute("data-locator"), renderHTML: (a) => (a.locator ? { "data-locator": a.locator } : {}) },
    };
  },
  parseHTML() {
    return [{ tag: "span[data-citation]" }];
  },
  renderHTML({ node, HTMLAttributes }) {
    return ["span", mergeAttributes(HTMLAttributes, { class: "fo-cite" }), this.storage.label(node.attrs as CitationAttrs)];
  },
  // Shown with the paper's current label (the place it points to); copied HTML keeps the ids.
  addNodeView() {
    return ({ node, editor, HTMLAttributes }) => {
      const dom = document.createElement("span");
      for (const [k, v] of Object.entries(mergeAttributes(HTMLAttributes, { class: "fo-cite" }))) if (v != null) dom.setAttribute(k, String(v));
      const s = (editor.storage as unknown as { citation: CitationStorage }).citation;
      const paint = () => { dom.textContent = s.label(node.attrs as CitationAttrs); };
      paint();
      s.views.add(paint);
      return { dom, destroy: () => { s.views.delete(paint); } };
    };
  },
  renderText({ node }) {
    return `(${this.storage.label(node.attrs as CitationAttrs)})`;
  },
});

export const Footnote = Node.create({
  name: "footnote",
  group: "inline",
  inline: true,
  atom: true,
  addAttributes() {
    return {
      id: { default: null, parseHTML: (el) => el.getAttribute("data-footnote"), renderHTML: (a) => ({ "data-footnote": a.id }) },
      text: { default: "", parseHTML: (el) => el.getAttribute("title") ?? "", renderHTML: (a) => ({ title: a.text }) },
      // An endnote (References › Insert Endnote, ADR-0072): numbered apart, collected at the end.
      kind: { default: null, parseHTML: (el) => (el.getAttribute("data-kind") === "endnote" ? "endnote" : null), renderHTML: (a) => (a.kind === "endnote" ? { "data-kind": "endnote" } : {}) },
    };
  },
  parseHTML() {
    return [{ tag: "sup[data-footnote]" }];
  },
  renderHTML({ node, HTMLAttributes }) {
    return ["sup", mergeAttributes(HTMLAttributes, { class: node.attrs.kind === "endnote" ? "fo-en" : "fo-fn" })];
  },
});

export const PageBreak = Node.create({
  name: "pageBreak",
  group: "block",
  atom: true,
  parseHTML() {
    return [{ tag: "div[data-page-break]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["div", mergeAttributes(HTMLAttributes, { "data-page-break": "", class: "fo-pagebreak", role: "separator", "aria-label": "Page break" })];
  },
});

// Find: matches within each run of text, highlighted without changing the document.

export const findKey = new PluginKey<{ query: string; current: number }>("folioFind");

export function findMatches(doc: PMNode, query: string): { from: number; to: number }[] {
  const q = query.toLocaleLowerCase();
  if (!q) return [];
  const out: { from: number; to: number }[] = [];
  doc.descendants((n, pos) => {
    if (!n.isText || !n.text) return true;
    const t = n.text.toLocaleLowerCase();
    for (let i = t.indexOf(q); i >= 0; i = t.indexOf(q, i + q.length)) out.push({ from: pos + i, to: pos + i + q.length });
    return false;
  });
  return out;
}

export const FindHighlight = Extension.create({
  name: "findHighlight",
  addProseMirrorPlugins() {
    return [new Plugin({
      key: findKey,
      state: {
        init: () => ({ query: "", current: -1 }),
        apply: (tr, v) => (tr.getMeta(findKey) as { query: string; current: number } | undefined) ?? v,
      },
      props: {
        decorations(state) {
          const f = findKey.getState(state);
          if (!f?.query) return null;
          return DecorationSet.create(state.doc, findMatches(state.doc, f.query).map((m, i) =>
            Decoration.inline(m.from, m.to, { class: i === f.current ? "fo-find-hit fo-find-current" : "fo-find-hit" })));
        },
      },
    })];
  },
});

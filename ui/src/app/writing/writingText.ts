// The paper as the writing checker reads it, and the underlines it draws.
// - Each text block with a segment id is one passage. Its text is the block's inline content with
//   a citation as U+E000, a footnote as U+E001 and a line break as "\n": every inline node is
//   exactly as long in this text as in ProseMirror, so an offset in the text is an offset in the
//   block (the core reads saved papers the same way, `domain::writing::segments_of`).
// - Underlines are decorations only: they never change the document. A fix is a transaction the
//   student starts, declared with origin `writing_check{rule}` (never AI).
import { Extension } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import type { WritingBlockKind } from "../../contracts/WritingBlockKind";
import type { WritingIssue } from "../../contracts/WritingIssue";
import type { WritingSegment } from "../../contracts/WritingSegment";
import { ORIGIN_META, ORIGINS_META } from "../paper/extensions.ts";

export const CITE = "";
export const NOTE = "";

export function blockText(node: PMNode): string {
  let out = "";
  node.forEach((child) => {
    if (child.isText) out += child.text ?? "";
    else if (child.type.name === "citation") out += CITE;
    else if (child.type.name === "footnote") out += NOTE;
    else if (child.type.name === "hardBreak") out += "\n";
    else out += "￼".repeat(child.nodeSize); // any other inline atom keeps its length
  });
  return out;
}

/** Text the checker sends back (a finding's words, its message, a fix's whole sentence) as the
 *  student reads it: without the stand-ins for invisible inline atoms (an index entry, a note
 *  mark, a citation: U+FFFC, U+E000, U+E001), which would show as boxes. Display only: offsets and
 *  fixes keep using the passage text as checked, so a fix still lands on the right words. */
export function shownText(s: string): string {
  return s
    .replace(/ ?[\uFFFC\uE000\uE001]+(?=[.,;:!?)\]])/g, "")
    .replace(/ [\uFFFC\uE000\uE001]+ /g, " ")
    .replace(/[\uFFFC\uE000\uE001]+/g, "");
}

/** The paper's passages in order, with where each sits (body, heading, quotation, list…). */
export function paperSegments(doc: PMNode): WritingSegment[] {
  const out: WritingSegment[] = [];
  const walk = (node: PMNode, ctx: WritingBlockKind | null) => {
    const t = node.type.name;
    // Code is not prose: a code block is never checked (or underlined).
    if (node.type.spec.code || t === "codeBlock") return;
    if (node.isTextblock) {
      const id = node.attrs.segmentId as string | null;
      if (!id) return;
      const kind: WritingBlockKind = t === "heading" ? "heading" : t === "caption" ? "caption" : ctx ?? "paragraph";
      out.push({ segment_id: id, kind, level: t === "heading" ? Number(node.attrs.level ?? 1) : null, text: blockText(node) });
      return;
    }
    const inner: WritingBlockKind | null = t === "blockquote" ? "blockquote"
      : t === "listItem" && !ctx ? "list_item"
      : t === "tableCell" || t === "tableHeader" ? "table_cell" : ctx;
    node.forEach((c) => walk(c, inner));
  };
  walk(doc, null);
  return out;
}

/** Where each passage starts in the document (the position of its first character). */
export function segmentStarts(doc: PMNode): Map<string, { from: number; node: PMNode }> {
  const m = new Map<string, { from: number; node: PMNode }>();
  doc.descendants((n, pos) => {
    if (n.isTextblock) {
      const id = n.attrs.segmentId as string | null;
      if (id) m.set(id, { from: pos + 1, node: n });
      return false;
    }
    return true;
  });
  return m;
}

export interface CheckedState {
  issues: WritingIssue[];
  /** The text each passage had when it was checked; changed passages draw nothing until rechecked. */
  texts: Map<string, string>;
  active: string | null;
  hidden: boolean;
}

export const writingKey = new PluginKey<CheckedState>("folioWriting");

/** Document range of an issue, only if its passage still reads as it did when checked. */
export function issueRange(doc: PMNode, st: Pick<CheckedState, "texts">, i: WritingIssue): { from: number; to: number } | null {
  const at = segmentStarts(doc).get(i.segment_id);
  if (!at) return null;
  const now = blockText(at.node);
  if (st.texts.get(i.segment_id) !== now) return null;
  if (now.slice(i.start, i.end) !== i.flagged) return null;
  return { from: at.from + i.start, to: at.from + i.end };
}

function decorations(state: EditorState, st: CheckedState): DecorationSet {
  if (st.hidden || !st.issues.length) return DecorationSet.empty;
  const starts = segmentStarts(state.doc);
  const fresh = new Map<string, boolean>();
  const decos: Decoration[] = [];
  for (const i of st.issues) {
    if (i.severity === "info" || i.end <= i.start) continue;
    const at = starts.get(i.segment_id);
    if (!at) continue;
    let ok = fresh.get(i.segment_id);
    if (ok === undefined) { ok = st.texts.get(i.segment_id) === blockText(at.node); fresh.set(i.segment_id, ok); }
    if (!ok) continue;
    const maybe = i.confidence === "low";
    const cls = `fo-wc fo-wc-${i.category}${maybe ? " fo-wc-maybe" : ""}${st.active === i.key ? " fo-wc-active" : ""}`;
    decos.push(Decoration.inline(at.from + i.start, at.from + i.end, {
      class: cls, "data-wc": i.key, "data-wc-category": i.category, "data-wc-confidence": maybe ? "low" : "high",
    }));
  }
  return DecorationSet.create(state.doc, decos);
}

export const WritingMarks = Extension.create({
  name: "writingMarks",
  addProseMirrorPlugins() {
    return [new Plugin<CheckedState>({
      key: writingKey,
      state: {
        init: () => ({ issues: [], texts: new Map(), active: null, hidden: false }),
        apply: (tr, v) => (tr.getMeta(writingKey) as CheckedState | undefined) ?? v,
      },
      props: {
        decorations(state) {
          const st = writingKey.getState(state);
          return st ? decorations(state, st) : null;
        },
      },
    })];
  },
});

/** The transaction that applies one suggestion, declared as a writing-check change. */
export function applySuggestion(state: EditorState, st: Pick<CheckedState, "texts">, issue: WritingIssue, text: string) {
  const r = issueRange(state.doc, st, issue);
  if (!r) return null;
  const origin: ChangeOrigin = { type: "writing_check", rule: issue.rule };
  const tr = text ? state.tr.insertText(text, r.from, r.to) : state.tr.delete(r.from, r.to);
  return tr.setMeta(ORIGIN_META, origin);
}

/** The element to bring into view for an issue: its own underline when one is drawn, else the
 *  passage (block) that holds it. Never the editor itself: the editor's position mapping gives
 *  the paragraph's parent for an offset at the very start of a passage, and scrolling that sent
 *  the paper to the wrong place (ADR-0055). */
export function issueElement(view: { dom: Element; nodeDOM: (pos: number) => Node | null }, doc: PMNode, i: WritingIssue): HTMLElement | null {
  for (const el of Array.from(view.dom.querySelectorAll<HTMLElement>("[data-wc]"))) {
    if (el.getAttribute("data-wc") === i.key) return el;
  }
  const at = segmentStarts(doc).get(i.segment_id);
  if (!at) return null;
  const block = view.nodeDOM(at.from - 1);
  return block instanceof HTMLElement ? block : null;
}

/** Findings that make the same change: the same rule, the same words, the same first fix. Only
 *  groups of two or more are offered as "apply all" (ADR-0073). */
export function fixGroups(issues: WritingIssue[]): Map<string, WritingIssue[]> {
  const m = new Map<string, WritingIssue[]>();
  for (const i of issues) {
    if (!i.suggestions.length || i.confidence === "low" || i.end <= i.start) continue;
    const k = groupKey(i);
    m.set(k, [...(m.get(k) ?? []), i]);
  }
  for (const [k, v] of m) if (v.length < 2) m.delete(k);
  return m;
}

export const groupKey = (i: WritingIssue) => JSON.stringify([i.rule, i.flagged, i.suggestions[0] ?? ""]);

/** One transaction (one undo step) applying the first fix of each chosen finding whose passage
 *  still reads as it did when checked. Every fix is declared on its own as a writing-check change
 *  (rule, words, fix, place): never as typing. Returns the transaction and how many were applied
 *  and skipped (passage changed since). */
export function applyAll(state: EditorState, st: Pick<CheckedState, "texts">, chosen: WritingIssue[]) {
  const ranged = chosen
    .map((i) => ({ i, r: issueRange(state.doc, st, i) }))
    .filter((x): x is { i: WritingIssue; r: { from: number; to: number } } => !!x.r)
    .sort((a, b) => b.r.from - a.r.from);
  // Overlapping findings: the later one in the paper wins; the other is left for a recheck.
  const kept: typeof ranged = [];
  for (const x of ranged) if (!kept.length || x.r.to <= kept[kept.length - 1]!.r.from) kept.push(x);
  if (!kept.length) return { tr: null, applied: 0, skipped: chosen.length };
  const tr = state.tr;
  for (const { i, r } of kept) {
    const fix = i.suggestions[0] ?? "";
    if (fix) tr.insertText(fix, r.from, r.to); else tr.delete(r.from, r.to);
  }
  const origins = kept.map(({ i }) => ({
    segment_id: i.segment_id,
    origin: { type: "writing_check", rule: i.rule, flagged: i.flagged, fix: i.suggestions[0] ?? "", at: i.start } as ChangeOrigin,
  }));
  tr.setMeta(ORIGINS_META, origins);
  return { tr, applied: kept.length, skipped: chosen.length - kept.length };
}

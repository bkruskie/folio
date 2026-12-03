// The paper's optional concept layer (ADR-0062): the student's concepts underlined where their
// terms occur, as decorations only. The paper's text, its saved body and every export are
// untouched: turning the layer on or off changes nothing but what this window draws.
import { Extension } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { conceptHits, type Term } from "../learning/terms.ts";

export interface ConceptLayerState { on: boolean; terms: Term[]; deco: DecorationSet }
export const conceptKey = new PluginKey<ConceptLayerState>("folioConcepts");

/** Where each concept's term occurs in the paper (document positions). */
export function conceptRanges(doc: PMNode, terms: Term[]): { id: string; from: number; to: number }[] {
  const out: { id: string; from: number; to: number }[] = [];
  if (!terms.length) return out;
  doc.descendants((node, pos) => {
    if (!node.isTextblock) return true;
    // The block's text, with the document position of each character; an inline atom (a
    // citation, a footnote) stands as one space so a term never runs across it.
    let text = "";
    const at: number[] = [];
    node.forEach((child, offset) => {
      const base = pos + 1 + offset;
      if (child.isText) {
        const t = child.text ?? "";
        for (let k = 0; k < t.length; k += 1) at.push(base + k);
        text += t;
      } else { at.push(base); text += " "; }
    });
    for (const h of conceptHits(text, terms)) out.push({ id: h.id, from: at[h.from]!, to: at[h.to - 1]! + 1 });
    return false;
  });
  return out;
}

function build(doc: PMNode, on: boolean, terms: Term[]): DecorationSet {
  if (!on || !terms.length) return DecorationSet.empty;
  return DecorationSet.create(doc, conceptRanges(doc, terms).map((r) =>
    Decoration.inline(r.from, r.to, { class: "fo-concept-term", "data-concept": r.id }, { concept: r.id })));
}

export const ConceptTerms = Extension.create({
  name: "conceptTerms",
  addProseMirrorPlugins() {
    return [new Plugin<ConceptLayerState>({
      key: conceptKey,
      state: {
        init: () => ({ on: false, terms: [], deco: DecorationSet.empty }),
        apply: (tr, v, _old, state) => {
          const m = tr.getMeta(conceptKey) as { on: boolean; terms: Term[] } | undefined;
          if (m) return { ...m, deco: build(state.doc, m.on, m.terms) };
          if (tr.docChanged && v.on) return { ...v, deco: build(state.doc, v.on, v.terms) };
          return v;
        },
      },
      props: { decorations: (state) => conceptKey.getState(state)?.deco ?? null },
    })];
  },
});

/** The concept whose term holds position `pos`, if the layer is on. */
export function conceptAt(state: EditorState, pos: number): string | null {
  const s = conceptKey.getState(state);
  if (!s?.on) return null;
  const found = s.deco.find(pos, pos, (spec) => typeof (spec as { concept?: string }).concept === "string");
  const d = found.find((x) => x.from <= pos && pos <= x.to);
  return d ? (d.spec as { concept: string }).concept : null;
}

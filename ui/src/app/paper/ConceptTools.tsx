// The paper's concept tools (ADR-0062): mark the selected words as a concept in one step, turn
// the concept layer on or off, and a card naming the concept under the pointer or the caret,
// with the student's definition and where they met it. Reading only: the paper never changes.
import { useEffect, useState } from "react";
import type { Editor } from "@tiptap/react";
import { Lightbulb, TextSelect } from "lucide-react";
import { conceptAt, conceptKey } from "./conceptTerms.ts";
import { markConcept, openConcept, originLine, setConceptLayer, useConceptStore } from "../learning/conceptStore.ts";
import { currentPaper } from "../../data/reference.ts";
import { MARK_KEYS } from "../learning/ConceptLayer.tsx";
import { t, useT } from "../../i18n/index.ts";

const TI = { size: 16, "aria-hidden": true } as const;

/** Mark the selected words (within one passage) as a concept: the passage is kept as where it was met. */
export function markSelectionInPaper(editor: Editor): void {
  const { from, to, $from } = editor.state.selection;
  const words = editor.state.doc.textBetween(from, to, " ").replace(/\s+/g, " ").trim();
  let segmentId: string | null = null;
  for (let d = $from.depth; d > 0; d -= 1) {
    const n = $from.node(d);
    if (n.isTextblock && n.attrs.segmentId) { segmentId = n.attrs.segmentId as string; break; }
  }
  const sameBlock = $from.sameParent(editor.state.selection.$to);
  const doc = currentPaper();
  void markConcept(words, segmentId && sameBlock && doc ? { type: "paper", document_id: doc, segment_id: segmentId } : null);
}

export function ConceptTools({ editor }: { editor: Editor }) {
  const t = useT();
  const { api, layer } = useConceptStore();
  if (!api) return null;
  return <>
    <button type="button" aria-label={t("paper.markTheSelectedWordsAs", { MARK_KEYS })} data-tip={t("paper.markAsAConcept", { MARK_KEYS })}
      onMouseDown={(e) => e.preventDefault()} onClick={() => markSelectionInPaper(editor)}>
      <TextSelect {...TI} /><span className="fo-tw fo-tw-2">{t("paper.concept")}</span>
    </button>
    <button type="button" aria-label={t("paper.showMyConceptsInThe")} data-tip={t("paper.showMyConceptsInThe2")} aria-pressed={layer}
      onMouseDown={(e) => e.preventDefault()} onClick={() => setConceptLayer(!layer)}>
      <Lightbulb {...TI} /><span className="fo-tw fo-tw-2">{t("paper.concepts")}</span>
    </button>
  </>;
}

/** Keeps the editor's concept layer in step with the store, and shows the concept under the
 *  pointer (hover) or the caret (keyboard), with its definition and where it was met. */
export function ConceptTip({ editor }: { editor: Editor }) {
  const t = useT();
  const { concepts, layer } = useConceptStore();
  const [hover, setHover] = useState<{ id: string; x: number; y: number } | null>(null);
  const [caret, setCaret] = useState<string | null>(null);
  useEffect(() => {
    if (editor.isDestroyed) return;
    const terms = concepts.map((c) => ({ id: c.id, term: c.term }));
    editor.view.dispatch(editor.state.tr.setMeta(conceptKey, { on: layer, terms }).setMeta("addToHistory", false));
    if (!layer) { setHover(null); setCaret(null); }
  }, [editor, concepts, layer]);
  useEffect(() => {
    if (!layer) return;
    const dom = editor.view.dom as HTMLElement;
    const over = (e: MouseEvent) => {
      const el = (e.target as Element | null)?.closest?.<HTMLElement>(".fo-concept-term");
      if (!el) { setHover(null); return; }
      const r = el.getBoundingClientRect();
      setHover({ id: el.dataset.concept!, x: r.left, y: r.bottom });
    };
    const out = () => setHover(null);
    const sel = () => setCaret(editor.state.selection.empty ? conceptAt(editor.state, editor.state.selection.head) : null);
    const blur = () => setCaret(null);
    dom.addEventListener("mouseover", over);
    dom.addEventListener("mouseleave", out);
    editor.on("selectionUpdate", sel);
    editor.on("focus", sel);
    editor.on("blur", blur);
    return () => {
      dom.removeEventListener("mouseover", over); dom.removeEventListener("mouseleave", out);
      editor.off("selectionUpdate", sel); editor.off("focus", sel); editor.off("blur", blur);
    };
  }, [editor, layer]);
  if (!layer) return null;
  const card = (id: string) => {
    const c = concepts.find((x) => x.id === id);
    if (!c) return null;
    return <>
      <strong>{c.term}</strong>
      <span>{c.definition.trim() ? c.definition : t("paper.notDefinedInYourOwn")}</span>
      <span className="fo-muted">{originLine(c)}</span>
    </>;
  };
  const caretConcept = caret ? concepts.find((x) => x.id === caret) : null;
  return <>
    {hover ? <div className="fo-concept-card" role="tooltip" style={{ left: hover.x, top: hover.y + 4 }}>{card(hover.id)}</div> : null}
    {/* The caret's concept, for keyboard and screen-reader users: polite, never interrupting typing. */}
    <div className="fo-concept-status" role="status" aria-live="polite">
      {caretConcept ? <>
        <span className="fo-concept-status-words">{t("paper.concept2")}{" "}{card(caretConcept.id)}</span>
        <button className="fo-quiet" onMouseDown={(e) => e.preventDefault()} onClick={() => openConcept(caretConcept.id)}>{t("paper.openTheConcept")}</button>
      </> : null}
    </div>
  </>;
}

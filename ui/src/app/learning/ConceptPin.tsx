// A small mark in the source viewer at the passage where the student first met a concept
// (ADR-0062). It holds no text (so selecting and counting characters in the passage is
// unchanged); its name says the concept and where it was met, and it opens the concept.
import type { ConceptView } from "../../contracts/ConceptView";
import { openConcept } from "./conceptStore.ts";

/** Concepts first met in this file, with the character where they were marked. */
export function conceptsMetIn(concepts: ConceptView[], assetId: string): { concept: ConceptView; at: number }[] {
  return concepts.flatMap((c) => (c.origin?.type === "source" && c.origin.asset_id === assetId ? [{ concept: c, at: c.origin.char_start }] : []));
}

export function ConceptPin({ c }: { c: ConceptView }) {
  const def = c.definition.trim() ? `Your definition: ${c.definition}` : "Not defined in your own words yet.";
  return (
    <button type="button" className="fo-concept-pin" data-concept={c.id}
      aria-label={`Concept “${c.term}”: you first met it here. Open the concept.`}
      title={`“${c.term}”: you first met it here. ${def}`}
      onMouseDown={(e) => e.preventDefault()} onClick={() => openConcept(c.id)} />
  );
}

// A small mark in the source viewer at the passage where the student first met a concept
// (ADR-0062). It holds no text (so selecting and counting characters in the passage is
// unchanged); its name says the concept and where it was met, and it opens the concept.
import type { ConceptView } from "../../contracts/ConceptView";
import { openConcept } from "./conceptStore.ts";
import { t, useT } from "../../i18n/index.ts";

/** Concepts first met in this file, with the character where they were marked. */
export function conceptsMetIn(concepts: ConceptView[], assetId: string): { concept: ConceptView; at: number }[] {
  return concepts.flatMap((c) => (c.origin?.type === "source" && c.origin.asset_id === assetId ? [{ concept: c, at: c.origin.char_start }] : []));
}

export function ConceptPin({ c }: { c: ConceptView }) {
  const t = useT();
  const def = c.definition.trim() ? t("learning.yourDefinition", { definition: c.definition }) : t("learning.notDefinedInYourOwn");
  return (
    <button type="button" className="fo-concept-pin" data-concept={c.id}
      aria-label={t("learning.conceptYouFirstMetIt", { term: c.term })}
      title={t("learning.youFirstMetItHere", { term: c.term, def })}
      onMouseDown={(e) => e.preventDefault()} onClick={() => openConcept(c.id)} />
  );
}

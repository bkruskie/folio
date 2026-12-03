// How Learning joins the window: its command palette entries, and the side panel opening when
// something asks the assistant. Kept here so App.tsx only mounts it.
import { useEffect } from "react";
import { ClipboardCheck, Eye, GraduationCap, Lightbulb, MessageCircleQuestion, Share2, TextSelect } from "lucide-react";
import type { LearningApi } from "../../data/learning.ts";
import type { Command } from "../commands.ts";
import type { MapTab } from "../Maps.tsx";
import { askRequests, learningRequests } from "./bus.ts";
import { markSelectionAsConcept } from "./ConceptDialog.tsx";
import { t, useT } from "../../i18n/index.ts";
import { conceptStore, markPickedNow, setConceptLayer } from "./conceptStore.ts";
import { MARK_KEYS } from "./ConceptLayer.tsx";

export function learningCommands({ learning, needProject, showInsights, showMaps }: {
  learning: LearningApi | null | undefined;
  needProject: string | undefined;
  showInsights: () => void;
  showMaps: (tab: MapTab) => void;
}): Command[] {
  const unavailable = needProject ?? (learning ? undefined : t("learning.notAvailableHere"));
  const go = (tab: "learning" | "review", then?: () => void) => () => {
    learningRequests.request({ tab });
    showInsights();
    if (then) setTimeout(then, 0);
  };
  return [
    { id: "mark-concept", group: t("learning.learning"), label: t("learning.markSelectionAsAConcept"), icon: Lightbulb, keywords: t("learning.termDefineDefinitionGlossaryWord"),
      unavailable, run: markSelectionAsConcept },
    { id: "mark-concept-now", group: t("learning.learning"), label: t("learning.markNowDefineLater", { keys: MARK_KEYS }), icon: TextSelect, keywords: t("learning.kwMarkNow"),
      unavailable, run: () => void markPickedNow() },
    { id: "concept-layer", group: t("learning.learning"), label: t("learning.showHideConceptLayer"), icon: Eye, keywords: t("learning.kwConceptLayer"),
      unavailable, run: () => setConceptLayer(!conceptStore().layer) },
    { id: "learning", group: t("learning.learning"), label: t("learning.learningConceptsQuestionsAndConnections"), icon: GraduationCap, keywords: t("learning.conceptsDefinitionsMisconceptionRecurringTerms"),
      unavailable, run: go("learning") },
    { id: "add-question", group: t("learning.learning"), label: t("learning.addAQuestionOrUncertainty"), icon: MessageCircleQuestion, keywords: t("learning.unsureOpenQuestionDoubt"),
      unavailable, run: go("learning", () => document.querySelector<HTMLInputElement>("input[aria-label='New question'], input[aria-label='New uncertainty']")?.focus()) },
    { id: "learning-review", group: t("learning.learning"), label: t("learning.learningReview"), icon: ClipboardCheck, keywords: t("learning.whatHaveILearnedReflection"),
      unavailable, run: go("review") },
    { id: "knowledge-map", group: t("learning.learning"), label: t("learning.knowledgeMap"), icon: Share2, keywords: t("learning.conceptsMapGraphThemes"),
      unavailable, run: () => showMaps("knowledge") },
  ];
}

/** Open the assistant's panel when something asks it a question (the panel types it in). */
export function useAskOpensAssistant(open: () => void): void {
  useEffect(() => askRequests.on(() => open()), [open]);
}

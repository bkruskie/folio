// How Learning joins the window: its command palette entries, and the side panel opening when
// something asks the assistant. Kept here so App.tsx only mounts it.
import { useEffect } from "react";
import { ClipboardCheck, Eye, GraduationCap, Lightbulb, MessageCircleQuestion, Share2, TextSelect } from "lucide-react";
import type { LearningApi } from "../../data/learning.ts";
import type { Command } from "../commands.ts";
import type { MapTab } from "../Maps.tsx";
import { askRequests, learningRequests } from "./bus.ts";
import { markSelectionAsConcept } from "./ConceptDialog.tsx";
import { conceptStore, markPickedNow, setConceptLayer } from "./conceptStore.ts";
import { MARK_KEYS } from "./ConceptLayer.tsx";

export function learningCommands({ learning, needProject, showInsights, showMaps }: {
  learning: LearningApi | null | undefined;
  needProject: string | undefined;
  showInsights: () => void;
  showMaps: (tab: MapTab) => void;
}): Command[] {
  const unavailable = needProject ?? (learning ? undefined : "Not available here.");
  const go = (tab: "learning" | "review", then?: () => void) => () => {
    learningRequests.request({ tab });
    showInsights();
    if (then) setTimeout(then, 0);
  };
  return [
    { id: "mark-concept", group: "Learning", label: "Mark selection as a concept", icon: Lightbulb, keywords: "term define definition glossary word understand",
      unavailable, run: markSelectionAsConcept },
    { id: "mark-concept-now", group: "Learning", label: `Mark selection as a concept now, define it later (${MARK_KEYS})`, icon: TextSelect, keywords: "one step quick term concept",
      unavailable, run: () => void markPickedNow() },
    { id: "concept-layer", group: "Learning", label: "Show or hide my concepts in the paper", icon: Eye, keywords: "concept layer underline terms definitions hover",
      unavailable, run: () => setConceptLayer(!conceptStore().layer) },
    { id: "learning", group: "Learning", label: "Learning: concepts, questions and connections", icon: GraduationCap, keywords: "concepts definitions misconception recurring terms co-citation",
      unavailable, run: go("learning") },
    { id: "add-question", group: "Learning", label: "Add a question or uncertainty", icon: MessageCircleQuestion, keywords: "unsure open question doubt",
      unavailable, run: go("learning", () => document.querySelector<HTMLInputElement>("input[aria-label='New question'], input[aria-label='New uncertainty']")?.focus()) },
    { id: "learning-review", group: "Learning", label: "Learning review", icon: ClipboardCheck, keywords: "what have I learned reflection assumptions further study",
      unavailable, run: go("review") },
    { id: "knowledge-map", group: "Learning", label: "Knowledge map", icon: Share2, keywords: "concepts map graph themes",
      unavailable, run: () => showMaps("knowledge") },
  ];
}

/** Open the assistant's panel when something asks it a question (the panel types it in). */
export function useAskOpensAssistant(open: () => void): void {
  useEffect(() => askRequests.on(() => open()), [open]);
}

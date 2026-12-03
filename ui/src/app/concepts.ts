// Folio's ideas in plain language, for the "Why?" buttons beside panel headers and in the tour.
// Each entry says what the thing is, why Folio keeps it that way, and what to do next. Written
// for a student meeting Folio for the first time; no jargon that is not explained.
import { CLAIM_KINDS } from "../data/research.ts";
import { JUDGEMENT } from "../data/originality.ts";
import { t } from "../i18n/index.ts";

export type ConceptId =
  | "sources" | "evidence" | "claims" | "basis" | "record" | "originality" | "citationCheck"
  | "assistant" | "paper" | "maps" | "insights" | "glass" | "nextSteps"
  | "knowledge" | "connections" | "learningReview";

export interface Concept {
  title: string;
  /** Short paragraphs. */
  body: string[];
  /** Optional list (kinds, steps, categories). */
  list?: { term: string; text: string }[];
}

/** Each concept is written when it is shown, in the interface language. */
const CONCEPT_TEXT: Record<ConceptId, () => Concept> = {
  sources: () => ({
    title: t("guide.concept.sources.title"),
    body: [
      t("guide.concept.sources.body1"),
      t("guide.concept.sources.body2"),
    ],
  }),
  evidence: () => ({
    title: t("guide.concept.evidence.title"),
    body: [
      t("guide.concept.evidence.body1"),
      t("guide.concept.evidence.body2"),
      t("guide.concept.evidence.body3"),
    ],
  }),
  claims: () => ({
    title: t("guide.concept.claims.title"),
    body: [
      t("guide.concept.claims.body1"),
      t("guide.concept.claims.body2"),
    ],
    list: CLAIM_KINDS.map((k) => ({ term: k.label, text: k.hint })),
  }),
  basis: () => ({
    title: t("guide.concept.basis.title"),
    body: [
      t("guide.concept.basis.body1"),
    ],
    list: [
      { term: t("guide.concept.basis.term1"), text: t("guide.concept.basis.text1") },
      { term: t("guide.concept.basis.term2"), text: t("guide.concept.basis.text2") },
      { term: t("guide.concept.basis.term3"), text: t("guide.concept.basis.text3") },
    ],
  }),
  record: () => ({
    title: t("guide.concept.record.title"),
    body: [
      t("guide.concept.record.body1"),
      t("guide.concept.record.body2"),
      t("guide.concept.record.body3"),
    ],
  }),
  originality: () => ({
    title: t("guide.concept.originality.title"),
    body: [
      t("guide.concept.originality.body1"),
      t("guide.concept.originality.body2"),
    ],
    list: Object.values(JUDGEMENT).map((j) => ({ term: j.label, text: j.short })),
  }),
  citationCheck: () => ({
    title: t("guide.concept.citationCheck.title"),
    body: [
      t("guide.concept.citationCheck.body1"),
    ],
    list: [
      { term: t("guide.concept.citationCheck.term1"), text: t("guide.concept.citationCheck.text1") },
      { term: t("guide.concept.citationCheck.term2"), text: t("guide.concept.citationCheck.text2") },
      { term: t("guide.concept.citationCheck.term3"), text: t("guide.concept.citationCheck.text3") },
      { term: t("guide.concept.citationCheck.term4"), text: t("guide.concept.citationCheck.text4") },
      { term: t("guide.concept.citationCheck.term5"), text: t("guide.concept.citationCheck.text5") },
      { term: t("guide.concept.citationCheck.term6"), text: t("guide.concept.citationCheck.text6") },
    ],
  }),
  assistant: () => ({
    title: t("guide.concept.assistant.title"),
    body: [
      t("guide.concept.assistant.body1"),
      t("guide.concept.assistant.body2"),
      t("guide.concept.assistant.body3"),
    ],
  }),
  paper: () => ({
    title: t("guide.concept.paper.title"),
    body: [
      t("guide.concept.paper.body1"),
      t("guide.concept.paper.body2"),
    ],
  }),
  maps: () => ({
    title: t("guide.concept.maps.title"),
    body: [
      t("guide.concept.maps.body1"),
    ],
  }),
  insights: () => ({
    title: t("guide.concept.insights.title"),
    body: [
      t("guide.concept.insights.body1"),
    ],
  }),
  knowledge: () => ({
    title: t("guide.concept.knowledge.title"),
    body: [
      t("guide.concept.knowledge.body1"),
      t("guide.concept.knowledge.body2"),
      t("guide.concept.knowledge.body3"),
    ],
  }),
  connections: () => ({
    title: t("guide.concept.connections.title"),
    body: [
      t("guide.concept.connections.body1"),
    ],
    list: [
      { term: t("guide.concept.connections.term1"), text: t("guide.concept.connections.text1") },
      { term: t("guide.concept.connections.term2"), text: t("guide.concept.connections.text2") },
      { term: t("guide.concept.connections.term3"), text: t("guide.concept.connections.text3") },
      { term: t("guide.concept.connections.term4"), text: t("guide.concept.connections.text4") },
      { term: t("guide.concept.connections.term5"), text: t("guide.concept.connections.text5") },
    ],
  }),
  learningReview: () => ({
    title: t("guide.concept.learningReview.title"),
    body: [
      t("guide.concept.learningReview.body1"),
      t("guide.concept.learningReview.body2"),
      t("guide.concept.learningReview.body3"),
    ],
  }),
  glass: () => ({
    title: t("guide.concept.glass.title"),
    body: [
      t("guide.concept.glass.body1"),
    ],
  }),
  nextSteps: () => ({
    title: t("guide.concept.nextSteps.title"),
    body: [
      t("guide.concept.nextSteps.body1"),
      t("guide.concept.nextSteps.body2"),
    ],
  }),
};

/** A concept in the interface language. */
export function concept(id: ConceptId): Concept { return CONCEPT_TEXT[id](); }

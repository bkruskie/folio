// Learning client (spec §11): concepts marked in a source or the paper with the student's own
// definition, links to source definitions, claims, sources and questions, uncertainties, the
// connections Folio computes, the assistant's suggested connections, and the learning review.
// The core owns all of it and computes everything; this only asks.
import type { CiteEntry } from "../contracts/CiteEntry";
import type { ConceptOrigin } from "../contracts/ConceptOrigin";
import type { ConceptRelation } from "../contracts/ConceptRelation";
import type { InquiryKind } from "../contracts/InquiryKind";
import type { KnowledgeConnections } from "../contracts/KnowledgeConnections";
import type { LearningLinkRole } from "../contracts/LearningLinkRole";
import type { LearningReview } from "../contracts/LearningReview";
import type { LearningTargetKind } from "../contracts/LearningTargetKind";
import type { LearningView } from "../contracts/LearningView";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface ConceptDraft {
  term: string;
  definition: string;
  sourceIds?: string[];
  origin?: ConceptOrigin | null;
  reference?: CiteEntry | null;
}

export interface LearningApi {
  view(): Promise<LearningView>;
  connections(): Promise<KnowledgeConnections>;
  review(): Promise<LearningReview>;
  addConcept(projectId: string, c: ConceptDraft): Promise<{ id: string }>;
  /** A new definition (earlier ones are kept). `corrects` records a corrected misconception. */
  updateConcept(projectId: string, id: string, revision: number, c: ConceptDraft, corrects?: { why?: string }): Promise<unknown>;
  addInquiry(projectId: string, text: string, kind: InquiryKind): Promise<{ id: string }>;
  link(projectId: string, fromId: string, targetKind: LearningTargetKind, targetId: string, role: LearningLinkRole, note?: string, relation?: ConceptRelation): Promise<unknown>;
  /** Give a concept-to-concept link another relation (the old link is kept, removed with the reason). */
  relabel?(projectId: string, linkId: string, relation: ConceptRelation, reason?: string): Promise<unknown>;
  /** Accept or reject a link the assistant suggested. */
  decideLink?(projectId: string, linkId: string, accept: boolean, note?: string): Promise<unknown>;
  unlink(projectId: string, linkId: string, reason: string): Promise<unknown>;
  decideConnection(projectId: string, suggestionId: string, accept: boolean, note?: string): Promise<unknown>;
  shareReview(projectId: string, include: boolean): Promise<unknown>;
  watch(onChanged: () => void): Subscription;
}

export function learningFrom(t: CoreTransport): LearningApi {
  const run = (type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target));
  const body = (c: ConceptDraft) => {
    const b: Record<string, unknown> = { term: c.term, definition: c.definition, source_ids: c.sourceIds ?? [] };
    if (c.origin) b.origin = c.origin;
    if (c.reference) b.reference = c.reference;
    return b;
  };
  return {
    view: () => t.query("learning.view"),
    connections: () => t.query("learning.connections"),
    review: () => t.query("learning.review"),
    addConcept: (p, c) => run("learning.concept.add", p, body(c)) as Promise<{ id: string }>,
    updateConcept: (p, id, revision, c, corrects) => {
      const b = body({ ...c, origin: null });
      if (corrects) { b.corrects_misconception = true; if (corrects.why) b.why_changed = corrects.why; }
      return run("learning.concept.update", p, b, { record_id: id, expected_revision: revision });
    },
    addInquiry: (p, text, kind) => run("learning.question.add", p, { text, kind }) as Promise<{ id: string }>,
    link: (p, from_id, target_kind, target_id, role, note, relation) =>
      run("learning.link.add", p, { from_id, target_kind, target_id, role, ...(note ? { note } : {}), ...(relation ? { relation } : {}) }),
    relabel: (p, id, relation, reason) =>
      run("learning.link.relabel", p, reason ? { relation, reason } : { relation }, { record_id: id, expected_revision: null }),
    decideLink: (p, id, accept, note) =>
      run("learning.link.decide", p, note ? { accept, note } : { accept }, { record_id: id, expected_revision: null }),
    unlink: (p, id, reason) => run("learning.link.remove", p, { reason }, { record_id: id, expected_revision: null }),
    decideConnection: (p, id, accept, note) =>
      run("learning.connection.decide", p, note ? { accept, note } : { accept }, { record_id: id, expected_revision: null }),
    shareReview: (p, include) => run("learning.review.share", p, { include }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({ onEvent: () => onChanged(), onGap: () => onChanged() });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

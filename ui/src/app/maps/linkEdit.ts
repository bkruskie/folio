// Editing links on the research maps (ADR-0062): which links the student may draw between two
// things on a map, and what can be done to a link already drawn. Every change is one of the
// core's existing commands (claim.link / claim.withdraw_link / claim.decide_link for claims and
// evidence; learning.link.add / .relabel / .remove / .decide for concepts and questions), so it
// is checked and recorded there; nothing here changes a record by itself. The assistant's
// suggested links stay suggestions until the student accepts them.
import type { ClaimRelation } from "../../contracts/ClaimRelation";
import type { ConceptRelation } from "../../contracts/ConceptRelation";
import type { LearningLinkRole } from "../../contracts/LearningLinkRole";
import type { LearningTargetKind } from "../../contracts/LearningTargetKind";
import type { LinkTarget } from "../../contracts/LinkTarget";
import type { MapEdge } from "../../contracts/MapEdge";
import type { MapNode } from "../../contracts/MapNode";
import type { ClaimView } from "../../contracts/ClaimView";
import type { LearningApi } from "../../data/learning.ts";
import type { ResearchApi } from "../../data/research.ts";
import { CONCEPT_RELATIONS, RELATION_WORD } from "../learning/relations.ts";
import { t, useT } from "../../i18n/index.ts";

export type EditTab = "evidence" | "argument" | "knowledge";

/** The commands the maps may send, for the open project. */
export interface MapEditApi {
  claimLink(claimId: string, relation: ClaimRelation, to: LinkTarget, reason?: string): Promise<unknown>;
  claimWithdraw(linkId: string, reason: string, replaceWith?: ClaimRelation): Promise<unknown>;
  claimDecide(linkId: string, accept: boolean, reason?: string): Promise<unknown>;
  learningLink(fromId: string, kind: LearningTargetKind, targetId: string, role: LearningLinkRole, relation?: ConceptRelation, note?: string): Promise<unknown>;
  learningRelabel?(linkId: string, relation: ConceptRelation, reason?: string): Promise<unknown>;
  learningRemove(linkId: string, reason: string): Promise<unknown>;
  learningDecide?(linkId: string, accept: boolean, note?: string): Promise<unknown>;
}

export function mapEditFrom(research: ResearchApi | null | undefined, learning: LearningApi | null | undefined, projectId: string): MapEditApi | undefined {
  if (!research || !learning) return undefined;
  // `claim.link` names the claim; the revision is not checked for a new link.
  const claim = (id: string) => ({ id, revision: 0 }) as unknown as ClaimView;
  return {
    claimLink: (id, relation, to, reason) => research.linkClaim(projectId, claim(id), relation, to, reason),
    claimWithdraw: (id, reason, replaceWith) => research.withdrawLink(projectId, id, reason, replaceWith),
    claimDecide: (id, accept, reason) => research.decideLink(projectId, id, accept, reason),
    learningLink: (from, kind, target, role, relation, note) => learning.link(projectId, from, kind, target, role, note, relation),
    ...(learning.relabel ? { learningRelabel: (id: string, r: ConceptRelation, reason?: string) => learning.relabel!(projectId, id, r, reason) } : {}),
    learningRemove: (id, reason) => learning.unlink(projectId, id, reason),
    ...(learning.decideLink ? { learningDecide: (id: string, accept: boolean, note?: string) => learning.decideLink!(projectId, id, accept, note) } : {}),
  };
}

export const CLAIM_RELATIONS: ClaimRelation[] = ["supports", "challenges", "qualifies", "rests_on"];
/** "A … the claim B". */
export const CLAIM_REL_WORD: Record<ClaimRelation, string> = {
  supports: "supports", challenges: "challenges", qualifies: "qualifies (limits)", get rests_on() { return t("maplinks.isAGroundFor"); },
};

/** One way to link two things, ready to send. */
export interface LinkChoice {
  key: string;
  /** The link in words: "A supports B". */
  label: string;
  make: (api: MapEditApi, reason?: string) => Promise<unknown>;
}

const evidenceAccepted = (n: MapNode) => n.basis !== "suggested" && !n.flags.includes("proposed");
const isLinkableSource = (n: MapNode) => n.kind === "source" && n.id.startsWith("src_");

/**
 * The links the student may draw from `a` to `b` on this map (either may be the "from" the
 * student chose first; the link is stored the way the record keeps it). Empty: none.
 */
export function linkChoices(tab: EditTab, a: MapNode, b: MapNode): LinkChoice[] {
  if (a.id === b.id) return [];
  const name = (n: MapNode) => `“${n.label}”`;
  if (tab === "evidence" || tab === "argument") {
    // Something bears on a claim: stored on the claim, as the Claims panel does.
    const bearer = (from: MapNode, claim: MapNode): LinkChoice[] => {
      if (claim.kind !== "claim" || claim.flags.includes("withdrawn")) return [];
      if (from.kind === "claim" && !from.flags.includes("withdrawn")) {
        return CLAIM_RELATIONS.map((r) => ({ key: `claim:${r}`, label: `${name(from)} ${CLAIM_REL_WORD[r]} ${name(claim)}`,
          make: (api, reason) => api.claimLink(claim.id, r, { type: "claim", id: from.id }, reason) }));
      }
      if (tab === "evidence" && from.kind === "evidence" && evidenceAccepted(from)) {
        return CLAIM_RELATIONS.map((r) => ({ key: `evidence:${r}`, label: `${name(from)} ${CLAIM_REL_WORD[r]} ${name(claim)}`,
          make: (api, reason) => api.claimLink(claim.id, r, { type: "evidence", id: from.id }, reason) }));
      }
      return [];
    };
    const forward = bearer(a, b);
    return forward.length ? forward : b.kind !== "claim" ? bearer(b, a) : [];
  }
  // Knowledge map: links from concepts and questions.
  const from = (c: MapNode, tx: MapNode): LinkChoice[] => {
    if (c.kind === "concept" && tx.kind === "concept") {
      return CONCEPT_RELATIONS.map((r) => ({ key: `concept:${r}`, label: `${name(c)} ${RELATION_WORD[r]} ${name(tx)}`,
        make: (api, reason) => api.learningLink(c.id, "concept", tx.id, "related", r, reason) }));
    }
    if (c.kind === "concept" && tx.kind === "claim") {
      return [{ key: "related", label: t("maplinks.isRelatedToTheClaim", { nameC: name(c), nameTx: name(tx) }), make: (api, reason) => api.learningLink(c.id, "claim", tx.id, "related", undefined, reason) }];
    }
    if (c.kind === "concept" && isLinkableSource(tx)) {
      return [{ key: "related", label: t("maplinks.isRelatedToTheSource", { nameC: name(c), nameTx: name(tx) }), make: (api, reason) => api.learningLink(c.id, "source", tx.id, "related", undefined, reason) }];
    }
    if (c.kind === "concept" && tx.kind === "evidence") {
      return [{ key: "defines", label: t("maplinks.defines", { nameTx: name(tx), nameC: name(c) }), make: (api, reason) => api.learningLink(c.id, "evidence", tx.id, "defines", undefined, reason) }];
    }
    if (c.kind === "question" && (tx.kind === "concept" || tx.kind === "claim" || isLinkableSource(tx) || tx.kind === "question")) {
      const kind: LearningTargetKind = tx.kind === "concept" ? "concept" : tx.kind === "claim" ? "claim" : tx.kind === "question" ? "question" : "source";
      return [{ key: "about", label: t("maplinks.isAbout", { nameC: name(c), nameTx: name(tx) }), make: (api, reason) => api.learningLink(c.id, kind, tx.id, "about", undefined, reason) }];
    }
    return [];
  };
  const forward = from(a, b);
  if (forward.length) return forward;
  // The other way round, when only that makes sense (a passage chosen first, then its concept).
  return a.kind === "concept" && b.kind === "concept" ? [] : from(b, a);
}

/** What the student can do to a link already on the map. */
export interface EdgeActions {
  /** Other relations it can be given (a new link replaces it; both are kept). */
  relabel: { key: string; word: string; reasonRequired: boolean; run: (api: MapEditApi, reason: string) => Promise<unknown> }[];
  /** Take it back (kept in the record with the reason). */
  remove: ((api: MapEditApi, reason: string) => Promise<unknown>) | null;
  /** Accept or reject the assistant's suggestion; rejecting a claim link needs a reason. */
  decide: ((api: MapEditApi, accept: boolean, reason?: string) => Promise<unknown>) | null;
  rejectNeedsReason: boolean;
}

export function edgeActions(e: MapEdge): EdgeActions | null {
  if (!e.link_kind) return null;
  const waiting = e.basis === "suggested";
  if (e.link_kind === "claim") {
    const now = e.relation as ClaimRelation;
    return {
      relabel: waiting ? [] : CLAIM_RELATIONS.filter((r) => r !== now).map((r) => ({
        key: r, word: CLAIM_REL_WORD[r], reasonRequired: true, run: (api, reason) => api.claimWithdraw(e.id, reason, r),
      })),
      remove: waiting ? null : (api, reason) => api.claimWithdraw(e.id, reason),
      decide: waiting ? (api, accept, reason) => api.claimDecide(e.id, accept, reason) : null,
      rejectNeedsReason: true,
    };
  }
  const now = e.concept_relation;
  return {
    relabel: waiting || !now ? [] : CONCEPT_RELATIONS.filter((r) => r !== now).map((r) => ({
      key: r, word: RELATION_WORD[r], reasonRequired: false,
      run: (api, reason) => (api.learningRelabel ? api.learningRelabel(e.id, r, reason || undefined) : Promise.reject(new Error(t("maplinks.notAvailableHere")))),
    })),
    remove: waiting ? null : (api, reason) => api.learningRemove(e.id, reason),
    decide: waiting ? (api, accept, reason) => (api.learningDecide ? api.learningDecide(e.id, accept, reason) : Promise.reject(new Error(t("maplinks.notAvailableHere")))) : null,
    rejectNeedsReason: false,
  };
}

// Research client: the project's sources and evidence. The core's `research` module owns them;
// this only asks it. Every change is a command the core checks again (who may do it, whether
// the words are really in the source, whether the revision is current).
import type { ClaimKind } from "../contracts/ClaimKind";
import type { ClaimView } from "../contracts/ClaimView";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { SourceFields } from "../contracts/SourceFields";
import type { SourceKind } from "../contracts/SourceKind";
import type { SourceView } from "../contracts/SourceView";
import type { ClaimRelation } from "../contracts/ClaimRelation";
import type { LinkTarget } from "../contracts/LinkTarget";
import type { FileDetection } from "../contracts/FileDetection";
import type { ReferencePreview } from "../contracts/ReferencePreview";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { SourceChange } from "../contracts/SourceChange";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type RecordAnchor, type RecordCheck, type Subscription } from "./transport.ts";
import { t, useT } from "../i18n/index.ts";

export interface ResearchApi {
  sources(): Promise<SourceView[]>;
  evidence(): Promise<EvidenceView[]>;
  /** `fromFile` names fields whose values the student took, unchanged, from `detect`: the core
   *  checks them against the file again and records them as from the file (unverified). */
  createSource(projectId: string, kind: SourceKind, fields: SourceFields, assetId?: string, fromFile?: string[]): Promise<SourceView>;
  /** Replace a source's details; a changed value becomes typed (or from the file) and unverified. */
  updateSource(projectId: string, s: SourceView, kind: SourceKind, fields: SourceFields, fromFile?: string[]): Promise<SourceView>;
  /** Mark fields checked against the original (or not checked again). Only the student does. */
  verifySource(projectId: string, s: SourceView, fields: string[], verified: boolean): Promise<SourceView>;
  /** Set a source's cautions (user-generated, contested) with the student's reason (ADR-0053). */
  markSource?(projectId: string, s: SourceView, marks: import("../contracts/SourceMark").SourceMark[], note: string | null): Promise<SourceView>;
  /** After comparing OCR'd words with the picture: do they match? (ADR-0053) */
  confirmOcr?(projectId: string, e: EvidenceView, matches: boolean): Promise<EvidenceView>;
  /** What the file itself says about its source, as suggestions; nothing is written. */
  detect(assetId: string): Promise<FileDetection>;
  /** Add one entry of an imported reference file as a source; fields kept exactly as the entry
   *  gives them are recorded as from the file, anything changed as typed. */
  addReference(projectId: string, kind: SourceKind, fields: SourceFields, assetId: string, index: number): Promise<SourceView>;
  /** Ask Folio to read a file's details again from its stored original (in the background). */
  lookAgain(projectId: string, assetId: string): Promise<unknown>;
  /** Every recorded change to a source's details, from the record. */
  sourceHistory(sourceId: string): Promise<SourceChange[]>;
  /** How these details would read in a reference list, as typed; nothing is stored. */
  previewReference(style: CitationStyle, kind: SourceKind, fields: SourceFields): Promise<ReferencePreview>;
  /** Save the passage `char_start..char_end` of a file's extracted text. The core cuts the words
   *  from the stored text itself, so what is saved is exactly what the source says. */
  capture(projectId: string, assetId: string, charStart: number, charEnd: number, kind: EvidenceKind, note?: string): Promise<EvidenceView>;
  observe(projectId: string, text: string): Promise<EvidenceView>;
  decide(projectId: string, e: EvidenceView, accept: boolean, reason?: string): Promise<EvidenceView>;
  claims(): Promise<ClaimView[]>;
  /** A claim, what kind of statement it is (your call), and the evidence it rests on. The core
   *  refuses a quotation that is not word for word, or a source kind with no evidence. */
  createClaim(projectId: string, text: string, kind: ClaimKind, evidence: string[]): Promise<ClaimView>;
  /** A link on claim `c` to `to`: "to supports/challenges/qualifies c", or "c rests on to". */
  linkClaim(projectId: string, c: ClaimView, relation: ClaimRelation, to: LinkTarget, reason?: string): Promise<ClaimView>;
  /** Accept or reject a link the assistant proposed (rejecting needs a reason). */
  decideLink(projectId: string, linkId: string, accept: boolean, reason?: string): Promise<ClaimView>;
  /** Declare or confirm what kind of statement a claim is. */
  setClaimKind(projectId: string, c: ClaimView, kind: ClaimKind): Promise<ClaimView>;
  /** Withdraw one link with a reason (kept in the claim's history); with `replaceWith`, a new
   *  link to the same thing with that relation is made in the same step. */
  withdrawLink(projectId: string, linkId: string, reason: string, replaceWith?: ClaimRelation): Promise<ClaimView>;
  /** Withdraw a claim: it stays in the record, marked withdrawn. */
  withdrawClaim(projectId: string, c: ClaimView): Promise<ClaimView>;
  /** The project's record recomputed from its hash chain. */
  verifyRecord(): Promise<{ events: number; fingerprint: string; broken_at: number | null }>;
  /** The chain and whether the project's data agrees with it (slower: on demand only). */
  checkRecord?(): Promise<RecordCheck>;
  /** Whether today's record contains an earlier fingerprint. */
  anchorRecord?(fingerprint: string): Promise<RecordAnchor>;
  /** Called when sources or evidence may have changed (or events were missed). */
  watch(onChanged: () => void): Subscription;
  /** Called when the record grew through anything else: the paper, the assistant, Glass Screen,
   *  the work record… (every audited event adds to it). */
  watchRecord(onChanged: () => void): Subscription;
}

/** Events that reload the research lists (and with them the record). */
const RESEARCH_EVENT = /^(source|evidence|asset|claim)\./;

export function researchFrom(tr: CoreTransport): ResearchApi {
  const run = <T,>(type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    tr.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  return {
    sources: () => tr.query("sources.list"),
    evidence: () => tr.query("evidence.list", {}),
    createSource: (p, kind, fields, assetId, fromFile) =>
      run("source.create", p, { kind, fields, ...(assetId ? { asset_id: assetId } : {}), ...(fromFile?.length ? { from_file: fromFile } : {}) }),
    updateSource: (p, s, kind, fields, fromFile) =>
      run("source.update", p, { kind, fields, ...(fromFile?.length ? { from_file: fromFile } : {}) }, { record_id: s.id, expected_revision: s.revision }),
    verifySource: (p, s, fields, verified) =>
      run("source.verify", p, { fields, verified }, { record_id: s.id, expected_revision: s.revision }),
    markSource: (p, s, marks, note) => run("source.mark", p, { marks, note }, { record_id: s.id, expected_revision: s.revision }),
    confirmOcr: (p, e, matches) => run("evidence.confirm_ocr", p, { matches }, { record_id: e.id, expected_revision: e.revision }),
    detect: (assetId) => tr.query("source.detect", { asset_id: assetId }),
    addReference: (p, kind, fields, assetId, index) =>
      run("source.create", p, { kind, fields, from_reference: { asset_id: assetId, index } }),
    lookAgain: (p, assetId) => run("source.look_again", p, {}, { record_id: assetId, expected_revision: null }),
    sourceHistory: (sourceId) => tr.query("source.history", { source_id: sourceId }),
    previewReference: (style, kind, fields) => tr.query("reference.preview", { style, kind, fields }),
    capture: (p, asset_id, char_start, char_end, kind, note) =>
      run("evidence.capture", p, note ? { asset_id, char_start, char_end, kind, note } : { asset_id, char_start, char_end, kind }),
    observe: (p, text) => run("evidence.observe", p, { text }),
    decide: (p, e, accept, reason) =>
      run("evidence.decide", p, reason ? { accept, reason } : { accept }, { record_id: e.id, expected_revision: e.revision }),
    claims: () => tr.query("claims.list"),
    createClaim: (p, text, kind, evidence) => run("claim.create", p, { text, kind, evidence }),
    linkClaim: (p, c, relation, to, reason) =>
      run("claim.link", p, reason ? { relation, to, reason } : { relation, to }, { record_id: c.id, expected_revision: c.revision }),
    decideLink: (p, linkId, accept, reason) =>
      run("claim.decide_link", p, reason ? { accept, reason } : { accept }, { record_id: linkId, expected_revision: null }),
    setClaimKind: (p, c, kind) => run("claim.set_kind", p, { kind }, { record_id: c.id, expected_revision: c.revision }),
    withdrawLink: (p, linkId, reason, replaceWith) =>
      run("claim.withdraw_link", p, replaceWith ? { reason, replace_with: replaceWith } : { reason }, { record_id: linkId, expected_revision: null }),
    withdrawClaim: (p, c) => run("claim.withdraw", p, {}, { record_id: c.id, expected_revision: c.revision }),
    verifyRecord: () => tr.query("record.verify"),
    checkRecord: () => tr.query("record.check"),
    anchorRecord: (fingerprint) => tr.query("record.anchor", { fingerprint }),
    watch: (onChanged) => {
      if (!tr.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (RESEARCH_EVENT.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return tr.subscribe((d) => client.receive(d));
    },
    watchRecord: (onChanged) => {
      if (!tr.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (!RESEARCH_EVENT.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return tr.subscribe((d) => client.receive(d));
    },
  };
}

/** Where a passage sits, in words a student can check against the original. */
export function placeOf(e: { kind?: string; locator: { page: number | null; line_start: number; line_end: number } | null }): string {
  const l = e.locator;
  // A figure is a region of a picture or page, not words: it has no text place to find.
  if (!l) return e.kind === "figure" ? t("data.figureRegion") : t("data.notFoundInTheSource");
  // Line numbers count lines of the whole extracted text, so on a paged source the page is
  // what a reader can find; lines are given only for sources without pages.
  if (l.page != null) return t("data.placePage", { page: l.page });
  return l.line_start === l.line_end ? t("data.placeLine", { line: l.line_start }) : t("data.placeLines", { start: l.line_start, end: l.line_end });
}

/** Each kind of statement, in the words a student sees, and what it must rest on. */
export const CLAIM_KINDS: { kind: ClaimKind; label: string; hint: string }[] = [
  { kind: "quotation", get label() { return t("data.quotation"); }, get hint() { return t("data.theSourceSExactWords"); } },
  { kind: "paraphrase", get label() { return t("data.paraphrase"); }, get hint() { return t("data.oneSourceSIdeaIn"); } },
  { kind: "summary", get label() { return t("data.summary"); }, get hint() { return t("data.aCondensedAccountOfA"); } },
  { kind: "statistic", get label() { return t("data.statistic"); }, get hint() { return t("data.aFigureFromASource"); } },
  { kind: "synthesis", get label() { return t("data.synthesis"); }, get hint() { return t("data.combinesTwoOrMoreSources"); } },
  { kind: "interpretation", get label() { return t("data.interpretation"); }, get hint() { return t("data.yourReadingOfWhatA"); } },
  { kind: "inference", get label() { return t("data.inference"); }, get hint() { return t("data.followsFromEvidenceYouName"); } },
  { kind: "assumption", get label() { return t("data.assumption"); }, get hint() { return t("data.takenAsGivenAndLabelled"); } },
  { kind: "hypothesis", get label() { return t("data.hypothesisOrConjecture"); }, get hint() { return t("data.tentativeToBeTested"); } },
  { kind: "argument", get label() { return t("data.yourArgument"); }, get hint() { return t("data.yourOwnPosition"); } },
  { kind: "observation", get label() { return t("data.yourObservation"); }, get hint() { return t("data.fromYourOwnNotesOr"); } },
];
export const claimLabel = (k: ClaimKind): string => CLAIM_KINDS.find((c) => c.kind === k)?.label ?? k;

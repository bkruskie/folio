// Writing checker client (ADR-0046). The checking is Folio's deterministic checker in the core,
// run off the window's thread; this only asks it, and records the student's choices (rules off,
// ignore once, the project's dictionary) as commands.
import type { WritingCategory } from "../contracts/WritingCategory";
import type { WritingCheckRequest } from "../contracts/WritingCheckRequest";
import type { WritingDialect } from "../contracts/WritingDialect";
import type { WritingIssue } from "../contracts/WritingIssue";
import type { WritingReport } from "../contracts/WritingReport";
import type { WritingRuleInfo } from "../contracts/WritingRuleInfo";
import type { WritingSettingsView } from "../contracts/WritingSettingsView";
import type { WritingSummary } from "../contracts/WritingSummary";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport } from "./transport.ts";
import { t, useT } from "../i18n/index.ts";

export interface WritingApi {
  check(req: WritingCheckRequest): Promise<WritingReport>;
  settings(documentId: string): Promise<WritingSettingsView>;
  rules(documentId: string): Promise<WritingRuleInfo[]>;
  summary(): Promise<WritingSummary>;
  setRule(projectId: string, documentId: string, rule: string, on: boolean): Promise<unknown>;
  setDialect(projectId: string, documentId: string, dialect: WritingDialect): Promise<unknown>;
  ignore(projectId: string, documentId: string, issue: WritingIssue): Promise<unknown>;
  addWord(projectId: string, word: string): Promise<unknown>;
  removeWord(projectId: string, word: string): Promise<unknown>;
  /** Folio checks the saved paper and keeps the counts for the writing summary. */
  record(projectId: string, documentId: string): Promise<unknown>;
}

export function writingFrom(tr: CoreTransport): WritingApi | null {
  const writingCheck = tr.writingCheck?.bind(tr);
  if (!writingCheck) return null;
  const doc = (id: string) => ({ record_id: id, expected_revision: null });
  return {
    check: (req) => writingCheck(req),
    settings: (document_id) => tr.query("writing.settings", { document_id }),
    rules: (document_id) => tr.query("writing.rules", { document_id }),
    summary: () => tr.query("writing.summary"),
    setRule: (p, d, rule, on) => tr.execute(makeCommand("writing.rule.set", p, { rule, on }, doc(d))),
    setDialect: (p, d, dialect) => tr.execute(makeCommand("writing.dialect.set", p, { dialect }, doc(d))),
    ignore: (p, d, i) => tr.execute(makeCommand("writing.issue.ignore", p,
      { segment_id: i.segment_id, rule: i.rule, flagged: i.flagged, category: i.category }, doc(d))),
    addWord: (p, word) => tr.execute(makeCommand("writing.word.add", p, { word })),
    removeWord: (p, word) => tr.execute(makeCommand("writing.word.remove", p, { word })),
    record: (p, d) => tr.execute(makeCommand("writing.check.record", p, {}, doc(d))),
  };
}

export const CATEGORY_WORDS: Record<WritingCategory, string> = {
  get spelling() { return t("data.spelling"); }, get grammar() { return t("data.grammar"); }, get punctuation() { return t("data.punctuation"); }, get style() { return t("data.academicStyle"); },
  get consistency() { return t("data.consistency"); }, get readability() { return t("data.readability"); }, get evidence() { return t("data.evidence"); },
};

/** The line under each category, so the kind is clear without colour. */
export const CATEGORY_LINE: Record<WritingCategory, string> = {
  get spelling() { return t("data.wavyLine"); }, get grammar() { return t("data.doubleLine"); }, get punctuation() { return t("data.solidLine"); }, get style() { return t("data.dottedLine"); },
  get consistency() { return t("data.dashedLine"); }, get readability() { return t("data.noUnderlineListedOnly"); }, get evidence() { return t("data.thickDashedLine"); },
};

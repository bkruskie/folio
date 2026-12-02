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

export function writingFrom(t: CoreTransport): WritingApi | null {
  const writingCheck = t.writingCheck?.bind(t);
  if (!writingCheck) return null;
  const doc = (id: string) => ({ record_id: id, expected_revision: null });
  return {
    check: (req) => writingCheck(req),
    settings: (document_id) => t.query("writing.settings", { document_id }),
    rules: (document_id) => t.query("writing.rules", { document_id }),
    summary: () => t.query("writing.summary"),
    setRule: (p, d, rule, on) => t.execute(makeCommand("writing.rule.set", p, { rule, on }, doc(d))),
    setDialect: (p, d, dialect) => t.execute(makeCommand("writing.dialect.set", p, { dialect }, doc(d))),
    ignore: (p, d, i) => t.execute(makeCommand("writing.issue.ignore", p,
      { segment_id: i.segment_id, rule: i.rule, flagged: i.flagged, category: i.category }, doc(d))),
    addWord: (p, word) => t.execute(makeCommand("writing.word.add", p, { word })),
    removeWord: (p, word) => t.execute(makeCommand("writing.word.remove", p, { word })),
    record: (p, d) => t.execute(makeCommand("writing.check.record", p, {}, doc(d))),
  };
}

export const CATEGORY_WORDS: Record<WritingCategory, string> = {
  spelling: "Spelling", grammar: "Grammar", punctuation: "Punctuation", style: "Academic style",
  consistency: "Consistency", readability: "Readability", evidence: "Evidence",
};

/** The line under each category, so the kind is clear without colour. */
export const CATEGORY_LINE: Record<WritingCategory, string> = {
  spelling: "wavy line", grammar: "double line", punctuation: "solid line", style: "dotted line",
  consistency: "dashed line", readability: "no underline (listed only)", evidence: "thick dashed line",
};

// Originality check client: the stored report of a paper (matches judged from Folio's record),
// asking for a check, the instructor's section, and meaning-level matches by the embedding model.
// The core matches and judges everything (domain::originality); this only asks.
import { t } from "../i18n/index.ts";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { MatchJudgement } from "../contracts/MatchJudgement";
import type { MatchKind } from "../contracts/MatchKind";
import type { MeaningReport } from "../contracts/MeaningReport";
import type { OriginalityReport } from "../contracts/OriginalityReport";
import type { RenderedReport } from "../contracts/RenderedReport";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface OriginalityApi {
  papers(): Promise<DocumentSummary[]>;
  /** The last stored check of a paper, or null if none has run. */
  report(documentId: string): Promise<OriginalityReport | null>;
  /** Queue a check now (saves queue one by themselves). */
  check(projectId: string, documentId: string): Promise<unknown>;
  /** Meaning-level matches by the embedding model assigned in Models (shown apart). */
  meaning(projectId: string, documentId: string): Promise<MeaningReport>;
  /** The report as Markdown and HTML, for the instructor. */
  export(documentId: string): Promise<RenderedReport>;
  /** Called when a check may have finished. */
  watch(onChanged: () => void): Subscription;
}

export function originalityFrom(t: CoreTransport): OriginalityApi {
  return {
    papers: () => t.query("documents.list"),
    report: (document_id) => t.query("originality.report", { document_id }),
    check: (projectId, document_id) => t.execute(makeCommand("originality.check", projectId, { document_id })),
    meaning: async (projectId, document_id) =>
      (await t.execute(makeCommand("originality.meaning", projectId, { document_id }))) as MeaningReport,
    export: (document_id) => t.query("originality.export", { document_id }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (d.event.event_type.startsWith("task.")) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** Each category's name, tone and order (most to act on first). Tone is never the only sign. */
export const JUDGEMENT: Record<MatchJudgement, { label: string; tone: "danger" | "warn" | "ok" | "info"; short: string }> = {
  not_cited: { get label() { return t("orig.j.notCited"); }, tone: "danger", get short() { return t("orig.s.notCited"); } },
  ai_or_paste: { get label() { return t("orig.j.aiOrPaste"); }, tone: "danger", get short() { return t("orig.s.aiOrPaste"); } },
  cited_not_quoted: { get label() { return t("orig.j.citedNotQuoted"); }, tone: "warn", get short() { return t("orig.s.citedNotQuoted"); } },
  quoted_not_cited: { get label() { return t("orig.j.quotedNotCited"); }, tone: "warn", get short() { return t("orig.s.quotedNotCited"); } },
  quoted_cited: { get label() { return t("orig.j.quotedCited"); }, tone: "ok", get short() { return t("orig.s.quotedCited"); } },
  own_writing: { get label() { return t("orig.j.ownWriting"); }, tone: "info", get short() { return t("orig.s.ownWriting"); } },
  common_phrase: { get label() { return t("orig.j.commonPhrase"); }, tone: "info", get short() { return t("orig.s.commonPhrase"); } },
};

export const KIND_WORD: Record<MatchKind, string> = {
  get exact() { return t("orig.kind.exact"); },
  get near_exact() { return t("orig.kind.nearExact"); },
  get edited() { return t("orig.kind.edited"); },
  get patchwriting() { return t("orig.kind.patchwriting"); },
};

/** Where the words are, in words. */
export function placeWords(p: { name: string; page_start: number | null; page_end: number | null; line_start: number; line_end: number }): string {
  const page = p.page_start == null ? "" : p.page_end != null && p.page_end !== p.page_start ? t("orig.place.pages", { start: p.page_start, end: p.page_end }) : t("orig.place.page", { page: p.page_start });
  const lines = p.line_end !== p.line_start ? t("orig.place.lines", { start: p.line_start, end: p.line_end }) : t("orig.place.line", { line: p.line_start });
  return `${p.name}${page}, ${lines}`;
}

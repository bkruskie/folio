// Originality check client: the stored report of a paper (matches judged from Folio's record),
// asking for a check, the instructor's section, and meaning-level matches by the embedding model.
// The core matches and judges everything (domain::originality); this only asks.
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
  not_cited: { label: "Not cited", tone: "danger", short: "Not cited" },
  ai_or_paste: { label: "Came in through an AI suggestion or a paste", tone: "danger", short: "AI or paste" },
  cited_not_quoted: { label: "Cited, but too close to the source", tone: "warn", short: "Too close" },
  quoted_not_cited: { label: "Quoted, not cited", tone: "warn", short: "No citation" },
  quoted_cited: { label: "Quoted and cited", tone: "ok", short: "Quoted and cited" },
  own_writing: { label: "Your own writing in this project", tone: "info", short: "Your writing" },
  common_phrase: { label: "Common phrase or short match", tone: "info", short: "Common phrase" },
};

export const KIND_WORD: Record<MatchKind, string> = {
  exact: "Exact",
  near_exact: "Near-exact",
  edited: "Lightly edited copy",
  patchwriting: "Patchwriting",
};

/** Where the words are, in words. */
export function placeWords(p: { name: string; page_start: number | null; page_end: number | null; line_start: number; line_end: number }): string {
  const page = p.page_start == null ? "" : p.page_end != null && p.page_end !== p.page_start ? `, pages ${p.page_start}–${p.page_end}` : `, page ${p.page_start}`;
  const lines = p.line_end !== p.line_start ? `lines ${p.line_start}–${p.line_end}` : `line ${p.line_start}`;
  return `${p.name}${page}, ${lines}`;
}

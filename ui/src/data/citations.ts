// Citations client: the six-step check, reference lists, the verification report, the student's
// relevance decisions and paper exports. The core decides everything; this only asks.
import type { CitationCheck } from "../contracts/CitationCheck";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { ReferenceEntry } from "../contracts/ReferenceEntry";
import type { Relevance } from "../contracts/Relevance";
import type { StepStatus } from "../contracts/StepStatus";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport, ExportFormat } from "./transport.ts";

export const STYLES: { id: CitationStyle; label: string }[] = [
  { id: "apa7", label: "APA 7" },
  { id: "mla9", label: "MLA 9" },
  { id: "chicago17_author_date", label: "Chicago 17 (author-date)" },
  { id: "chicago17_notes", label: "Chicago 17 (notes)" },
  { id: "ieee", label: "IEEE" },
];

export const EXPORT_FORMATS: { id: ExportFormat; label: string }[] = [
  { id: "docx", label: "Word (.docx)" },
  { id: "pdf", label: "PDF" },
  { id: "html", label: "Web page" },
  { id: "md", label: "Markdown" },
  { id: "txt", label: "Plain text" },
];

/** The mark and the words for a step's state; the words go to screen readers and tooltips. */
export const STEP_MARK: Record<StepStatus, { mark: string; word: string; tone: string }> = {
  done: { mark: "✓", word: "Done", tone: "ok" },
  attention: { mark: "!", word: "Needs attention", tone: "warn" },
  problem: { mark: "!", word: "Problem to fix", tone: "danger" },
  waiting: { mark: "○", word: "Waiting", tone: "info" },
};

export interface CitationsApi {
  check(style: CitationStyle): Promise<CitationCheck>;
  references(style: CitationStyle, citedOnly?: boolean): Promise<ReferenceEntry[]>;
  report(style: CitationStyle, format: "markdown" | "html", title?: string): Promise<string>;
  /** The student's decision (step 5). A "does not support" decision needs a reason. */
  decide(projectId: string, claimId: string, evidenceId: string, relevance: Relevance, note?: string): Promise<unknown>;
  /** Desktop only: export a paper through the save dialog. */
  exportDocument?: ((documentId: string, format: ExportFormat) => Promise<void>) | undefined;
}

export function citationsFrom(t: CoreTransport): CitationsApi {
  return {
    check: (style) => t.query("citations.check", { style }),
    references: (style, citedOnly = false) => t.query("references.list", { style, cited_only: citedOnly }),
    report: async (style, format, title) => (await t.query("citations.report", title ? { style, format, title } : { style, format })).text,
    decide: (projectId, claim_id, evidence_id, relevance, note) =>
      t.execute(makeCommand("citation.relevance.decide", projectId, note ? { claim_id, evidence_id, relevance, note } : { claim_id, evidence_id, relevance })),
    exportDocument: t.exportDocumentDialog ? (id, f) => t.exportDocumentDialog!(id, f) : undefined,
  };
}

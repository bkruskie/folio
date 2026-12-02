// Citations client: the six-step check, reference lists, the verification report, the student's
// relevance decisions and paper exports. The core decides everything; this only asks.
import type { CitationCheck } from "../contracts/CitationCheck";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { ReferenceEntry } from "../contracts/ReferenceEntry";
import type { Relevance } from "../contracts/Relevance";
import type { StepStatus } from "../contracts/StepStatus";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport, ExportFormat, Subscription } from "./transport.ts";

/** What the desktop app says after a paper export: the file name chosen, or why it failed. */
export type ExportOutcome = { ok: true; file_name: string; bytes: number; format: string } | { ok: false; summary: string };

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
  { id: "instructor", label: "instructor report (PDF)" },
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
  /** The project's papers, so the student can say which one to export. */
  papers?: (() => Promise<DocumentSummary[]>) | undefined;
  /** Desktop only: the outcome of an export, once the file is written (or not). */
  onExported?: ((cb: (r: ExportOutcome) => void) => Subscription) | undefined;
  /** The style a paper is written in, and the style its assignment asks for (none if not said):
   *  the check opens in the paper's style and says when the two differ. */
  styles?: ((documentId: string | null) => Promise<{ paper: DocumentStyle | null; assignment: DocumentStyle | null }>) | undefined;
}

export function citationsFrom(t: CoreTransport): CitationsApi {
  return {
    check: (style) => t.query("citations.check", { style }),
    references: (style, citedOnly = false) => t.query("references.list", { style, cited_only: citedOnly }),
    report: async (style, format, title) => (await t.query("citations.report", title ? { style, format, title } : { style, format })).text,
    decide: (projectId, claim_id, evidence_id, relevance, note) =>
      t.execute(makeCommand("citation.relevance.decide", projectId, note ? { claim_id, evidence_id, relevance, note } : { claim_id, evidence_id, relevance })),
    exportDocument: t.exportDocumentDialog ? (id, f) => t.exportDocumentDialog!(id, f) : undefined,
    papers: () => t.query("documents.list"),
    onExported: t.onDocumentExported ? (cb) => t.onDocumentExported!(cb) : undefined,
    styles: async (documentId) => {
      const [paper, assignment] = await Promise.all([
        documentId ? t.query("document.get", { document_id: documentId }).then((d) => d.settings.style, () => null) : Promise.resolve(null),
        t.query("assignment.get").then((a) => a.details.citation_style, () => null),
      ]);
      return { paper, assignment };
    },
  };
}

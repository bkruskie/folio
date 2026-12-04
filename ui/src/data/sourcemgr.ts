// Source Manager, citation-style change preview and reading records (ADR-0067). Reads are core
// queries; every change is a recorded command the student makes (merging, checking details,
// naming highlight meanings, changing the style, linking a typed citation).
import type { HighlightColour } from "../contracts/HighlightColour";
import type { HighlightMeaning } from "../contracts/HighlightMeaning";
import type { MergedSource } from "../contracts/MergedSource";
import type { ReadingSummary } from "../contracts/ReadingSummary";
import type { ResearchTimeline } from "../contracts/ResearchTimeline";
import type { SourceExportFormat } from "../contracts/SourceExportFormat";
import type { SourceManagerView } from "../contracts/SourceManagerView";
import type { SourceView } from "../contracts/SourceView";
import type { StylePreview } from "../contracts/StylePreview";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export type ExportResult = { ok: true; file_name: string; bytes: number } | { ok: false; summary: string };
export interface StyleChangeRecord { from: DocumentStyle; to: DocumentStyle; changed: number; at: number }

export interface SourceMgrApi {
  manager(style?: CitationStyle): Promise<SourceManagerView>;
  /** The file's text before saving, and what the format cannot hold. */
  exportText(format: SourceExportFormat, style?: CitationStyle, ids?: string[]): Promise<{ text: string; extension: string; lost: { source_id: string; lost: string[] }[] }>;
  /** The system's save dialog (desktop). Absent in a browser. */
  exportDialog: ((format: SourceExportFormat, style?: CitationStyle, ids?: string[]) => Promise<void>) | null;
  onExported(cb: (r: ExportResult) => void): Subscription;
  merge(projectId: string, keep: SourceView, merge: SourceView, takeFields: string[], reason: string | null): Promise<MergedSource>;
  meanings(): Promise<HighlightMeaning[]>;
  setMeanings(projectId: string, meanings: { colour: HighlightColour; name: string }[]): Promise<HighlightMeaning[]>;
  reading(sourceId: string): Promise<ReadingSummary>;
  timeline(sourceId?: string): Promise<ResearchTimeline>;
  stylePreview(documentId: string, style: DocumentStyle): Promise<StylePreview>;
  styleChanges(documentId: string): Promise<StyleChangeRecord[]>;
  changeStyle(projectId: string, documentId: string, revision: number, style: DocumentStyle, changed: number): Promise<unknown>;
  linkTyped(projectId: string, documentId: string, revision: number, p: { segment_id: string; text: string; occurrence: number; source_id: string; locator: string | null }): Promise<{ revision: number; citation_id: string }>;
  /** Called when sources, highlights or papers may have changed. */
  watch(onChanged: () => void): Subscription;
}

const CHANGES = /^(source\.|evidence\.|research\.|document\.|citations\.|citation\.|claim\.)/;

export function sourceMgrFrom(t: CoreTransport): SourceMgrApi {
  const run = <T,>(type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  return {
    manager: (style) => t.query("sources.manager", style ? { style } : {}),
    exportText: (format, style, ids) => t.query("sources.export", { format, ...(style ? { style } : {}), ...(ids ? { ids } : {}) }),
    exportDialog: t.exportSourcesDialog ? (format, style, ids) => t.exportSourcesDialog!(format, style ?? null, ids ?? null) : null,
    onExported: (cb) => (t.onSourcesExported ? t.onSourcesExported(cb) : subscription(() => {})),
    merge: (p, keep, merge, take_fields, reason) =>
      run("source.merge", p, { keep: keep.id, keep_revision: Number(keep.revision), merge: merge.id, merge_revision: Number(merge.revision), take_fields, reason }),
    meanings: () => t.query("highlight.meanings"),
    setMeanings: (p, meanings) => run("highlight.meanings.set", p, { meanings }),
    reading: (source_id) => t.query("source.reading", { source_id }),
    timeline: (source_id) => t.query("research.timeline", source_id ? { source_id } : {}),
    stylePreview: (document_id, style) => t.query("citations.style_preview", { document_id, style }),
    styleChanges: (document_id) => t.query("document.style_changes", { document_id }),
    changeStyle: (p, doc, revision, style, changed) =>
      run("document.change_style", p, { style, changed }, { record_id: doc, expected_revision: revision }),
    linkTyped: (p, doc, revision, payload) =>
      run("document.link_typed_citation", p, payload, { record_id: doc, expected_revision: revision }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (CHANGES.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

// One instance for the window (set in main.tsx), like the reference panel's.
let current: SourceMgrApi | null = null;
export function setSourceMgr(api: SourceMgrApi | null): void { current = api; }
export function sourceMgrApi(): SourceMgrApi | null { return current; }

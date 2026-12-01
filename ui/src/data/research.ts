// Research client: the project's sources and evidence. The core's `research` module owns them;
// this only asks it. Every change is a command the core checks again (who may do it, whether
// the words are really in the source, whether the revision is current).
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { SourceFields } from "../contracts/SourceFields";
import type { SourceKind } from "../contracts/SourceKind";
import type { SourceView } from "../contracts/SourceView";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface ResearchApi {
  sources(): Promise<SourceView[]>;
  evidence(): Promise<EvidenceView[]>;
  createSource(projectId: string, kind: SourceKind, fields: SourceFields, assetId?: string): Promise<SourceView>;
  /** Save the passage `char_start..char_end` of a file's extracted text. The core cuts the words
   *  from the stored text itself, so what is saved is exactly what the source says. */
  capture(projectId: string, assetId: string, charStart: number, charEnd: number, kind: EvidenceKind, note?: string): Promise<EvidenceView>;
  observe(projectId: string, text: string): Promise<EvidenceView>;
  decide(projectId: string, e: EvidenceView, accept: boolean, reason?: string): Promise<EvidenceView>;
  /** The project's record recomputed from its hash chain. */
  verifyRecord(): Promise<{ events: number; fingerprint: string; broken_at: number | null }>;
  /** Called when sources or evidence may have changed (or events were missed). */
  watch(onChanged: () => void): Subscription;
}

export function researchFrom(t: CoreTransport): ResearchApi {
  const run = <T,>(type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  return {
    sources: () => t.query("sources.list"),
    evidence: () => t.query("evidence.list", {}),
    createSource: (p, kind, fields, assetId) =>
      run("source.create", p, assetId ? { kind, fields, asset_id: assetId } : { kind, fields }),
    capture: (p, asset_id, char_start, char_end, kind, note) =>
      run("evidence.capture", p, note ? { asset_id, char_start, char_end, kind, note } : { asset_id, char_start, char_end, kind }),
    observe: (p, text) => run("evidence.observe", p, { text }),
    decide: (p, e, accept, reason) =>
      run("evidence.decide", p, reason ? { accept, reason } : { accept }, { record_id: e.id, expected_revision: e.revision }),
    verifyRecord: () => t.query("record.verify"),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^(source|evidence|asset)\./.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** Where a passage sits, in words a student can check against the original. */
export function placeOf(e: { locator: { page: number | null; line_start: number; line_end: number } | null }): string {
  const l = e.locator;
  if (!l) return "Not found in the source";
  // Line numbers count lines of the whole extracted text, so on a paged source the page is
  // what a reader can find; lines are given only for sources without pages.
  if (l.page != null) return `Page ${l.page}`;
  return l.line_start === l.line_end ? `Line ${l.line_start}` : `Lines ${l.line_start}–${l.line_end}`;
}

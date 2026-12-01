// Documents client: the project's papers, their versions and each passage's history. The core's
// `documents` module owns them; this only asks it. A save states the revision it was based on,
// and the core refuses it if the paper changed since (nothing is overwritten silently).
import type { DocumentSettings } from "../contracts/DocumentSettings";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { DocumentVersionSummary } from "../contracts/DocumentVersionSummary";
import type { DocumentVersionView } from "../contracts/DocumentVersionView";
import type { DocumentView } from "../contracts/DocumentView";
import type { SegmentHistory } from "../contracts/SegmentHistory";
import type { SegmentOriginReport } from "../contracts/SegmentOriginReport";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface DocumentsApi {
  list(): Promise<DocumentSummary[]>;
  get(id: string): Promise<DocumentView>;
  versions(id: string): Promise<DocumentVersionSummary[]>;
  version(id: string, revision: number): Promise<DocumentVersionView>;
  history(id: string, segmentId: string): Promise<SegmentHistory>;
  create(projectId: string, name: string): Promise<DocumentView>;
  rename(projectId: string, d: DocumentSummary, name: string): Promise<DocumentView>;
  archive(projectId: string, d: DocumentSummary): Promise<DocumentView>;
  setSettings(projectId: string, d: DocumentSummary, settings: DocumentSettings): Promise<DocumentView>;
  /** Save the whole body, based on revision `d.revision`, with the origins the editor saw. */
  save(projectId: string, d: DocumentSummary, body: unknown, origins: SegmentOriginReport[]): Promise<DocumentView>;
  /** Bring back an earlier version as a new one; nothing is deleted. */
  restore(projectId: string, d: DocumentSummary, revision: number): Promise<DocumentView>;
  /** Called when documents may have changed (or events were missed). */
  watch(onChanged: () => void): Subscription;
}

export function documentsFrom(t: CoreTransport): DocumentsApi {
  const on = (d: DocumentSummary) => ({ record_id: d.id, expected_revision: d.revision });
  const run = (type: string, p: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, p, payload, target)) as Promise<DocumentView>;
  return {
    list: () => t.query("documents.list"),
    get: (document_id) => t.query("document.get", { document_id }),
    versions: (document_id) => t.query("document.versions", { document_id }),
    version: (document_id, revision) => t.query("document.version", { document_id, revision }),
    history: (document_id, segment_id) => t.query("segment.history", { document_id, segment_id }),
    create: (p, name) => run("document.create", p, { name }),
    rename: (p, d, name) => run("document.rename", p, { name }, on(d)),
    archive: (p, d) => run("document.archive", p, {}, on(d)),
    setSettings: (p, d, settings) => run("document.settings.set", p, { settings }, on(d)),
    save: (p, d, body, origins) => run("document.save", p, { body, origins }, on(d)),
    restore: (p, d, revision) => run("document.restore", p, { revision }, on(d)),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^document\./.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

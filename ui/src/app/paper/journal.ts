// The draft journal (ADR-0052): what the editor has that the last save does not, sent to the core
// a quarter of a second after typing (and every quarter second while typing goes on), so a crash
// or a power cut loses almost nothing. Only the top-level blocks that differ from the saved
// version are sent (ProseMirror keeps unchanged blocks as the same objects), so a long paper
// costs no more than a short one. Not a record: the core keeps it beside the project and offers
// it back on the next open.
import type { Node as PMNode } from "@tiptap/pm/model";
import type { DraftJournalWrite } from "../../contracts/DraftJournalWrite";
import type { SegmentOriginReport } from "../../contracts/SegmentOriginReport";

export const JOURNAL_EVERY_MS = 250;

interface Base { revision: number; byId: Map<string, PMNode>; order: string[] }

function baseOf(revision: number, doc: PMNode, savedIds?: Set<string>): Base {
  const byId = new Map<string, PMNode>();
  const order: string[] = [];
  doc.forEach((n) => {
    const id = n.attrs.segmentId as string | undefined;
    if (!id) return;
    order.push(id);
    // A block the core does not have under this id (minted when the editor opened) is never
    // taken as unchanged.
    if (!savedIds || savedIds.has(id)) byId.set(id, n);
  });
  return { revision, byId, order };
}

/** The write for `doc` against `base`: changed blocks, and the order only when it changed. */
export function journalWrite(documentId: string, base: Base, doc: PMNode, seq: number, origins: SegmentOriginReport[]): DraftJournalWrite {
  const order: string[] = [];
  const blocks: unknown[] = [];
  doc.forEach((n) => {
    const id = n.attrs.segmentId as string | undefined;
    if (!id) return;
    order.push(id);
    if (base.byId.get(id) !== n) blocks.push(n.toJSON());
  });
  const same = order.length === base.order.length && order.every((id, i) => id === base.order[i]);
  return { document_id: documentId, base_revision: base.revision, seq, order: same ? null : order, blocks, origins };
}

export class DraftJournal {
  private base: Base;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private inFlight: Promise<void> | null = null;
  private again = false;
  private seq = Date.now() * 1000;
  /** The last seq sent; a save made after it has everything it held. */
  sent = 0;
  enabled = false;

  private readonly documentId: string;
  private readonly send: (w: DraftJournalWrite) => Promise<unknown>;
  private readonly clear: (throughSeq: number) => Promise<unknown>;
  private readonly current: () => { doc: PMNode; origins: SegmentOriginReport[] } | null;

  constructor(
    documentId: string,
    revision: number,
    doc: PMNode,
    savedIds: Set<string>,
    send: (w: DraftJournalWrite) => Promise<unknown>,
    clear: (throughSeq: number) => Promise<unknown>,
    current: () => { doc: PMNode; origins: SegmentOriginReport[] } | null,
  ) {
    this.documentId = documentId;
    this.send = send;
    this.clear = clear;
    this.current = current;
    this.base = baseOf(revision, doc, savedIds);
  }

  /** The paper changed: journal it within a quarter second. */
  changed() {
    if (!this.enabled || this.timer) return;
    this.timer = setTimeout(() => { this.timer = null; void this.write(); }, JOURNAL_EVERY_MS);
  }

  async write() {
    if (this.inFlight) { this.again = true; return; }
    const cur = this.current();
    if (!cur) return;
    this.seq += 1;
    const w = journalWrite(this.documentId, this.base, cur.doc, this.seq, cur.origins);
    this.inFlight = this.send(w).then(() => { this.sent = Math.max(this.sent, w.seq); }, () => {}).finally(() => { this.inFlight = null; });
    await this.inFlight;
    if (this.again) { this.again = false; this.changed(); }
  }

  /** The core saved `doc` as `revision`; `throughSeq` was the last write before that snapshot. */
  saved(revision: number, doc: PMNode, throughSeq: number, nothingPending: boolean) {
    this.base = baseOf(revision, doc);
    if (nothingPending && this.enabled) void this.clear(throughSeq).catch(() => {});
  }

  dispose() { if (this.timer) clearTimeout(this.timer); }
}

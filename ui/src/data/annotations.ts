// Source viewer client: highlights and notes in a source. The core cuts a highlight's words from
// the stored text by position (like evidence), keeps everything (removing only hides it, with an
// event), and turns a highlight into evidence only when the student asks, at the same place.
import { t } from "../i18n/index.ts";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { HighlightColour } from "../contracts/HighlightColour";
import type { HighlightView } from "../contracts/HighlightView";
import type { SourceAnnotations } from "../contracts/SourceAnnotations";
import type { SourceNoteView } from "../contracts/SourceNoteView";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface AnnotationsApi {
  list(assetId: string): Promise<SourceAnnotations>;
  add(projectId: string, assetId: string, charStart: number, charEnd: number, colour: HighlightColour): Promise<HighlightView>;
  recolour(projectId: string, h: HighlightView, colour: HighlightColour): Promise<HighlightView>;
  remove(projectId: string, h: HighlightView): Promise<HighlightView>;
  /** Save the highlighted passage as evidence, at exactly the same place (one step). */
  toEvidence(projectId: string, h: HighlightView, kind: EvidenceKind): Promise<{ highlight: HighlightView; evidence: EvidenceView }>;
  addNote(projectId: string, assetId: string, on: { highlightId?: string; page?: number }, text: string): Promise<SourceNoteView>;
  removeNote(projectId: string, n: SourceNoteView): Promise<SourceNoteView>;
  /** Reword a note (rare): the earlier wording is kept in the note's history. */
  editNote(projectId: string, n: SourceNoteView, text: string): Promise<SourceNoteView>;
  /** Called when highlights or notes may have changed. */
  watch(onChanged: () => void): Subscription;
}

/** The highlight colours, by role; each is drawn with its own token (`--fo-mark-<role>`). */
export const COLOURS: { colour: HighlightColour; label: string }[] = [
  { colour: "gold", get label() { return t("viewer.gold"); } },
  { colour: "sage", get label() { return t("viewer.sage"); } },
  { colour: "sky", get label() { return t("viewer.sky"); } },
  { colour: "rose", get label() { return t("viewer.rose"); } },
  { colour: "lilac", get label() { return t("viewer.lilac"); } },
];

const EVENT = /^research\.(highlight|note)_/;

export function annotationsFrom(t: CoreTransport): AnnotationsApi {
  const run = <T,>(type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  const on = (r: { id: string; revision: number }) => ({ record_id: r.id, expected_revision: Number(r.revision) });
  return {
    list: (asset_id) => t.query("annotations.list", { asset_id }),
    add: (p, asset_id, char_start, char_end, colour) => run("highlight.add", p, { asset_id, char_start, char_end, colour }),
    recolour: (p, h, colour) => run("highlight.recolour", p, { colour }, on(h)),
    remove: (p, h) => run("highlight.remove", p, {}, on(h)),
    toEvidence: (p, h, kind) => run("highlight.make_evidence", p, { kind }, on(h)),
    addNote: (p, asset_id, where, text) =>
      run("source_note.add", p, where.highlightId ? { asset_id, highlight_id: where.highlightId, text }
        : where.page != null ? { asset_id, page: where.page, text } : { asset_id, text }),
    removeNote: (p, n) => run("source_note.remove", p, {}, on(n)),
    editNote: (p, n, text) => run("source_note.edit", p, { text }, on(n)),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (EVENT.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** One run of a passage's text: plain, or inside the highlight drawn on top there. */
export interface Piece { text: string; highlight: HighlightView | null }

/** Split a passage (starting at character `start` of the source text) into runs by the
 *  highlights over it. Positions count characters (code points), as the core does. Where
 *  highlights overlap, the latest one is drawn. Removed highlights are not drawn. */
export function piecesOf(text: string, start: number, highlights: HighlightView[]): Piece[] {
  const chars = Array.from(text);
  const end = start + chars.length;
  const over = highlights.filter((h) => !h.removed && h.char_start < end && h.char_end > start);
  if (over.length === 0) return [{ text, highlight: null }];
  const cuts = new Set<number>([0, chars.length]);
  for (const h of over) {
    cuts.add(Math.max(0, h.char_start - start));
    cuts.add(Math.min(chars.length, h.char_end - start));
  }
  const points = [...cuts].sort((a, b) => a - b);
  const out: Piece[] = [];
  for (let i = 0; i + 1 < points.length; i++) {
    const [a, b] = [points[i]!, points[i + 1]!];
    if (b <= a) continue;
    let top: HighlightView | null = null;
    for (const h of over) {
      if (h.char_start - start <= a && h.char_end - start >= b && (!top || h.created_at >= top.created_at)) top = h;
    }
    const piece = chars.slice(a, b).join("");
    const last = out[out.length - 1];
    if (last && last.highlight === top) last.text += piece;
    else out.push({ text: piece, highlight: top });
  }
  return out;
}

/** Pages viewed, coarsely: a page counts once it has been in view for `dwellMs` without a break,
 *  and only once per opening. Pure, so it can be tested without timers or layout. */
export class PageDwell {
  private since = new Map<number, number>();
  private recorded = new Set<number>();
  private readonly dwellMs: number;
  constructor(dwellMs = 2_000) { this.dwellMs = dwellMs; }
  /** A page came into view (`visible`) or left it, at `now`. */
  seen(page: number, visible: boolean, now: number): void {
    if (visible) { if (!this.since.has(page)) this.since.set(page, now); }
    else this.since.delete(page);
  }
  /** Pages in view long enough and not yet recorded; they are marked recorded. */
  due(now: number): number[] {
    const out: number[] = [];
    for (const [page, at] of this.since) {
      if (!this.recorded.has(page) && now - at >= this.dwellMs) { this.recorded.add(page); out.push(page); }
    }
    return out.sort((a, b) => a - b);
  }
}

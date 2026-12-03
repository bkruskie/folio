// Requests between parts of the window that do not hold each other: open Learning at a record,
// mark a term as a concept, or open the assistant with a question to discuss. Each request is
// kept until a listener takes it, because the panel that answers may only now be opening.
import type { AssistMode } from "../../contracts/AssistMode";
import type { CiteEntry } from "../../contracts/CiteEntry";
import type { ConceptOrigin } from "../../contracts/ConceptOrigin";

function channel<T>() {
  let pending: T | null = null;
  const listeners = new Set<(r: T) => void>();
  return {
    request(r: T) { pending = r; for (const l of listeners) l(r); },
    take(): T | null { const r = pending; pending = null; return r; },
    on(cb: (r: T) => void): () => void { listeners.add(cb); return () => { listeners.delete(cb); }; },
  };
}

/** Open Insights at Learning or the learning review, optionally at one record. */
export interface LearningTarget { tab: "learning" | "review"; focusId?: string }
export const learningRequests = channel<LearningTarget>();

/** Mark a term as a concept: where it was selected, and a Reference entry when it came from there. */
export interface ConceptRequest { term: string; origin?: ConceptOrigin | null; where?: string; reference?: CiteEntry | null }
export const conceptRequests = channel<ConceptRequest>();

/** Ask the assistant: a mode and a question, typed in its box for the student to send. */
export interface AskRequest { mode: AssistMode; question: string }
export const askRequests = channel<AskRequest>();

/** The last text the student selected in a source page or the paper, with where it was. */
export interface Picked { term: string; origin: ConceptOrigin | null; where: string }
let picked: Picked | null = null;
export const lastPicked = (): Picked | null => picked;
export const forgetPicked = () => { picked = null; };

/** Read the current selection: in a source page (`.fo-page[data-asset-id]`, characters counted
 *  from each passage's `data-start`) or in the paper (`[data-segment-id]`). Anything else is
 *  ignored, so choosing a command later still knows what was selected. */
export function notePick(doc: Document = document, documentId: string | null = null): void {
  const sel = doc.getSelection();
  if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
  const r = sel.getRangeAt(0);
  const words = r.toString().replace(/\s+/g, " ").trim();
  if (!words || Array.from(words).length > 200) return;
  const el = (n: Node | null) => (n instanceof Element ? n : n?.parentElement) ?? null;
  const a = el(r.startContainer), b = el(r.endContainer);
  const page = a?.closest<HTMLElement>(".fo-page[data-asset-id]");
  if (page) {
    const para = a?.closest<HTMLElement>("[data-start]");
    if (!para || para !== b?.closest("[data-start]")) { picked = { term: words, origin: null, where: "a source" }; return; }
    const upTo = (node: Node, offset: number) => {
      const pre = doc.createRange();
      pre.selectNodeContents(para);
      pre.setEnd(node, offset);
      return Array.from(pre.toString()).length;
    };
    const base = Number(para.dataset.start);
    const start = base + upTo(r.startContainer, r.startOffset);
    const end = base + upTo(r.endContainer, r.endOffset);
    picked = { term: words, where: "a source", origin: end > start ? { type: "source", asset_id: page.dataset.assetId!, char_start: start, char_end: end, page: null } : null };
    return;
  }
  // An answer of the assistant (ADR-0062): the core checks the term is in that recorded answer.
  const answer = a?.closest<HTMLElement>("[data-ai-message][data-ai-session]");
  if (answer) {
    const same = answer === b?.closest("[data-ai-message]");
    picked = { term: words, where: "an answer of the assistant",
      origin: same ? { type: "assistant", session_id: answer.dataset.aiSession!, message_id: answer.dataset.aiMessage! } : null };
    return;
  }
  const seg = a?.closest<HTMLElement>("[data-segment-id]");
  if (seg && a?.closest(".fo-editor")) {
    const same = seg === b?.closest("[data-segment-id]");
    picked = { term: words, where: "your paper", origin: same && documentId ? { type: "paper", document_id: documentId, segment_id: seg.dataset.segmentId! } : null };
  }
}

// The project's concepts, shared by the parts of the window that show them where they are not
// the Learning panel: the source viewer (a mark where a concept was first met), the paper's
// optional concept layer, and the assistant (which concepts an answer names). One loader
// (`ConceptLayer`) keeps it current from the core; the others only read it, or mark a term in
// one step through it. Nothing here decides anything: every change is a command to the core.
import { useSyncExternalStore } from "react";
import type { ConceptOrigin } from "../../contracts/ConceptOrigin";
import type { ConceptView } from "../../contracts/ConceptView";
import type { LearningApi } from "../../data/learning.ts";
import { announce } from "../../components/guide.tsx";
import { failureText } from "../../data/transport.ts";
import { lastPicked, learningRequests } from "./bus.ts";

interface Store {
  api: LearningApi | null;
  projectId: string | null;
  concepts: ConceptView[];
  /** The paper's concept layer is on (a view setting of this window only). */
  layer: boolean;
  /** The last thing marked or refused, shown briefly (and read by screen readers). */
  notice: { text: string; id: string | null; n: number } | null;
}

let store: Store = { api: null, projectId: null, concepts: [], layer: false, notice: null };
let noticeTimer: ReturnType<typeof setTimeout> | null = null;
function tell(text: string, id: string | null = null): void {
  announce(text);
  store = { ...store, notice: { text, id, n: (store.notice?.n ?? 0) + 1 } };
  emit();
  // Shown for a while, then gone (it was read out already; the concept stays in Learning).
  if (noticeTimer) clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => { noticeTimer = null; clearConceptNotice(); }, 9_000);
}
export function clearConceptNotice(): void { store = { ...store, notice: null }; emit(); }
const listeners = new Set<() => void>();
const emit = () => { for (const l of listeners) l(); };
const subscribe = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

export function setConceptStore(api: LearningApi | null, projectId: string | null): void {
  store = { ...store, api, projectId, concepts: api && projectId === store.projectId ? store.concepts : [] };
  emit();
}
export function setConcepts(concepts: ConceptView[]): void { store = { ...store, concepts }; emit(); }
export function conceptStore(): Store { return store; }

const KEY = "folio.conceptLayer";
try { store.layer = globalThis.localStorage?.getItem(KEY) === "on"; } catch { /* private mode */ }
export function setConceptLayer(on: boolean): void {
  store = { ...store, layer: on };
  try { globalThis.localStorage?.setItem(KEY, on ? "on" : "off"); } catch { /* private mode */ }
  emit();
}

export function useConceptStore(): Store {
  return useSyncExternalStore(subscribe, () => store, () => store);
}

/** Where a concept was met, as one line for a tooltip or a list. */
export function originLine(c: ConceptView): string {
  if (!c.origin_words) return "Where you met it is not recorded.";
  const how = c.origin_basis === "observed" ? "checked by Folio" : "you said so";
  return `Met in ${c.origin_words} (${how}).`;
}

/** Open a concept in Project insights › Learning. */
export function openConcept(id: string): void {
  learningRequests.request({ tab: "learning", focusId: id });
  openInsights?.();
}
let openInsights: (() => void) | null = null;
export function setOpenInsights(f: (() => void) | null): void { openInsights = f; }

/**
 * Mark a term as a concept in one step: the words and where they are (a source passage, a
 * passage of the paper or an answer of the assistant, as selected). The definition is written
 * later, in the student's own words; the core keeps the place as first marked.
 */
export async function markConcept(term: string, origin: ConceptOrigin | null): Promise<string | null> {
  const { api, projectId, concepts } = store;
  const words = term.replace(/\s+/g, " ").trim();
  if (!api || !projectId) return null;
  if (!words) { tell("Select a term first, then mark it as a concept."); return null; }
  const known = concepts.find((c) => c.term.toLocaleLowerCase() === words.toLocaleLowerCase());
  if (known) { tell(`“${known.term}” is already one of your concepts.`, known.id); return known.id; }
  try {
    const r = await api.addConcept(projectId, { term: words, definition: "", origin });
    tell(`Marked “${words}” as a concept${origin ? ", with where you met it" : ""}. Write what it means in your own words when you are ready.`, r.id);
    return r.id;
  } catch (e) { tell(failureText(e)); return null; }
}

/** Mark the last selection (source, paper or assistant answer) in one step. */
export function markPickedNow(): Promise<string | null> {
  const p = lastPicked();
  if (!p) { tell("Select a term in a source, your paper or an answer first, then mark it as a concept."); return Promise.resolve(null); }
  return markConcept(p.term, p.origin);
}

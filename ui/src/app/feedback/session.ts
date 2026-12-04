// The instructor's feedback on the submission under review (ADR-0070), shared by the margin, the
// highlight bar and the Feedback panel: who the instructor is, their highlight meanings, and the
// submission's feedback as the core has it. Reloaded after every change; nothing is kept here
// that the core does not have.
import { useSyncExternalStore } from "react";
import type { FeedbackApi, FeedbackCurrent, Meaning, Submission } from "../../data/feedback.ts";

export interface FeedbackState { current: FeedbackCurrent | null; meanings: Meaning[]; meaningsRevision: number }

let state: FeedbackState = { current: null, meanings: [], meaningsRevision: 0 };
const listeners = new Set<() => void>();
const emit = () => { for (const l of listeners) l(); };

export function feedbackState(): FeedbackState { return state; }
export function subscribeFeedback(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; }
export const useFeedbackState = (): FeedbackState => useSyncExternalStore(subscribeFeedback, feedbackState, feedbackState);

/** Read the instructor's feedback and meanings again. */
export async function reloadFeedback(api: FeedbackApi): Promise<FeedbackState> {
  const [current, m] = await Promise.all([api.current(), api.meanings()]);
  state = { current, meanings: m.meanings, meaningsRevision: m.revision };
  emit();
  return state;
}

/** Forget it (the review ended). */
export function clearFeedback(): void {
  state = { current: null, meanings: [], meaningsRevision: 0 };
  emit();
}

/** The submission's feedback, made the first time the instructor gives some. */
export async function ensureSubmission(api: FeedbackApi): Promise<Submission> {
  const have = state.current?.submission;
  if (have) return have;
  const made = await api.open();
  await reloadFeedback(api);
  return made;
}

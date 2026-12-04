// Instructor feedback in the paper's margin (ADR-0069): the paper's own comments API, wrapped so
// that in review mode the margin shows the student's comments (read-only) and the instructor's
// feedback (their own comments and highlights, editable by them), and a new comment goes to the
// instructor's store — never to the student's project.
import type { DocumentsApi } from "../../data/documents.ts";
import type { FeedbackApi, FeedbackItem, Meaning } from "../../data/feedback.ts";
import type { CommentView } from "../../data/review.ts";
import { t } from "../../i18n/index.ts";
import type { MessageId } from "../../i18n/en.ts";
import { ensureSubmission, feedbackState, reloadFeedback } from "./session.ts";

const DEFAULTS: Record<string, string> = { strong: "Strong", unclear: "Unclear", needs_source: "Needs a source", check_this: "Check this" };

/** A meaning's name in the interface language (the four defaults are translated until renamed). */
export function meaningLabel(m: Pick<Meaning, "id" | "label">): string {
  return DEFAULTS[m.id] === m.label ? t(`feedback.meaning.${m.id}` as MessageId) : m.label;
}

/** An item of the instructor's feedback as a margin comment. */
export function asComment(i: FeedbackItem, meanings: Meaning[], me: { person_id: string; name: string } | null): CommentView {
  const m = i.kind === "highlight" ? meanings.find((x) => x.id === i.meaning) : undefined;
  const text = i.kind === "highlight" ? (m ? meaningLabel(m) : (i.meaning ?? "")) + (i.text ? ` — ${i.text}` : "") : i.text;
  return {
    id: i.id, document_id: i.document_id ?? "", segment_id: i.segment_id ?? "", start: i.start ?? 0, end: i.end ?? 0,
    quote: i.quote, anchored_revision: 0, text, author: "student", ai_session_id: null, status: "open",
    revision: i.revision, created_at: i.created_at, updated_at: i.updated_at, replies: [],
    anchor: { state: "exact", segment_id: i.segment_id, start: i.start, end: i.end, note: null },
    person_id: me?.person_id ?? null, author_name: me?.name || null, mine: true,
    kind: i.kind === "highlight" ? (m?.tone ?? null) : i.comment_kind, source: "instructor_feedback",
    mentions: [], withdrawn_at: null, original_text: text, edits: [],
  };
}

const refuse = (): Promise<never> => Promise.reject({ code: "validation.payload", summary: t("feedback.readOnlyComment"), retryable: false, correlation_id: "", field_errors: [] });

/** The documents API for a paper under review with the instructor giving feedback. */
export function annotatingApi(base: DocumentsApi, fb: FeedbackApi): DocumentsApi {
  const items = (): FeedbackItem[] => {
    const s = feedbackState().current?.submission;
    return s ? [...s.comments, ...s.highlights] : [];
  };
  const me = () => feedbackState().current?.instructor ?? null;
  const find = (id: string) => items().find((i) => i.id === id);
  return {
    ...base,
    comments: async (documentId) => {
      const own = items().filter((i) => i.document_id === documentId).map((i) => asComment(i, feedbackState().meanings, me()));
      return [...(await base.comments(documentId)), ...own];
    },
    addComment: async (_p, d, segmentId, start, end, text, more) => {
      const sub = await ensureSubmission(fb);
      const made = await fb.addComment(sub.id, d.id, segmentId, start, end, text, more?.kind ?? null);
      await reloadFeedback(fb);
      return asComment(made, feedbackState().meanings, me());
    },
    editComment: async (_p, c, text) => {
      const i = find(c.id);
      if (!i) return refuse();
      const done = await fb.editItem(i, { text });
      await reloadFeedback(fb);
      return asComment(done, feedbackState().meanings, me());
    },
    withdrawComment: async (_p, c) => {
      const i = find(c.id);
      if (!i) return refuse();
      await fb.removeItem(i);
      await reloadFeedback(fb);
      return { ...c, withdrawn_at: Date.now() };
    },
    reply: () => refuse(),
    setCommentState: () => refuse(),
    members: async () => [],
    me: async () => me()?.person_id ?? null,
    onCommentsChanged: (cb) => fb.onChanged(cb),
  };
}

// How the instructor feedback layer (ADR-0070) joins the window: in review mode the paper's
// comments go to the instructor's store and citations can be spot-checked; the side panel shows the
// instructor's Feedback panel in review and the student's received feedback otherwise; two
// commands (Feedback, Open feedback…) for the ribbon and the palette.
import { useEffect, useMemo } from "react";
import { FolderOpen, MessageSquareQuote } from "lucide-react";
import type { CitationStyle } from "../../contracts/CitationStyle";
import type { CitationsApi } from "../../data/citations.ts";
import { notifyCommentsChanged, type DocumentsApi } from "../../data/documents.ts";
import { feedbackApi } from "../../data/feedback.ts";
import type { ResearchApi } from "../../data/research.ts";
import { t } from "../../i18n/index.ts";
import type { Command } from "../commands.ts";
import type { PaperReview } from "../paper/Paper.tsx";
import { FeedbackPanel } from "./FeedbackPanel.tsx";
import { FeedbackReceived } from "./FeedbackReceived.tsx";
import { annotatingApi } from "./paperFeedback.ts";
import { clearFeedback, ensureSubmission, reloadFeedback, useFeedbackState } from "./session.ts";

export function useFeedbackWiring({ review, projectId, documents, research, citations, style, showPanel, onProblem }: {
  review: boolean; projectId: string | null;
  documents: DocumentsApi | null | undefined; research: ResearchApi | null | undefined; citations: CitationsApi | null | undefined;
  style: CitationStyle | undefined; showPanel: () => void; onProblem: (e: unknown) => void;
}): { paperApi: DocumentsApi | null; paperReview: PaperReview | undefined; commands: Command[] } {
  const fb = feedbackApi();
  const st = useFeedbackState();
  const annotate = review && !!fb && !!projectId;
  useEffect(() => {
    if (!annotate || !fb) { clearFeedback(); return; }
    void reloadFeedback(fb).catch(() => {});
  }, [annotate, fb, projectId]);
  const paperApi = useMemo(() => (annotate && fb && documents ? annotatingApi(documents, fb) : documents ?? null), [annotate, fb, documents]);
  const highlight = useMemo(() => (fb ? async (documentId: string, sel: { segmentId: string; start: number; end: number }, meaning: string) => {
    const sub = await ensureSubmission(fb);
    await fb.addHighlight(sub.id, documentId, sel.segmentId, sel.start, sel.end, meaning);
    await reloadFeedback(fb);
  } : null), [fb]);
  const spotCheck = useMemo(() => (citations && research ? {
    units: async () => (await citations.check(style ?? "apa7")).units,
    sources: () => research.sources(),
    ...(documents ? { picture: (evidenceId: string, assetId: string) => documents.imageUrl({ evidenceId, assetId }) } : {}),
  } : undefined), [citations, research, documents, style]);
  const paperReview = useMemo<PaperReview | undefined>(() => (review ? {
    feedback: annotate && highlight ? { meanings: st.meanings, highlight } : undefined,
    spotCheck,
  } : undefined), [review, annotate, highlight, st.meanings, spotCheck]);
  const needProject = projectId ? undefined : t("feedback.cmd.needProject");
  const commands: Command[] = [
    { id: "feedback", group: t("feedback.cmd.group"), label: review ? t("feedback.cmd.give") : t("feedback.cmd.received"), icon: MessageSquareQuote,
      keywords: t("feedback.cmd.keywords"), unavailable: needProject ?? (fb ? undefined : t("feedback.cmd.needsCore")), run: showPanel },
    { id: "feedback-open", group: t("feedback.cmd.group"), label: t("feedback.cmd.open"), icon: FolderOpen, keywords: t("feedback.cmd.keywords"),
      unavailable: needProject ?? (review ? t("feedback.cmd.notInReview") : fb?.canUseFiles ? undefined : t("feedback.cmd.needsCore")),
      run: () => { showPanel(); fb?.openFile().catch(onProblem); } },
  ];
  return { paperApi, paperReview, commands };
}

/** The side panel's Feedback tab. */
export function FeedbackSide({ review, onProblem, onNotice }: { review: boolean; onProblem: (e: unknown) => void; onNotice: (s: string) => void }) {
  const fb = feedbackApi();
  if (!fb) return null;
  return review
    ? <FeedbackPanel api={fb} onProblem={onProblem} onNotice={onNotice} />
    : <FeedbackReceived api={fb} onChanged={notifyCommentsChanged} onProblem={onProblem} />;
}

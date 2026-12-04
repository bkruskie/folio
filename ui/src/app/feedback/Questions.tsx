// Questions for the student (ADR-0069): suggestions Folio draws from the submission's record —
// always labelled suggestions, each with what the record shows — that the instructor keeps (as
// they are or edited) or discards, and questions of the instructor's own.
import { useEffect, useState } from "react";
import { Check, CircleHelp, Pencil, Plus, RotateCcw, Trash2, X } from "lucide-react";
import type { FeedbackApi, FeedbackItem, Submission, Suggestion } from "../../data/feedback.ts";
import { formatDate, useT } from "../../i18n/index.ts";
import { EmptyState } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { ensureSubmission, reloadFeedback } from "./session.ts";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;

/** A suggestion's question and basis in the interface language. */
export function suggestionText(s: Suggestion, t: ReturnType<typeof useT>): { question: string; basis: string } {
  const p = s.params;
  switch (s.kind) {
    case "late_conclusion":
      return { question: t("feedback.q.late"), basis: t("feedback.q.lateBasis", { chars: Number(p.chars ?? 0), date: formatDate(Number(p.at ?? 0)) }) };
    case "ai_little_change":
      return { question: t("feedback.q.ai", { passage: p.passage ?? "" }), basis: t("feedback.q.aiBasis", { kept: Number(p.kept ?? 0), words: Number(p.words ?? 0) }) };
    case "cited_not_opened":
      return { question: t("feedback.q.unread", { source: p.source ?? "" }), basis: t("feedback.q.unreadBasis") };
    case "evidence_withdrawn":
      return { question: t("feedback.q.withdrawn", { evidence: p.evidence ?? "" }), basis: t("feedback.q.withdrawnBasis", { source: p.source ?? "" }) };
    default:
      return { question: s.text, basis: s.basis };
  }
}

export function Questions({ api, sub, onProblem }: { api: FeedbackApi; sub: Submission | null; onProblem: (e: unknown) => void }) {
  const t = useT();
  const [list, setList] = useState<Suggestion[] | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [own, setOwn] = useState("");
  const [showDiscarded, setShowDiscarded] = useState(false);
  useEffect(() => { api.suggestions().then(setList, () => setList([])); }, [api]);
  const kept = new Set((sub?.questions ?? []).map((q) => q.question_key).filter(Boolean));
  const discarded = new Set(sub?.discarded ?? []);
  const open = (list ?? []).filter((s) => !kept.has(s.key) && !discarded.has(s.key));
  const gone = (list ?? []).filter((s) => discarded.has(s.key) && !kept.has(s.key));
  const act = async (f: (subId: string) => Promise<unknown>) => {
    try { const s = sub ?? await ensureSubmission(api); await f(s.id); await reloadFeedback(api); } catch (e) { onProblem(e); }
  };
  const keep = (s: Suggestion, text: string) => act((id) => api.keepQuestion(id, text, s.key)).then(() => setEditing(null));
  const editKept = (q: FeedbackItem, text: string) => act(() => api.editItem(q, { text })).then(() => setEditing(null));
  return (
    <div className="fo-fbq">
      <div className="fo-fb-row">
        <h3 className="fo-fb-h fo-fb-grow">{t("feedback.q.suggested")}</h3>
        <InfoTip title={t("feedback.q.name")} text={t("feedback.q.info")} anchor="feedback-questions" />
      </div>
      {list && !open.length ? <p className="fo-muted">{t("feedback.q.noneLeft")}</p> : null}
      <ul className="fo-fbq-list">
        {open.map((s) => {
          const { question, basis } = suggestionText(s, t);
          return (
            <li key={s.key} className="fo-fbq-item">
              <span className="fo-tag fo-fbq-badge"><CircleHelp {...I} />{t("feedback.q.suggestion")}</span>
              {editing === s.key ? (
                <form onSubmit={(e) => { e.preventDefault(); if (draft.trim()) void keep(s, draft.trim()); }}>
                  <textarea aria-label={t("feedback.q.editLabel")} rows={3} maxLength={4000} value={draft} autoFocus onChange={(e) => setDraft(e.target.value)} />
                  <div className="fo-fb-row">
                    <button type="submit" className="fo-primary" disabled={!draft.trim()}><Check {...I} />{t("feedback.q.keepEdited")}</button>
                    <button type="button" className="fo-quiet" onClick={() => setEditing(null)}>{t("feedback.cancel")}</button>
                  </div>
                </form>
              ) : <p className="fo-fbq-text">{question}</p>}
              <p className="fo-muted fo-fbq-basis">{basis}</p>
              {editing === s.key ? null : (
                <div className="fo-fb-row">
                  <button type="button" className="fo-secondary" onClick={() => void keep(s, question)}><Check {...I} />{t("feedback.q.keep")}</button>
                  <button type="button" className="fo-secondary" onClick={() => { setEditing(s.key); setDraft(question); }}><Pencil {...I} />{t("feedback.q.edit")}</button>
                  <button type="button" className="fo-secondary" onClick={() => void act((id) => api.discardQuestion(id, s.key))}><X {...I} />{t("feedback.q.discard")}</button>
                </div>
              )}
            </li>
          );
        })}
      </ul>
      {gone.length ? (
        <button type="button" className="fo-quiet" aria-expanded={showDiscarded} onClick={() => setShowDiscarded((v) => !v)}>{t("feedback.q.discarded", { count: gone.length })}</button>
      ) : null}
      {showDiscarded ? (
        <ul className="fo-fbq-list">
          {gone.map((s) => (
            <li key={s.key} className="fo-fbq-item fo-fbq-gone">
              <p className="fo-fbq-text">{suggestionText(s, t).question}</p>
              <button type="button" className="fo-secondary" onClick={() => void keep(s, suggestionText(s, t).question)}><RotateCcw {...I} />{t("feedback.q.restore")}</button>
            </li>
          ))}
        </ul>
      ) : null}
      <h3 className="fo-fb-h">{t("feedback.q.chosen", { count: sub?.questions.length ?? 0 })}</h3>
      {!sub?.questions.length ? (
        <EmptyState icon={CircleHelp} title={t("feedback.q.noneChosen")} />
      ) : (
        <ol className="fo-fbq-list">
          {sub.questions.map((q) => (
            <li key={q.id} className="fo-fbq-item">
              {editing === q.id ? (
                <form onSubmit={(e) => { e.preventDefault(); if (draft.trim()) void editKept(q, draft.trim()); }}>
                  <textarea aria-label={t("feedback.q.editLabel")} rows={3} maxLength={4000} value={draft} autoFocus onChange={(e) => setDraft(e.target.value)} />
                  <div className="fo-fb-row">
                    <button type="submit" className="fo-primary" disabled={!draft.trim()}><Check {...I} />{t("feedback.save")}</button>
                    <button type="button" className="fo-quiet" onClick={() => setEditing(null)}>{t("feedback.cancel")}</button>
                  </div>
                </form>
              ) : <p className="fo-fbq-text">{q.text}</p>}
              {editing === q.id ? null : (
                <div className="fo-fb-row">
                  <button type="button" className="fo-iconbtn" aria-label={t("feedback.q.edit")} data-tip={t("feedback.q.edit")} onClick={() => { setEditing(q.id); setDraft(q.text); }}><Pencil {...I} /></button>
                  <button type="button" className="fo-iconbtn" aria-label={t("feedback.q.remove")} data-tip={t("feedback.q.remove")} onClick={() => void act(() => api.removeItem(q))}><Trash2 {...I} /></button>
                </div>
              )}
            </li>
          ))}
        </ol>
      )}
      <form className="fo-fbq-own" onSubmit={(e) => { e.preventDefault(); const text = own.trim(); if (!text) return; void act((id) => api.keepQuestion(id, text, null)).then(() => setOwn("")); }}>
        <label>{t("feedback.q.ownLabel")}<textarea rows={2} maxLength={4000} value={own} onChange={(e) => setOwn(e.target.value)} /></label>
        <button type="submit" className="fo-secondary" disabled={!own.trim()}><Plus {...I} />{t("feedback.q.add")}</button>
      </form>
    </div>
  );
}

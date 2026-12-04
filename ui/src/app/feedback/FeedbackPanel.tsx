// The instructor's Feedback panel in review mode (ADR-0070): comments and highlights (with the
// instructor's meanings), the rubric, questions for the student, and sending — a signed
// `.folio-feedback` file for the student and a feedback PDF for the grade book. Everything here is
// kept in the instructor's own store, per submission (project and record fingerprint), so closing
// and reopening the review finds it; the student's project and record are never touched.
import { useEffect, useState } from "react";
import { ClipboardList, FileDown, FileSignature, Highlighter, KeyRound, LocateFixed, MessageSquare, MessagesSquare, Plus, Save, Send, Trash2 } from "lucide-react";
import type { FeedbackApi, FeedbackItem, Meaning, Saved } from "../../data/feedback.ts";
import { formatDateTime, reportLang, useT } from "../../i18n/index.ts";
import { EmptyState } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { usePaperChrome } from "../chrome/paperBridge.ts";
import { KIND_ICON, KINDS, kindLabel } from "../comments/colours.ts";
import { rangeOf } from "../paper/review.ts";
import { meaningLabel } from "./paperFeedback.ts";
import { Questions } from "./Questions.tsx";
import { RubricEditor } from "./RubricEditor.tsx";
import { reloadFeedback, useFeedbackState } from "./session.ts";
import type { CommentKind } from "../../data/review.ts";
import "./feedback.css";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;
type Tab = "comments" | "rubric" | "questions" | "send";

export function FeedbackPanel({ api, onProblem, onNotice }: { api: FeedbackApi; onProblem: (e: unknown) => void; onNotice: (s: string) => void }) {
  const t = useT();
  const st = useFeedbackState();
  const [tab, setTab] = useState<Tab>("comments");
  useEffect(() => { void reloadFeedback(api).catch(onProblem); }, [api, onProblem]);
  const sub = st.current?.submission ?? null;
  const me = st.current?.instructor ?? null;
  const tabs: [Tab, string, typeof MessageSquare][] = [
    ["comments", t("feedback.tab.comments"), MessagesSquare], ["rubric", t("feedback.tab.rubric"), ClipboardList],
    ["questions", t("feedback.tab.questions"), MessageSquare], ["send", t("feedback.tab.send"), Send],
  ];
  return (
    <section className="fo-fb" aria-label={t("feedback.panel")}>
      <div className="fo-fb-who">
        <KeyRound {...I} />
        <span className="fo-fb-grow">{me?.name ? t("feedback.as", { name: me.name, fingerprint: me.fingerprint }) : t("feedback.noName")}</span>
        <InfoTip title={t("feedback.panel")} text={t("feedback.info")} anchor="feedback" />
      </div>
      <div role="tablist" className="fo-fb-tabs" aria-label={t("feedback.panel")}>
        {tabs.map(([id, label, Icon]) => (
          <button key={id} role="tab" type="button" id={`fo-fb-tab-${id}`} aria-controls={`fo-fb-pane-${id}`} aria-selected={tab === id} tabIndex={tab === id ? 0 : -1}
            onClick={() => setTab(id)}
            onKeyDown={(e) => {
              if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
              e.preventDefault();
              const at = tabs.findIndex(([x]) => x === tab);
              const next = tabs[(at + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length]![0];
              setTab(next);
              document.getElementById(`fo-fb-tab-${next}`)?.focus();
            }}><Icon {...I} />{label}</button>
        ))}
      </div>
      <div role="tabpanel" id={`fo-fb-pane-${tab}`} aria-labelledby={`fo-fb-tab-${tab}`} className="fo-fb-pane">
        {tab === "comments" ? <Items api={api} items={sub ? [...sub.comments, ...sub.highlights] : []} meanings={st.meanings} revision={st.meaningsRevision} onProblem={onProblem} /> : null}
        {tab === "rubric" ? <RubricEditor api={api} sub={sub} onSaved={() => void reloadFeedback(api)} onProblem={onProblem} onNotice={onNotice} /> : null}
        {tab === "questions" ? <Questions api={api} sub={sub} onProblem={onProblem} /> : null}
        {tab === "send" ? <SendFeedback api={api} onProblem={onProblem} /> : null}
      </div>
    </section>
  );
}

function Items({ api, items, meanings, revision, onProblem }: { api: FeedbackApi; items: FeedbackItem[]; meanings: Meaning[]; revision: number; onProblem: (e: unknown) => void }) {
  const t = useT();
  const paper = usePaperChrome();
  const go = (i: FeedbackItem) => {
    const ed = paper?.editor;
    if (!ed || !i.segment_id || i.start == null || i.end == null) return;
    const r = rangeOf(ed.state.doc, i.segment_id, i.start, i.end);
    if (!r) return;
    ed.commands.setTextSelection(r);
    const el = ed.view.domAtPos(r.from).node;
    (el instanceof Element ? el : el.parentElement)?.scrollIntoView?.({ block: "center" });
  };
  const remove = (i: FeedbackItem) => api.removeItem(i).then(() => reloadFeedback(api), onProblem);
  const shown = items.filter((i) => !paper || i.document_id === paper.documentId);
  return (
    <div>
      {!shown.length ? <EmptyState icon={Highlighter} title={t("feedback.items.none")} /> : (
        <ol className="fo-fb-items">
          {shown.map((i) => {
            const m = i.kind === "highlight" ? meanings.find((x) => x.id === i.meaning) : undefined;
            const Icon = KIND_ICON[(m?.tone ?? i.comment_kind ?? "suggestion") as CommentKind];
            return (
              <li key={i.id} className="fo-fb-item">
                <p className="fo-fb-item-kind"><Icon {...I} />{i.kind === "highlight" ? (m ? meaningLabel(m) : i.meaning) : i.comment_kind ? kindLabel(i.comment_kind) : t("feedback.items.comment")}</p>
                <p className="fo-fb-quote">“{i.quote}”</p>
                {i.text ? <p>{i.text}</p> : null}
                <div className="fo-fb-row">
                  <button type="button" className="fo-secondary" onClick={() => go(i)}><LocateFixed {...I} />{t("feedback.items.go")}</button>
                  <button type="button" className="fo-iconbtn" aria-label={t("feedback.items.remove")} data-tip={t("feedback.items.removeTip")} onClick={() => void remove(i)}><Trash2 {...I} /></button>
                </div>
              </li>
            );
          })}
        </ol>
      )}
      <Meanings api={api} meanings={meanings} revision={revision} onProblem={onProblem} />
    </div>
  );
}

function Meanings({ api, meanings, revision, onProblem }: { api: FeedbackApi; meanings: Meaning[]; revision: number; onProblem: (e: unknown) => void }) {
  const t = useT();
  const [list, setList] = useState<Meaning[]>(meanings);
  const [dirty, setDirty] = useState(false);
  useEffect(() => { if (!dirty) setList(meanings.map((m) => ({ ...m, label: meaningLabel(m) }))); }, [meanings, dirty]);
  const set = (id: string, f: (m: Meaning) => Meaning) => { setList((l) => l.map((m) => (m.id === id ? f(m) : m))); setDirty(true); };
  const save = () => api.setMeanings(list, revision).then(() => { setDirty(false); return reloadFeedback(api); }, onProblem);
  return (
    <details className="fo-fb-details">
      <summary>{t("feedback.meanings.title")}</summary>
      <ul className="fo-fb-meanings">
        {list.map((m) => (
          <li key={m.id} className="fo-fb-row">
            <label className="fo-fb-grow">{t("feedback.meanings.name")}
              <input value={m.label} maxLength={40} onChange={(e) => set(m.id, (x) => ({ ...x, label: e.target.value }))} />
            </label>
            <label>{t("feedback.meanings.shownAs")}
              <select value={m.tone} onChange={(e) => set(m.id, (x) => ({ ...x, tone: e.target.value as CommentKind }))}>
                {KINDS.map((k) => <option key={k} value={k}>{kindLabel(k)}</option>)}
              </select>
            </label>
            <button type="button" className="fo-iconbtn" aria-label={t("feedback.meanings.remove", { name: m.label })} data-tip={t("feedback.meanings.remove", { name: m.label })}
              disabled={list.length <= 1} onClick={() => { setList((l) => l.filter((x) => x.id !== m.id)); setDirty(true); }}><Trash2 {...I} /></button>
          </li>
        ))}
      </ul>
      <div className="fo-fb-row">
        <button type="button" className="fo-secondary" disabled={list.length >= 12}
          onClick={() => { setList((l) => [...l, { id: `m${Date.now().toString(36)}`, label: t("feedback.meanings.new"), tone: "suggestion" }]); setDirty(true); }}><Plus {...I} />{t("feedback.meanings.add")}</button>
        <button type="button" className="fo-primary" disabled={!dirty || list.some((m) => !m.label.trim())} onClick={() => void save()}><Save {...I} />{t("feedback.save")}</button>
      </div>
    </details>
  );
}

function SendFeedback({ api, onProblem }: { api: FeedbackApi; onProblem: (e: unknown) => void }) {
  const t = useT();
  const st = useFeedbackState();
  const paper = usePaperChrome();
  const [seal, setSeal] = useState(false);
  const [password, setPassword] = useState("");
  const [result, setResult] = useState<Saved | null>(null);
  useEffect(() => { const s = api.onSaved(setResult); return () => s(); }, [api]);
  const sub = st.current?.submission ?? null;
  if (!sub) return <EmptyState icon={Send} title={t("feedback.send.nothing")} />;
  const ok = !seal || password.length >= 8;
  return (
    <div className="fo-fb-send">
      <p>{t("feedback.send.summary", { comments: sub.comments.length, highlights: sub.highlights.length, questions: sub.questions.length, rubric: sub.rubric ? 1 : 0 })}</p>
      <p className="fo-muted">{t("feedback.send.bound", { fingerprint: sub.fingerprint.slice(0, 16), events: sub.events })}</p>
      <h3 className="fo-fb-h">{t("feedback.send.fileTitle")}<InfoTip title={t("feedback.send.fileTitle")} text={t("feedback.send.fileInfo")} anchor="feedback-file" /></h3>
      <label className="fo-fb-check"><input type="checkbox" checked={seal} onChange={(e) => setSeal(e.target.checked)} />{t("feedback.send.seal")}</label>
      {seal ? (
        <>
          <label>{t("feedback.send.password")}
            <input type="password" autoComplete="new-password" value={password} onChange={(e) => setPassword(e.target.value)} aria-describedby="fo-fb-pw-hint" />
          </label>
          <span id="fo-fb-pw-hint" className="fo-muted">{t("feedback.send.passwordHint")}</span>
        </>
      ) : null}
      <button type="button" className="fo-primary" disabled={!ok || !api.canUseFiles} onClick={() => { setResult(null); api.exportFile(seal ? password : null).catch(onProblem); }}>
        <FileSignature {...I} />{t("feedback.send.file")}</button>
      <h3 className="fo-fb-h">{t("feedback.send.pdfTitle")}<InfoTip title={t("feedback.send.pdfTitle")} text={t("feedback.send.pdfInfo")} anchor="feedback-pdf" /></h3>
      <button type="button" className="fo-secondary" disabled={!paper || !api.canUseFiles} onClick={() => { setResult(null); if (paper) api.exportPdf(paper.documentId, reportLang()).catch(onProblem); }}>
        <FileDown {...I} />{t("feedback.send.pdf")}</button>
      {result ? (
        <p role="status" className="fo-fb-result">
          {result.ok
            ? result.kind === "file"
              ? t("feedback.send.savedFile", { file: result.file_name, sha: (result.sha256 ?? "").slice(0, 16), fingerprint: result.instructor_fingerprint ?? "" })
              : t("feedback.send.savedPdf", { file: result.file_name })
            : result.summary}
        </p>
      ) : null}
      {sub.files.length ? (
        <ul className="fo-fb-files" aria-label={t("feedback.send.written")}>
          {sub.files.map((f) => <li key={f.sha256}><code>{f.sha256.slice(0, 16)}</code> · {formatDateTime(f.at)}{f.sealed ? ` · ${t("feedback.send.sealed")}` : ""}</li>)}
        </ul>
      ) : null}
    </div>
  );
}

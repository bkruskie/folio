// Feedback from an instructor, on the student's side (ADR-0070): "Open feedback…" checks a signed
// `.folio-feedback` file (signature, this project, the instructor's key) before anything is
// added, says plainly whether the paper changed since the instructor reviewed it, and lists what
// could not be placed. Placed comments are in the margin in the instructor's colour, to reply to
// and resolve; the rubric and questions are shown here; changes made after the feedback are listed.
import { useCallback, useEffect, useState } from "react";
import { FolderOpen, Inbox, KeyRound, LocateFixed, ShieldAlert, ShieldCheck } from "lucide-react";
import type { FeedbackApi, Imported, ImportView } from "../../data/feedback.ts";
import { formatDateTime, formatNumber, useT } from "../../i18n/index.ts";
import { EmptyState, announce } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { usePaperChrome } from "../chrome/paperBridge.ts";
import "./feedback.css";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;

export function FeedbackReceived({ api, onChanged, onProblem }: { api: FeedbackApi; onChanged: () => void; onProblem: (e: unknown) => void }) {
  const t = useT();
  const paper = usePaperChrome();
  const [list, setList] = useState<ImportView[] | null>(null);
  const [asking, setAsking] = useState<{ token: string; file: string; wrong: boolean } | null>(null);
  const [password, setPassword] = useState("");
  const [said, setSaid] = useState<string | null>(null);
  const load = useCallback(() => api.imports().then(setList, () => setList([])), [api]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => {
    const stop = api.onImported((r: Imported) => {
      if (r.ok) {
        setAsking(null); setPassword("");
        const placed = r.import.placement.filter((p) => p.comment_id).length;
        const msg = t("feedback.recv.opened", { name: r.import.instructor_name, placed, unplaced: r.import.placement.length - placed });
        setSaid(msg); announce(msg);
        void load(); onChanged();
      } else if (r.password && r.token) {
        setAsking({ token: r.token, file: r.file_name ?? "", wrong: r.password === "wrong" });
        setSaid(null);
      } else { setAsking(null); setSaid(r.summary); }
    });
    return () => stop();
  }, [api, load, onChanged, t]);
  const go = (segmentId: string) => {
    const el = document.querySelector(`.fo-paper-scroll [data-seg="${CSS.escape(segmentId)}"]`) ?? null;
    if (el) { el.scrollIntoView({ block: "center" }); return; }
    const ed = paper?.editor;
    if (!ed) return;
    let pos = -1;
    ed.state.doc.descendants((n, p) => { if (pos < 0 && n.attrs.segmentId === segmentId) { pos = p + 1; return false; } return pos < 0; });
    if (pos >= 0) { ed.commands.setTextSelection(pos); (ed.view.domAtPos(pos).node as HTMLElement).parentElement?.scrollIntoView?.({ block: "center" }); }
  };
  return (
    <section className="fo-fb" aria-label={t("feedback.recv.panel")}>
      <div className="fo-fb-row">
        <button type="button" className="fo-primary" disabled={!api.canUseFiles} onClick={() => { setSaid(null); api.openFile().catch(onProblem); }}><FolderOpen {...I} />{t("feedback.recv.open")}</button>
        <span className="fo-fb-grow" />
        <InfoTip title={t("feedback.recv.panel")} text={t("feedback.recv.info")} anchor="feedback-student" />
      </div>
      {asking ? (
        <form className="fo-fb-unlock" onSubmit={(e) => { e.preventDefault(); if (password) api.unlock(asking.token, password).catch(onProblem); }}>
          <p>{asking.wrong ? t("feedback.recv.wrongPassword") : t("feedback.recv.needsPassword", { file: asking.file })}</p>
          <label>{t("feedback.send.password")}<input type="password" autoFocus autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} /></label>
          <div className="fo-fb-row">
            <button type="submit" className="fo-primary" disabled={!password}><KeyRound {...I} />{t("feedback.recv.unlock")}</button>
            <button type="button" className="fo-quiet" onClick={() => { setAsking(null); setPassword(""); void api.cancel(); }}>{t("feedback.cancel")}</button>
          </div>
        </form>
      ) : null}
      {said ? <p role="status" className="fo-fb-result">{said}</p> : null}
      {list && !list.length ? (
        <EmptyState icon={Inbox} title={t("feedback.recv.none")} action={api.canUseFiles ? { label: t("feedback.recv.open"), onClick: () => void api.openFile().catch(onProblem), icon: FolderOpen } : undefined} />
      ) : null}
      {(list ?? []).slice().reverse().map((f) => {
        const unplaced = f.placement.filter((p) => !p.comment_id);
        return (
          <article key={f.id} className="fo-fb-recv" aria-label={t("feedback.recv.from", { name: f.instructor_name })}>
            <h3 className="fo-fb-h">{t("feedback.recv.from", { name: f.instructor_name })}</h3>
            <p className="fo-muted">{t("feedback.recv.meta", { fingerprint: f.instructor_fingerprint, made: formatDateTime(f.made_at), opened: formatDateTime(f.imported_at) })}</p>
            <p className="fo-fb-state" data-state={f.record}>
              {f.record === "not_found" ? <ShieldAlert {...I} /> : <ShieldCheck {...I} />}
              {f.record === "same" ? t("feedback.recv.same") : f.record === "continued"
                ? t("feedback.recv.continued", { events: f.events_at_import - (f.found_at ?? 0) }) : t("feedback.recv.notFound")}
            </p>
            <p>{t("feedback.recv.placed", { placed: f.placement.length - unplaced.length, total: f.placement.length })}</p>
            {unplaced.length ? (
              <details className="fo-fb-details" open>
                <summary>{t("feedback.recv.unplaced", { count: unplaced.length })}</summary>
                <ul className="fo-fb-items">
                  {unplaced.map((p) => <li key={p.item} className="fo-fb-item"><p className="fo-fb-quote">“{p.quote}”</p><p>{p.text}</p></li>)}
                </ul>
              </details>
            ) : null}
            {f.rubric ? (
              <div className="fo-fb-rubric">
                <h4>{f.rubric.title || t("feedback.tab.rubric")}</h4>
                <table className="fo-fb-table">
                  <thead><tr><th scope="col">{t("feedback.rubric.criterion")}</th><th scope="col">{t("feedback.recv.level")}</th><th scope="col">{t("feedback.rubric.pointsLabel")}</th></tr></thead>
                  <tbody>
                    {f.rubric.criteria.map((c) => {
                      const l = c.levels.find((x) => x.id === c.chosen);
                      const max = c.levels.reduce((m, x) => Math.max(m, x.points), 0);
                      return (
                        <tr key={c.id}>
                          <th scope="row">{c.name}{c.comment ? <p className="fo-muted">{c.comment}</p> : null}</th>
                          <td>{l?.label ?? t("feedback.recv.notAssessed")}</td>
                          <td>{l ? `${formatNumber(l.points)} / ${formatNumber(max)}` : `– / ${formatNumber(max)}`}</td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
                {f.total ? <p>{t("feedback.rubric.total", { chosen: formatNumber(f.total.chosen), possible: formatNumber(f.total.possible), adjustments: formatNumber(f.total.adjustments), total: formatNumber(f.total.total), assessed: f.total.assessed, criteria: f.total.criteria })}</p> : null}
                {f.rubric.fields.length ? (
                  <dl className="fo-fb-fields">
                    {f.rubric.fields.map((x) => <div key={x.id}><dt>{x.label}</dt><dd>{x.value == null ? "–" : typeof x.value === "boolean" ? (x.value ? t("feedback.rubric.yes") : t("feedback.recv.no")) : typeof x.value === "number" ? formatNumber(x.value) : x.value}</dd></div>)}
                  </dl>
                ) : null}
              </div>
            ) : null}
            {f.questions.length ? (
              <>
                <h4>{t("feedback.recv.questions")}</h4>
                <ol className="fo-fbq-list">{f.questions.map((q) => <li key={q.id} className="fo-fbq-item">{q.text}</li>)}</ol>
              </>
            ) : null}
            <h4>{t("feedback.recv.since", { count: f.changed_since.length })}</h4>
            {f.changed_since.length ? (
              <ul className="fo-fb-items">
                {f.changed_since.map((c) => (
                  <li key={c.segment_id} className="fo-fb-item">
                    <p>{c.text || t("feedback.recv.deleted")}</p>
                    <p className="fo-muted">{t("feedback.recv.changes", { count: c.changes, at: formatDateTime(c.last_at) })}</p>
                    {c.text ? <button type="button" className="fo-secondary" onClick={() => go(c.segment_id)}><LocateFixed {...I} />{t("feedback.items.go")}</button> : null}
                  </li>
                ))}
              </ul>
            ) : <p className="fo-muted">{t("feedback.recv.noneSince")}</p>}
          </article>
        );
      })}
    </section>
  );
}

// The overview (ADR-0071): the first thing an instructor sees when a project opens in review
// mode, and what a student previews as "what my instructor will see". The record (intact or
// altered, fingerprint, the student's checkpoints, breaks in plain words), the paper's health
// (citations, writing, originality, accessibility; open issues go to the spot), AI use, hand-offs
// in group projects, and the statistics. Read from the core; nothing here changes anything.
import { useEffect, useState, type ReactNode } from "react";
import {
  ArrowLeft, ArrowRight, Bot, ClipboardCheck, Eye, FileCheck2, Handshake, ShieldAlert, ShieldCheck, X, ChartColumn, ScrollText,
  MessageSquareQuote,
} from "lucide-react";
import type { InsightApi, Overview as OverviewData, CheckSummary, Finding } from "../../data/insight.ts";
import { grouped } from "../../data/integrity.ts";
import { failureText } from "../../data/transport.ts";
import { formatDateTime, formatNumber, useT, t } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { Badge } from "../../components/guide.tsx";
import { Statistics, personName, type Go } from "./Statistics.tsx";
import "./insight.css";

export interface OverviewGo extends Go {
  /** A record the check names (a source, claim or evidence). */
  record?: ((id: string) => void) | undefined;
  /** The full AI usage statement (Insights › AI). */
  aiStatement?: (() => void) | undefined;
}

const SECTIONS = ["record", "health", "ai", "handoffs", "statistics"] as const;
type Section = (typeof SECTIONS)[number];

export function Overview({ api, go, review, onClose, onBackToClass, onFeedback }: {
  api: InsightApi; go: OverviewGo; review: boolean; onClose: () => void; onBackToClass?: (() => void) | undefined;
  /** Give feedback on this submission (ADR-0070). */
  onFeedback?: (() => void) | undefined;
}) {
  const T = useT();
  const [data, setData] = useState<OverviewData | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    api.overview().then((d) => { if (live) setData(d); }, (e) => { if (live) setProblem(failureText(e)); });
    return () => { live = false; };
  }, [api]);
  const jump = (s: Section) => document.getElementById(`fo-ov-${s}`)?.scrollIntoView({ block: "start" });
  return (
    <section className="fo-insights fo-overview" aria-labelledby="fo-ov-title">
      <div className="fo-ins-head">
        {onBackToClass ? <button type="button" className="fo-secondary" onClick={onBackToClass}><ArrowLeft size={14} aria-hidden="true" />{T("insight.ov.backToClass")}</button> : null}
        <h2 id="fo-ov-title">{review ? T("insight.ov.title") : T("insight.ov.previewTitle")}</h2>
        <InfoTip title={T("insight.ov.title")} text={review ? T("insight.ov.tip") : T("insight.ov.previewTip")} anchor="overview" />
        <span className="fo-grow" />
        {review && onFeedback ? <button type="button" className="fo-primary" onClick={onFeedback}><MessageSquareQuote size={14} aria-hidden="true" />{T("feedback.give")}</button> : null}
        <button type="button" className="fo-quiet" onClick={onClose}><X size={14} aria-hidden="true" />{review ? T("insight.ov.toPaper") : T("insight.close")}</button>
      </div>
      {!review ? <p className="fo-muted"><Eye size={14} aria-hidden="true" /> {T("insight.ov.previewLine")}</p> : null}
      <nav className="fo-stats-who" aria-label={T("insight.ov.sections")}>
        {SECTIONS.map((s) => <button key={s} type="button" className="fo-quiet" onClick={() => jump(s)}>{T("insight.ov.section", { section: s })}</button>)}
      </nav>
      {problem ? <p role="alert" className="fo-ins-error">{problem}</p> : null}
      {!data && !problem ? <p className="fo-muted" role="status">{T("insight.reading")}</p> : null}
      {data ? <>
        <Papers data={data} />
        <RecordPart data={data} />
        <Health data={data} go={go} />
        <AiPart data={data} go={go} />
        <Handoffs data={data} />
        <div className="fo-ins-body" id="fo-ov-statistics"><Statistics api={api} go={go} /></div>
      </> : null}
    </section>
  );
}

function Block({ id, icon: Icon, title, tip, anchor, children }: { id: Section; icon: typeof ShieldCheck; title: string; tip: string; anchor: string; children: ReactNode }) {
  return (
    <section className="fo-ins-body fo-ov-block" id={`fo-ov-${id}`} aria-labelledby={`fo-ov-${id}-h`}>
      <div className="fo-ins-head"><Icon size={16} aria-hidden="true" /><h3 id={`fo-ov-${id}-h`}>{title}</h3><InfoTip title={title} text={tip} anchor={anchor} /></div>
      {children}
    </section>
  );
}

function Papers({ data }: { data: OverviewData }) {
  const T = useT();
  if (!data.papers.length) return <p className="fo-muted">{T("insight.ov.noPaper")}</p>;
  return (
    <ul className="fo-ov-papers">
      {data.papers.map((p) => (
        <li key={p.id}><strong>{p.title || p.name}</strong>
          <span className="fo-muted">{[p.author, T("insight.words", { count: p.words }), p.style.toUpperCase().replace("_", " "), T("insight.version", { n: p.revision })].filter(Boolean).join(" · ")}</span></li>
      ))}
    </ul>
  );
}

function RecordPart({ data }: { data: OverviewData }) {
  const T = useT();
  const r = data.record;
  const fine = r.intact && r.data_agrees && !r.combination_problem;
  return (
    <Block id="record" icon={fine ? ShieldCheck : ShieldAlert} title={T("insight.ov.record")} tip={T("insight.ov.recordTip")} anchor="overview-record">
      <p role="status">
        {fine ? <Badge kind="ok" icon={ShieldCheck}>{T("insight.ov.intact")}</Badge> : <Badge kind="danger" icon={ShieldAlert}>{T("insight.ov.altered")}</Badge>}{" "}
        {r.intact ? T("insight.ov.intactLine", { events: r.events }) : T("insight.ov.brokenLine", { at: r.broken_at ?? 0, events: r.events })}
      </p>
      {!r.data_agrees ? <p className="fo-warnline">{T("insight.ov.dataDisagrees", { count: r.data_problem_count })} {r.data_problems.join(" ")}</p> : null}
      {r.papers_not_covered ? <p className="fo-muted">{T("insight.ov.notCovered", { count: r.papers_not_covered })}</p> : null}
      {r.combination_problem ? <p className="fo-warnline">{r.combination_problem}</p> : r.combinations_checked ? <p className="fo-muted">{T("insight.ov.combinationsOk", { count: r.combinations_checked })}</p> : null}
      {r.key_breaks.length ? <KeyBreaks breaks={r.key_breaks} /> : null}
      <p><span className="fo-muted">{T("insight.ov.fingerprint")}</span> <code className="fo-ov-fp">{grouped(r.fingerprint)}</code></p>
      <h4>{T("insight.ov.checkpoints")}</h4>
      {r.checkpoints.length === 0 ? <p className="fo-muted">{T("insight.ov.noCheckpoints")}</p> : (
        <table className="fo-table">
          <thead><tr><th scope="col">{T("insight.when")}</th><th scope="col">{T("insight.ov.fingerprint")}</th><th scope="col">{T("insight.ov.covers")}</th><th scope="col">{T("insight.ov.continues")}</th></tr></thead>
          <tbody>{r.checkpoints.map((c) => (
            <tr key={c.fingerprint + c.at}><td>{formatDateTime(c.at)}{c.note ? <div className="fo-muted">{c.note}</div> : null}</td><td><code>{c.fingerprint.slice(0, 16)}…</code></td>
              <td>{T("insight.events", { count: c.events })}</td>
              <td>{c.still_in_record ? <Badge kind="ok" icon={ShieldCheck}>{T("insight.ov.yes")}</Badge> : <Badge kind="danger" icon={ShieldAlert}>{T("insight.ov.no")}</Badge>}</td></tr>
          ))}</tbody>
        </table>
      )}
    </Block>
  );
}

const CHECK_ICON = { citations: FileCheck2, writing: ScrollText, originality: ClipboardCheck, accessibility: Eye } as const;

function Health({ data, go }: { data: OverviewData; go: OverviewGo }) {
  const T = useT();
  return (
    <Block id="health" icon={ClipboardCheck} title={T("insight.ov.health")} tip={T("insight.ov.healthTip")} anchor="overview-health">
      <div className="fo-ov-checks">{data.checks.map((c) => <Check key={c.check} c={c} go={go} />)}</div>
    </Block>
  );
}

function Check({ c, go }: { c: CheckSummary; go: OverviewGo }) {
  const T = useT();
  const [open, setOpen] = useState(false);
  const Icon = CHECK_ICON[c.check];
  const fig = Object.fromEntries(c.figures);
  const line = !c.ran ? T("insight.check.notRun", { check: c.check })
    : c.check === "citations" ? T("insight.check.citations", { units: fig.units ?? 0, checked: fig.fully_checked ?? 0, open: c.open })
    : c.check === "originality" ? T("insight.check.originality", { matched: fig.matched_words ?? 0, words: fig.paper_words ?? 0, open: c.open, stale: fig.stale ?? 0 })
    : T("insight.check.open", { count: c.open });
  return (
    <div className="fo-ov-check">
      <div className="fo-chart-head"><Icon size={15} aria-hidden="true" /><h4>{T("insight.check.name", { check: c.check })}</h4>
        {c.ran ? (c.open ? <Badge kind="warn">{formatNumber(c.open)}</Badge> : <Badge kind="ok">{T("insight.check.clear")}</Badge>) : null}</div>
      <p className="fo-muted">{line}</p>
      {c.findings.length ? <button type="button" className="fo-quiet" aria-expanded={open} onClick={() => setOpen(!open)}>{open ? T("insight.check.hide") : T("insight.check.show", { count: c.findings.length })}</button> : null}
      {open ? (
        <ul className="fo-ov-findings">
          {c.findings.map((f, i) => <li key={i}><FindingLine f={f} check={c.check} go={go} /></li>)}
          {c.more ? <li className="fo-muted">{T("insight.more", { count: c.more })}</li> : null}
        </ul>
      ) : null}
    </div>
  );
}

function FindingLine({ f, check, go }: { f: Finding; check: CheckSummary["check"]; go: OverviewGo }) {
  const T = useT();
  const text = check === "accessibility" ? T("insight.access", { kind: f.kind, detail: f.message }) : f.message;
  const action = f.segment_id && f.document_id && go.passage ? () => go.passage!(f.document_id!, f.segment_id!)
    : f.record_id && go.record && !f.record_id.startsWith("doc_") ? () => go.record!(f.record_id!) : null;
  return <>
    {f.problem ? <Badge kind="danger">{T("insight.check.problem")}</Badge> : null} <span>{text}</span>{" "}
    {action ? <button type="button" className="fo-quiet" onClick={action}><ArrowRight size={13} aria-hidden="true" />{T("insight.goTo")}</button> : null}
  </>;
}

function AiPart({ data, go }: { data: OverviewData; go: OverviewGo }) {
  const T = useT();
  const a = data.ai;
  const outcomes = (["kept", "changed", "removed"] as const).map((o) => [o, a.passages.filter((p) => p.outcome === o).length] as const);
  return (
    <Block id="ai" icon={Bot} title={T("insight.ov.ai")} tip={T("insight.ov.aiTip")} anchor="overview-ai">
      {a.sessions === 0 && a.passages.length === 0 ? <p>{T("insight.ai.none")}</p> : <>
        <p>{T("insight.ai.sessions", { sessions: a.sessions, exchanges: a.exchanges })}{a.inference_ms != null ? ` ${T("insight.ai.time", { minutes: Math.max(1, Math.round(a.inference_ms / 60000)) })}` : ""}</p>
        {a.models.length ? <ul className="fo-ov-list">{a.models.map((m) => <li key={m.model + m.version}><strong>{m.model}</strong> <span className="fo-muted">{[m.version, m.backend, T("insight.ai.modelSessions", { count: m.sessions })].join(" · ")}</span></li>)}</ul> : null}
        <dl className="fo-stats-figures">
          {([["made", a.suggestions_made], ["accepted", a.accepted], ["partly", a.partly_accepted], ["modified", a.modified], ["rejected", a.rejected], ["undecided", a.undecided]] as const).map(([k, v]) => (
            <div key={k}><dt>{T("insight.ai.outcome", { outcome: k })}</dt><dd>{formatNumber(v)}</dd></div>))}
        </dl>
        {a.deleted_sessions ? <p className="fo-muted">{T("insight.ai.deleted", { count: a.deleted_sessions })}</p> : null}
        <h4>{T("insight.ai.passages")}</h4>
        {a.passages.length === 0 ? <p className="fo-muted">{T("insight.ai.noPassages")}</p> : <>
          <p className="fo-muted">{outcomes.map(([o, n]) => T("insight.ai.passageOutcome", { outcome: o, count: n })).join(" · ")}</p>
          <table className="fo-table">
            <thead><tr><th scope="col">{T("insight.when")}</th><th scope="col">{T("insight.ai.inserted")}</th><th scope="col">{T("insight.ai.stillThere")}</th><th scope="col">{T("insight.ai.afterwards")}</th><th scope="col"><span className="fo-sr">{T("insight.goTo")}</span></th></tr></thead>
            <tbody>{a.passages.map((p, i) => (
              <tr key={i}><td>{formatDateTime(p.at)}</td><td>{t("insight.chars", { count: p.inserted })}</td><td>{t("insight.chars", { count: p.kept })}</td>
                <td>{T("insight.ai.after", { outcome: p.outcome })}</td>
                <td>{go.passage ? <button type="button" className="fo-quiet" onClick={() => go.passage!(p.document_id, p.segment_id)}><ArrowRight size={13} aria-hidden="true" />{T("insight.goTo")}</button> : null}</td></tr>
            ))}</tbody>
          </table>
        </>}
      </>}
      {go.aiStatement ? <button type="button" className="fo-secondary" onClick={go.aiStatement}><ChartColumn size={14} aria-hidden="true" />{T("insight.ai.statement")}</button> : null}
    </Block>
  );
}

/** Key breaks in plain words: where the record continues under a key no one confirmed. */
function KeyBreaks({ breaks }: { breaks: OverviewData["record"]["key_breaks"] }) {
  const T = useT();
  return <>
    <h4>{T("insight.ov.keyBreaks")}</h4>
    <ul className="fo-ov-list">{breaks.map((b) => (
      <li key={b.id} className="fo-warnline">{T("insight.ov.keyBreak", { name: b.name || T("insight.theStudent"), when: formatDateTime(b.at), old: b.old_fingerprint, new: b.new_fingerprint, reason: b.reason, event: b.events_before + 1 })}</li>
    ))}</ul>
  </>;
}

function Handoffs({ data }: { data: OverviewData }) {
  const T = useT();
  const h = data.handoffs;
  if (!h.group && !h.handoffs.length && !h.key_breaks.length) {
    return <Block id="handoffs" icon={Handshake} title={T("insight.ov.handoffs")} tip={T("insight.ov.handoffsTip")} anchor="overview-handoffs"><p className="fo-muted">{T("insight.ho.solo")}</p></Block>;
  }
  return (
    <Block id="handoffs" icon={Handshake} title={T("insight.ov.handoffs")} tip={T("insight.ov.handoffsTip")} anchor="overview-handoffs">
      <ul className="fo-ov-list">{h.members.map((m) => <li key={m.fingerprint}><strong>{personName({ key: m.fingerprint, name: m.name })}</strong> <span className="fo-muted">{[T("insight.ho.role", { role: m.role }), m.fingerprint, m.departed ? T("insight.ho.departed") : ""].filter(Boolean).join(" · ")}</span></li>)}</ul>
      {h.handoffs.length ? (
        <table className="fo-table">
          <caption className="fo-muted">{T("insight.ho.caption")}</caption>
          <thead><tr><th scope="col">{T("insight.when")}</th><th scope="col">{T("insight.ho.from")}</th><th scope="col">{T("insight.ho.to")}</th><th scope="col">{T("insight.ho.signature")}</th><th scope="col">{T("insight.ho.received")}</th></tr></thead>
          <tbody>{h.handoffs.map((x, i) => (
            <tr key={i}><td>{formatDateTime(x.at)}{x.note ? <div className="fo-muted">“{x.note}”</div> : null}</td><td>{x.from}</td><td>{x.to}</td>
              <td>{x.signature_ok ? <Badge kind="ok" icon={ShieldCheck}>{T("insight.ho.verified")}</Badge> : <Badge kind="danger" icon={ShieldAlert}>{T("insight.ho.notVerified")}</Badge>}</td>
              <td>{x.received.length ? x.received.map(([n, at]) => `${n} (${formatDateTime(at)})`).join(", ") : T("insight.ho.notYet")}</td></tr>
          ))}</tbody>
        </table>
      ) : <p className="fo-muted">{T("insight.ho.none")}</p>}
      {h.key_breaks.length ? <KeyBreaks breaks={h.key_breaks} /> : null}
      {h.key_changes.length ? <><h4>{T("insight.ho.keys")}</h4><ul className="fo-ov-list">{h.key_changes.map((k, i) => (
        <li key={i}>{formatDateTime(k.at)} · {k.name} · {T("insight.ho.keyKind", { kind: k.kind })} · {k.signed_by_old_key ? T("insight.ho.signedOld") : k.confirmed_by ? T("insight.ho.confirmedBy", { name: k.confirmed_by }) : T("insight.ho.unconfirmed")}</li>
      ))}</ul></> : null}
      {h.combinations.length ? <><h4>{T("insight.ho.combined")}</h4><ul className="fo-ov-list">{h.combinations.map(([at, from], i) => <li key={i}>{formatDateTime(at)} · {T("insight.ho.combinedFrom", { name: from || T("insight.theStudent") })}</li>)}</ul></> : null}
      {h.unresolved.length ? <><h4>{T("insight.ho.unresolved")}</h4><ul className="fo-ov-list">{h.unresolved.map((u, i) => {
        const [code, name] = u.split(":");
        return <li key={i}>{T("insight.ho.open", { code: code ?? "", name: name ?? "" })}</li>;
      })}</ul></> : null}
    </Block>
  );
}

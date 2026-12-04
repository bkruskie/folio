// File › Info (ADR-0065), as Word's Info page: actions on the left, the project's properties on the
// right. Everything comes from the core; what Folio does not know is left out, never estimated.
import { useEffect, useState, type ReactNode } from "react";
import { BarChart3, LayoutDashboard, BookOpenCheck, ClipboardList, Copy, History, Lock, ShieldAlert, ShieldCheck, SpellCheck, ScanSearch, Users, type LucideIcon } from "lucide-react";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import type { DocumentsApi } from "../../data/documents.ts";
import type { ProvenanceApi } from "../../data/provenance.ts";
import { announce } from "../../components/guide.tsx";
import { usePaperChrome, usePaperList } from "./paperBridge.ts";
import { formatDateTime } from "../../i18n/index.ts";
import { RS } from "./ribbonStrings.ts";
import { t } from "../../i18n/index.ts";

const I = RS.info2;
const when = (ms: number | null | undefined) => (ms ? formatDateTime(ms) : null);
const hours = (ms: number) => { const m = Math.round(ms / 60000); return m < 60 ? RS.info2.minutes(m) : RS.info2.hoursMinutes(Math.floor(m / 60), m % 60); };
/** A date shown as a value, marked as one. */
const at = (ms: number | null | undefined) => (ms ? <time dateTime={new Date(ms).toISOString()}>{formatDateTime(ms)}</time> : null);

export interface InfoPageProps {
  project: ProjectSummary;
  counts: { sources: number; evidence: number; claims: number };
  record: { events: number; broken_at: number | null; fingerprint?: string | undefined } | null;
  documents?: DocumentsApi | null | undefined;
  provenance?: ProvenanceApi | null | undefined;
  /** Each runs and closes the File page. */
  go: { details?: (() => void) | undefined; protect?: (() => void) | undefined; citations?: (() => void) | undefined; writing?: (() => void) | undefined;
    originality?: (() => void) | undefined; versions?: (() => void) | undefined; checkpoint?: (() => void) | undefined; group?: (() => void) | undefined; record?: (() => void) | undefined;
    /** Statistics and the overview an instructor sees (ADR-0069). */
    statistics?: (() => void) | undefined; overview?: (() => void) | undefined };
  nextSteps?: ReactNode;
}

export function InfoPage({ project, counts, record, documents, provenance, go, nextSteps }: InfoPageProps) {
  const paper = usePaperChrome();
  const papers = usePaperList();
  const [style, setStyle] = useState<string | null>(null);
  const [versions, setVersions] = useState<{ n: number; last: number | null } | null>(null);
  const [work, setWork] = useState<{ active: number; first: number | null } | null>(null);
  const docId = paper?.documentId ?? null;
  useEffect(() => { documents?.assignment().then((a) => setStyle(a.details.citation_style ?? null), () => setStyle(null)); }, [documents]);
  useEffect(() => {
    if (!documents || !docId) { setVersions(null); return; }
    documents.versions(docId).then((v) => setVersions({ n: v.length, last: v.length ? Math.max(...v.map((x) => x.at)) : null }), () => setVersions(null));
  }, [documents, docId]);
  useEffect(() => { provenance?.work().then((w) => setWork({ active: w.active_ms, first: w.first_activity_at }), () => setWork(null)); }, [provenance]);

  const card = (icon: LucideIcon, title: string, line: ReactNode, action?: [string, (() => void) | undefined]) => {
    const Icon = icon;
    return (
      <section className="fo-info-card" aria-label={title}>
        <Icon size={22} aria-hidden="true" focusable="false" />
        <div><h4>{title}</h4><p className="fo-muted">{line}</p></div>
        {action?.[1] ? <button type="button" className="fo-secondary" onClick={action[1]}>{action[0]}</button> : null}
      </section>
    );
  };
  const props: [string, ReactNode][] = [
    [I.papers, papers ? String(papers.count) : null],
    [I.sources, String(counts.sources)], [I.evidence, String(counts.evidence)], [I.claims, String(counts.claims)],
    [I.style, style], [I.created, at(project.created_at)], [I.modified, at(project.updated_at)],
    [I.active, work ? hours(work.active) : null], [I.versions, versions ? String(versions.n) : null],
  ];
  const fp = record?.fingerprint ? record.fingerprint.slice(0, 16) : null;
  return (
    <div className="fo-info">
      <div className="fo-info-head">
        <p className="fo-bs-project">{project.name}{paper ? <span className="fo-muted"> › {paper.name}</span> : null}</p>
      </div>
      <div className="fo-info-cols">
        <div className="fo-info-actions">
          {card(ClipboardList, I.detailsTitle, I.detailsLine, [I.open, go.details])}
          {card(Lock, I.protectTitle, I.protectLine, [I.protectGo, go.protect])}
          <section className="fo-info-card" aria-label={I.checkTitle}>
            <BookOpenCheck size={22} aria-hidden="true" focusable="false" />
            <div><h4>{I.checkTitle}</h4><p className="fo-muted">{I.checkLine}</p>
              <div className="fo-info-links">
                {go.citations ? <button type="button" className="fo-secondary" onClick={go.citations}><BookOpenCheck size={13} aria-hidden="true" />{I.citations}</button> : null}
                {go.writing ? <button type="button" className="fo-secondary" onClick={go.writing}><SpellCheck size={13} aria-hidden="true" />{I.writing}</button> : null}
                {go.originality ? <button type="button" className="fo-secondary" onClick={go.originality}><ScanSearch size={13} aria-hidden="true" />{I.originality}</button> : null}
              </div></div>
          </section>
          {card(History, I.versionsTitle, versions ? I.versionsLine(versions.n, when(versions.last)) : I.versionsNone, [I.open, go.versions])}
          <section className="fo-info-card" aria-label={I.integrityTitle}>
            {record?.broken_at == null ? <ShieldCheck size={22} aria-hidden="true" /> : <ShieldAlert size={22} aria-hidden="true" />}
            <div><h4>{I.integrityTitle}</h4>
              <p className="fo-muted">{record ? (record.broken_at == null ? RS.title.recordOk(record.events) : RS.title.recordBroken(record.broken_at)) : I.notKnown}</p>
              {fp ? <p className="fo-info-fp"><code>{fp}…</code> <button type="button" className="fo-secondary" onClick={() => { void navigator.clipboard?.writeText(record!.fingerprint!).then(() => announce(I.copied), () => {}); }}>
                <Copy size={13} aria-hidden="true" />{I.copy}</button></p> : null}
            </div>
            {go.checkpoint ? <button type="button" className="fo-secondary" onClick={go.checkpoint}>{I.checkpoint}</button> : null}
          </section>
          {go.group ? card(Users, I.groupTitle, I.groupLine, [I.open, go.group]) : null}
          {go.statistics ? card(BarChart3, t("insight.info.statsTitle"), t("insight.info.statsLine"), [t("insight.info.open"), go.statistics]) : null}
          {go.overview ? card(LayoutDashboard, t("insight.info.overviewTitle"), t("insight.info.overviewLine"), [t("insight.info.open"), go.overview]) : null}
        </div>
        <section className="fo-info-props" aria-labelledby="fo-info-props-h">
          <h4 id="fo-info-props-h">{I.properties}</h4>
          <dl>{props.filter(([, v]) => v != null).map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{v}</dd></div>)}</dl>
        </section>
      </div>
      {nextSteps}
    </div>
  );
}

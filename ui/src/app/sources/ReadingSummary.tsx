// A source's reading summary (ADR-0067), in the Source Manager and in source details: counts and
// dates of recorded actions — times opened, pages viewed, highlights by meaning, notes, evidence
// taken, claims resting on it — and, on request, its research timeline. Never a time spent
// reading: a source being open says nothing about reading it.
import { useEffect, useState } from "react";
import { History } from "lucide-react";
import type { HighlightMeaning } from "../../contracts/HighlightMeaning";
import type { ReadingSummary } from "../../contracts/ReadingSummary";
import type { ResearchTimeline } from "../../contracts/ResearchTimeline";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { failureText } from "../../data/transport.ts";
import { formatDate, formatDateTime, formatList, useT } from "../../i18n/index.ts";
import { meaningOf } from "./words.ts";

/** "1–4, 7, 9–10" */
export function pageRanges(pages: number[]): string {
  const out: string[] = [];
  for (let i = 0; i < pages.length; i++) {
    let j = i;
    while (j + 1 < pages.length && pages[j + 1] === pages[j]! + 1) j++;
    out.push(j > i ? `${pages[i]}–${pages[j]}` : String(pages[i]));
    i = j;
  }
  return out.join(", ");
}

export function ReadingSummaryView({ api, sourceId, level = 4 }: { api: SourceMgrApi; sourceId: string; level?: 3 | 4 }) {
  const H = level === 3 ? "h3" : "h4";
  const t = useT();
  const [r, setR] = useState<ReadingSummary | null>(null);
  const [meanings, setMeanings] = useState<HighlightMeaning[]>([]);
  const [timeline, setTimeline] = useState<ResearchTimeline | null>(null);
  const [showTimeline, setShowTimeline] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    setTimeline(null); setShowTimeline(false);
    Promise.all([api.reading(sourceId), api.meanings()]).then(([x, m]) => { if (live) { setR(x); setMeanings(m); } }, (e) => { if (live) setProblem(failureText(e)); });
    return () => { live = false; };
  }, [api, sourceId]);
  useEffect(() => { if (showTimeline && !timeline) api.timeline(sourceId).then(setTimeline, (e) => setProblem(failureText(e))); }, [api, sourceId, showTimeline, timeline]);
  if (problem) return <p className="fo-muted" role="alert">{problem}</p>;
  if (!r) return null;
  const nothing = !r.opened && !r.pages_viewed.length && !r.highlights.length && !r.notes && !r.evidence.length;
  return (
    <section className="fo-sm-reading" aria-label={t("srcmgr.reading")}>
      <H>{t("srcmgr.reading")}</H>
      {nothing ? <p className="fo-muted">{r.has_file ? t("srcmgr.nothingRecorded") : t("srcmgr.noFile")}</p> : (
        <dl className="fo-sm-facts">
          <dt>{t("srcmgr.opened")}</dt><dd>{t("srcmgr.times", { count: r.opened })}</dd>
          <dt>{t("srcmgr.pagesViewed")}</dt><dd>{r.pages_viewed.length ? `${pageRanges(r.pages_viewed)}${r.pages_total ? ` ${t("srcmgr.ofPages", { count: r.pages_total })}` : ""}` : t("srcmgr.noneRecorded")}</dd>
          <dt>{t("srcmgr.highlights")}</dt><dd>{r.highlights.length ? (
            <ul className="fo-sm-meaninglist">{r.highlights.map((h) => (
              <li key={h.colour}><span className="fo-swatch" data-colour={h.colour} aria-hidden="true" />{meaningOf(meanings, h.colour)}: {h.count}</li>
            ))}</ul>) : t("srcmgr.noneRecorded")}</dd>
          <dt>{t("srcmgr.notes")}</dt><dd>{r.notes}</dd>
          <dt>{t("srcmgr.evidenceTaken")}</dt><dd>{r.evidence.length ? formatList(r.evidence.map((e) => `${t("common.evidenceKind", { kind: e.kind })}: ${e.count}`)) : t("srcmgr.noneRecorded")}</dd>
          <dt>{t("srcmgr.claims")}</dt><dd>{r.claims}</dd>
          {r.first_at ? <><dt>{t("srcmgr.firstLast")}</dt><dd>{formatDate(r.first_at)} – {formatDate(r.last_at ?? r.first_at)}</dd></> : null}
        </dl>
      )}
      <p className="fo-muted">{t("srcmgr.countsNotTime")}{r.paused_ever ? ` ${t("srcmgr.pausedNote")}` : ""}</p>
      <button type="button" className="fo-quiet" aria-expanded={showTimeline} onClick={() => setShowTimeline((s) => !s)}><History size={13} aria-hidden="true" />{t("srcmgr.timeline")}</button>
      {showTimeline ? (timeline ? (
        timeline.moments.length ? <ol className="fo-sm-timeline">
          {timeline.moments.map((m, i) => (
            <li key={i}><time dateTime={new Date(m.at).toISOString()}>{formatDateTime(m.at)}</time>{" "}
              {t("srcmgr.moment", { action: m.action, pages: pageRanges(m.pages), meaning: m.colour ? meaningOf(meanings, m.colour) : "", kind: m.evidence_kind ?? "" })}
              {m.fed.length ? <span className="fo-muted"> → {formatList(m.fed.map((f) => `${t("srcmgr.fedKind", { kind: f.kind })} “${f.label}”`))}</span> : null}</li>
          ))}
        </ol> : <p className="fo-muted">{t("srcmgr.nothingRecorded")}</p>
      ) : <p className="fo-muted">{t("srcmgr.loading")}</p>) : null}
    </section>
  );
}

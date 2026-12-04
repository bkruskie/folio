// Statistics (ADR-0071): per person, from observed record data only. Final text by origin
// (counted by character from the passage history), recorded actions per day, pastes and imports,
// and reading and annotation. Every chart opens the record entries behind it. No authorship
// score, no single "AI %": counts by origin, with unclassified text shown as unclassified; time
// with the project open is never counted.
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { ArrowRight, BookOpen, ChartColumn, ClipboardPaste, FileText, Users } from "lucide-react";
import {
  ACTIVITY_KINDS, ORIGINS, type ActivityKind, type InsightApi, type Origin, type OriginEntry, type PersonStats, type RecordEntry,
  type Statistics as Stats,
} from "../../data/insight.ts";
import { failureText } from "../../data/transport.ts";
import { formatDate, formatDateTime, formatNumber, useT, t } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { EmptyState } from "../../components/guide.tsx";
import "./insight.css";
import { ChartFrame, ColumnsOverTime, CountBars, SeriesTable, StackedBars, type BarRow, type Series } from "./charts.tsx";

export const ORIGIN_COLOUR: Record<Origin, string> = {
  typed: "var(--fo-cmt-1)", pasted: "var(--fo-cmt-2)", quoted: "var(--fo-cmt-3)", ai_accepted: "var(--fo-cmt-4)",
  ai_revised: "var(--fo-cmt-8)", imported: "var(--fo-cmt-6)", copied_within: "var(--fo-cmt-5)", folio_tool: "var(--fo-cmt-7)",
  restored: "var(--fo-rule)", mixed: "var(--fo-line-strong)", unclassified: "var(--fo-sunken)",
};
const ORDER: Origin[] = ["typed", "pasted", "quoted", "ai_accepted", "ai_revised", "imported", "copied_within", "folio_tool", "restored", "mixed", "unclassified"];
const ACT_COLOUR: Record<ActivityKind, string> = {
  writing: "var(--fo-cmt-1)", reading: "var(--fo-cmt-3)", research: "var(--fo-cmt-6)", ai: "var(--fo-cmt-4)", comments: "var(--fo-cmt-2)", code: "var(--fo-cmt-7)",
};
const MEANING: Record<string, string> = { gold: "key_point", sage: "agree", rose: "disagree", sky: "question", lilac: "definition" };
const DAY = 86_400_000;

export const originWord = (o: Origin) => t("insight.origin", { origin: o });
export const originSeries = (): Series[] => ORDER.map((o) => ({ key: o, label: originWord(o), colour: ORIGIN_COLOUR[o], hatch: o === "unclassified" }));
const actSeries = (): Series[] => ACTIVITY_KINDS.map((k) => ({ key: k, label: t("insight.activity", { kind: k }), colour: ACT_COLOUR[k] }));
const chars = (v: number) => t("insight.chars", { count: v });
/** A person's name as the record gives it, or what stands for it. */
export function personName(p: { key: string; name: string }): string {
  if (!p.key) return t("insight.notAttributed");
  if (p.key === "owner" || !p.name) return t("insight.theStudent");
  return p.name;
}

export interface Go {
  /** Go to a passage of the paper. */
  passage?: ((documentId: string, segmentId: string) => void) | undefined;
  /** Open a source file. */
  source?: ((assetId: string) => void) | undefined;
}

type Pick =
  | { chart: "origin"; row: string; origin: Origin }
  | { chart: "activity"; bucket: number; kind: ActivityKind }
  | null;

export function Statistics({ api, go, heading = 3 }: { api: InsightApi; go: Go; heading?: 2 | 3 }) {
  const T = useT();
  const [stats, setStats] = useState<Stats | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [who, setWho] = useState<string>("*");
  const [pick, setPick] = useState<Pick>(null);
  useEffect(() => {
    let live = true;
    api.statistics().then((s) => { if (live) setStats(s); }, (e) => { if (live) setProblem(failureText(e)); });
    return () => { live = false; };
  }, [api]);

  if (problem) return <p role="alert" className="fo-ins-error">{problem}</p>;
  if (!stats) return <p className="fo-muted" role="status">{T("insight.reading")}</p>;
  const people = stats.people.filter((p) => p.key !== "folio");
  if (!people.length) return <EmptyState icon={ChartColumn} title={T("insight.stats.empty")}>{null}</EmptyState>;
  const shown = who === "*" ? people : people.filter((p) => p.key === who);
  const H = heading === 2 ? "h2" : "h3";
  return (
    <section className="fo-stats" aria-labelledby="fo-stats-h">
      <div className="fo-ins-head">
        <H id="fo-stats-h">{T("insight.stats.title")}</H>
        <InfoTip title={T("insight.stats.title")} text={T("insight.stats.tip")} anchor="statistics" />
        <span className="fo-muted">{T("insight.stats.from", { events: stats.events })}</span>
      </div>
      {stats.notes.length ? (
        <ul className="fo-stats-notes">{stats.notes.map((n) => <li key={n.code}>{T("insight.note", { code: n.code, n: n.n })}</li>)}</ul>
      ) : null}
      {people.length > 1 ? (
        <div className="fo-stats-who" role="group" aria-label={T("insight.stats.person")}>
          <Users size={14} aria-hidden="true" />
          <button type="button" className="fo-quiet" aria-pressed={who === "*"} onClick={() => { setWho("*"); setPick(null); }}>{T("insight.stats.everyone")}</button>
          {people.map((p) => (
            <button key={p.key} type="button" className="fo-quiet" aria-pressed={who === p.key} onClick={() => { setWho(p.key); setPick(null); }}>{personName(p)}</button>
          ))}
        </div>
      ) : null}
      <OriginChart people={shown} everyone={who === "*" && people.length > 1} pick={pick} setPick={setPick} go={go} />
      <ActivityChart api={api} people={shown} pick={pick} setPick={setPick} go={go} />
      <Pastes people={shown} go={go} />
      <Reading people={shown} go={go} />
    </section>
  );
}

function OriginChart({ people, everyone, pick, setPick, go }: { people: PersonStats[]; everyone: boolean; pick: Pick; setPick: (p: Pick) => void; go: Go }) {
  const T = useT();
  // The legend and the marks: only origins present (each keeps its own colour, never re-dealt).
  const series = originSeries().filter((x) => people.some((p) => (p.origins.find((o) => o.origin === x.key)?.chars ?? 0) > 0));
  const rows: BarRow[] = people.map((p) => ({ key: p.key, label: personName(p), values: Object.fromEntries(p.origins.map((o) => [o.origin, o.chars])) }));
  if (everyone) {
    const all: Record<string, number> = {};
    for (const p of people) for (const o of p.origins) all[o.origin] = (all[o.origin] ?? 0) + o.chars;
    rows.push({ key: "*", label: T("insight.stats.everyone"), values: all });
  }
  const total = people.reduce((a, p) => a + p.chars, 0);
  const sum = (o: Origin) => people.reduce((a, p) => a + (p.origins.find((x) => x.origin === o)?.chars ?? 0), 0);
  const summary = T("insight.origin.summary", { total }) + " " + ORDER.filter((o) => sum(o) > 0).map((o) => `${originWord(o)}: ${formatNumber(sum(o))}`).join("; ") + ".";
  const sel = pick?.chart === "origin" ? pick : null;
  const entries: OriginEntry[] = sel
    ? people.filter((p) => sel.row === "*" || p.key === sel.row).flatMap((p) => p.origins.find((o) => o.origin === sel.origin)?.entries ?? [])
    : [];
  const more = sel ? people.filter((p) => sel.row === "*" || p.key === sel.row).reduce((a, p) => a + (p.origins.find((o) => o.origin === sel.origin)?.more ?? 0), 0) : 0;
  return (
    <ChartFrame title={T("insight.origin.title")} summary={summary} series={series}
      actions={<InfoTip title={T("insight.origin.title")} text={T("insight.origin.tip")} anchor="statistics-origin" />}
      table={<SeriesTable caption={T("insight.origin.caption")} rowHead={T("insight.stats.person")} rows={rows} series={series} unit={chars} />}>
      {total === 0 ? <p className="fo-muted">{T("insight.origin.none")}</p> : (
        <StackedBars rows={rows} series={series} unit={chars} selected={sel ? { row: sel.row, series: sel.origin } : null}
          onPick={(row, s) => setPick(sel && sel.row === row && sel.origin === s ? null : { chart: "origin", row, origin: s as Origin })} />
      )}
      {sel ? (
        <DrillDown title={T("insight.origin.entriesTitle", { origin: originWord(sel.origin) })} count={entries.length} more={more} onClose={() => setPick(null)}>
          {entries.map((e, i) => (
            <li key={`${e.segment_id}-${e.revision}-${i}`}>
              <span className="fo-tl-time">{e.at ? formatDateTime(e.at) : T("insight.origin.noHistory")}</span>
              <span className="fo-dd-sample">“{e.sample}”</span>
              <span className="fo-muted">{chars(e.chars)}{e.revision ? ` · ${T("insight.version", { n: e.revision })}` : ""}</span>
              {go.passage ? <button type="button" className="fo-quiet" onClick={() => go.passage!(e.document_id, e.segment_id)}><ArrowRight size={13} aria-hidden="true" />{T("insight.goTo")}</button> : null}
            </li>
          ))}
        </DrillDown>
      ) : null}
    </ChartFrame>
  );
}

function ActivityChart({ api, people, pick, setPick, go }: { api: InsightApi; people: PersonStats[]; pick: Pick; setPick: (p: Pick) => void; go: Go }) {
  const T = useT();
  const days = people.flatMap((p) => p.activity);
  const series = actSeries().filter((x) => days.some((d) => d.kind === x.key));
  const first = days.length ? Math.min(...days.map((d) => d.day)) : 0;
  const last = days.length ? Math.max(...days.map((d) => d.day)) : 0;
  // Long projects: a column per week.
  const step = (last - first) / DAY > 60 ? 7 * DAY : DAY;
  const bucketOf = (d: number) => first + Math.floor((d - first) / step) * step;
  const buckets = useMemo(() => {
    const m = new Map<number, Record<string, number>>();
    if (days.length) for (let b = first; b <= last; b += step) m.set(b, {});
    for (const d of days) {
      const v = m.get(bucketOf(d.day)) ?? {};
      v[d.kind] = (v[d.kind] ?? 0) + d.events;
      m.set(bucketOf(d.day), v);
    }
    return [...m.entries()].sort((a, b) => a[0] - b[0]).map(([key, values]) => ({ key, values }));
  }, [people]); // eslint-disable-line react-hooks/exhaustive-deps
  const label = (k: number) => formatDate(k, { month: "short", day: "numeric", timeZone: "UTC" });
  const totals = ACTIVITY_KINDS.map((k) => [k, days.filter((d) => d.kind === k).reduce((a, d) => a + d.events, 0)] as const);
  const summary = T("insight.act.summary", { days: buckets.length }) + " " + totals.filter(([, v]) => v > 0).map(([k, v]) => `${T("insight.activity", { kind: k })}: ${formatNumber(v)}`).join("; ") + ".";
  const sel = pick?.chart === "activity" ? pick : null;
  const [entries, setEntries] = useState<{ list: (RecordEntry & { who: string })[]; more: number } | null>(null);
  useEffect(() => {
    if (!sel) { setEntries(null); return; }
    let live = true;
    const daysIn = step === DAY ? [sel.bucket] : Array.from({ length: 7 }, (_, i) => sel.bucket + i * DAY);
    Promise.all(people.flatMap((p) => daysIn.map((d) => api.entries(p.key, sel.kind, d).then((r) => ({ ...r, who: personName(p) })))))
      .then((rs) => { if (live) setEntries({ list: rs.flatMap((r) => r.entries.map((e) => ({ ...e, who: r.who }))).sort((a, b) => a.n - b.n), more: rs.reduce((a, r) => a + r.more, 0) }); },
        () => { if (live) setEntries({ list: [], more: 0 }); });
    return () => { live = false; };
  }, [sel?.bucket, sel?.kind, people]); // eslint-disable-line react-hooks/exhaustive-deps
  const rows: BarRow[] = buckets.map((b) => ({ key: String(b.key), label: label(b.key), values: b.values }));
  return (
    <ChartFrame title={T("insight.act.title")} summary={summary} series={series}
      actions={<InfoTip title={T("insight.act.title")} text={T("insight.act.tip")} anchor="statistics-activity" />}
      table={<SeriesTable caption={T("insight.act.caption")} rowHead={step === DAY ? T("insight.act.day") : T("insight.act.week")} rows={rows} series={series} unit={(v) => formatNumber(v)} />}>
      <ColumnsOverTime buckets={buckets} series={series} bucketLabel={label} selected={sel ? { bucket: sel.bucket, series: sel.kind } : null}
        onPick={(b, k) => setPick(sel && sel.bucket === b && sel.kind === k ? null : { chart: "activity", bucket: b, kind: k as ActivityKind })} />
      <p className="fo-muted">{T("insight.act.note")}</p>
      {sel ? (
        <DrillDown title={T("insight.act.entriesTitle", { kind: sel.kind, when: label(sel.bucket) })} count={entries?.list.length ?? 0} more={entries?.more ?? 0} onClose={() => setPick(null)} loading={!entries}>
          {(entries?.list ?? []).map((e) => (
            <li key={e.n}>
              <span className="fo-tl-time">{formatDateTime(e.at)}</span>
              <code className="fo-dd-type">{e.event_type}</code>
              <span className="fo-muted">{T("insight.act.eventN", { n: e.n })}{people.length > 1 ? ` · ${e.who}` : ""}</span>
              {e.document_id && e.segment_id && go.passage ? <button type="button" className="fo-quiet" onClick={() => go.passage!(e.document_id!, e.segment_id!)}><ArrowRight size={13} aria-hidden="true" />{T("insight.goTo")}</button>
                : e.asset_id && go.source ? <button type="button" className="fo-quiet" onClick={() => go.source!(e.asset_id!)}><BookOpen size={13} aria-hidden="true" />{T("insight.openSource")}</button> : null}
            </li>
          ))}
        </DrillDown>
      ) : null}
    </ChartFrame>
  );
}

function Pastes({ people, go }: { people: PersonStats[]; go: Go }) {
  const T = useT();
  const all = people.flatMap((p) => p.pastes.map((x) => ({ ...x, who: personName(p) }))).sort((a, b) => a.at - b.at);
  const more = people.reduce((a, p) => a + p.pastes_more, 0);
  const byKind = (["pasted", "quoted", "copied_within", "combined", "file_imported"] as const).map((k) => ({ key: k, label: T("insight.paste.kind", { kind: k }), count: all.filter((x) => x.kind === k).length }));
  return (
    <section className="fo-chart" aria-labelledby="fo-pastes-h">
      <div className="fo-chart-head"><h4 id="fo-pastes-h">{T("insight.paste.title")}</h4><span className="fo-grow" />
        <InfoTip title={T("insight.paste.title")} text={T("insight.paste.tip")} anchor="statistics-pastes" /></div>
      {all.length === 0 ? <p className="fo-muted"><ClipboardPaste size={14} aria-hidden="true" /> {T("insight.paste.none")}</p> : <>
        <CountBars items={byKind.filter((k) => k.count > 0)} />
        <div className="fo-chart-tablewrap">
          <table className="fo-table">
            <caption className="fo-muted">{T("insight.paste.caption", { count: all.length })}</caption>
            <thead><tr><th scope="col">{T("insight.when")}</th><th scope="col">{T("insight.paste.what")}</th>{people.length > 1 ? <th scope="col">{T("insight.stats.person")}</th> : null}<th scope="col">{T("insight.paste.from")}</th><th scope="col">{T("insight.paste.size")}</th><th scope="col"><span className="fo-sr">{T("insight.goTo")}</span></th></tr></thead>
            <tbody>
              {all.map((x, i) => (
                <tr key={`${x.at}-${i}`}>
                  <td>{formatDateTime(x.at)}</td>
                  <td>{T("insight.paste.kind", { kind: x.kind })}</td>
                  {people.length > 1 ? <td>{x.who}</td> : null}
                  <td className="fo-dd-sample">{x.label ?? (x.kind === "pasted" ? T("insight.paste.noAddress") : "")}</td>
                  <td>{x.kind === "file_imported" ? "" : chars(x.inserted)}</td>
                  <td>
                    {x.segment_id && x.document_id && go.passage ? <button type="button" className="fo-quiet" onClick={() => go.passage!(x.document_id!, x.segment_id!)}><ArrowRight size={13} aria-hidden="true" />{T("insight.goTo")}</button>
                      : x.kind === "file_imported" && x.record_id && go.source ? <button type="button" className="fo-quiet" onClick={() => go.source!(x.record_id!)}><FileText size={13} aria-hidden="true" />{T("insight.openSource")}</button> : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
        {more ? <p className="fo-muted">{T("insight.more", { count: more })}</p> : null}
      </>}
    </section>
  );
}

function Reading({ people, go }: { people: PersonStats[]; go: Go }) {
  const T = useT();
  const [shown, setShown] = useState<string | null>(null);
  const sum = (f: (p: PersonStats) => number) => people.reduce((a, p) => a + f(p), 0);
  const hl = new Map<string, number>();
  const ev = new Map<string, number>();
  for (const p of people) {
    for (const h of p.reading.highlights) hl.set(h.colour, (hl.get(h.colour) ?? 0) + h.count);
    for (const e of p.reading.evidence) ev.set(e.colour, (ev.get(e.colour) ?? 0) + e.count);
  }
  const moments = people.flatMap((p) => p.reading.moments.map((m) => ({ ...m, who: personName(p) }))).sort((a, b) => a.at - b.at);
  const figures: [string, number][] = [
    [T("insight.read.sources"), sum((p) => p.reading.sources_opened)], [T("insight.read.opened"), sum((p) => p.reading.times_opened)],
    [T("insight.read.pages"), sum((p) => p.reading.pages_viewed)], [T("insight.read.notes"), sum((p) => p.reading.notes)],
    [T("insight.read.removed"), sum((p) => p.reading.highlights_removed)],
  ];
  const filtered = shown ? moments.filter((m) => m.action === shown || m.colour === shown || m.evidence_kind === shown) : [];
  return (
    <section className="fo-chart" aria-labelledby="fo-reading-h">
      <div className="fo-chart-head"><h4 id="fo-reading-h">{T("insight.read.title")}</h4><span className="fo-grow" />
        <InfoTip title={T("insight.read.title")} text={T("insight.read.tip")} anchor="statistics-reading" /></div>
      <dl className="fo-stats-figures">{figures.map(([k, v]) => <div key={k}><dt>{k}</dt><dd>{formatNumber(v)}</dd></div>)}</dl>
      <div className="fo-stats-two">
        <div>
          <h5>{T("insight.read.highlights")}</h5>
          {hl.size ? <CountBars onPick={(k) => setShown(shown === k ? null : k)} items={[...hl].map(([c, n]) => ({ key: c, label: T("srcmgr.meaningDefault", { key: MEANING[c] ?? "definition" }), count: n, colour: `var(--fo-mark-${c})` }))} />
            : <p className="fo-muted">{T("insight.read.noHighlights")}</p>}
        </div>
        <div>
          <h5>{T("insight.read.evidence")}</h5>
          {ev.size ? <CountBars onPick={(k) => setShown(shown === k ? null : k)} items={[...ev].map(([k, n]) => ({ key: k, label: T("common.evidenceKind", { kind: k }), count: n }))} />
            : <p className="fo-muted">{T("insight.read.noEvidence")}</p>}
        </div>
      </div>
      <div className="fo-stats-who" role="group" aria-label={T("insight.read.showMoments")}>
        {(["opened", "page_viewed", "highlighted", "noted", "evidence_taken"] as const).map((a) => (
          <button key={a} type="button" className="fo-quiet" aria-pressed={shown === a} onClick={() => setShown(shown === a ? null : a)}>{T("insight.read.action", { action: a })}</button>
        ))}
      </div>
      {shown ? (
        <DrillDown title={T("insight.read.entriesTitle")} count={filtered.length} more={0} onClose={() => setShown(null)}>
          {filtered.map((m, i) => (
            <li key={`${m.at}-${i}`}>
              <span className="fo-tl-time">{formatDateTime(m.at)}</span>
              <span>{T("insight.read.action", { action: m.action })}{m.page ? ` · ${T("insight.read.page", { page: m.page })}` : ""}</span>
              <span className="fo-dd-sample">{m.label}</span>
              {people.length > 1 ? <span className="fo-muted">{m.who}</span> : null}
              {m.asset_id && go.source ? <button type="button" className="fo-quiet" onClick={() => go.source!(m.asset_id!)}><BookOpen size={13} aria-hidden="true" />{T("insight.openSource")}</button> : null}
            </li>
          ))}
        </DrillDown>
      ) : null}
    </section>
  );
}

/** The record entries behind a chart's mark. */
export function DrillDown({ title, count, more, onClose, loading, children }: { title: string; count: number; more: number; onClose: () => void; loading?: boolean; children: ReactNode }) {
  const T = useT();
  return (
    <div className="fo-drill" role="region" aria-label={title}>
      <div className="fo-chart-head"><h5>{title}</h5><span className="fo-muted" role="status">{loading ? T("insight.reading") : T("insight.entries", { count })}</span><span className="fo-grow" />
        <button type="button" className="fo-quiet" onClick={onClose}>{T("insight.close")}</button></div>
      {count ? <ol className="fo-tl">{children}</ol> : null}
      {more ? <p className="fo-muted">{T("insight.more", { count: more })}</p> : null}
    </div>
  );
}

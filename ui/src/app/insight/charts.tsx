// Folio's own charts (ADR-0071): SVG drawn here, Folio tokens only, every one with a legend,
// direct labels where they fit, a screen-reader summary, a keyboard path to every mark (Tab to a
// mark, Enter shows the entries behind it) and a table that shows the same figures. Counts only:
// never a percentage of anything, never a score.
import { useId, useState, type KeyboardEvent, type ReactNode } from "react";
import { Table2, ChartColumn } from "lucide-react";
import { formatNumber, t, useT } from "../../i18n/index.ts";

export interface Series { key: string; label: string; colour: string; hatch?: boolean }
export interface BarRow { key: string; label: string; values: Record<string, number> }

const n = (v: number) => formatNumber(v);

/** Choose a mark with Enter or Space as a click. */
function keys(run: () => void) {
  return (e: KeyboardEvent) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); run(); } };
}

/** The pattern used for "unclassified" and "mixed": seen without colour, in print and forced colours. */
export function HatchDefs({ id }: { id: string }) {
  return (
    <defs>
      <pattern id={id} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
        <rect width="6" height="6" fill="var(--fo-sunken)" />
        <line x1="0" y1="0" x2="0" y2="6" stroke="var(--fo-line-strong)" strokeWidth="2" />
      </pattern>
    </defs>
  );
}

function Legend({ series }: { series: Series[] }) {
  const hatch = useId().replace(/:/g, "");
  return (
    <ul className="fo-chart-legend" aria-hidden="true">
      {series.map((s) => (
        <li key={s.key}>
          <svg width="12" height="12" focusable="false"><HatchDefs id={`${hatch}${s.key}`} />
            <rect width="12" height="12" rx="3" fill={s.hatch ? `url(#${hatch}${s.key})` : s.colour} stroke="var(--fo-line-strong)" strokeWidth={s.hatch ? 1 : 0} /></svg>
          {s.label}
        </li>
      ))}
    </ul>
  );
}

/** A chart with its title, summary, legend and a Chart/Table switch. */
export function ChartFrame({ title, summary, series, table, children, actions }: {
  title: string; summary: string; series?: Series[]; table: ReactNode; children: ReactNode; actions?: ReactNode;
}) {
  const T = useT();
  const [asTable, setAsTable] = useState(false);
  const head = useId();
  return (
    <figure className="fo-chart" aria-labelledby={head}>
      <div className="fo-chart-head">
        <h4 id={head}>{title}</h4>
        <span className="fo-grow" />
        {actions}
        <button type="button" className="fo-quiet" aria-pressed={asTable} onClick={() => setAsTable(!asTable)}>
          {asTable ? <ChartColumn size={14} aria-hidden="true" /> : <Table2 size={14} aria-hidden="true" />}{asTable ? T("insight.chart.asChart") : T("insight.chart.asTable")}
        </button>
      </div>
      <p className="fo-sr">{summary}</p>
      {asTable ? table : <>{series && series.length > 1 ? <Legend series={series} /> : null}{children}</>}
    </figure>
  );
}

/** Horizontal stacked bars, one per row (a person, or all), segments in the series' fixed order.
 *  Each segment is a focusable mark; choosing one shows its entries. */
export function StackedBars({ rows, series, unit, onPick, selected }: {
  rows: BarRow[]; series: Series[]; unit: (v: number) => string;
  onPick?: (row: string, series: string) => void; selected?: { row: string; series: string } | null;
}) {
  const hatch = useId().replace(/:/g, "");
  const max = Math.max(1, ...rows.map((r) => series.reduce((a, s) => a + (r.values[s.key] ?? 0), 0)));
  const W = 1000, H = 26;
  return (
    <div className="fo-stacked">
      {rows.map((r) => {
        const total = series.reduce((a, s) => a + (r.values[s.key] ?? 0), 0);
        let x = 0;
        return (
          <div key={r.key} className="fo-stacked-row">
            <span className="fo-stacked-label">{r.label}</span>
            <svg className="fo-stacked-bar" viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" role="group" aria-label={t("insight.chart.rowLabel", { row: r.label, total: unit(total) })}>
              <HatchDefs id={hatch} />
              <rect x="0" y="0" width={W} height={H} rx="4" fill="var(--fo-sunken)" />
              {series.map((s) => {
                const v = r.values[s.key] ?? 0;
                if (v <= 0) return null;
                const w = Math.max(3, (v / max) * W);
                const x0 = x;
                x += w;
                const sel = selected?.row === r.key && selected.series === s.key;
                const label = t("insight.chart.segLabel", { series: s.label, value: unit(v) });
                return (
                  <g key={s.key}>
                    <rect className="fo-mark" x={x0} y="0" width={Math.max(1, w - 2)} height={H} rx="4"
                      fill={s.hatch ? `url(#${hatch})` : s.colour} stroke={sel ? "var(--fo-focus)" : s.hatch ? "var(--fo-line-strong)" : "none"} strokeWidth={sel ? 4 : 1}
                      tabIndex={onPick ? 0 : -1} role={onPick ? "button" : "img"} aria-label={label} aria-pressed={onPick ? sel : undefined}
                      onClick={onPick ? () => onPick(r.key, s.key) : undefined} onKeyDown={onPick ? keys(() => onPick(r.key, s.key)) : undefined}>
                      <title>{label}</title>
                    </rect>
                  </g>
                );
              })}
            </svg>
            <span className="fo-stacked-total">{unit(total)}</span>
          </div>
        );
      })}
    </div>
  );
}

/** Columns per day (or week), stacked by kind, on one axis of counts. */
export function ColumnsOverTime({ buckets, series, onPick, bucketLabel, selected }: {
  buckets: { key: number; values: Record<string, number> }[]; series: Series[];
  onPick?: (bucket: number, series: string) => void; bucketLabel: (k: number) => string; selected?: { bucket: number; series: string } | null;
}) {
  const T = useT();
  const max = Math.max(1, ...buckets.map((b) => series.reduce((a, s) => a + (b.values[s.key] ?? 0), 0)));
  const colW = 22, gap = 4, H = 140, padL = 34, padB = 22;
  const W = padL + buckets.length * (colW + gap) + 8;
  const ticks = [0, Math.round(max / 2), max].filter((v, i, a) => a.indexOf(v) === i);
  if (!buckets.length) return <p className="fo-muted">{T("insight.chart.noActivity")}</p>;
  return (
    <div className="fo-columns" tabIndex={-1}>
      <svg viewBox={`0 0 ${W} ${H + padB}`} width={W} height={H + padB} role="group" aria-label={T("insight.chart.columnsLabel", { count: buckets.length })}>
        {ticks.map((v) => {
          const y = H - (v / max) * (H - 8);
          return <g key={v} aria-hidden="true"><line x1={padL} x2={W} y1={y} y2={y} stroke="var(--fo-line-faint)" />
            <text x={padL - 6} y={y + 4} textAnchor="end" className="fo-chart-tick">{n(v)}</text></g>;
        })}
        {buckets.map((b, i) => {
          let y = H;
          const x = padL + 4 + i * (colW + gap);
          return (
            <g key={b.key}>
              {series.map((s) => {
                const v = b.values[s.key] ?? 0;
                if (!v) return null;
                const h = Math.max(2, (v / max) * (H - 8));
                y -= h;
                const sel = selected?.bucket === b.key && selected.series === s.key;
                const label = t("insight.chart.colLabel", { when: bucketLabel(b.key), series: s.label, count: v });
                return (
                  <rect key={s.key} className="fo-mark" x={x} y={y + 1} width={colW} height={Math.max(1, h - 2)} rx="3" fill={s.colour}
                    stroke={sel ? "var(--fo-focus)" : "none"} strokeWidth={3}
                    tabIndex={onPick ? 0 : -1} role={onPick ? "button" : "img"} aria-label={label} aria-pressed={onPick ? sel : undefined}
                    onClick={onPick ? () => onPick(b.key, s.key) : undefined} onKeyDown={onPick ? keys(() => onPick(b.key, s.key)) : undefined}>
                    <title>{label}</title>
                  </rect>
                );
              })}
              {(i === 0 || i === buckets.length - 1 || i % Math.max(1, Math.ceil(buckets.length / 8)) === 0)
                ? <text x={x + colW / 2} y={H + 15} textAnchor="middle" className="fo-chart-tick" aria-hidden="true">{bucketLabel(b.key)}</text> : null}
            </g>
          );
        })}
        <line x1={padL} x2={W} y1={H} y2={H} stroke="var(--fo-line-strong)" aria-hidden="true" />
      </svg>
    </div>
  );
}

/** A short list of counts as bars (highlights by meaning, evidence by kind). */
export function CountBars({ items, onPick }: { items: { key: string; label: string; count: number; colour?: string }[]; onPick?: (key: string) => void }) {
  const max = Math.max(1, ...items.map((i) => i.count));
  return (
    <ul className="fo-countbars">
      {items.map((i) => (
        <li key={i.key}>
          <span className="fo-countbars-label">{i.label}</span>
          <svg viewBox="0 0 100 10" preserveAspectRatio="none" className="fo-countbars-bar" aria-hidden="true" focusable="false">
            <rect width="100" height="10" rx="3" fill="var(--fo-sunken)" />
            <rect width={Math.max(2, (i.count / max) * 100)} height="10" rx="3" fill={i.colour ?? "var(--fo-accent)"} />
          </svg>
          {onPick ? <button type="button" className="fo-quiet fo-countbars-n" onClick={() => onPick(i.key)} aria-label={t("insight.chart.segLabel", { series: i.label, value: n(i.count) })}>{n(i.count)}</button>
            : <span className="fo-countbars-n">{n(i.count)}</span>}
        </li>
      ))}
    </ul>
  );
}

/** A table of rows × series, with totals, for any chart. */
export function SeriesTable({ caption, rowHead, rows, series, unit }: { caption: string; rowHead: string; rows: BarRow[]; series: Series[]; unit: (v: number) => string }) {
  const T = useT();
  const shown = series.filter((s) => rows.some((r) => (r.values[s.key] ?? 0) > 0));
  return (
    <div className="fo-chart-tablewrap">
      <table className="fo-table">
        <caption className="fo-muted">{caption}</caption>
        <thead><tr><th scope="col">{rowHead}</th>{shown.map((s) => <th key={s.key} scope="col">{s.label}</th>)}<th scope="col">{T("insight.chart.total")}</th></tr></thead>
        <tbody>
          {rows.map((r) => (
            <tr key={r.key}><th scope="row">{r.label}</th>{shown.map((s) => <td key={s.key}>{unit(r.values[s.key] ?? 0)}</td>)}
              <td>{unit(shown.reduce((a, s) => a + (r.values[s.key] ?? 0), 0))}</td></tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

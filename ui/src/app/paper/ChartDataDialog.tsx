// Chart data (ADR-0077), as Word's "Select Data" for a chart: which column gives the categories or
// x values, which columns are series, the kind of chart, the titles and the alt text, with a live
// preview drawn exactly as the paper and the exports draw it. The table stays the data origin:
// numbers are changed in the table, never here. Applying sets the chart's attributes only (one
// undo step, recorded as formatting).
//
// Alt text is required. Folio offers a suggestion written from the data, shown apart as a
// suggestion; it goes into the alt text only when the student chooses "Use this" (and can then
// edit it) — never silently.
import { useEffect, useMemo, useState } from "react";
import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import { Lightbulb } from "lucide-react";
import { CHART_KINDS, cellNumber, chartSvg, findTable, pieSlices, percent, readChart, tableCells, type ChartData, type ChartKind } from "./chart.ts";
import { KIND_ICONS, chartStorage } from "./ChartView.tsx";
import { FigureModal } from "./FigureDialogs.tsx";
import { t as tt, useT } from "../../i18n/index.ts";

type T = typeof tt;

/** A suggested alt text written from the chart's data, in the window's language. Only ever shown
 *  as a suggestion for the student to use or not. */
export function suggestAlt(d: ChartData, t: T): string {
  const kind = t(`mathsci.chart.${d.kind}`);
  const x = d.xLabel || t("mathsci.chart.sugg.row");
  if (d.kind === "pie") {
    const first = d.series[0]!;
    const parts = pieSlices(d).slices.slice(0, 6).map((s) => `${s.category} ${percent(s.tenths)}`).join(", ");
    return t("mathsci.chart.sugg.pie", { kind, series: first.name, x, parts });
  }
  const series = d.series.map((s) => s.name).join(", ");
  if (d.kind === "scatter") return t("mathsci.chart.sugg.scatter", { kind, series, x, n: d.xs.filter((v) => v !== null).length });
  const first = d.series[0]!;
  let max = -Infinity; let min = Infinity; let maxCat = ""; let minCat = "";
  first.values.forEach((v, i) => {
    if (v === null) return;
    if (v > max) { max = v; maxCat = d.categories[i] ?? ""; }
    if (v < min) { min = v; minCat = d.categories[i] ?? ""; }
  });
  if (!Number.isFinite(max)) return t("mathsci.chart.sugg.scatter", { kind, series, x, n: d.categories.length });
  return t("mathsci.chart.sugg.trend", { kind, series, x, n: d.categories.length, first: first.name, maxCat, max: String(max), minCat, min: String(min) });
}

interface Draft {
  kind: ChartKind; xColumn: number; series: number[]; figureTitle: string; xLabel: string; yLabel: string;
  alt: string; dataTable: boolean; patterns: boolean;
}

/** Columns with a number in some data row (the series a chart takes when none are chosen). */
function numericColumns(rows: string[][], header: boolean, xColumn: number): number[] {
  const cols = Math.max(0, ...rows.map((r) => r.length));
  const named = header || (rows[0] ?? []).some((c, i) => i !== xColumn && c !== "" && cellNumber(c) === null);
  const first = named ? 1 : 0;
  return Array.from({ length: cols }, (_, c) => c).filter((c) => c !== xColumn && rows.slice(first).some((r) => cellNumber(r[c] ?? "") !== null));
}

export function ChartDataDialog({ editor, pos, focus, onClose }: { editor: Editor; pos: number; focus?: "alt" | undefined; onClose: () => void }) {
  const t = useT();
  const node = editor.state.doc.nodeAt(pos);
  const attrs = (node?.attrs ?? {}) as Record<string, unknown>;
  const table = findTable(editor.state.doc, (attrs.table as string | null) ?? null);
  const cells = useMemo(() => (table ? tableCells(table) : { rows: [] as string[][], header: false }), [table]);
  const cols = Math.max(0, ...cells.rows.map((r) => r.length));
  const x0 = typeof attrs.xColumn === "number" && attrs.xColumn < cols ? attrs.xColumn : 0;
  // Column names as the chart reads them: the header row (header cells, or words where the other
  // cells hold numbers), else "Column n".
  const named = cells.header || (cells.rows[0] ?? []).some((c, i) => i !== x0 && c !== "" && cellNumber(c) === null);
  const colName = (c: number) => (named && cells.rows[0]?.[c]) || t("mathsci.chart.columnN", { n: c + 1 });
  const [d, setD] = useState<Draft>(() => ({
    kind: (CHART_KINDS as string[]).includes(String(attrs.kind)) ? (attrs.kind as ChartKind) : "bar",
    xColumn: x0,
    series: Array.isArray(attrs.series) && attrs.series.length ? (attrs.series as number[]) : numericColumns(cells.rows, cells.header, x0),
    figureTitle: String(attrs.figureTitle ?? ""), xLabel: String(attrs.xLabel ?? ""), yLabel: String(attrs.yLabel ?? ""),
    alt: String(attrs.alt ?? ""), dataTable: attrs.dataTable === true, patterns: attrs.patterns !== false,
  }));
  const set = (p: Partial<Draft>) => setD((o) => ({ ...o, ...p }));
  const pie = d.kind === "pie";
  const chosen = d.series.filter((c) => c !== d.xColumn && c < cols);
  const data = useMemo(() => readChart({ kind: d.kind, xColumn: d.xColumn, series: pie ? chosen.slice(0, 1) : chosen, xLabel: d.xLabel, yLabel: d.yLabel, patterns: d.patterns }, cells.rows, cells.header),
    [d, cells, chosen, pie]);
  const svg = data && chosen.length ? chartSvg(data, d.alt || d.figureTitle || t("mathsci.chart.chart")) : null;
  const suggestion = data && chosen.length ? suggestAlt(data, t) : "";
  useEffect(() => {
    if (focus === "alt") document.getElementById("fo-chart-alt")?.focus();
  }, [focus]);
  const close = () => {
    onClose();
    if (editor.state.doc.nodeAt(pos)?.type.name === "chart") editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, pos)));
    editor.view.focus();
  };
  const altEmpty = !d.alt.trim();
  const ok = !altEmpty && chosen.length > 0;
  const apply = () => {
    if (!ok || editor.state.doc.nodeAt(pos)?.type.name !== "chart") return;
    const auto = numericColumns(cells.rows, cells.header, d.xColumn);
    const series = pie ? chosen.slice(0, 1) : chosen;
    const sameAsAuto = !pie && attrs.series == null && series.length === auto.length && series.every((c, i) => c === auto[i]);
    const next: Record<string, unknown> = {
      kind: d.kind, xColumn: d.xColumn === 0 && attrs.xColumn == null ? null : d.xColumn, series: sameAsAuto ? null : series,
      figureTitle: d.figureTitle.trim().slice(0, 500) || null, xLabel: d.xLabel.trim().slice(0, 200) || null, yLabel: d.yLabel.trim().slice(0, 200) || null,
      alt: d.alt.trim().slice(0, 1000), dataTable: d.dataTable || null, patterns: d.patterns ? null : false,
    };
    // Attribute steps only: a formatting change, one undo step.
    const tr = editor.state.tr;
    for (const [k, v] of Object.entries(next)) if (JSON.stringify(attrs[k] ?? null) !== JSON.stringify(v)) tr.setNodeAttribute(pos, k, v);
    if (tr.docChanged) editor.view.dispatch(tr);
    close();
  };
  const toggleSeries = (c: number, on: boolean) => set({ series: pie ? [c] : on ? [...d.series.filter((x) => x !== c), c].sort((a, b) => a - b) : d.series.filter((x) => x !== c) });
  const across = d.kind === "stackedBar";
  const pieSkip = pie && data ? pieSlices(data).skipped : 0;
  return (
    <FigureModal id="fo-chart-data-h" title={t("mathsci.chart.data")} info={t("mathsci.chart.dataInfo")} anchor="chart-data" onClose={close} onSubmit={apply} wide
      actions={<>
        <button type="button" className="fo-secondary" onClick={close}>{t("insert.dialog.cancel")}</button>
        <button type="submit" className="fo-primary" disabled={!ok}>{t("mathsci.chart.apply")}</button>
      </>}>
      <div className="fo-chart-dialog">
        <div className="fo-chart-dialog-fields">
          <fieldset className="fo-chart-dialog-kinds">
            <legend>{t("mathsci.chart.kind")}</legend>
            {CHART_KINDS.map((k) => {
              const Icon = KIND_ICONS[k];
              return (
                <label key={k} className={k === d.kind ? "is-on" : undefined} data-tip={t(`mathsci.chart.${k}`)}>
                  <input type="radio" name="fo-chart-kind" value={k} checked={k === d.kind} onChange={() => set({ kind: k, series: k === "pie" ? chosen.slice(0, 1) : d.series })}
                    aria-label={t(`mathsci.chart.${k}`)} />
                  <Icon size={18} aria-hidden="true" focusable="false" />
                </label>
              );
            })}
          </fieldset>
          <label className="fo-field"><span>{t("mathsci.chart.xColumn")}</span>
            <select value={d.xColumn} onChange={(e) => { const x = Number(e.target.value); set({ xColumn: x, series: d.series.filter((c) => c !== x) }); }}>
              {Array.from({ length: cols }, (_, c) => <option key={c} value={c}>{colName(c)}</option>)}
            </select>
          </label>
          <fieldset className="fo-chart-dialog-series">
            <legend>{pie ? t("mathsci.chart.pieSeries") : t("mathsci.chart.seriesLegend")}</legend>
            {Array.from({ length: cols }, (_, c) => c).filter((c) => c !== d.xColumn).map((c) => (
              <label key={c}>
                <input type={pie ? "radio" : "checkbox"} name="fo-chart-series" checked={chosen.includes(c) && (!pie || chosen[0] === c)} onChange={(e) => toggleSeries(c, e.target.checked)} />
                <span>{colName(c)}</span>
              </label>
            ))}
            {chosen.length ? null : <p className="fo-field-need" role="status">{t("mathsci.chart.noSeries")}</p>}
          </fieldset>
          <label className="fo-field"><span>{t("mathsci.chart.title")}</span>
            <input value={d.figureTitle} maxLength={500} placeholder={t("mathsci.chart.titlePlaceholder")} onChange={(e) => set({ figureTitle: e.target.value })} /></label>
          <label className="fo-field"><span>{t("mathsci.chart.alt")}</span>
            <textarea id="fo-chart-alt" value={d.alt} rows={2} maxLength={1000} onChange={(e) => set({ alt: e.target.value })}
              aria-invalid={altEmpty} aria-describedby="fo-chart-alt-help" /></label>
          {/* The suggestion sits right under the field, compact, so it is seen without scrolling. */}
          {suggestion && suggestion !== d.alt.trim() ? (
            <div className="fo-chart-suggestion" role="group" aria-label={t("mathsci.chart.suggestion")}>
              <Lightbulb size={14} aria-hidden="true" focusable="false" />
              <span className="fo-chart-suggestion-text">{suggestion}</span>
              <button type="button" className="fo-secondary" onClick={() => set({ alt: suggestion })}>{t("mathsci.chart.useSuggestion")}</button>
              <span className="fo-chart-suggestion-note">{t("mathsci.chart.suggestion")}</span>
            </div>
          ) : null}
          <p id="fo-chart-alt-help" className={altEmpty ? "fo-field-need" : "fo-muted"}>{t("mathsci.chart.altHelp")}</p>
        </div>
        <div className="fo-chart-dialog-side">
          <div className="fo-chart-dialog-preview" aria-live="polite">
            <span className="fo-label">{t("mathsci.chart.preview")}</span>
            {svg ? <div className="fo-chart-svg" dangerouslySetInnerHTML={{ __html: svg }} /> : <p className="fo-muted">{t("mathsci.chart.noNumbers")}</p>}
            {pie && data && d.series.length > 1 ? <p className="fo-muted">{t("mathsci.chart.pieOne", { name: data.series[0]!.name })}</p> : null}
            {pieSkip ? <p className="fo-muted">{t("mathsci.chart.pieSkipped", { n: pieSkip })}</p> : null}
          </div>
          {pie ? null : (
            <div className="fo-chart-dialog-axes">
              <label className="fo-field"><span>{across ? t("mathsci.chart.yLabel") : t("mathsci.chart.xLabel")}</span>
                <input value={d.xLabel} maxLength={200} onChange={(e) => set({ xLabel: e.target.value })} /></label>
              <label className="fo-field"><span>{across ? t("mathsci.chart.xLabel") : t("mathsci.chart.yLabel")}</span>
                <input value={d.yLabel} maxLength={200} onChange={(e) => set({ yLabel: e.target.value })} /></label>
            </div>
          )}
          <label className="fo-check"><input type="checkbox" checked={d.dataTable} onChange={(e) => set({ dataTable: e.target.checked })} /> <span>{t("mathsci.chart.dataTable")}</span></label>
          <label className="fo-check"><input type="checkbox" checked={d.patterns} onChange={(e) => set({ patterns: e.target.checked })} /> <span>{t("mathsci.chart.patterns")}</span></label>
        </div>
      </div>
    </FigureModal>
  );
}

/** Mounted once beside the paper: opens Chart data when a chart's button, the Chart tab or the
 *  palette asks (through the chart extension's storage). */
export function ChartDataHost({ editor }: { editor: Editor }) {
  const [open, setOpen] = useState<{ pos: number; focus?: "alt" | undefined } | null>(null);
  useEffect(() => {
    const s = chartStorage(editor);
    s.editChart = (pos, focus) => { if (editor.state.doc.nodeAt(pos)?.type.name === "chart") setOpen({ pos, focus }); };
    return () => { s.editChart = () => {}; };
  }, [editor]);
  return open ? <ChartDataDialog key={open.pos} editor={editor} pos={open.pos} focus={open.focus} onClose={() => setOpen(null)} /> : null;
}

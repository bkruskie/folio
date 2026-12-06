// A chart made from a table of the paper (ADR-0075, ADR-0077): the `chart` node names its table by
// passage id and is drawn here as SVG from the table's current cells, so editing the table redraws
// the chart. It is a figure (numbered with the pictures, listed in the list of figures), with a
// title, the kind (bar, stacked column, stacked bar, line, scatter, pie), axis titles, alt text
// (required: flagged until the student writes it in Chart data), an optional data table for
// screen readers and a note naming its table. Exports draw the same chart
// (crates/export/src/chart.rs).
import { useMemo } from "react";
import { Node, mergeAttributes } from "@tiptap/core";
import { NodeViewWrapper, ReactNodeViewRenderer, useEditorState, type NodeViewProps } from "@tiptap/react";
import { BarChart3, ChartBarStacked, ChartColumnStacked, ChartLine, ChartPie, ChartScatter, CircleAlert, TableProperties, Table2 } from "lucide-react";
import { CHART_KINDS, chartSvg, findTable, pieSlices, readChart, tableCells, type ChartData, type ChartKind } from "./chart.ts";
import { targets } from "./layoutExtensions.ts";
import { useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import "./chart.css";

export const KIND_ICONS: Record<ChartKind, typeof BarChart3> = {
  bar: BarChart3, stackedColumn: ChartColumnStacked, stackedBar: ChartBarStacked, line: ChartLine, scatter: ChartScatter, pie: ChartPie,
};

/** The chart extension's storage: opens Chart data on the chart at `pos` (set by ChartDataHost). */
export interface ChartStorage { editChart: (pos: number, focus?: "alt") => void }
export function chartStorage(editor: { storage: unknown }): ChartStorage {
  return (editor.storage as { chart: ChartStorage }).chart;
}

/** The chart's data as a table for screen readers (the optional "data table"). */
function DataTable({ data, name }: { data: ChartData; name: string }) {
  const t = useT();
  const shown = data.kind === "pie" ? data.series.slice(0, 1) : data.series;
  return (
    <table className="fo-sr">
      <caption>{t("mathsci.chart.dataTableCaption", { name })}</caption>
      <thead><tr><th scope="col">{data.xLabel}</th>{shown.map((s, k) => <th key={k} scope="col">{s.name}</th>)}</tr></thead>
      <tbody>{data.categories.map((c, i) => (
        <tr key={i}><th scope="row">{c}</th>{shown.map((s, k) => <td key={k}>{s.values[i] ?? "—"}</td>)}</tr>
      ))}</tbody>
    </table>
  );
}

export const Chart = Node.create({
  name: "chart",
  group: "block",
  atom: true,
  selectable: true,
  draggable: true,
  addStorage(): ChartStorage {
    return { editChart: () => {} };
  },
  addAttributes() {
    const plain = (name: string) => ({ default: null, parseHTML: (el: HTMLElement) => el.getAttribute(`data-${name}`), renderHTML: (a: Record<string, unknown>) => (a[name] != null ? { [`data-${name}`]: String(a[name]) } : {}) });
    return {
      table: plain("table"),
      kind: { default: "bar", parseHTML: (el: HTMLElement) => el.getAttribute("data-kind") ?? "bar", renderHTML: (a: Record<string, unknown>) => ({ "data-kind": a.kind }) },
      figureTitle: plain("figureTitle"),
      xLabel: plain("xLabel"),
      yLabel: plain("yLabel"),
      alt: plain("alt"),
      xColumn: { default: null, parseHTML: (el: HTMLElement) => (el.getAttribute("data-x-column") ? Number(el.getAttribute("data-x-column")) : null), renderHTML: (a: Record<string, unknown>) => (a.xColumn != null ? { "data-x-column": String(a.xColumn) } : {}) },
      series: { default: null, parseHTML: (el: HTMLElement) => el.getAttribute("data-series")?.split(",").map(Number) ?? null, renderHTML: (a: Record<string, unknown>) => (Array.isArray(a.series) ? { "data-series": a.series.join(",") } : {}) },
      // ADR-0077: a data table for screen readers (true or absent); patterns off (false or absent).
      dataTable: { default: null, parseHTML: (el: HTMLElement) => (el.hasAttribute("data-data-table") ? true : null), renderHTML: (a: Record<string, unknown>) => (a.dataTable === true ? { "data-data-table": "" } : {}) },
      patterns: { default: null, parseHTML: (el: HTMLElement) => (el.getAttribute("data-patterns") === "false" ? false : null), renderHTML: (a: Record<string, unknown>) => (a.patterns === false ? { "data-patterns": "false" } : {}) },
    };
  },
  parseHTML() {
    return [{ tag: "figure[data-chart]" }];
  },
  renderHTML({ HTMLAttributes }) {
    return ["figure", mergeAttributes(HTMLAttributes, { "data-chart": "" })];
  },
  renderText({ node }) {
    return `[chart: ${(node.attrs.figureTitle as string | null) ?? ""}]`;
  },
  addNodeView() {
    return ReactNodeViewRenderer(ChartView);
  },
});

function styleOf(editor: NodeViewProps["editor"]): string {
  return (editor.storage as unknown as { crossRef?: { style: string } }).crossRef?.style ?? "apa7";
}

export function ChartView({ node, editor, updateAttributes, selected, getPos }: NodeViewProps) {
  const t = useT();
  const seg = node.attrs.segmentId as string | null;
  const tableSeg = node.attrs.table as string | null;
  // The table's cells and the figure and table numbers: redrawn whenever the paper changes.
  const view = useEditorState({
    editor,
    selector: ({ editor: e }) => {
      const table = findTable(e.state.doc, tableSeg);
      const tg = targets(e.state.doc, styleOf(e));
      return {
        cells: table ? JSON.stringify(tableCells(table)) : null,
        label: tg.find((x) => x.segmentId === seg)?.label ?? "",
        tableLabel: tg.find((x) => x.segmentId === tableSeg)?.label ?? "",
      };
    },
    equalityFn: (a, b) => JSON.stringify(a) === JSON.stringify(b),
  });
  const kind = (node.attrs.kind as ChartKind) ?? "bar";
  const title = (node.attrs.figureTitle as string | null) ?? "";
  const data = useMemo(() => {
    if (!view?.cells) return null;
    const c = JSON.parse(view.cells) as { rows: string[][]; header: boolean };
    return readChart({ kind, xColumn: node.attrs.xColumn as number | null, series: node.attrs.series as number[] | null,
      xLabel: node.attrs.xLabel as string | null, yLabel: node.attrs.yLabel as string | null, patterns: node.attrs.patterns as boolean | null }, c.rows, c.header);
  }, [view?.cells, kind, node.attrs.xColumn, node.attrs.series, node.attrs.xLabel, node.attrs.yLabel, node.attrs.patterns]);
  const name = title || view?.label || t("mathsci.chart.chart");
  const alt = ((node.attrs.alt as string | null) ?? "").trim();
  const svg = useMemo(() => (data ? chartSvg(data, alt || name) : null), [data, alt, name]);
  const open = (focus?: "alt") => {
    const pos = typeof getPos === "function" ? getPos() : null;
    if (typeof pos === "number") chartStorage(editor).editChart(pos, focus);
  };
  const editable = editor.isEditable;
  // An attribute step: recorded as formatting, as the Chart data dialog's changes are.
  const setKind = (k: ChartKind) => {
    const pos = typeof getPos === "function" ? getPos() : null;
    if (typeof pos === "number" && k !== kind) editor.view.dispatch(editor.state.tr.setNodeAttribute(pos, "kind", k));
  };
  const skipped = data?.kind === "pie" ? pieSlices(data).skipped : 0;
  const ieee = ["ieee", "mla9"].includes(styleOf(editor));
  const head = (
    <div className="fo-chart-head" contentEditable={false}>
      <strong>{view?.label}</strong>
      <input className="fo-chart-title" aria-label={t("mathsci.chart.title")} placeholder={t("mathsci.chart.titlePlaceholder")} maxLength={500}
        value={title} onChange={(e) => updateAttributes({ figureTitle: e.target.value || null })} />
    </div>
  );
  return (
    <NodeViewWrapper className={`fo-chart${selected ? " is-selected" : ""}`} data-chart="">
      {ieee ? null : head}
      <div className="fo-chart-tools" contentEditable={false} role="group" aria-label={t("mathsci.chart.tools")}>
        <span className="fo-chart-kinds" role="radiogroup" aria-label={t("mathsci.chart.kind")}>
          {CHART_KINDS.map((k) => {
            const Icon = KIND_ICONS[k];
            return (
              <button key={k} type="button" role="radio" aria-checked={k === kind} className={k === kind ? "is-on" : undefined}
                aria-label={t(`mathsci.chart.${k}`)} data-tip={t(`mathsci.chart.${k}`)} onClick={() => setKind(k)}>
                <Icon size={15} aria-hidden="true" focusable="false" />
              </button>
            );
          })}
        </span>
        {editable ? (
          <button type="button" className="fo-chart-data-btn" data-tip={t("mathsci.chart.dataTip")} onClick={() => open()}>
            <Table2 size={15} aria-hidden="true" focusable="false" /><span>{t("mathsci.chart.data")}</span>
          </button>
        ) : null}
        {!alt && editable ? (
          <button type="button" className="fo-chart-alt-need" data-tip={t("mathsci.chart.altNeededTip")} onClick={() => open("alt")}>
            <CircleAlert size={15} aria-hidden="true" focusable="false" /><span>{t("mathsci.chart.altNeeded")}</span>
          </button>
        ) : null}
        <InfoTip title={t("mathsci.chart.chart")} text={t("mathsci.chart.info")} anchor="charts" />
      </div>
      {svg ? <div className="fo-chart-svg" dangerouslySetInnerHTML={{ __html: svg }} /> : (
        <p className="fo-chart-empty" role="note" contentEditable={false}>
          <TableProperties size={16} aria-hidden="true" focusable="false" /> {view?.cells ? t("mathsci.chart.noNumbers") : t("mathsci.chart.noTable")}
        </p>
      )}
      {data && node.attrs.dataTable === true ? <DataTable data={data} name={name} /> : null}
      {skipped ? <p className="fo-chart-skipped" contentEditable={false}>{t("mathsci.chart.pieSkipped", { n: skipped })}</p> : null}
      {ieee ? head : null}
      {view?.tableLabel ? <p className="fo-chart-note" contentEditable={false}><em>{t("mathsci.chart.note")}</em>{t("mathsci.chart.dataFrom", { table: view.tableLabel })}</p> : null}
    </NodeViewWrapper>
  );
}

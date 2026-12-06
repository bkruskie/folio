// A chart made from a table of the paper (ADR-0073): the `chart` node names its table by passage
// id and is drawn here as SVG from the table's current cells, so editing the table redraws the
// chart. It is a figure (numbered with the pictures, listed in the list of figures), with a
// title, the kind (bar, line, scatter), axis titles and a note naming its table. Exports draw
// the same chart (crates/export/src/chart.rs).
import { useMemo } from "react";
import { Node, mergeAttributes } from "@tiptap/core";
import { NodeViewWrapper, ReactNodeViewRenderer, useEditorState, type NodeViewProps } from "@tiptap/react";
import { BarChart3, ChartLine, ChartScatter, TableProperties } from "lucide-react";
import { CHART_KINDS, chartSvg, findTable, readChart, tableCells, type ChartKind } from "./chart.ts";
import { targets } from "./layoutExtensions.ts";
import { useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import "./chart.css";

export const KIND_ICONS: Record<ChartKind, typeof BarChart3> = { bar: BarChart3, line: ChartLine, scatter: ChartScatter };

export const Chart = Node.create({
  name: "chart",
  group: "block",
  atom: true,
  selectable: true,
  draggable: true,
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

export function ChartView({ node, editor, updateAttributes, selected }: NodeViewProps) {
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
      xLabel: node.attrs.xLabel as string | null, yLabel: node.attrs.yLabel as string | null }, c.rows, c.header);
  }, [view?.cells, kind, node.attrs.xColumn, node.attrs.series, node.attrs.xLabel, node.attrs.yLabel]);
  const name = title || view?.label || t("mathsci.chart.chart");
  const svg = data ? chartSvg(data, (node.attrs.alt as string | null) || name) : null;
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
                aria-label={t(`mathsci.chart.${k}`)} data-tip={t(`mathsci.chart.${k}`)} onClick={() => updateAttributes({ kind: k })}>
                <Icon size={15} aria-hidden="true" focusable="false" />
              </button>
            );
          })}
        </span>
        <InfoTip title={t("mathsci.chart.chart")} text={t("mathsci.chart.info")} anchor="charts" />
        <input aria-label={t("mathsci.chart.xLabel")} placeholder={t("mathsci.chart.xLabel")} maxLength={200}
          value={(node.attrs.xLabel as string | null) ?? ""} onChange={(e) => updateAttributes({ xLabel: e.target.value || null })} />
        <input aria-label={t("mathsci.chart.yLabel")} placeholder={t("mathsci.chart.yLabel")} maxLength={200}
          value={(node.attrs.yLabel as string | null) ?? ""} onChange={(e) => updateAttributes({ yLabel: e.target.value || null })} />
      </div>
      {svg ? <div className="fo-chart-svg" dangerouslySetInnerHTML={{ __html: svg }} /> : (
        <p className="fo-chart-empty" role="note" contentEditable={false}>
          <TableProperties size={16} aria-hidden="true" focusable="false" /> {view?.cells ? t("mathsci.chart.noNumbers") : t("mathsci.chart.noTable")}
        </p>
      )}
      {ieee ? head : null}
      {view?.tableLabel ? <p className="fo-chart-note" contentEditable={false}><em>{t("mathsci.chart.note")}</em>{t("mathsci.chart.dataFrom", { table: view.tableLabel })}</p> : null}
    </NodeViewWrapper>
  );
}

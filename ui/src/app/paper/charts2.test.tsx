// Pie and stacked charts, Chart data, chart accessibility and greyscale (ADR-0077).
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { EditorContent } from "@tiptap/react";
import { NodeSelection } from "@tiptap/pm/state";
import { paperExtensions } from "./Paper.tsx";
import { chartSvg, readChart, tableCells, textureInk, PALETTE } from "./chart.ts";
import { ChartDataDialog, suggestAlt } from "./ChartDataDialog.tsx";
import { chartStorage } from "./ChartView.tsx";
import { pendingOrigins } from "./extensions.ts";
import { contextual } from "../chrome/contextTabs.tsx";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import { t } from "../../i18n/index.ts";
import { chartColors } from "../../tokens/tokens.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});
let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });
const seg = (n: number) => `seg_01a232ba910774afa1d223b5757d${String(n).padStart(4, "0")}`;
const cell = (type: string, text: string): JSONContent => ({ type, content: [{ type: "paragraph", content: text ? [{ type: "text", text }] : [] }] });
const table = (rows: string[][]): JSONContent => ({ type: "table", attrs: { segmentId: seg(1) },
  content: rows.map((r, i) => ({ type: "tableRow", content: r.map((c) => cell(i === 0 ? "tableHeader" : "tableCell", c)) })) });
const ROWS = [["Source", "2010", "2020"], ["Wind", "10", "45"], ["Solar", "2", "30"], ["Gas", "40", "25"]];
function editor(chartAttrs: Record<string, unknown> = {}) {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content: [
    table(ROWS), { type: "chart", attrs: { segmentId: seg(2), table: seg(1), kind: "bar", ...chartAttrs } }, { type: "paragraph", attrs: { segmentId: seg(3) } }] } });
  editors.push(e);
  return e;
}
const chartPos = (e: Editor) => { let at = -1; e.state.doc.descendants((n, p) => { if (n.type.name === "chart") at = p; }); return at; };
const chartAttrs = (e: Editor) => e.state.doc.nodeAt(chartPos(e))!.attrs;

describe("chart kinds and greyscale", () => {
  test("series colours come from the Folio tokens; textures are inked a darker step of the same colour", () => {
    expect(PALETTE).toEqual(chartColors.series);
    expect(textureInk("#ffffff")).toBe("#8c8c8c");
    const d = readChart({ kind: "stackedColumn" }, ROWS, true)!;
    const svg = chartSvg(d, "Energy");
    // The second series wears a texture (a pattern fill), the first is plain.
    expect(svg).toContain(`fill="${PALETTE[0]}"`);
    expect(svg).toMatch(/<pattern id="fo-ch\d+-f47230-1"/);
    expect(svg).toMatch(/fill="url\(#fo-ch\d+-f47230-1\)"/);
    // Without patterns: plain fills only.
    expect(chartSvg(readChart({ kind: "stackedColumn", patterns: false }, ROWS, true)!, "Energy")).not.toContain("<pattern");
    // Lines get dashes per series.
    expect(chartSvg(readChart({ kind: "line" }, ROWS, true)!, "Energy")).toContain('stroke-dasharray="7 3"');
  });

  test("a pie shows its first column as slices with shares, and says which rows it leaves out", async () => {
    const e = editor({ kind: "pie", series: [2], alt: "Shares of energy in 2020" });
    const d = readChart({ kind: "pie", series: [2] }, ROWS, true)!;
    expect(chartSvg(d, "x").match(/<polygon/g)).toHaveLength(3);
    expect(chartSvg(d, "x")).toContain("45.0%");
    render(<EditorContent editor={e} />);
    const dom = await waitFor(() => { const x = e.view.dom.querySelector<HTMLElement>(".fo-chart"); if (!x) throw new Error("not drawn"); return x; });
    await waitFor(() => expect(dom.querySelector(".fo-chart-svg polygon")).toBeTruthy());
    expect(dom.querySelector(".fo-chart-skipped")).toBeNull();
  });
});

describe("chart accessibility", () => {
  test("a chart without alt text is flagged and its button opens Chart data at the alt text", async () => {
    const e = editor();
    const open = vi.fn();
    chartStorage(e).editChart = open;
    render(<EditorContent editor={e} />);
    const dom = await waitFor(() => { const x = e.view.dom.querySelector<HTMLElement>(".fo-chart"); if (!x) throw new Error("not drawn"); return x; });
    await waitFor(() => expect(dom.querySelector(".fo-chart-alt-need")).toBeTruthy());
    fireEvent.click(dom.querySelector<HTMLButtonElement>(".fo-chart-alt-need")!);
    expect(open).toHaveBeenCalledWith(chartPos(e), "alt");
    fireEvent.click(dom.querySelector<HTMLButtonElement>(".fo-chart-data-btn")!);
    expect(open).toHaveBeenLastCalledWith(chartPos(e), undefined);
  });

  test("the data table for screen readers lists every row when it is turned on", async () => {
    const e = editor({ alt: "Energy by source", dataTable: true });
    render(<EditorContent editor={e} />);
    const dom = await waitFor(() => { const x = e.view.dom.querySelector<HTMLElement>(".fo-chart"); if (!x) throw new Error("not drawn"); return x; });
    await waitFor(() => expect(dom.querySelector("table.fo-sr")).toBeTruthy());
    const tbl = dom.querySelector("table.fo-sr")!;
    expect(tbl.querySelector("caption")?.textContent).toContain("Data of");
    expect([...tbl.querySelectorAll("thead th")].map((x) => x.textContent)).toEqual(["Source", "2010", "2020"]);
    expect([...tbl.querySelectorAll("tbody tr")].map((r) => r.textContent)).toEqual(["Wind1045", "Solar230", "Gas4025"]);
    expect(dom.querySelector(".fo-chart-alt-need")).toBeNull();
  });

  test("the suggested alt text is written from the data", () => {
    const d = readChart({ kind: "bar" }, ROWS, true)!;
    expect(suggestAlt(d, t)).toBe("Bar chart of 2010, 2020 by Source, 3 rows. 2010: highest Gas (40), lowest Solar (2).");
    const pie = readChart({ kind: "pie", series: [2] }, ROWS, true)!;
    expect(suggestAlt(pie, t)).toBe("Pie chart of 2020 by Source: Wind 45.0%, Solar 30.0%, Gas 25.0%.");
  });
});

describe("Chart data", () => {
  test("never fills the alt text silently; Use this, a new kind and columns apply as formatting in one undo step", () => {
    const e = editor();
    const pos = chartPos(e);
    const onClose = vi.fn();
    const before = pendingOrigins(e).length;
    render(<ChartDataDialog editor={e} pos={pos} onClose={onClose} />);
    const alt = screen.getByRole("textbox", { name: "Alt text" }) as HTMLTextAreaElement;
    expect(alt.value).toBe("");
    const apply = screen.getByRole("button", { name: "Apply" }) as HTMLButtonElement;
    expect(apply.disabled).toBe(true);
    // The suggestion is shown apart, and nothing is in the alt text until the student uses it.
    const sugg = screen.getByRole("group", { name: /Suggested from the data/ });
    expect(sugg.textContent).toContain("Bar chart of 2010, 2020");
    // Right under the alt-text field, so it is seen without scrolling (qa2).
    expect(alt.closest("label")!.nextElementSibling).toBe(sugg);
    // A live preview, redrawn as the kind changes.
    expect(document.querySelector(".fo-chart-dialog-preview svg rect")).toBeTruthy();
    fireEvent.click(screen.getByRole("radio", { name: "Stacked bar chart" }));
    fireEvent.click(screen.getByRole("checkbox", { name: "2010" }));
    expect((screen.getByRole("checkbox", { name: "2010" }) as HTMLInputElement).checked).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Use this" }));
    expect(alt.value).toBe("Stacked bar chart of 2020 by Source, 3 rows. 2020: highest Wind (45), lowest Gas (25).");
    fireEvent.change(alt, { target: { value: `${alt.value} Wind grew fastest.` } });
    fireEvent.click(screen.getByRole("checkbox", { name: /data table/ }));
    fireEvent.click(apply);
    expect(onClose).toHaveBeenCalled();
    expect(chartAttrs(e)).toMatchObject({ kind: "stackedBar", series: [2], dataTable: true, table: seg(1) });
    expect(String(chartAttrs(e).alt)).toContain("Wind grew fastest.");
    // Formatting, not authorship: no new origin is reported; the table is untouched.
    expect(pendingOrigins(e).length).toBe(before);
    expect(tableCells(e.state.doc.child(0)).rows).toEqual(ROWS);
    // One undo step brings every attribute back.
    e.commands.undo();
    expect(chartAttrs(e)).toMatchObject({ kind: "bar", series: null, alt: null, dataTable: null });
  });

  test("a pie takes one column; with no column chosen nothing can be applied", () => {
    const e = editor({ alt: "Energy" });
    render(<ChartDataDialog editor={e} pos={chartPos(e)} onClose={() => {}} />);
    fireEvent.click(screen.getByRole("radio", { name: "Pie chart" }));
    expect(screen.getAllByRole("radio", { name: /^20/ })).toHaveLength(2);
    fireEvent.click(screen.getByRole("radio", { name: "2020" }));
    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    expect(chartAttrs(e)).toMatchObject({ kind: "pie", series: [2] });
  });

  test("the Chart tab appears for a selected chart: Chart data, the type and Alt text", () => {
    const e = editor();
    const pos = chartPos(e);
    e.view.dispatch(e.state.tr.setSelection(NodeSelection.create(e.state.doc, pos)));
    const open = vi.fn();
    chartStorage(e).editChart = open;
    const p = { editor: e, readOnly: false, act: {} } as unknown as PaperChrome;
    const { commands, tabs } = contextual(p, { kind: "chart", pos, chart: "bar", alt: false });
    expect(tabs[0]!.label).toBe("Chart");
    expect(tabs[0]!.groups.map((g) => g.id)).toEqual(["data", "type", "access"]);
    commands.find((c) => c.id === "chart-data")!.run();
    expect(open).toHaveBeenCalledWith(pos);
    commands.find((c) => c.id === "chart-alt")!.run();
    expect(open).toHaveBeenLastCalledWith(pos, "alt");
    const type = tabs[0]!.groups[1]!.items[0] as { entries: () => { label: string; run: () => void }[] };
    expect(type.entries().map((x) => x.label)).toEqual(["Bar chart", "Stacked column chart", "Stacked bar chart", "Line chart", "Scatter chart", "Pie chart"]);
    type.entries()[5]!.run();
    expect(chartAttrs(e).kind).toBe("pie");
    expect(e.state.selection instanceof NodeSelection).toBe(true);
  });
});

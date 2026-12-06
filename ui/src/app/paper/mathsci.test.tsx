// Charts from tables, the unit check's notes, a run's output put into the text and the Equation
// tab's galleries (ADR-0075).
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, beforeAll, describe, expect, test } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { paperExtensions } from "./Paper.tsx";
import { cellNumber, chartSvg, dataDescription, layout, markLines, percent, pieSlices, readChart, tableCells, tickLabel, ticks, valueRange } from "./chart.ts";
import { insertChart } from "../chrome/contextTabs.tsx";
import { insertRunText, UnitNotes } from "./MathCodeViews.tsx";
import { pendingOrigins } from "./extensions.ts";
import { targets } from "./layoutExtensions.ts";
import { RibbonMenu } from "../chrome/Ribbon.tsx";
import { galleryMenu, STRUCTURES } from "../chrome/equationGallery.tsx";
import type { RunView } from "../../data/compute.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});
let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });
const seg = (n: number) => `seg_01a232ba910774afa1d223b5757c${String(n).padStart(4, "0")}`;
function editor(content: JSONContent[]) {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}
const cell = (type: string, text: string): JSONContent => ({ type, content: [{ type: "paragraph", content: text ? [{ type: "text", text }] : [] }] });
const table = (rows: string[][], header = true): JSONContent => ({ type: "table", attrs: { segmentId: seg(1) },
  content: rows.map((r, i) => ({ type: "tableRow", content: r.map((c) => cell(header && i === 0 ? "tableHeader" : "tableCell", c)) })) });

const fixture = JSON.parse(readFileSync(join(process.cwd(), "../crates/export/tests/fixtures/charts.json"), "utf8")) as
  { cases: { name: string; header: boolean; cells: string[][]; attrs: Record<string, unknown>; want: unknown }[] };

describe("charts from tables", () => {
  test("read the table exactly as the export does (shared examples)", () => {
    for (const c of fixture.cases) {
      const d = readChart(c.attrs, c.cells, c.header);
      if (!d) { expect(c.want, c.name).toBeNull(); continue; }
      const tk = ticks(...valueRange(d));
      const pie = d.kind === "pie" ? (() => { const p = pieSlices(d); return { slices: p.slices.map((s) => ({ row: s.row, category: s.category, value: s.value, percent: percent(s.tenths) })), skipped: p.skipped }; })() : null;
      const got = { categories: d.categories, xs: d.xs, series: d.series, x_label: d.xLabel, y_label: d.yLabel,
        y_ticks: d.kind === "pie" ? [] : tk.ticks.map((v) => tickLabel(v, tk.step)), pie, description: dataDescription(d), marks: markLines(layout(d)) };
      expect(got, c.name).toEqual(c.want);
    }
    expect(cellNumber("1.234,5")).toBe(1234.5);
    expect(cellNumber("")).toBeNull();
  });

  test("Table › Chart puts a chart after the table; it redraws when the table changes and is a numbered figure", () => {
    const e = editor([table([["Year", "Wins"], ["2021", "12"], ["2022", "9"]]), { type: "paragraph", attrs: { segmentId: seg(2) } }]);
    e.commands.setTextSelection(5);
    expect(insertChart(e, "line")).toBe(true);
    const j = e.getJSON().content!;
    expect(j[1]!.type).toBe("chart");
    expect(j[1]!.attrs).toMatchObject({ table: seg(1), kind: "line" });
    expect(j[1]!.attrs!.segmentId).toMatch(/^seg_/);
    expect(targets(e.state.doc, "apa7").find((x) => x.kind === "figure")?.label).toBe("Figure 1");
    // The chart's picture follows the table's cells.
    const cells = () => { const t = e.state.doc.child(0); const c = tableCells(t); return readChart({ kind: "line" }, c.rows, c.header)!; };
    expect(cells().series[0]!.values).toEqual([12, 9]);
    let at = -1;
    e.state.doc.descendants((n, p) => { if (n.isText && n.text === "9") at = p; });
    e.chain().setTextSelection({ from: at, to: at + 1 }).insertContent("15").run();
    expect(cells().series[0]!.values).toEqual([12, 15]);
    const svg = chartSvg(cells(), "Wins");
    expect(svg).toContain("<polyline");
    expect(svg).toContain('aria-label="Wins"');
    expect(layout(cells()).filter((p) => p.t === "marker")).toHaveLength(2);
  });
});

describe("the unit check", () => {
  test("names both quantities and their dimensions, as a note (never a change)", () => {
    render(<UnitNotes issues={[{ a: "\\SI{5}{kg}", a_dim: "kg", b: "\\SI{3}{m}", b_dim: "m" }, { a: "\\SI{5}{m}", a_dim: "m", b: "2", b_dim: "" }]} />);
    const note = screen.getByRole("note", { name: "Units to look at" });
    expect(note.textContent).toContain("(kg) and");
    expect(note.textContent).toContain("(no unit)");
    expect(note.querySelectorAll(".katex").length).toBe(4);
    expect(screen.getByRole("button", { name: /About Units to look at/ })).toBeTruthy();
  });
});

describe("a run's output in the text", () => {
  test("goes in as paragraphs after the code block, recorded as that run's output", () => {
    const e = editor([
      { type: "codeBlock", attrs: { segmentId: seg(3), language: "python" }, content: [{ type: "text", text: "print(1)" }] },
      { type: "paragraph", attrs: { segmentId: seg(4) }, content: [{ type: "text", text: "After." }] },
    ]);
    const run = { id: "crn_01a232ba910774afa1d223b5757c9fff" } as RunView;
    expect(insertRunText(e, 0, run, { idx: 0, kind: "text", name: "printed output", media_type: "text/plain", sha256: "", size: 8, text: "mean 3.2\nsd 0.4\n" })).toBe(true);
    const c = e.getJSON().content!;
    expect(c.map((n) => (n.content ?? []).map((x) => (x as { text?: string }).text).join(""))).toEqual(["print(1)", "mean 3.2", "sd 0.4", "After."]);
    const ids = [c[1]!.attrs!.segmentId, c[2]!.attrs!.segmentId];
    const origins = pendingOrigins(e).filter((o) => ids.includes(o.segment_id)).map((o) => o.origin);
    expect(origins.length).toBeGreaterThan(0);
    expect(origins.every((o) => o.type === "run_output" && o.run_id === run.id && o.output === 0)).toBe(true);
  });
});

describe("the Equation tab's galleries", () => {
  test("a structure button shows its picture and opens tiles drawn by the renderer; a tile inserts its LaTeX", () => {
    let used = "";
    const item = galleryMenu(STRUCTURES[0]!, (tex) => { used = tex; });
    if (!("menu" in item)) throw new Error("menu");
    render(<RibbonMenu item={item} onUsed={() => {}} />);
    const btn = screen.getByRole("button", { name: "Fraction" });
    expect(btn.querySelector(".fo-rb-picture .katex")).toBeTruthy();
    fireEvent.click(btn);
    const menu = screen.getByRole("menu", { name: "Fraction" });
    expect(menu.classList.contains("fo-rb-gallery")).toBe(true);
    const tiles = screen.getAllByRole("menuitem");
    expect(tiles.length).toBe(STRUCTURES[0]!.entries.length);
    expect(tiles[0]!.querySelector(".katex")).toBeTruthy();
    fireEvent.click(screen.getByRole("menuitem", { name: "Derivative dy/dx" }));
    expect(used).toBe("\\frac{dy}{dx}");
  });
});

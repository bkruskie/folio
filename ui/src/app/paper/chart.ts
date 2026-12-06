// Charts from a table of the paper (ADR-0075), the editor's half of `crates/export/src/chart.rs`:
// the same reading of the table (header row, numbers as written, gaps kept as gaps), the same
// round ticks and the same layout, drawn here as SVG. Both are held to
// `crates/export/tests/fixtures/charts.json`. The export draws the same marks into a picture.
import type { Node as PMNode } from "@tiptap/pm/model";

export type ChartKind = "bar" | "line" | "scatter";
export const CHART_KINDS: ChartKind[] = ["bar", "line", "scatter"];

export const WIDTH = 600;
export const HEIGHT = 360;
export const PALETTE = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
const INK = "#2b2723";
const SOFT = "#5d564e";
const GRID = "#e4dfd6";
const AXIS = "#8a8379";
const CHAR_W = 6.2;

export interface ChartAttrs { kind?: string | null; xColumn?: number | null; series?: number[] | null; xLabel?: string | null; yLabel?: string | null }
export interface Series { name: string; values: (number | null)[] }
export interface ChartData { kind: ChartKind; categories: string[]; xs: (number | null)[]; series: Series[]; xLabel: string; yLabel: string }

/** A number as written in a cell: `1,234.5`, `1.234,5`, `12%`, `$40`, `−3`; null otherwise. */
export function cellNumber(cell: string): number | null {
  let t = [...cell.trim()].filter((c) => !"    %$€£¥".includes(c)).map((c) => (c === "−" ? "-" : c)).join("");
  if (!t) return null;
  if (t.includes(",") && t.includes(".")) {
    t = t.lastIndexOf(",") > t.lastIndexOf(".") ? t.replace(/\./g, "").replace(/,/g, ".") : t.replace(/,/g, "");
  } else if (t.includes(",")) {
    const parts = t.replace(/^-+/, "").split(",");
    const thousands = parts.length > 1 && parts[0]!.length >= 1 && parts[0]!.length <= 3 && parts.slice(1).every((p) => p.length === 3) && parts.every((p) => /^\d*$/.test(p));
    t = thousands ? t.replace(/,/g, "") : t.replace(/,/g, ".");
  }
  if (!/^[-+]?[\d.]*$/.test(t) || !/\d/.test(t) || (t.match(/\./g) ?? []).length > 1) return null;
  const v = Number(t);
  return Number.isFinite(v) ? v : null;
}

/** A table's cells as words, row by row, and whether its first row is header cells. */
export function tableCells(table: PMNode): { rows: string[][]; header: boolean } {
  const rows: string[][] = [];
  let header = false;
  table.forEach((row, _o, i) => {
    const cs: PMNode[] = [];
    row.forEach((c) => cs.push(c));
    if (i === 0) header = cs.length > 0 && cs.every((c) => c.type.name === "tableHeader");
    rows.push(cs.map((c) => c.textContent.trim()));
  });
  return { rows, header };
}

/** Read a chart's attributes against its table's cells; null when there is nothing to chart. */
export function readChart(attrs: ChartAttrs, rows: string[][], headerCells: boolean): ChartData | null {
  const kind = (attrs.kind ?? "bar") as ChartKind;
  if (!CHART_KINDS.includes(kind)) return null;
  const cols = Math.max(0, ...rows.map((r) => r.length));
  if (!rows.length || cols < 2) return null;
  const xc = attrs.xColumn ?? 0;
  const xCol = xc >= 0 && xc < cols ? xc : 0;
  const cell = (r: number, c: number) => rows[r]?.[c] ?? "";
  const header = headerCells || Array.from({ length: cols }, (_, c) => c).some((c) => c !== xCol && cell(0, c) !== "" && cellNumber(cell(0, c)) === null);
  const first = header ? 1 : 0;
  if (rows.length <= first) return null;
  const dataRows = Array.from({ length: rows.length - first }, (_, k) => k + first);
  const chosen = attrs.series?.length
    ? attrs.series.filter((c) => Number.isInteger(c) && c >= 0 && c < cols && c !== xCol)
    : Array.from({ length: cols }, (_, c) => c).filter((c) => c !== xCol && dataRows.some((r) => cellNumber(cell(r, c)) !== null));
  const series = chosen.slice(0, PALETTE.length).map((c) => ({
    name: header && cell(0, c) ? cell(0, c) : String(c + 1),
    values: dataRows.map((r) => cellNumber(cell(r, c))),
  }));
  if (!series.length) return null;
  const xl = (attrs.xLabel ?? "").trim();
  return {
    kind,
    categories: dataRows.map((r) => cell(r, xCol)),
    xs: dataRows.map((r) => cellNumber(cell(r, xCol))),
    series,
    xLabel: !xl && header ? cell(0, xCol) : xl,
    yLabel: (attrs.yLabel ?? "").trim(),
  };
}

function tidy(v: number): number {
  if (v === 0 || !Number.isFinite(v)) return 0;
  const d = Math.max(-300, Math.min(300, 11 - Math.floor(Math.log10(Math.abs(v)))));
  const k = 10 ** d;
  return Math.round(v * k) / k;
}

/** Round ticks (1, 2 or 5 × 10ⁿ) covering lo..hi, about five. */
export function ticks(a: number, b: number): { ticks: number[]; step: number } {
  let lo = Math.min(a, b);
  let hi = Math.max(a, b);
  if (Math.abs(hi - lo) < 1e-12) {
    if (lo === 0) hi = 1;
    else { lo -= Math.abs(lo) / 2; hi += Math.abs(hi) / 2; }
  }
  const raw = (hi - lo) / 5;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const r = raw / mag;
  const step = tidy(mag * (r <= 1 ? 1 : r <= 2 ? 2 : r <= 5 ? 5 : 10));
  const start = Math.floor(lo / step);
  const end = Math.ceil(hi / step);
  const out: number[] = [];
  for (let k = start; k <= end; k += 1) out.push(tidy(k * step));
  return { ticks: out, step };
}

export function tickLabel(v: number, step: number): string {
  const d = Math.max(0, -Math.floor(Math.log10(step)));
  const s = v.toFixed(d);
  return s.startsWith("-") && /^-[0.]*$/.test(s) ? s.slice(1) : s;
}

export function fit(s: string, w: number): string {
  const max = Math.max(1, Math.floor(w / CHAR_W));
  const c = [...s];
  return c.length <= max ? s : `${c.slice(0, Math.max(0, max - 1)).join("")}…`;
}

export type Prim =
  | { t: "rect"; x: number; y: number; w: number; h: number; color: string; tip?: string }
  | { t: "line"; pts: [number, number][]; width: number; color: string }
  | { t: "marker"; x: number; y: number; shape: number; color: string; tip?: string }
  | { t: "text"; x: number; y: number; text: string; anchor: 0 | 1 | 2; up: boolean; color: string };

export function plotArea(d: ChartData): [number, number, number, number] {
  return [d.yLabel ? 70 : 52, d.series.length > 1 ? 40 : 16, WIDTH - 16, HEIGHT - (d.xLabel ? 50 : 30)];
}

/** The chart as marks (the same marks the export draws). */
export function layout(d: ChartData): Prim[] {
  const out: Prim[] = [];
  const [l, t, r, b] = plotArea(d);
  const vals = d.series.flatMap((s) => s.values.filter((v): v is number => v !== null));
  let lo = vals.length ? Math.min(...vals) : 0;
  let hi = vals.length ? Math.max(...vals) : 1;
  if (d.kind === "bar") { lo = Math.min(lo, 0); hi = Math.max(hi, 0); }
  const yt = ticks(lo, hi);
  const y0 = yt.ticks[0]!;
  const y1 = yt.ticks[yt.ticks.length - 1] ?? 1;
  const sy = (v: number) => b - ((v - y0) / (y1 - y0)) * (b - t);
  for (const v of yt.ticks) {
    const y = sy(v);
    out.push({ t: "line", pts: [[l, y], [r, y]], width: 1, color: GRID });
    out.push({ t: "text", x: l - 6, y: y + 4, text: tickLabel(v, yt.step), anchor: 2, up: false, color: SOFT });
  }
  const n = Math.max(1, d.categories.length);
  const band = (r - l) / n;
  let sx: (i: number) => number | null;
  if (d.kind === "scatter") {
    const xs = d.xs.filter((v): v is number => v !== null);
    const xt = ticks(xs.length ? Math.min(...xs) : 0, xs.length ? Math.max(...xs) : 1);
    const x0 = xt.ticks[0]!;
    const x1 = xt.ticks[xt.ticks.length - 1] ?? 1;
    const px = (v: number) => l + ((v - x0) / (x1 - x0)) * (r - l);
    for (const v of xt.ticks) {
      const x = px(v);
      out.push({ t: "line", pts: [[x, b], [x, b + 4]], width: 1, color: AXIS });
      out.push({ t: "text", x, y: b + 17, text: tickLabel(v, xt.step), anchor: 1, up: false, color: SOFT });
    }
    sx = (i) => { const v = d.xs[i]; return v === null || v === undefined ? null : px(v); };
  } else {
    d.categories.forEach((c, i) => out.push({ t: "text", x: l + band * (i + 0.5), y: b + 17, text: fit(c, band - 4), anchor: 1, up: false, color: SOFT }));
    sx = (i) => l + band * (i + 0.5);
  }
  const base = sy(Math.min(Math.max(0, y0), y1));
  const s = d.series.length;
  d.series.forEach((ser, k) => {
    const color = PALETTE[k % PALETTE.length]!;
    if (d.kind === "bar") {
      const group = band * 0.72;
      const w = Math.max(1, (group - (s - 1) * 2) / s);
      ser.values.forEach((v, i) => {
        if (v === null) return;
        const x = l + band * i + (band - group) / 2 + k * (w + 2);
        const y = sy(v);
        out.push({ t: "rect", x, y: Math.min(y, base), w, h: Math.abs(y - base), color, tip: `${ser.name} · ${d.categories[i] ?? ""}: ${v}` });
      });
      return;
    }
    if (d.kind === "line") {
      let run: [number, number][] = [];
      ser.values.forEach((v, i) => {
        const x = sx(i);
        if (v !== null && x !== null) run.push([x, sy(v)]);
        else { if (run.length > 1) out.push({ t: "line", pts: run, width: 2, color }); run = []; }
      });
      if (run.length > 1) out.push({ t: "line", pts: run, width: 2, color });
    }
    ser.values.forEach((v, i) => {
      const x = sx(i);
      if (v !== null && x !== null) out.push({ t: "marker", x, y: sy(v), shape: k, color, tip: `${ser.name} · ${d.categories[i] ?? ""}: ${v}` });
    });
  });
  out.push({ t: "line", pts: [[l, base], [r, base]], width: 1, color: AXIS });
  if (s > 1) {
    let x = l;
    d.series.forEach((ser, k) => {
      const name = fit(ser.name, 140);
      out.push({ t: "marker", x: x + 5, y: 20, shape: d.kind === "bar" ? 1 : k, color: PALETTE[k % PALETTE.length]! });
      out.push({ t: "text", x: x + 14, y: 24, text: name, anchor: 0, up: false, color: INK });
      x += 14 + [...name].length * CHAR_W + 16;
    });
  }
  if (d.xLabel) out.push({ t: "text", x: (l + r) / 2, y: HEIGHT - 12, text: fit(d.xLabel, r - l), anchor: 1, up: false, color: INK });
  if (d.yLabel) out.push({ t: "text", x: 16, y: (t + b) / 2, text: fit(d.yLabel, b - t), anchor: 1, up: true, color: INK });
  return out;
}

/** A marker's outline as an SVG path: circle, square, triangle, diamond. */
export function markerPath(x: number, y: number, shape: number): string {
  switch (shape % 4) {
    case 0: return `M${x - 4},${y}a4,4 0 1,0 8,0a4,4 0 1,0 -8,0Z`;
    case 1: return `M${x - 4},${y - 4}h8v8h-8Z`;
    case 2: return `M${x},${y - 5}L${x + 5},${y + 4}L${x - 5},${y + 4}Z`;
    default: return `M${x},${y - 5}L${x + 5},${y}L${x},${y + 5}L${x - 5},${y}Z`;
  }
}

const esc = (s: string) => s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** The chart as an SVG document (a title for screen readers; a tooltip on each mark). */
export function chartSvg(d: ChartData, title: string): string {
  const parts: string[] = [];
  for (const p of layout(d)) {
    if (p.t === "rect") parts.push(`<rect x="${p.x.toFixed(2)}" y="${p.y.toFixed(2)}" width="${p.w.toFixed(2)}" height="${p.h.toFixed(2)}" fill="${p.color}">${p.tip ? `<title>${esc(p.tip)}</title>` : ""}</rect>`);
    else if (p.t === "line") parts.push(`<polyline points="${p.pts.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join(" ")}" fill="none" stroke="${p.color}" stroke-width="${p.width}" stroke-linejoin="round" stroke-linecap="round"/>`);
    else if (p.t === "marker") parts.push(`<g><circle cx="${p.x.toFixed(2)}" cy="${p.y.toFixed(2)}" r="6" fill="#ffffff"/><path d="${markerPath(p.x, p.y, p.shape)}" fill="${p.color}"/>${p.tip ? `<title>${esc(p.tip)}</title>` : ""}</g>`);
    else {
      const anchor = ["start", "middle", "end"][p.anchor];
      const rot = p.up ? ` transform="rotate(-90 ${p.x.toFixed(2)} ${p.y.toFixed(2)})"` : "";
      parts.push(`<text x="${p.x.toFixed(2)}" y="${p.y.toFixed(2)}" text-anchor="${anchor}" fill="${p.color}"${rot}>${esc(p.text)}</text>`);
    }
  }
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${HEIGHT}" role="img" aria-label="${esc(title)}" font-family="Liberation Sans, Arial, Helvetica, sans-serif" font-size="11"><rect width="${WIDTH}" height="${HEIGHT}" fill="#ffffff"/>${parts.join("")}</svg>`;
}

/** The table with this passage id in the document. */
export function findTable(doc: PMNode, seg: string | null): PMNode | null {
  if (!seg) return null;
  let found: PMNode | null = null;
  doc.descendants((n) => {
    if (found) return false;
    if (n.type.name === "table" && n.attrs.segmentId === seg) { found = n; return false; }
    return true;
  });
  return found;
}

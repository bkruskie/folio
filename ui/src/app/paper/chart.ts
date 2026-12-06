// Charts from a table of the paper (ADR-0075, ADR-0077), the editor's half of
// `crates/export/src/chart.rs`: the same reading of the table (header row, numbers as written, gaps
// kept as gaps), the same round ticks and the same marks, drawn here as SVG. Both are held to
// `crates/export/tests/fixtures/charts.json` (readings, pie shares, the data description and every
// mark). The export draws the same marks into a picture.
import type { Node as PMNode } from "@tiptap/pm/model";
import { chartColors } from "../../tokens/tokens.ts";

export type ChartKind = "bar" | "stackedColumn" | "stackedBar" | "line" | "scatter" | "pie";
export const CHART_KINDS: ChartKind[] = ["bar", "stackedColumn", "stackedBar", "line", "scatter", "pie"];

export const WIDTH = 600;
export const HEIGHT = 360;
/** Series colours in fixed order, from the Folio tokens (`documentPalette.chart`). */
export const PALETTE: readonly string[] = chartColors.series;
const INK = chartColors.ink;
const SOFT = chartColors.soft;
const GRID = chartColors.grid;
const AXIS = chartColors.axis;
const WHITE = chartColors.surface;
const CHAR_W = 6.2;
/** Textures on filled marks (none, 45°, 135°, both) and dashes on lines (ADR-0077). */
export const PATTERNS = 4;
export const PATTERN_PERIOD = 6;
export const PATTERN_HALF = 0.9;
export const TEXTURE_INK = 0.55;
export const DASHES: number[][] = [[], [7, 3], [2, 3], [9, 3, 2, 3]];

export interface ChartAttrs { kind?: string | null; xColumn?: number | null; series?: number[] | null; xLabel?: string | null; yLabel?: string | null; patterns?: boolean | null }
export interface Series { name: string; values: (number | null)[] }
export interface ChartData { kind: ChartKind; categories: string[]; xs: (number | null)[]; series: Series[]; xLabel: string; yLabel: string; patterns: boolean }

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
  const d: ChartData = {
    kind,
    categories: dataRows.map((r) => cell(r, xCol)),
    xs: dataRows.map((r) => cellNumber(cell(r, xCol))),
    series,
    xLabel: !xl && header ? cell(0, xCol) : xl,
    yLabel: (attrs.yLabel ?? "").trim(),
    patterns: attrs.patterns !== false,
  };
  // A pie needs at least one value above zero.
  return kind === "pie" && !pieSlices(d).slices.length ? null : d;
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
  | { t: "rect"; x: number; y: number; w: number; h: number; color: string; pattern: number; tip?: string }
  | { t: "poly"; pts: [number, number][]; color: string; pattern: number; tip?: string }
  | { t: "line"; pts: [number, number][]; width: number; color: string; dash: number }
  | { t: "marker"; x: number; y: number; shape: number; color: string; tip?: string }
  | { t: "text"; x: number; y: number; text: string; anchor: 0 | 1 | 2; up: boolean; color: string };

const patternOf = (d: ChartData, k: number) => (d.patterns ? k % PATTERNS : 0);

/** Whether the kind fills areas (bars, slices) rather than drawing lines and markers. */
export const fills = (kind: ChartKind) => kind === "bar" || kind === "stackedColumn" || kind === "stackedBar" || kind === "pie";

function categoryWidth(d: ChartData): number {
  const longest = Math.max(0, ...d.categories.map((c) => [...c].length));
  return Math.min(longest * CHAR_W, 140) + 8;
}

export function plotArea(d: ChartData): [number, number, number, number] {
  const top = d.series.length > 1 ? 40 : 16;
  if (d.kind === "stackedBar") return [(d.xLabel ? 34 : 16) + categoryWidth(d), top, WIDTH - 16, HEIGHT - (d.yLabel ? 50 : 30)];
  return [d.yLabel ? 70 : 52, top, WIDTH - 16, HEIGHT - (d.xLabel ? 50 : 30)];
}

/** The range the value axis covers (stacked kinds: the largest sums above and below zero). */
export function valueRange(d: ChartData): [number, number] {
  if (d.kind === "pie") return [0, 1];
  if (d.kind === "stackedColumn" || d.kind === "stackedBar") {
    let lo = 0; let hi = 0;
    for (let i = 0; i < d.categories.length; i += 1) {
      let up = 0; let down = 0;
      for (const s of d.series) {
        const v = s.values[i];
        if (v === null || v === undefined) continue;
        if (v >= 0) up += v; else down += v;
      }
      hi = Math.max(hi, up);
      lo = Math.min(lo, down);
    }
    return [lo, hi];
  }
  const vals = d.series.flatMap((s) => s.values.filter((v): v is number => v !== null));
  let lo = vals.length ? Math.min(...vals) : 0;
  let hi = vals.length ? Math.max(...vals) : 1;
  if (d.kind === "bar") { lo = Math.min(lo, 0); hi = Math.max(hi, 0); }
  return [lo, hi];
}

export interface Slice { row: number; category: string; value: number; tenths: number }

/** The slices of a pie (the first series): rows above zero, and how many rows were left out. */
export function pieSlices(d: ChartData): { slices: Slice[]; skipped: number } {
  const s = d.series[0];
  if (!s) return { slices: [], skipped: 0 };
  const slices: Slice[] = [];
  let skipped = 0;
  s.values.forEach((v, i) => {
    if (v !== null && v > 0) slices.push({ row: i, category: d.categories[i] ?? "", value: v, tenths: 0 });
    else skipped += 1;
  });
  let total = 0;
  for (const x of slices) total += x.value;
  for (const x of slices) x.tenths = Math.floor((x.value * 1000) / total + 0.5);
  return { slices, skipped };
}

export const percent = (tenths: number) => `${Math.trunc(tenths / 10)}.${tenths % 10}%`;

/** The chart's data as one line of words for screen readers (language-neutral, as the exports). */
export function dataDescription(d: ChartData): string {
  const names = d.series.map((s) => s.name).join(", ");
  let out = d.xLabel ? `${d.xLabel}: ${names}.` : `${names}.`;
  d.categories.forEach((c, i) => {
    const vals = d.series.map((s) => { const v = s.values[i]; return v === null || v === undefined ? "—" : String(v); });
    out += ` ${c || "—"}: ${vals.join(", ")}.`;
  });
  return out;
}

function legend(d: ChartData, l: number, out: Prim[]) {
  if (d.series.length < 2) return;
  let x = l;
  d.series.forEach((ser, k) => {
    const color = PALETTE[k % PALETTE.length]!;
    const name = fit(ser.name, 140);
    if (fills(d.kind)) out.push({ t: "rect", x, y: 15, w: 10, h: 10, color, pattern: patternOf(d, k) });
    else out.push({ t: "marker", x: x + 5, y: 20, shape: k, color });
    out.push({ t: "text", x: x + 14, y: 24, text: name, anchor: 0, up: false, color: INK });
    x += 14 + [...name].length * CHAR_W + 16;
  });
}

function segment(a: number, b: number, stackedOn: boolean, keepStart: boolean): [number, number] {
  let start = Math.min(a, b);
  let len = Math.abs(a - b);
  if (stackedOn) { len -= 2; if (!keepStart) start += 2; }
  return [start, len];
}

/** The chart as marks (the same marks the export draws). */
export function layout(d: ChartData): Prim[] {
  if (d.kind === "pie") return layoutPie(d);
  if (d.kind === "stackedBar") return layoutAcross(d);
  return layoutUp(d);
}

const tipOf = (ser: Series, cat: string | undefined, v: number) => `${ser.name} · ${cat ?? ""}: ${v}`;

function layoutUp(d: ChartData): Prim[] {
  const out: Prim[] = [];
  const [l, t, r, b] = plotArea(d);
  const [lo, hi] = valueRange(d);
  const yt = ticks(lo, hi);
  const y0 = yt.ticks[0]!;
  const y1 = yt.ticks[yt.ticks.length - 1] ?? 1;
  const sy = (v: number) => b - ((v - y0) / (y1 - y0)) * (b - t);
  for (const v of yt.ticks) {
    const y = sy(v);
    out.push({ t: "line", pts: [[l, y], [r, y]], width: 1, color: GRID, dash: 0 });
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
      out.push({ t: "line", pts: [[x, b], [x, b + 4]], width: 1, color: AXIS, dash: 0 });
      out.push({ t: "text", x, y: b + 17, text: tickLabel(v, xt.step), anchor: 1, up: false, color: SOFT });
    }
    sx = (i) => { const v = d.xs[i]; return v === null || v === undefined ? null : px(v); };
  } else {
    d.categories.forEach((c, i) => out.push({ t: "text", x: l + band * (i + 0.5), y: b + 17, text: fit(c, band - 4), anchor: 1, up: false, color: SOFT }));
    sx = (i) => l + band * (i + 0.5);
  }
  const base = sy(Math.min(Math.max(0, y0), y1));
  const s = d.series.length;
  const up = d.categories.map(() => 0);
  const down = d.categories.map(() => 0);
  d.series.forEach((ser, k) => {
    const color = PALETTE[k % PALETTE.length]!;
    const pattern = patternOf(d, k);
    if (d.kind === "bar") {
      const group = band * 0.72;
      const w = Math.max(1, (group - (s - 1) * 2) / s);
      ser.values.forEach((v, i) => {
        if (v === null) return;
        const x = l + band * i + (band - group) / 2 + k * (w + 2);
        const y = sy(v);
        out.push({ t: "rect", x, y: Math.min(y, base), w, h: Math.abs(y - base), color, pattern, tip: tipOf(ser, d.categories[i], v) });
      });
      return;
    }
    if (d.kind === "stackedColumn") {
      const w = band * 0.6;
      ser.values.forEach((v, i) => {
        if (v === null || v === 0) return;
        const from = v >= 0 ? up[i]! : down[i]!;
        const to = from + v;
        if (v >= 0) up[i] = to; else down[i] = to;
        const [y, h] = segment(sy(from), sy(to), from !== 0, v >= 0);
        if (h <= 0) return;
        out.push({ t: "rect", x: l + band * i + (band - w) / 2, y, w, h, color, pattern, tip: tipOf(ser, d.categories[i], v) });
      });
      return;
    }
    if (d.kind === "line") {
      const dash = d.patterns ? k % DASHES.length : 0;
      let run: [number, number][] = [];
      ser.values.forEach((v, i) => {
        const x = sx(i);
        if (v !== null && x !== null) run.push([x, sy(v)]);
        else { if (run.length > 1) out.push({ t: "line", pts: run, width: 2, color, dash }); run = []; }
      });
      if (run.length > 1) out.push({ t: "line", pts: run, width: 2, color, dash });
    }
    ser.values.forEach((v, i) => {
      const x = sx(i);
      if (v !== null && x !== null) out.push({ t: "marker", x, y: sy(v), shape: k, color, tip: tipOf(ser, d.categories[i], v) });
    });
  });
  out.push({ t: "line", pts: [[l, base], [r, base]], width: 1, color: AXIS, dash: 0 });
  legend(d, l, out);
  if (d.xLabel) out.push({ t: "text", x: (l + r) / 2, y: HEIGHT - 12, text: fit(d.xLabel, r - l), anchor: 1, up: false, color: INK });
  if (d.yLabel) out.push({ t: "text", x: 16, y: (t + b) / 2, text: fit(d.yLabel, b - t), anchor: 1, up: true, color: INK });
  return out;
}

/** Word's "Stacked Bar": categories down the left, values along the bottom. */
function layoutAcross(d: ChartData): Prim[] {
  const out: Prim[] = [];
  const [l, t, r, b] = plotArea(d);
  const [lo, hi] = valueRange(d);
  const xt = ticks(lo, hi);
  const x0 = xt.ticks[0]!;
  const x1 = xt.ticks[xt.ticks.length - 1] ?? 1;
  const px = (v: number) => l + ((v - x0) / (x1 - x0)) * (r - l);
  for (const v of xt.ticks) {
    const x = px(v);
    out.push({ t: "line", pts: [[x, t], [x, b]], width: 1, color: GRID, dash: 0 });
    out.push({ t: "text", x, y: b + 17, text: tickLabel(v, xt.step), anchor: 1, up: false, color: SOFT });
  }
  const n = Math.max(1, d.categories.length);
  const band = (b - t) / n;
  const cw = categoryWidth(d);
  d.categories.forEach((c, i) => out.push({ t: "text", x: l - 6, y: t + band * (i + 0.5) + 4, text: fit(c, cw - 7.5), anchor: 2, up: false, color: SOFT }));
  const up = d.categories.map(() => 0);
  const down = d.categories.map(() => 0);
  const h = band * 0.6;
  d.series.forEach((ser, k) => {
    const color = PALETTE[k % PALETTE.length]!;
    const pattern = patternOf(d, k);
    ser.values.forEach((v, i) => {
      if (v === null || v === 0) return;
      const from = v >= 0 ? up[i]! : down[i]!;
      const to = from + v;
      if (v >= 0) up[i] = to; else down[i] = to;
      const [x, w] = segment(px(from), px(to), from !== 0, v < 0);
      if (w <= 0) return;
      out.push({ t: "rect", x, y: t + band * i + (band - h) / 2, w, h, color, pattern, tip: tipOf(ser, d.categories[i], v) });
    });
  });
  const base = px(Math.min(Math.max(0, x0), x1));
  out.push({ t: "line", pts: [[base, t], [base, b]], width: 1, color: AXIS, dash: 0 });
  legend(d, l, out);
  if (d.yLabel) out.push({ t: "text", x: (l + r) / 2, y: HEIGHT - 12, text: fit(d.yLabel, r - l), anchor: 1, up: false, color: INK });
  if (d.xLabel) out.push({ t: "text", x: 16, y: (t + b) / 2, text: fit(d.xLabel, b - t), anchor: 1, up: true, color: INK });
  return out;
}

export const PIE_CX = 180;
export const PIE_CY = HEIGHT / 2;
export const PIE_R = (HEIGHT - 40) / 2;
const PIE_LEGEND_X = PIE_CX + PIE_R + 40;
const PIE_ROW = 18;

/** A pie of the first series: slices clockwise from twelve o'clock, a legend with each share. */
function layoutPie(d: ChartData): Prim[] {
  const out: Prim[] = [];
  const { slices } = pieSlices(d);
  let total = 0;
  for (const x of slices) total += x.value;
  const tau = Math.PI * 2;
  const at = (a: number): [number, number] => [PIE_CX + PIE_R * Math.cos(a), PIE_CY + PIE_R * Math.sin(a)];
  let cum = 0;
  const edges: number[] = [];
  for (const s of slices) {
    const a0 = -tau / 4 + (tau * cum) / total;
    cum += s.value;
    const a1 = -tau / 4 + (tau * cum) / total;
    const steps = Math.max(2, Math.ceil(((a1 - a0) / tau) * 96));
    const pts: [number, number][] = [[PIE_CX, PIE_CY]];
    for (let j = 0; j <= steps; j += 1) pts.push(at(a0 + ((a1 - a0) * j) / steps));
    out.push({ t: "poly", pts, color: PALETTE[s.row % PALETTE.length]!, pattern: patternOf(d, s.row), tip: `${s.category}: ${s.value} (${percent(s.tenths)})` });
    edges.push(a0);
  }
  if (slices.length > 1) for (const a of edges) out.push({ t: "line", pts: [[PIE_CX, PIE_CY], at(a)], width: 2, color: WHITE, dash: 0 });
  const maxRows = Math.floor((HEIGHT - 32) / PIE_ROW);
  const shown = slices.length > maxRows ? maxRows - 1 : slices.length;
  const rows = shown + (slices.length > shown ? 1 : 0);
  let y = PIE_CY - (rows * PIE_ROW) / 2 + PIE_ROW / 2;
  for (const s of slices.slice(0, shown)) {
    out.push({ t: "rect", x: PIE_LEGEND_X, y: y - 5, w: 10, h: 10, color: PALETTE[s.row % PALETTE.length]!, pattern: patternOf(d, s.row) });
    out.push({ t: "text", x: PIE_LEGEND_X + 16, y: y + 4, text: fit(s.category, WIDTH - 16 - PIE_LEGEND_X - 16 - 52), anchor: 0, up: false, color: INK });
    out.push({ t: "text", x: WIDTH - 16, y: y + 4, text: percent(s.tenths), anchor: 2, up: false, color: SOFT });
    y += PIE_ROW;
  }
  if (slices.length > shown) out.push({ t: "text", x: PIE_LEGEND_X + 16, y: y + 4, text: `+${slices.length - shown}`, anchor: 0, up: false, color: SOFT });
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

/** The darker step of a colour that inks its texture (as the export's rasteriser). */
export function textureInk(hex: string): string {
  const v = parseInt(hex.slice(1), 16);
  const c = [(v >> 16) & 255, (v >> 8) & 255, v & 255].map((x) => Math.round(x * TEXTURE_INK));
  return `#${c.map((x) => x.toString(16).padStart(2, "0")).join("")}`;
}

/** An SVG texture: lines at 45° (1), 135° (2) or both (3), over the colour, in user space so
 *  it lines up with the export's (the same period and width). */
function patternDef(id: string, color: string, pattern: number): string {
  const lo = (PATTERN_PERIOD / 2 - PATTERN_HALF).toFixed(2);
  const w = (PATTERN_HALF * 2).toFixed(2);
  const ink = textureInk(color);
  const rot = pattern === 2 ? -45 : 45;
  const v = `<rect x="${lo}" y="0" width="${w}" height="${PATTERN_PERIOD}" fill="${ink}"/>`;
  const hz = pattern === 3 ? `<rect x="0" y="${lo}" width="${PATTERN_PERIOD}" height="${w}" fill="${ink}"/>` : "";
  return `<pattern id="${id}" patternUnits="userSpaceOnUse" width="${PATTERN_PERIOD}" height="${PATTERN_PERIOD}" patternTransform="rotate(${rot})"><rect width="${PATTERN_PERIOD}" height="${PATTERN_PERIOD}" fill="${color}"/>${v}${hz}</pattern>`;
}

let svgCount = 0;

/** The chart as an SVG document (a name for screen readers; a tooltip on each mark). */
export function chartSvg(d: ChartData, title: string): string {
  const uid = `fo-ch${(svgCount += 1)}`;
  const defs = new Map<string, string>();
  const fill = (color: string, pattern: number) => {
    if (!pattern) return color;
    const id = `${uid}-${color.slice(1)}-${pattern}`;
    if (!defs.has(id)) defs.set(id, patternDef(id, color, pattern));
    return `url(#${id})`;
  };
  const tip = (t?: string) => (t ? `<title>${esc(t)}</title>` : "");
  const pts = (ps: [number, number][]) => ps.map(([x, y]) => `${x.toFixed(2)},${y.toFixed(2)}`).join(" ");
  const parts: string[] = [];
  for (const p of layout(d)) {
    if (p.t === "rect") parts.push(`<rect x="${p.x.toFixed(2)}" y="${p.y.toFixed(2)}" width="${p.w.toFixed(2)}" height="${p.h.toFixed(2)}" fill="${fill(p.color, p.pattern)}">${tip(p.tip)}</rect>`);
    else if (p.t === "poly") parts.push(`<polygon points="${pts(p.pts)}" fill="${fill(p.color, p.pattern)}">${tip(p.tip)}</polygon>`);
    else if (p.t === "line") {
      const dash = DASHES[p.dash % DASHES.length]!;
      const da = dash.length ? ` stroke-dasharray="${dash.join(" ")}"` : "";
      parts.push(`<polyline points="${pts(p.pts)}" fill="none" stroke="${p.color}" stroke-width="${p.width}" stroke-linejoin="round" stroke-linecap="${dash.length ? "butt" : "round"}"${da}/>`);
    } else if (p.t === "marker") parts.push(`<g><circle cx="${p.x.toFixed(2)}" cy="${p.y.toFixed(2)}" r="6" fill="${WHITE}"/><path d="${markerPath(p.x, p.y, p.shape)}" fill="${p.color}"/>${tip(p.tip)}</g>`);
    else {
      const anchor = ["start", "middle", "end"][p.anchor];
      const rot = p.up ? ` transform="rotate(-90 ${p.x.toFixed(2)} ${p.y.toFixed(2)})"` : "";
      parts.push(`<text x="${p.x.toFixed(2)}" y="${p.y.toFixed(2)}" text-anchor="${anchor}" fill="${p.color}"${rot}>${esc(p.text)}</text>`);
    }
  }
  const defsXml = defs.size ? `<defs>${[...defs.values()].join("")}</defs>` : "";
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${WIDTH} ${HEIGHT}" role="img" aria-label="${esc(title)}" font-family="Liberation Sans, Arial, Helvetica, sans-serif" font-size="11">${defsXml}<rect width="${WIDTH}" height="${HEIGHT}" fill="${WHITE}"/>${parts.join("")}</svg>`;
}

/** The marks as short lines (positions in tenths of a layout pixel), as the shared fixtures hold
 *  them: the export's layout must be the same. */
export function markLines(prims: Prim[]): string[] {
  const q = (v: number) => String(Math.floor(v * 10 + 0.5));
  const ps = (p: [number, number][]) => { const a = p[0]!; const z = p[p.length - 1]!; return `${p.length} ${q(a[0])},${q(a[1])} ${q(z[0])},${q(z[1])}`; };
  return prims.map((p) => {
    switch (p.t) {
      case "rect": return `rect ${q(p.x)} ${q(p.y)} ${q(p.w)} ${q(p.h)} ${p.color} ${p.pattern}`;
      case "poly": return `poly ${ps(p.pts)} ${p.color} ${p.pattern}`;
      case "line": return `line ${ps(p.pts)} ${q(p.width)} ${p.color} ${p.dash}`;
      case "marker": return `marker ${q(p.x)} ${q(p.y)} ${p.shape} ${p.color}`;
      default: return `text ${q(p.x)} ${q(p.y)} ${p.anchor} ${p.up ? 1 : 0} ${p.color} ${p.text}`;
    }
  });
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

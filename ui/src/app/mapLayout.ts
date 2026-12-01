// Folio's own small, deterministic layout for the research maps: nodes in columns, ordered by
// the average position of what they connect to (one barycentre sweep), edges as curves. The same
// graph always gives the same picture. Pure functions, so they are tested without a browser.
import type { MapEdge } from "../contracts/MapEdge";
import type { MapNode } from "../contracts/MapNode";

export const NODE_W = 236;
export const NODE_H = 66;
export const COL_GAP = 120;
export const ROW_GAP = 14;
/** Room on the left for arcs between nodes of the same column. */
export const PAD_X = 84;
/** Room on top for the column titles. */
export const PAD_TOP = 34;

export interface Box { id: string; col: number; row: number; x: number; y: number; w: number; h: number }
export interface Layout { boxes: Map<string, Box>; columns: string[][]; width: number; height: number }

/** Lay nodes out in columns. `colOf` gives each node's column (null: not drawn). Columns marked
 *  `fixed` keep the order the core gave (time or document order); the others are ordered by the
 *  mean row of their neighbours in earlier columns, ties and unconnected nodes in the core's order. */
export function layoutColumns(nodes: MapNode[], edges: MapEdge[], colOf: (n: MapNode) => number | null, fixed: (col: number) => boolean): Layout {
  const cols: string[][] = [];
  const col = new Map<string, number>();
  const index = new Map<string, number>();
  nodes.forEach((n, i) => {
    const c = colOf(n);
    if (c == null) return;
    col.set(n.id, c);
    index.set(n.id, i);
    while (cols.length <= c) cols.push([]);
    cols[c]!.push(n.id);
  });
  const near = new Map<string, string[]>();
  for (const e of edges) {
    if (!col.has(e.from) || !col.has(e.to) || e.from === e.to) continue;
    near.set(e.from, [...(near.get(e.from) ?? []), e.to]);
    near.set(e.to, [...(near.get(e.to) ?? []), e.from]);
  }
  const row = new Map<string, number>();
  cols.forEach((ids, c) => {
    if (c > 0 && !fixed(c)) {
      const bary = (id: string) => {
        const placed = (near.get(id) ?? []).filter((o) => (col.get(o) ?? c) < c).map((o) => row.get(o) ?? 0);
        return placed.length ? placed.reduce((a, b) => a + b, 0) / placed.length : Number.POSITIVE_INFINITY;
      };
      const keyed = ids.map((id) => ({ id, b: bary(id), i: index.get(id) ?? 0 }));
      keyed.sort((a, b) => (a.b === b.b ? a.i - b.i : a.b - b.b));
      cols[c] = keyed.map((k) => k.id);
    }
    cols[c]!.forEach((id, r) => row.set(id, r));
  });
  const boxes = new Map<string, Box>();
  let height = PAD_TOP;
  cols.forEach((ids, c) => {
    ids.forEach((id, r) => {
      const y = PAD_TOP + r * (NODE_H + ROW_GAP);
      boxes.set(id, { id, col: c, row: r, x: PAD_X + c * (NODE_W + COL_GAP), y, w: NODE_W, h: NODE_H });
      height = Math.max(height, y + NODE_H);
    });
  });
  const width = PAD_X + Math.max(1, cols.length) * (NODE_W + COL_GAP) - COL_GAP + 24;
  return { boxes, columns: cols, width, height: height + 20 };
}

/** The curve for an edge: side to side between columns, an arc on the left within one. An edge
 *  that skips a column runs along the gap between two rows, so it never passes behind a box in
 *  the columns between (where it would look as if that box were the one it came from). */
export function edgePath(a: Box, b: Box): string {
  const ay = a.y + a.h / 2, by = b.y + b.h / 2;
  if (a.col === b.col) {
    const bend = 30 + Math.min(50, Math.abs(by - ay) * 0.12);
    return `M ${a.x} ${ay} C ${a.x - bend} ${ay}, ${b.x - bend} ${by}, ${b.x} ${by}`;
  }
  const [x1, x2] = a.col < b.col ? [a.x + a.w, b.x] : [a.x, b.x + b.w];
  if (Math.abs(a.col - b.col) > 1) {
    // Rows line up across columns, so the gap under the lower of the two rows is free everywhere.
    const lane = Math.max(a.y, b.y) + NODE_H + ROW_GAP / 2;
    const d = x2 > x1 ? 1 : -1;
    const turn = COL_GAP / 2;
    return `M ${x1} ${ay} C ${x1 + d * turn * 0.7} ${ay}, ${x1 + d * turn * 0.3} ${lane}, ${x1 + d * turn} ${lane} `
      + `L ${x2 - d * turn} ${lane} C ${x2 - d * turn * 0.3} ${lane}, ${x2 - d * turn * 0.7} ${by}, ${x2} ${by}`;
  }
  const mid = (x1 + x2) / 2;
  return `M ${x1} ${ay} C ${mid} ${ay}, ${mid} ${by}, ${x2} ${by}`;
}

/** Break words into at most `lines` lines of about `max` characters; the last ends in "…" if cut. */
export function wrap(text: string, max: number, lines: number): string[] {
  const words = text.replace(/\s+/g, " ").trim().split(" ").filter(Boolean);
  const out: string[] = [];
  let cur = "";
  let i = 0;
  for (; i < words.length; i++) {
    const w = words[i]!;
    const next = cur ? `${cur} ${w}` : w;
    if (next.length <= max) { cur = next; continue; }
    if (cur) out.push(cur);
    if (out.length === lines) { cur = ""; break; }
    cur = w.length > max ? w.slice(0, max - 1) + "…" : w;
  }
  if (cur && out.length < lines) out.push(cur);
  const cut = i < words.length;
  if (cut && out.length) {
    let last = out[out.length - 1]!.replace(/…$/, "");
    while (last.length + 1 > max && last.includes(" ")) last = last.slice(0, last.lastIndexOf(" "));
    out[out.length - 1] = (last.length + 1 > max ? last.slice(0, max - 1) : last) + "…";
  }
  return out;
}

/** Arrow-key movement over a grid of columns (or lanes): returns the id to focus next. */
export function step(columns: string[][], current: string, key: string, along: "rows" | "columns" = "rows"): string | null {
  let c = columns.findIndex((ids) => ids.includes(current));
  if (c < 0) return null;
  let r = columns[c]!.indexOf(current);
  const inLine = along === "rows" ? ["ArrowUp", "ArrowDown"] : ["ArrowLeft", "ArrowRight"];
  const across = along === "rows" ? ["ArrowLeft", "ArrowRight"] : ["ArrowUp", "ArrowDown"];
  if (key === "Home") return columns[c]![0] ?? null;
  if (key === "End") return columns[c]![columns[c]!.length - 1] ?? null;
  if (inLine.includes(key)) {
    r += key === inLine[0] ? -1 : 1;
    return columns[c]![r] ?? null;
  }
  if (across.includes(key)) {
    const dir = key === across[0] ? -1 : 1;
    const from = columns[c]!.length > 1 ? r / (columns[c]!.length - 1) : 0;
    for (c += dir; c >= 0 && c < columns.length; c += dir) {
      const ids = columns[c]!;
      if (!ids.length) continue;
      return ids[Math.round(from * (ids.length - 1))] ?? null;
    }
  }
  return null;
}

/** Linear time scale onto [x0, x1]; a single instant sits in the middle. */
export function timeScale(start: number, end: number, x0: number, x1: number): (t: number) => number {
  if (end <= start) return () => (x0 + x1) / 2;
  return (t) => x0 + ((t - start) / (end - start)) * (x1 - x0);
}

/** WCAG relative-luminance contrast ratio between two #rrggbb colours. */
export function contrast(a: string, b: string): number {
  const lum = (hex: string) => {
    const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255).map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return 0.2126 * c[0]! + 0.7152 * c[1]! + 0.0722 * c[2]!;
  };
  const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p) as [number, number];
  return (x + 0.05) / (y + 0.05);
}

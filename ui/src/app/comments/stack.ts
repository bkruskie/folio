// Where each margin balloon goes (ADR-0066), as Word does: each wants the top of the line its
// words are on; balloons never overlap (a later one is pushed down below the one before); the
// active one is placed first at its line and the others make room around it. Pure: positions in,
// positions out (unit-tested in stack.test.ts).

export interface Wanted {
  id: string;
  /** The top of the anchor's line, in the margin's coordinates. */
  anchor: number;
  /** The balloon's measured height. */
  height: number;
}
export interface Placed { id: string; top: number }

/** Stack balloons in order of their anchors (ties keep the given order), `gap` apart, none above
 *  `min`. With `active`, that balloon sits exactly at its anchor and the ones above it move up
 *  (never above `min`; if there is no room they push it down). */
export function stack(items: Wanted[], gap = 8, active: string | null = null, min = 0): Placed[] {
  const order = items.map((w, i) => ({ ...w, i })).sort((a, b) => a.anchor - b.anchor || a.i - b.i);
  const top = new Map<string, number>();
  const at = order.findIndex((w) => w.id === active);
  if (at < 0) {
    let floor = min;
    for (const w of order) {
      const y = Math.max(w.anchor, floor);
      top.set(w.id, y);
      floor = y + w.height + gap;
    }
  } else {
    // The active balloon at its line; those after it pushed down from it.
    const a = order[at]!;
    // Above it: placed upwards from it, each as low as its anchor allows.
    let ceiling = a.anchor;
    const above: { id: string; y: number }[] = [];
    for (let k = at - 1; k >= 0; k -= 1) {
      const w = order[k]!;
      const y = Math.min(w.anchor, ceiling - gap - w.height);
      above.push({ id: w.id, y });
      ceiling = y;
    }
    // Too high: shift them down (and the active one with them) so the first starts at `min`.
    const shift = above.length ? Math.max(0, min - Math.min(...above.map((x) => x.y))) : Math.max(0, min - a.anchor);
    for (const x of above) top.set(x.id, x.y + shift);
    let floor = a.anchor + shift;
    top.set(a.id, floor);
    floor += a.height + gap;
    for (let k = at + 1; k < order.length; k += 1) {
      const w = order[k]!;
      const y = Math.max(w.anchor, floor);
      top.set(w.id, y);
      floor = y + w.height + gap;
    }
  }
  return items.map((w) => ({ id: w.id, top: top.get(w.id)! }));
}

/** The margin's height needed for these balloons. */
export function stackHeight(placed: Placed[], heights: Map<string, number>): number {
  return placed.reduce((m, p) => Math.max(m, p.top + (heights.get(p.id) ?? 0)), 0);
}

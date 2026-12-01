// Window layout: side panel widths and collapse, and distraction-free writing mode.
//
// Presentation state of this window only (not a record, not audited). Panel sizes are remembered
// in the web view's storage; every access is guarded, and anything missing or malformed falls back
// to the defaults. Writing mode is not remembered: each start shows the full workspace.
//
// The state is applied to <html> as CSS variables (--fo-left-w, --fo-right-w) and attributes
// (data-left / data-right = "collapsed", data-writing = "on"); layout.css does the rest.

export type Side = "left" | "right";
export interface PanelState { width: number; collapsed: boolean }
export interface LayoutState { left: PanelState; right: PanelState; writing: boolean }

export const PANEL_KEY = "folio.panels.v1";
export const PANEL_LIMITS: Record<Side, { min: number; max: number; initial: number }> = {
  left: { min: 180, max: 480, initial: 256 },
  right: { min: 260, max: 600, initial: 340 },
};

const defaults = (): LayoutState => ({
  left: { width: PANEL_LIMITS.left.initial, collapsed: false },
  right: { width: PANEL_LIMITS.right.initial, collapsed: false },
  writing: false,
});

export const clampWidth = (side: Side, w: number) =>
  Math.round(Math.min(PANEL_LIMITS[side].max, Math.max(PANEL_LIMITS[side].min, w)));

function readPanels(): Pick<LayoutState, "left" | "right"> {
  const d = defaults();
  let raw: unknown = null;
  try {
    const text = globalThis.localStorage?.getItem(PANEL_KEY);
    raw = text ? JSON.parse(text) : null;
  } catch {
    raw = null;
  }
  const one = (side: Side, v: unknown): PanelState => {
    if (!v || typeof v !== "object") return d[side];
    const o = v as Record<string, unknown>;
    return {
      width: typeof o.width === "number" && Number.isFinite(o.width) ? clampWidth(side, o.width) : d[side].width,
      collapsed: typeof o.collapsed === "boolean" ? o.collapsed : d[side].collapsed,
    };
  };
  const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  return { left: one("left", o.left), right: one("right", o.right) };
}

function writePanels(s: LayoutState) {
  try {
    globalThis.localStorage?.setItem(PANEL_KEY, JSON.stringify({ left: s.left, right: s.right }));
  } catch {
    /* storage full or unavailable: sizes are a convenience, never required */
  }
}

let state: LayoutState | null = null;
const listeners = new Set<() => void>();

function current(): LayoutState {
  if (!state) { state = { ...defaults(), ...readPanels() }; apply(state); }
  return state;
}

function apply(s: LayoutState, root: HTMLElement | undefined = globalThis.document?.documentElement) {
  if (!root) return;
  root.style.setProperty("--fo-left-w", `${s.left.width}px`);
  root.style.setProperty("--fo-right-w", `${s.right.width}px`);
  for (const side of ["left", "right"] as const) {
    if (s[side].collapsed) root.setAttribute(`data-${side}`, "collapsed");
    else root.removeAttribute(`data-${side}`);
  }
  if (s.writing) root.setAttribute("data-writing", "on");
  else root.removeAttribute("data-writing");
}

function update(next: LayoutState, persist: boolean) {
  state = next;
  apply(next);
  if (persist) writePanels(next);
  for (const l of listeners) l();
}

export function subscribeLayout(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
export const layoutSnapshot = (): LayoutState => current();

export function setPanelWidth(side: Side, width: number): void {
  const s = current();
  const w = clampWidth(side, width);
  if (w === s[side].width) return;
  update({ ...s, [side]: { ...s[side], width: w } }, true);
}

export function setCollapsed(side: Side, collapsed: boolean): void {
  const s = current();
  if (s[side].collapsed === collapsed) return;
  update({ ...s, [side]: { ...s[side], collapsed } }, true);
}

export function setWriting(on: boolean): void {
  const s = current();
  if (s.writing === on) return;
  update({ ...s, writing: on }, false);
}

/** Forget the in-memory layout and read it again from storage (tests; a fresh window). */
export function resetLayout(): void {
  state = null;
  const root = globalThis.document?.documentElement;
  if (root) {
    for (const a of ["data-left", "data-right", "data-writing"]) root.removeAttribute(a);
    root.style.removeProperty("--fo-left-w");
    root.style.removeProperty("--fo-right-w");
  }
  for (const l of listeners) l();
}

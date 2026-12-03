// Accessibility preferences of this window (Settings › Accessibility): text size for the
// interface and for the paper view, contrast, an easier-to-read typeface, underlined links and
// larger click targets. Motion is not here: the core saves the motion level with the theme
// (appearance.ts), and the settings dialog changes it there.
//
// Like the panel sizes (layout.ts) these are presentation state, not records: they are kept in
// the web view's storage, every access is guarded, and anything missing or malformed falls back to
// the default. Nothing here changes a paper or an export.
//
// They are applied to <html> as attributes and variables:
//   --fo-ui-scale, --fo-paper-scale   text size (zoom) of the interface and of the paper/source page
//   data-contrast="high"|"standard"   high contrast; no attribute means "follow the OS"
//                                     (prefers-contrast: more), handled in tokens.css
//   data-font="hyperlegible"          Atkinson Hyperlegible for the interface
//   data-font-paper="hyperlegible"    and for the paper and source pages on screen (not exports)
//   data-links="underline"            every link and link-like button underlined
//   data-targets="large"              controls at least 44 px tall
import { useSyncExternalStore } from "react";

export type ContrastChoice = "system" | "standard" | "high";
export type FontChoice = "standard" | "hyperlegible";

export interface A11yPrefs {
  /** Interface text size, 0.9–2 (1 = as designed; 2 = WCAG 1.4.4's 200%). */
  uiScale: number;
  /** Paper and source page text size on screen, 0.8–2 (on top of the paper's own zoom). */
  paperScale: number;
  contrast: ContrastChoice;
  font: FontChoice;
  /** Use the easier-to-read typeface on the paper and source pages too (screen only). */
  fontInPaper: boolean;
  underlineLinks: boolean;
  largeTargets: boolean;
}

export const A11Y_KEY = "folio.accessibility.v1";
export const UI_SCALES = [0.9, 1, 1.1, 1.25, 1.4, 1.6, 1.8, 2] as const;
export const PAPER_SCALES = [0.8, 1, 1.15, 1.3, 1.5, 1.75, 2] as const;

export const A11Y_DEFAULTS: A11yPrefs = {
  uiScale: 1, paperScale: 1, contrast: "system", font: "standard", fontInPaper: false, underlineLinks: false, largeTargets: false,
};

const clamp = (v: unknown, lo: number, hi: number, d: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v * 100) / 100)) : d;
const oneOf = <T extends string>(v: unknown, all: readonly T[], d: T): T => (all.includes(v as T) ? (v as T) : d);
const bool = (v: unknown, d: boolean) => (typeof v === "boolean" ? v : d);

/** Read what was saved; anything malformed falls back to the default, value by value. */
export function parsePrefs(raw: unknown): A11yPrefs {
  const d = A11Y_DEFAULTS;
  const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  return {
    uiScale: clamp(o.uiScale, 0.9, 2, d.uiScale),
    paperScale: clamp(o.paperScale, 0.8, 2, d.paperScale),
    contrast: oneOf(o.contrast, ["system", "standard", "high"] as const, d.contrast),
    font: oneOf(o.font, ["standard", "hyperlegible"] as const, d.font),
    fontInPaper: bool(o.fontInPaper, d.fontInPaper),
    underlineLinks: bool(o.underlineLinks, d.underlineLinks),
    largeTargets: bool(o.largeTargets, d.largeTargets),
  };
}

function read(): A11yPrefs {
  try {
    const text = globalThis.localStorage?.getItem(A11Y_KEY);
    return parsePrefs(text ? JSON.parse(text) : null);
  } catch {
    return { ...A11Y_DEFAULTS };
  }
}

let state: A11yPrefs | null = null;
const listeners = new Set<() => void>();

export function a11ySnapshot(): A11yPrefs {
  if (!state) { state = read(); applyA11y(state); }
  return state;
}
export function subscribeA11y(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}

/** Change some preferences, apply them at once and remember them. */
export function setA11y(next: Partial<A11yPrefs>): void {
  state = parsePrefs({ ...a11ySnapshot(), ...next });
  applyA11y(state);
  try { globalThis.localStorage?.setItem(A11Y_KEY, JSON.stringify(state)); } catch { /* a convenience, never required */ }
  for (const l of listeners) l();
}

export function resetA11y(): void {
  setA11y({ ...A11Y_DEFAULTS });
}

/** Forget the cached state (tests, or a new window). */
export function reloadA11y(): void {
  state = null;
  a11ySnapshot();
  for (const l of listeners) l();
}

function attr(root: HTMLElement, name: string, value: string | null) {
  if (value == null) root.removeAttribute(name);
  else root.setAttribute(name, value);
}

/** Put the preferences on the document. */
export function applyA11y(p: A11yPrefs, root: HTMLElement | undefined = globalThis.document?.documentElement): void {
  if (!root) return;
  root.style.setProperty("--fo-ui-scale", String(p.uiScale));
  root.style.setProperty("--fo-paper-scale", String(p.paperScale));
  attr(root, "data-contrast", p.contrast === "system" ? null : p.contrast);
  attr(root, "data-font", p.font === "hyperlegible" ? "hyperlegible" : null);
  attr(root, "data-font-paper", p.font === "hyperlegible" && p.fontInPaper ? "hyperlegible" : null);
  attr(root, "data-links", p.underlineLinks ? "underline" : null);
  attr(root, "data-targets", p.largeTargets ? "large" : null);
}

/** Whether high contrast is showing now (chosen, or asked for by the OS). */
export function highContrastActive(p: A11yPrefs = a11ySnapshot()): boolean {
  if (p.contrast !== "system") return p.contrast === "high";
  return typeof matchMedia === "function" && matchMedia("(prefers-contrast: more)").matches;
}

export function useA11y(): A11yPrefs {
  return useSyncExternalStore(subscribeA11y, a11ySnapshot, a11ySnapshot);
}

/** Step to the next or previous size in a list (for the keyboard shortcuts). */
export function stepScale(list: readonly number[], now: number, by: 1 | -1): number {
  const i = list.findIndex((v) => v >= now - 0.001);
  const at = i < 0 ? list.length - 1 : i;
  return list[Math.min(list.length - 1, Math.max(0, at + by))]!;
}

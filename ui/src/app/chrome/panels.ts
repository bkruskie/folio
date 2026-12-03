// Which side panels the student has pinned (ADR-0065). Panels open when an action needs them and
// close when it is done; a pinned panel stays open, also in the next session. Presentation state
// of this window only (not a record), kept in the web view's storage and guarded like the panel
// sizes (layout.ts): anything missing or malformed means "not pinned".
import { useSyncExternalStore } from "react";
import { layoutSnapshot, setCollapsed, type Side } from "../layout.ts";

export type PinKey = Side | "paper";
export const PIN_KEY = "folio.pins.v1";

let pins: Record<PinKey, boolean> | null = null;
const listeners = new Set<() => void>();

function read(): Record<PinKey, boolean> {
  let raw: unknown = null;
  try { const t = globalThis.localStorage?.getItem(PIN_KEY); raw = t ? JSON.parse(t) : null; } catch { raw = null; }
  const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  return { left: o.left === true, right: o.right === true, paper: o.paper === true };
}
function all(): Record<PinKey, boolean> { pins ??= read(); return pins; }

export const isPinned = (k: PinKey): boolean => all()[k];
export function setPinned(k: PinKey, on: boolean): void {
  pins = { ...all(), [k]: on };
  try { globalThis.localStorage?.setItem(PIN_KEY, JSON.stringify(pins)); } catch { /* a convenience, never required */ }
  for (const l of listeners) l();
}
export function subscribePins(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; }
const snap = () => all();
export const usePins = () => useSyncExternalStore(subscribePins, snap, snap);

/** Forget the in-memory pins (tests; a fresh window). */
export function resetPins(): void { pins = null; for (const l of listeners) l(); }

/** A window opens on the paper: a side panel that is not pinned starts closed. */
export function closeUnpinnedPanels(): void {
  for (const side of ["left", "right"] as const) if (!isPinned(side) && !layoutSnapshot()[side].collapsed) setCollapsed(side, true);
}
/** An action that needs a side panel opens it. */
export const openPanel = (side: Side): void => setCollapsed(side, false);
/** The task is done: the panel closes unless the student pinned it. */
export function donePanel(side: Side): void { if (!isPinned(side)) setCollapsed(side, true); }

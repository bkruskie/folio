// Zoom, at the right end of the status bar as in Word (ADR-0065): − and +, a slider, and the
// percentage, which opens a short menu (50–200%, fit the width, the whole page). Ctrl+scroll and
// Ctrl+= / Ctrl+− over the page still zoom. It changes how the page is shown, never the paper.
import { useEffect, useRef, useState } from "react";
import { Minus, Plus } from "lucide-react";
import { keyLabel } from "../commands.ts";
import { paperSnapshot, usePaperChrome } from "./paperBridge.ts";
import { RS } from "./ribbonStrings.ts";

const clampZoom = (z: number) => Math.min(2, Math.max(0.5, Math.round(z * 100) / 100));
const Z = RS.zoom;

// Auto (the default): 100% when the page fits the canvas, else as wide as fits, never above 100%;
// any zoom the student chooses switches to manual. Remembered per user.
const ZOOM_KEY = "folio.zoom.v1";
let auto = (() => { try { return JSON.parse(globalThis.localStorage?.getItem(ZOOM_KEY) ?? "{}").auto !== false; } catch { return true; } })();
const autoListeners = new Set<() => void>();
export const zoomIsAuto = () => auto;
export function setZoomAuto(on: boolean): void {
  if (auto === on) return;
  auto = on;
  try { globalThis.localStorage?.setItem(ZOOM_KEY, JSON.stringify({ auto: on })); } catch { /* a convenience */ }
  for (const l of autoListeners) l();
}
/** Set the open paper's zoom (from anywhere: the status bar, Ctrl+scroll); a chosen zoom is manual. */
export function setPaperZoom(z: number): void {
  const p = paperSnapshot();
  setZoomAuto(false);
  if (p) p.onView({ ...p.view, zoom: clampZoom(z) });
}
/** The zoom Auto would use now (null while the page cannot be measured). */
function autoZoom(): number | null {
  const z = fitZoom("width");
  return z == null ? null : clampZoom(Math.min(1, z));
}

/** The comment margin's width with its gap (MARGIN_W + GAP in comments/MarginComments.tsx). */
const COMMENT_MARGIN = 264 + 18;

let opener: (() => void) | null = null;
/** View › Zoom: opens the zoom choices at the status bar. */
export function openZoomMenu(): void { opener?.(); }

export function fitZoom(kind: "width" | "page"): number | null {
  const p = paperSnapshot();
  const sheet = (p?.editor.view.dom as HTMLElement | undefined)?.closest<HTMLElement>(".fo-sheet");
  const scroller = sheet?.parentElement;
  if (!p || !sheet || !scroller) return null;
  const r = sheet.getBoundingClientRect();
  if (!r.width) return null;
  const natural = { w: r.width / p.view.zoom, h: (r.width / p.view.zoom) * (11 / 8.5) };
  // Comments in the margin take their room beside the page (ADR-0066).
  const margin = scroller.dataset.margin ? COMMENT_MARGIN : 0;
  return kind === "width" ? (scroller.clientWidth - 48 - margin) / natural.w : (scroller.clientHeight - 48) / natural.h;
}

export function ZoomControl() {
  const paper = usePaperChrome();
  const [menu, setMenu] = useState(false);
  const [isAuto, setIsAuto] = useState(auto);
  useEffect(() => { const l = () => setIsAuto(auto); autoListeners.add(l); return () => { autoListeners.delete(l); }; }, []);
  // Auto: fit again whenever the canvas changes size (window, panels, outline).
  // The zooms Auto set lately: two fits in quick succession (a resize and the comment margin
  // appearing) must not read as the student choosing a zoom.
  const setBy = useRef<number[]>([]);
  const lastZoom = useRef<number | null>(null);
  const editor = paper?.editor ?? null;
  useEffect(() => {
    if (!isAuto || !editor) return;
    const scroller = (editor.view.dom as HTMLElement).closest<HTMLElement>(".fo-sheet")?.parentElement;
    if (!scroller || typeof ResizeObserver === "undefined") return;
    const fit = () => {
      const p = paperSnapshot();
      const z = autoZoom();
      if (!p || z == null || Math.abs(z - p.view.zoom) < 0.01) return;
      setBy.current = [...setBy.current.slice(-3), z];
      p.onView({ ...p.view, zoom: z });
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(scroller);
    // The comment margin appearing or going changes the room for the page.
    window.addEventListener("folio:refit", fit);
    return () => { ro.disconnect(); window.removeEventListener("folio:refit", fit); };
  }, [isAuto, editor]);
  // A zoom changed by something else (Ctrl+= in the page, View › 100%) is the student's: manual.
  const zoomNow = paper?.view.zoom;
  useEffect(() => {
    // Judge only a change of zoom: turning Auto on (zoom not changed yet) is not a choice.
    const changed = lastZoom.current != null && zoomNow != null && Math.abs(zoomNow - lastZoom.current) > 0.005;
    lastZoom.current = zoomNow ?? null;
    if (!changed || !isAuto || zoomNow == null || !setBy.current.length) return;
    if (setBy.current.every((z) => Math.abs(zoomNow - z) > 0.005)) setZoomAuto(false);
  }, [zoomNow, isAuto]);
  const root = useRef<HTMLSpanElement>(null);
  // Ctrl+scroll over the page zooms it.
  useEffect(() => {
    const wheel = (e: WheelEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return;
      const t = e.target as HTMLElement | null;
      if (!t?.closest?.(".fo-paper-scroll")) return;
      const p = paperSnapshot();
      if (!p) return;
      e.preventDefault();
      setPaperZoom(p.view.zoom + (e.deltaY < 0 ? 0.1 : -0.1));
    };
    window.addEventListener("wheel", wheel, { passive: false });
    return () => window.removeEventListener("wheel", wheel);
  }, []);
  useEffect(() => {
    if (!menu) return;
    const away = (e: MouseEvent) => { if (!root.current?.contains(e.target as Node)) setMenu(false); };
    document.addEventListener("mousedown", away);
    setTimeout(() => root.current?.querySelector<HTMLElement>(".fo-zoom-menu button[aria-current='true'], .fo-zoom-menu button")?.focus(), 0);
    return () => document.removeEventListener("mousedown", away);
  }, [menu]);
  useEffect(() => { opener = () => setMenu(true); return () => { opener = null; }; }, []);
  if (!paper) return null;
  const pct = Math.round(paper.view.zoom * 100);
  const choose = (z: number | null) => { setMenu(false); if (z != null) setPaperZoom(z); root.current?.querySelector<HTMLElement>(".fo-zoom-pct")?.focus(); };
  return (
    <span className="fo-zoom" ref={root} role="group" aria-label={Z.label}
      onKeyDown={(e) => {
        if (!menu) return;
        if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); choose(null); }
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          const items = [...(root.current?.querySelectorAll<HTMLElement>(".fo-zoom-menu button") ?? [])];
          const at = items.indexOf(document.activeElement as HTMLElement);
          e.preventDefault();
          items[(at + (e.key === "ArrowDown" ? 1 : -1) + items.length) % items.length]?.focus();
        }
      }}>
      <button type="button" className="fo-iconbtn" aria-label={Z.out} data-tip={`${Z.out} (${keyLabel("Mod+-")})`} disabled={pct <= 50} onClick={() => setPaperZoom(paper.view.zoom - 0.1)}>
        <Minus size={13} aria-hidden="true" focusable="false" />
      </button>
      <input type="range" className="fo-zoom-slider" min={50} max={200} step={10} value={pct} aria-label={Z.label} aria-valuetext={`${pct}%`}
        onChange={(e) => setPaperZoom(Number(e.target.value) / 100)} />
      <button type="button" className="fo-iconbtn" aria-label={Z.in} data-tip={`${Z.in} (${keyLabel("Mod+=")})`} disabled={pct >= 200} onClick={() => setPaperZoom(paper.view.zoom + 0.1)}>
        <Plus size={13} aria-hidden="true" focusable="false" />
      </button>
      <button type="button" className="fo-zoom-pct" aria-haspopup="true" aria-expanded={menu} aria-label={isAuto ? Z.chooseAuto(pct) : Z.choose(pct)} onClick={() => setMenu(!menu)}>{isAuto ? `${Z.auto} · ${pct}%` : `${pct}%`}</button>
      {menu ? (
        <span className="fo-zoom-menu" role="group" aria-label={Z.label}>
          <button type="button" aria-current={isAuto ? "true" : undefined} onClick={() => { setZoomAuto(true); setMenu(false); }}>{Z.autoLong}</button>
          {[50, 75, 100, 125, 150, 200].map((z) => (
            <button key={z} type="button" aria-current={z === pct ? "true" : undefined} onClick={() => choose(z / 100)}>{z}%</button>
          ))}
          <button type="button" onClick={() => choose(fitZoom("width"))}>{Z.fitWidth}</button>
          <button type="button" onClick={() => choose(fitZoom("page"))}>{Z.wholePage}</button>
        </span>
      ) : null}
    </span>
  );
}

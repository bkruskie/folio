// Side panel handles (collapse and resize) and the distraction-free writing mode toggle.
// Both only change presentation (layout.ts); nothing here touches records.
import { useEffect, useRef, useSyncExternalStore, type KeyboardEvent, type PointerEvent } from "react";
import { Maximize2, Minimize2, PanelLeftClose, PanelLeftOpen, PanelRightClose, PanelRightOpen } from "lucide-react";
import {
  PANEL_LIMITS, layoutSnapshot, setCollapsed, setPanelWidth, setWriting, subscribeLayout, type Side,
} from "./layout.ts";
import { t, useT } from "../i18n/index.ts";
import "./layout.css";

export function useLayout() {
  return useSyncExternalStore(subscribeLayout, layoutSnapshot, layoutSnapshot);
}

const STEP = 16;

/** Sits between a side panel and the page: a button to hide or show the panel, and a separator
 *  that resizes it by dragging or with the arrow keys (Home/End for smallest/largest). */
export function PanelHandle({ side }: { side: Side }) {
  const t = useT();
  const layout = useLayout();
  const panel = layout[side];
  const drag = useRef<{ x: number; w: number } | null>(null);
  // Moving right widens the left panel and narrows the right one.
  const sign = side === "left" ? 1 : -1;
  const { min, max } = PANEL_LIMITS[side];
  const Icon = side === "left"
    ? (panel.collapsed ? PanelLeftOpen : PanelLeftClose)
    : (panel.collapsed ? PanelRightOpen : PanelRightClose);

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    drag.current = { x: e.clientX, w: panel.width };
    e.currentTarget.setPointerCapture?.(e.pointerId);
    e.preventDefault();
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    if (!drag.current) return;
    setPanelWidth(side, drag.current.w + sign * (e.clientX - drag.current.x));
  };
  const onPointerUp = (e: PointerEvent<HTMLDivElement>) => {
    drag.current = null;
    e.currentTarget.releasePointerCapture?.(e.pointerId);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const by = e.shiftKey ? STEP * 4 : STEP;
    if (e.key === "ArrowLeft") setPanelWidth(side, panel.width - sign * by);
    else if (e.key === "ArrowRight") setPanelWidth(side, panel.width + sign * by);
    else if (e.key === "Home") setPanelWidth(side, min);
    else if (e.key === "End") setPanelWidth(side, max);
    else return;
    e.preventDefault();
  };

  return (
    // A small landmark of its own, so its two controls are not loose between the panels.
    <section className="fo-handle" data-side={side} data-collapsed={panel.collapsed || undefined} aria-label={t("shell.panelSize", { side })}>
      <button type="button" className="fo-handle-toggle" aria-expanded={!panel.collapsed}
        aria-label={panel.collapsed ? t("shell.showPanel", { side }) : t("shell.hidePanel", { side })}
        title={panel.collapsed ? t("shell.showPanel", { side }) : t("shell.hidePanel", { side })}
        onClick={() => setCollapsed(side, !panel.collapsed)}>
        <Icon size={15} aria-hidden="true" />
      </button>
      {panel.collapsed ? null : (
        <div className="fo-handle-grip" role="separator" tabIndex={0} aria-orientation="vertical"
          aria-label={t("shell.resizePanel", { side })} aria-valuemin={min} aria-valuemax={max} aria-valuenow={panel.width}
          aria-valuetext={t("shell.pixelsWide", { width: panel.width })}
          onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={onPointerUp}
          onKeyDown={onKeyDown} />
      )}
    </section>
  );
}

/** Distraction-free writing: hides the side panels and keeps the paper. Esc leaves it. */
export function WritingModeToggle() {
  const t = useT();
  const { writing } = useLayout();
  useEffect(() => {
    if (!writing) return;
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && !e.defaultPrevented) setWriting(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [writing]);
  // Leaving the project (the toggle unmounts) leaves writing mode too.
  useEffect(() => () => setWriting(false), []);
  const Icon = writing ? Minimize2 : Maximize2;
  return (
    <button type="button" className="fo-writing-toggle" aria-pressed={writing}
      title={writing ? t("shell.leaveWritingModeEsc") : t("shell.writingModeHideTheSide")}
      onClick={() => setWriting(!writing)}>
      <Icon size={14} aria-hidden="true" />
      <span>{writing ? t("shell.leaveWritingMode") : t("shell.writingMode")}</span>
    </button>
  );
}

/** In a narrow window (small screen or large text) the side panels sit under the page
 *  (app.css). Choosing something in the project panel (a source, a tool, a source's details)
 *  changes the page, which is then above, out of sight: bring the page back into view. Fields,
 *  "Why?" help and menus in the panel are left alone. Presentation only. */
export function FollowPageWhenStacked() {
  useEffect(() => {
    const onClick = (e: MouseEvent) => {
      const tx = e.target as Element | null;
      const left = document.getElementById("fo-left");
      const main = document.getElementById("fo-main");
      const btn = tx?.closest?.("button");
      if (!left || !main || !btn || !left.contains(btn)) return;
      if (btn.closest(".fo-help, .fo-more, .fo-srcfilter, .fo-pkg, .fo-capture, .fo-new") || btn.hasAttribute("aria-expanded")) return;
      const body = main.parentElement;
      if (!body || getComputedStyle(body).flexDirection !== "column") return;
      // After React has drawn the new page.
      requestAnimationFrame(() => requestAnimationFrame(() => main.scrollIntoView({ block: "start" })));
    };
    document.addEventListener("click", onClick);
    return () => document.removeEventListener("click", onClick);
  }, []);
  return null;
}

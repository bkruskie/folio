// Tooltips for the window's chrome (ADR-0065), drawn in one layer above everything, so a tooltip
// is never cut off by the ribbon's row or the window's edge: below the tool (above it in the status
// bar), kept inside the window. It shows on hover and on keyboard focus, as the CSS tooltips do
// elsewhere; the words are the control's data-tip (its name is already its accessible name, so the
// layer is hidden from screen readers). A button whose menu or gallery is open shows no tooltip,
// so the tip never covers the menu's first tiles (ADR-0076): the tip goes the moment the button's
// aria-expanded turns true (by mouse, keyboard or KeyTip), and does not come back while it is open.
import { useEffect, useRef, useState } from "react";

const SCOPE = ".fo-head, .fo-status, .fo-panelframe-head, .fo-outline";

/** Whether the control's own menu, gallery or panel is open. */
export function menuOpen(el: Element): boolean {
  return el.getAttribute("aria-expanded") === "true";
}

export function TipLayer() {
  const [tip, setTip] = useState<{ text: string; x: number; y: number; above: boolean } | null>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    let current: HTMLElement | null = null;
    const show = (el: HTMLElement | null) => {
      const t = el?.closest<HTMLElement>("[data-tip]");
      if (t && menuOpen(t)) { current = null; setTip(null); return; }
      if (!t || !t.closest(SCOPE) || t.closest(".fo-rb-menu, .fo-swatch-pop")) { if (current && !el?.closest("[data-tip]")) { current = null; setTip(null); } return; }
      if (t === current) return;
      current = t;
      const r = t.getBoundingClientRect();
      const above = !!t.closest(".fo-status");
      setTip({ text: t.dataset.tip ?? "", x: r.left, y: above ? r.top - 6 : r.bottom + 6, above });
    };
    const over = (e: PointerEvent) => show(e.target as HTMLElement);
    const focus = (e: FocusEvent) => { const t = e.target as HTMLElement; if (t.matches?.(":focus-visible")) show(t); };
    const hide = () => { current = null; setTip(null); };
    document.addEventListener("pointerover", over);
    document.addEventListener("focusin", focus);
    document.addEventListener("focusout", hide);
    document.addEventListener("pointerdown", hide);
    document.addEventListener("keydown", (e) => { if (e.key === "Escape") hide(); });
    window.addEventListener("scroll", hide, true);
    // A menu opening under the tip (its button's aria-expanded turning true) hides it at once.
    const watch = new MutationObserver((records) => {
      if (records.some((r) => r.target instanceof HTMLElement && menuOpen(r.target) && (r.target === current || r.target.contains(current)))) hide();
    });
    watch.observe(document.body, { subtree: true, attributes: true, attributeFilter: ["aria-expanded"] });
    return () => {
      watch.disconnect();
      document.removeEventListener("pointerover", over); document.removeEventListener("focusin", focus);
      document.removeEventListener("focusout", hide); document.removeEventListener("pointerdown", hide); window.removeEventListener("scroll", hide, true);
    };
  }, []);
  // Keep it inside the window once its width is known.
  useEffect(() => {
    const el = box.current;
    if (!el || !tip) return;
    const w = el.offsetWidth, h = el.offsetHeight;
    const x = Math.max(4, Math.min(tip.x, window.innerWidth - w - 4));
    const y = tip.above ? Math.max(4, tip.y - h) : Math.min(tip.y, window.innerHeight - h - 4);
    el.style.setProperty("--tip-x", `${x}px`);
    el.style.setProperty("--tip-y", `${y}px`);
    el.dataset.ready = "";
  }, [tip]);
  if (!tip?.text) return null;
  return <div className="fo-tiplayer" ref={box} aria-hidden="true">{tip.text}</div>;
}

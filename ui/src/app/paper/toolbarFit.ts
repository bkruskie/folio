// How much room a toolbar has, as `data-fit` on it: "full" shows every tool's word, "compact"
// shows the less used tools as icons only, "icons" shows every tool as an icon. The name stays on
// each button and in its tooltip, so nothing is lost; CSS (paper.css) does the hiding.
//
// A ResizeObserver rather than a CSS container query: a container query would make the toolbar a
// containing block for the dialogs drawn from it (they are `position: fixed`), trapping them
// inside the bar.
import { useEffect, type RefObject } from "react";

export type Fit = "full" | "compact" | "icons";

/** The fit for a toolbar this many interface pixels wide. */
export function fitFor(width: number): Fit {
  if (width <= 0) return "full";
  if (width < 620) return "icons";
  if (width < 1180) return "compact";
  return "full";
}

export function useToolbarFit(ref: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const apply = () => { el.dataset.fit = fitFor(el.clientWidth); };
    apply();
    const ro = new ResizeObserver(apply);
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
}

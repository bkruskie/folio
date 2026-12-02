// A small "⋯" menu for the rare changes (withdraw a link, reword a note, take back a check):
// tucked away so they are there when needed and out of the way otherwise. Each item is a
// plain button; the menu closes after a choice or on Escape.
import { useEffect, useId, useRef, useState } from "react";
import { Ellipsis } from "lucide-react";
import "./moremenu.css";

export interface MoreItem {
  label: string;
  onSelect: () => void;
  disabled?: boolean;
}

export function MoreMenu({ label, items }: { label: string; items: MoreItem[] }) {
  const [open, setOpen] = useState(false);
  /** Opens to the right of the button when there is no room to its left in its panel. */
  const [toRight, setToRight] = useState(false);
  const id = useId();
  const root = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (root.current && !root.current.contains(e.target as Node)) setOpen(false); };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  if (!items.length) return null;
  return (
    <span className="fo-more" ref={root} onKeyDown={(e) => { if (e.key === "Escape") setOpen(false); }}>
      <button type="button" className="fo-more-button" aria-label={label} aria-expanded={open} aria-controls={id}
        data-tip={label} onClick={() => { if (!open && root.current) setToRight(noRoomLeft(root.current)); setOpen((v) => !v); }}><Ellipsis size={15} aria-hidden="true" /></button>
      {open ? (
        <span className={toRight ? "fo-more-list fo-more-list-right" : "fo-more-list"} id={id} role="group" aria-label={label}>
          {items.map((it) => (
            <button key={it.label} type="button" className="fo-more-item" disabled={it.disabled}
              onClick={() => { setOpen(false); it.onSelect(); }}>{it.label}</button>
          ))}
        </span>
      ) : null}
    </span>
  );
}

/** The menu (at least 200 px wide) opens leftwards from the button's right edge; inside a panel
 *  that clips its content, a button near the panel's left edge would put the menu out of sight
 *  (and under the panel's resize handle), so it opens rightwards there. */
export const MENU_WIDTH = 208;
export function noRoomLeft(el: HTMLElement): boolean {
  const right = el.getBoundingClientRect().right;
  for (let p = el.parentElement; p; p = p.parentElement) {
    const s = getComputedStyle(p);
    if (/(auto|scroll|hidden|clip)/.test(`${s.overflowX} ${s.overflowY}`)) return right - MENU_WIDTH < p.getBoundingClientRect().left;
  }
  return right - MENU_WIDTH < 0;
}

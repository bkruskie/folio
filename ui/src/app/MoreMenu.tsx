// A small "⋯" menu for the rare changes (withdraw a link, reword a note, take back a check):
// tucked away so they are there when needed and out of the way otherwise. Each item is a
// plain button; the menu closes after a choice or on Escape.
import { useEffect, useId, useRef, useState } from "react";
import "./moremenu.css";

export interface MoreItem {
  label: string;
  onSelect: () => void;
  disabled?: boolean;
}

export function MoreMenu({ label, items }: { label: string; items: MoreItem[] }) {
  const [open, setOpen] = useState(false);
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
        onClick={() => setOpen((v) => !v)}>⋯</button>
      {open ? (
        <span className="fo-more-list" id={id} role="group" aria-label={label}>
          {items.map((it) => (
            <button key={it.label} type="button" className="fo-more-item" disabled={it.disabled}
              onClick={() => { setOpen(false); it.onSelect(); }}>{it.label}</button>
          ))}
        </span>
      ) : null}
    </span>
  );
}

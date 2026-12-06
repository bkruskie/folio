// The small ⓘ beside a tool or a panel's name (ADR-0065): the picture does the talking, and the
// explanation is one click (or hover, or keyboard focus) away. A real button named "About <tool>";
// Enter or a click opens a short note with one or two sentences and "Read more in the guide",
// which goes to the guide at an anchor (`guide://<id>`); Esc closes it and focus stays on the
// button. Hovering or focusing the button shows the same note until the pointer or focus leaves.
import { useCallback, useEffect, useId, useLayoutEffect, useRef, useState, type CSSProperties } from "react";
import { BookOpen, Info } from "lucide-react";
import { RS } from "./ribbonStrings.ts";

/** A section of the guide (docs/guide/en/*.md, `{#id}` on a heading). guide/anchors.test.ts
 *  checks that every anchor named in the code is in the guide. */
export type GuideAnchor = string;

export const GUIDE_EVENT = "folio-guide";
/** Ask the window to open the guide at an anchor. */
export function openGuide(anchor: GuideAnchor): void {
  window.dispatchEvent(new CustomEvent(GUIDE_EVENT, { detail: { anchor: `guide://${anchor}` } }));
}

export function InfoTip({ title, text, anchor }: { title: string; text: string; anchor: GuideAnchor }) {
  const [open, setOpen] = useState(false);
  const [peek, setPeek] = useState(false);
  const id = useId();
  const root = useRef<HTMLSpanElement>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const close = useCallback(() => { setOpen(false); setPeek(false); }, []);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!root.current?.contains(e.target as Node)) close(); };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open, close]);
  const shown = open || peek;
  // The note is placed in the window's coordinates (fixed), kept inside the window and flipped
  // above the button near the bottom, so a narrow panel's edge never cuts it off.
  const box = useRef<HTMLSpanElement>(null);
  const [place, setPlace] = useState<CSSProperties | undefined>(undefined);
  useLayoutEffect(() => {
    if (!shown) { setPlace(undefined); return; }
    const b = btn.current?.getBoundingClientRect(); const el = box.current;
    if (!b || !el || typeof window === "undefined") return;
    const w = el.offsetWidth, h = el.offsetHeight, m = 8;
    const rtl = getComputedStyle(el).direction === "rtl";
    const left = Math.max(m, Math.min((rtl ? b.right - w : b.left), window.innerWidth - w - m));
    const below = b.bottom + 4;
    const top = below + h > window.innerHeight - m && b.top - 4 - h >= m ? b.top - 4 - h : below;
    // A containing block other than the window (a container or transform above) shifts fixed
    // boxes: measure where it landed and correct by the difference.
    el.style.position = "fixed"; el.style.left = `${left}px`; el.style.top = `${top}px`; el.style.insetInlineEnd = "auto"; el.style.bottom = "auto";
    const r = el.getBoundingClientRect();
    setPlace({ position: "fixed", left: left + (left - r.left), top: top + (top - r.top), insetInlineEnd: "auto", bottom: "auto" });
  }, [shown, open]);
  return (
    <span className="fo-infotip" ref={root} onMouseEnter={() => setPeek(true)} onMouseLeave={() => setPeek(false)}
      onKeyDown={(e) => { if (e.key === "Escape" && shown) { e.preventDefault(); e.stopPropagation(); close(); btn.current?.focus(); } }}>
      <button type="button" ref={btn} className="fo-infotip-btn" aria-label={RS.info.about(title)} aria-expanded={open}
        {...(shown ? { "aria-describedby": id } : {})}
        onFocus={() => setPeek(true)} onBlur={(e) => { if (!root.current?.contains(e.relatedTarget as Node)) { setPeek(false); setOpen(false); } }}
        onClick={() => setOpen((v) => !v)}>
        <Info size={14} aria-hidden="true" focusable="false" />
      </button>
      {shown ? (
        <span className="fo-infotip-box" id={id} role="note" ref={box} style={place}>
          <strong className="fo-infotip-title">{title}</strong>
          <span className="fo-infotip-text">{text}</span>
          {open ? (
            <button type="button" className="fo-quiet fo-infotip-more" onClick={() => { close(); openGuide(anchor); }}>
              <BookOpen size={13} aria-hidden="true" focusable="false" />{RS.info.more}
            </button>
          ) : null}
        </span>
      ) : null}
    </span>
  );
}

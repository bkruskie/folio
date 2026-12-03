// The small ⓘ beside a tool or a panel's name (ADR-0065): the picture does the talking, and the
// explanation is one click (or hover, or keyboard focus) away. A real button named "About <tool>";
// Enter or a click opens a short note with one or two sentences and "Read more in the guide",
// which goes to the guide at an anchor (`guide://<id>`); Esc closes it and focus stays on the
// button. Hovering or focusing the button shows the same note until the pointer or focus leaves.
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { BookOpen, Info } from "lucide-react";
import { RS } from "./ribbonStrings.ts";

/** Guide anchors used so far (the illustrated guide is written later). */
export type GuideAnchor = "sources" | "evidence" | "claims" | "record" | "next-steps" | "ribbon" | "keytips" | "panels" | "outline" | "assistant" | "reference" | "writing-check";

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
        <span className="fo-infotip-box" id={id} role="note">
          <strong className="fo-infotip-title">{title}</strong>
          <span className="fo-infotip-text">{text}</span>
          {open ? (
            <a className="fo-link fo-infotip-more" href={`#guide-${anchor}`} onClick={(e) => { e.preventDefault(); close(); openGuide(anchor); }}>
              <BookOpen size={13} aria-hidden="true" focusable="false" />{RS.info.more}
            </a>
          ) : null}
        </span>
      ) : null}
    </span>
  );
}

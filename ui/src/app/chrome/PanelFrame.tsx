// A side panel opened by an action (ADR-0065): a slim head with its name, a pin and a close
// button. Esc closes it (unless something inside it, such as a menu, used the key). Focus is never
// lost: a panel opened from the ribbon or the title row takes the focus, and closing it puts the
// focus back where it was when it opened (or on the page).
import { useEffect, useRef, type ReactNode } from "react";
import { Pin, PinOff, X } from "lucide-react";
import { announce } from "../../components/guide.tsx";
import { RS } from "./ribbonStrings.ts";

export interface PanelFrameProps {
  /** The panel's name, as in "Close the sources panel". */
  name: string;
  title: string;
  onClose: () => void;
  pinned: boolean;
  onPin: (on: boolean) => void;
  children: ReactNode;
  className?: string | undefined;
  /** Small tools in the head (an ⓘ note, an icon button). */
  tools?: ReactNode;
}

/** Where focus goes when nothing better is left: the paper's text, else the page. */
export function focusPage(): void {
  const el = document.querySelector<HTMLElement>(".fo-center .ProseMirror[contenteditable='true']") ?? document.getElementById("fo-main");
  if (!el) return;
  if (!el.hasAttribute("tabindex") && !el.isContentEditable) el.tabIndex = -1;
  el.focus();
}

export function PanelFrame({ name, title, onClose, pinned, onPin, children, className, tools }: PanelFrameProps) {
  const root = useRef<HTMLDivElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  useEffect(() => {
    const was = document.activeElement as HTMLElement | null;
    opener.current = was;
    // Opened from the window's chrome (ribbon, title row, File page): the panel takes the focus.
    if (was?.closest(".fo-chrome") && !was.closest(".fo-panelframe")) root.current?.focus();
    return () => {
      const inside = !document.activeElement || document.activeElement === document.body || root.current?.contains(document.activeElement);
      if (!inside) return;
      // After React has removed the panel.
      setTimeout(() => {
        if (document.activeElement && document.activeElement !== document.body) return;
        const back = opener.current;
        if (back?.isConnected && !back.closest("[hidden]")) back.focus(); else focusPage();
      }, 0);
    };
  }, []);
  return (
    <div className={`fo-panelframe ${className ?? ""}`.trim()} ref={root} tabIndex={-1} role="group" aria-label={title}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.defaultPrevented) return;
        const t = e.target as HTMLElement;
        if (t.closest("[role=dialog], [role=menu], [role=listbox], details[open], .fo-more-list")) return;
        e.preventDefault();
        onClose();
      }}>
      <div className="fo-panelframe-head fo-chrome-lite">
        <h2 className="fo-panelframe-title">{title}</h2>
        {tools}
        <span className="fo-grow" />
        <button type="button" className="fo-iconbtn" aria-pressed={pinned} aria-label={RS.panel.pin(name)} data-tip={RS.panel.pin(name)}
          onClick={() => { onPin(!pinned); announce(pinned ? RS.panel.unpinned(title) : RS.panel.pinnedNow(title)); }}>
          {pinned ? <PinOff size={14} aria-hidden="true" focusable="false" /> : <Pin size={14} aria-hidden="true" focusable="false" />}
        </button>
        <button type="button" className="fo-iconbtn" aria-label={RS.panel.close(name)} data-tip={RS.panel.closeTip(name)} aria-keyshortcuts="Escape" onClick={onClose}>
          <X size={15} aria-hidden="true" focusable="false" />
        </button>
      </div>
      {children}
    </div>
  );
}

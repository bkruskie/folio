// Shared pieces that guide the user and keep the look consistent: status badges (icon + word,
// never colour alone), icon buttons with an accessible name and a visible tooltip, panel headers,
// empty states that say what a panel is for and what to do next, "Why?" help popovers, a live
// announcer for screen readers, and roving focus for lists. Icons are Lucide (ISC), imported one
// by one so only the ones used are bundled. Styled with Folio tokens only (guide.css).
import {
  useCallback, useEffect, useId, useRef, useState, useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent, type ReactNode, type RefObject,
} from "react";
import type { LucideIcon } from "lucide-react";
import {
  Bot, CircleCheck, CircleDashed, CircleHelp, CircleX, Eye, FileSearch, Hourglass, Keyboard, MessageSquareWarning,
  OctagonAlert, PenLine, ScanText, SearchCheck, SearchX, ShieldCheck, Sparkles, TriangleAlert, Info, X,
} from "lucide-react";
import { t, useT } from "../i18n/index.ts";
import "./guide.css";

/* ------------------------------------------------------------------ Badge */

export type BadgeKind =
  | "verified" | "unverified" | "observed" | "declared" | "suggested" | "contested" | "fromFile" | "typed"
  | "ai" | "ocr" | "found" | "notFound" | "waiting" | "rejected" | "ok" | "warn" | "danger" | "info" | "neutral";
type Tone = "ok" | "warn" | "danger" | "info" | "neutral";

const BADGE: Record<BadgeKind, { icon: LucideIcon | null; tone: Tone }> = {
  verified: { icon: ShieldCheck, tone: "ok" },
  unverified: { icon: CircleDashed, tone: "warn" },
  observed: { icon: Eye, tone: "ok" },
  declared: { icon: PenLine, tone: "info" },
  suggested: { icon: Sparkles, tone: "warn" },
  contested: { icon: MessageSquareWarning, tone: "danger" },
  fromFile: { icon: FileSearch, tone: "info" },
  typed: { icon: Keyboard, tone: "neutral" },
  ai: { icon: Bot, tone: "warn" },
  ocr: { icon: ScanText, tone: "info" },
  found: { icon: SearchCheck, tone: "ok" },
  notFound: { icon: SearchX, tone: "danger" },
  waiting: { icon: Hourglass, tone: "warn" },
  rejected: { icon: CircleX, tone: "neutral" },
  ok: { icon: CircleCheck, tone: "ok" },
  warn: { icon: TriangleAlert, tone: "warn" },
  danger: { icon: OctagonAlert, tone: "danger" },
  info: { icon: Info, tone: "info" },
  neutral: { icon: null, tone: "neutral" },
};

/** A status in a word with its icon. The word carries the meaning; icon and tint repeat it. */
export function Badge({ kind, children, title, icon }: { kind: BadgeKind; children: ReactNode; title?: string; icon?: LucideIcon }) {
  const b = BADGE[kind];
  const Icon = icon ?? b.icon;
  return (
    <span className="fo-tag fo-badge" data-tone={b.tone === "neutral" ? undefined : b.tone} data-kind={kind} {...(title ? { title } : {})}>
      {Icon ? <Icon size={12} strokeWidth={2.25} aria-hidden="true" focusable="false" /> : null}
      {children}
    </span>
  );
}

/* ------------------------------------------------------------- IconButton */

export interface IconButtonProps {
  icon: LucideIcon;
  /** The accessible name, also shown as the tooltip. */
  label: string;
  onClick: () => void;
  /** Shown after the name in the tooltip, e.g. "Ctrl+K". */
  shortcut?: string | undefined;
  /** Show the label next to the icon as well (preferred where there is room). */
  showLabel?: boolean;
  pressed?: boolean;
  expanded?: boolean;
  disabled?: boolean;
  className?: string;
  controls?: string;
}

/** A button with an icon. Without a visible label it still has a name, and a tooltip that shows
 *  on hover and on keyboard focus (a title attribute alone never shows for keyboard users). */
export function IconButton({ icon: Icon, label, onClick, shortcut, showLabel, pressed, expanded, disabled, className, controls }: IconButtonProps) {
  const tip = shortcut ? `${label} (${shortcut})` : label;
  return (
    <button type="button" className={`fo-iconbtn ${showLabel ? "fo-iconbtn--label" : ""} ${className ?? ""}`.trim()}
      aria-label={showLabel ? undefined : label} data-tip={showLabel && !shortcut ? undefined : tip}
      {...(shortcut ? { "aria-keyshortcuts": shortcut.replace(/⌘/g, "Meta").replace(/Ctrl/g, "Control") } : {})}
      {...(pressed !== undefined ? { "aria-pressed": pressed } : {})}
      {...(expanded !== undefined ? { "aria-expanded": expanded } : {})}
      {...(controls ? { "aria-controls": controls } : {})}
      disabled={disabled} onClick={onClick}>
      <Icon size={15} aria-hidden="true" focusable="false" />
      {showLabel ? <span>{label}</span> : null}
    </button>
  );
}

/* ------------------------------------------------------------- EmptyState */

/** What a panel is for when it has nothing in it, and the next step, with a button for it. */
export function EmptyState({ icon: Icon, title, children, action, secondary }: {
  icon: LucideIcon; title: string; children?: ReactNode;
  action?: { label: string; onClick: () => void; icon?: LucideIcon } | undefined;
  secondary?: ReactNode;
}) {
  const ActionIcon = action?.icon;
  return (
    <div className="fo-emptystate">
      <Icon size={22} aria-hidden="true" focusable="false" className="fo-emptystate-icon" />
      <p className="fo-emptystate-title">{title}</p>
      {children ? <div className="fo-emptystate-text">{children}</div> : null}
      {action ? (
        <button type="button" className="fo-primary fo-emptystate-action" onClick={action.onClick}>
          {ActionIcon ? <ActionIcon size={14} aria-hidden="true" focusable="false" /> : null}{action.label}
        </button>
      ) : null}
      {secondary}
    </div>
  );
}

/* ------------------------------------------------------------ PanelHeader */

/** A panel's heading row: icon, title, optional "Why?" help, optional actions on the right. */
export function PanelHeader({ icon: Icon, title, help, children, level = 2, id }: {
  icon: LucideIcon; title: string; help?: ReactNode; children?: ReactNode; level?: 2 | 3; id?: string;
}) {
  const H = level === 2 ? "h2" : "h3";
  return (
    <div className="fo-panelhead">
      <Icon size={14} aria-hidden="true" focusable="false" className="fo-panelhead-icon" />
      <H className="fo-panelhead-title" {...(id ? { id } : {})}>{title}</H>
      {help}
      <span className="fo-grow" />
      {children}
    </div>
  );
}

/* ---------------------------------------------------------------- Help */

/** A small "Why?" button that opens a plain-language explanation beside it. Not modal: Esc or
 *  the close button closes it and focus goes back to the button. */
export function HelpPopover({ title, label = t("ui.why"), children }: { title: string; label?: string; children: ReactNode }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const id = useId();
  const btn = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const close = useCallback((focus: boolean) => { setOpen(false); if (focus) btn.current?.focus(); }, []);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      const tx = e.target as Node;
      if (!box.current?.contains(tx) && !btn.current?.contains(tx)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  return (
    <span className="fo-help" onKeyDown={(e) => { if (e.key === "Escape" && open) { e.stopPropagation(); e.preventDefault(); close(true); } }}>
      <button type="button" ref={btn} className="fo-help-btn" aria-expanded={open} aria-controls={id}
        aria-label={`${label} ${title}`} onClick={() => setOpen((v) => !v)}>
        <CircleHelp size={13} aria-hidden="true" focusable="false" /><span aria-hidden="true">{label}</span>
      </button>
      {open ? (
        <div className="fo-help-box" id={id} ref={box} role="note" aria-label={title}>
          <div className="fo-help-head">
            <strong>{title}</strong>
            <button type="button" className="fo-iconbtn" aria-label={t("ui.closeTheExplanation")} onClick={() => close(true)}>
              <X size={14} aria-hidden="true" focusable="false" />
            </button>
          </div>
          {children}
        </div>
      ) : null}
    </span>
  );
}

/* -------------------------------------------------------------- Announcer */

type Announcement = { polite: string; assertive: string; n: number };
let said: Announcement = { polite: "", assertive: "", n: 0 };
const heard = new Set<() => void>();

/** Say something to screen readers (a long task finished, a setting changed). Polite by default;
 *  "assertive" only for failures the user must know about at once. */
export function announce(text: string, urgency: "polite" | "assertive" = "polite"): void {
  // The same words twice in a row are still read: a counter changes the text node.
  said = { ...said, [urgency]: text, n: said.n + 1 };
  for (const l of heard) l();
}
const sub = (l: () => void) => { heard.add(l); return () => heard.delete(l); };
const snap = () => said;

/** The live regions, mounted once in the app. Visually hidden. */
export function Announcer() {
  const s = useSyncExternalStore(sub, snap, snap);
  return (
    <div className="fo-sr-only" data-testid="announcer">
      <div aria-live="polite" aria-atomic="true">{s.polite ? <span key={s.n}>{s.polite}</span> : null}</div>
      <div aria-live="assertive" aria-atomic="true">{s.assertive ? <span key={s.n}>{s.assertive}</span> : null}</div>
    </div>
  );
}

/* ----------------------------------------------------------- Roving focus */

/** Arrow keys move focus between the items of a list (one Tab stop for the list; Home/End go to
 *  the first/last). Items are found by a selector inside the container. */
export function useRovingFocus(container: RefObject<HTMLElement | null>, selector: string) {
  const sync = useCallback(() => {
    const el = container.current;
    if (!el) return;
    const items = [...el.querySelectorAll<HTMLElement>(selector)];
    if (!items.length) return;
    const current = items.find((i) => i.getAttribute("aria-current") === "true" || i === document.activeElement) ?? items[0]!;
    for (const i of items) i.tabIndex = i === current ? 0 : -1;
  }, [container, selector]);
  useEffect(() => { sync(); });
  return useCallback((e: ReactKeyboardEvent<HTMLElement>) => {
    const el = container.current;
    if (!el) return;
    const items = [...el.querySelectorAll<HTMLElement>(selector)];
    const at = items.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    let next = -1;
    if (e.key === "ArrowDown") next = (at + 1) % items.length;
    else if (e.key === "ArrowUp") next = (at - 1 + items.length) % items.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = items.length - 1;
    if (next < 0) return;
    e.preventDefault();
    for (const i of items) i.tabIndex = -1;
    items[next]!.tabIndex = 0;
    items[next]!.focus();
  }, [container, selector]);
}

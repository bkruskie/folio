// The tour (ADR-0068), in short chapters taken any time from Help › Tour: each step lights up the
// real control (a spotlight that lets every click through), says one line about it, and offers
// Back, Next and Skip. It never blocks: the window keeps working under it, typing goes where it
// went, and Esc pauses it (Help › Tour › Resume picks it up at the same step). A step on another
// ribbon tab opens that tab first. Nothing moves with animation, so reduced motion is respected
// by construction. Progress is kept on this computer (`folio.tour.v2`).
import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { ArrowLeft, ArrowRight, Check, X } from "lucide-react";
import { t, useT, type MessageId } from "../../i18n/index.ts";
import "./tour.css";

export type TourChapterId = "start" | "research" | "citing" | "checking" | "record" | "group" | "instructor";

export interface TourStep {
  /** Message ids are `tour.<chapter>.<id>.title` and `.text`. */
  id: string;
  /** The ribbon tab to open first. */
  tab?: string;
  /** Selectors tried in order; the first one on screen is lit. */
  targets: string[];
  /** Shown only while this is in the window (a step about the paper needs a paper open). */
  when?: string;
}

const tool = (id: string) => `.fo-ribbon .fo-rb-row .fo-rb-btn[data-id="${id}"]`;
const menu = (id: string) => tool(`m:${id}`);
const tabBtn = (id: string) => `.fo-rb-tabs [data-tab="${id}"]`;

/** The chapters and their steps, in order. */
export const TOUR_CHAPTERS: { id: TourChapterId; steps: TourStep[] }[] = [
  { id: "start", steps: [
    { id: "projects", targets: [".fo-start"] },
    { id: "palette", targets: ["[data-tour='palette']"] },
    { id: "title", targets: [".fo-top-project"] },
    { id: "tabs", targets: [".fo-rb-tabs"] },
    { id: "home", tab: "home", when: tabBtn("home"), targets: ["#fo-rb-panel", ".fo-rb-row"] },
    { id: "file", targets: [".fo-rb-file"] },
    { id: "page", targets: [".fo-sheet-doc"] },
    { id: "status", targets: [".fo-status-paper:not(:empty)"] },
    { id: "record", targets: ["[data-testid='record']"] },
    { id: "assistant", targets: [".fo-rb-assistant"] },
    { id: "help", tab: "help", targets: [tool("guide"), tabBtn("help")] },
    { id: "a11y", targets: ["[data-tour='a11y']"] },
  ] },
  { id: "research", steps: [
    { id: "tab", targets: [tabBtn("research")] },
    { id: "sources", tab: "research", targets: [tool("source-manager")] },
    { id: "import", tab: "research", targets: [menu("import")] },
    { id: "read", tab: "research", targets: [tool("source")] },
    { id: "evidence", tab: "research", targets: [tool("evidence")] },
    { id: "claims", tab: "research", targets: [tool("add-claim")] },
    { id: "maps", tab: "research", targets: [menu("maps")] },
    { id: "learning", tab: "research", targets: [tool("p-concept"), tool("learning-review")] },
    { id: "reference", tab: "research", targets: [tool("reference")] },
    { id: "search", tab: "home", targets: [tool("search")] },
  ] },
  { id: "citing", steps: [
    { id: "tab", targets: [tabBtn("references")] },
    { id: "cite", tab: "references", targets: [tool("p-cite")] },
    { id: "style", tab: "references", targets: [menu("citeStyle")] },
    { id: "sources", tab: "references", targets: [tool("source-manager")] },
    { id: "bibliography", tab: "references", targets: [tool("bibliography")] },
    { id: "check", tab: "references", targets: [tool("cite")] },
  ] },
  { id: "checking", steps: [
    { id: "tab", targets: [tabBtn("review")] },
    { id: "writing", tab: "review", targets: [tool("p-writing")] },
    { id: "proofing", targets: [".fo-status-proof", ".fo-status"] },
    { id: "language", tab: "review", targets: [menu("language")] },
    { id: "originality", tab: "review", targets: [tool("originality")] },
    { id: "count", tab: "review", targets: [tool("p-wordcount")] },
    { id: "comments", tab: "review", targets: [tool("p-comment")] },
    { id: "showComments", tab: "review", targets: [menu("showComments")] },
  ] },
  { id: "record", steps: [
    { id: "shield", targets: ["[data-testid='record']"] },
    { id: "recording", targets: [".fo-recording", ".fo-status"] },
    { id: "history", tab: "review", targets: [tool("p-history")] },
    { id: "versions", tab: "review", targets: [tool("p-versions")] },
    { id: "checkpoint", tab: "review", targets: [tool("checkpoint")] },
    { id: "report", tab: "review", targets: [tool("provenance-report")] },
    { id: "ai", tab: "review", targets: [tool("ai-statement")] },
  ] },
  { id: "group", steps: [
    { id: "group", tab: "review", targets: [tool("group")] },
    { id: "pass", tab: "review", targets: [tool("pass-on")] },
    { id: "receive", tab: "review", targets: [tool("receive")] },
    { id: "palette", targets: ["[data-tour='palette']", ".fo-top"] },
  ] },
  { id: "instructor", steps: [
    { id: "file", targets: [".fo-rb-file"] },
    { id: "banner", targets: [".fo-review-banner", ".fo-top"] },
    { id: "record", targets: ["[data-testid='record']"] },
    { id: "report", tab: "review", targets: [tool("provenance-report")] },
    { id: "history", tab: "review", targets: [tool("p-history")] },
    { id: "guide", tab: "help", targets: [tool("guide"), tabBtn("help")] },
  ] },
];

const title = (c: TourChapterId, s: string) => t(`tour.${c}.${s}.title` as MessageId);
const text = (c: TourChapterId, s: string) => t(`tour.${c}.${s}.text` as MessageId);
export const tourChapterName = (c: TourChapterId) => t(`tour.chapter.${c}` as MessageId);

/* --------------------------------------------------------------------------- Remembered */

export const TOUR_KEY = "folio.tour.v2";
interface Saved { done: TourChapterId[]; paused: { chapter: TourChapterId; step: number } | null }
interface TourState extends Saved { active: { chapter: TourChapterId; step: number } | null }
let state: TourState | null = null;
const listeners = new Set<() => void>();
const isChapter = (x: unknown): x is TourChapterId => TOUR_CHAPTERS.some((c) => c.id === x);
function read(): TourState {
  try {
    const o = JSON.parse(globalThis.localStorage?.getItem(TOUR_KEY) ?? "null") as Partial<Saved> | null;
    const done = Array.isArray(o?.done) ? o.done.filter(isChapter) : [];
    const p = o?.paused;
    const paused = p && isChapter(p.chapter) && Number.isInteger(p.step) && p.step >= 0 ? { chapter: p.chapter, step: p.step } : null;
    return { done, paused, active: null };
  } catch { return { done: [], paused: null, active: null }; }
}
const snap = () => (state ??= read());
function set(next: Partial<TourState>) {
  state = { ...snap(), ...next };
  try { globalThis.localStorage?.setItem(TOUR_KEY, JSON.stringify({ done: state.done, paused: state.paused })); } catch { /* a convenience */ }
  for (const l of listeners) l();
}
/** The remembered progress, read once (menus that are drawn when opened). */
export const tourState = (): Readonly<TourState> => snap();
export const useTour = () => useSyncExternalStore((l) => { listeners.add(l); return () => { listeners.delete(l); }; }, snap, snap);
/** Start a chapter at its first step (Getting started when none is named). */
export function startTour(chapter: TourChapterId = "start"): void { set({ active: { chapter, step: 0 }, paused: null }); }
/** Pick a paused chapter up where it stopped. */
export function resumeTour(): void { const p = snap().paused; if (p) set({ active: p, paused: null }); else startTour(); }
/** Forget the cached state (tests). */
export function reloadTour(): void { state = null; for (const l of listeners) l(); }

/* --------------------------------------------------------------------------------- Card */

const visible = (el: Element | null): el is HTMLElement => {
  if (!(el instanceof HTMLElement) || !el.isConnected) return false;
  // jsdom lays nothing out; a real window has boxes for what is shown.
  if (el.getClientRects().length === 0 && !/jsdom/.test(navigator.userAgent)) return false;
  return getComputedStyle(el).display !== "none" && getComputedStyle(el).visibility !== "hidden";
};
/** The first target of a step that is on screen. */
export function findTarget(step: TourStep, root: ParentNode = document): HTMLElement | null {
  if (step.when && !root.querySelector(step.when)) return null;
  for (const s of step.targets) {
    const el = root.querySelector(s);
    if (visible(el)) return el;
  }
  return null;
}
function openTab(tab: string | undefined) {
  if (!tab) return;
  const b = document.querySelector<HTMLElement>(`.fo-rb-tabs [data-tab="${tab}"]`);
  if (b && b.getAttribute("aria-selected") !== "true") b.click();
}

interface Box { top: number; left: number; width: number; height: number }

export function Tour() {
  const tr = useT();
  const s = useTour();
  const card = useRef<HTMLDivElement>(null);
  const [box, setBox] = useState<Box | null>(null);
  const [cardAt, setCardAt] = useState<{ top: number; left: number } | null>(null);
  const [, redraw] = useState(0);
  const active = s.active;
  const chapter = active ? TOUR_CHAPTERS.find((c) => c.id === active.chapter) ?? null : null;
  const step = chapter && active ? chapter.steps[Math.min(active.step, chapter.steps.length - 1)] ?? null : null;
  const last = !!chapter && !!active && active.step >= chapter.steps.length - 1;

  const pause = useCallback(() => { const a = snap().active; set({ active: null, paused: a }); }, []);
  const skip = useCallback(() => set({ active: null, paused: null }), []);
  const finish = useCallback(() => { const a = snap().active; set({ active: null, paused: null, done: a && !snap().done.includes(a.chapter) ? [...snap().done, a.chapter] : snap().done }); }, []);
  // Moving: the step's tab opens first; a step whose control is not in this window (no project
  // open, not in review…) is passed over in the direction the student was going.
  const dir = useRef(1);
  const move = useCallback((by: number) => {
    const a = snap().active;
    if (!a) return;
    const ch = TOUR_CHAPTERS.find((c) => c.id === a.chapter)!;
    const n = a.step + by;
    if (n < 0) return;
    if (n >= ch.steps.length) { finish(); return; }
    dir.current = by;
    set({ active: { chapter: a.chapter, step: n } });
  }, [finish]);

  useEffect(() => {
    if (!step || !chapter || !active) return;
    openTab(step.tab);
    const id = setTimeout(() => {
      if (findTarget(step)) { redraw((n) => n + 1); return; }
      const n = active.step + dir.current;
      if (n < 0) { dir.current = 1; set({ active: { chapter: chapter.id, step: active.step + 1 } }); }
      else if (n >= chapter.steps.length) finish();
      else set({ active: { chapter: chapter.id, step: n } });
    }, 0);
    return () => clearTimeout(id);
  }, [step, chapter, active, finish]);
  useEffect(() => { if (active) card.current?.focus({ preventScroll: true }); }, [active?.chapter, active?.step]); // eslint-disable-line react-hooks/exhaustive-deps

  // Follow the control: the window can scroll, resize or reflow under the tour.
  useLayoutEffect(() => {
    if (!step) { setBox(null); return; }
    const measure = () => {
      const el = findTarget(step);
      if (!el) { setBox(null); return; }
      const r = el.getBoundingClientRect();
      const b = { top: r.top - 4, left: r.left - 4, width: r.width + 8, height: r.height + 8 };
      setBox((old) => (old && old.top === b.top && old.left === b.left && old.width === b.width && old.height === b.height ? old : b));
      const c = card.current?.getBoundingClientRect();
      const cw = c?.width ?? 360, ch = c?.height ?? 160, vw = window.innerWidth, vh = window.innerHeight;
      const below = r.bottom + 12 + ch <= vh - 8;
      const top = below ? r.bottom + 12 : Math.max(8, r.top - 12 - ch);
      const left = Math.min(Math.max(8, r.left + r.width / 2 - cw / 2), vw - cw - 8);
      setCardAt((old) => (old && old.top === top && old.left === left ? old : { top, left }));
    };
    const el = findTarget(step);
    el?.scrollIntoView?.({ block: "nearest", inline: "nearest" });
    measure();
    const id = setInterval(measure, 300);
    window.addEventListener("resize", measure);
    return () => { clearInterval(id); window.removeEventListener("resize", measure); };
  });

  // Esc pauses the tour (unless a menu or dialog took it first, or the student is typing in the page).
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented) return;
      const inCard = card.current?.contains(document.activeElement);
      const typing = (document.activeElement as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable='true'], [role=dialog]:not(.fo-tour)");
      if (inCard || !typing) pause();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active, pause]);

  if (!active || !chapter || !step) return null;
  const n = chapter.steps.indexOf(step);
  return (
    <>
      {box ? <div className="fo-tour-spot" aria-hidden="true" data-testid="tour-spot"
        ref={(el) => { if (el) { el.style.top = `${box.top}px`; el.style.left = `${box.left}px`; el.style.width = `${box.width}px`; el.style.height = `${box.height}px`; } }} /> : null}
      <div className="fo-tour" role="dialog" aria-modal="false" aria-labelledby="fo-tour-title" aria-describedby="fo-tour-text" tabIndex={-1} ref={card}
        data-chapter={chapter.id} data-step={step.id} data-steps={chapter.steps.map((x) => x.id).join(" ")} data-placed={cardAt ? "" : undefined}
        style={cardAt ? { top: `${cardAt.top}px`, left: `${cardAt.left}px` } : undefined}
        onKeyDown={(e) => {
          if (e.target !== e.currentTarget) return;
          if (e.key === "ArrowRight") { e.preventDefault(); move(1); }
          if (e.key === "ArrowLeft") { e.preventDefault(); move(-1); }
        }}>
        <div className="fo-tour-head">
          <span className="fo-muted">{tr("tour.progress", { chapter: tourChapterName(chapter.id), i: n + 1, count: chapter.steps.length })}</span>
          <button type="button" className="fo-iconbtn" aria-label={tr("tour.pause")} data-tip={tr("tour.pauseTip")} onClick={pause}><X size={15} aria-hidden="true" focusable="false" /></button>
        </div>
        <h2 id="fo-tour-title">{title(chapter.id, step.id)}</h2>
        <p id="fo-tour-text">{text(chapter.id, step.id)}</p>
        <div className="fo-tour-actions">
          <button type="button" className="fo-quiet" onClick={skip}>{tr("tour.skip")}</button>
          <span className="fo-grow" />
          <button type="button" className="fo-secondary" disabled={n === 0} onClick={() => move(-1)}><ArrowLeft size={14} aria-hidden="true" focusable="false" />{tr("tour.back")}</button>
          {last
            ? <button type="button" className="fo-primary" onClick={finish}><Check size={14} aria-hidden="true" focusable="false" />{tr("tour.finish")}</button>
            : <button type="button" className="fo-primary" onClick={() => move(1)}>{tr("tour.next")}<ArrowRight size={14} aria-hidden="true" focusable="false" /></button>}
        </div>
      </div>
    </>
  );
}

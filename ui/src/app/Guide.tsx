// Guidance: the first-run welcome, a short optional tour, the per-project "Next steps" checklist,
// skip links, and moving between the parts of the window with F6.
//
// None of it blocks: the welcome is a card in the empty page, the tour is a card at the bottom of
// the window that points at one part at a time (Esc ends it; nothing is covered), and both are
// remembered (localStorage, like the panel sizes) so they show once. The checklist ticks a step
// only from what is actually in the project (files, evidence, claims, the paper's words, the
// citation check, the originality report, the record's first export), never from a guess.
import { InfoTip } from "./chrome/InfoTip.tsx";
import { RS } from "./chrome/ribbonStrings.ts";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore, type MouseEvent } from "react";
import type { LucideIcon } from "lucide-react";
import {
  ArrowLeft, ArrowRight, BookOpenText, CircleCheck, Circle, FileOutput, FileText, Highlighter, ListChecks,
  MessageSquareQuote, PenLine, ScanSearch, ShieldCheck, X,
} from "lucide-react";
import type { DocumentsApi } from "../data/documents.ts";
import type { CitationsApi } from "../data/citations.ts";
import type { OriginalityApi } from "../data/originality.ts";
import type { ProvenanceApi } from "../data/provenance.ts";
import type { CitationStyle } from "../contracts/CitationStyle";
import { keyLabel } from "./commands.ts";
import { citationStyleOf } from "./SourceDetails.tsx";
import { CONCEPTS, type ConceptId } from "./concepts.ts";
import { HelpPopover } from "../components/guide.tsx";
import "./guide.css";

/* ------------------------------------------------------------ Remembered */

export const GUIDE_KEY = "folio.guide.v1";
interface GuideState { welcomeDismissed: boolean; tourDone: boolean; touring: boolean }
let guide: GuideState | null = null;
const listeners = new Set<() => void>();
function readGuide(): GuideState {
  try {
    const o = JSON.parse(globalThis.localStorage?.getItem(GUIDE_KEY) ?? "null") as Partial<GuideState> | null;
    return { welcomeDismissed: o?.welcomeDismissed === true, tourDone: o?.tourDone === true, touring: false };
  } catch { return { welcomeDismissed: false, tourDone: false, touring: false }; }
}
const guideSnap = () => (guide ??= readGuide());
const guideSub = (l: () => void) => { listeners.add(l); return () => listeners.delete(l); };
function setGuide(next: Partial<GuideState>) {
  guide = { ...guideSnap(), ...next };
  try { globalThis.localStorage?.setItem(GUIDE_KEY, JSON.stringify({ welcomeDismissed: guide.welcomeDismissed, tourDone: guide.tourDone })); } catch { /* optional */ }
  for (const l of listeners) l();
}
export const useGuide = () => useSyncExternalStore(guideSub, guideSnap, guideSnap);
export const startTour = () => setGuide({ touring: true });
export const showWelcomeAgain = () => setGuide({ welcomeDismissed: false });
/** Forget the cached state (tests). */
export const reloadGuide = () => { guide = null; for (const l of listeners) l(); };

/* ------------------------------------------------------------ Concept help */

/** "Why?" beside a header: the concept in plain language. */
export function Why({ concept, label }: { concept: ConceptId; label?: string }) {
  const c = CONCEPTS[concept];
  return (
    <HelpPopover title={c.title} {...(label ? { label } : {})}>
      {c.body.map((p, i) => <p key={i}>{p}</p>)}
      {c.list ? <dl>{c.list.map((x) => <div key={x.term} className="fo-help-pair"><dt>{x.term}</dt><dd>{x.text}</dd></div>)}</dl> : null}
    </HelpPopover>
  );
}

/* ---------------------------------------------------------------- Welcome */

export function Welcome({ onStart, hasProjects }: { onStart: () => void; hasProjects: boolean }) {
  const g = useGuide();
  if (g.welcomeDismissed) return null;
  const steps: [LucideIcon, string, string][] = [
    [FileText, "Bring in your sources", "PDFs, Word files, web pages, pictures. They stay on this computer, exactly as they are."],
    [Highlighter, "Save the evidence you need", "Select a passage to keep it with its page, word for word."],
    [MessageSquareQuote, "Say what you claim", "Each claim names its kind and the evidence it rests on."],
    [PenLine, "Write, and cite from your evidence", "Every citation points to the exact passage."],
    [ShieldCheck, "Check, then export", "Citations, originality, and a record of how the paper was made."],
  ];
  return (
    <section className="fo-welcome" aria-labelledby="fo-welcome-title">
      <h2 id="fo-welcome-title">Welcome to Folio</h2>
      <p className="fo-welcome-lead">Research. Reason. Record. A place to write a paper from your own sources, where every quote, citation and AI suggestion can be traced. Everything stays on this computer; nothing is sent anywhere.</p>
      <ol className="fo-welcome-steps">
        {steps.map(([Icon, t, d]) => (
          <li key={t}><Icon size={16} aria-hidden="true" focusable="false" /><span><strong>{t}.</strong> {d}</span></li>
        ))}
      </ol>
      <p className="fo-muted">The assistant is optional: it runs on a model on this computer, only proposes, and everything it proposes is labelled.</p>
      <div className="fo-welcome-actions">
        <button type="button" className="fo-primary" onClick={onStart}>{hasProjects ? "Open or start a project" : "Start your first project"}</button>
        <button type="button" className="fo-secondary" onClick={() => setGuide({ touring: true })}>Take the 1-minute tour</button>
        <button type="button" className="fo-link" onClick={() => setGuide({ welcomeDismissed: true })}>Don't show this again</button>
      </div>
      <p className="fo-muted">Tip: press <kbd className="fo-kbd">{keyLabel("Mod+K")}</kbd> for every action, <kbd className="fo-kbd">{keyLabel("Mod+/")}</kbd> for the keyboard shortcuts.</p>
    </section>
  );
}

/* ------------------------------------------------------------------- Tour */

interface TourStep { target: string; title: string; text: string }
const TOUR: TourStep[] = [
  { target: ".fo-ribbon", title: "Tools on top", text: "Every tool is on a tab of the ribbon, as in Word. Press Alt to see a letter for each; Ctrl+F1 folds the ribbon away. Panels open only when a tool needs one." },
  { target: ".fo-left", title: "Projects and sources", text: "Each project keeps its own sources, evidence, claims and record. Import files here; choose one to read it." },
  { target: ".fo-center", title: "The page", text: "Your paper, or the source you are reading. Select a passage in a source to save it as evidence with its exact place." },
  { target: ".fo-right", title: "Evidence, claims and the assistant", text: "What you saved, the claims it supports, and the optional assistant, which only proposes." },
  { target: "[data-tour='next-steps']", title: "Next steps", text: "What is done and what comes next, ticked from what is really in the project." },
  { target: ".fo-status", title: "The record", text: "Every change is recorded on this computer in a chain that shows if anything was altered. It is how Folio can show how your paper was made." },
  { target: "[data-tour='palette']", title: "Every action, by keyboard", text: `Press ${keyLabel("Mod+K")} to find any action, ${keyLabel("Mod+/")} for the shortcuts, F6 to move between the parts of the window.` },
  { target: "[data-tour='a11y']", title: "Make it comfortable", text: "Text size, high contrast, an easier-to-read typeface, less motion: Settings › Accessibility." },
];

export function Tour() {
  const g = useGuide();
  const [at, setAt] = useState(0);
  const card = useRef<HTMLDivElement>(null);
  const steps = TOUR.filter((s) => typeof document !== "undefined" && document.querySelector(s.target));
  const step = steps[Math.min(at, steps.length - 1)];
  const end = useCallback(() => { setGuide({ touring: false, tourDone: true }); setAt(0); }, []);
  useEffect(() => { if (g.touring) card.current?.focus(); }, [g.touring, at]);
  useEffect(() => {
    if (!g.touring || !step) return;
    const el = document.querySelector<HTMLElement>(step.target);
    el?.setAttribute("data-tour-active", "");
    el?.scrollIntoView?.({ block: "nearest" });
    return () => el?.removeAttribute("data-tour-active");
  }, [g.touring, step]);
  useEffect(() => {
    if (!g.touring) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) end(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [g.touring, end]);
  if (!g.touring || !step) return null;
  const i = steps.indexOf(step);
  return (
    <div className="fo-tour" role="dialog" aria-modal="false" aria-labelledby="fo-tour-title" aria-describedby="fo-tour-text" tabIndex={-1} ref={card}>
      <div className="fo-tour-head">
        <span className="fo-muted">Tour · {i + 1} of {steps.length}</span>
        <button type="button" className="fo-iconbtn" aria-label="End the tour" data-tip="End the tour (Esc)" onClick={end}><X size={15} aria-hidden="true" /></button>
      </div>
      <h2 id="fo-tour-title">{step.title}</h2>
      <p id="fo-tour-text">{step.text}</p>
      <div className="fo-tour-actions">
        <button type="button" className="fo-link" onClick={end}>Skip the tour</button>
        <span className="fo-grow" />
        <button type="button" className="fo-secondary" disabled={i === 0} onClick={() => setAt(i - 1)}><ArrowLeft size={14} aria-hidden="true" /> Back</button>
        {i < steps.length - 1
          ? <button type="button" className="fo-primary" onClick={() => setAt(i + 1)}>Next <ArrowRight size={14} aria-hidden="true" /></button>
          : <button type="button" className="fo-primary" onClick={end}>Finish</button>}
      </div>
    </div>
  );
}

/* ------------------------------------------------------------- Next steps */

export interface NextStepsProps {
  projectId: string;
  sources: number;
  evidence: number;
  claims: number;
  /** Changes whenever the record grows, so the list is read again. */
  pulse: number;
  documents?: DocumentsApi | null | undefined;
  citations?: CitationsApi | null | undefined;
  originality?: OriginalityApi | null | undefined;
  provenance?: ProvenanceApi | null | undefined;
  onImport?: (() => void) | undefined;
  onReadSource: () => void;
  onClaim: () => void;
  onPaper: () => void;
  onCitations?: (() => void) | undefined;
  onOriginality?: (() => void) | undefined;
}

interface Checked { words: number | null; citeProblems: number | null; citeUnits: number | null; citeWaiting: number | null; originality: "none" | "stale" | "current" | null; exported: boolean | null }


/** The steps of a research paper, each ticked from the project's real state. */
export function NextSteps(p: NextStepsProps) {
  const [c, setC] = useState<Checked>({ words: null, citeProblems: null, citeUnits: null, citeWaiting: null, originality: null, exported: null });
  const { documents, citations, originality, provenance, projectId, pulse } = p;
  useEffect(() => {
    let live = true;
    const next: Checked = { words: null, citeProblems: null, citeUnits: null, citeWaiting: null, originality: null, exported: null };
    void (async () => {
      const papers = documents ? await documents.list().catch(() => null) : null;
      const active = papers?.filter((d) => d.status === "active") ?? null;
      next.words = active ? active.reduce((n, d) => n + d.words, 0) : null;
      if (citations) {
        const style = documents ? await documents.assignment().then((a) => citationStyleOf(a.details.citation_style), () => "apa7" as CitationStyle) : "apa7";
        const check = await citations.check(style).catch(() => null);
        if (check) { next.citeProblems = check.findings.filter((f) => f.severity === "problem").length; next.citeUnits = check.units.length; next.citeWaiting = check.waiting_for_you; }
      }
      if (originality && active?.length) {
        const reports = await Promise.all(active.map((d) => originality.report(d.id).catch(() => null)));
        next.originality = reports.some((r) => r && !r.stale) ? "current" : reports.some((r) => r) ? "stale" : "none";
      }
      if (provenance) {
        const ms = await provenance.milestones().catch(() => null);
        next.exported = ms ? ms.some((m) => m.kind === "first_export") : null;
      }
      if (live) setC(next);
    })();
    return () => { live = false; };
  }, [documents, citations, originality, provenance, projectId, pulse]);

  type Row = { id: string; icon: LucideIcon; label: string; done: boolean | null; detail: string; action?: { label: string; run: () => void } | undefined };
  const rows: Row[] = [
    { id: "sources", icon: FileText, label: "Add sources", done: p.sources > 0,
      detail: p.sources ? `${p.sources} ${p.sources === 1 ? "file" : "files"}` : "No files yet",
      action: p.onImport ? { label: "Import files", run: p.onImport } : undefined },
    { id: "evidence", icon: Highlighter, label: "Save evidence", done: p.evidence > 0,
      detail: p.evidence ? `${p.evidence} saved` : p.sources ? "Select a passage in a source" : "Add a source first",
      action: p.sources ? { label: "Read a source", run: p.onReadSource } : undefined },
    { id: "claims", icon: MessageSquareQuote, label: "State your claims", done: p.claims > 0,
      detail: p.claims ? `${p.claims} ${p.claims === 1 ? "claim" : "claims"}` : p.evidence ? "Say what your evidence supports" : "Save evidence first",
      action: { label: "Add a claim", run: p.onClaim } },
    { id: "draft", icon: PenLine, label: "Write the draft", done: c.words == null ? null : c.words > 0,
      detail: c.words == null ? "Not known" : c.words ? `${c.words.toLocaleString()} words` : "Nothing written yet",
      action: { label: "Open the paper", run: p.onPaper } },
    // Done when the check finds no problem to fix and no citation waits for the student's own
    // relevance decision (step 5 is theirs alone).
    { id: "cite", icon: BookOpenText, label: "Check citations", done: c.citeProblems == null ? null : c.citeUnits! > 0 && c.citeProblems === 0 && !c.citeWaiting,
      detail: c.citeProblems == null ? (citations ? "Checking…" : "Not available here") : c.citeUnits === 0 ? "Nothing cited yet"
        : c.citeProblems ? `${c.citeProblems} ${c.citeProblems === 1 ? "problem" : "problems"} to fix`
        : c.citeWaiting ? `${c.citeWaiting} waiting for your decision` : "No problems found",
      action: p.onCitations ? { label: "Open the check", run: p.onCitations } : undefined },
    { id: "originality", icon: ScanSearch, label: "Check originality", done: c.originality == null ? null : c.originality === "current",
      detail: c.originality == null ? (originality ? "Write something first" : "Not available here") : c.originality === "current" ? "Checked for the latest version" : c.originality === "stale" ? "The paper changed since: check again" : "Not checked yet",
      action: p.onOriginality ? { label: "Open the check", run: p.onOriginality } : undefined },
    // Every export Folio writes is in the record (`document.exported`); the step is ticked from
    // the record's first-export milestone, never guessed.
    { id: "export", icon: FileOutput, label: "Export", done: c.exported == null ? null : c.exported,
      detail: c.exported == null ? (provenance ? "Checking…" : "Not available here") : c.exported ? "Exported at least once (in the record)" : "Not exported yet: use File › Export in the paper",
      action: { label: "Open the paper", run: p.onPaper } },
  ];
  const done = rows.filter((r) => r.done === true).length;
  const next = rows.find((r) => r.done !== true);
  const mark = (r: Row) => (r.done ? CircleCheck : r.done === false ? Circle : r.icon);
  const NextIcon = next ? mark(next) : CircleCheck;
  return (
    <section className="fo-next" data-tour="next-steps" aria-labelledby="fo-next-title">
      <div className="fo-next-head">
        <ListChecks size={14} aria-hidden="true" focusable="false" />
        <h2 className="fo-next-title" id="fo-next-title">Next steps</h2>
        <span className="fo-muted">{done} of {rows.length} done</span>
        <InfoTip title="Next steps" text={RS.info.nextSteps} anchor="next-steps" />
      </div>
      {next ? (
        <div className="fo-next-now" data-next="">
          <NextIcon size={15} aria-hidden="true" focusable="false" className="fo-next-mark" />
          <span className="fo-next-text">
            <span className="fo-next-label">{next.label}</span>
            <span className="fo-muted fo-next-detail">{next.detail}</span>
          </span>
          {next.action ? <button type="button" className="fo-link fo-next-go" onClick={next.action.run}>{next.action.label}</button> : null}
        </div>
      ) : <p className="fo-muted fo-next-now">Every step is done.</p>}
      <details className="fo-next-all">
        <summary>All steps</summary>
        <ol className="fo-next-list">
          {rows.map((r) => {
            const Icon = mark(r);
            return (
              <li key={r.id} data-done={r.done === true ? "" : undefined} data-next={r === next ? "" : undefined}>
                <Icon size={15} aria-hidden="true" focusable="false" className="fo-next-mark" />
                <span className="fo-next-text">
                  <span className="fo-next-label">{r.label}<span className="fo-sr-only">: {r.done === true ? "done" : r.done === false ? "not done" : "not known"}.</span></span>
                  <span className="fo-muted fo-next-detail">{r.detail}</span>
                </span>
                {r !== next && r.done !== true && r.action ? <button type="button" className="fo-link fo-next-go" onClick={r.action.run}>{r.action.label}</button> : null}
              </li>
            );
          })}
        </ol>
      </details>
    </section>
  );
}

/* --------------------------------------------------- Skip links and regions */

/** The parts of the window F6 moves between, in order. */
export const REGIONS = [".fo-top", ".fo-ribbon", ".fo-left", ".fo-center", ".fo-right", ".fo-status"];

/** Move focus to the next (or previous) part of the window: its first focusable control. */
export function cycleRegion(back: boolean): void {
  const visible = REGIONS.map((s) => document.querySelector<HTMLElement>(s))
    .filter((el): el is HTMLElement => !!el && getComputedStyle(el).display !== "none");
  if (!visible.length) return;
  const now = visible.findIndex((el) => el.contains(document.activeElement));
  const at = now < 0 ? (back ? visible.length - 1 : 0) : (now + (back ? -1 : 1) + visible.length) % visible.length;
  focusInside(visible[at]!);
}

export function focusInside(el: HTMLElement): void {
  const first = el.querySelector<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), select, textarea, [tabindex]:not([tabindex='-1']), .ProseMirror");
  if (first) { first.focus(); return; }
  if (!el.hasAttribute("tabindex")) el.tabIndex = -1;
  el.focus();
}

export function SkipLinks({ hasLeft = true, hasRight }: { hasLeft?: boolean; hasRight: boolean }) {
  const go = (sel: string) => (e: MouseEvent) => {
    e.preventDefault();
    const el = document.querySelector<HTMLElement>(sel);
    if (el) focusInside(el);
  };
  return (
    <div className="fo-skip">
      <a href="#fo-main" onClick={go(".fo-center")}>Skip to the page</a>
      {hasLeft ? <a href="#fo-left" onClick={go(".fo-left")}>Skip to the project panel</a> : null}
      {hasRight ? <a href="#fo-right" onClick={go(".fo-right")}>Skip to the side panel</a> : null}
    </div>
  );
}

// Guidance: the first-run welcome, a short optional tour, the per-project "Next steps" checklist,
// skip links, and moving between the parts of the window with F6.
//
// None of it blocks: the welcome is a card in the empty page, the tour is a card at the bottom of
// the window that points at one part at a time (Esc ends it; nothing is covered), and both are
// remembered (localStorage, like the panel sizes) so they show once. The checklist ticks a step
// only from what is actually in the project (files, evidence, claims, the paper's words, the
// citation check, the originality report, the record's first export), never from a guess.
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
import { concept as conceptText, type ConceptId } from "./concepts.ts";
import { HelpPopover } from "../components/guide.tsx";
import { t, useT } from "../i18n/index.ts";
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
  const c = conceptText(concept);
  return (
    <HelpPopover title={c.title} {...(label ? { label } : {})}>
      {c.body.map((p, i) => <p key={i}>{p}</p>)}
      {c.list ? <dl>{c.list.map((x) => <div key={x.term} className="fo-help-pair"><dt>{x.term}</dt><dd>{x.text}</dd></div>)}</dl> : null}
    </HelpPopover>
  );
}

/* ---------------------------------------------------------------- Welcome */

export function Welcome({ onStart, hasProjects }: { onStart: () => void; hasProjects: boolean }) {
  const t = useT();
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
      <h2 id="fo-welcome-title">{t("guide.welcomeToFolio")}</h2>
      <p className="fo-welcome-lead">{t("guide.researchReasonRecordAPlace")}</p>
      <ol className="fo-welcome-steps">
        {steps.map(([Icon, t, d]) => (
          <li key={t}><Icon size={16} aria-hidden="true" focusable="false" /><span><strong>{t}.</strong> {d}</span></li>
        ))}
      </ol>
      <p className="fo-muted">{t("guide.theAssistantIsOptionalIt")}</p>
      <div className="fo-welcome-actions">
        <button type="button" className="fo-primary" onClick={onStart}>{hasProjects ? t("guide.openOrStartAProject") : t("guide.startYourFirstProject")}</button>
        <button type="button" className="fo-secondary" onClick={() => setGuide({ touring: true })}>{t("guide.takeThe1MinuteTour")}</button>
        <button type="button" className="fo-link" onClick={() => setGuide({ welcomeDismissed: true })}>{t("guide.donTShowThisAgain")}</button>
      </div>
      <p className="fo-muted">{t("guide.tipPress")}{" "}<kbd className="fo-kbd">{keyLabel("Mod+K")}</kbd>{" "}{t("guide.forEveryAction")}{" "}<kbd className="fo-kbd">{keyLabel("Mod+/")}</kbd>{" "}{t("guide.forTheKeyboardShortcuts")}</p>
    </section>
  );
}

/* ------------------------------------------------------------------- Tour */

interface TourStep { target: string; title: string; text: string }
const TOUR: TourStep[] = [
  { target: ".fo-left", get title() { return t("guide.projectsAndSources"); }, get text() { return t("guide.eachProjectKeepsItsOwn"); } },
  { target: ".fo-center", get title() { return t("guide.thePage"); }, get text() { return t("guide.yourPaperOrTheSource"); } },
  { target: ".fo-right", get title() { return t("guide.evidenceClaimsAndTheAssistant"); }, get text() { return t("guide.whatYouSavedTheClaims"); } },
  { target: "[data-tour='next-steps']", get title() { return t("guide.nextSteps"); }, get text() { return t("guide.whatIsDoneAndWhat"); } },
  { target: ".fo-status", get title() { return t("guide.theRecord"); }, get text() { return t("guide.everyChangeIsRecordedOn"); } },
  { target: "[data-tour='palette']", get title() { return t("guide.everyActionByKeyboard"); }, get text() { return t("guide.pressToFindAnyAction", { keyLabelModK: keyLabel("Mod+K"), keyLabelMod: keyLabel("Mod+/") }); } },
  { target: "[data-tour='a11y']", get title() { return t("guide.makeItComfortable"); }, get text() { return t("guide.textSizeHighContrastAn"); } },
];

export function Tour() {
  const t = useT();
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
        <span className="fo-muted">{t("guide.tourOf", { i: i + 1, stepsCount: steps.length })}</span>
        <button type="button" className="fo-iconbtn" aria-label={t("guide.endTheTour")} data-tip={t("guide.endTheTourEsc")} onClick={end}><X size={15} aria-hidden="true" /></button>
      </div>
      <h2 id="fo-tour-title">{step.title}</h2>
      <p id="fo-tour-text">{step.text}</p>
      <div className="fo-tour-actions">
        <button type="button" className="fo-link" onClick={end}>{t("guide.skipTheTour")}</button>
        <span className="fo-grow" />
        <button type="button" className="fo-secondary" disabled={i === 0} onClick={() => setAt(i - 1)}><ArrowLeft size={14} aria-hidden="true" />{" "}{t("guide.back")}</button>
        {i < steps.length - 1
          ? <button type="button" className="fo-primary" onClick={() => setAt(i + 1)}>{t("guide.next")}{" "}<ArrowRight size={14} aria-hidden="true" /></button>
          : <button type="button" className="fo-primary" onClick={end}>{t("guide.finish")}</button>}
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
  const t = useT();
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
    { id: "sources", icon: FileText, label: t("guide.addSources"), done: p.sources > 0,
      detail: p.sources ? `${p.sources} ${p.sources === 1 ? "file" : "files"}` : t("guide.noFilesYet"),
      action: p.onImport ? { label: t("guide.importFiles"), run: p.onImport } : undefined },
    { id: "evidence", icon: Highlighter, label: t("guide.saveEvidence"), done: p.evidence > 0,
      detail: p.evidence ? t("guide.saved", { evidence: p.evidence }) : p.sources ? t("guide.selectAPassageInA") : t("guide.addASourceFirst"),
      action: p.sources ? { label: t("guide.readASource"), run: p.onReadSource } : undefined },
    { id: "claims", icon: MessageSquareQuote, label: t("guide.stateYourClaims"), done: p.claims > 0,
      detail: p.claims ? `${p.claims} ${p.claims === 1 ? "claim" : "claims"}` : p.evidence ? t("guide.sayWhatYourEvidenceSupports") : t("guide.saveEvidenceFirst"),
      action: { label: t("guide.addAClaim"), run: p.onClaim } },
    { id: "draft", icon: PenLine, label: t("guide.writeTheDraft"), done: c.words == null ? null : c.words > 0,
      detail: c.words == null ? t("guide.notKnown") : c.words ? t("guide.words", { cWordsToLocaleString: c.words.toLocaleString() }) : t("guide.nothingWrittenYet"),
      action: { label: t("guide.openThePaper"), run: p.onPaper } },
    // Done when the check finds no problem to fix and no citation waits for the student's own
    // relevance decision (step 5 is theirs alone).
    { id: "cite", icon: BookOpenText, label: t("guide.checkCitations"), done: c.citeProblems == null ? null : c.citeUnits! > 0 && c.citeProblems === 0 && !c.citeWaiting,
      detail: c.citeProblems == null ? (citations ? t("guide.checking") : t("guide.notAvailableHere")) : c.citeUnits === 0 ? t("guide.nothingCitedYet")
        : c.citeProblems ? t("guide.toFix", { citeProblems: c.citeProblems, cCiteProblemsProblem: c.citeProblems === 1 ? "problem" : "problems" })
        : c.citeWaiting ? t("guide.waitingForYourDecision", { citeWaiting: c.citeWaiting }) : t("guide.noProblemsFound"),
      action: p.onCitations ? { label: t("guide.openTheCheck"), run: p.onCitations } : undefined },
    { id: "originality", icon: ScanSearch, label: t("guide.checkOriginality"), done: c.originality == null ? null : c.originality === "current",
      detail: c.originality == null ? (originality ? t("guide.writeSomethingFirst") : t("guide.notAvailableHere")) : c.originality === "current" ? t("guide.checkedForTheLatestVersion") : c.originality === "stale" ? t("guide.thePaperChangedSinceCheck") : t("guide.notCheckedYet"),
      action: p.onOriginality ? { label: t("guide.openTheCheck"), run: p.onOriginality } : undefined },
    // Every export Folio writes is in the record (`document.exported`); the step is ticked from
    // the record's first-export milestone, never guessed.
    { id: "export", icon: FileOutput, label: t("guide.export"), done: c.exported == null ? null : c.exported,
      detail: c.exported == null ? (provenance ? t("guide.checking") : t("guide.notAvailableHere")) : c.exported ? t("guide.exportedAtLeastOnceIn") : t("guide.notExportedYetUseFile"),
      action: { label: t("guide.openThePaper"), run: p.onPaper } },
  ];
  const done = rows.filter((r) => r.done === true).length;
  const next = rows.find((r) => r.done !== true);
  const mark = (r: Row) => (r.done ? CircleCheck : r.done === false ? Circle : r.icon);
  const NextIcon = next ? mark(next) : CircleCheck;
  return (
    <section className="fo-next" data-tour="next-steps" aria-labelledby="fo-next-title">
      <div className="fo-next-head">
        <ListChecks size={14} aria-hidden="true" focusable="false" />
        <h2 className="fo-next-title" id="fo-next-title">{t("guide.nextSteps")}</h2>
        <span className="fo-muted">{t("guide.doneOf", { done, total: rows.length })}</span>
        <Why concept="nextSteps" label={t("guide.how")} />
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
      ) : <p className="fo-muted fo-next-now">{t("guide.everyStepIsDone")}</p>}
      <details className="fo-next-all">
        <summary>{t("guide.allSteps")}</summary>
        <ol className="fo-next-list">
          {rows.map((r) => {
            const Icon = mark(r);
            return (
              <li key={r.id} data-done={r.done === true ? "" : undefined} data-next={r === next ? "" : undefined}>
                <Icon size={15} aria-hidden="true" focusable="false" className="fo-next-mark" />
                <span className="fo-next-text">
                  <span className="fo-next-label">{r.label}<span className="fo-sr-only">: {r.done === true ? t("guide.done") : r.done === false ? t("guide.notDone") : t("guide.notKnown2")}.</span></span>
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
export const REGIONS = [".fo-top", ".fo-left", ".fo-center", ".fo-right", ".fo-status"];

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
  const t = useT();
  const go = (sel: string) => (e: MouseEvent) => {
    e.preventDefault();
    const el = document.querySelector<HTMLElement>(sel);
    if (el) focusInside(el);
  };
  return (
    <div className="fo-skip">
      <a href="#fo-main" onClick={go(".fo-center")}>{t("guide.skipToThePage")}</a>
      {hasLeft ? <a href="#fo-left" onClick={go(".fo-left")}>{t("guide.skipToTheProjectPanel")}</a> : null}
      {hasRight ? <a href="#fo-right" onClick={go(".fo-right")}>{t("guide.skipToTheSidePanel")}</a> : null}
    </div>
  );
}

// The File page (ADR-0065), like Word's: a full page over the window with the project's
// information and next steps, new papers and projects, the projects on this computer, export and
// print, files and backups, settings and help. Esc or "Back" (← Back, as in Word) returns to the page. It
// is a modal dialog: focus stays inside it while it is open and goes back where it was after.
import { useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent, type ReactNode } from "react";
import {
  ArrowLeft, CircleHelp, FilePlus2, FileOutput, FolderOpen, FolderPlus, Info, Printer, Settings, Package, ClipboardList, Accessibility,
  Keyboard, Command as CommandIcon, BookOpen, Sparkles, FileUp, Archive, ArchiveRestore, Library, Languages, SpellCheck, SlidersHorizontal, type LucideIcon,
} from "lucide-react";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import { RS } from "./ribbonStrings.ts";
import { usePaperList } from "./paperBridge.ts";
import { InfoTip } from "./InfoTip.tsx";
import { t } from "../../i18n/index.ts";

export type BackstageSection = "info" | "new" | "open" | "export" | "print" | "share" | "settings" | "help";
/** File › Options, organised like Word's Options: a list of sections on the left. */
export type OptionsSection = "general" | "language" | "accessibility" | "proofing" | "shortcuts";
const OPTION_SECTIONS: OptionsSection[] = ["general", "language", "accessibility", "proofing", "shortcuts"];
const OPTION_ICONS: Record<OptionsSection, LucideIcon> = { general: SlidersHorizontal, language: Languages, accessibility: Accessibility, proofing: SpellCheck, shortcuts: Keyboard };

export interface BackstageProps {
  open: boolean;
  onClose: () => void;
  initial?: BackstageSection | undefined;
  /** The Options section shown first when the page opens at Options. */
  initialOption?: OptionsSection | undefined;
  project: ProjectSummary | null;
  projects: ProjectSummary[];
  onOpenProject: (id: string) => void;
  onAllProjects?: (() => void) | undefined;
  onReviewFile?: (() => void) | undefined;
  /** Review several .folio files: the class review (ADR-0071). */
  onReviewSeveral?: (() => void) | undefined;
  onNewProject: () => void;
  onNewPaper?: (() => void) | undefined;
  onImport?: (() => void) | undefined;
  onDetails?: (() => void) | undefined;
  onExport?: (() => void) | undefined;
  /** The Source Manager (ADR-0067): manage, import and export sources. */
  onSources?: (() => void) | undefined;
  onA11y: () => void;
  onKeys: () => void;
  onPalette: () => void;
  onTour: () => void;
  /** Help › Guide (ADR-0068). */
  onGuide?: (() => void) | undefined;
  /** Drawn by the window: next steps, the record, files and backups, the theme, Capture. */
  nextSteps?: ReactNode;
  /** File › Info as the window draws it (InfoPage); without it, details, next steps and the record. */
  info?: ReactNode;
  record?: ReactNode;
  files?: ReactNode;
  theme?: ReactNode;
  capture?: ReactNode;
  /** Options › Shortcuts. */
  keys?: ReactNode;
  /** Options › Language: the interface language. */
  language?: ReactNode;
  /** Options › Proofing: the writing check's settings for the open paper, or why they cannot open. */
  proofing?: { run: () => void; unavailable?: string | undefined } | undefined;
}

const F = RS.file;
const ICONS: Record<BackstageSection, LucideIcon> = { info: Info, new: FilePlus2, open: FolderOpen, export: FileOutput, print: Printer, share: Package, settings: Settings, help: CircleHelp };

export function Backstage(p: BackstageProps) {
  const papers = usePaperList();
  const [section, setSection] = useState<BackstageSection>(p.initial ?? (p.project ? "info" : "open"));
  const root = useRef<HTMLDivElement>(null);
  const before = useRef<HTMLElement | null>(null);
  useEffect(() => { if (p.open) setSection(p.initial ?? (p.project ? "info" : "open")); }, [p.open, p.initial, p.project]);
  useEffect(() => {
    if (!p.open) return;
    before.current = document.activeElement as HTMLElement | null;
    setTimeout(() => root.current?.querySelector<HTMLElement>("[role=tab][aria-selected=true]")?.focus(), 0);
    return () => { const b = before.current; setTimeout(() => { if (b?.isConnected && (!document.activeElement || document.activeElement === document.body)) b.focus(); }, 0); };
  }, [p.open]);
  if (!p.open) return null;
  const sections = (Object.keys(F.sections) as BackstageSection[]).filter((s) => p.project || !["info", "export", "print"].includes(s));
  const navKeys = (e: ReactKeyboardEvent<HTMLElement>) => {
    const tabs = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("[role=tab]")];
    const at = tabs.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0 || !["ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) return;
    e.preventDefault();
    const n = e.key === "Home" ? 0 : e.key === "End" ? tabs.length - 1 : (at + (e.key === "ArrowDown" ? 1 : -1) + tabs.length) % tabs.length;
    tabs[n]!.focus();
    setSection(tabs[n]!.dataset.section as BackstageSection);
  };
  // Keep Tab inside the page while it is open.
  const trap = (e: ReactKeyboardEvent<HTMLDivElement>) => {
    if (e.key === "Escape" && !e.defaultPrevented) {
      const t = e.target as HTMLElement;
      if (t.closest("details[open], .fo-more-list, [role=menu]")) return;
      e.preventDefault(); p.onClose(); return;
    }
    if (e.key !== "Tab") return;
    const all = [...e.currentTarget.querySelectorAll<HTMLElement>("button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea, [tabindex]:not([tabindex='-1'])")]
      .filter((x) => x.offsetParent !== null || x === document.activeElement);
    if (!all.length) return;
    const first = all[0]!, last = all[all.length - 1]!;
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  };
  const act = (label: string, why: string | undefined, run: (() => void) | undefined, Icon: LucideIcon) => run ? (
    <button type="button" className="fo-bs-action" onClick={() => { p.onClose(); run(); }}>
      <Icon size={20} aria-hidden="true" focusable="false" />
      <span><span className="fo-bs-action-label">{label}</span>{why ? <span className="fo-muted fo-bs-action-why">{why}</span> : null}</span>
    </button>
  ) : null;
  const Icon = ICONS[section];
  return (
    <div className="fo-backstage fo-chrome" role="dialog" aria-modal="true" aria-labelledby="fo-bs-title" ref={root} onKeyDown={trap}>
      <div className="fo-bs-nav">
        <button type="button" className="fo-bs-back" onClick={p.onClose}><ArrowLeft size={16} aria-hidden="true" focusable="false" />{F.back}</button>
        <h2 id="fo-bs-title" className="fo-sr-only">{F.label}</h2>
        <div role="tablist" aria-orientation="vertical" aria-label={F.label} onKeyDown={navKeys}>
          {sections.map((s) => {
            const SIcon = ICONS[s];
            return (
              <button key={s} type="button" role="tab" id={`fo-bs-tab-${s}`} data-section={s} aria-selected={s === section} aria-controls="fo-bs-panel"
                tabIndex={s === section ? 0 : -1} onClick={() => setSection(s)}>
                <SIcon size={16} aria-hidden="true" focusable="false" />{F.sections[s]}
              </button>
            );
          })}
        </div>
      </div>
      <div className="fo-bs-main" role="tabpanel" id="fo-bs-panel" aria-labelledby={`fo-bs-tab-${section}`}>
        <h3 className="fo-bs-heading"><Icon size={20} aria-hidden="true" focusable="false" />{F.sections[section]}</h3>
        {section === "info" && p.project && p.info ? p.info : null}
        {section === "info" && p.project && !p.info ? <>
          <p className="fo-bs-project">{p.project.name}</p>
          <div className="fo-bs-actions">{act(F.details, F.detailsWhy, p.onDetails, ClipboardList)}</div>
          {p.nextSteps}
          {p.record ? <section aria-label={F.record} className="fo-bs-record">{p.record}</section> : null}
        </> : null}
        {section === "new" ? <>
          <div className="fo-bs-actions">
            {p.project ? act(F.newPaper, F.newPaperWhy, p.onNewPaper, FilePlus2) : null}
            {act(F.newProject, F.newProjectWhy, p.onNewProject, FolderPlus)}
            {p.project ? act(RS.rb.importFilesMenu, undefined, p.onImport, FileUp) : null}
            {p.project ? act(t("srcmgr.fileManage"), t("srcmgr.fileManageWhy"), p.onSources, Library) : null}
            {papers && !papers.readOnly && papers.count ? act(F.archivePaper, F.archiveWhy, papers.archive, Archive) : null}
          </div>
          {papers?.archived.length ? <>
            <h4 className="fo-bs-sub">{F.archived}</h4>
            <div className="fo-bs-actions">{papers.archived.map((a) => <span key={a.name}>{act(F.bringBack(a.name), undefined, a.bringBack, ArchiveRestore)}</span>)}</div>
          </> : null}
        </> : null}
        {section === "open" ? <>
          <h4 className="fo-bs-sub">{F.openTitle}</h4>
          <ul className="fo-bs-projects">
            {p.projects.filter((x) => x.status === "active").map((x) => (
              <li key={x.id}>
                <button type="button" aria-current={x.id === p.project?.id ? "true" : undefined} onClick={() => { p.onClose(); if (x.id !== p.project?.id) p.onOpenProject(x.id); }}>
                  <FolderOpen size={16} aria-hidden="true" focusable="false" />{x.name}
                </button>
              </li>
            ))}
          </ul>
          <div className="fo-bs-actions">
            {act(RS.rb.reviewFile, undefined, p.onReviewFile, FolderOpen)}
            {act(t("insight.rb.reviewSeveral"), undefined, p.onReviewSeveral, FolderOpen)}
            {p.project ? act(F.allProjects, undefined, p.onAllProjects, FolderOpen) : null}
          </div>
        </> : null}
        {section === "export" ? <><p>{F.exportText}</p><div className="fo-bs-actions">{act(F.exportGo, undefined, p.onExport, FileOutput)}{act(t("srcmgr.fileExport"), t("srcmgr.fileExportWhy"), p.onSources, Library)}</div></> : null}
        {section === "print" ? <><p>{F.printText}</p><div className="fo-bs-actions">{act(F.printGo, undefined, p.onExport, Printer)}</div></> : null}
        {section === "share" ? (p.files ?? null) : null}
        {section === "settings" ? <Options {...p} act={act} /> : null}
        {section === "help" ? (
          <div className="fo-bs-actions">
            {act(RS.cmd.guide, undefined, p.onGuide, BookOpen)}
            {act(F.palette, undefined, p.onPalette, CommandIcon)}
            {act(F.keys, undefined, p.onKeys, Keyboard)}
            {act(F.tour, undefined, p.onTour, Sparkles)}
          </div>
        ) : null}
      </div>
    </div>
  );
}

const OPT_SECTION_LABEL: Record<OptionsSection, () => string> = {
  general: () => t("options.general"), language: () => t("options.language"), accessibility: () => t("options.accessibility"),
  proofing: () => t("options.proofing"), shortcuts: () => t("options.shortcuts"),
};

/** File › Options as Word's: the sections on the left (↑ ↓ move between them), one section shown. */
function Options(p: BackstageProps & { act: (label: string, why: string | undefined, run: (() => void) | undefined, Icon: LucideIcon) => ReactNode }) {
  const [at, setAt] = useState<OptionsSection>(p.initialOption ?? "general");
  useEffect(() => { if (p.initialOption) setAt(p.initialOption); }, [p.initialOption]);
  const keys = (e: ReactKeyboardEvent<HTMLElement>) => {
    if (!["ArrowUp", "ArrowDown", "Home", "End"].includes(e.key)) return;
    e.preventDefault(); e.stopPropagation();
    const i = OPTION_SECTIONS.indexOf(at);
    const n = e.key === "Home" ? 0 : e.key === "End" ? OPTION_SECTIONS.length - 1 : (i + (e.key === "ArrowDown" ? 1 : -1) + OPTION_SECTIONS.length) % OPTION_SECTIONS.length;
    const next = OPTION_SECTIONS[n]!;
    setAt(next);
    setTimeout(() => document.getElementById(`fo-opt-tab-${next}`)?.focus(), 0);
  };
  const SIcon = OPTION_ICONS[at];
  return (
    <div className="fo-opt">
      <div className="fo-opt-nav" role="tablist" aria-orientation="vertical" aria-label={t("options.sections")} onKeyDown={keys}>
        {OPTION_SECTIONS.map((s) => {
          const I = OPTION_ICONS[s];
          return (
            <button key={s} type="button" role="tab" id={`fo-opt-tab-${s}`} aria-selected={s === at} aria-controls="fo-opt-panel"
              tabIndex={s === at ? 0 : -1} onClick={() => setAt(s)}>
              <I size={15} aria-hidden="true" focusable="false" />{OPT_SECTION_LABEL[s]()}
            </button>
          );
        })}
      </div>
      <div className="fo-opt-panel" role="tabpanel" id="fo-opt-panel" aria-labelledby={`fo-opt-tab-${at}`} data-section={at}>
        <h4 className="fo-bs-sub fo-opt-head"><SIcon size={16} aria-hidden="true" focusable="false" />{OPT_SECTION_LABEL[at]()}
          <InfoTip title={F.sections.settings} text={t("options.info")} anchor="options" /></h4>
        {at === "general" ? <>
          {p.theme ? <div className="fo-bs-row">{p.theme}</div> : null}
          {p.capture ? <div className="fo-bs-row">{p.capture}</div> : null}
          {!p.capture ? <p className="fo-muted">{t("options.captureInProject")}</p> : null}
        </> : null}
        {at === "language" ? (p.language ?? null) : null}
        {at === "accessibility" ? <div className="fo-bs-actions">{p.act(F.a11y, t("options.a11yWhy"), p.onA11y, Accessibility)}</div> : null}
        {at === "proofing" ? (
          p.proofing && !p.proofing.unavailable
            ? <div className="fo-bs-actions">{p.act(RS.cmd.writingSettings, t("options.proofingWhy"), p.proofing.run, SpellCheck)}</div>
            : <p className="fo-muted">{p.proofing?.unavailable ?? t("options.proofingNoPaper")}</p>
        ) : null}
        {at === "shortcuts" ? (p.keys ?? null) : null}
      </div>
    </div>
  );
}

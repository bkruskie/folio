// Folio's workspace, paper first (ADR-0062): a title row and the ribbon on top, the paper (or the
// source you are reading) in the middle of a calm canvas, and side panels only when an action
// needs them (sources, evidence, the assistant…). Everything shown comes from the core; in a
// plain browser there is no core and the window says so instead of inventing anything.
import { useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssetText } from "../contracts/AssetText";
import type { EvidenceKind } from "../contracts/EvidenceKind";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { ProjectsApi } from "../data/projects.ts";
import { placeOf, type ResearchApi } from "../data/research.ts";
import type { ClaimView } from "../contracts/ClaimView";
import type { SourcesApi } from "../data/sources.ts";
import type { ProvenanceApi } from "../data/provenance.ts";
import { Insights, RecordingControl, useHeartbeat } from "./Insights.tsx";
import { failureText } from "../data/transport.ts";
import type { CaptureApi } from "../data/capture.ts";
import { CaptureBadge, CaptureControl } from "./CaptureControl.tsx";
import type { PackagesApi } from "../data/packages.ts";
import { ProjectActions } from "./ProjectActions.tsx";
import { OfflineIndicator } from "./OfflineIndicator.tsx";
import type { DocumentsApi } from "../data/documents.ts";
import type { WritingApi } from "../data/writing.ts";
import { Paper } from "./paper/Paper.tsx";
import { ProjectDetailsDialog } from "./ProjectDetails.tsx";
import type { CitationsApi } from "../data/citations.ts";
import { ReviewBanner } from "./ReviewBanner.tsx";
import { ImportTypes } from "./ImportTypes.tsx";
import { OcrBadge, OcrCompare } from "./OcrCompare.tsx";
import { MoreMenu } from "./MoreMenu.tsx";
import { FILTER_FROM, NO_QUERY, SourceFilter, filterSources, useSourceFacts, type SourceQuery } from "./SourceFilter.tsx";
import { CitationCheck } from "./CitationCheck.tsx";
import { ImportProblems } from "./ImportProblems.tsx";
import { Originality } from "./Originality.tsx";
import type { OriginalityApi } from "../data/originality.ts";
import type { AssistantApi } from "../data/assistant.ts";
import { AssistantPanel } from "./AssistantPanel.tsx";
import type { VisionApi } from "../data/vision.ts";
import { GlassScreen, isVisual } from "./GlassScreen.tsx";
import type { MapsApi } from "../data/maps.ts";
import { Maps, scrollToPassage, scrollToSegment, type MapTab } from "./Maps.tsx";
import type { LearningApi } from "../data/learning.ts";
import { ConceptDialog } from "./learning/ConceptDialog.tsx";
import { learningRequests } from "./learning/bus.ts";
import { learningCommands, useAskOpensAssistant } from "./learning/wiring.tsx";
import { PanelHandle, WritingModeToggle, FollowPageWhenStacked } from "./WorkspaceLayout.tsx";
import { AppearanceMenu } from "./AppearanceMenu.tsx";
import type { AnnotationsApi } from "../data/annotations.ts";
import { SourceViewer } from "./SourceViewer.tsx";
import { ClaimsPanel } from "./ClaimsPanel.tsx";
import { SourceDetails, citationStyleOf } from "./SourceDetails.tsx";
import type { CitationStyle } from "../contracts/CitationStyle";
import {
  Accessibility, ArrowLeft, Bot, BookA, BookOpenCheck, BookOpenText, ChartColumn, ClipboardList, Command as CommandIcon, Contrast, FileText,
  FileUp, FolderOpen, FolderPlus, HardDrive, Highlighter, Image as ImageIcon, Keyboard, ListChecks, Maximize2, Network, NotebookPen,
  OctagonAlert, PanelLeft, PanelRight, PenLine, Quote, ScanSearch, ShieldAlert, ShieldCheck, Sparkles, SunMoon, TextQuote, CircleCheck, Info, Users,
  type LucideIcon, Stamp, Library, FileOutput, ListTree, Columns2, ZoomIn, BookOpen, ScrollText, Globe, Workflow, Share2, GanttChart, FileClock, BotMessageSquare, Languages, KeySquare,
} from "lucide-react";
import { Announcer, Badge, EmptyState, IconButton, PanelHeader, announce, useRovingFocus } from "../components/guide.tsx";
import { CommandPalette, ShortcutSheet, useGlobalShortcuts } from "./CommandPalette.tsx";
import { AccessibilitySettings } from "./AccessibilitySettings.tsx";
import { keyLabel, type Command } from "./commands.ts";
import { NextSteps, SkipLinks, Tour, Welcome, Why, cycleRegion, showWelcomeAgain, startTour, useGuide } from "./Guide.tsx";
import { highContrastActive, setA11y, useA11y } from "./a11y.ts";
import { appearanceSnapshot, chooseTheme } from "./appearance.ts";
import { layoutSnapshot, setCollapsed, setWriting } from "./layout.ts";
import { ReferencePanel } from "./reference/ReferencePanel.tsx";
import { onLookup, referenceApi } from "../data/reference.ts";
import type { PeopleApi } from "../data/people.ts";
import { GroupDialog } from "./people/GroupDialog.tsx";
import { ReceiveButton, ReceiveHandoff } from "./people/ReceiveHandoff.tsx";
import { groupCommands } from "./people/wiring.tsx";
import type { IntegrityApi } from "../data/integrity.ts";
import { CheckpointDialog } from "./integrity/CheckpointDialog.tsx";
import { checkpointCommands } from "./integrity/wiring.ts";
import { Ribbon, allKeyPaths, visibleTabs } from "./chrome/Ribbon.tsx";
import { KeyPathsDialog } from "./chrome/KeyPaths.tsx";
import { ribbonTabs, type ResearchMenus } from "./chrome/ribbonTabs.tsx";
import { useInTable } from "./chrome/PaperTools.tsx";
import { paperCommands } from "./chrome/paperCommands.ts";
import { PAPER_STATUS_SLOT, openSourceManager, paperSnapshot, requestNewPaper, setRibbonHosted, setSourceManager, usePaperChrome } from "./chrome/paperBridge.ts";
import { Backstage, type BackstageSection } from "./chrome/Backstage.tsx";
import { TitleRow } from "./chrome/TitleRow.tsx";
import { PanelFrame } from "./chrome/PanelFrame.tsx";
import { Outline, setOutlineOpen, useOutlineOpen } from "./chrome/Outline.tsx";
import { closeUnpinnedPanels, donePanel, openPanel, setPinned, usePins } from "./chrome/panels.ts";
import { GUIDE_EVENT, InfoTip } from "./chrome/InfoTip.tsx";
import { RS } from "./chrome/ribbonStrings.ts";
import { TipLayer } from "./chrome/TipLayer.tsx";
import { QuickAccess } from "./chrome/QuickAccess.tsx";
import { InfoPage } from "./chrome/InfoPage.tsx";
import { requestInsightsTab } from "./chrome/insightsBus.ts";
import type { WritingDialect } from "../contracts/WritingDialect";
import { ZoomControl, openZoomMenu } from "./chrome/ZoomControl.tsx";
import { useLayout } from "./WorkspaceLayout.tsx";
import "./app.css";

export interface AppProps {
  projects?: ProjectsApi;
  sources?: SourcesApi | null;
  research?: ResearchApi | null;
  provenance?: ProvenanceApi | null;
  /** Folio Capture's switch and pairing (desktop only). */
  capture?: CaptureApi | null;
  /** Project files, backups and the network indicator (ADR-0030). */
  packages?: PackagesApi | null;
  documents?: DocumentsApi | null;
  /** The six-step citation check and reference lists. */
  citations?: CitationsApi | null;
  originality?: OriginalityApi | null;
  assistant?: AssistantApi | null;
  /** Glass Screen: pictures, PDF pages and figures. */
  vision?: VisionApi | null;
  /** Research maps: evidence, argument, source maps and the contribution timeline. */
  maps?: MapsApi | null;
  /** Source viewer: highlights and notes in a source. */
  annotations?: AnnotationsApi | null;
  /** Folio's writing check (desktop). */
  writing?: WritingApi | null | undefined;
  /** Concepts, questions, connections and the learning review. */
  learning?: LearningApi | null | undefined;
  /** Group members and hand-offs (ADR-0059). */
  people?: PeopleApi | null | undefined;
  /** Checkpoints for instructors and submitted-file checks (audit O3/O4). */
  integrity?: IntegrityApi | null | undefined;
  /** Why there is no core (browser preview). */
  unavailable?: string;
}

const KIND_WORD: Record<EvidenceKind, string> = {
  quote: "Quote", paraphrase: "Paraphrase", statistic: "Statistic", figure: "Figure", observation: "Your observation",
};
const KIND_ICON: Record<EvidenceKind, LucideIcon> = {
  quote: Quote, paraphrase: TextQuote, statistic: ChartColumn, figure: ImageIcon, observation: NotebookPen,
};
type CenterView = "insights" | "maps" | "cite" | "originality";
/** Commands from the wiring files that change the project (left out of the ribbon in review mode). */
const EDITING = new Set(["import", "add-claim", "mark-concept", "add-question", "pass-on", "combine", "new-key", "lost-key", "member-left", "receive", "new-project"]);

/** Arrow keys move between tabs and select them (the tab pattern); one Tab stop per tab list. */
function tabKeys(e: ReactKeyboardEvent<HTMLElement>) {
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
  const tabs = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("[role=tab]")];
  const at = tabs.indexOf(document.activeElement as HTMLButtonElement);
  if (at < 0) return;
  e.preventDefault();
  const next = e.key === "Home" ? 0 : e.key === "End" ? tabs.length - 1 : (at + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
  tabs[next]!.focus();
  tabs[next]!.click();
}

export function App({ projects, sources, research, provenance, capture, packages, documents, citations, originality, assistant, vision, maps, annotations, writing, learning, people, integrity, unavailable }: AppProps) {
  const [centerTab, setCenterTab] = useState<"paper" | "source">("paper");
  const [rightTab, setRightTab] = useState<"evidence" | "assistant" | "reference">("evidence");
  useEffect(() => onLookup(() => setRightTab("reference")), []);
  const [list, setList] = useState<ProjectSummary[]>([]);
  const [openId, setOpenId] = useState<string | null>(null);
  const [assets, setAssets] = useState<AssetSummary[]>([]);
  const [reading, setReading] = useState<AssetText | null>(null);
  const [evidence, setEvidence] = useState<EvidenceView[]>([]);
  const [claims, setClaims] = useState<ClaimView[]>([]);
  const [record, setRecord] = useState<{ events: number; broken_at: number | null; fingerprint?: string } | null>(null);
  const [newName, setNewName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [insights, setInsights] = useState(false);
  const [citeView, setCiteView] = useState(false);
  const [mapsView, setMapsView] = useState(false);
  const [mapsTab, setMapsTab] = useState<MapTab | undefined>(undefined);
  const [origView, setOrigView] = useState(false);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [group, setGroup] = useState<"closed" | "open" | "passing" | "key">("closed");
  const [checkpointOpen, setCheckpointOpen] = useState(false);
  const [sourceDetails, setSourceDetails] = useState<string | null>(null);
  const [projectStyle, setProjectStyle] = useState<CitationStyle | undefined>(undefined);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [keysOpen, setKeysOpen] = useState(false);
  const [a11yOpen, setA11yOpen] = useState(false);
  const a11y = useA11y();
  const guide = useGuide();
  const [sq, setSq] = useState<SourceQuery>(NO_QUERY);
  const [review, setReview] = useState(false);
  // A `.folio` file open for review without being added to the library (ADR-0055).
  const [reviewPkg, setReviewPkg] = useState<ProjectSummary | null>(null);
  const [comparing, setComparing] = useState<EvidenceView | null>(null);
  const sourceList = useRef<HTMLUListElement>(null);
  const projectList = useRef<HTMLUListElement>(null);
  const sourceKeys = useRovingFocus(sourceList, ".fo-nav");
  const projectKeys = useRovingFocus(projectList, ".fo-nav");
  // The chrome (ADR-0062): the open paper as the ribbon sees it, the panels and the File page.
  const paper = usePaperChrome();
  const inTable = useInTable(paper);
  const layout = useLayout();
  const pins = usePins();
  const outlineShown = useOutlineOpen();
  const [fileOpen, setFileOpen] = useState(false);
  // View › Split: the paper and the source being read side by side.
  const [split, setSplit] = useState(false);
  const [keyPathsOpen, setKeyPathsOpen] = useState(false);
  // Ribbon display options › Full-screen writing: the title row and ribbon show when the mouse
  // reaches the top (or focus enters them); Esc leaves.
  const [fullScreen, setFullScreen] = useState(false);
  useEffect(() => {
    if (!fullScreen) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) setFullScreen(false); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [fullScreen]);
  useEffect(() => { if (!openId) setFullScreen(false); }, [openId]);
  const shownTabsRef = useRef<ReturnType<typeof ribbonTabs>>([]);
  // The paper's language for Review › Language (the writing check's dictionary).
  const [dialect, setDialect] = useState<WritingDialect | null>(null);
  const paperDoc = paper?.documentId ?? null;
  useEffect(() => { if (!writing || !paperDoc) { setDialect(null); return; } writing.settings(paperDoc).then((x) => setDialect(x.dialect), () => setDialect(null)); }, [writing, paperDoc]);
  const [fileSection, setFileSection] = useState<BackstageSection | undefined>(undefined);
  const showFile = (s?: BackstageSection) => { setFileSection(s); setFileOpen(true); };
  useEffect(() => { setRibbonHosted(true); closeUnpinnedPanels(); return () => setRibbonHosted(false); }, []);
  useEffect(() => {
    const on = () => showFile("help");
    window.addEventListener(GUIDE_EVENT, on);
    return () => window.removeEventListener(GUIDE_EVENT, on);
  }, []);

  const fail = useCallback((e: unknown) => { const t = failureText(e); setProblem(t); announce(t, "assertive"); }, []);
  const open = list.find((p) => p.id === openId) ?? (reviewPkg && reviewPkg.id === openId ? reviewPkg : null);
  useHeartbeat(provenance, openId);

  const loadProjects = useCallback(async () => {
    if (!projects) return;
    try {
      setList(await projects.list());
      setOpenId(await projects.current());
      if (projects.reviewState) { const r = await projects.reviewState(); setReview(r.review); setReviewPkg(r.package ?? null); }
    } catch (e) { fail(e); }
  }, [projects, fail]);

  const loadProject = useCallback(async () => {
    if (!sources || !research || !openId) return;
    try {
      const [a, ev, cl, rec] = await Promise.all([sources.list(), research.evidence(), research.claims(), research.verifyRecord()]);
      setAssets(a);
      setEvidence(ev);
      setClaims(cl);
      setRecord(rec);
    } catch (e) { fail(e); }
  }, [sources, research, openId, fail]);

  useEffect(() => { void loadProjects(); }, [loadProjects]);
  // "Show in Folio" from the browser extension: open the captured source and its details.
  useEffect(() => capture?.onShow?.((c) => { void loadProject(); void read({ id: c.asset_id } as AssetSummary); setSourceDetails(c.asset_id); }), [capture, loadProject]);
  useEffect(() => {
    if (!openId) { setAssets([]); setEvidence([]); setClaims([]); setReading(null); setRecord(null); return; }
    void loadProject();
  }, [openId, loadProject]);
  useEffect(() => {
    if (!projects) return;
    const stop = projects.watch(() => void loadProjects());
    return () => stop();
  }, [projects, loadProjects]);
  useEffect(() => {
    if (!sources || !research) return;
    const a = sources.watch(() => void loadProject());
    const b = research.watch(() => void loadProject());
    return () => { a(); b(); };
  }, [sources, research, loadProject]);
  useEffect(() => {
    // The paper, the assistant and Glass Screen add to the record too: refresh its count.
    if (!research || !openId) return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const stop = research.watchRecord(() => {
      clearTimeout(timer);
      timer = setTimeout(() => { research.verifyRecord().then(setRecord, () => {}); }, 150);
    });
    return () => { clearTimeout(timer); stop(); };
  }, [research, openId]);

  const create = async () => {
    if (!projects || !newName.trim()) return;
    try {
      const p = await projects.create(newName.trim());
      setNewName("");
      await projects.open(p.id);
      await loadProjects();
    } catch (e) { fail(e); }
  };
  const openProject = async (id: string) => {
    if (!projects) return;
    try { await projects.open(id); setReading(null); await loadProjects(); } catch (e) { fail(e); }
  };
  const reviewProject = async (id: string) => {
    if (!projects?.review) return;
    try { await projects.review(id); setReading(null); await loadProjects(); } catch (e) { fail(e); }
  };
  const close = async () => {
    if (!projects) return;
    try { await projects.close(); setReading(null); await loadProjects(); } catch (e) { fail(e); }
  };
  const read = async (a: AssetSummary) => {
    if (!sources) return;
    setCenterTab("source");
    // Reading is for taking evidence: its panel opens beside the source.
    if (layoutSnapshot().right.collapsed) { setRightTab("evidence"); openPanel("right"); }
    try {
      setReading(await sources.text(a.id));
      setInsights(false);
      if (provenance && openId) void provenance.research(openId, { type: "source_opened", asset_id: a.id }).catch(() => {});
    } catch (e) { fail(e); }
  };
  /** Show one of the project's views in the middle (or go back to the paper when it is showing). */
  const toggleView = (v: CenterView) => {
    const now = { insights, maps: mapsView, cite: citeView, originality: origView }[v];
    setInsights(v === "insights" && !now); setMapsView(v === "maps" && !now); setCiteView(v === "cite" && !now); setOrigView(v === "originality" && !now);
  };
  const showView = (v: CenterView | null) => {
    setInsights(v === "insights"); setMapsView(v === "maps"); setCiteView(v === "cite"); setOrigView(v === "originality");
  };
  const goCenter = (tab: "paper" | "source") => { showView(null); setCenterTab(tab); };
  useEffect(() => { if (!reading) setSplit(false); }, [reading]);
  // Back on the paper, the reading is done: the sources and evidence panels close unless pinned.
  useEffect(() => {
    if (centerTab !== "paper") return;
    donePanel("left");
    if (rightTab === "evidence") donePanel("right");
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [centerTab, openId]);
  const importFiles = open && sources?.importDialog ? () => void sources.importDialog!().catch(fail) : undefined;
  const focusNewProject = () => setTimeout(() => document.getElementById("fo-new-name")?.focus(), 0);
  const showSources = () => {
    openPanel("left");
    setTimeout(() => { const el = sourceList.current?.querySelector<HTMLElement>(".fo-nav[tabindex='0'], .fo-nav") ?? document.querySelector<HTMLElement>("#fo-left .fo-emptystate button, #fo-left .fo-panelframe"); el?.focus(); }, 0);
  };
  const readFirstSource = () => { goCenter("source"); showSources(); };
  useEffect(() => { setSourceManager(() => showSources()); return () => setSourceManager(null); });
  const focusClaim = () => {
    setRightTab("evidence"); setCollapsed("right", false);
    setTimeout(() => document.getElementById("fo-claim-text")?.focus(), 0);
  };
  const needProject = open ? undefined : "Open a project first.";
  useAskOpensAssistant(() => { setRightTab("assistant"); setCollapsed("right", false); });
  const openAssistant = () => { setRightTab("assistant"); openPanel("right"); };
  const openLearning = (focusId: string) => { learningRequests.request({ tab: "learning", focusId }); showView("insights"); };
  const look = appearanceSnapshot();
  const commands: Command[] = [
    { id: "palette", group: "Help", label: "Command palette", shortcut: "Mod+K / Mod+Shift+K", global: true, icon: CommandIcon, keywords: "actions search", run: () => setPaletteOpen(true) },
    { id: "keys", group: "Help", label: "Keyboard shortcuts", shortcut: "Mod+/", global: true, icon: Keyboard, keywords: "keys help", run: () => setKeysOpen(true) },
    { id: "tour", group: "Help", label: "Take the tour", icon: Sparkles, keywords: "help guide introduction", run: startTour },
    { id: "welcome", group: "Help", label: "Show the welcome again", icon: Sparkles, keywords: "help first run", run: () => { showWelcomeAgain(); if (open) void close(); } },
    { id: "next-region", group: "Help", label: "Move to the next part of the window", shortcut: "F6", global: true, keywords: "focus landmark region", run: () => cycleRegion(false) },
    { id: "prev-region", group: "Help", label: "Move to the previous part of the window", shortcut: "Shift+F6", global: true, keywords: "focus landmark region", run: () => cycleRegion(true) },
    { id: "new-project", group: "Project", label: "New project…", icon: FolderPlus, keywords: "create start", run: () => { if (open) void close().then(focusNewProject); else focusNewProject(); } },
    { id: "review-file", group: "Project", label: "Review a .folio file (read-only)…", icon: FolderOpen, keywords: "instructor open package check record",
      unavailable: packages?.reviewPackage ? undefined : "Reviewing a project file needs the desktop app.", run: () => void packages?.reviewPackage?.().catch(fail) },
    { id: "all-projects", group: "Project", label: "All projects", icon: FolderOpen, keywords: "close switch", unavailable: needProject, run: () => void close() },
    { id: "import", group: "Project", label: "Import files…", shortcut: "Mod+O", global: true, icon: FileUp, keywords: "add sources pdf word open",
      unavailable: needProject ?? (importFiles ? undefined : "Importing files needs the desktop app."), run: () => importFiles?.() },
    { id: "details", group: "Project", label: "Project details…", icon: ClipboardList, keywords: "assignment instructions style",
      unavailable: needProject ?? (documents ? undefined : "Not available here."), run: () => setDetailsOpen(true) },
    { id: "paper", group: "Go to", label: "Paper", icon: PenLine, keywords: "write draft document",
      unavailable: needProject ?? (documents ? undefined : "Not available here."), run: () => goCenter("paper") },
    { id: "source", group: "Go to", label: "Source you are reading", icon: FileText, keywords: "read", unavailable: needProject, run: () => goCenter("source") },
    { id: "evidence", group: "Go to", label: "Evidence and claims panel", icon: Highlighter, keywords: "quotes", unavailable: needProject,
      run: () => { setRightTab("evidence"); setCollapsed("right", false); } },
    { id: "add-claim", group: "Go to", label: "Add a claim", icon: Quote, keywords: "statement argument", unavailable: needProject, run: focusClaim },
    { id: "assistant", group: "Go to", label: "Assistant", icon: Bot, keywords: "ai model ask",
      unavailable: needProject ?? (assistant ? undefined : "Not available here."), run: () => { setRightTab("assistant"); setCollapsed("right", false); } },
    { id: "reference", group: "Go to", label: "Reference: dictionary, thesaurus, encyclopedia", icon: BookA, keywords: "define synonym look up wiktionary wikipedia slang",
      unavailable: needProject ?? (referenceApi() ? undefined : "Not available here."), run: () => { setRightTab("reference"); setCollapsed("right", false); } },
    { id: "next-steps", group: "Go to", label: "Next steps", icon: ListChecks, keywords: "checklist progress", unavailable: needProject, run: () => showFile("info") },
    { id: "file", group: "Project", label: "File: info, new, open, export, settings", shortcut: "Alt+F", icon: FolderOpen, keywords: "backstage menu print package", run: () => showFile() },
    { id: "sources-panel", group: "Go to", label: "Sources panel", icon: Library, keywords: "files list read", unavailable: needProject, pressed: !!open && !layout.left.collapsed,
      run: () => { if (layout.left.collapsed) showSources(); else setCollapsed("left", true); } },
    { id: "export", group: "Project", label: "Export the paper (Word, PDF, web)…", icon: FileOutput, keywords: "docx pdf html print save as",
      unavailable: needProject ?? (citations ? undefined : "Not available here."), run: () => showView("cite") },
    { id: "split", group: "View", label: "Split: the paper and the source side by side", icon: Columns2, keywords: "side by side window compare read write", pressed: split,
      unavailable: needProject ?? (documents ? (reading ? undefined : "Open a source first (Research › Sources).") : "Not available here."),
      run: () => { const on = !split; setSplit(on); showView(null); setCenterTab(on ? "paper" : centerTab); } },
    { id: "source-manager", group: "Go to", label: "Sources: manage the project's sources", icon: Library, keywords: "files manage list", unavailable: needProject, run: openSourceManager },
    { id: "source-details", group: "Go to", label: "Source details of the source you are reading", icon: Info, keywords: "metadata author title year doi",
      unavailable: needProject ?? (research ? (reading ? undefined : "Open a source first (Research › Sources).") : "Not available here."),
      run: () => { if (!reading) return; setSourceDetails(reading.asset.id); setCenterTab("source"); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); } },
    { id: "cite-source", group: "Go to", label: "Cite this source in the paper", icon: TextQuote, keywords: "citation reference",
      unavailable: needProject ?? (documents && !review ? undefined : "Not available here."),
      run: () => { goCenter("paper"); setTimeout(() => paperSnapshot()?.act.cite(), 50); } },
    { id: "provenance-report", group: "Go to", label: "Provenance report: how the paper was made", icon: FileClock, keywords: "record timeline activity history report",
      unavailable: needProject ?? (provenance ? undefined : "Not available here."), run: () => { requestInsightsTab("timeline"); showView("insights"); } },
    { id: "ai-statement", group: "Go to", label: "AI usage statement", icon: BotMessageSquare, keywords: "ai use disclosure statement appendix",
      unavailable: needProject ?? (provenance ? undefined : "Not available here."), run: () => { requestInsightsTab("ai"); showView("insights"); } },
    { id: "bibliography", group: "Go to", label: "Bibliography: the reference list as the style writes it", icon: ScrollText, keywords: "references works cited list",
      unavailable: needProject ?? (citations ? undefined : "Not available here."), run: () => showView("cite") },
    { id: "zoom", group: "View", label: "Zoom…", icon: ZoomIn, keywords: "size magnify percent", unavailable: needProject ?? (paper ? undefined : RS.paper.notOpen), run: openZoomMenu },
    { id: "keytips-list", group: "Help", label: "KeyTips: every tab and tool by keyboard", icon: KeySquare, keywords: "alt keys keyboard ribbon letters", run: () => setKeyPathsOpen(true) },
    { id: "guide", group: "Help", label: "Guide: how Folio works", icon: BookOpen, keywords: "help manual documentation", run: () => showFile("help") },
    { id: "outline", group: "View", label: "Outline of the paper", icon: ListTree, keywords: "headings navigation", pressed: outlineShown,
      unavailable: needProject ?? (documents ? undefined : "Not available here."), run: () => { goCenter("paper"); setOutlineOpen(!outlineShown); } },
    { id: "insights", group: "Go to", label: "Project insights", icon: ChartColumn, keywords: "ai statement record timeline", pressed: insights,
      unavailable: needProject ?? (provenance ? undefined : "Not available here."), run: () => showView("insights") },
    { id: "maps", group: "Go to", label: "Maps", icon: Network, keywords: "evidence argument source timeline", pressed: mapsView,
      unavailable: needProject ?? (maps ? undefined : "Not available here."), run: () => showView("maps") },
    { id: "cite", group: "Go to", label: "Citation check", icon: BookOpenCheck, keywords: "references apa mla verify bibliography", pressed: citeView,
      unavailable: needProject ?? (citations ? undefined : "Not available here."), run: () => showView("cite") },
    { id: "originality", group: "Go to", label: "Originality check", icon: ScanSearch, keywords: "plagiarism similarity matches", pressed: origView,
      unavailable: needProject ?? (originality ? undefined : "Not available here."), run: () => showView("originality") },
    { id: "writing", group: "View", label: "Writing mode (hide everything but the paper)", shortcut: "Mod+Shift+F", global: true, icon: Maximize2, keywords: "focus distraction free",
      unavailable: needProject, pressed: layout.writing, run: () => setWriting(!layoutSnapshot().writing) },
    { id: "left", group: "View", label: "Hide or show the sources panel", icon: PanelLeft, unavailable: needProject, run: () => setCollapsed("left", !layoutSnapshot().left.collapsed) },
    { id: "right", group: "View", label: "Hide or show the side panel", icon: PanelRight, unavailable: needProject, pressed: !!open && !layout.right.collapsed, run: () => setCollapsed("right", !layoutSnapshot().right.collapsed) },
    { id: "a11y", group: "View", label: "Accessibility settings…", shortcut: "Mod+,", global: true, icon: Accessibility, keywords: "text size font contrast motion dyslexia zoom settings", run: () => setA11yOpen(true) },
    { id: "contrast", group: "View", label: highContrastActive(a11y) ? "Turn high contrast off" : "Turn high contrast on", icon: Contrast, keywords: "accessibility",
      run: () => { const on = !highContrastActive(a11y); setA11y({ contrast: on ? "high" : "standard" }); announce(on ? "High contrast on." : "High contrast off."); } },
    ...(["light", "dark", "system"] as const).map((t): Command => ({
      id: `theme-${t}`, group: "View", label: t === "system" ? "Theme: match system" : `Theme: ${t}`, icon: SunMoon, keywords: "appearance colour",
      unavailable: look.canSave && look.saved ? (look.saved.theme === t ? "This theme is showing." : undefined) : "The theme is saved by the Folio core, which is not connected.",
      run: () => { void chooseTheme(t); announce(`Theme: ${t === "system" ? "match system" : t}.`); },
    })),
  ];
  commands.push(...checkpointCommands({ integrity, needProject, open: () => setCheckpointOpen(true) }));
  commands.push(...groupCommands({ people, needProject, openGroup: (m) => setGroup(m === "key" ? "key" : m ? "passing" : "open"), onProblem: setProblem }));
  commands.push(...learningCommands({ learning, needProject, showInsights: () => showView("insights"), showMaps: (t) => { setMapsTab(t); showView("maps"); } }));
  commands.push(...paperCommands(paper));
  for (const c of commands) if (EDITING.has(c.id)) c.edits = true;
  useGlobalShortcuts(commands);
  const overlays = (
    <>
      <Announcer />
      <TipLayer />
      {keyPathsOpen ? <KeyPathsDialog open onClose={() => setKeyPathsOpen(false)} paths={allKeyPaths(visibleTabs(shownTabsRef.current, commands, review), commands)} /> : null}
      <Backstage open={fileOpen} onClose={() => setFileOpen(false)} initial={fileSection} project={open} projects={list}
        onOpenProject={(id) => void openProject(id)} onAllProjects={() => void close()}
        onReviewFile={packages?.reviewPackage ? () => void packages.reviewPackage!().catch(fail) : undefined}
        onNewProject={() => { if (open) void close().then(focusNewProject); else focusNewProject(); }}
        onNewPaper={open && documents && !review ? () => { goCenter("paper"); setTimeout(() => requestNewPaper(), 0); } : undefined}
        onImport={importFiles} onDetails={open && documents ? () => setDetailsOpen(true) : undefined} onExport={open && citations ? () => showView("cite") : undefined}
        onA11y={() => setA11yOpen(true)} onKeys={() => setKeysOpen(true)} onPalette={() => setPaletteOpen(true)} onTour={startTour}
        nextSteps={open ? <NextSteps projectId={open.id} sources={assets.length} evidence={evidence.filter((e) => e.state === "accepted").length}
          claims={claims.filter((c) => !c.withdrawn).length} pulse={record?.events ?? 0}
          documents={documents} citations={citations} originality={originality} provenance={provenance} onImport={importFiles}
          onReadSource={() => { setFileOpen(false); readFirstSource(); }} onClaim={() => { setFileOpen(false); focusClaim(); }} onPaper={() => { setFileOpen(false); goCenter("paper"); }}
          onCitations={citations ? () => { setFileOpen(false); showView("cite"); } : undefined} onOriginality={originality ? () => { setFileOpen(false); showView("originality"); } : undefined} /> : null}
        info={open ? <InfoPage project={open} counts={{ sources: assets.length, evidence: evidence.length, claims: claims.length }} record={record} documents={documents} provenance={provenance}
          go={{ details: documents ? () => { setFileOpen(false); setDetailsOpen(true); } : undefined, protect: packages?.canUseFiles ? () => setFileSection("share") : undefined,
            citations: citations ? () => { setFileOpen(false); showView("cite"); } : undefined,
            writing: writing && paper && !review ? () => { setFileOpen(false); goCenter("paper"); paper.setPanel("writing"); } : undefined,
            originality: originality ? () => { setFileOpen(false); showView("originality"); } : undefined,
            versions: paper ? () => { setFileOpen(false); goCenter("paper"); paper.setPanel("versions"); } : undefined,
            checkpoint: integrity && !review ? () => { setFileOpen(false); setCheckpointOpen(true); } : undefined,
            group: people ? () => { setFileOpen(false); setGroup("open"); } : undefined }}
          nextSteps={<NextSteps projectId={open.id} sources={assets.length} evidence={evidence.filter((e) => e.state === "accepted").length}
            claims={claims.filter((c) => !c.withdrawn).length} pulse={record?.events ?? 0}
            documents={documents} citations={citations} originality={originality} provenance={provenance} onImport={importFiles}
            onReadSource={() => { setFileOpen(false); readFirstSource(); }} onClaim={() => { setFileOpen(false); focusClaim(); }} onPaper={() => { setFileOpen(false); goCenter("paper"); }}
            onCitations={citations ? () => { setFileOpen(false); showView("cite"); } : undefined} onOriginality={originality ? () => { setFileOpen(false); showView("originality"); } : undefined} />} /> : null}
        record={record ? <span className="fo-bs-recordline">{record.broken_at == null ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}
          {record.broken_at == null ? RS.title.recordOk(record.events) : RS.title.recordBroken(record.broken_at)}<InfoTip title={RS.file.record} text={RS.info.record} anchor="record" /></span> : null}
        files={open && packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null}
        theme={<><AppearanceMenu /> <button type="button" className="fo-secondary" aria-pressed={highContrastActive(a11y)}
          onClick={() => { const on = !highContrastActive(a11y); setA11y({ contrast: on ? "high" : "standard" }); announce(on ? "High contrast on." : "High contrast off."); }}>
          <Contrast size={14} aria-hidden="true" />{RS.file.contrast}</button></>} capture={open && capture ? <CaptureControl api={capture} /> : null} />
      <CommandPalette commands={commands} open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      <ShortcutSheet commands={commands} open={keysOpen} onClose={() => setKeysOpen(false)} onTour={startTour} />
      <AccessibilitySettings open={a11yOpen} onClose={() => setA11yOpen(false)} />
      <Tour />
    </>
  );
  const topTools = { onPalette: () => setPaletteOpen(true), onKeys: () => setKeysOpen(true), onA11y: () => setA11yOpen(true) };
  const researchMenus: ResearchMenus = {
    importMenu: importFiles || capture ? { menu: "import", label: "Import sources", short: "Import", icon: FileUp, big: true, edits: true, unavailable: needProject, entries: () => [
      ...(importFiles ? [{ label: "Files: PDF, Word, slides, pictures, web pages, BibTeX, RIS…", icon: FileUp, run: importFiles }] : []),
      ...(capture ? [{ label: "From your browser (Folio Capture)…", icon: Globe, run: () => showFile("settings") }] : []),
    ] } : undefined,
    languageMenu: writing && paper ? { menu: "language", label: "Paper language (the spelling dictionary)", short: dialect === "uk" ? "English (UK)" : dialect === "us" ? "English (US)" : "English", icon: Languages, big: true, edits: true,
      unavailable: review ? RS.paper.readOnly : undefined, entries: () => ([["auto", "English (as the paper is written)"], ["us", "English (United States)"], ["uk", "English (United Kingdom)"]] as const)
        .map(([d, l]) => ({ label: l, checked: dialect === d, run: () => { if (open && paper) void writing.setDialect(open.id, paper.documentId, d).then(() => setDialect(d), fail); } })) } : undefined,
    mapsMenu: maps ? { menu: "maps", label: "Maps", short: "Maps", icon: Network, big: true, unavailable: needProject, entries: () => ([
      ["argument", "Argument map", Workflow], ["evidence", "Evidence map", Highlighter], ["sources", "Source map", Library], ["knowledge", "Knowledge map", Share2], ["timeline", "Contribution timeline", GanttChart],
    ] as const).map(([t, l, icon]) => ({ label: l, icon, run: () => { setMapsTab(t); showView("maps"); } })) } : undefined,
  };
  const tabs = ribbonTabs({ inTable: !!open && inTable, paper, research: researchMenus });
  // With no project open, the ribbon offers only what needs none (help).
  const shownTabs = open ? tabs : tabs.filter((t) => t.id === "help");
  shownTabsRef.current = shownTabs;
  const paperEl = open && documents ? <Paper readOnly={review} api={documents} projectId={open.id} evidence={evidence} claims={claims} onProblem={fail} writing={writing}
    references={citations ? (s) => citations.references(s === "chicago17" ? "chicago17_author_date" : s, true) : undefined} /> : null;
  const sourceEl = open && reading ? <>
      {research && sourceDetails === reading.asset.id ? <SourceDetails api={research} projectId={open.id} asset={reading.asset} style={projectStyle}
        onClose={() => setSourceDetails(null)} onProblem={fail} /> : null}
      {vision && open && isVisual(reading.asset.media_type) ? <GlassScreen api={vision} projectId={open.id} asset={reading.asset} onNotice={setNotice} /> : null}
      {sources ? <SourceViewer projectId={open.id} reading={reading} assets={assets} sources={sources} research={research}
        provenance={provenance} annotations={annotations} vision={vision} onNotice={setNotice} onProblem={fail} onSaved={() => void loadProject()} /> : null}
    </> : null;
  const head = (
    <header className="fo-head" data-fullscreen={fullScreen || undefined}>
      <div className="fo-top">
        <TitleRow project={open} review={review} record={record} commands={commands} onPalette={topTools.onPalette} onA11y={topTools.onA11y}
          onRename={projects && open && !reviewPkg ? (name) => void projects.rename(open, name).then(() => loadProjects(), fail) : undefined}
          onRecord={open && provenance ? () => showView("insights") : undefined}
          qat={open ? <QuickAccess commands={commands} /> : null}
          end={<>{open && layout.writing ? <WritingModeToggle /> : null}<OfflineIndicator api={packages} />{capture ? <CaptureBadge api={capture} /> : null}</>} />
      </div>
      {projects && !unavailable ? <Ribbon tabs={shownTabs} commands={commands} review={review} onFile={() => showFile()} fileOpen={fileOpen}
        onFullScreen={open ? () => { setFullScreen(true); announce(RS.display.fullScreen); } : undefined}
        assistant={open && assistant ? { run: openAssistant, pressed: !layout.right.collapsed && rightTab === "assistant" } : undefined} /> : null}
    </header>
  );

  const sourceFacts = useSourceFacts(research, provenance, citations, openId, record?.events ?? 0, assets.length >= FILTER_FROM, evidence);
  const shownAssets = sourceFacts ? filterSources(assets, sourceFacts, sq) : assets;
  if (unavailable || !projects) {
    return (
      <div className="shell fo-app">
        <SkipLinks hasLeft={false} hasRight={false} />
        {head}
        <main className="fo-empty fo-center" id="fo-main"><p>{unavailable ?? "The Folio core is not connected."} Nothing here is invented, so there is nothing to show.</p></main>
        {overlays}
      </div>
    );
  }

  return (
    <div className="shell fo-app">
      <SkipLinks hasLeft={!open || !layout.left.collapsed} hasRight={!!open && !layout.right.collapsed} />
      <FollowPageWhenStacked />
      {fullScreen ? <div className="fo-fullscreen-zone" aria-hidden="true" /> : null}
      {head}
      {problem ? <div className="fo-banner" role="alert"><OctagonAlert size={16} aria-hidden="true" /><span>{problem}</span> <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></div> : null}
      {notice ? <div className="fo-banner fo-banner--ok" role="status"><CircleCheck size={16} aria-hidden="true" /><span>{notice}</span> <button className="fo-link" onClick={() => setNotice(null)}>Dismiss</button></div> : null}
      {comparing && vision && research?.confirmOcr && openId ? <OcrCompare e={comparing} onClose={() => setComparing(null)}
        picture={() => { const a = assets.find((x) => x.id === comparing.asset_id); return a?.media_type.startsWith("image/") ? vision.image(a.id) : vision.pageImage(comparing.asset_id ?? "", comparing.locator?.page ?? 1); }}
        {...(vision.ocrCrop ? { crop: () => vision.ocrCrop!(comparing.id) } : {})}
        onAnswer={async (m) => { await research.confirmOcr!(openId, comparing, m); await loadProject(); }} /> : null}
      {people ? <ReceiveHandoff api={people} onChanged={() => void loadProjects()} onNotice={setNotice} onProblem={setProblem} /> : null}
      {integrity && checkpointOpen && open ? <CheckpointDialog api={integrity} projectId={open.id} readOnly={review} onClose={() => setCheckpointOpen(false)} /> : null}
      {review && open ? <ReviewBanner research={research} integrity={integrity} onShowCheckpoints={() => setCheckpointOpen(true)} onOpenNormally={() => void openProject(open.id)} onClose={() => void close()} /> : null}
      <div className="fo-body">
        {open && layout.left.collapsed ? null : <nav className={open ? "fo-left" : "fo-left fo-library"} id="fo-left" aria-label={open ? "Sources" : "Projects"}>
          {open ? (
            <PanelFrame name={RS.panel.sources} title={RS.panel.sourcesTitle} onClose={() => setCollapsed("left", true)} pinned={pins.left} onPin={(on) => setPinned("left", on)}
              tools={<>
                <InfoTip title={RS.panel.sourcesTitle} text={RS.info.sources} anchor="sources" />
                {importFiles ? <IconButton icon={FileUp} label="Import files" shortcut={keyLabel("Mod+O")} onClick={importFiles} /> : null}
              </>}>
              {sources ? <ImportProblems api={sources} projectId={open.id} /> : null}
              {assets.length === 0 ? (
                <EmptyState icon={FileUp} title={RS.empty.sources} action={importFiles ? { label: RS.empty.sourcesAction, onClick: importFiles, icon: FileUp } : undefined} />
              ) : null}
              {sourceFacts ? <SourceFilter q={sq} onChange={setSq} shown={shownAssets.length} total={assets.length} citedKnown={!!sourceFacts.cited} /> : null}
              <ul className="fo-list" ref={sourceList} onKeyDown={sourceKeys} aria-label="Sources">
                {shownAssets.map((a) => (
                  <li key={a.id} className="fo-source-item">
                    <button className="fo-nav" aria-current={reading?.asset.id === a.id ? "true" : undefined} onClick={() => void read(a)} title={a.name}>
                      <span id={`fo-asset-${a.id}`} className="fo-nav-name">{a.name}</span>
                      <span className="fo-muted">{stateWord(a)}</span>
                    </button>
                    {a.extraction === "failed" && a.extraction_error ? <span className="fo-asset-why">{a.extraction_error}</span> : null}
                    {research ? <button className="fo-quiet fo-nav-details" aria-label="Source details" aria-describedby={`fo-asset-${a.id}`} aria-pressed={sourceDetails === a.id}
                      onClick={() => { setSourceDetails(sourceDetails === a.id ? null : a.id); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); if (reading?.asset.id !== a.id || centerTab !== "source") void read(a); }}><Info size={14} aria-hidden="true" />Details</button> : null}
                  </li>
                ))}
              </ul>
            </PanelFrame>
          ) : (
            <>
              <PanelHeader icon={FolderOpen} title="Projects" />
              {list.filter((p) => p.status === "active").length === 0 ? (
                <EmptyState icon={FolderPlus} title="No projects yet">
                  <p>A project is one paper with its own sources, evidence and record. Give it the title of your paper below.</p>
                </EmptyState>
              ) : null}
              <ul className="fo-list" ref={projectList} onKeyDown={projectKeys} aria-label="Projects">
                {list.filter((p) => p.status === "active").map((p) => (
                  <li key={p.id} className="fo-project-item"><button className="fo-nav" onClick={() => void openProject(p.id)} title={p.name}><span className="fo-nav-name">{p.name}</span></button>
                    {projects.review ? <MoreMenu label="Review options" items={[{ label: "Open for review (read-only)", onSelect: () => void reviewProject(p.id) }]} /> : null}</li>
                ))}
              </ul>
              <form className="fo-new" onSubmit={(e) => { e.preventDefault(); void create(); }}>
                <label htmlFor="fo-new-name" className="fo-label">New project</label>
                <input id="fo-new-name" value={newName} onChange={(e) => setNewName(e.target.value)} placeholder="Title of your paper" maxLength={200} />
                <button type="submit" className="fo-primary" disabled={!newName.trim()} aria-describedby={newName.trim() ? undefined : "fo-new-why"}><FolderPlus size={14} aria-hidden="true" />Create</button>
                {newName.trim() ? null : <span id="fo-new-why" className="fo-muted">Type a title to create the project.</span>}
              </form>
              {packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null}
              {people ? <ReceiveButton api={people} onProblem={setProblem} /> : null}
            </>
          )}
          {!open && capture ? <CaptureControl api={capture} /> : null}
        </nav>}
        {open && !layout.left.collapsed ? <PanelHandle side="left" /> : null}

        <main className="fo-center" id="fo-main">
          {open && people && group !== "closed" ? <GroupDialog api={people} projectId={open.id} isOpen onClose={() => setGroup("closed")} startPassing={group === "passing"} startOnKey={group === "key"}
            onNotice={(t) => { setNotice(t); void loadProjects(); }} onProblem={setProblem} /> : null}
          {open && documents && detailsOpen ? <ProjectDetailsDialog api={documents} projectId={open.id} onClose={() => setDetailsOpen(false)} /> : null}
          {open && documents && reading && !(insights && provenance) && !(citeView && citations) && !(mapsView && maps) && !(origView && originality) ? (
            <div className="fo-center-tabs" role="tablist" aria-label="Workspace" onKeyDown={tabKeys}>
              <button role="tab" aria-selected={centerTab === "paper"} tabIndex={centerTab === "paper" ? 0 : -1} onClick={() => setCenterTab("paper")} title={paper?.name}><PenLine size={14} aria-hidden="true" /><span className="fo-doc-tabname">{paper?.name ?? "Paper"}</span></button>
              <button role="tab" aria-selected={centerTab === "source"} tabIndex={centerTab === "source" ? 0 : -1} onClick={() => setCenterTab("source")} title={reading?.asset.name}><FileText size={14} aria-hidden="true" /><span className="fo-doc-tabname">{reading?.asset.name ?? "Source"}</span></button>
            </div>
          ) : null}
          {open && learning ? <ConceptDialog api={learning} projectId={open.id} onSaved={(id) => openLearning(id)} /> : null}
          {open && mapsView && maps ? <Maps api={maps} projectId={open.id} onClose={() => { setMapsView(false); setMapsTab(undefined); }} initialTab={mapsTab}
              onOpenConcept={learning ? openLearning : undefined} onOpenQuestion={learning ? openLearning : undefined}
              onOpenClaim={(id) => { setRightTab("evidence"); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setMapsView(false); void read(a).then(() => scrollToPassage(at)); } }}
              onOpenSection={(_doc, segment) => { setMapsView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenAssistant={assistant ? () => setRightTab("assistant") : undefined} />
            : open && origView && originality ? <Originality api={originality} projectId={open.id} onClose={() => setOrigView(false)}
              paperBody={documents ? async (id) => (await documents.get(id)).body : undefined}
              onOpenSection={(segment) => { setOrigView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setOrigView(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : open && citeView && citations ? <CitationCheck api={citations} projectId={open.id} projectName={open.name} onClose={() => setCiteView(false)} />
            : open && insights && provenance ? <Insights api={provenance} projectId={open.id} onClose={() => setInsights(false)} writing={writing}
              learning={learning} research={research}
              onOpenClaim={(id) => { setRightTab("evidence"); setCollapsed("right", false); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setInsights(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : !open ? <div className="fo-empty">
                <Welcome hasProjects={list.some((p) => p.status === "active")} onStart={() => { const first = projectList.current?.querySelector<HTMLElement>(".fo-nav"); if (first) first.focus(); else focusNewProject(); }} />
                {guide.welcomeDismissed ? <EmptyState icon={FolderOpen} title="Open a project or start a new one" action={{ label: "New project", onClick: focusNewProject, icon: FolderPlus }}>
                  <p>Each project keeps its own sources, evidence and record.</p>
                </EmptyState> : null}
              </div>
            : documents && centerTab === "paper" && !(split && reading) ? <><Outline />{paperEl}</>
            : !reading ? <div className="fo-empty">
                <EmptyState icon={BookOpenText} title={assets.length ? "Choose a source to read it" : "No sources to read yet"}
                  action={assets.length ? { label: "Go to the sources", onClick: readFirstSource, icon: FileText } : importFiles ? { label: "Import files", onClick: importFiles, icon: FileUp } : undefined}>
                  <p>Select a passage to save it as evidence, with its exact place.</p>
                </EmptyState>
              </div>
            : split && documents ? <div className="fo-split">
                <div className="fo-split-pane"><Outline />{paperEl}</div>
                <section className="fo-split-pane fo-split-source" aria-label={reading.asset.name}>{sourceEl}</section>
              </div>
            : sourceEl}
        </main>

        {open && !layout.right.collapsed ? <PanelHandle side="right" /> : null}
        {open && !layout.right.collapsed ? (
          <aside className="fo-right" id="fo-right" aria-label={rightTab === "assistant" ? "Assistant panel" : rightTab === "reference" ? "Reference" : "Evidence"}>
            <PanelFrame name={RS.panel.side} title={rightTab === "assistant" ? RS.panel.assistantTitle : rightTab === "reference" ? RS.panel.referenceTitle : RS.panel.evidenceTitle}
              onClose={() => setCollapsed("right", true)} pinned={pins.right} onPin={(on) => setPinned("right", on)}
              tools={rightTab === "evidence" ? <InfoTip title={RS.panel.evidenceTitle} text={RS.info.evidence} anchor="evidence" /> : null}>
            {rightTab === "reference" && referenceApi() ? <ReferencePanel api={referenceApi()!} projectId={openId} />
            : assistant && rightTab === "assistant" && openId ? (
              <AssistantPanel api={assistant} projectId={openId} assets={assets} onOpenSource={(id) => { const a = assets.find((x) => x.id === id); if (a) void read(a); }} />
            ) : <>
            {evidence.length === 0 ? (
              <EmptyState icon={Highlighter} title={RS.empty.evidence}
                action={assets.length ? { label: RS.empty.evidenceRead, onClick: readFirstSource, icon: BookOpenText } : importFiles ? { label: RS.empty.evidenceImport, onClick: importFiles, icon: FileUp } : undefined} />
            ) : null}
            <ul className="fo-evidence">
              {evidence.map((e) => (
                <li key={e.id} className="fo-ev" data-state={e.state}>
                  <div className="fo-ev-words" data-folio-source={`evidence:${e.id}`}>{e.kind === "observation" ? e.text : `“${e.text}”`}</div>
                  <div className="fo-ev-meta">
                    <Badge kind="info" icon={KIND_ICON[e.kind]}>{KIND_WORD[e.kind]}</Badge>
                    {e.quote_check === "found" && !e.ocr ? <Badge kind="found">Found word for word</Badge> : null}
                    <OcrBadge e={e} />
                    {e.quote_check === "not_found" ? <Badge kind="notFound">Not in the source</Badge> : null}
                    {e.state !== "accepted" ? <Badge kind={e.state === "proposed" ? "waiting" : "rejected"}>{e.state === "proposed" ? "Waiting for you" : "Rejected"}</Badge> : null}
                    {e.author.type === "assistant" ? <Badge kind="ai">Assistant</Badge> : null}
                  </div>
                  {e.ocr === "unconfirmed" && vision && research?.confirmOcr && !review ? <button className="fo-link" onClick={() => setComparing(e)}>Compare with the picture</button> : null}
                  {e.kind !== "observation" ? <div className="fo-muted">{placeOf(e)}{e.author.type === "assistant" ? " · proposed by the assistant" : e.author.type === "capture" ? " · selected in your browser" : ""}</div> : null}
                </li>
              ))}
            </ul>
            <ClaimsPanel claims={claims} evidence={evidence} api={research} projectId={openId} onProblem={fail} onChanged={() => void loadProject()} onCreate={async (text, kind, ev) => {
              if (!research || !openId) return false;
              try { await research.createClaim(openId, text, kind, ev); await loadProject(); return true; } catch (e) { fail(e); return false; }
            }} />
            </>}
            </PanelFrame>
          </aside>
        ) : null}
      </div>
      <footer className="fo-status">
        <span id={PAPER_STATUS_SLOT} className="fo-status-paper" />
        <span className="fo-grow" />
        {open ? <span className="fo-sr-only">{`${assets.length} sources · ${evidence.length} evidence · ${claims.length} claims`}</span> : <span className="fo-muted">{`${list.length} projects`}</span>}
        {open && provenance ? <RecordingControl api={provenance} projectId={open.id} /> : null}
        {record ? <>
          <span data-testid="record" className="fo-status-icon" data-broken={record.broken_at != null || undefined}
            data-tip={record.broken_at == null ? `Record intact · ${record.events} events` : `Record altered at event ${record.broken_at}`} tabIndex={0}>
            {record.broken_at == null ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}
            <span className="fo-sr-only">{record.broken_at == null ? `Record intact · ${record.events} events` : `Record altered at event ${record.broken_at}`}</span>
          </span>
          <InfoTip title={RS.file.record} text={RS.info.record} anchor="record" />
        </> : null}
        <span className="fo-status-icon" data-tip={RS.savedLocal} tabIndex={0}><HardDrive size={14} aria-hidden="true" /><span className="fo-sr-only">{RS.savedLocal}</span></span>
        {open ? <ZoomControl /> : null}
      </footer>
      {overlays}
    </div>
  );
}

function stateWord(a: AssetSummary): string {
  if (a.retention === "missing") return "Stored copy missing";
  switch (a.extraction) {
    case "extracted": return a.segments === 1 ? "1 passage" : `${a.segments} passages`;
    case "failed": return "Saved · text not read";
    case "unsupported": return "Saved · no reader yet";
    default: return "Reading…";
  }
}

// Folio's workspace, paper first (ADR-0065): a title row and the ribbon on top, the paper (or the
// source you are reading) in the middle of a calm canvas, and side panels only when an action
// needs them (sources, evidence, the assistant…). Everything shown comes from the core; in a
// plain browser there is no core and the window says so instead of inventing anything.
import { Suspense, lazy, useCallback, useEffect, useRef, useState, type KeyboardEvent as ReactKeyboardEvent } from "react";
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
import { mapEditFrom } from "./maps/linkEdit.ts";
import type { LearningApi } from "../data/learning.ts";
import { ConceptDialog } from "./learning/ConceptDialog.tsx";
import { ConceptLayer } from "./learning/ConceptLayer.tsx";
import { learningRequests } from "./learning/bus.ts";
import { learningCommands, useAskOpensAssistant } from "./learning/wiring.tsx";
import { useConceptStore } from "./learning/conceptStore.ts";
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
  type LucideIcon, Stamp, Library, FileOutput, ListTree, Columns2, ZoomIn, BookOpen, ScrollText, X, Globe, Workflow, Share2, GanttChart, FileClock, BotMessageSquare, Languages, KeySquare,
} from "lucide-react";
import { Announcer, Badge, EmptyState, IconButton, PanelHeader, announce, useRovingFocus } from "../components/guide.tsx";
import { CommandPalette, ShortcutSheet, useGlobalShortcuts } from "./CommandPalette.tsx";
import { AccessibilitySettings } from "./AccessibilitySettings.tsx";
import { LANGUAGE_SELECT_ID, LanguageSettings } from "./LanguageSettings.tsx";
import { keyLabel, type Command } from "./commands.ts";
import { NextSteps, SkipLinks, Tour, Welcome, Why, cycleRegion, showWelcomeAgain, useGuide } from "./Guide.tsx";
import { TOUR_CHAPTERS, resumeTour, startTour, tourChapterName, useTour } from "./guide/Tour.tsx";
const GuideView = lazy(() => import("./guide/GuideView.tsx"));
import { highContrastActive, setA11y, useA11y } from "./a11y.ts";
import { appearanceSnapshot, chooseTheme } from "./appearance.ts";
import { layoutSnapshot, setCollapsed, setWriting } from "./layout.ts";
import { ReferencePanel } from "./reference/ReferencePanel.tsx";
import { onLookup, referenceApi } from "../data/reference.ts";
import type { PeopleApi } from "../data/people.ts";
import { GroupDialog } from "./people/GroupDialog.tsx";
import { ReceiveButton, ReceiveHandoff } from "./people/ReceiveHandoff.tsx";
import { groupCommands } from "./people/wiring.tsx";
import { GroupDetails, type GroupTab } from "./groupwork/GroupDetails.tsx";
import { Replay } from "./groupwork/Replay.tsx";
import { groupworkCommands } from "./groupwork/wiring.tsx";
import { groupworkApi } from "../data/groupwork.ts";
import type { IntegrityApi } from "../data/integrity.ts";
import { CheckpointDialog } from "./integrity/CheckpointDialog.tsx";
import { checkpointCommands } from "./integrity/wiring.ts";
import type { SearchApi } from "../data/search.ts";
import { SearchPanel } from "./search/SearchPanel.tsx";
import { LibrarySearch } from "./search/LibrarySearch.tsx";
import type { FindHit } from "../contracts/FindHit";
import { Ribbon, allKeyPaths, visibleTabs } from "./chrome/Ribbon.tsx";
import { KeyPathsDialog } from "./chrome/KeyPaths.tsx";
import { ribbonTabs, type ResearchMenus } from "./chrome/ribbonTabs.tsx";
import { contextual, useObjectContext } from "./chrome/contextTabs.tsx";
import { paperCommands } from "./chrome/paperCommands.ts";
import { useActiveComment, useCommentPrefs, useCommentsController } from "./comments/prefs.ts";
import { PAPER_STATUS_SLOT, openSourceManager, paperSnapshot, requestNewPaper, setRibbonHosted, usePaperChrome } from "./chrome/paperBridge.ts";
import { Backstage, type BackstageSection } from "./chrome/Backstage.tsx";
import { TitleRow } from "./chrome/TitleRow.tsx";
import { PanelFrame } from "./chrome/PanelFrame.tsx";
import { Outline, setOutlineOpen, useOutlineOpen } from "./chrome/Outline.tsx";
import { closeUnpinnedPanels, donePanel, openPanel, setPinned, usePins } from "./chrome/panels.ts";
import { GUIDE_EVENT, InfoTip } from "./chrome/InfoTip.tsx";
import { RS } from "./chrome/ribbonStrings.ts";
import { TipLayer } from "./chrome/TipLayer.tsx";
import { ShortcutsEditor, useCustomKeys, withCustomKeys } from "./chrome/shortcuts.tsx";
import { QuickAccess } from "./chrome/QuickAccess.tsx";
import { InfoPage } from "./chrome/InfoPage.tsx";
import { StartPage, type StartStyle } from "./chrome/StartPage.tsx";
import { requestInsightsTab } from "./chrome/insightsBus.ts";
import type { WritingDialect } from "../contracts/WritingDialect";
import { ZoomControl, openZoomMenu } from "./chrome/ZoomControl.tsx";
import { useLayout } from "./WorkspaceLayout.tsx";
import { SourceTools, sourceCommands } from "./sources/wiring.tsx";
import { FeedbackSide, useFeedbackWiring } from "./feedback/wiring.tsx";
import { t, useT } from "../i18n/index.ts";
import { insightApi } from "../data/insight.ts";
import { Overview } from "./insight/Overview.tsx";
import { Statistics } from "./insight/Statistics.tsx";
import { ClassReview } from "./insight/ClassReview.tsx";
import { insightCommands, type InsightView } from "./insight/wiring.tsx";
import "./app.css";
import { RefsDialogs } from "./refs/RefsDialogs.tsx";
import { paperDialectChanged } from "./refs/paperRefs.ts";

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
  /** Search everything in a project and across included projects (ADR-0064). */
  search?: SearchApi | null | undefined;
  /** Why there is no core (browser preview). */
  unavailable?: string;
}

/** The word for a kind of evidence in the interface language. */
export function evidenceKindWord(k: EvidenceKind): string { return t("common.evidenceKind", { kind: k }); }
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

export function App({ projects, sources, research, provenance, capture, packages, documents, citations, originality, assistant, vision, maps, annotations, writing, learning, people, integrity, search, unavailable }: AppProps) {
  const t = useT();
  const [centerTab, setCenterTab] = useState<"paper" | "source">("paper");
  const [rightTab, setRightTab] = useState<"evidence" | "assistant" | "reference" | "feedback">("evidence");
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
  const [groupDetails, setGroupDetails] = useState<GroupTab | null>(null);
  const [replayOpen, setReplayOpen] = useState(false);
  const [checkpointOpen, setCheckpointOpen] = useState(false);
  const [sourceDetails, setSourceDetails] = useState<string | null>(null);
  const [projectStyle, setProjectStyle] = useState<CitationStyle | undefined>(undefined);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [findOpen, setFindOpen] = useState(false);
  const [keysOpen, setKeysOpen] = useState(false);
  const [a11yOpen, setA11yOpen] = useState(false);
  const a11y = useA11y();
  const guide = useGuide();
  const [sq, setSq] = useState<SourceQuery>(NO_QUERY);
  const [review, setReview] = useState(false);
  // Statistics, the overview and the class review (ADR-0071).
  const [insView, setInsView] = useState<InsightView>(null);
  const [fromClass, setFromClass] = useState(false);
  const ins = insightApi();
  const overviewFor = useRef<string | null>(null);
  // A `.folio` file open for review without being added to the library (ADR-0055).
  const [reviewPkg, setReviewPkg] = useState<ProjectSummary | null>(null);
  const [comparing, setComparing] = useState<EvidenceView | null>(null);
  const sourceList = useRef<HTMLUListElement>(null);
  const projectList = useRef<HTMLUListElement>(null);
  const sourceKeys = useRovingFocus(sourceList, ".fo-nav");
  const projectKeys = useRovingFocus(projectList, ".fo-nav");
  // The chrome (ADR-0065): the open paper as the ribbon sees it, the panels and the File page.
  const paper = usePaperChrome();
  // Review › Comments tools follow the comments shown and the one chosen (ADR-0066).
  useCommentsController(); useCommentPrefs(); useActiveComment();
  const objectContext = useObjectContext(paper);
  const layout = useLayout();
  const pins = usePins();
  const outlineShown = useOutlineOpen();
  const [fileOpen, setFileOpen] = useState(false);
  // View › Split: the paper and the source being read side by side.
  const [split, setSplit] = useState(false);
  const conceptLayer = useConceptStore().layer;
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
  // The guide (ADR-0068): undefined while closed, null at the last chapter read, or an anchor.
  const [guideAt, setGuideAt] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    const on = (e: Event) => { setFileOpen(false); setGuideAt((e as CustomEvent<{ anchor?: string }>).detail?.anchor ?? null); };
    window.addEventListener(GUIDE_EVENT, on);
    return () => window.removeEventListener(GUIDE_EVENT, on);
  }, []);

  const fail = useCallback((e: unknown) => { const msg = failureText(e); setProblem(msg); announce(msg, "assertive"); }, []);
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

  /** A new project from the start page: blank, or set up for a citation style. */
  const createWith = async (name: string, style: StartStyle) => {
    if (!projects) return;
    try {
      const p = await projects.create(name);
      await projects.open(p.id);
      if (style && documents?.setAssignment) {
        const a = await documents.assignment();
        await documents.setAssignment(p.id, { ...a.details, citation_style: style }, a.revision);
      }
      await loadProjects();
    } catch (e) { fail(e); }
  };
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
    setInsights(v === "insights" && !now); setMapsView(v === "maps" && !now); setCiteView(v === "cite" && !now); setOrigView(v === "originality" && !now); setInsView(null);
  };
  const showView = (v: CenterView | null) => {
    setInsights(v === "insights"); setMapsView(v === "maps"); setCiteView(v === "cite"); setOrigView(v === "originality"); setInsView(null);
  };
  const showInsight = (v: InsightView) => { showView(null); setInsView(v); };
  const reviewSeveral = () => { if (!ins?.reviewSeveral) return; setFileOpen(false); showInsight("class"); void ins.reviewSeveral().catch(fail); };
  // A project opened for review shows its overview first; a row of the class list opens there too.
  useEffect(() => {
    if (review && openId && overviewFor.current !== openId) { overviewFor.current = openId; showInsight("overview"); }
    if (!review) overviewFor.current = null;
  }, [review, openId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => packages?.onImported((r) => {
    if (insView !== "class" && !fromClass) return;
    if (r.ok && r.review) void loadProjects();
    else if (!r.ok && !r.password) setProblem(r.summary);
  }), [packages, insView, fromClass, loadProjects]);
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
  const focusClaim = () => {
    setRightTab("evidence"); setCollapsed("right", false);
    setTimeout(() => document.getElementById("fo-claim-text")?.focus(), 0);
  };
  const needProject = open ? undefined : t("app.openAProjectFirst");
  useAskOpensAssistant(() => { setRightTab("assistant"); setCollapsed("right", false); });
  const openAssistant = () => { setRightTab("assistant"); openPanel("right"); };
  const openLearning = (focusId: string) => { learningRequests.request({ tab: "learning", focusId }); showView("insights"); };
  /** Open a search result exactly where it was found. */
  const openHit = (h: FindHit) => {
    const p = h.place;
    const asset = p.asset_id ? assets.find((x) => x.id === p.asset_id) : undefined;
    switch (h.kind) {
      case "paper": case "paper_version": case "comment": case "code":
        goCenter("paper"); scrollToSegment(p.segment_id ?? null);
        if (h.kind === "paper_version") setNotice(t("search.fromVersion", { revision: p.revision ?? "?" }));
        return;
      case "claim":
        setRightTab("evidence"); setCollapsed("right", false); scrollToSegment(null, `fo-claim-${p.record_id ?? ""}`); return;
      case "concept": case "question": case "learning":
        if (p.record_id) openLearning(p.record_id); return;
      case "ai":
        setRightTab("assistant"); setCollapsed("right", false); return;
      case "source":
        if (asset) { setSourceDetails(asset.id); showView(null); void read(asset); }
        return;
      default:
        if (asset) { showView(null); void read(asset).then(() => scrollToPassage(p.char_start ?? null)); }
    }
  };
  const look = appearanceSnapshot();
  const tour = useTour();
  const commands: Command[] = [
    { id: "palette", group: t("app.help"), label: t("app.commandPalette"), shortcut: "Mod+K / Mod+Shift+K", global: true, icon: CommandIcon, keywords: t("app.actionsSearch"), run: () => setPaletteOpen(true) },
    { id: "keys", group: t("app.help"), label: t("app.keyboardShortcuts"), shortcut: "Mod+/", global: true, icon: Keyboard, keywords: t("app.keysHelp"), run: () => setKeysOpen(true) },
    { id: "tour", group: t("app.help"), label: t("app.takeTheTour"), icon: Sparkles, keywords: t("app.helpGuideIntroduction"), run: () => (tour.paused ? resumeTour() : startTour("start")) },
    ...TOUR_CHAPTERS.map((c): Command => ({ id: `tour-${c.id}`, group: t("app.help"), label: t("tour.command", { chapter: tourChapterName(c.id) }), icon: Sparkles, keywords: t("app.helpGuideIntroduction"), run: () => { setFileOpen(false); startTour(c.id); } })),
    { id: "welcome", group: t("app.help"), label: t("app.showTheWelcomeAgain"), icon: Sparkles, keywords: t("app.helpFirstRun"), run: () => { showWelcomeAgain(); if (open) void close(); } },
    { id: "next-region", group: t("app.help"), label: t("app.moveToTheNextPart"), shortcut: "F6", global: true, keywords: t("app.focusLandmarkRegion"), run: () => cycleRegion(false) },
    { id: "prev-region", group: t("app.help"), label: t("app.moveToThePreviousPart"), shortcut: "Shift+F6", global: true, keywords: t("app.focusLandmarkRegion"), run: () => cycleRegion(true) },
    { id: "new-project", group: t("app.project"), label: t("app.newProject"), icon: FolderPlus, keywords: t("app.createStart"), run: () => { if (open) void close().then(focusNewProject); else focusNewProject(); } },
    { id: "review-file", group: t("app.project"), label: t("app.reviewAFolioFileRead"), icon: FolderOpen, keywords: t("app.instructorOpenPackageCheckRecord"),
      unavailable: packages?.reviewPackage ? undefined : t("app.reviewingAProjectFileNeeds"), run: () => void packages?.reviewPackage?.().catch(fail) },
    { id: "all-projects", group: t("app.project"), label: t("app.allProjects"), icon: FolderOpen, keywords: t("app.closeSwitch"), unavailable: needProject, run: () => void close() },
    { id: "search", group: t("app.goTo"), label: t("search.command"), shortcut: "Mod+Shift+E", global: true, icon: ScanSearch,
      keywords: t("search.commandKeywords"),
      unavailable: needProject ?? (search ? undefined : t("search.needsCore")), run: () => setFindOpen(true) },
    { id: "import", group: t("app.project"), label: t("app.importFiles"), shortcut: "Mod+O", global: true, icon: FileUp, keywords: t("app.addSourcesPdfWordOpen"),
      unavailable: needProject ?? (importFiles ? undefined : t("app.importingFilesNeedsTheDesktop")), run: () => importFiles?.() },
    { id: "details", group: t("app.project"), label: t("app.projectDetails"), icon: ClipboardList, keywords: t("app.assignmentInstructionsStyle"),
      unavailable: needProject ?? (documents ? undefined : t("app.notAvailableHere")), run: () => setDetailsOpen(true) },
    { id: "paper", group: t("app.goTo"), label: t("app.paper"), icon: PenLine, keywords: t("app.writeDraftDocument"),
      unavailable: needProject ?? (documents ? undefined : t("app.notAvailableHere")), run: () => goCenter("paper") },
    { id: "source", group: t("app.goTo"), label: t("app.sourceYouAreReading"), icon: FileText, keywords: t("app.kwRead"), unavailable: needProject, run: () => goCenter("source") },
    { id: "evidence", group: t("app.goTo"), label: t("app.evidenceAndClaimsPanel"), icon: Highlighter, keywords: t("app.kwQuotes"), unavailable: needProject,
      run: () => { setRightTab("evidence"); setCollapsed("right", false); } },
    { id: "add-claim", group: t("app.goTo"), label: t("app.addAClaim"), icon: Quote, keywords: t("app.statementArgument"), unavailable: needProject, run: focusClaim },
    { id: "assistant", group: t("app.goTo"), label: t("app.assistant"), icon: Bot, keywords: t("app.aiModelAsk"),
      unavailable: needProject ?? (assistant ? undefined : t("app.notAvailableHere")), run: () => { setRightTab("assistant"); setCollapsed("right", false); } },
    { id: "reference", group: t("app.goTo"), label: t("app.referenceDictionaryThesaurusEncyclopedia"), icon: BookA, keywords: t("app.defineSynonymLookUpWiktionary"),
      unavailable: needProject ?? (referenceApi() ? undefined : t("app.notAvailableHere")), run: () => { setRightTab("reference"); setCollapsed("right", false); } },
    { id: "next-steps", group: t("app.goTo"), label: t("app.nextSteps"), icon: ListChecks, keywords: t("app.checklistProgress"), unavailable: needProject, run: () => showFile("info") },
    { id: "file", group: t("app.project"), label: RS.cmd.file, shortcut: "Alt+F", icon: FolderOpen, keywords: RS.kw["file"], run: () => showFile() },
    { id: "sources-panel", group: t("app.goTo"), label: RS.cmd.sourcesPanel, icon: Library, keywords: RS.kw["sources-panel"], unavailable: needProject, pressed: !!open && !layout.left.collapsed,
      run: () => { if (layout.left.collapsed) showSources(); else setCollapsed("left", true); } },
    { id: "export", group: t("app.project"), label: RS.cmd.export, icon: FileOutput, keywords: RS.kw["export"],
      unavailable: needProject ?? (citations ? undefined : t("app.notAvailableHere")), run: () => showView("cite") },
    { id: "split", group: t("app.view"), label: RS.cmd.split, icon: Columns2, keywords: RS.kw["split"], pressed: split,
      unavailable: needProject ?? (documents ? (reading ? undefined : RS.cmd.openSourceFirst) : t("app.notAvailableHere")),
      run: () => { const on = !split; setSplit(on); showView(null); setCenterTab(on ? "paper" : centerTab); } },
    { id: "source-manager", group: t("app.goTo"), label: RS.cmd.sourceManager, icon: Library, keywords: RS.kw["source-manager"], unavailable: needProject, run: openSourceManager },
    { id: "source-details", group: t("app.goTo"), label: RS.cmd.sourceDetails, icon: Info, keywords: RS.kw["source-details"],
      unavailable: needProject ?? (research ? (reading ? undefined : RS.cmd.openSourceFirst) : t("app.notAvailableHere")),
      run: () => { if (!reading) return; setSourceDetails(reading.asset.id); setCenterTab("source"); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); } },
    { id: "cite-source", group: t("app.goTo"), label: RS.cmd.citeSource, icon: TextQuote, keywords: RS.kw["cite-source"],
      unavailable: needProject ?? (documents && !review ? undefined : t("app.notAvailableHere")),
      run: () => { goCenter("paper"); setTimeout(() => paperSnapshot()?.act.cite(), 50); } },
    { id: "provenance-report", group: t("app.goTo"), label: RS.cmd.provenance, icon: FileClock, keywords: RS.kw["provenance-report"],
      unavailable: needProject ?? (provenance ? undefined : t("app.notAvailableHere")), run: () => { requestInsightsTab("timeline"); showView("insights"); } },
    { id: "ai-statement", group: t("app.goTo"), label: RS.cmd.aiStatement, icon: BotMessageSquare, keywords: RS.kw["ai-statement"],
      unavailable: needProject ?? (provenance ? undefined : t("app.notAvailableHere")), run: () => { requestInsightsTab("ai"); showView("insights"); } },
    { id: "bibliography", group: t("app.goTo"), label: RS.cmd.bibliography, icon: ScrollText, keywords: RS.kw["bibliography"],
      unavailable: needProject ?? (citations ? undefined : t("app.notAvailableHere")), run: () => showView("cite") },
    { id: "zoom", group: t("app.view"), label: RS.cmd.zoom, icon: ZoomIn, keywords: RS.kw["zoom"], unavailable: needProject ?? (paper ? undefined : RS.paper.notOpen), run: openZoomMenu },
    { id: "keytips-list", group: t("app.help"), label: RS.cmd.keytips, icon: KeySquare, keywords: RS.kw["keytips-list"], run: () => setKeyPathsOpen(true) },
    { id: "guide", group: t("app.help"), label: RS.cmd.guide, shortcut: "F1", global: true, icon: BookOpen, keywords: RS.kw["guide"], run: () => { setFileOpen(false); setGuideAt(null); } },
    { id: "outline", group: t("app.view"), label: RS.cmd.outline, icon: ListTree, keywords: RS.kw["outline"], pressed: outlineShown,
      unavailable: needProject ?? (documents ? undefined : t("app.notAvailableHere")), run: () => { goCenter("paper"); setOutlineOpen(!outlineShown); } },
    { id: "insights", group: t("app.goTo"), label: t("app.projectInsights"), icon: ChartColumn, keywords: t("app.aiStatementRecordTimeline"), pressed: insights,
      unavailable: needProject ?? (provenance ? undefined : t("app.notAvailableHere")), run: () => showView(insights ? null : "insights") },
    { id: "maps", group: t("app.goTo"), label: t("app.maps"), icon: Network, keywords: t("app.evidenceArgumentSourceTimeline"), pressed: mapsView,
      unavailable: needProject ?? (maps ? undefined : t("app.notAvailableHere")), run: () => showView(mapsView ? null : "maps") },
    { id: "cite", group: t("app.goTo"), label: t("app.citationCheck"), icon: BookOpenCheck, keywords: t("app.referencesApaMlaVerify"), pressed: citeView,
      unavailable: needProject ?? (citations ? undefined : t("app.notAvailableHere")), run: () => showView(citeView ? null : "cite") },
    { id: "originality", group: t("app.goTo"), label: t("app.originalityCheck"), icon: ScanSearch, keywords: t("app.plagiarismSimilarityMatches"), pressed: origView,
      unavailable: needProject ?? (originality ? undefined : t("app.notAvailableHere")), run: () => showView(origView ? null : "originality") },
    { id: "writing", group: t("app.view"), label: RS.cmd.writingMode, shortcut: "Mod+Shift+F", global: true, icon: Maximize2, keywords: RS.kw["writing"],
      unavailable: needProject, pressed: layout.writing, run: () => setWriting(!layoutSnapshot().writing) },
    { id: "left", group: t("app.view"), label: RS.cmd.left, icon: PanelLeft, unavailable: needProject, run: () => setCollapsed("left", !layoutSnapshot().left.collapsed) },
    { id: "right", group: t("app.view"), label: RS.cmd.right, icon: PanelRight, unavailable: needProject, pressed: !!open && !layout.right.collapsed, run: () => setCollapsed("right", !layoutSnapshot().right.collapsed) },
    { id: "a11y", group: t("app.view"), label: t("app.accessibilitySettings"), shortcut: "Mod+,", global: true, icon: Accessibility, keywords: t("app.textSizeFontContrastMotion"), run: () => setA11yOpen(true) },
    { id: "language", group: t("app.view"), label: t("app.interfaceLanguage"), icon: Languages, keywords: t("app.kwLanguage"),
      run: () => { setA11yOpen(true); setTimeout(() => document.getElementById(LANGUAGE_SELECT_ID)?.focus(), 50); } },
    { id: "contrast", group: t("app.view"), label: highContrastActive(a11y) ? t("app.turnHighContrastOff") : t("app.turnHighContrastOn"), icon: Contrast, keywords: t("app.kwAccessibility"),
      run: () => { const on = !highContrastActive(a11y); setA11y({ contrast: on ? "high" : "standard" }); announce(on ? t("app.highContrastOn") : t("app.highContrastOff")); } },
    ...(["light", "dark", "system"] as const).map((theme): Command => ({
      id: `theme-${theme}`, group: t("app.view"), label: t("app.themeChoice", { theme }), icon: SunMoon, keywords: t("app.appearanceColour"),
      unavailable: look.canSave && look.saved ? (look.saved.theme === theme ? t("app.thisThemeIsShowing") : undefined) : t("app.theThemeIsSavedBy"),
      run: () => { void chooseTheme(theme); announce(t("app.themeChosen", { theme })); },
    })),
  ];
  commands.push(...insightCommands({ api: ins, needProject, review, view: insView, show: showInsight, reviewSeveral }));
  commands.push(...checkpointCommands({ integrity, needProject, open: () => setCheckpointOpen(true) }));
  commands.push(...groupCommands({ people, needProject, openGroup: (m) => setGroup(m === "key" ? "key" : m ? "passing" : "open"), onProblem: setProblem }));
  commands.push(...groupworkCommands({ api: people ? groupworkApi() : null, needProject, hasPaper: !!documents, openDetails: setGroupDetails, openReplay: () => setReplayOpen(true) }));
  // Research › Learning shows the concept layer as a check box (ADR-0062).
  commands.push(...learningCommands({ learning, needProject, showInsights: () => showView("insights"), showMaps: (tab) => { setMapsTab(tab); showView("maps"); } }).map((c) => (c.id === "concept-layer" ? { ...c, pressed: conceptLayer } : c)));
  commands.push(...sourceCommands({ needProject, review }));
  // Instructor feedback (ADR-0070): given in review mode, opened by the student otherwise.
  const feedbackWiring = useFeedbackWiring({ review, projectId: open?.id ?? null, documents, research, citations, onProblem: fail,
    style: paper ? ({ apa7: "apa7", mla9: "mla9", chicago17: "chicago17_author_date", ieee: "ieee" } as const)[paper.settings.style] : projectStyle,
    showPanel: () => { setRightTab("feedback"); setCollapsed("right", false); } });
  commands.push(...feedbackWiring.commands);
  commands.push(...paperCommands(paper));
  // Contextual tabs (equation, code, Lean, table) while the cursor is in one.
  const context = contextual(paper, objectContext);
  commands.push(...context.commands);
  for (const c of commands) if (EDITING.has(c.id)) c.edits = true;
  // The student's own keys (File › Options › Keyboard shortcuts) apply everywhere.
  const customKeys = useCustomKeys();
  const keyed = withCustomKeys(commands, customKeys);
  commands.splice(0, commands.length, ...keyed);
  useGlobalShortcuts(commands);
  const overlays = (
    <>
      <Announcer />
      <TipLayer />
      <SourceTools projectId={open?.id ?? null} research={research ?? null} review={review} style={paper ? ({ apa7: "apa7", mla9: "mla9", chicago17: "chicago17_author_date", ieee: "ieee" } as const)[paper.settings.style] : projectStyle}
        onRead={(id) => { const a = assets.find((x) => x.id === id); if (a) { showView(null); void read(a); } }}
        onDetails={(id) => { const a = assets.find((x) => x.id === id); if (a) { showView(null); setSourceDetails(id); void read(a); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); } }}
        onImport={importFiles} fallback={showSources} />
      {keyPathsOpen ? <KeyPathsDialog open onClose={() => setKeyPathsOpen(false)} paths={allKeyPaths(visibleTabs(shownTabsRef.current, commands, review), commands)} /> : null}
      <Backstage open={fileOpen} onClose={() => setFileOpen(false)} initial={fileSection} project={open} projects={list}
        onOpenProject={(id) => void openProject(id)} onAllProjects={() => void close()}
        onReviewFile={packages?.reviewPackage ? () => void packages.reviewPackage!().catch(fail) : undefined}
        onReviewSeveral={ins?.reviewSeveral ? reviewSeveral : undefined}
        onNewProject={() => { if (open) void close().then(focusNewProject); else focusNewProject(); }}
        onNewPaper={open && documents && !review ? () => { goCenter("paper"); setTimeout(() => requestNewPaper(), 0); } : undefined}
        onImport={importFiles} onSources={open ? () => { setFileOpen(false); openSourceManager(); } : undefined} onDetails={open && documents ? () => setDetailsOpen(true) : undefined} onExport={open && citations ? () => showView("cite") : undefined}
        onA11y={() => setA11yOpen(true)} onKeys={() => setKeysOpen(true)} onPalette={() => setPaletteOpen(true)} onTour={() => startTour("start")} onGuide={() => setGuideAt(null)}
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
            group: people ? () => { setFileOpen(false); setGroup("open"); } : undefined,
            statistics: ins ? () => { setFileOpen(false); showInsight("statistics"); } : undefined,
            overview: ins && !review ? () => { setFileOpen(false); showInsight("overview"); } : undefined }}
          nextSteps={<NextSteps projectId={open.id} sources={assets.length} evidence={evidence.filter((e) => e.state === "accepted").length}
            claims={claims.filter((c) => !c.withdrawn).length} pulse={record?.events ?? 0}
            documents={documents} citations={citations} originality={originality} provenance={provenance} onImport={importFiles}
            onReadSource={() => { setFileOpen(false); readFirstSource(); }} onClaim={() => { setFileOpen(false); focusClaim(); }} onPaper={() => { setFileOpen(false); goCenter("paper"); }}
            onCitations={citations ? () => { setFileOpen(false); showView("cite"); } : undefined} onOriginality={originality ? () => { setFileOpen(false); showView("originality"); } : undefined} />} /> : null}
        record={record ? <span className="fo-bs-recordline">{record.broken_at == null ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}
          {record.broken_at == null ? RS.title.recordOk(record.events) : RS.title.recordBroken(record.broken_at)}<InfoTip title={RS.file.record} text={RS.info.record} anchor="record" /></span> : null}
        files={open && packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null}
        keys={<ShortcutsEditor commands={commands} />} language={<LanguageSettings selectId="fo-options-language" heading={false} />}
        proofing={(() => { const c = commands.find((x) => x.id === "p-writing-settings"); return c ? { run: c.run, unavailable: c.unavailable } : undefined; })()}
        theme={<><AppearanceMenu /> <button type="button" className="fo-secondary" aria-pressed={highContrastActive(a11y)}
          onClick={() => { const on = !highContrastActive(a11y); setA11y({ contrast: on ? "high" : "standard" }); announce(on ? t("app.highContrastOn") : t("app.highContrastOff")); }}>
          <Contrast size={14} aria-hidden="true" />{RS.file.contrast}</button></>} capture={open && capture ? <CaptureControl api={capture} /> : null} />
      <CommandPalette commands={commands} open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      <RefsDialogs />
      {search && open ? <SearchPanel api={search} open={findOpen} onClose={() => setFindOpen(false)} onOpen={openHit} assets={assets} /> : null}
      <ShortcutSheet commands={commands} open={keysOpen} onClose={() => setKeysOpen(false)} onTour={() => startTour("start")} />
      {guideAt !== undefined ? <Suspense fallback={null}><GuideView open anchor={guideAt} commands={commands} onClose={() => setGuideAt(undefined)} /></Suspense> : null}
      <AccessibilitySettings open={a11yOpen} onClose={() => setA11yOpen(false)} />
      <Tour />
    </>
  );
  const topTools = { onPalette: () => setPaletteOpen(true), onKeys: () => setKeysOpen(true), onA11y: () => setA11yOpen(true) };
  const researchMenus: ResearchMenus = {
    importMenu: importFiles || capture ? { menu: "import", label: RS.rb.importLong, short: RS.rb.import, icon: FileUp, big: true, edits: true, unavailable: needProject, entries: () => [
      ...(importFiles ? [{ label: RS.rb.importFiles, icon: FileUp, run: importFiles }] : []),
      ...(capture ? [{ label: RS.rb.importCapture, icon: Globe, run: () => showFile("settings") }] : []),
    ] } : undefined,
    languageMenu: writing && paper ? { menu: "language", label: RS.rb.paperLanguage, short: dialect === "uk" ? RS.rb.englishUK : dialect === "us" ? RS.rb.englishUS : RS.rb.english, icon: Languages, big: true, edits: true,
      unavailable: review ? RS.paper.readOnly : undefined, entries: () => ([["auto", RS.rb.englishAuto], ["us", RS.rb.englishUnitedStates], ["uk", RS.rb.englishUnitedKingdom]] as const)
        .map(([d, l]) => ({ label: l, checked: dialect === d, run: () => { if (open && paper) void writing.setDialect(open.id, paper.documentId, d).then(() => { setDialect(d); paperDialectChanged(paper.documentId, d); }, fail); } })) } : undefined,
    mapsMenu: maps ? { menu: "maps", label: RS.rb.maps, short: RS.rb.maps, icon: Network, big: true, unavailable: needProject, entries: () => ([
      ["argument", RS.rb.argumentMap, Workflow], ["evidence", RS.rb.evidenceMap, Highlighter], ["sources", RS.rb.sourceMap, Library], ["knowledge", RS.rb.knowledgeMap, Share2], ["timeline", RS.rb.timeline, GanttChart],
    ] as const).map(([t, l, icon]) => ({ label: l, icon, run: () => { setMapsTab(t); showView("maps"); } })) } : undefined,
  };
  const tabs = [...ribbonTabs({ paper, research: researchMenus }), ...(open ? context.tabs : [])];
  // With no project open, the ribbon offers only what needs none (help).
  const shownTabs = open ? tabs : tabs.filter((t) => t.id === "help");
  shownTabsRef.current = shownTabs;
  const paperEl = open && documents ? <Paper readOnly={review} review={feedbackWiring.paperReview} api={feedbackWiring.paperApi ?? documents} projectId={open.id} evidence={evidence} claims={claims} onProblem={fail} writing={writing}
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
      {projects && !unavailable && open ? <Ribbon tabs={shownTabs} commands={commands} review={review} onFile={() => showFile()} fileOpen={fileOpen}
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
        <main className="fo-empty fo-center" id="fo-main"><p>{t("app.nothingHereIsInventedSo", { why: unavailable ?? t("app.theFolioCoreIsNot") })}</p></main>
        {overlays}
      </div>
    );
  }

  return (
    <div className="shell fo-app">
      <SkipLinks hasLeft={!!open && !layout.left.collapsed} hasRight={!!open && !layout.right.collapsed} />
      <FollowPageWhenStacked />
      {fullScreen ? <div className="fo-fullscreen-zone" aria-hidden="true" /> : null}
      {head}
      {problem ? <div className="fo-banner" role="alert"><OctagonAlert size={16} aria-hidden="true" /><span>{problem}</span> <IconButton icon={X} label={t("app.dismiss")} onClick={() => setProblem(null)} /></div> : null}
      {notice ? <div className="fo-banner fo-banner--ok" role="status"><CircleCheck size={16} aria-hidden="true" /><span>{notice}</span> <IconButton icon={X} label={t("app.dismiss")} onClick={() => setNotice(null)} /></div> : null}
      {comparing && vision && research?.confirmOcr && openId ? <OcrCompare e={comparing} onClose={() => setComparing(null)}
        picture={() => { const a = assets.find((x) => x.id === comparing.asset_id); return a?.media_type.startsWith("image/") ? vision.image(a.id) : vision.pageImage(comparing.asset_id ?? "", comparing.locator?.page ?? 1); }}
        {...(vision.ocrCrop ? { crop: () => vision.ocrCrop!(comparing.id) } : {})}
        onAnswer={async (m) => { await research.confirmOcr!(openId, comparing, m); await loadProject(); }} /> : null}
      {people ? <ReceiveHandoff api={people} onChanged={() => void loadProjects()} onNotice={setNotice} onProblem={setProblem} /> : null}
      {integrity && checkpointOpen && open ? <CheckpointDialog api={integrity} projectId={open.id} readOnly={review} onClose={() => setCheckpointOpen(false)} /> : null}
      {review && open ? <ReviewBanner research={research} integrity={integrity} onFeedback={() => { setRightTab("feedback"); setCollapsed("right", false); }} onShowCheckpoints={() => setCheckpointOpen(true)} onReplay={documents && groupworkApi() ? () => setReplayOpen(true) : undefined} onOpenNormally={() => void openProject(open.id)} onClose={() => void close()} /> : null}
      <div className="fo-body">
        {!open || layout.left.collapsed ? null : <nav className="fo-left" id="fo-left" aria-label={t("app.sources")}>
          {open ? (
            <PanelFrame name={RS.panel.sources} title={RS.panel.sourcesTitle} onClose={() => setCollapsed("left", true)} pinned={pins.left} onPin={(on) => setPinned("left", on)}
              tools={<>
                <InfoTip title={RS.panel.sourcesTitle} text={RS.info.sources} anchor="sources" />
                {importFiles ? <IconButton icon={FileUp} label={t("app.importFiles2")} shortcut={keyLabel("Mod+O")} onClick={importFiles} /> : null}
              </>}>
              {sources ? <ImportProblems api={sources} projectId={open.id} /> : null}
              {assets.length === 0 ? (
                <EmptyState icon={FileUp} title={RS.empty.sources} action={importFiles ? { label: RS.empty.sourcesAction, onClick: importFiles, icon: FileUp } : undefined} />
              ) : null}
              {sourceFacts ? <SourceFilter q={sq} onChange={setSq} shown={shownAssets.length} total={assets.length} citedKnown={!!sourceFacts.cited} /> : null}
              <ul className="fo-list" ref={sourceList} onKeyDown={sourceKeys} aria-label={t("app.sources")}>
                {shownAssets.map((a) => (
                  <li key={a.id} className="fo-source-item">
                    <button className="fo-nav" aria-current={reading?.asset.id === a.id ? "true" : undefined} onClick={() => void read(a)} title={a.name}>
                      <span id={`fo-asset-${a.id}`} className="fo-nav-name">{a.name}</span>
                      <span className="fo-muted">{stateWord(a)}</span>
                    </button>
                    {a.extraction === "failed" && a.extraction_error ? <span className="fo-asset-why">{a.extraction_error}</span> : null}
                    {research ? <button className="fo-quiet fo-nav-details" aria-label={t("app.sourceDetails")} aria-describedby={`fo-asset-${a.id}`} aria-pressed={sourceDetails === a.id}
                      onClick={() => { setSourceDetails(sourceDetails === a.id ? null : a.id); documents?.assignment().then((v) => setProjectStyle(citationStyleOf(v.details.citation_style)), () => {}); if (reading?.asset.id !== a.id || centerTab !== "source") void read(a); }}><Info size={14} aria-hidden="true" />{t("app.details")}</button> : null}
                  </li>
                ))}
              </ul>
            </PanelFrame>
          ) : null}
        </nav>}
        {open && !layout.left.collapsed ? <PanelHandle side="left" /> : null}

        <main className="fo-center" id="fo-main">
          {/* Files that could not be imported are said even while the sources panel is closed. */}
          {open && sources && layout.left.collapsed ? <ImportProblems api={sources} projectId={open.id} /> : null}
          {open && people && group !== "closed" ? <GroupDialog api={people} projectId={open.id} isOpen onClose={() => setGroup("closed")} startPassing={group === "passing"} startOnKey={group === "key"}
            onNotice={(text) => { setNotice(text); void loadProjects(); }} onProblem={setProblem} /> : null}
          {open && people && groupworkApi() && groupDetails ? <GroupDetails api={groupworkApi()!} people={people} projectId={open.id} review={review} initial={groupDetails}
            onClose={() => setGroupDetails(null)} onNotice={setNotice} onProblem={setProblem}
            run={(id) => { setGroupDetails(null); commands.find((c) => c.id === id && !c.unavailable)?.run(); }} /> : null}
          {open && documents && groupworkApi() && replayOpen ? <Replay api={groupworkApi()!} documents={documents} review={review} onClose={() => setReplayOpen(false)} onProblem={setProblem} /> : null}
          {open && documents && detailsOpen ? <ProjectDetailsDialog api={documents} projectId={open.id} onClose={() => setDetailsOpen(false)} /> : null}
          {open && documents && reading && !(insights && provenance) && !(citeView && citations) && !(mapsView && maps) && !(origView && originality) ? (
            <div className="fo-center-tabs" role="tablist" aria-label={t("app.workspace")} onKeyDown={tabKeys}>
              <button role="tab" aria-selected={centerTab === "paper"} tabIndex={centerTab === "paper" ? 0 : -1} onClick={() => setCenterTab("paper")} title={paper?.name}><PenLine size={14} aria-hidden="true" /><span className="fo-doc-tabname">{paper?.name ?? t("app.paper")}</span></button>
              <button role="tab" aria-selected={centerTab === "source"} tabIndex={centerTab === "source" ? 0 : -1} onClick={() => setCenterTab("source")} title={reading?.asset.name}><FileText size={14} aria-hidden="true" /><span className="fo-doc-tabname">{reading?.asset.name ?? t("app.source")}</span></button>
            </div>
          ) : null}
          {open && learning ? <ConceptDialog api={learning} projectId={open.id} onSaved={(id) => openLearning(id)} /> : null}
          {open && learning ? <ConceptLayer api={learning} projectId={open.id} onOpenInsights={() => showView("insights")} /> : null}
          {insView === "class" && ins ? <ClassReview api={ins} onOpened={() => { setFromClass(true); }} onClose={() => { setInsView(null); setFromClass(false); }} />
            : open && insView && insView !== "class" && ins ? (() => {
              const go = { passage: (_doc: string, seg: string) => { setInsView(null); setCenterTab("paper"); scrollToSegment(seg); },
                source: (assetId: string) => { const a = assets.find((x) => x.id === assetId); if (a) { setInsView(null); void read(a); } },
                record: (id: string) => { if (id.startsWith("src_")) { setInsView(null); openSourceManager(); } else { setInsView(null); setRightTab("evidence"); setCollapsed("right", false); scrollToSegment(null, `fo-claim-${id}`); } },
                aiStatement: provenance ? () => { requestInsightsTab("ai"); showView("insights"); } : undefined };
              return insView === "overview"
                ? <Overview api={ins} go={go} review={review} onClose={() => { setInsView(null); goCenter("paper"); }} onBackToClass={fromClass ? () => setInsView("class") : undefined}
                  onFeedback={() => { setRightTab("feedback"); setCollapsed("right", false); }} />
                : <section className="fo-insights" aria-label={t("insight.stats.title")}><div className="fo-ins-head"><span className="fo-grow" /><button type="button" className="fo-quiet" onClick={() => setInsView(null)}>{t("insight.close")}</button></div>
                  <div className="fo-ins-body"><Statistics api={ins} go={go} heading={2} /></div></section>;
            })()
            : open && mapsView && maps ? <Maps api={maps} projectId={open.id} onClose={() => { setMapsView(false); setMapsTab(undefined); }} initialTab={mapsTab}
              edit={review ? undefined : mapEditFrom(research, learning, open.id)}
              onOpenConcept={learning ? openLearning : undefined} onOpenQuestion={learning ? openLearning : undefined}
              onOpenClaim={(id) => { setRightTab("evidence"); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setMapsView(false); void read(a).then(() => scrollToPassage(at)); } }}
              onOpenSection={(_doc, segment) => { setMapsView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenAssistant={assistant ? () => setRightTab("assistant") : undefined} />
            : open && origView && originality ? <Originality api={originality} projectId={open.id} onClose={() => setOrigView(false)}
              paperBody={documents ? async (id) => (await documents.get(id)).body : undefined}
              onOpenSection={(segment) => { setOrigView(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setOrigView(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : open && citeView && citations ? <CitationCheck api={citations} projectId={open.id} projectName={open.name} onClose={() => setCiteView(false)}
              onCite={documents && !review ? () => { setCiteView(false); goCenter("paper"); setTimeout(() => paperSnapshot()?.act.cite(), 50); } : undefined} />
            : open && insights && provenance ? <Insights api={provenance} projectId={open.id} onClose={() => setInsights(false)} writing={writing}
              learning={learning} research={research}
              onOpenSection={(segment) => { setInsights(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenClaim={(id) => { setRightTab("evidence"); setCollapsed("right", false); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setInsights(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : !open ? <StartPage projects={list} onOpen={(id) => void openProject(id)} onReview={projects.review ? (id) => void reviewProject(id) : undefined}
                onCreate={createWith}
                onOpenFile={packages?.canUseFiles ? () => void packages.openPackage().catch(fail) : undefined}
                onReviewFile={packages?.reviewPackage ? () => void packages.reviewPackage!().catch(fail) : undefined}
                onReviewSeveral={ins?.reviewSeveral ? reviewSeveral : undefined}
                onReceive={people?.canUseFiles ? () => void people.receive().catch(fail) : undefined}
                onFiles={packages ? () => showFile("share") : undefined}
                welcome={<Welcome hasProjects={list.some((p) => p.status === "active")} onStart={() => { const first = document.querySelector<HTMLElement>(".fo-start-list .fo-nav"); if (first) first.focus(); else focusNewProject(); }} />}
                capture={capture ? <CaptureControl api={capture} /> : null}
                search={search ? <LibrarySearch api={search} projects={list} onOpenProject={(id) => void openProject(id)} /> : null}
                files={packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null} />
            : documents && centerTab === "paper" && !(split && reading) ? <><Outline />{paperEl}</>
            : !reading ? <div className="fo-empty">
                <EmptyState icon={BookOpenText} title={assets.length ? t("app.chooseASourceToRead") : t("app.noSourcesToReadYet")}
                  action={assets.length ? { label: t("app.goToTheSources"), onClick: readFirstSource, icon: FileText } : importFiles ? { label: t("app.importFiles2"), onClick: importFiles, icon: FileUp } : undefined}>
                  <p>{t("app.selectAPassageToSave")}</p>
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
          <aside className="fo-right" id="fo-right" aria-label={rightTab === "assistant" ? t("app.assistantPanel") : rightTab === "reference" ? t("app.reference") : rightTab === "feedback" ? t("feedback.panel") : t("app.evidence")}>
            <PanelFrame name={RS.panel.side} title={rightTab === "assistant" ? RS.panel.assistantTitle : rightTab === "reference" ? RS.panel.referenceTitle : rightTab === "feedback" ? t("feedback.panel") : RS.panel.evidenceTitle}
              onClose={() => setCollapsed("right", true)} pinned={pins.right} onPin={(on) => setPinned("right", on)}
              tools={rightTab === "evidence" ? <InfoTip title={RS.panel.evidenceTitle} text={RS.info.evidence} anchor="evidence" /> : null}>
            {rightTab === "feedback" ? <FeedbackSide review={review} onProblem={fail} onNotice={setNotice} />
            : rightTab === "reference" && referenceApi() ? <ReferencePanel api={referenceApi()!} projectId={openId} />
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
                    <Badge kind="info" icon={KIND_ICON[e.kind]}>{evidenceKindWord(e.kind)}</Badge>
                    {e.quote_check === "found" && !e.ocr ? <Badge kind="found">{t("app.foundWordForWord")}</Badge> : null}
                    <OcrBadge e={e} />
                    {e.quote_check === "not_found" ? <Badge kind="notFound">{t("app.notInTheSource")}</Badge> : null}
                    {e.state !== "accepted" ? <Badge kind={e.state === "proposed" ? "waiting" : "rejected"}>{e.state === "proposed" ? t("app.waitingForYou") : t("app.rejected")}</Badge> : null}
                    {e.author.type === "assistant" ? <Badge kind="ai">{t("app.assistant")}</Badge> : null}
                  </div>
                  {e.ocr === "unconfirmed" && vision && research?.confirmOcr && !review ? <button className="fo-quiet" onClick={() => setComparing(e)}>{t("app.compareWithThePicture")}</button> : null}
                  {e.kind !== "observation" ? <div className="fo-muted">{placeOf(e)}{e.author.type === "assistant" ? t("app.proposedByTheAssistant") : e.author.type === "capture" ? t("app.selectedInYourBrowser") : ""}</div> : null}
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
        {open ? <span className="fo-sr-only">{t("app.sourcesEvidenceClaims", { assetsCount: assets.length, evidenceCount: evidence.length, claimsCount: claims.length })}</span> : <span className="fo-muted">{t("app.projects2", { listCount: list.length })}</span>}
        {open && provenance ? <RecordingControl api={provenance} projectId={open.id} /> : null}
        {record ? <>
          <span data-testid="record" className="fo-status-icon" data-broken={record.broken_at != null || undefined}
            data-tip={record.broken_at == null ? t("app.recordIntactEvents", { events: record.events }) : t("app.recordAlteredAtEvent", { broken_at: record.broken_at })} tabIndex={0}>
            {record.broken_at == null ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}
            <span className="fo-sr-only">{record.broken_at == null ? t("app.recordIntactEvents", { events: record.events }) : t("app.recordAlteredAtEvent", { broken_at: record.broken_at })}</span>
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
  if (a.retention === "missing") return t("app.storedCopyMissing");
  switch (a.extraction) {
    case "extracted": return t("app.passages", { count: a.segments });
    case "failed": return t("app.savedTextNotRead");
    case "unsupported": return t("app.savedNoReaderYet");
    default: return t("app.reading");
  }
}

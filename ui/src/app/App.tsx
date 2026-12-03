// Folio's workspace: projects on the left, the source you are reading in the middle, the evidence
// you have taken from your sources on the right. Everything shown comes from the core; in a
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
import { mapEditFrom } from "./maps/linkEdit.ts";
import type { LearningApi } from "../data/learning.ts";
import { ConceptDialog } from "./learning/ConceptDialog.tsx";
import { ConceptLayer } from "./learning/ConceptLayer.tsx";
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
  type LucideIcon, Stamp, Languages,
} from "lucide-react";
import { Announcer, Badge, EmptyState, IconButton, PanelHeader, announce, useRovingFocus } from "../components/guide.tsx";
import { CommandPalette, ShortcutSheet, useGlobalShortcuts } from "./CommandPalette.tsx";
import { AccessibilitySettings } from "./AccessibilitySettings.tsx";
import { LANGUAGE_SELECT_ID } from "./LanguageSettings.tsx";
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
import type { SearchApi } from "../data/search.ts";
import { SearchPanel } from "./search/SearchPanel.tsx";
import { LibrarySearch } from "./search/LibrarySearch.tsx";
import type { FindHit } from "../contracts/FindHit";
import { t, useT } from "../i18n/index.ts";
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
  const [rightTab, setRightTab] = useState<"evidence" | "assistant" | "reference">("evidence");
  useEffect(() => onLookup(() => setRightTab("reference")), []);
  const [list, setList] = useState<ProjectSummary[]>([]);
  const [openId, setOpenId] = useState<string | null>(null);
  const [assets, setAssets] = useState<AssetSummary[]>([]);
  const [reading, setReading] = useState<AssetText | null>(null);
  const [evidence, setEvidence] = useState<EvidenceView[]>([]);
  const [claims, setClaims] = useState<ClaimView[]>([]);
  const [record, setRecord] = useState<{ events: number; broken_at: number | null } | null>(null);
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
  const [findOpen, setFindOpen] = useState(false);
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
  const importFiles = open && sources?.importDialog ? () => void sources.importDialog!().catch(fail) : undefined;
  const focusNewProject = () => setTimeout(() => document.getElementById("fo-new-name")?.focus(), 0);
  const readFirstSource = () => {
    goCenter("source");
    setTimeout(() => { const el = sourceList.current?.querySelector<HTMLElement>(".fo-nav"); el?.focus(); }, 0);
  };
  const focusClaim = () => {
    setRightTab("evidence"); setCollapsed("right", false);
    setTimeout(() => document.getElementById("fo-claim-text")?.focus(), 0);
  };
  const needProject = open ? undefined : t("app.openAProjectFirst");
  useAskOpensAssistant(() => { setRightTab("assistant"); setCollapsed("right", false); });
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
  const commands: Command[] = [
    { id: "palette", group: t("app.help"), label: t("app.commandPalette"), shortcut: "Mod+K / Mod+Shift+K", global: true, icon: CommandIcon, keywords: t("app.actionsSearch"), run: () => setPaletteOpen(true) },
    { id: "keys", group: t("app.help"), label: t("app.keyboardShortcuts"), shortcut: "Mod+/", global: true, icon: Keyboard, keywords: t("app.keysHelp"), run: () => setKeysOpen(true) },
    { id: "tour", group: t("app.help"), label: t("app.takeTheTour"), icon: Sparkles, keywords: t("app.helpGuideIntroduction"), run: startTour },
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
    { id: "next-steps", group: t("app.goTo"), label: t("app.nextSteps"), icon: ListChecks, keywords: t("app.checklistProgress"), unavailable: needProject,
      run: () => { setCollapsed("left", false); setTimeout(() => document.querySelector<HTMLElement>("[data-tour='next-steps'] .fo-next-all > summary")?.focus(), 0); } },
    { id: "insights", group: t("app.goTo"), label: t("app.projectInsights"), icon: ChartColumn, keywords: t("app.aiStatementRecordTimeline"),
      unavailable: needProject ?? (provenance ? undefined : t("app.notAvailableHere")), run: () => showView("insights") },
    { id: "maps", group: t("app.goTo"), label: t("app.maps"), icon: Network, keywords: t("app.evidenceArgumentSourceTimeline"),
      unavailable: needProject ?? (maps ? undefined : t("app.notAvailableHere")), run: () => showView("maps") },
    { id: "cite", group: t("app.goTo"), label: t("app.citationCheck"), icon: BookOpenCheck, keywords: t("app.referencesApaMlaVerify"),
      unavailable: needProject ?? (citations ? undefined : t("app.notAvailableHere")), run: () => showView("cite") },
    { id: "originality", group: t("app.goTo"), label: t("app.originalityCheck"), icon: ScanSearch, keywords: t("app.plagiarismSimilarityMatches"),
      unavailable: needProject ?? (originality ? undefined : t("app.notAvailableHere")), run: () => showView("originality") },
    { id: "writing", group: t("app.view"), label: t("app.writingModeHideTheSide"), shortcut: "Mod+Shift+F", global: true, icon: Maximize2, keywords: t("app.focusDistractionFree"),
      unavailable: needProject, run: () => setWriting(!layoutSnapshot().writing) },
    { id: "left", group: t("app.view"), label: t("app.hideOrShowTheProject"), icon: PanelLeft, run: () => setCollapsed("left", !layoutSnapshot().left.collapsed) },
    { id: "right", group: t("app.view"), label: t("app.hideOrShowTheSide"), icon: PanelRight, unavailable: needProject, run: () => setCollapsed("right", !layoutSnapshot().right.collapsed) },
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
  commands.push(...checkpointCommands({ integrity, needProject, open: () => setCheckpointOpen(true) }));
  commands.push(...groupCommands({ people, needProject, openGroup: (m) => setGroup(m === "key" ? "key" : m ? "passing" : "open"), onProblem: setProblem }));
  commands.push(...learningCommands({ learning, needProject, showInsights: () => showView("insights"), showMaps: (tab) => { setMapsTab(tab); showView("maps"); } }));
  useGlobalShortcuts(commands);
  const overlays = (
    <>
      <Announcer />
      <CommandPalette commands={commands} open={paletteOpen} onClose={() => setPaletteOpen(false)} />
      {search && open ? <SearchPanel api={search} open={findOpen} onClose={() => setFindOpen(false)} onOpen={openHit} assets={assets} /> : null}
      <ShortcutSheet commands={commands} open={keysOpen} onClose={() => setKeysOpen(false)} onTour={startTour} />
      <AccessibilitySettings open={a11yOpen} onClose={() => setA11yOpen(false)} />
      <Tour />
    </>
  );
  const topTools = { onPalette: () => setPaletteOpen(true), onKeys: () => setKeysOpen(true), onA11y: () => setA11yOpen(true) };

  const sourceFacts = useSourceFacts(research, provenance, citations, openId, record?.events ?? 0, assets.length >= FILTER_FROM, evidence);
  const shownAssets = sourceFacts ? filterSources(assets, sourceFacts, sq) : assets;
  if (unavailable || !projects) {
    return (
      <div className="shell fo-app">
        <SkipLinks hasLeft={false} hasRight={false} />
        <TopBar project={null} {...topTools} />
        <main className="fo-empty fo-center" id="fo-main"><p>{t("app.nothingHereIsInventedSo", { why: unavailable ?? t("app.theFolioCoreIsNot") })}</p></main>
        {overlays}
      </div>
    );
  }

  return (
    <div className="shell fo-app">
      <SkipLinks hasRight={!!open} />
      <FollowPageWhenStacked />
      <TopBar project={open} capture={capture} packages={packages} onImport={importFiles} {...topTools} />
      {problem ? <div className="fo-banner" role="alert"><OctagonAlert size={16} aria-hidden="true" /><span>{problem}</span> <button className="fo-link" onClick={() => setProblem(null)}>{t("app.dismiss")}</button></div> : null}
      {notice ? <div className="fo-banner fo-banner--ok" role="status"><CircleCheck size={16} aria-hidden="true" /><span>{notice}</span> <button className="fo-link" onClick={() => setNotice(null)}>{t("app.dismiss")}</button></div> : null}
      {comparing && vision && research?.confirmOcr && openId ? <OcrCompare e={comparing} onClose={() => setComparing(null)}
        picture={() => { const a = assets.find((x) => x.id === comparing.asset_id); return a?.media_type.startsWith("image/") ? vision.image(a.id) : vision.pageImage(comparing.asset_id ?? "", comparing.locator?.page ?? 1); }}
        {...(vision.ocrCrop ? { crop: () => vision.ocrCrop!(comparing.id) } : {})}
        onAnswer={async (m) => { await research.confirmOcr!(openId, comparing, m); await loadProject(); }} /> : null}
      {people ? <ReceiveHandoff api={people} onChanged={() => void loadProjects()} onNotice={setNotice} onProblem={setProblem} /> : null}
      {integrity && checkpointOpen && open ? <CheckpointDialog api={integrity} projectId={open.id} readOnly={review} onClose={() => setCheckpointOpen(false)} /> : null}
      {review && open ? <ReviewBanner research={research} integrity={integrity} onShowCheckpoints={() => setCheckpointOpen(true)} onOpenNormally={() => void openProject(open.id)} onClose={() => void close()} /> : null}
      <div className="fo-body">
        <nav className="fo-left" id="fo-left" aria-label={t("app.project")}>
          {open ? (
            <>
              <div className="fo-project-head">
                <div className="fo-project-title" title={open.name}>{open.name}</div>
                <ul className="fo-project-tools" aria-label={t("app.projectTools")}>
                  <li><button className="fo-tool" onClick={() => void close()}><ArrowLeft size={14} aria-hidden="true" />{t("app.allProjects")}</button></li>
                  {provenance ? <li><button className="fo-tool" aria-pressed={insights} onClick={() => toggleView("insights")}><ChartColumn size={14} aria-hidden="true" />{t("app.projectInsights")}</button></li> : null}
                  {maps ? <li><button className="fo-tool" aria-pressed={mapsView} onClick={() => toggleView("maps")}><Network size={14} aria-hidden="true" />{t("app.maps")}</button></li> : null}
                  {citations ? <li><button className="fo-tool" aria-pressed={citeView} onClick={() => toggleView("cite")}><BookOpenCheck size={14} aria-hidden="true" />{t("app.citationCheck")}</button></li> : null}
                  {originality ? <li><button className="fo-tool" aria-pressed={origView} onClick={() => toggleView("originality")}><ScanSearch size={14} aria-hidden="true" />{t("app.originality")}</button></li> : null}
                  {documents ? <li><button className="fo-tool" onClick={() => setDetailsOpen(true)}><ClipboardList size={14} aria-hidden="true" />{t("app.projectDetails2")}</button></li> : null}
                  {people ? <li><button className="fo-tool" onClick={() => setGroup("open")}><Users size={14} aria-hidden="true" />{t("app.group")}</button></li> : null}
                  {integrity && !review ? <li><button className="fo-tool" onClick={() => setCheckpointOpen(true)}><Stamp size={14} aria-hidden="true" />{t("app.checkpoint")}</button></li> : null}
                </ul>
                {people && group !== "closed" ? <GroupDialog api={people} projectId={open.id} isOpen onClose={() => setGroup("closed")} startPassing={group === "passing"} startOnKey={group === "key"}
                  onNotice={(text) => { setNotice(text); void loadProjects(); }} onProblem={setProblem} /> : null}
                {documents && detailsOpen ? <ProjectDetailsDialog api={documents} projectId={open.id} onClose={() => setDetailsOpen(false)} /> : null}
              </div>
              <NextSteps projectId={open.id} sources={assets.length} evidence={evidence.filter((e) => e.state === "accepted").length}
                claims={claims.filter((c) => !c.withdrawn).length} pulse={record?.events ?? 0}
                documents={documents} citations={citations} originality={originality} provenance={provenance} onImport={importFiles}
                onReadSource={readFirstSource} onClaim={focusClaim} onPaper={() => goCenter("paper")}
                onCitations={citations ? () => showView("cite") : undefined} onOriginality={originality ? () => showView("originality") : undefined} />
              <PanelHeader icon={FileText} title={t("app.sources")} help={<Why concept="sources" />}>
                {importFiles && assets.length > 0 ? <IconButton icon={FileUp} label={t("app.importFiles2")} shortcut={keyLabel("Mod+O")} onClick={importFiles} /> : null}
              </PanelHeader>
              {sources ? <ImportProblems api={sources} projectId={open.id} /> : null}
              {assets.length === 0 ? (
                <EmptyState icon={FileUp} title={t("app.noSourcesYet")} action={importFiles ? { label: t("app.importFiles2"), onClick: importFiles, icon: FileUp } : undefined}>
                  <p>{t("app.bringInTheFilesYou")}</p>
                  <ImportTypes api={sources} />
                </EmptyState>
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
            </>
          ) : (
            <>
              <PanelHeader icon={FolderOpen} title={t("app.projects")} />
              {list.filter((p) => p.status === "active").length === 0 ? (
                <EmptyState icon={FolderPlus} title={t("app.noProjectsYet")}>
                  <p>{t("app.aProjectIsOnePaper")}</p>
                </EmptyState>
              ) : null}
              <ul className="fo-list" ref={projectList} onKeyDown={projectKeys} aria-label={t("app.projects")}>
                {list.filter((p) => p.status === "active").map((p) => (
                  <li key={p.id} className="fo-project-item"><button className="fo-nav" onClick={() => void openProject(p.id)} title={p.name}><span className="fo-nav-name">{p.name}</span></button>
                    {projects.review ? <MoreMenu label={t("app.reviewOptions")} items={[{ label: t("app.openForReviewReadOnly"), onSelect: () => void reviewProject(p.id) }]} /> : null}</li>
                ))}
              </ul>
              <form className="fo-new" onSubmit={(e) => { e.preventDefault(); void create(); }}>
                <label htmlFor="fo-new-name" className="fo-label">{t("app.newProject2")}</label>
                <input id="fo-new-name" value={newName} onChange={(e) => setNewName(e.target.value)} placeholder={t("app.titleOfYourPaper")} maxLength={200} />
                <button type="submit" className="fo-primary" disabled={!newName.trim()} aria-describedby={newName.trim() ? undefined : "fo-new-why"}><FolderPlus size={14} aria-hidden="true" />{t("app.create")}</button>
                {newName.trim() ? null : <span id="fo-new-why" className="fo-muted">{t("app.typeATitleToCreate")}</span>}
              </form>
              {search ? <LibrarySearch api={search} projects={list} onOpenProject={(id) => void openProject(id)} /> : null}
              {packages ? <ProjectActions projects={list} api={packages} onChanged={() => void loadProjects()} onProblem={setProblem} onNotice={setNotice} /> : null}
              {people ? <ReceiveButton api={people} onProblem={setProblem} /> : null}
            </>
          )}
          {capture ? <CaptureControl api={capture} /> : null}
        </nav>
        <PanelHandle side="left" />

        <main className="fo-center" id="fo-main">
          {open && documents && !(insights && provenance) && !(citeView && citations) && !(mapsView && maps) && !(origView && originality) ? (
            <div className="fo-center-tabs" role="tablist" aria-label={t("app.workspace")} onKeyDown={tabKeys}>
              <button role="tab" aria-selected={centerTab === "paper"} tabIndex={centerTab === "paper" ? 0 : -1} onClick={() => setCenterTab("paper")}><PenLine size={14} aria-hidden="true" />{t("app.paper")}</button>
              <button role="tab" aria-selected={centerTab === "source"} tabIndex={centerTab === "source" ? 0 : -1} onClick={() => setCenterTab("source")}><FileText size={14} aria-hidden="true" />{t("app.source")}</button>
            </div>
          ) : null}
          {open && learning ? <ConceptDialog api={learning} projectId={open.id} onSaved={(id) => openLearning(id)} /> : null}
          {open && learning ? <ConceptLayer api={learning} projectId={open.id} onOpenInsights={() => showView("insights")} /> : null}
          {open && mapsView && maps ? <Maps api={maps} projectId={open.id} onClose={() => { setMapsView(false); setMapsTab(undefined); }} initialTab={mapsTab}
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
            : open && citeView && citations ? <CitationCheck api={citations} projectId={open.id} projectName={open.name} onClose={() => setCiteView(false)} />
            : open && insights && provenance ? <Insights api={provenance} projectId={open.id} onClose={() => setInsights(false)} writing={writing}
              learning={learning} research={research}
              onOpenSection={(segment) => { setInsights(false); setCenterTab("paper"); scrollToSegment(segment); }}
              onOpenClaim={(id) => { setRightTab("evidence"); setCollapsed("right", false); scrollToSegment(null, `fo-claim-${id}`); }}
              onOpenPassage={(assetId, at) => { const a = assets.find((x) => x.id === assetId); if (a) { setInsights(false); void read(a).then(() => scrollToPassage(at)); } }} />
            : !open ? <div className="fo-empty">
                <Welcome hasProjects={list.some((p) => p.status === "active")} onStart={() => { const first = projectList.current?.querySelector<HTMLElement>(".fo-nav"); if (first) first.focus(); else focusNewProject(); }} />
                {guide.welcomeDismissed ? <EmptyState icon={FolderOpen} title={t("app.openAProjectOrStart")} action={{ label: t("app.newProject2"), onClick: focusNewProject, icon: FolderPlus }}>
                  <p>{t("app.eachProjectKeepsItsOwn")}</p>
                </EmptyState> : null}
              </div>
            : documents && centerTab === "paper" ? <Paper readOnly={review} api={documents} projectId={open.id} evidence={evidence} claims={claims} onProblem={fail} writing={writing}
                references={citations ? (s) => citations.references(s === "chicago17" ? "chicago17_author_date" : s, true) : undefined} />
            : !reading ? <div className="fo-empty">
                <EmptyState icon={BookOpenText} title={assets.length ? t("app.chooseASourceToRead") : t("app.noSourcesToReadYet")}
                  action={assets.length ? { label: t("app.goToTheSources"), onClick: readFirstSource, icon: FileText } : importFiles ? { label: t("app.importFiles2"), onClick: importFiles, icon: FileUp } : undefined}>
                  <p>{t("app.selectAPassageToSave")}</p>
                </EmptyState>
              </div>
            : <>
              {research && sourceDetails === reading.asset.id ? <SourceDetails api={research} projectId={open.id} asset={reading.asset} style={projectStyle}
                onClose={() => setSourceDetails(null)} onProblem={fail} /> : null}
              {vision && open && isVisual(reading.asset.media_type) ? <GlassScreen api={vision} projectId={open.id} asset={reading.asset} onNotice={setNotice} /> : null}
              {sources ? <SourceViewer projectId={open.id} reading={reading} assets={assets} sources={sources} research={research}
                provenance={provenance} annotations={annotations} vision={vision} onNotice={setNotice} onProblem={fail} onSaved={() => void loadProject()} /> : null}
            </>}
        </main>

        {open ? <PanelHandle side="right" /> : null}
        {open ? (
          <aside className="fo-right" id="fo-right" aria-label={rightTab === "assistant" ? t("app.assistantPanel") : rightTab === "reference" ? t("app.reference") : t("app.evidence")}>
            {assistant || referenceApi() ? (
              <div role="tablist" aria-label={t("app.rightPanel")} className="fo-right-tabs" onKeyDown={tabKeys}>
                <button role="tab" aria-selected={rightTab === "evidence"} tabIndex={rightTab === "evidence" ? 0 : -1} onClick={() => setRightTab("evidence")}><Highlighter size={14} aria-hidden="true" />{t("app.evidence")}</button>
                {assistant ? <button role="tab" aria-selected={rightTab === "assistant"} tabIndex={rightTab === "assistant" ? 0 : -1} onClick={() => setRightTab("assistant")}><Bot size={14} aria-hidden="true" />{t("app.assistant")}</button> : null}
                {referenceApi() ? <button role="tab" aria-selected={rightTab === "reference"} tabIndex={rightTab === "reference" ? 0 : -1} onClick={() => setRightTab("reference")}><BookA size={14} aria-hidden="true" />{t("app.reference")}</button> : null}
              </div>
            ) : null}
            {rightTab === "reference" && referenceApi() ? <ReferencePanel api={referenceApi()!} projectId={openId} />
            : assistant && rightTab === "assistant" && openId ? (
              <AssistantPanel api={assistant} projectId={openId} assets={assets} onOpenSource={(id) => { const a = assets.find((x) => x.id === id); if (a) void read(a); }} />
            ) : <>
            <PanelHeader icon={Highlighter} title={t("app.evidence")} help={<Why concept="evidence" />} />
            {evidence.length === 0 ? (
              <EmptyState icon={Highlighter} title={t("app.noEvidenceSavedYet")}
                action={assets.length ? { label: t("app.readASource"), onClick: readFirstSource, icon: BookOpenText } : importFiles ? { label: t("app.importFiles2"), onClick: importFiles, icon: FileUp } : undefined}>
                <p>{assets.length ? t("app.openASourceAndSelect") : t("app.addASourceFirstThen")}</p>
              </EmptyState>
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
                  {e.ocr === "unconfirmed" && vision && research?.confirmOcr && !review ? <button className="fo-link" onClick={() => setComparing(e)}>{t("app.compareWithThePicture")}</button> : null}
                  {e.kind !== "observation" ? <div className="fo-muted">{placeOf(e)}{e.author.type === "assistant" ? t("app.proposedByTheAssistant") : e.author.type === "capture" ? t("app.selectedInYourBrowser") : ""}</div> : null}
                </li>
              ))}
            </ul>
            <ClaimsPanel claims={claims} evidence={evidence} api={research} projectId={openId} onProblem={fail} onChanged={() => void loadProject()} onCreate={async (text, kind, ev) => {
              if (!research || !openId) return false;
              try { await research.createClaim(openId, text, kind, ev); await loadProject(); return true; } catch (e) { fail(e); return false; }
            }} />
            </>}
          </aside>
        ) : null}
      </div>
      <footer className="fo-status">
        <span>{open ? t("app.sourcesEvidenceClaims", { assetsCount: assets.length, evidenceCount: evidence.length, claimsCount: claims.length }) : t("app.projects2", { listCount: list.length })}</span>
        <span className="fo-grow" />
        {record ? <>
          <span data-testid="record">{record.broken_at == null ? <ShieldCheck size={13} aria-hidden="true" /> : <ShieldAlert size={13} aria-hidden="true" />}{record.broken_at == null ? t("app.recordIntactEvents", { events: record.events }) : t("app.recordAlteredAtEvent", { broken_at: record.broken_at })}</span>
          <Why concept="record" label={t("app.whatIsThis")} />
        </> : null}
        {open && provenance ? <RecordingControl api={provenance} projectId={open.id} /> : null}
        <span><HardDrive size={13} aria-hidden="true" />{t("app.savedOnThisComputer")}</span>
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

function TopBar({ project, onImport, capture, packages, onPalette, onKeys, onA11y }: {
  project: ProjectSummary | null; onImport?: (() => void) | undefined; capture?: CaptureApi | null | undefined; packages?: PackagesApi | null | undefined;
  onPalette: () => void; onKeys: () => void; onA11y: () => void;
}) {
  const t = useT();
  return (
    <header className="fo-top">
      <h1 className="fo-wordmark">{t("app.folio")}</h1>
      <span className="fo-muted fo-tagline">{t("app.researchReasonRecord")}</span>
      <span className="fo-grow" />
      {project ? <span className="fo-muted fo-top-project" title={project.name}>{project.name}</span> : null}
      {onImport ? <button className="fo-primary" onClick={onImport} title={t("app.importFiles3", { keyLabelModO: keyLabel("Mod+O") })}><FileUp size={14} aria-hidden="true" />{t("app.importFiles2")}</button> : null}
      {project ? <WritingModeToggle /> : null}
      <span className="fo-top-actions">
        <span data-tour="palette"><IconButton icon={CommandIcon} label={t("app.actions")} showLabel shortcut={keyLabel("Mod+K")} onClick={onPalette} /></span>
        <IconButton icon={Keyboard} label={t("app.keyboardShortcuts")} shortcut={keyLabel("Mod+/")} onClick={onKeys} />
        <span data-tour="a11y"><IconButton icon={Accessibility} label={t("app.accessibilitySettings2")} shortcut={keyLabel("Mod+,")} onClick={onA11y} /></span>
      </span>
      <AppearanceMenu />
      <OfflineIndicator api={packages} />
      {capture ? <CaptureBadge api={capture} /> : null}
    </header>
  );
}

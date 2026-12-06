// The paper: a page-like rich-text editor over the core's document contract, with tabs for the
// project's papers, autosave that says truthfully whether the core has the latest words, and
// each passage's history (when, what it said, where the words came from).
import { LivePages, pagePosition, pagesState, sectionColumns, useLivePages } from "./pagination.ts";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { EditorContent, useEditor, useEditorState, type Editor, type JSONContent } from "@tiptap/react";
import { NodeSelection } from "@tiptap/pm/state";
import StarterKit from "@tiptap/starter-kit";
import { TableKit } from "@tiptap/extension-table";
import { Placeholder } from "@tiptap/extensions";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import type { ClaimView } from "../../contracts/ClaimView";
import type { DocumentSummary } from "../../contracts/DocumentSummary";
import type { DocumentVersionSummary } from "../../contracts/DocumentVersionSummary";
import type { DocumentView } from "../../contracts/DocumentView";
import type { EvidenceView } from "../../contracts/EvidenceView";
import type { SegmentChange } from "../../contracts/SegmentChange";
import type { SegmentHistory } from "../../contracts/SegmentHistory";
import type { SourceView } from "../../contracts/SourceView";
import type { DocumentsApi } from "../../data/documents.ts";
import { newId } from "../../data/ids.ts";
import { placeOf } from "../../data/research.ts";
import { failureText } from "../../data/transport.ts";
import { Autosaver, saveLabel, type SaveState } from "./autosave.ts";
import { DraftJournal } from "./journal.ts";
import { fieldsFromDetection } from "./citeFile.ts";
import type { AssetSummary } from "../../contracts/AssetSummary";
import { DraftRecovery } from "./DraftRecovery.tsx";
import type { DraftOffer } from "../../contracts/DraftOffer";
import {
  Citation, FindHighlight, Footnote, ORIGIN_META, OriginTracker, PageBreak, SegmentIds,
  findKey, findMatches, forgetOrigins, pendingOrigins, refreshCitations, type CitationAttrs, type CitationStorage,
} from "./extensions.ts";
import { insertSuggestion, setPaperTarget, type PaperTarget } from "./paperTarget.ts";
import { Caption, CommentMarks, FigureImage, rangeOf, refreshImages, selectedRange, type ImageStorage, type Selected } from "./review.ts";
import { CommentsPanel } from "./CommentsPanel.tsx";
import { MarginComments } from "../comments/MarginComments.tsx";
import { HighlightBar } from "../feedback/HighlightBar.tsx";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import { SpotCheck, citationFrom, type CitationClick, type SpotCheckSource } from "../feedback/SpotCheck.tsx";
import type { Meaning } from "../../data/feedback.ts";
import { CommentComposer } from "../comments/CommentCard.tsx";
import { setActiveComment, useCommentPrefs, useMarginRoom } from "../comments/prefs.ts";
import type { CommentKind } from "../../data/review.ts";
import { ComparePanel } from "./ComparePanel.tsx";
import { FigurePicker } from "./FigurePicker.tsx";
import { TextBox } from "./insertObjects.ts";
import { CaptionDialog } from "./CaptionDialog.tsx";
import { CropDialog } from "./PictureDialogs.tsx";
import { AltTextDialog, CreditDialog } from "./FigureDialogs.tsx";
import { ChartDataHost } from "./ChartDataDialog.tsx";
import { selectedPicture } from "./insertObjects.ts";
import { TitlePageDialog } from "./TitlePageDialog.tsx";
import { OldFiguresBanner } from "./OldFigures.tsx";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import { LayoutBar, type View } from "./LayoutBar.tsx";
import { MoreMenu } from "../MoreMenu.tsx";
import {
  Asterisk, BookA, Columns3, FileText, GitCompare, History, ImagePlus, Layers, MessageSquarePlus, MessagesSquare, Quote, Redo2, Rows3,
  PenLine, Plus, Search, SpellCheck, Trash2, Undo2,
} from "lucide-react";
import { EmptyState } from "../../components/guide.tsx";
import { useToolbarFit } from "./toolbarFit.ts";
/** Toolbar icons: 16 px, hidden from screen readers (each button has its name). */
const TI = { size: 16, "aria-hidden": true, focusable: false } as const;
import { Button, Dialog } from "../../components/index.tsx";
import { layoutExtensions, refreshLayout, type LayoutStorage } from "./layoutExtensions.ts";
import { pageSize, resolvePage, stylesCss } from "./layout.ts";
import type { ReferenceEntry } from "../../contracts/ReferenceEntry";
import type { WritingApi } from "../../data/writing.ts";
import { refsExtensions, useRefsLayout } from "../refs/paperRefs.ts";
import { WritingMarks } from "../writing/writingText.ts";
import { WritingPanel, useWritingCheck } from "../writing/WritingPanel.tsx";
import "./paper.css";
import "./layout.css";
import { mathCodeExtensions, mathStorage } from "./mathcode.ts";
import { ConceptTerms } from "./conceptTerms.ts";
import { ConceptTip, ConceptTools } from "./ConceptTools.tsx";
import { MathCodeTools } from "./MathCodeViews.tsx";
import "./mathcode.css";
import "./review.css";
import "./insert.css";
import { groupworkApi } from "../../data/groupwork.ts";
import { StoryFactsFor } from "../groupwork/PassageStory.tsx";
import { referenceApi, setCurrentPaper } from "../../data/reference.ts";
import { SynonymsPanel } from "../reference/Synonyms.tsx";
import { createPortal } from "react-dom";
import { PAPER_STATUS_SLOT, onNewPaper, publishPaper, publishPapers, useRibbonHosted, withdrawPaper, type PaperDialog } from "../chrome/paperBridge.ts";
import { PanelFrame } from "../chrome/PanelFrame.tsx";
import { FontDialog } from "../chrome/FontDialog.tsx";
import { isPinned, setPinned, usePins } from "../chrome/panels.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";

type Panel = "history" | "versions" | "comments" | "compare" | "writing" | "synonyms";
const RS_PANEL = (): string => t("ribbon.paper.thisPanel");
// Papers open with no side panel, so the page has the room. The panel chosen survives the editor
// reloading (after restoring a passage); another paper starts without it unless it is pinned.
let lastPanel: Panel | null = null;
const PANEL_TITLE = (p: Panel): string => ({
  history: t("paper.passageHistory"), versions: t("paper.versions"), comments: t("paper.comments"), compare: t("paper.compareVersions"),
  writing: t("ribbon.paper.writingCheck"), synonyms: t("paper.synonyms"),
} satisfies Record<Panel, string>)[p];

export interface PaperProps {
  api: DocumentsApi;
  projectId: string;
  evidence: EvidenceView[];
  claims: ClaimView[];
  onProblem: (e: unknown) => void;
  /** The paper's reference list as the citation engine formats it (for the word count). */
  references?: ((style: DocumentSettings["style"]) => Promise<ReferenceEntry[]>) | undefined;
  /** Folio's writing check (desktop); absent in the browser preview. */
  writing?: WritingApi | null | undefined;
  /** Review mode (ADR-0053): the paper is shown, never changed. */
  readOnly?: boolean | undefined;
  /** In review mode (ADR-0070): the instructor's feedback in the margin, and the citation spot-check. */
  review?: PaperReview | undefined;
}

/** What review mode adds to the read-only paper (ADR-0070). */
export interface PaperReview {
  /** The instructor gives feedback: comments and highlights with meanings, kept in their own store. */
  feedback?: { meanings: Meaning[]; highlight: (documentId: string, sel: Selected, meaning: string) => Promise<void> } | undefined;
  /** Clicking a citation shows the passage or picture it rests on and its six steps. */
  spotCheck?: SpotCheckSource | undefined;
}

let lastView: View = { print: true, zoom: 1, ruler: true };

/** Arrow keys, Home and End move between the paper tabs and open them (the tab pattern). */
export function paperTabKeys(e: React.KeyboardEvent<HTMLElement>) {
  if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) return;
  const tabs = [...e.currentTarget.querySelectorAll<HTMLButtonElement>("[role=tab]")];
  if (!tabs.length) return;
  const at = tabs.findIndex((tx) => tx === document.activeElement);
  e.preventDefault();
  const next = e.key === "Home" ? 0 : e.key === "End" ? tabs.length - 1 : (Math.max(at, 0) + (e.key === "ArrowRight" ? 1 : -1) + tabs.length) % tabs.length;
  tabs[next]!.focus();
  tabs[next]!.click();
}

/** Editor extensions: the core's contract and nothing else (code blocks and equations are Folio's own, ADR-0049). */
export function paperExtensions() {
  return [
    StarterKit.configure({
      code: false, codeBlock: false, trailingNode: false,
      heading: { levels: [1, 2, 3, 4, 5, 6] },
      link: { openOnClick: false, autolink: false, linkOnPaste: false, HTMLAttributes: { target: null, rel: null, class: null } },
    }),
    TableKit.configure({ table: { resizable: false } }),
    Placeholder.configure({ placeholder: t("paper.startWriting") }),
    SegmentIds, OriginTracker, Citation, Footnote, PageBreak, FindHighlight,
    FigureImage, Caption, TextBox, CommentMarks, WritingMarks, ConceptTerms,
    ...layoutExtensions(),
    ...mathCodeExtensions(),
    LivePages,
    // Endnotes, index entries and hyphenation (ADR-0072).
    ...refsExtensions(),
  ];
}

export function Paper({ api, projectId, evidence, claims, onProblem, references, writing, readOnly, review }: PaperProps) {
  const t = useT();
  const [docs, setDocs] = useState<DocumentSummary[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [view, setView] = useState<DocumentView | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [loaded, setLoaded] = useState(false);
  // A paper the student has just started takes the focus, so typing goes into it.
  const [fresh, setFresh] = useState<string | null>(null);
  const [archived, setArchived] = useState<DocumentSummary[]>([]);
  const [confirmArchive, setConfirmArchive] = useState<DocumentSummary | null>(null);
  const [undo, setUndo] = useState<DocumentSummary | null>(null);
  const flushRef = useRef<() => Promise<void>>(async () => {});
  // A paper opened afresh shows no side panel unless the student pinned one.
  const seen = useRef<string | null | undefined>(undefined);
  if (seen.current !== activeId) { if (seen.current !== undefined && !isPinned("paper")) lastPanel = null; seen.current = activeId; }

  const load = useCallback(async () => {
    try {
      const listed = await api.list();
      const all = listed.filter((d) => d.status === "active");
      setArchived(listed.filter((d) => d.status === "archived"));
      setDocs(all);
      setActiveId((cur) => (cur && all.some((d) => d.id === cur) ? cur : all[0]?.id ?? null));
      setLoaded(true);
    } catch (e) { onProblem(e); }
  }, [api, onProblem]);
  useEffect(() => { void load(); }, [load, projectId]);
  useEffect(() => { if (!isPinned("paper")) lastPanel = null; }, [projectId]);
  // File › New › New paper (ADR-0062).
  const createRef = useRef<() => void>(() => {});
  useEffect(() => { onNewPaper(readOnly ? null : () => createRef.current()); return () => onNewPaper(null); }, [readOnly]);

  useEffect(() => {
    if (!activeId) { setView(null); return; }
    let live = true;
    api.get(activeId).then((v) => { if (live) setView(v); }, onProblem);
    return () => { live = false; };
  }, [api, activeId, onProblem]);

  const switchTo = async (id: string) => {
    if (id === activeId) return;
    await flushRef.current();
    setView(null);
    setActiveId(id);
  };
  const create = async () => {
    try {
      await flushRef.current();
      const v = await api.create(projectId, docs.length ? t("paper.untitledPaperN", { n: docs.length + 1 }) : t("paper.paper"));
      setFresh(v.summary.id);
      setDocs((d) => [...d, v.summary]);
      setView(v);
      setActiveId(v.summary.id);
    } catch (e) { onProblem(e); }
  };
  createRef.current = () => void create();
  const saved = useCallback((s: DocumentSummary) => {
    setDocs((d) => d.map((x) => (x.id === s.id ? s : x)));
  }, []);
  const rename = async (d: DocumentSummary, name: string) => {
    setRenaming(null);
    if (!name.trim() || name.trim() === d.name) return;
    try {
      await flushRef.current();
      const current = docs.find((x) => x.id === d.id) ?? d;
      const v = await api.rename(projectId, current, name.trim());
      saved(v.summary);
      if (view?.summary.id === d.id) setView(v);
    } catch (e) { onProblem(e); }
  };
  const archive = async (d: DocumentSummary) => {
    try {
      await flushRef.current();
      const v = await api.archive(projectId, docs.find((x) => x.id === d.id) ?? d);
      setView(null);
      setActiveId(null);
      setUndo(v.summary);
      await load();
    } catch (e) { onProblem(e); }
  };
  /** Archiving is never a deletion: an archived paper comes back with all its history. */
  const bringBack = async (d: DocumentSummary) => {
    if (!api.unarchive) return;
    try {
      const v = await api.unarchive(projectId, d);
      setUndo(null);
      await load();
      setActiveId(v.summary.id);
    } catch (e) { onProblem(e); }
  };

  // With the ribbon (ADR-0065): renaming is in the title row, new and archived papers in File;
  // the paper tabs show only when there is more than one paper.
  const hosted = useRibbonHosted();
  const hostedRef = useRef(hosted);
  hostedRef.current = hosted;
  const renameRef = useRef(rename);
  renameRef.current = rename;
  const switchRef = useRef(switchTo);
  switchRef.current = switchTo;
  const bringBackRef = useRef(bringBack);
  bringBackRef.current = bringBack;
  useEffect(() => {
    if (!hosted) return;
    const cur = docs.find((d) => d.id === activeId) ?? null;
    publishPapers({
      count: docs.length, readOnly: !!readOnly,
      rename: (name) => { if (cur) void renameRef.current(cur, name); },
      archive: () => { if (cur) setConfirmArchive(cur); },
      archived: api.unarchive ? archived.map((d) => ({ name: d.name, bringBack: () => void bringBackRef.current(d) })) : [],
      list: docs.map((d) => ({ id: d.id, name: d.name, active: d.id === activeId })),
      switchTo: (id) => void switchRef.current(id),
      create: readOnly ? null : () => createRef.current(),
    });
  }, [hosted, docs, activeId, archived, readOnly, api.unarchive]);
  useEffect(() => () => publishPapers(null), []);
  if (!loaded) return <div className="fo-empty"><p>{t("paper.openingYourPapers")}</p></div>;
  return (
    <div className="fo-paper-wrap">
      {hosted && docs.length <= 1 ? null : <div className="fo-doctabs">
        {/* Only the paper tabs are in the tab list (a tab list may hold nothing but tabs). */}
        <div className="fo-tabs-list" role="tablist" aria-label={t("paper.papersInThisProject")} onKeyDown={paperTabKeys}>
        {docs.map((d) => renaming === d.id ? (
          <input key={d.id} className="fo-tab-rename" aria-label={t("paper.paperName")} defaultValue={d.name} autoFocus maxLength={200}
            onBlur={(e) => void rename(d, e.currentTarget.value)}
            onKeyDown={(e) => { if (e.key === "Enter") e.currentTarget.blur(); if (e.key === "Escape") setRenaming(null); }} />
        ) : (
          <button key={d.id} role="tab" className="fo-tab" aria-selected={d.id === activeId} tabIndex={d.id === activeId || (!activeId && d === docs[0]) ? 0 : -1}
            onClick={() => void switchTo(d.id)} onDoubleClick={() => { if (!readOnly) setRenaming(d.id); }} title={readOnly ? d.name : t("paper.doubleClickToRename")}>
            {d.name}
          </button>
        ))}
        </div>
        {readOnly || hosted ? null : <button className="fo-tab fo-tab-new" onClick={() => void create()}><Plus {...TI} />{t("paper.newPaper")}</button>}
        <span className="fo-grow" />
        {api.unarchive && archived.length && !hosted ? <MoreMenu label={t("paper.archivedPapers", { archivedCount: archived.length })}
          items={archived.map((d) => ({ label: t("paper.bringBack", { name: d.name }), onSelect: () => void bringBack(d) }))} /> : null}
        {view && !readOnly && !hosted ? <>
          <button className="fo-quiet" onClick={() => setRenaming(view.summary.id)}>{t("paper.rename")}</button>
          <button className="fo-quiet" onClick={() => setConfirmArchive(view.summary)}>{t("paper.archive")}</button>
        </> : null}
      </div>}
      <Dialog title={t("paper.archive2", { confirmArchiveName: confirmArchive?.name ?? "" })} isOpen={!!confirmArchive} onClose={() => setConfirmArchive(null)}
        caution={t("paper.takesItOutOfThe")}
        actions={<>
          <Button onPress={() => setConfirmArchive(null)}>{t("paper.cancel")}</Button>
          <Button variant="danger" onPress={() => { const d = confirmArchive; setConfirmArchive(null); if (d) void archive(d); }}>{t("paper.archive3")}</Button>
        </>}>
        <p>{api.unarchive ? t("paper.thePaperLeavesTheListBack") : t("paper.thePaperLeavesTheList")}</p>
      </Dialog>
      {undo && api.unarchive ? (
        <div className="fo-findbar" role="status">
          <span>{t("paper.archivedNothingWasDeleted", { name: undo.name })}</span>
          <button className="fo-quiet" onClick={() => void bringBack(undo)}>{t("paper.undo")}</button>
          <button className="fo-quiet" onClick={() => setUndo(null)}>{t("paper.close")}</button>
        </div>
      ) : null}
      {!docs.length ? (
        <div className="fo-empty">
          <EmptyState icon={PenLine} title={t("paper.noPaperYet")} action={{ label: t("paper.startAPaper"), onClick: () => void create(), icon: Plus }}>
            <p>{t("paper.writeThePaperHereCiting")}</p>
          </EmptyState>
        </div>
      ) : !view ? <div className="fo-empty"><p>{t("paper.opening")}</p></div> : (
        <PaperEditor key={`${view.summary.id}:${view.summary.revision}`}
          api={api} projectId={projectId} view={view} evidence={evidence} claims={claims} writing={writing} focus={fresh === view.summary.id}
          onSaved={saved} onProblem={onProblem} flushRef={flushRef} references={references} readOnly={readOnly} review={review}
          onReplaced={(v) => { saved(v.summary); setView(v); }} />
      )}
    </div>
  );
}

function PaperEditor({ api, projectId, view, evidence, claims, onSaved, onProblem, flushRef, onReplaced, references, writing, focus, readOnly, review }: {
  focus?: boolean; readOnly?: boolean | undefined; review?: PaperReview | undefined;
  api: DocumentsApi; projectId: string; view: DocumentView; evidence: EvidenceView[]; claims: ClaimView[]; writing?: WritingApi | null | undefined;
  references?: PaperProps["references"];
  onSaved: (s: DocumentSummary) => void; onProblem: (e: unknown) => void;
  flushRef: React.MutableRefObject<() => Promise<void>>; onReplaced: (v: DocumentView) => void;
}) {
  const t = useT();
  const summary = useRef(view.summary);
  const editorRef = useRef<Editor | null>(null);
  const [state, setState] = useState<SaveState>({ kind: "saved" });
  const [words, setWords] = useState(view.summary.words);
  const [revision, setRevision] = useState(view.summary.revision);
  // The open side panel survives the editor reloading (e.g. after restoring a passage).
  const [panel, setPanelState] = useState<Panel | null>(() => lastPanel);
  const setPanel = (p: Panel | null) => { lastPanel = p; setPanelState(p); };
  const [settings, setSettings] = useState<DocumentSettings>(view.settings);
  const [titlePage, setTitlePage] = useState(false);
  const [placing, setPlacing] = useState(false);
  // Insert › Picture › From a file (ADR-0074): the picture just imported, placed with the figure form.
  const [imported, setImported] = useState<AssetSummary | undefined>(undefined);
  const [captioning, setCaptioning] = useState(false);
  // Picture Format › Alt text and Credit (wave 16): the dialog open, and the picture it is for.
  const [figureDialog, setFigureDialog] = useState<{ kind: "alt" | "credit" | "crop"; pos: number } | null>(null);
  const openFigureDialog = useCallback((kind: "alt" | "credit" | "crop", at?: number) => {
    const pos = at ?? (editorRef.current ? selectedPicture(editorRef.current)?.pos : undefined);
    if (pos == null) return;
    setFigureDialog({ kind, pos });
  }, []);
  const pictureFromFile = useCallback(async () => {
    if (!api.pictureFromFile) return;
    try {
      const asset = await api.pictureFromFile();
      if (!asset) return;
      setImported(asset);
      setPlacing(true);
    } catch (e) { onProblem(e); }
  }, [api, onProblem]);
  const [commenting, setCommenting] = useState<Selected | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [commentsKey, setCommentsKey] = useState(0);
  // Review mode (ADR-0070): the instructor comments and highlights; a citation can be spot-checked.
  const annotate = !!readOnly && !!review?.feedback;
  const [spot, setSpot] = useState<{ cite: CitationClick; at: { top: number; left: number } } | null>(null);
  const commentPrefs = useCommentPrefs();
  const marginRoom = useMarginRoom();
  const inMargin = commentPrefs.mode === "margin" && marginRoom;
  // Choosing the side panel for comments opens it; choosing the margin or hiding closes it.
  useEffect(() => {
    if (commentPrefs.mode === "panel" && hostedRef.current) setPanelRef.current("comments");
    else if (lastPanel === "comments") setPanelRef.current(null);
  }, [commentPrefs.mode]);
  const [segment, setSegment] = useState<string | null>(null);
  const [finding, setFinding] = useState(false);
  const [citing, setCiting] = useState(false);
  const [noting, setNoting] = useState(false);
  const [look, setLookState] = useState<View>(() => lastView);
  const setLook = useCallback((v: View) => { lastView = v; setLookState(v); }, []);
  // The window's ribbon (ADR-0065) draws the tools; the paper keeps its dialogs and hands over what opens them.
  const hosted = useRibbonHosted();
  const hostedRef = useRef(hosted);
  hostedRef.current = hosted;
  const pins = usePins();
  const [layoutApi, setLayoutApi] = useState<{ dialog: (d: PaperDialog) => void; painter: boolean; applyPainter: () => void } | null>(null);
  const mathApi = useRef<{ equation: () => void; equationInline: () => void; equationRef: () => void; code: () => void; insert: (latex: string) => void } | null>(null);
  const [fontOpen, setFontOpen] = useState(false);
  const [wcSettings, setWcSettings] = useState(0);
  const [statusSlot, setStatusSlot] = useState<HTMLElement | null>(null);
  useEffect(() => { setStatusSlot(hosted ? document.getElementById(PAPER_STATUS_SLOT) : null); }, [hosted]);

  const journalRef = useRef<DraftJournal | null>(null);
  const [offer, setOffer] = useState<DraftOffer | null>(null);
  const saver = useMemo(() => new Autosaver(async () => {
    const ed = editorRef.current;
    if (!ed) return;
    const snap = ed.state.doc;
    const through = journalRef.current?.sent ?? 0;
    const body = ed.getJSON();
    const origins = pendingOrigins(ed);
    const v = await api.save(projectId, summary.current, body, origins);
    summary.current = v.summary;
    journalRef.current?.saved(v.summary.revision, snap, through, ed.state.doc === snap);
    forgetOrigins(ed, origins);
    setWords(v.summary.words);
    setRevision(v.summary.revision);
    onSaved(v.summary);
  }, setState), [api, projectId, onSaved]);

  const editor = useEditor({
    extensions: paperExtensions(),
    // An instructor giving feedback moves and selects with the keyboard; the words never change
    // (every transaction that would change them is refused below).
    editable: !readOnly || annotate,
    autofocus: focus && !readOnly ? "end" : false,
    content: (view.body as { content?: unknown[] }).content?.length ? (view.body as JSONContent) : null,
    editorProps: { attributes: { class: "fo-prose", "aria-label": t("paper.paperTextLabel", { name: view.summary.name }), spellcheck: "true" } },
    onUpdate: ({ transaction }) => { if (!transaction.getMeta("folioIds")) { saver.changed(); journalRef.current?.changed(); } },
    onSelectionUpdate: ({ editor: ed }) => {
      const $f = ed.state.selection.$from;
      for (let d = $f.depth; d > 0; d -= 1) {
        const n = $f.node(d);
        if (n.isTextblock && n.attrs.segmentId) { setSegment(n.attrs.segmentId as string); return; }
      }
    },
  });
  editorRef.current = editor;

  // Review mode with feedback (ADR-0070): the paper takes a caret and a selection, never a change.
  useEffect(() => {
    if (!annotate || !editor || editor.isDestroyed) return;
    const key = new PluginKey("folioReadOnlyText");
    editor.registerPlugin(new Plugin({ key, filterTransaction: (tr) => !tr.docChanged }));
    return () => { if (!editor.isDestroyed) editor.unregisterPlugin(key); };
  }, [annotate, editor]);

  // Citation spot-check (ADR-0070): in review mode each citation is a button (click, Enter or
  // Space) that shows what it rests on, beside it in the page.
  const spotOn = !!readOnly && !!review?.spotCheck;
  useEffect(() => {
    if (!spotOn || !editor || editor.isDestroyed) return;
    const dom = editor.view.dom as HTMLElement;
    const mark = () => {
      for (const el of dom.querySelectorAll<HTMLElement>(".fo-cite")) {
        el.tabIndex = 0;
        el.setAttribute("role", "button");
        el.setAttribute("aria-label", t("feedback.spot.open", { label: el.textContent ?? "" }));
      }
    };
    const open = (el: HTMLElement) => {
      const scroller = el.closest<HTMLElement>(".fo-paper-scroll");
      if (!scroller) return;
      const r = el.getBoundingClientRect();
      const sr = scroller.getBoundingClientRect();
      setSpot({ cite: citationFrom(el), at: { top: r.bottom - sr.top + scroller.scrollTop + 6, left: Math.max(8, r.left - sr.left + scroller.scrollLeft - 40) } });
    };
    const click = (e: MouseEvent) => {
      const el = (e.target as HTMLElement | null)?.closest<HTMLElement>(".fo-cite");
      if (el && dom.contains(el)) { e.preventDefault(); open(el); }
    };
    const key = (e: KeyboardEvent) => {
      const el = (e.target as HTMLElement | null)?.closest<HTMLElement>(".fo-cite");
      if (el && dom.contains(el) && (e.key === "Enter" || e.key === " ")) { e.preventDefault(); open(el); }
    };
    mark();
    editor.on("transaction", mark);
    dom.addEventListener("click", click);
    dom.addEventListener("keydown", key);
    return () => { editor.off("transaction", mark); dom.removeEventListener("click", click); dom.removeEventListener("keydown", key); };
  }, [spotOn, editor, t]);

  // The draft journal (ADR-0053): typing is kept on disk within a quarter second. Words a crash
  // left in the journal are offered back first; the journal starts once the student has answered.
  // Set up once per paper and version: the editor and the api are read through refs.
  const apiRef = useRef(api);
  apiRef.current = api;
  const viewRef = useRef(view);
  useEffect(() => {
    const a = apiRef.current;
    const ed = editorRef.current;
    const v = viewRef.current;
    if (!a.journal || !a.clearDraft || readOnly || !ed) return;
    const savedIds = new Set(((v.body as { content?: { attrs?: { segmentId?: string } }[] }).content ?? []).map((b) => b.attrs?.segmentId ?? ""));
    const j = new DraftJournal(v.summary.id, v.summary.revision, ed.state.doc, savedIds,
      (w) => apiRef.current.journal!(projectId, w), (n) => apiRef.current.clearDraft!(projectId, v.summary.id, n),
      () => (editorRef.current ? { doc: editorRef.current.state.doc, origins: pendingOrigins(editorRef.current) } : null));
    journalRef.current = j;
    let live = true;
    const start = () => { if (live) j.enabled = true; };
    if (a.draftPending) a.draftPending(v.summary.id).then((o) => { if (!live) return; if (o) setOffer(o); else start(); }, start);
    else start();
    return () => { live = false; j.dispose(); if (journalRef.current === j) journalRef.current = null; };
  }, [projectId, view.summary.id, view.summary.revision, readOnly]);
  const recoverDraft = async () => {
    if (!api.recoverDraft) return;
    try { await saver.flush(); onReplaced(await api.recoverDraft(projectId, summary.current)); setOffer(null); } catch (e) { onProblem(e); }
  };
  const discardDraft = async () => {
    if (!api.discardDraft) return;
    try { await api.discardDraft(projectId, summary.current); setOffer(null); if (journalRef.current) journalRef.current.enabled = true; } catch (e) { onProblem(e); }
  };
  const pageCols = resolvePage(settings).columns ?? 1;
  const maxCols = editor ? Math.max(pageCols, ...sectionColumns(editor.state.doc, pageCols)) : pageCols;
  const livePages = useLivePages(editor, api.pages, view.summary.id, look.print, pageCols);
  useRefsLayout(editor, settings, view.summary.id, writing);
  const check = useWritingCheck(editor, writing, projectId, view.summary.id, useCallback(() => setPanel("writing"), []));
  useEffect(() => { setCurrentPaper(view.summary.id); return () => setCurrentPaper(null); }, [view.summary.id]);
  // Shift+F7 opens the thesaurus for the selected word (as in other word processors).
  useEffect(() => {
    const dom = editor.view.dom as HTMLElement;
    const key = (e: KeyboardEvent) => { if (e.key === "F7" && e.shiftKey && referenceApi()) { e.preventDefault(); setPanel("synonyms"); } };
    dom.addEventListener("keydown", key);
    return () => dom.removeEventListener("keydown", key);
  }, [editor]);

  // While this paper is open, the Assistant panel may put an accepted suggestion into it — only
  // when the student clicks "Insert into paper" there.
  useEffect(() => {
    const target: PaperTarget = { name: view.summary.name, insert: (text, id) => insertSuggestion(editor, text, id) };
    setPaperTarget(target);
    return () => setPaperTarget(null);
  }, [editor, view.summary.name]);

  // Code blocks run the saved code: they save first through this.
  useEffect(() => {
    mathStorage(editor).context = {
      projectId, documentId: view.summary.id,
      flush: async () => { await saver.flush(); return saver.current.kind !== "failed"; },
    };
    return () => { mathStorage(editor).context = null; };
  }, [editor, projectId, view.summary.id, saver]);

  useEffect(() => {
    flushRef.current = () => saver.flush();
    return () => { void saver.flush(); saver.dispose(); };
  }, [saver, flushRef]);

  // Citations read as the place they point to; formatting to a style comes from the citation engine.
  useEffect(() => {
    const s = editor.storage as unknown as { citation: CitationStorage };
    s.citation.label = (a: CitationAttrs) => citationLabel(a, evidence, claims);
    refreshCitations(s.citation);
  }, [editor, evidence, claims]);

  // Cross-references and contents lists number figures and tables in the paper's style, with
  // chapters where the paper's caption numbering asks (wave 17).
  const captionsKey = JSON.stringify(settings.layout?.captions ?? {});
  useEffect(() => {
    const s = (editor.storage as unknown as { crossRef: LayoutStorage }).crossRef;
    s.style = settings.style;
    s.captions = JSON.parse(captionsKey) as NonNullable<LayoutStorage["captions"]>;
    refreshLayout(editor);
    // Table titles, listing labels and figure captions redraw with the new numbers.
    if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta("addToHistory", false));
    for (const v of (editor.storage as unknown as { image: ImageStorage }).image.views) v();
  }, [editor, settings.style, captionsKey]);

  // Pictures in the paper are drawn by the core (a figure's region, or the picture file).
  useEffect(() => {
    const s = (editor.storage as unknown as { image: ImageStorage }).image;
    s.resolve = (a) => api.imageUrl({ evidenceId: a.evidenceId, assetId: a.assetId });
    // The quiet notices under a picture (no credit, no alt text) open Picture Format's dialogs.
    const select = (pos: number) => {
      if (editor.state.doc.nodeAt(pos)?.type.name !== "image") return false;
      editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, pos)));
      return true;
    };
    s.onCredit = readOnly ? null : (pos) => { if (select(pos)) openFigureDialog("credit", pos); };
    s.onAlt = readOnly ? null : (pos) => { if (select(pos)) openFigureDialog("alt", pos); };
    refreshImages(s);
  }, [editor, api, readOnly, openFigureDialog]);
  // A figure's label (numbered by its place) and its credit are rendered by the core in the
  // paper's current style; a change of style redraws every figure.
  useEffect(() => {
    const image = (editor.storage as unknown as { image: ImageStorage }).image;
    image.caption = (a, number, chapter) => api.figureCaption(settings.style, number, {
      assetId: a.assetId, alt: a.alt, evidenceId: a.evidenceId, sourceId: a.sourceId,
      figure: a.figure, figureTitle: a.figureTitle, figurePage: a.figurePage, captionPosition: a.captionPosition ?? null,
    }, chapter ?? null);
    for (const v of image.views) v();
  }, [editor, api, settings.style]);

  const startComment = () => {
    const sel = selectedRange(editor.state.doc, editor.state.selection.from, editor.state.selection.to);
    if (typeof sel === "string") { setNotice(sel); return; }
    setNotice(null);
    setCommenting(sel);
  };
  // The comment names the words as the core will read them from the saved paper: save first,
  // then check the words are still where they were.
  const addComment = async (text: string, kind: CommentKind | null = null, mentions: string[] = []) => {
    const sel = commenting;
    if (!sel) return;
    try {
      await saver.flush();
      if (saver.current.kind === "failed") return;
      const r = rangeOf(editor.state.doc, sel.segmentId, sel.start, sel.end);
      const now = r ? selectedRange(editor.state.doc, r.from, r.to) : null;
      if (!now || typeof now === "string" || now.quote !== sel.quote) { setNotice(t("paper.thePassageChangedSelectThe")); setCommenting(null); return; }
      const made = await api.addComment(projectId, summary.current, sel.segmentId, sel.start, sel.end, text, { kind, mentions });
      setCommenting(null);
      // In the margin the new balloon is there already; otherwise the side panel shows it.
      if (commentPrefs.mode === "panel") setPanel("comments");
      setActiveComment(made?.id ?? null);
      setCommentsKey((k) => k + 1);
      editor.commands.focus();
    } catch (e) { onProblem(e); }
  };
  const saveSettingsRef = useRef<(next: DocumentSettings) => Promise<void>>(async () => {});
  const setPanelRef = useRef(setPanel);
  setPanelRef.current = setPanel;
  const startCommentRef = useRef(() => {});
  const saveSettings = async (next: DocumentSettings) => {
    await saver.flush();
    if (saver.current.kind === "failed") throw new Error(t("paper.saveThePaperFirstThen"));
    const v = await api.setSettings(projectId, summary.current, next);
    summary.current = v.summary;
    setSettings(v.settings);
    setRevision(v.summary.revision);
    onSaved(v.summary);
  };
  saveSettingsRef.current = saveSettings;
  const onReplacedRef = useRef(onReplaced);
  onReplacedRef.current = onReplaced;
  startCommentRef.current = startComment;

  const flushNow = useCallback(() => void saver.flush(), [saver]);
  useEffect(() => {
    if (!hosted || !editor) return;
    publishPaper({
      editor, documentId: view.summary.id, name: view.summary.name, settings, onSettings: (n) => saveSettingsRef.current(n), view: look, onView: setLook,
      readOnly: !!readOnly, annotate, panel, setPanel: (p) => setPanelRef.current(p), writing: !!writing, synonyms: !!referenceApi(),
      act: {
        find: () => setFinding((f) => !f), cite: () => setCiting((c) => !c), note: () => setNoting((n) => !n), figure: () => setPlacing((p) => !p),
        comment: () => startCommentRef.current(), titlePage: () => setTitlePage(true), save: flushNow, font: () => setFontOpen(true), writingSettings: () => { setWcSettings((n) => n + 1); setPanelRef.current("writing"); },
        picture: () => void pictureFromFile(), caption: () => setCaptioning(true),
        altText: () => openFigureDialog("alt"), credit: () => openFigureDialog("credit"), crop: () => openFigureDialog("crop"),
        dialog: (d) => layoutApi?.dialog(d), equation: () => mathApi.current?.equation(), equationInline: () => mathApi.current?.equationInline(), formula: (l) => mathApi.current?.insert(l), equationRef: () => mathApi.current?.equationRef(), code: () => mathApi.current?.code(),
      },
      painter: !!layoutApi?.painter, applyPainter: () => layoutApi?.applyPainter(), pictureFile: !!api.pictureFromFile,
      rewrite: async (run) => {
        await saver.flush();
        if (saver.current.kind === "failed") throw new Error(t("paper.saveThePaperFirstThen"));
        await run(Number(summary.current.revision));
        onReplacedRef.current(await api.get(view.summary.id));
      },
    });
  }, [hosted, editor, view.summary.id, view.summary.name, settings, look, setLook, readOnly, annotate, panel, writing, layoutApi, flushNow, saver, api, pictureFromFile, openFigureDialog]);
  useEffect(() => () => { if (editor) withdrawPaper(editor); }, [editor]);

  const restore = async (rev: number) => {
    try {
      await saver.flush();
      if (saver.current.kind === "failed") return;
      onReplaced(await api.restore(projectId, summary.current, rev));
    } catch (e) { onProblem(e); }
  };
  // Reject one change: the passage as it was in an older version, saved as a new version.
  const restorePassage = async (from: number, segmentId: string) => {
    await saver.flush();
    if (saver.current.kind === "failed") throw new Error(t("paper.saveThePaperFirstThen"));
    onReplaced(await api.restorePassage(projectId, summary.current, from, segmentId));
  };
  const reload = async () => {
    try { onReplaced(await api.get(view.summary.id)); } catch (e) { onProblem(e); }
  };
  // Older figures, converted only when the student confirms (a new version).
  const convertFigures = async (ids: string[]) => {
    await saver.flush();
    if (saver.current.kind === "failed") throw new Error(t("paper.saveThePaperFirstThen"));
    onReplaced(await api.convertFigures(projectId, summary.current, ids));
  };

  const panels = <>
    {panel === "history" ? <PassageHistory api={api} documentId={view.summary.id} segment={segment} revision={revision} /> : null}
    {panel === "versions" ? <Versions api={api} documentId={view.summary.id} revision={revision} onRestore={restore} /> : null}
    {panel === "comments" ? <CommentsPanel api={api} projectId={projectId} documentId={view.summary.id} editor={editor} refresh={revision * 1000 + commentsKey} onProblem={onProblem} readOnly={readOnly} /> : null}
    {panel === "writing" && writing ? <WritingPanel editor={editor} api={writing} check={check} projectId={projectId} documentId={view.summary.id} segment={segment} onProblem={onProblem} settingsAsked={wcSettings} /> : null}
    {panel === "synonyms" && referenceApi() ? <SynonymsPanel editor={editor} api={referenceApi()!} /> : null}
    {panel === "compare" ? <ComparePanel api={api} documentId={view.summary.id} revision={revision} onRestorePassage={restorePassage} /> : null}
  </>;
  // The page the cursor is on, from the live pages (ADR-0055).
  const currentPage = useEditorState({ editor, selector: ({ editor: e }) => {
    const st = e ? pagesState(e.state) : undefined;
    if (!e || !st?.on || !st.starts.length) return null;
    const at = e.state.selection.from;
    let n = 1;
    st.starts.forEach((p, k) => { if (k === 0) return; const pos = pagePosition(e.state.doc, p); if (pos != null && pos <= at) n = k + 1; });
    return n;
  } });
  const issues = check.report?.issues.length ?? 0;
  const status = hosted ? (
    // The status bar as Word's (ADR-0062): page, words (the word count), proofing, saved.
    <div className="fo-paper-status">
      {livePages ? <span data-tip={t("ribbon.paper.pageTip")} tabIndex={0}>
        {currentPage ? t("ribbon.paper.pageOf", { page: currentPage, count: livePages.count }) : t("ribbon.paper.pageCount", { count: livePages.count })}{livePages.fresh ? "" : " …"}</span> : null}
      <button type="button" className="fo-status-btn" data-tip={t("ribbon.paper.wordCountTip")} onClick={() => layoutApi?.dialog("count")}>
        {t("ribbon.paper.wordCountN", { count: words })}</button>
      {writing && !readOnly ? <button type="button" className="fo-iconbtn fo-status-proof" data-issues={issues ? "" : undefined}
        aria-label={t("ribbon.paper.proofLabel", { count: issues })}
        data-tip={issues ? t("ribbon.paper.proofTip", { count: issues }) : t("ribbon.paper.writingCheck")} aria-pressed={panel === "writing"}
        onClick={() => setPanel(panel === "writing" ? null : "writing")}><SpellCheck size={14} aria-hidden="true" focusable="false" /></button> : null}
      <span role="status" aria-live="polite" data-save={state.kind}>{saveLabel(state)}</span>
      {state.kind === "failed" && state.conflict ? <button className="fo-secondary" onClick={() => void reload()}>{t("paper.openTheSavedVersion")}</button> : null}
      {state.kind === "failed" && !state.conflict ? <button className="fo-secondary" onClick={() => void saver.flush()}>{t("paper.tryAgain")}</button> : null}
    </div>
  ) : (
    <div className="fo-paper-status">
      <span>{words === 1 ? t("paper.1Word") : t("paper.words", { words })}{" "}{t("paper.atTheLastSave")}</span>
      {livePages ? <span className="fo-muted" title={t("paper.pageBoundariesAreWhereThe")}>
        · {livePages.count === 1 ? t("paper.1Page") : t("paper.pages", { count: livePages.count })}{" "}{t("paper.asThePdfExportLays")}{livePages.fresh ? "" : t("paper.updating")}</span> : null}
      <span className="fo-grow" />
      <span role="status" aria-live="polite" data-save={state.kind}>{saveLabel(state)}</span>
      {state.kind === "failed" && state.conflict ? <button className="fo-quiet" onClick={() => void reload()}>{t("paper.openTheSavedVersion")}</button> : null}
      {state.kind === "failed" && !state.conflict ? <button className="fo-quiet" onClick={() => void saver.flush()}>{t("paper.tryAgain")}</button> : null}
    </div>
  );
  const page = resolvePage(settings);
  const [pw] = pageSize(page);
  const sheetVars = (el: HTMLDivElement | null) => {
    if (!el) return;
    el.style.setProperty("--fo-page-w", `${pw}pt`);
    el.style.setProperty("--fo-page-ml", `${page.margin_left ?? 72}pt`);
    el.style.setProperty("--fo-page-mr", `${page.margin_right ?? 72}pt`);
    el.style.setProperty("--fo-page-mt", `${page.margin_top ?? 72}pt`);
    el.style.setProperty("--fo-page-cols", String(maxCols));
    el.style.setProperty("--fo-zoom", String(look.zoom));
  };
  return (
    <div className="fo-paper-main">
      <style>{stylesCss(settings, ".fo-sheet-doc .fo-prose")}</style>
      {readOnly ? null : <LayoutBar editor={editor} settings={settings} onSettings={saveSettings} view={look} onView={setLook} references={references}
        bare={hosted} onApi={hosted ? setLayoutApi : undefined}
        commands={{ find: () => setFinding((f) => !f), cite: () => setCiting((c) => !c), note: () => setNoting((n) => !n),
          figure: () => setPlacing((p) => !p), comment: startComment, titlePage: () => setTitlePage(true), save: () => void saver.flush() }} />}
      {hosted && !readOnly ? <MathCodeTools editor={editor} bare onApi={(a) => { mathApi.current = a; }} /> : null}
      {hosted ? null : <Toolbar editor={editor} onFind={() => setFinding((f) => !f)} onCite={() => setCiting((c) => !c)} onNote={() => setNoting((n) => !n)}
        onComment={startComment} onFigure={() => setPlacing((p) => !p)} onTitlePage={() => setTitlePage(true)}
        panel={panel} setPanel={setPanel} writing={!!writing} readOnly={readOnly} />}
      {offer ? <DraftRecovery offer={offer} onRecover={() => void recoverDraft()} onDiscard={() => void discardDraft()} /> : null}
      {readOnly ? null : <OldFiguresBanner api={api} documentId={view.summary.id} revision={revision} onConvert={convertFigures} />}
      {annotate && review?.feedback ? <HighlightBar editor={editor} meanings={review.feedback.meanings} onComment={startComment} onNotice={setNotice}
        onHighlight={async (sel, meaning) => {
          try { await review.feedback!.highlight(view.summary.id, sel, meaning); setCommentsKey((k) => k + 1); } catch (e) { onProblem(e); }
        }} /> : null}
      {notice ? <div className="fo-findbar" role="status"><span>{notice}</span><button className="fo-quiet" onClick={() => setNotice(null)}>{t("paper.close")}</button></div> : null}
      {commenting && (!inMargin || panel === "comments") ? (
        <CommentComposer bar quote={commenting.quote} onSubmit={(tx, k, m) => void addComment(tx, k, m)} onCancel={() => { setCommenting(null); editor.commands.focus(); }} />
      ) : null}
      {placing ? <FigurePicker key={imported?.id ?? "library"} api={api} editor={editor} evidence={evidence} style={settings.style} preset={imported}
        onDone={() => { setPlacing(false); setImported(undefined); }} onProblem={onProblem} /> : null}
      {captioning ? <CaptionDialog editor={editor} style={settings.style} settings={settings} onSettings={saveSettings} onClose={() => setCaptioning(false)} /> : null}
      {figureDialog?.kind === "crop" ? <CropDialog key={`crop-${figureDialog.pos}`} editor={editor} pos={figureDialog.pos} onClose={() => setFigureDialog(null)} /> : null}
      {readOnly ? null : <ChartDataHost editor={editor} />}
      {figureDialog?.kind === "alt" ? <AltTextDialog key={`alt-${figureDialog.pos}`} editor={editor} pos={figureDialog.pos} onClose={() => setFigureDialog(null)} /> : null}
      {figureDialog?.kind === "credit" ? <CreditDialog key={`credit-${figureDialog.pos}`} editor={editor} pos={figureDialog.pos} api={api} style={settings.style} onClose={() => setFigureDialog(null)} /> : null}
      {fontOpen ? <FontDialog editor={editor} settings={settings} onSettings={saveSettings} onClose={() => setFontOpen(false)} /> : null}
      {titlePage ? <TitlePageDialog settings={settings} onSave={saveSettings} onClose={() => setTitlePage(false)} /> : null}
      {finding ? <FindBar editor={editor} onClose={() => setFinding(false)} /> : null}
      {citing ? <CitePicker editor={editor} evidence={evidence} claims={claims} sources={api.sources} onDone={() => setCiting(false)}
        files={api.files} citeFile={api.detect && api.createSource ? async (a) => {
          const d = await api.detect!(a.id);
          const f = fieldsFromDetection(d, a.media_type);
          return f ? api.createSource!(projectId, f.kind, f.fields, a.id, f.fromFile) : null;
        } : undefined} /> : null}
      {noting ? <FootnoteBar editor={editor} onDone={() => setNoting(false)} /> : null}
      <div className="fo-paper-row">
        <div className="fo-paper-scroll" {...(readOnly ? { tabIndex: 0, role: "region", "aria-label": t("ribbon.paper.readOnlyRegion", { name: view.summary.name }) } : {})}>
          {look.print && (settings.style === "apa7" || settings.style === "chicago17") ? (
            // The title page the export prints as page 1 (APA, Chicago): shown here as it will
            // print, from the paper's title-page details; "Edit title page" changes them.
            <section className="fo-sheet fo-titlesheet" ref={sheetVars} aria-label={t("ribbon.paper.titlePageRegion")} dir="ltr" lang="en">
              <div className="fo-titlesheet-body">
                <p className="fo-titlesheet-title">{settings.title || view.summary.name}</p>
                {([["author", t("ribbon.paper.author")], ["course", t("ribbon.paper.course")], ["instructor", t("ribbon.paper.instructor")], ["date", t("ribbon.paper.dateField")]] as const).map(([k, l]) => (
                  settings[k] ? <p key={k}>{settings[k]}</p> : <p key={k} className="fo-titlesheet-empty">{t("ribbon.paper.notGivenYet", { field: l })}</p>
                ))}
              </div>
              {readOnly ? null : <button type="button" className="fo-secondary fo-titlesheet-edit" onClick={() => setTitlePage(true)}><FileText size={14} aria-hidden="true" />{t("ribbon.paper.editTitlePage")}</button>}
              <span className="fo-titlesheet-num" aria-hidden="true">{t("ribbon.paper.page1")}</span>
            </section>
          ) : null}
          <div className={`fo-sheet fo-sheet-doc${look.print ? " fo-print-layout" : " fo-web-layout"}`} ref={sheetVars} data-zoom={look.zoom} dir="ltr" lang="en">
            <EditorContent editor={editor} />
          </div>
          <ConceptTip editor={editor} />
          {spot && review?.spotCheck ? <SpotCheck at={spot.at} cite={spot.cite} evidence={evidence} source={review.spotCheck}
            onClose={() => { setSpot(null); editor.commands.focus(); }} /> : null}
          <MarginComments api={api} projectId={projectId} documentId={view.summary.id} editor={editor} refresh={revision * 1000 + commentsKey}
            panelOpen={panel === "comments"} commenting={inMargin && panel !== "comments" ? commenting : null}
            onAdd={(tx, k, m) => void addComment(tx, k, m)} onCancelNew={() => setCommenting(null)} readOnly={readOnly && !annotate} onlyOwn={annotate} onProblem={onProblem} />
        </div>
        {panel && hosted ? (
          <PanelFrame name={RS_PANEL()} title={PANEL_TITLE(panel)} className="fo-paper-panel" onClose={() => setPanel(null)}
            pinned={pins.paper} onPin={(on) => setPinned("paper", on)}>
            {panels}
          </PanelFrame>
        ) : panels}
      </div>
      {statusSlot ? createPortal(status, statusSlot) : status}
    </div>
  );
}

export function citationLabel(a: CitationAttrs, evidence: EvidenceView[], claims: ClaimView[]): string {
  const ev = a.evidenceIds.map((id) => evidence.find((e) => e.id === id)).filter((e): e is EvidenceView => !!e);
  if (ev[0]) return ev[0].kind === "observation" ? t("paper.yourObservation") : placeOf(ev[0]).replace(/^Page/, "p.").replace(/^Lines?/, (m) => m.toLowerCase());
  if (a.claimId) return claims.some((c) => c.id === a.claimId) ? "claim" : t("paper.missingClaim");
  if (a.sourceIds.length) return a.locator ? `source, ${a.locator}` : "source";
  return "cite";
}

/** A page given for a whole-work citation, written as the styles expect ("p. 4", "pp. 4–6"). */
export function pageLocator(raw: string): string | null {
  const tx = raw.trim();
  if (!tx) return null;
  if (/^(pp?|para|par|ch|sec)\./i.test(tx)) return tx;
  if (/^\d+\s*[-–]\s*\d+$/.test(tx)) return `pp. ${tx.replace(/\s*[-–]\s*/, "–")}`;
  if (/^\d+$/.test(tx)) return `p. ${tx}`;
  return tx;
}

function Toolbar({ editor, onFind, onCite, onNote, onComment, onFigure, onTitlePage, panel, setPanel, writing, readOnly }: {
  editor: Editor; onFind: () => void; onCite: () => void; onNote: () => void;
  onComment: () => void; onFigure: () => void; onTitlePage: () => void;
  panel: Panel | null; setPanel: (p: Panel | null) => void; writing?: boolean;
  /** Review mode: only the tools that read the paper and its history. */
  readOnly?: boolean | undefined;
}) {
  const t = useT();
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => ({
      undo: e.can().undo(), redo: e.can().redo(), inTable: e.isActive("table"),
    }),
  });
  const btn = (label: string, on: boolean | undefined, run: () => void, text: React.ReactNode, disabled = false) => (
    <button type="button" aria-label={label} data-tip={label} aria-pressed={on} disabled={disabled}
      onMouseDown={(e) => e.preventDefault()} onClick={run}>{text}</button>
  );
  const bar = useRef<HTMLDivElement>(null);
  useToolbarFit(bar);
  return (
    <div className="fo-toolbar" role="toolbar" aria-label={t("paper.paperTools")} ref={bar}>
      {readOnly ? <>
        {btn(t("paper.find"), undefined, onFind, <><Search {...TI} /><span className="fo-tw">{t("paper.find")}</span></>)}
        <span className="fo-grow" />
      </> : <>
      {s.inTable ? <>
        {btn(t("paper.addRow"), undefined, () => editor.chain().focus().addRowAfter().run(), <><Rows3 {...TI} /><span className="fo-tw">{t("paper.row")}</span></>)}
        {btn(t("paper.addColumn"), undefined, () => editor.chain().focus().addColumnAfter().run(), <><Columns3 {...TI} /><span className="fo-tw">{t("paper.column")}</span></>)}
        {btn(t("paper.deleteTable"), undefined, () => editor.chain().focus().deleteTable().run(), <><Trash2 {...TI} /><span className="fo-tw">{t("paper.deleteTable")}</span></>)}
      </> : null}
      <span className="fo-sep" />
      {btn(t("paper.citeAClaimOrEvidence"), undefined, onCite, <><Quote {...TI} /><span className="fo-tw">{t("paper.cite")}</span></>)}
      {btn(t("paper.addAFootnote"), undefined, onNote, <><Asterisk {...TI} /><span className="fo-tw">{t("paper.footnote")}</span></>)}
      {btn(t("paper.placeAFigure"), undefined, onFigure, <><ImagePlus {...TI} /><span className="fo-tw">{t("paper.figure")}</span></>)}
      {btn(t("paper.commentOnTheSelectedWords"), undefined, onComment, <><MessageSquarePlus {...TI} /><span className="fo-tw">{t("paper.comment")}</span></>)}
      <ConceptTools editor={editor} />
      <span className="fo-sep" />
      <MathCodeTools editor={editor} />
      <span className="fo-sep" />
      {btn(t("paper.undo"), undefined, () => editor.chain().focus().undo().run(), <><Undo2 {...TI} /><span className="fo-tw fo-tw-2">{t("paper.undo")}</span></>, !s.undo)}
      {btn(t("paper.redo"), undefined, () => editor.chain().focus().redo().run(), <><Redo2 {...TI} /><span className="fo-tw fo-tw-2">{t("paper.redo")}</span></>, !s.redo)}
      {btn(t("paper.find"), undefined, onFind, <><Search {...TI} /><span className="fo-tw fo-tw-2">{t("paper.find")}</span></>)}
      <span className="fo-grow" />
      {referenceApi() ? btn(t("paper.synonymsForTheSelectedWord"), panel === "synonyms", () => setPanel(panel === "synonyms" ? null : "synonyms"), <><BookA {...TI} /><span className="fo-tw fo-tw-2">{t("paper.synonyms")}</span></>) : null}
      </>}
      {!readOnly && writing ? btn(t("paper.writingCheckSpellingGrammarStyle"), panel === "writing", () => setPanel(panel === "writing" ? null : "writing"), <><SpellCheck {...TI} /><span className="fo-tw fo-tw-2">{t("paper.writing")}</span></>) : null}
      {btn(t("paper.passageHistory"), panel === "history", () => setPanel(panel === "history" ? null : "history"), <><History {...TI} /><span className="fo-tw fo-tw-2">{t("paper.history")}</span></>)}
      {btn(t("paper.versions"), panel === "versions", () => setPanel(panel === "versions" ? null : "versions"), <><Layers {...TI} /><span className="fo-tw fo-tw-2">{t("paper.versions")}</span></>)}
      {btn(t("paper.comments"), panel === "comments", () => setPanel(panel === "comments" ? null : "comments"), <><MessagesSquare {...TI} /><span className="fo-tw fo-tw-2">{t("paper.comments")}</span></>)}
      {btn(t("paper.compareVersions"), panel === "compare", () => setPanel(panel === "compare" ? null : "compare"), <><GitCompare {...TI} /><span className="fo-tw fo-tw-2">{t("paper.compare")}</span></>)}
      {readOnly ? null : btn(t("paper.titlePageAndStyle"), undefined, onTitlePage, <><FileText {...TI} /><span className="fo-tw fo-tw-2">{t("paper.titlePage")}</span></>)}
    </div>
  );
}

function FindBar({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const [query, setQuery] = useState("");
  const [current, setCurrent] = useState(-1);
  const matches = useMemo(() => findMatches(editor.state.doc, query), [editor, query]);
  useEffect(() => {
    editor.view.dispatch(editor.state.tr.setMeta(findKey, { query, current }).setMeta("addToHistory", false));
  }, [editor, query, current]);
  useEffect(() => () => { if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(findKey, { query: "", current: -1 })); }, [editor]);
  const go = (step: number) => {
    if (!matches.length) return;
    const i = (current + step + matches.length) % matches.length;
    setCurrent(i);
    const m = matches[i]!;
    editor.commands.setTextSelection({ from: m.from, to: m.to });
    editor.view.domAtPos(m.from).node.parentElement?.scrollIntoView?.({ block: "center" });
  };
  return (
    <div className="fo-findbar" role="search">
      <input aria-label={t("paper.findInPaper")} autoFocus value={query} placeholder={t("paper.findInPaper")}
        onChange={(e) => { setQuery(e.target.value); setCurrent(-1); }}
        onKeyDown={(e) => { if (e.key === "Enter") go(e.shiftKey ? -1 : 1); if (e.key === "Escape") onClose(); }} />
      <span className="fo-muted" aria-live="polite">{query ? (matches.length ? t("paper.of", { currentCurrent: current >= 0 ? current + 1 : 0, matchesCount: matches.length }) : t("paper.noMatches")) : ""}</span>
      <button onClick={() => go(-1)} disabled={!matches.length}>{t("paper.previous")}</button>
      <button onClick={() => go(1)} disabled={!matches.length}>{t("paper.next")}</button>
      <button className="fo-quiet" onClick={onClose}>{t("paper.close")}</button>
    </div>
  );
}

/** A citation of a claim names the claim and the evidence it rests on (accepted links that
 *  support it or that it rests on), with that evidence's sources, so the paper, the citation
 *  check and the exports all reach the sources. A claim resting on no evidence cites no source,
 *  and the citation check says so. */
export function claimCitationAttrs(c: ClaimView, evidence: EvidenceView[]): Omit<CitationAttrs, "citationId"> {
  const byId = new Map(evidence.map((e) => [e.id, e]));
  const ev = c.links
    .filter((l) => l.state === "accepted" && (l.relation === "supports" || l.relation === "rests_on") && l.target.type === "evidence")
    .map((l) => byId.get(l.target.id))
    .filter((e): e is EvidenceView => !!e && e.state === "accepted");
  const evidenceIds = [...new Set(ev.map((e) => e.id))];
  const sourceIds = [...new Set(ev.map((e) => e.source_id).filter((x): x is string => !!x))];
  return { claimId: c.id, evidenceIds, sourceIds, locator: null };
}

function CitePicker({ editor, evidence, claims, sources, onDone, files, citeFile }: {
  editor: Editor; evidence: EvidenceView[]; claims: ClaimView[]; onDone: () => void;
  sources?: (() => Promise<SourceView[]>) | undefined;
  files?: (() => Promise<AssetSummary[]>) | undefined;
  /** Make a source from the details Folio found in the file (unverified); null when none found. */
  citeFile?: ((a: AssetSummary) => Promise<SourceView | null>) | undefined;
}) {
  const t = useT();
  const [bare, setBare] = useState<AssetSummary[]>([]);
  const [fileNote, setFileNote] = useState<string | null>(null);
  const usable = evidence.filter((e) => e.state === "accepted");
  const live = claims.filter((c) => !c.withdrawn);
  // A work can be cited as a whole (with a page the student gives) before any evidence is saved:
  // the citation check then says the evidence step is still waiting, rather than a dead end here.
  const [works, setWorks] = useState<SourceView[]>([]);
  const [page, setPage] = useState("");
  useEffect(() => {
    let live = true;
    sources?.().then((l) => {
      if (!live) return;
      setWorks(l);
      // Files read but with no source yet: citable from the details found in them.
      if (files && citeFile) files().then((a) => { if (live) setBare(a.filter((x) => x.extraction === "extracted" && !l.some((s) => s.asset_id === x.id))); }, () => {});
    }, () => {});
    return () => { live = false; };
  }, [sources, files, citeFile]);
  const citeBare = async (a: AssetSummary) => {
    if (!citeFile) return;
    setFileNote(null);
    try {
      const s = await citeFile(a);
      if (!s) { setFileNote(t("paper.noTitleIn", { name: a.name })); return; }
      cite({ claimId: null, evidenceIds: [], sourceIds: [s.id], locator: pageLocator(page) });
    } catch (e) { setFileNote(failureText(e)); }
  };
  const cite = (attrs: Omit<CitationAttrs, "citationId">, quote?: EvidenceView) => {
    const node = { type: "citation", attrs: { ...attrs, citationId: newId("cit") } };
    const c = editor.chain().focus();
    if (quote) {
      // The quotation's words come from the saved evidence, and the passage records that.
      const origin: ChangeOrigin = { type: "pasted_internal", from: "evidence", ref_id: quote.id };
      c.command(({ tr }) => { tr.setMeta(ORIGIN_META, origin); return true; })
        .insertContent([{ type: "text", text: `“${quote.text}” ` }, node]).run();
    } else c.insertContent(node).run();
    onDone();
  };
  const short = (tx: string) => (tx.length > 90 ? `${tx.slice(0, 90)}…` : tx);
  return (
    <div className="fo-citepick" role="dialog" aria-label={t("paper.cite2")}>
      <div className="fo-citepick-head"><strong>{t("paper.cite2")}</strong><span className="fo-muted">{t("paper.citationsPointAtYourClaims")}</span>
        <span className="fo-grow" /><button className="fo-quiet" onClick={onDone}>{t("paper.close")}</button></div>
      {!usable.length && !live.length && !works.length && !bare.length ? <p className="fo-muted">{t("paper.nothingToCiteYetA")}</p> : null}
      {live.length ? <div className="fo-label">{t("paper.claims")}</div> : null}
      <ul className="fo-citelist">
        {live.map((c) => (
          <li key={c.id}><span>{short(c.text)}</span>
            <button onClick={() => cite(claimCitationAttrs(c, evidence))}>{t("paper.cite2")}</button></li>
        ))}
      </ul>
      {usable.length ? <div className="fo-label">{t("paper.evidence")}</div> : null}
      <ul className="fo-citelist">
        {usable.map((e) => {
          const attrs = { claimId: null, evidenceIds: [e.id], sourceIds: e.source_id ? [e.source_id] : [], locator: null };
          return (
            <li key={e.id}><span>{e.kind === "quote" ? `“${short(e.text)}”` : short(e.text)} <span className="fo-muted">{e.kind === "observation" ? "" : placeOf(e)}</span></span>
              <button onClick={() => cite(attrs)}>{t("paper.cite2")}</button>
              {e.kind === "quote" ? <button onClick={() => cite(attrs, e)}>{t("paper.quoteAndCite")}</button> : null}
            </li>
          );
        })}
      </ul>
      {works.length ? <>
        <div className="fo-label">{t("paper.sourcesTheWholeWork")}</div>
        <p className="fo-muted">{t("paper.forAQuotationOrA")}</p>
        <label className="fo-citepage">{t("paper.pageOptional")}{" "}<input aria-label={t("paper.pageForTheSourceCitation")} value={page} maxLength={40} placeholder={t("paper.eG12Or12")} onChange={(e) => setPage(e.target.value)} /></label>
        <ul className="fo-citelist">
          {works.map((w) => (
            <li key={w.id}><span>{short(w.fields.title ?? t("paper.untitledSource"))}</span>
              <button aria-label={(w.fields.title ? t("paper.citeTitle", { title: w.fields.title }) : t("paper.citeThisSource"))} onClick={() => cite({ claimId: null, evidenceIds: [], sourceIds: [w.id], locator: pageLocator(page) })}>{t("paper.cite2")}</button></li>
          ))}
        </ul>
      </> : null}
      {bare.length ? <>
        <div className="fo-label">{t("paper.filesWithoutSourceDetails")}</div>
        <p className="fo-muted">{t("paper.citeWithTheDetailsFolio")}</p>
        {!works.length ? <label className="fo-citepage">{t("paper.pageOptional")}{" "}<input aria-label={t("paper.pageForTheFileCitation")} value={page} maxLength={40} placeholder={t("paper.eG12Or12")} onChange={(e) => setPage(e.target.value)} /></label> : null}
        <ul className="fo-citelist">
          {bare.map((a) => (
            <li key={a.id}><span>{short(a.name)}</span>
              <button aria-label={t("paper.useTheDetailsFoundIn", { name: a.name })} onClick={() => void citeBare(a)}>{t("paper.useTheDetailsFoundIn2")}</button></li>
          ))}
        </ul>
        {fileNote ? <p className="fo-muted" role="status">{fileNote}</p> : null}
      </> : null}
    </div>
  );
}

function FootnoteBar({ editor, onDone }: { editor: Editor; onDone: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const add = () => {
    if (!text.trim()) return;
    editor.chain().focus().insertContent({ type: "footnote", attrs: { id: newId("fn"), text: text.trim() } }).run();
    onDone();
  };
  return (
    <form className="fo-findbar" onSubmit={(e) => { e.preventDefault(); add(); }}>
      <input aria-label={t("paper.footnoteText")} autoFocus value={text} maxLength={4000} placeholder={t("paper.footnoteText")} onChange={(e) => setText(e.target.value)} />
      <button type="submit" disabled={!text.trim()}>{t("paper.addFootnote")}</button>
      <button type="button" className="fo-quiet" onClick={onDone}>{t("paper.cancel")}</button>
    </form>
  );
}

const CHANGE_WORD: Record<SegmentChange, string> = {
  get created() { return t("paper.written"); }, get edited() { return t("paper.edited2"); }, get moved() { return t("paper.moved2"); }, get split() { return t("paper.splitFromAnotherPassage"); },
  get merged() { return t("paper.joinedIntoThePassageBefore"); }, get deleted() { return t("paper.deleted"); },
};

export function originWords(o: ChangeOrigin): string {
  switch (o.type) {
    case "typed": return t("paper.typedInFolio");
    case "pasted_internal": return o.from === "evidence" ? t("paper.fromYourSavedEvidence") : t("paper.pastedFromAFolioPaper");
    case "pasted_external": {
      let host = "";
      try { host = o.url ? new URL(o.url).host : ""; } catch { host = ""; }
      if (o.source_id) return host ? t("paper.pastedFromCapturedHost", { host }) : t("paper.pastedFromCaptured");
      return host ? t("paper.pastedFromOutsideHost", { host }) : t("paper.pastedFromOutsideFolio");
    }
    case "ai_inserted": return t("paper.insertedFromAnAssistantSuggestion");
    case "writing_check": return t("paper.aWritingCheckSuggestionYou");
    case "thesaurus": return t("paper.synonymChosen", { word: o.word, replacement: o.replacement });
    case "run_output": return t("mathsci.origin.runOutputOf", { run: o.run_id });
    case "restored": return o.draft_at != null
      ? t("paper.recoveredTyped", { at: formatDate(new Date(o.draft_at), { hour: "2-digit", minute: "2-digit" }), revision: o.from_revision })
      : t("paper.restoredFromVersion", { revision: o.from_revision });
    case "imported": return t("insert.origin.importedPicture");
    case "combined": return o.side === "theirs"
      ? t("paper.takenFromAGroupMember")
      : o.side === "edited" ? t("paper.writtenWhileCombiningTwoCopies") : t("paper.keptFromYourCopyWhen");
  }
}

const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

function PassageHistory({ api, documentId, segment, revision }: { api: DocumentsApi; documentId: string; segment: string | null; revision: number }) {
  const t = useT();
  const [h, setH] = useState<SegmentHistory | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!segment) { setH(null); return; }
    let live = true;
    api.history(documentId, segment).then((x) => { if (live) { setH(x); setError(null); } }, (e) => { if (live) setError(failureText(e)); });
    return () => { live = false; };
  }, [api, documentId, segment, revision]);
  return (
    <aside className="fo-side" aria-label={t("paper.passageHistory")}>
      <div className="fo-label">{t("paper.passageHistory")}</div>
      {!segment ? <p className="fo-muted">{t("paper.clickAParagraphToSee")}</p>
        : error ? <p className="fo-muted">{error}</p>
        : !h || !h.versions.length ? <p className="fo-muted">{t("paper.notSavedYetItsHistory")}</p> : (<>
          {groupworkApi() ? <StoryFactsFor api={groupworkApi()!} documentId={documentId} segmentId={segment} revision={revision} /> : null}
          <ol className="fo-hist">
            {[...h.versions].reverse().map((v) => (
              <li key={`${v.revision}:${v.change}`}>
                <div className="fo-hist-head"><strong>{CHANGE_WORD[v.change]}</strong><span className="fo-muted">v{v.revision} · {when(v.at)}{v.by ? t("paper.by", { by: v.by }) : ""}</span></div>
                <div className="fo-hist-text">{v.text || <span className="fo-muted">{t("paper.empty")}</span>}</div>
                <div className="fo-ev-meta">
                  {v.change === "deleted" || v.change === "merged" ? null
                    : v.origins.length ? v.origins.map((o, i) => <span key={i} className="fo-tag" data-tone="info">{originWords(o)}</span>)
                    : <span className="fo-tag">{t("paper.originNotReported")}</span>}
                </div>
              </li>
            ))}
          </ol>
        </>)}
    </aside>
  );
}

function Versions({ api, documentId, revision, onRestore }: { api: DocumentsApi; documentId: string; revision: number; onRestore: (r: number) => void }) {
  const t = useT();
  const [list, setList] = useState<DocumentVersionSummary[]>([]);
  useEffect(() => {
    let live = true;
    api.versions(documentId).then((v) => { if (live) setList(v); }, () => {});
    return () => { live = false; };
  }, [api, documentId, revision]);
  return (
    <aside className="fo-side" aria-label={t("paper.versions")}>
      <div className="fo-label">{t("paper.versions")}</div>
      <p className="fo-muted">{t("paper.everySaveIsKeptRestoring")}</p>
      <ol className="fo-hist">
        {list.map((v) => (
          <li key={v.revision}>
            <div className="fo-hist-head"><strong>{t("paper.version", { revision: v.revision })}</strong><span className="fo-muted">{when(v.at)}</span></div>
            <div className="fo-muted">
              {t("paper.versionWords", { words: v.words })}{v.created ? t("paper.new", { created: v.created }) : ""}{v.edited ? t("paper.edited", { edited: v.edited }) : ""}{v.moved ? t("paper.moved", { moved: v.moved }) : ""}{v.deleted ? t("paper.removed", { deleted: v.deleted }) : ""}
              {v.restored_from != null ? t("paper.restoredFromVersion", { restored_from: v.restored_from }) : ""}
            </div>
            {v.revision !== revision ? <button className="fo-quiet" onClick={() => onRestore(v.revision)}>{t("paper.restoreThisVersion")}</button> : <span className="fo-muted">{t("paper.current")}</span>}
          </li>
        ))}
      </ol>
    </aside>
  );
}

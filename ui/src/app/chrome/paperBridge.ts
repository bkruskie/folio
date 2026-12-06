// The bridge between the open paper and the window's chrome (ADR-0065). The paper editor lives
// inside the page; the ribbon, the outline and the status bar live around it. While a paper is
// open its editor publishes here what the chrome needs (the editor, its settings and view, the
// panel it shows, its save state and the actions that open its bars and dialogs), and the chrome
// reads it with `usePaperChrome()`. Presentation only: nothing here saves or records anything;
// every change still goes through the editor and the core as before.
//
// `setRibbonHosted(true)` is called by the window when it draws the ribbon. A paper rendered
// without the window (tests, the component on its own) keeps its own toolbars.
import { useSyncExternalStore } from "react";
import type { Editor } from "@tiptap/react";
import type { DocumentSettings } from "../../contracts/DocumentSettings";

/** The paper's side panels (Paper.tsx). */
export type PaperPanel = "history" | "versions" | "comments" | "compare" | "writing" | "synonyms";
/** The paper's dialogs (LayoutBar.tsx). */
export type PaperDialog = "paragraph" | "page" | "styles" | "table" | "link" | "bookmark" | "xref" | "symbol" | "count" | "shortcuts";
export type PaperView = { print: boolean; zoom: number; ruler: boolean };

export interface PaperChrome {
  editor: Editor;
  documentId: string;
  name: string;
  settings: DocumentSettings;
  onSettings: (s: DocumentSettings) => Promise<void>;
  view: PaperView;
  onView: (v: PaperView) => void;
  readOnly: boolean;
  /** Read-only, but the instructor may comment and highlight (review mode, ADR-0070). */
  annotate?: boolean;
  panel: PaperPanel | null;
  setPanel: (p: PaperPanel | null) => void;
  /** Whether Folio's writing check and the thesaurus are available here. */
  writing: boolean;
  synonyms: boolean;
  /** The bars and pickers the paper draws above the page. */
  act: {
    find: () => void; cite: () => void; note: () => void; figure: () => void; comment: () => void;
    titlePage: () => void; save: () => void; dialog: (d: PaperDialog) => void; font: () => void; writingSettings: () => void;
    equation: () => void; equationInline: () => void; equationRef: () => void; code: () => void; formula: (latex: string) => void;
    /** Insert › Picture › From a file and References › Insert caption (ADR-0074). */
    picture?: () => void; caption?: () => void;
    /** Picture Format › Alt text and Credit for the selected picture (wave 16). */
    altText?: () => void; credit?: () => void;
    /** Picture Format › Crop › Crop margins… (wave 17). */
    crop?: () => void;
  };
  /** Whether a picture can be brought in from a file here (the desktop app). */
  pictureFile?: boolean;
  painter: boolean;
  applyPainter: () => void;
  /** A change the core makes to this paper on the student's behalf (a style change, a typed
   *  citation linked to its source; ADR-0067): the paper is saved first, `run` gets the revision
   *  the core must see, and the paper is read again after. */
  rewrite?: (run: (revision: number) => Promise<unknown>) => Promise<void>;
}

let current: PaperChrome | null = null;
let hosted = false;
const listeners = new Set<() => void>();
const emit = () => { for (const l of listeners) l(); };

export function publishPaper(p: PaperChrome | null): void {
  current = p;
  emit();
}
/** Withdraw only if this paper is still the one published (a newer one may have replaced it). */
export function withdrawPaper(editor: Editor): void {
  if (current?.editor === editor) publishPaper(null);
}
export const paperSnapshot = (): PaperChrome | null => current;
export function subscribePaper(l: () => void): () => void {
  listeners.add(l);
  return () => { listeners.delete(l); };
}
export const usePaperChrome = (): PaperChrome | null => useSyncExternalStore(subscribePaper, paperSnapshot, paperSnapshot);

export function setRibbonHosted(on: boolean): void {
  if (hosted === on) return;
  hosted = on;
  emit();
}
const hostedSnap = () => hosted;
/** Whether the window draws the ribbon (the paper then leaves its own toolbars out). */
export const useRibbonHosted = (): boolean => useSyncExternalStore(subscribePaper, hostedSnap, hostedSnap);

/** Where the paper puts its status line (words, pages, saved) inside the window's status bar. */
export const PAPER_STATUS_SLOT = "fo-status-paper";

// "New paper" from the File page: the paper list (Paper.tsx) answers it while it is shown.
let newPaper: (() => void) | null = null;
export function onNewPaper(fn: (() => void) | null): void { newPaper = fn; }
export function requestNewPaper(): boolean { if (!newPaper) return false; newPaper(); return true; }

/** The project's papers as the title row and the File page need them (Paper.tsx publishes). */
export interface PaperList {
  count: number;
  readOnly: boolean;
  rename: (name: string) => void;
  /** Asks first (the paper's own dialog); nothing is deleted. */
  archive: () => void;
  archived: { name: string; bringBack: () => void }[];
  /** The active papers, to switch between them from the title row. */
  list: { id: string; name: string; active: boolean }[];
  switchTo: (id: string) => void;
  create: (() => void) | null;
}
let papers: PaperList | null = null;
const paperListeners = new Set<() => void>();
export function publishPapers(p: PaperList | null): void { papers = p; for (const l of paperListeners) l(); }
const papersSnap = () => papers;
const papersSub = (l: () => void) => { paperListeners.add(l); return () => { paperListeners.delete(l); }; };
export const usePaperList = (): PaperList | null => useSyncExternalStore(papersSub, papersSnap, papersSnap);

// Changing the citation style goes through one function, so a preview dialog ("what changes")
// can be hooked in later without touching the ribbon: a hook that returns true has taken it over.
let styleHook: ((next: DocumentSettings["style"]) => boolean) | null = null;
export function setStyleChangeHook(fn: ((next: DocumentSettings["style"]) => boolean) | null): void { styleHook = fn; }
export function requestStyleChange(next: DocumentSettings["style"]): void {
  if (styleHook?.(next)) return;
  const p = current;
  if (p && p.settings.style !== next) void p.onSettings({ ...p.settings, style: next }).catch(() => {});
}

// Research › Sources opens the source manager. Until a fuller manager exists it is the Sources
// panel; the window registers what opens it.
let sourceManager: (() => void) | null = null;
export function setSourceManager(fn: (() => void) | null): void { sourceManager = fn; }
export function openSourceManager(): void { sourceManager?.(); }

// How comments are shown (ADR-0066), kept per user: in the page's margin (the default), in the
// side panel (the list), or hidden (highlights only, or nothing). Colours by author or by kind;
// the margin on the right (as Word) or the left. Presentation only: nothing here is recorded.
import { useSyncExternalStore } from "react";

export type CommentMode = "margin" | "panel" | "hidden";
export type ColourBy = "author" | "kind";
export interface CommentPrefs {
  mode: CommentMode;
  side: "right" | "left";
  colourBy: ColourBy;
  /** In hidden mode: keep the highlights on the commented words. */
  highlights: boolean;
  /** Resolved comments are shown (greyed) too. */
  resolved: boolean;
}

const KEY = "folio.comments.v1";
const DEFAULTS: CommentPrefs = { mode: "margin", side: "right", colourBy: "author", highlights: true, resolved: false };

function load(): CommentPrefs {
  try {
    const v = JSON.parse(globalThis.localStorage?.getItem(KEY) ?? "{}") as Partial<CommentPrefs>;
    return {
      mode: v.mode === "panel" || v.mode === "hidden" ? v.mode : "margin",
      side: v.side === "left" ? "left" : "right",
      colourBy: v.colourBy === "kind" ? "kind" : "author",
      highlights: v.highlights !== false,
      resolved: v.resolved === true,
    };
  } catch { return { ...DEFAULTS }; }
}

let prefs: CommentPrefs = load();
const listeners = new Set<() => void>();

export const commentPrefs = (): CommentPrefs => prefs;
export function setCommentPrefs(next: Partial<CommentPrefs>): void {
  prefs = { ...prefs, ...next };
  try { globalThis.localStorage?.setItem(KEY, JSON.stringify(prefs)); } catch { /* a convenience */ }
  for (const l of listeners) l();
}
function subscribe(l: () => void): () => void { listeners.add(l); return () => { listeners.delete(l); }; }
export const useCommentPrefs = (): CommentPrefs => useSyncExternalStore(subscribe, commentPrefs, commentPrefs);
/** For tests: back to the defaults. */
export function resetCommentPrefs(): void { prefs = { ...DEFAULTS }; for (const l of listeners) l(); }

// The comments view that is showing now (margin or panel) registers what the ribbon's Previous,
// Next and Delete act on. Null while no paper with comments is open.
export interface CommentsController {
  /** Comments in reading order that the view shows. */
  count: number;
  active: string | null;
  /** Whether the active comment is this person's (Delete withdraws it). */
  activeIsMine: boolean;
  next(): void;
  prev(): void;
  withdrawActive(): void;
}
let controller: CommentsController | null = null;
const cListeners = new Set<() => void>();
export function setCommentsController(c: CommentsController | null): void { controller = c; for (const l of cListeners) l(); }
export const commentsController = (): CommentsController | null => controller;
function cSubscribe(l: () => void): () => void { cListeners.add(l); return () => { cListeners.delete(l); }; }
export const useCommentsController = (): CommentsController | null => useSyncExternalStore(cSubscribe, commentsController, commentsController);

// The active comment (the one whose words the cursor is in, or the one chosen), shared by the
// margin, the side panel and the ribbon.
let active: string | null = null;
const aListeners = new Set<() => void>();
export const activeComment = (): string | null => active;
export function setActiveComment(id: string | null): void { if (active === id) return; active = id; for (const l of aListeners) l(); }
function aSubscribe(l: () => void): () => void { aListeners.add(l); return () => { aListeners.delete(l); }; }
export const useActiveComment = (): string | null => useSyncExternalStore(aSubscribe, activeComment, activeComment);

// Whether the canvas has room for the margin now (a narrow window has not): the paper then writes
// a new comment in the bar above the page.
let room = true;
const rListeners = new Set<() => void>();
const roomSnap = (): boolean => room;
export function setMarginRoom(on: boolean): void { if (room === on) return; room = on; for (const l of rListeners) l(); }
function rSubscribe(l: () => void): () => void { rListeners.add(l); return () => { rListeners.delete(l); }; }
export const useMarginRoom = (): boolean => useSyncExternalStore(rSubscribe, roomSnap, roomSnap);

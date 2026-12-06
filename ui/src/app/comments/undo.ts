// Undo after Delete comment, as in Word (ADR-0072). Deleting withdraws the comment in the core
// (recorded); Undo right after (Ctrl+Z, or the Undo button) puts it back with `comment.restore`
// (recorded too) — but only while the deletion is the last thing done: once the paper changes,
// Undo is the paper's again. Redo deletes it again.
import type { Editor } from "@tiptap/core";
import { Extension } from "@tiptap/core";

/** Doing a step returns the step that undoes it (null when it could not be done). */
export type Step = () => Promise<Step | null>;
interface Held { step: Step; at: number }

let pending: Held | null = null;
let undone: Held | null = null;
let lastEdit = 0;
let clock = 0;
const tick = () => { clock += 1; return clock; };

/** A comment was just deleted; `restore` puts it back. */
export function rememberDeleted(restore: Step): void {
  pending = { step: restore, at: tick() };
  undone = null;
}

/** Forget (the comments view went away, or the paper changed hands). */
export function forgetDeleted(): void { pending = null; undone = null; }

/** The paper changed: Undo belongs to the paper now. */
export function paperEdited(): void { lastEdit = tick(); }

/** Whether Undo would bring a deleted comment back. */
export function canUndoDelete(): boolean { return !!pending && pending.at > lastEdit; }

/** Undo the deletion, when it is the last thing done. True when handled. */
export function undoDelete(): boolean {
  if (!pending || pending.at <= lastEdit) return false;
  const p = pending;
  pending = null;
  void p.step().then((redo) => { if (redo) undone = { step: redo, at: tick() }; });
  return true;
}

/** Redo the deletion just undone. True when handled. */
export function redoDelete(): boolean {
  if (!undone || undone.at <= lastEdit) return false;
  const u = undone;
  undone = null;
  void u.step().then((undo) => { if (undo) pending = { step: undo, at: tick() }; });
  return true;
}

/** Ctrl+Z and Ctrl+Shift+Z / Ctrl+Y in the paper: the comment first when it was the last thing
 *  done, otherwise the paper's own history. Any change to the paper makes Undo the paper's. */
export const CommentUndo = Extension.create({
  name: "folioCommentUndo",
  priority: 1000,
  addKeyboardShortcuts() {
    return {
      "Mod-z": () => undoDelete(),
      "Mod-Shift-z": () => redoDelete(),
      "Mod-y": () => redoDelete(),
    };
  },
  onTransaction({ transaction }) {
    if (transaction.docChanged) paperEdited();
  },
});

/** Ctrl+Z when the focus is outside the paper (on a balloon, or nowhere after Delete). */
export function onUndoKey(e: KeyboardEvent, editor: Editor | null): void {
  const mod = /Mac/.test(globalThis.navigator?.platform ?? "") ? e.metaKey : e.ctrlKey;
  if (!mod || e.altKey || e.key.toLowerCase() !== "z" && e.key.toLowerCase() !== "y") return;
  const target = e.target as HTMLElement | null;
  if (target && (target.closest("input, textarea, select") || (target.isContentEditable && !editor?.view.dom.contains(target)))) return;
  if (editor && editor.view.dom.contains(target)) return; // the paper's own keymap decides
  const redo = e.key.toLowerCase() === "y" || e.shiftKey;
  if (redo ? redoDelete() : undoDelete()) e.preventDefault();
}

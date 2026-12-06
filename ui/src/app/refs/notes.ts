// Endnotes in the paper (ADR-0072). A note is the document's `footnote` atom; `kind: "endnote"`
// makes it an endnote: numbered on its own (i, ii, iii by default, as Word) and collected at the
// end of the paper. The paper draws the endnotes after its last line, each with its number (a
// widget, not part of the document); the marks in the text are CSS counters in the chosen
// format. Converting changes only the `kind` of the notes, so their words and ids stay. With
// "End of each section" (ADR-0076) each section's endnotes are drawn before its section break,
// the last section's after the paper's last line.
import { Extension, type Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { EndnotePlace } from "../../contracts/EndnotePlace";
import type { NoteSetup } from "../../contracts/NoteSetup";
import type { NumberFormat } from "../../contracts/NumberFormat";
import { newId } from "../../data/ids.ts";
import { t } from "../../i18n/index.ts";

export type NoteKind = "footnote" | "endnote";
export const NUMBER_FORMATS: NumberFormat[] = ["decimal", "lower_roman", "upper_roman", "lower_letter", "upper_letter"];
export const ENDNOTE_PLACES: EndnotePlace[] = ["before_references", "end_of_section", "end_of_document"];

export interface Notes { footnotes: NumberFormat; endnotes: NumberFormat; place: EndnotePlace }

/** The paper's note numbering, with Word's defaults where unset (as the export reads it). */
export function noteSetup(s: DocumentSettings | null | undefined): Notes {
  const n: NoteSetup = s?.layout?.notes ?? {};
  return { footnotes: n.footnote_format ?? "decimal", endnotes: n.endnote_format ?? "lower_roman", place: n.endnote_place ?? "before_references" };
}

/** Settings with the note numbering changed (unset where it is Word's default). */
export function withNotes(s: DocumentSettings, n: Notes): DocumentSettings {
  const notes: NoteSetup = {};
  if (n.footnotes !== "decimal") notes.footnote_format = n.footnotes;
  if (n.endnotes !== "lower_roman") notes.endnote_format = n.endnotes;
  if (n.place !== "before_references") notes.endnote_place = n.place;
  const layout = { page: {}, styles: {}, ...s.layout };
  if (Object.keys(notes).length) layout.notes = notes; else delete layout.notes;
  return { ...s, layout };
}

function roman(n: number): string {
  const r: [number, string][] = [[1000, "m"], [900, "cm"], [500, "d"], [400, "cd"], [100, "c"], [90, "xc"], [50, "l"], [40, "xl"], [10, "x"], [9, "ix"], [5, "v"], [4, "iv"], [1, "i"]];
  let out = "";
  for (const [v, s] of r) while (n >= v) { out += s; n -= v; }
  return out;
}
function letters(n: number): string {
  let out = "";
  while (n > 0) { n -= 1; out = String.fromCharCode(97 + (n % 26)) + out; n = Math.floor(n / 26); }
  return out;
}

/** A number written in a format, as the export writes it ("iv", "D"). */
export function formatNumber(n: number, f: NumberFormat): string {
  switch (f) {
    case "lower_roman": return roman(n);
    case "upper_roman": return roman(n).toUpperCase();
    case "lower_letter": return letters(n);
    case "upper_letter": return letters(n).toUpperCase();
    default: return String(n);
  }
}
const CSS_STYLE: Record<NumberFormat, string> = { decimal: "decimal", lower_roman: "lower-roman", upper_roman: "upper-roman", lower_letter: "lower-alpha", upper_letter: "upper-alpha" };

export const kindOf = (n: PMNode): NoteKind => (n.attrs.kind === "endnote" ? "endnote" : "footnote");

/** Every note in the paper, in order, with its position and its number among its kind. */
export function notesIn(doc: PMNode): { pos: number; node: PMNode; kind: NoteKind; n: number }[] {
  const out: { pos: number; node: PMNode; kind: NoteKind; n: number }[] = [];
  const count = { footnote: 0, endnote: 0 };
  doc.descendants((node, pos) => {
    if (node.type.name !== "footnote") return true;
    const kind = kindOf(node);
    count[kind] += 1;
    out.push({ pos, node, kind, n: count[kind] });
    return false;
  });
  return out;
}

/** Insert a note of `kind` at the cursor (after the selection). */
export function insertNote(editor: Editor, kind: NoteKind, text: string): boolean {
  const words = text.trim();
  if (!words) return false;
  const at = editor.state.selection.to;
  return editor.chain().focus().insertContentAt(at, { type: "footnote", attrs: { id: newId("fn"), text: words, kind: kind === "endnote" ? "endnote" : null } }).run();
}

/** The note the cursor is on (a selected note, or the one right before the cursor). */
export function noteAtCursor(state: EditorState): { pos: number; node: PMNode } | null {
  const sel = state.selection as EditorState["selection"] & { node?: PMNode };
  if (sel.node?.type.name === "footnote") return { pos: sel.from, node: sel.node };
  const before = state.selection.$from.nodeBefore;
  if (before?.type.name === "footnote") return { pos: state.selection.from - before.nodeSize, node: before };
  return null;
}

export type Conversion = "toEnd" | "toFoot" | "swap";

/** Convert notes (all of them, or the one at `only`): one undoable step; returns how many. */
export function convertNotes(editor: Editor, how: Conversion, only?: number): number {
  const tr = editor.state.tr;
  let n = 0;
  for (const x of notesIn(editor.state.doc)) {
    if (only != null && x.pos !== only) continue;
    const to: NoteKind | null = how === "swap" ? (x.kind === "footnote" ? "endnote" : "footnote") : how === "toEnd" ? (x.kind === "footnote" ? "endnote" : null) : (x.kind === "endnote" ? "footnote" : null);
    if (!to) continue;
    tr.setNodeAttribute(x.pos, "kind", to === "endnote" ? "endnote" : null);
    n += 1;
  }
  if (n) editor.view.dispatch(tr);
  return n;
}

/** Move to the next (1) or previous (-1) note of a kind; false when there is none that way. */
export function goToNote(editor: Editor, kind: NoteKind, dir: 1 | -1): boolean {
  const from = editor.state.selection.from;
  const list = notesIn(editor.state.doc).filter((x) => x.kind === kind);
  const hit = dir > 0 ? list.find((x) => x.pos > from) : [...list].reverse().find((x) => x.pos < from);
  if (!hit) return false;
  editor.chain().setNodeSelection(hit.pos).focus().run();
  (editor.view.nodeDOM(hit.pos) as HTMLElement | null)?.scrollIntoView?.({ block: "center" });
  return true;
}

// ---- In the paper -------------------------------------------------------------------------------

interface NotesStorage { setup: Notes }
const notesKey = new PluginKey("folioEndnotes");
const SETUP_META = "folioNotesSetup";

function notesStorage(editor: Editor): NotesStorage {
  return (editor.storage as unknown as { folioNotes: NotesStorage }).folioNotes;
}

/** Tell the paper how notes are numbered now (the settings changed). */
export function setNoteSetup(editor: Editor, setup: Notes): void {
  if (editor.isDestroyed) return;
  const s = notesStorage(editor);
  if (s.setup.footnotes === setup.footnotes && s.setup.endnotes === setup.endnotes && s.setup.place === setup.place) return;
  s.setup = setup;
  editor.view.dispatch(editor.state.tr.setMeta(SETUP_META, true).setMeta("addToHistory", false));
}

type Endnote = ReturnType<typeof notesIn>[number];

/** The endnotes grouped by section: [where the list goes, its notes], in order. With "End of
 *  each section" a list goes right before each section break that ends a section with endnotes;
 *  otherwise one list after the last line. */
export function endnoteGroups(doc: PMNode, place: EndnotePlace): { at: number; notes: Endnote[]; last: boolean }[] {
  const ends = notesIn(doc).filter((x) => x.kind === "endnote");
  if (!ends.length) return [];
  if (place !== "end_of_section") return [{ at: doc.content.size, notes: ends, last: true }];
  const breaks: number[] = [];
  doc.forEach((n, pos) => { if (n.type.name === "sectionBreak") breaks.push(pos); });
  const out: { at: number; notes: Endnote[]; last: boolean }[] = [];
  let from = 0;
  for (const b of [...breaks, doc.content.size]) {
    const notes = ends.filter((e) => e.pos >= from && e.pos < b);
    if (notes.length) out.push({ at: b, notes, last: b === doc.content.size });
    from = b;
  }
  return out;
}

function endnoteList(doc: PMNode, setup: Notes, editorRef: () => Editor | null): DecorationSet {
  const groups = endnoteGroups(doc, setup.place);
  if (!groups.length) return DecorationSet.empty;
  const hasFoot = notesIn(doc).some((x) => x.kind === "footnote");
  return DecorationSet.create(doc, groups.map((g) => {
    const ends = g.notes;
    const key = `en-${setup.endnotes}-${setup.place}-${hasFoot}-${g.at}-${ends.map((e) => `${e.pos}:${String(e.node.attrs.text)}`).join("|")}`;
    return Decoration.widget(g.at, () => {
    const box = document.createElement("section");
    box.className = g.last ? "fo-endnotes" : "fo-endnotes fo-endnotes-section";
    box.contentEditable = "false";
    box.setAttribute("aria-label", t("refs.list.label"));
    const h = document.createElement("p");
    h.className = "fo-endnotes-title";
    h.textContent = hasFoot ? t("refs.list.endnotes") : t("refs.list.notes");
    const where = document.createElement("span");
    where.className = "fo-endnotes-where";
    where.textContent = t(`refs.list.where.${setup.place}`);
    h.append(" ", where);
    box.append(h);
    const ol = document.createElement("ol");
    for (const e of ends) {
      const li = document.createElement("li");
      const label = formatNumber(e.n, setup.endnotes);
      const b = document.createElement("button");
      b.type = "button";
      b.className = "fo-endnotes-mark";
      b.textContent = `${label}.`;
      b.setAttribute("aria-label", t("refs.list.go", { label }));
      b.addEventListener("click", () => {
        const ed = editorRef();
        if (!ed || ed.isDestroyed) return;
        const at = notesIn(ed.state.doc).find((x) => x.kind === "endnote" && x.n === e.n);
        if (!at) return;
        ed.chain().setNodeSelection(at.pos).focus().run();
        (ed.view.nodeDOM(at.pos) as HTMLElement | null)?.scrollIntoView?.({ block: "center" });
      });
      const words = document.createElement("span");
      words.textContent = ` ${String(e.node.attrs.text ?? "")}`;
      li.append(b, words);
      ol.append(li);
    }
    box.append(ol);
    return box;
  }, { side: g.last ? 1 : -1, key, ignoreSelection: true });
  }));
}

export const NotesView = Extension.create<object, NotesStorage>({
  name: "folioNotes",
  addStorage: () => ({ setup: { footnotes: "decimal", endnotes: "lower_roman", place: "before_references" } }),
  addProseMirrorPlugins() {
    const editor = this.editor;
    const storage = this.storage;
    const paint = (dom: HTMLElement) => {
      dom.style.setProperty("--fo-fn-style", CSS_STYLE[storage.setup.footnotes]);
      dom.style.setProperty("--fo-en-style", CSS_STYLE[storage.setup.endnotes]);
    };
    return [new Plugin<DecorationSet>({
      key: notesKey,
      state: {
        init: (_c, state) => endnoteList(state.doc, storage.setup, () => editor),
        apply: (tr, v, _old, now) => (tr.docChanged || tr.getMeta(SETUP_META) ? endnoteList(now.doc, storage.setup, () => editor) : v),
      },
      props: { decorations(state) { return notesKey.getState(state) as DecorationSet | undefined ?? null; } },
      view: (view) => { paint(view.dom); return { update: (v) => paint(v.dom) }; },
    })];
  },
});

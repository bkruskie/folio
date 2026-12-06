// The paper's index (ADR-0072): References › Mark Entry puts an invisible `indexEntry` atom
// (term, optional subentry) after the selected words; Insert Index adds a `tableOfContents`
// block of kind "index", drawn here from the entries as they are now: alphabetical, case
// ignored, subentries under their term, and the page of each entry from the live pagination in
// print layout ("–" where there are no pages). Exports write Word's XE and INDEX fields (DOCX) or
// the index with the PDF layout's pages. ADR-0076: letter headings (A, B, C…), one or two columns
// (the index block's `letters` and `columns`), "See" cross-references (an entry's `see`) and page
// ranges where pages follow one another ("3–5").
import { Node, mergeAttributes, type Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Extension } from "@tiptap/core";
import { t } from "../../i18n/index.ts";
import { pagePosition, pagesKey, pagesState } from "../paper/pagination.ts";
import { refreshLayout } from "../paper/layoutExtensions.ts";
import { insertBlockAtCaret } from "../paper/mathcode.ts";

/** Punctuation and spaces around words (kept inside them: "C++" loses nothing, "heat." loses the
 *  full stop). */
const EDGE = /^[\s\p{P}]+|[\s\p{P}]+$/gu;

/** The selection's words as an index term: spaces collapsed, surrounding spaces and punctuation
 *  trimmed, and the characters Word's XE field cannot hold left out. */
export function cleanTerm(words: string): string {
  return words.replace(/\s+/g, " ").replace(/[:"]/g, "").replace(EDGE, "").slice(0, 200);
}

/** What the core and Word refuse in an entry (Word separates subentries with a colon). */
export function entryProblem(term: string, sub: string): string | null {
  if (!term.trim()) return t("refs.needMain");
  if (!/[\p{L}\p{N}]/u.test(term)) return t("refs.termPunctOnly");
  if (sub.trim() && !/[\p{L}\p{N}]/u.test(sub)) return t("refs.termPunctOnly");
  if (term.length > 200 || sub.length > 200) return t("refs.tooLong");
  if (/[:"]/.test(term) || /[:"]/.test(sub)) return t("refs.badChars");
  return null;
}

export const IndexEntry = Node.create({
  name: "indexEntry",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  addAttributes() {
    return {
      term: { default: "", parseHTML: (el) => el.getAttribute("data-index-entry") ?? "", renderHTML: (a) => ({ "data-index-entry": a.term }) },
      sub: { default: null, parseHTML: (el) => el.getAttribute("data-sub"), renderHTML: (a) => (a.sub ? { "data-sub": a.sub } : {}) },
      see: { default: null, parseHTML: (el) => el.getAttribute("data-see"), renderHTML: (a) => (a.see ? { "data-see": a.see } : {}) },
    };
  },
  parseHTML: () => [{ tag: "span[data-index-entry]" }],
  renderHTML({ node, HTMLAttributes }) {
    const words = node.attrs.sub ? `${String(node.attrs.term)} › ${String(node.attrs.sub)}` : String(node.attrs.term);
    const entry = node.attrs.see ? `${words} (${t("refs.seeWord")} ${String(node.attrs.see)})` : words;
    return ["span", mergeAttributes(HTMLAttributes, { class: "fo-xe", title: t("refs.entryLabel", { entry }), role: "note", "aria-label": t("refs.entryLabel", { entry }) })];
  },
  renderText: () => "",
});

export interface IndexLine { term: string; sub: string | null; positions: number[]; see: string[] }

/** The index as the export builds it: alphabetical (case ignored), each term then its subentries. */
export function indexLines(doc: PMNode): IndexLine[] {
  const key = (s: string) => s.trim().toLowerCase();
  const by = new Map<string, IndexLine>();
  doc.descendants((n, pos) => {
    if (n.type.name !== "indexEntry") return true;
    const term = String(n.attrs.term ?? "").trim();
    if (!term) return false;
    const sub = typeof n.attrs.sub === "string" && n.attrs.sub.trim() ? n.attrs.sub.trim() : null;
    const see = typeof n.attrs.see === "string" && n.attrs.see.trim() ? n.attrs.see.trim() : null;
    const mainKey = `${key(term)}\u0000`;
    if (!by.has(mainKey)) by.set(mainKey, { term, sub: null, positions: [], see: [] });
    let line = by.get(mainKey)!;
    if (sub) {
      const k = `${key(term)}\u0000${key(sub)}`;
      if (!by.has(k)) by.set(k, { term, sub, positions: [], see: [] });
      line = by.get(k)!;
    }
    // A "See" entry points at another term instead of its page (Word's XE \t).
    if (see) { if (!line.see.some((x) => x.toLowerCase() === see.toLowerCase())) line.see.push(see); }
    else line.positions.push(pos);
    return false;
  });
  // The same order as the export's (byte order of the lower-cased words).
  return [...by.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)).map(([, v]) => v);
}

/** The printed page of each position, from the live pagination (null in web layout). */
export function pagesOf(editor: Editor, positions: number[]): string[] | null {
  const st = pagesState(editor.state);
  if (!st?.on || !st.starts.length) return null;
  const starts = st.starts.map((s, i) => ({ at: i === 0 ? 0 : pagePosition(editor.state.doc, s), number: s.number })).filter((s) => s.at != null) as { at: number; number: string }[];
  const out: string[] = [];
  for (const p of positions) {
    let page = starts[0]?.number ?? "1";
    for (const s of starts) if (s.at <= p) page = s.number;
    if (!out.includes(page)) out.push(page);
  }
  return out;
}

/** Pages as the index prints them: consecutive numbers as a range ("3–5"), as the export does. */
export function pageRanges(pages: string[]): string[] {
  const out: string[] = [];
  for (let i = 0; i < pages.length; i++) {
    let j = i;
    if (/^\d+$/.test(pages[i]!)) {
      while (j + 1 < pages.length && /^\d+$/.test(pages[j + 1]!) && Number(pages[j + 1]) === Number(pages[j]) + 1) j++;
    }
    out.push(j > i ? `${pages[i]}\u2013${pages[j]}` : pages[i]!);
    i = j;
  }
  return out;
}

/** The letter a term files under (capital, no accent; digits and symbols under "#"), as the export. */
export function indexLetter(term: string): string {
  const c = term.trim().charAt(0);
  if (!/\p{L}/u.test(c)) return "#";
  return c.normalize("NFD").replace(/\p{M}/gu, "").toUpperCase();
}

/** An index line's words: term or subentry, pages, and "See" references ("Energy. See Light"). */
export function indexLineText(l: IndexLine, pages: string[] | null, spanish = false): string {
  const words = l.sub ?? l.term;
  let out = pages == null ? (l.positions.length ? `${words}, –` : words) : pages.length ? `${words}, ${pageRanges(pages).join(", ")}` : words;
  // The paper's own words, as its exports print them ("Véase" in a Spanish paper).
  const see = spanish ? (l.positions.length ? "Véase también" : "Véase") : (l.positions.length ? "See also" : "See");
  if (l.see.length) out += `. ${see} ${l.see.join("; ")}`;
  return out;
}

/** Draw an index block (called by the contents-list node view for kind "index"). */
export function paintIndex(dom: HTMLElement, editor: Editor, node: PMNode): void {
  dom.setAttribute("aria-label", t("refs.group.index"));
  dom.classList.add("fo-index");
  dom.setAttribute("data-columns", String(node.attrs.columns === 2 ? 2 : 1));
  dom.replaceChildren();
  // The paper's own words (it is written in English, as its exports are).
  const title = node.attrs.title ?? "Index";
  if (title) { const h = document.createElement("p"); h.className = "fo-toc-title"; h.textContent = String(title); dom.append(h); }
  const lines = indexLines(editor.state.doc);
  if (!lines.length) { const e = document.createElement("p"); e.className = "fo-toc-entry fo-muted"; e.textContent = "No index entries yet."; dom.append(e); return; }
  // The paper's language (its element's lang; not there yet while the editor first mounts).
  let spanish = false;
  try { spanish = (editor.view.dom.getAttribute("lang") ?? "").toLowerCase().startsWith("es"); } catch { /* not mounted yet */ }
  const body = document.createElement("div");
  body.className = "fo-index-body";
  let letter: string | null = null;
  for (const l of lines) {
    if (node.attrs.letters === true && !l.sub && indexLetter(l.term) !== letter) {
      letter = indexLetter(l.term);
      const h = document.createElement("p");
      h.className = "fo-toc-entry fo-index-entry fo-index-letter"; // aligned with the entries
      h.textContent = letter;
      body.append(h);
    }
    const p = document.createElement("p");
    p.className = "fo-toc-entry fo-index-entry";
    if (l.sub) p.setAttribute("data-sub", "");
    const pages = l.positions.length ? pagesOf(editor, l.positions) : [];
    p.textContent = indexLineText(l, pages, spanish);
    body.append(p);
  }
  dom.append(body);
}

/** The selection without the spaces and punctuation around its words: the range the entry
 *  follows (Word's XE goes right after the words, not after a trailing full stop). */
export function trimmedSelection(doc: PMNode, from: number, to: number): { from: number; to: number; words: string } {
  const $f = doc.resolve(from);
  const $t = doc.resolve(to);
  if (!$f.sameParent($t) || !$f.parent.isTextblock) return { from, to, words: doc.textBetween(from, to, " ") };
  // One character per position (an inline atom is one position), so offsets map straight back.
  const text = $f.parent.textBetween($f.parentOffset, $t.parentOffset, undefined, "\uFFFC");
  const lead = /^[\s\p{P}\uFFFC]*/u.exec(text)?.[0].length ?? 0;
  const trail = /[\s\p{P}\uFFFC]*$/u.exec(text.slice(lead))?.[0].length ?? 0;
  const a = from + lead;
  const b = Math.max(a, to - trail);
  return { from: a, to: b, words: text.slice(lead, text.length - trail).replace(/\uFFFC/g, "") };
}

const WORDCHAR = /[\p{L}\p{N}]/u;

/** Mark the selected words (or `all` places with the same words, in capitals or not, as whole
 *  words) as an index entry. The entry goes right after the words, as Word's XE field does; every
 *  entry keeps the term as the student typed it. Returns how many were marked. */
export function markEntry(editor: Editor, term: string, sub: string | null, all: boolean, see: string | null = null): number {
  const { from, to } = editor.state.selection;
  if (from === to) return 0;
  const attrs = { term: term.trim(), sub: sub?.trim() ? sub.trim() : null, see: see?.trim() ? see.trim() : null };
  const type = editor.schema.nodes.indexEntry;
  if (!type) return 0;
  const sel = trimmedSelection(editor.state.doc, from, to);
  const here = sel.to > sel.from ? sel.to : to;
  let ends = [here];
  if (all) {
    const words = sel.words.trim();
    const needle = words.toLowerCase();
    ends = [];
    if (needle) {
      editor.state.doc.descendants((n, pos) => {
        if (!n.isText || !n.text) return true;
        // Case ignored where lower-casing keeps every offset (it does for nearly all text).
        const lower = n.text.toLowerCase();
        const hay = lower.length === n.text.length ? lower : n.text;
        const find = lower.length === n.text.length ? needle : words;
        for (let i = hay.indexOf(find); i >= 0; i = hay.indexOf(find, i + find.length)) {
          const before = n.text[i - 1] ?? "";
          const after = n.text[i + find.length] ?? "";
          if (WORDCHAR.test(before) || WORDCHAR.test(after)) continue;
          ends.push(pos + i + find.length);
        }
        return false;
      });
    }
    if (!ends.includes(here)) ends.push(here);
  }
  const tr = editor.state.tr;
  for (const at of [...new Set(ends)].sort((a, b) => b - a)) tr.insert(at, type.create(attrs));
  editor.view.dispatch(tr.scrollIntoView());
  editor.commands.focus();
  return new Set(ends).size;
}

export interface IndexLook { columns: 1 | 2; letters: boolean }

/** Insert an index at the caret, set out as asked (Word's Index dialog). */
export function insertIndex(editor: Editor, look: IndexLook = { columns: 1, letters: false }): void {
  insertBlockAtCaret(editor, "tableOfContents", { kind: "index", levels: 3, title: null, columns: look.columns === 2 ? 2 : null, letters: look.letters ? true : null });
}

/** How the paper's (first) index is set out, or null when it has none. */
export function indexLook(doc: PMNode): IndexLook | null {
  let look: IndexLook | null = null;
  doc.descendants((n) => {
    if (look) return false;
    if (n.type.name === "tableOfContents" && n.attrs.kind === "index") look = { columns: n.attrs.columns === 2 ? 2 : 1, letters: n.attrs.letters === true };
    return !look;
  });
  return look;
}

/** Set out every index of the paper as asked (one undoable step); returns how many changed. */
export function setIndexLook(editor: Editor, look: IndexLook): number {
  const tr = editor.state.tr;
  let n = 0;
  editor.state.doc.descendants((node, pos) => {
    if (node.type.name !== "tableOfContents" || node.attrs.kind !== "index") return true;
    tr.setNodeMarkup(pos, undefined, { ...node.attrs, columns: look.columns === 2 ? 2 : null, letters: look.letters ? true : null });
    n += 1;
    return false;
  });
  if (n) editor.view.dispatch(tr);
  return n;
}

/** What the core refuses in a "See" cross-reference (it names another entry). */
export function seeProblem(see: string): string | null {
  if (!/[\p{L}\p{N}]/u.test(see)) return t("refs.seeNeeded");
  if (see.length > 200) return t("refs.tooLong");
  if (see.includes('"')) return t("refs.seeQuote");
  return null;
}

export function hasIndex(doc: PMNode): boolean {
  let found = false;
  doc.descendants((n) => { if (found) return false; if (n.type.name === "tableOfContents" && n.attrs.kind === "index") found = true; return !found; });
  return found;
}

/** Redraw the index when new pages arrive (contents lists redraw on every change already). */
export const IndexRefresh = Extension.create({
  name: "folioIndexRefresh",
  onTransaction({ transaction }) {
    if (transaction.getMeta(pagesKey)) refreshLayout(this.editor);
  },
});

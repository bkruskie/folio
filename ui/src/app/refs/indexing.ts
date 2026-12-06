// The paper's index (ADR-0072): References › Mark Entry puts an invisible `indexEntry` atom
// (term, optional subentry) after the selected words; Insert Index adds a `tableOfContents`
// block of kind "index", drawn here from the entries as they are now: alphabetical, case
// ignored, subentries under their term, and the page of each entry from the live pagination in
// print layout ("–" where there are no pages). Exports write Word's XE and INDEX fields (DOCX) or
// the index with the PDF layout's pages.
import { Node, mergeAttributes, type Editor } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Extension } from "@tiptap/core";
import { t } from "../../i18n/index.ts";
import { pagePosition, pagesKey, pagesState } from "../paper/pagination.ts";
import { refreshLayout } from "../paper/layoutExtensions.ts";
import { insertBlockAtCaret } from "../paper/mathcode.ts";

/** What the core and Word refuse in an entry (Word separates subentries with a colon). */
export function entryProblem(term: string, sub: string): string | null {
  if (!term.trim()) return t("refs.needMain");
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
    };
  },
  parseHTML: () => [{ tag: "span[data-index-entry]" }],
  renderHTML({ node, HTMLAttributes }) {
    const entry = node.attrs.sub ? `${String(node.attrs.term)} › ${String(node.attrs.sub)}` : String(node.attrs.term);
    return ["span", mergeAttributes(HTMLAttributes, { class: "fo-xe", title: t("refs.entryLabel", { entry }), role: "note", "aria-label": t("refs.entryLabel", { entry }) })];
  },
  renderText: () => "",
});

export interface IndexLine { term: string; sub: string | null; positions: number[] }

/** The index as the export builds it: alphabetical (case ignored), each term then its subentries. */
export function indexLines(doc: PMNode): IndexLine[] {
  const key = (s: string) => s.trim().toLowerCase();
  const by = new Map<string, IndexLine>();
  doc.descendants((n, pos) => {
    if (n.type.name !== "indexEntry") return true;
    const term = String(n.attrs.term ?? "").trim();
    if (!term) return false;
    const sub = typeof n.attrs.sub === "string" && n.attrs.sub.trim() ? n.attrs.sub.trim() : null;
    const mainKey = `${key(term)}\u0000`;
    if (!by.has(mainKey)) by.set(mainKey, { term, sub: null, positions: [] });
    if (!sub) by.get(mainKey)!.positions.push(pos);
    else {
      const k = `${key(term)}\u0000${key(sub)}`;
      if (!by.has(k)) by.set(k, { term, sub, positions: [] });
      by.get(k)!.positions.push(pos);
    }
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

/** Draw an index block (called by the contents-list node view for kind "index"). */
export function paintIndex(dom: HTMLElement, editor: Editor, node: PMNode): void {
  dom.setAttribute("aria-label", t("refs.group.index"));
  dom.classList.add("fo-index");
  dom.replaceChildren();
  // The paper's own words (it is written in English, as its exports are).
  const title = node.attrs.title ?? "Index";
  if (title) { const h = document.createElement("p"); h.className = "fo-toc-title"; h.textContent = String(title); dom.append(h); }
  const lines = indexLines(editor.state.doc);
  if (!lines.length) { const e = document.createElement("p"); e.className = "fo-toc-entry fo-muted"; e.textContent = "No index entries yet."; dom.append(e); return; }
  for (const l of lines) {
    const p = document.createElement("p");
    p.className = "fo-toc-entry fo-index-entry";
    if (l.sub) p.setAttribute("data-sub", "");
    const pages = l.positions.length ? pagesOf(editor, l.positions) : [];
    const words = l.sub ?? l.term;
    p.textContent = pages == null ? `${words}, –` : pages.length ? `${words}, ${pages.join(", ")}` : words;
    dom.append(p);
  }
}

/** Mark the selected words (or `all` places with exactly these words) as an index entry. The
 *  entry goes right after the words, as Word's XE field does. Returns how many were marked. */
export function markEntry(editor: Editor, term: string, sub: string | null, all: boolean): number {
  const { from, to } = editor.state.selection;
  if (from === to) return 0;
  const attrs = { term: term.trim(), sub: sub?.trim() ? sub.trim() : null };
  const type = editor.schema.nodes.indexEntry;
  if (!type) return 0;
  let ends = [to];
  if (all) {
    const words = editor.state.doc.textBetween(from, to, " ");
    ends = [];
    if (words) {
      editor.state.doc.descendants((n, pos) => {
        if (!n.isText || !n.text) return true;
        for (let i = n.text.indexOf(words); i >= 0; i = n.text.indexOf(words, i + words.length)) ends.push(pos + i + words.length);
        return false;
      });
    }
    if (!ends.includes(to)) ends.push(to);
  }
  const tr = editor.state.tr;
  for (const at of [...new Set(ends)].sort((a, b) => b - a)) tr.insert(at, type.create(attrs));
  editor.view.dispatch(tr.scrollIntoView());
  editor.commands.focus();
  return new Set(ends).size;
}

export function insertIndex(editor: Editor): void {
  insertBlockAtCaret(editor, "tableOfContents", { kind: "index", levels: 3, title: null });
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

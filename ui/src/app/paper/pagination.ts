// Live pagination in the print layout (ADR-0055): the core lays the paper out exactly as the PDF
// export does (a moment after typing stops) and says where each page begins: the passage and how
// far into its printed text. The editor draws a page boundary there, with the page number as it
// will print. Fonts in the window and in the PDF differ slightly, so a boundary inside a passage
// is placed at the nearest word: close, not exact, and said so. Multi-column sections are drawn
// as columns: the paper is a column container, and every block of a section with fewer columns
// spans them all (CSS `column-span: all`).
import { Extension } from "@tiptap/core";
import type { Editor } from "@tiptap/react";
import type { Node as PMNode } from "@tiptap/pm/model";
import { Plugin, PluginKey, type EditorState } from "@tiptap/pm/state";
import { Decoration, DecorationSet } from "@tiptap/pm/view";
import { useEffect, useRef, useState } from "react";
import type { PageLayout } from "../../contracts/PageLayout";
import type { PageStartView } from "../../contracts/PageStartView";
import { blockText } from "../writing/writingText.ts";
import { t } from "../../i18n/index.ts";

/** `columns`: the page setup's columns (sections may change them). */
export interface PagesState { starts: PageStartView[]; on: boolean; columns: number }
export const pagesKey = new PluginKey<PagesState>("folioPages");

/** Where a page start falls in the document, or null when its passage is not in the editor. */
export function pagePosition(doc: PMNode, s: PageStartView): number | null {
  if (!s.segment_id) return null;
  let found: { pos: number; node: PMNode } | null = null;
  doc.descendants((n, pos) => {
    if (found) return false;
    if (n.attrs.segmentId === s.segment_id) { found = { pos, node: n }; return false; }
    return true;
  });
  if (!found) return null;
  const { pos, node } = found as { pos: number; node: PMNode };
  if (s.after) return pos + node.nodeSize;
  if (!node.isTextblock || s.at <= 0) return pos;
  const text = blockText(node);
  let off = Math.round(Math.min(1, s.at) * text.length);
  // The nearest word start at or after that character (pages begin at a word).
  while (off > 0 && off < text.length && text[off - 1] !== " " && text[off - 1] !== "\n") off += 1;
  if (off >= text.length) return pos + node.nodeSize;
  return pos + 1 + off;
}

/** The columns of each top-level block's section, from the page setup and section breaks. */
export function sectionColumns(doc: PMNode, pageColumns: number): number[] {
  const out: number[] = [];
  let cur = Math.max(1, Math.min(3, pageColumns || 1));
  doc.forEach((n) => {
    if (n.type.name === "sectionBreak") {
      out.push(cur);
      const c = (n.attrs.setup as { columns?: number } | null)?.columns;
      if (c) cur = Math.max(1, Math.min(3, c));
      return;
    }
    out.push(cur);
  });
  return out;
}

function decorations(state: EditorState, st: PagesState): DecorationSet {
  const decos: Decoration[] = [];
  const cols = sectionColumns(state.doc, st.columns);
  const max = Math.max(...cols, 1);
  if (max > 1) {
    let i = 0;
    state.doc.forEach((n, pos) => {
      // Blocks of a section with fewer columns than the paper's widest span all of them; a
      // section break always does.
      if (n.type.name === "sectionBreak" || (cols[i] ?? 1) < max) decos.push(Decoration.node(pos, pos + n.nodeSize, { class: "fo-colspan" }));
      i += 1;
    });
  }
  if (st.on) {
    st.starts.forEach((s, k) => {
      if (k === 0) return;
      const at = pagePosition(state.doc, s);
      if (at == null) return;
      const inside = state.doc.resolve(at).parent.isTextblock;
      decos.push(Decoration.widget(at, () => {
        const el = document.createElement(inside ? "span" : "div");
        el.className = "fo-pageline";
        el.setAttribute("aria-hidden", "true");
        el.setAttribute("data-page", s.number);
        el.contentEditable = "false";
        el.textContent = t("paper.pageLabel", { number: s.number });
        return el;
      }, { side: -1, key: `page-${k}-${s.number}-${at}`, ignoreSelection: true }));
    });
  }
  return DecorationSet.create(state.doc, decos);
}

type Held = PagesState & { decos: DecorationSet };

// Decorations are worked out when new pages arrive or blocks are added or removed, and only
// mapped through ordinary typing: typing in a long paper stays as cheap as without pages.
const heldKey = new PluginKey<Held>("folioPagesDecos");

export const LivePages = Extension.create({
  name: "livePages",
  addProseMirrorPlugins() {
    return [new Plugin<Held>({
      key: heldKey,
      state: {
        init: () => ({ starts: [], on: false, columns: 1, decos: DecorationSet.empty }),
        apply: (tr, v, old, now) => {
          const m = tr.getMeta(pagesKey) as Partial<PagesState> | undefined;
          if (m) {
            const st = { starts: Array.isArray(m.starts) ? m.starts : [], on: !!m.on, columns: m.columns ?? 1 };
            return { ...st, decos: decorations(now, st) };
          }
          if (!tr.docChanged) return v;
          if (tr.doc.childCount !== old.doc.childCount) return { ...v, decos: decorations(now, v) };
          return { ...v, decos: v.decos.map(tr.mapping, tr.doc) };
        },
      },
      props: { decorations(state) { return heldKey.getState(state)?.decos ?? null; } },
    })];
  },
});

/** What the editor last drew (tests). */
export function pagesState(state: EditorState): PagesState | undefined {
  return heldKey.getState(state);
}

export type PagesFetch = (documentId: string, body: unknown) => Promise<PageLayout>;

/** Ask the core for the pages a moment after typing stops (longer for long papers) and draw
 *  them; `on` is the print layout. Returns the page count and whether it is up to date. */
export function useLivePages(editor: Editor | null, fetch: PagesFetch | undefined, documentId: string, on: boolean, columns: number) {
  const [pages, setPages] = useState<{ count: number; fresh: boolean } | null>(null);
  const gen = useRef(0);
  const wait = useRef(800);
  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    const publish = (starts: PageStartView[]) => {
      if (editor.isDestroyed) return;
      editor.view.dispatch(editor.state.tr.setMeta(pagesKey, { starts, on: on && !!fetch, columns }).setMeta("addToHistory", false));
    };
    const prev = pagesState(editor.state);
    publish(prev?.starts ?? []);
    if (!fetch || !on) { setPages(null); return; }
    let timer: ReturnType<typeof setTimeout> | null = null;
    const run = async () => {
      const g = ++gen.current;
      try {
        const r = await fetch(documentId, editor.getJSON());
        if (g !== gen.current) return;
        wait.current = Math.min(5000, 800 + r.elapsed_ms * 2);
        const starts = Array.isArray(r?.pages) ? r.pages : [];
        publish(starts);
        setPages({ count: starts.length, fresh: true });
      } catch { if (g === gen.current) setPages((p) => (p ? { ...p, fresh: false } : null)); }
    };
    const changed = (p: { transaction: { docChanged: boolean } }) => {
      if (!p.transaction.docChanged) return;
      setPages((x) => (x ? { ...x, fresh: false } : x));
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => void run(), wait.current);
    };
    editor.on("update", changed);
    void run();
    return () => { editor.off("update", changed); if (timer) clearTimeout(timer); gen.current += 1; };
  }, [editor, fetch, documentId, on, columns]);
  return pages;
}

/** The page shown on screen, as Word's status bar counts it: the page under the middle of the
 *  paper's scrolling area (1 + the page boundaries above that line), not the cursor's page. */
export function viewportPage(dom: HTMLElement): number {
  let box: HTMLElement | null = dom.parentElement;
  while (box && !/(auto|scroll)/.test(getComputedStyle(box).overflowY)) box = box.parentElement;
  const r = box ? box.getBoundingClientRect() : { top: 0, bottom: window.innerHeight };
  const mid = (r.top + r.bottom) / 2;
  let n = 1;
  for (const el of dom.querySelectorAll<HTMLElement>(".fo-pageline")) if (el.getBoundingClientRect().top <= mid) n += 1;
  return n;
}

/** `viewportPage`, kept up to date as the paper scrolls, the window resizes or pages are redrawn;
 *  null while pages are not shown. */
export function useViewportPage(editor: Editor | null, on: boolean): number | null {
  const [page, setPage] = useState<number | null>(null);
  useEffect(() => {
    if (!editor || editor.isDestroyed || !on) { setPage(null); return; }
    let frame = 0;
    const measure = () => {
      frame = 0;
      if (editor.isDestroyed) return;
      let dom: HTMLElement | null = null;
      try { dom = editor.view.dom as HTMLElement; } catch { dom = null; }
      if (dom?.isConnected) setPage(viewportPage(dom));
    };
    const later = () => { if (!frame) frame = requestAnimationFrame(measure); };
    document.addEventListener("scroll", later, { capture: true, passive: true });
    window.addEventListener("resize", later);
    editor.on("transaction", later);
    measure();
    return () => {
      document.removeEventListener("scroll", later, { capture: true });
      window.removeEventListener("resize", later);
      editor.off("transaction", later);
      if (frame) cancelAnimationFrame(frame);
    };
  }, [editor, on]);
  return page;
}

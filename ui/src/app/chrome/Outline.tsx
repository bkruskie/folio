// The paper's outline, as in Docs (ADR-0065): a small button at the left edge of the canvas shows
// the headings of the open paper; choosing one moves the cursor there. It sits on the canvas,
// beside the page, and never takes the page's room. Presentation only.
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ListTree, X } from "lucide-react";
import type { Editor } from "@tiptap/react";
import { useRovingFocus } from "../../components/guide.tsx";
import { usePaperChrome } from "./paperBridge.ts";
import { RS } from "./ribbonStrings.ts";

let open = false;
const listeners = new Set<() => void>();
export function setOutlineOpen(on: boolean): void { open = on; for (const l of listeners) l(); }
export const outlineOpen = (): boolean => open;
const sub = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };
export const useOutlineOpen = () => useSyncExternalStore(sub, outlineOpen, outlineOpen);

export interface Heading { level: number; text: string; pos: number }
export function headingsOf(editor: Editor): Heading[] {
  const out: Heading[] = [];
  editor.state.doc.descendants((n, pos) => {
    if (n.type.name === "heading") { out.push({ level: Number(n.attrs.level) || 1, text: n.textContent.trim(), pos }); return false; }
    return n.isBlock && n.type.name !== "paragraph";
  });
  return out;
}

export function Outline() {
  const paper = usePaperChrome();
  const shown = useOutlineOpen();
  const [items, setItems] = useState<Heading[]>([]);
  const list = useRef<HTMLUListElement>(null);
  const keys = useRovingFocus(list, ".fo-outline-item");
  const editor = paper?.editor;
  useEffect(() => {
    if (!editor || !shown) return;
    const read = () => setItems(headingsOf(editor));
    read();
    editor.on("update", read);
    return () => { editor.off("update", read); };
  }, [editor, shown]);
  if (!paper) return null;
  const go = (h: Heading) => {
    const ed = paper.editor;
    ed.chain().setTextSelection(h.pos + 1).focus().run();
    const dom = ed.view.nodeDOM(h.pos) as HTMLElement | null;
    dom?.scrollIntoView?.({ block: "start" });
  };
  return (
    <div className="fo-outline" data-open={shown || undefined}>
      <button type="button" className="fo-iconbtn fo-outline-toggle" aria-expanded={shown} {...(shown ? { "aria-controls": "fo-outline-list" } : {})}
        aria-label={shown ? RS.outline.hide : RS.outline.show} data-tip={shown ? RS.outline.hide : RS.outline.show}
        onClick={() => setOutlineOpen(!shown)}>
        {shown ? <X size={16} aria-hidden="true" focusable="false" /> : <ListTree size={16} aria-hidden="true" focusable="false" />}
      </button>
      {shown ? (
        <nav className="fo-outline-panel" aria-label={RS.outline.title}
          onKeyDown={(e) => { if (e.key === "Escape") { e.preventDefault(); setOutlineOpen(false); (e.currentTarget.previousElementSibling as HTMLElement | null)?.focus(); } }}>
          <div className="fo-label">{RS.outline.title}</div>
          {items.filter((h) => h.text).length ? (
            <ul id="fo-outline-list" ref={list} onKeyDown={keys}>
              {items.filter((h) => h.text).map((h) => (
                <li key={h.pos}>
                  <button type="button" className="fo-outline-item" data-level={Math.min(h.level, 4)} onClick={() => go(h)}>{h.text}</button>
                </li>
              ))}
            </ul>
          ) : <p id="fo-outline-list" className="fo-muted">{RS.outline.empty}</p>}
        </nav>
      ) : null}
    </div>
  );
}

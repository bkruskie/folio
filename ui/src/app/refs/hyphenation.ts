// Layout › Hyphenation (ADR-0072): None or Automatic for the paper (its layout's `hyphenation`),
// and a paragraph's own "Don't hyphenate" (`noHyphen`). The paper hyphenates with CSS `hyphens`
// in the paper's language (the element's `lang`: en-US, en-GB or en), so what is on screen is
// what Word's automatic hyphenation and a web page do; the PDF export does not hyphenate.
import { Extension, type Editor } from "@tiptap/core";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { Hyphenation } from "../../contracts/Hyphenation";

const TEXT_BLOCKS = ["paragraph", "heading", "caption"];

export function hyphenationOf(s: DocumentSettings | null | undefined): Hyphenation {
  return s?.layout?.hyphenation ?? "none";
}

/** Settings with the paper's hyphenation changed (unset when None, the default). */
export function withHyphenation(s: DocumentSettings, h: Hyphenation): DocumentSettings {
  const layout = { page: {}, styles: {}, ...s.layout };
  if (h === "automatic") layout.hyphenation = h; else delete layout.hyphenation;
  return { ...s, layout };
}

/** The `lang` the paper is hyphenated in, from its dialect (Review › Language). */
export function paperLang(dialect: string | null | undefined): string {
  return dialect === "uk" ? "en-GB" : dialect === "us" ? "en-US" : "en";
}

/** Show the paper's hyphenation in the editor. */
export function applyHyphenation(editor: Editor, h: Hyphenation, lang: string): void {
  if (editor.isDestroyed) return;
  const dom = editor.view.dom as HTMLElement;
  dom.setAttribute("data-hyphenate", h);
  dom.setAttribute("lang", lang);
}

/** Whether the paragraph the cursor is in refuses hyphenation. */
export function paragraphRefuses(editor: Editor): boolean {
  return editor.state.selection.$from.parent.attrs.noHyphen === true;
}

/** Toggle "Don't hyphenate" on the paragraphs of the selection; returns the new value. */
export function toggleParagraphHyphenation(editor: Editor): boolean {
  const on = !paragraphRefuses(editor);
  const { from, to } = editor.state.selection;
  const tr = editor.state.tr;
  editor.state.doc.nodesBetween(from, Math.max(from, to), (n, pos) => {
    if (!n.isTextblock) return true;
    if (TEXT_BLOCKS.includes(n.type.name)) tr.setNodeAttribute(pos, "noHyphen", on ? true : null);
    return false;
  });
  editor.view.dispatch(tr);
  return on;
}

/** The paragraph attribute and its look (`data-nohyphen`). */
export const HyphenationAttrs = Extension.create({
  name: "folioHyphenation",
  addGlobalAttributes() {
    return [{
      types: TEXT_BLOCKS,
      attributes: {
        noHyphen: {
          default: null,
          keepOnSplit: true,
          parseHTML: (el: HTMLElement) => (el.hasAttribute("data-nohyphen") ? true : null),
          renderHTML: (a: Record<string, unknown>) => (a.noHyphen ? { "data-nohyphen": "" } : {}),
        },
      },
    }];
  },
});

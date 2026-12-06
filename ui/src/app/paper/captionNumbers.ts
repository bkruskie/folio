// Caption numbering (References › Insert caption › Numbering, wave 17), as Word's: per label
// (figure, table, listing) the number can include the chapter, the count of Heading 1 headings
// before it, with "-" or "." between ("Figure 2-3"), starting again at 1 after each Heading 1.
// Kept in the paper's layout settings (`layout.captions`); the core and every export number
// the same way (`csm::layout::CaptionCounter`), so labels, cross-references and the lists of
// figures, tables and listings agree on screen and on paper.
import type { Node as PMNode } from "@tiptap/pm/model";
import type { CaptionSetup } from "../../contracts/CaptionSetup";
import type { ChapterSeparator } from "../../contracts/ChapterSeparator";
import type { DocumentSettings } from "../../contracts/DocumentSettings";

export type NumberedKind = "figure" | "table" | "listing";
export const NUMBERED_KINDS: NumberedKind[] = ["figure", "table", "listing"];
export const SEPARATORS: ChapterSeparator[] = ["hyphen", "period"];

export interface CaptionNumber { chapter: number | null; separator: ChapterSeparator | null; n: number }

/** The paper's caption numbering (unset: 1, 2, 3 for every label). */
export function captionSetup(s: DocumentSettings | null | undefined): CaptionSetup {
  return s?.layout?.captions ?? {};
}

/** Settings with one label's numbering changed (`null`: 1, 2, 3 without the chapter). */
export function withCaptionNumbering(s: DocumentSettings, kind: NumberedKind, separator: ChapterSeparator | null): DocumentSettings {
  const captions: CaptionSetup = { ...captionSetup(s) };
  if (separator) captions[kind] = separator; else delete captions[kind];
  const layout = { page: {}, styles: {}, ...s.layout };
  if (Object.keys(captions).length) layout.captions = captions; else delete layout.captions;
  return { ...s, layout };
}

/** What a node is numbered as: pictures and charts are figures, every table is counted (only
 *  titled ones print a label), and code blocks with a caption are listings. */
export function numberedKind(n: PMNode): NumberedKind | null {
  const ty = n.type.name;
  if (ty === "image" || ty === "chart") return "figure";
  if (ty === "table") return "table";
  if (ty === "codeBlock" && ((n.attrs.caption as string | null) ?? "").trim()) return "listing";
  return null;
}

/** Every numbered object's number, by position, in the order of the paper. */
export function captionNumbers(doc: PMNode, setup: CaptionSetup = {}, include: number | null = null): Map<number, CaptionNumber> {
  const out = new Map<number, CaptionNumber>();
  let chapter = 0;
  const count: Record<NumberedKind, number> = { figure: 0, table: 0, listing: 0 };
  doc.descendants((n, pos) => {
    if (n.type.name === "heading") {
      if (n.attrs.level === 1) {
        chapter += 1;
        for (const k of NUMBERED_KINDS) if (setup[k]) count[k] = 0;
      }
      return false;
    }
    // `include`: a code block about to get its first caption is numbered where it stands.
    const k = numberedKind(n) ?? (pos === include && n.type.name === "codeBlock" ? "listing" : null);
    if (k) {
      count[k] += 1;
      const sep = setup[k] ?? null;
      out.set(pos, { chapter: sep ? chapter : null, separator: sep, n: count[k] });
      // A table's cells hold no numbered objects of their own here; a code block has no children.
      return k === "table";
    }
    return true;
  });
  return out;
}

/** The number as written: "3", "2-3" or "2.3" (`place` writes the place: Roman for IEEE tables). */
export function numberText(c: CaptionNumber, place: (n: number) => string = String): string {
  return c.chapter != null && c.separator ? `${c.chapter}${c.separator === "hyphen" ? "-" : "."}${place(c.n)}` : place(c.n);
}

/** The number of the object at `pos` (or 1 when it is not numbered). */
export function numberAt(doc: PMNode, pos: number, setup: CaptionSetup = {}): CaptionNumber {
  return captionNumbers(doc, setup, pos).get(pos) ?? { chapter: null, separator: null, n: 1 };
}

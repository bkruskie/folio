// The paper's layout as the window shows it (ADR-0047): named styles resolved exactly as the
// export does (the style guide's preset, Normal with the student's changes, what the guide sets
// differently for each style, then the student's changes to it), page geometry, and the CSS
// that draws the paper in print layout. Presets come from the core (layout-presets.json is
// written by a core test, so the two cannot drift).
import presetsJson from "../../contracts/layout-presets.json";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { DocumentStyle } from "../../contracts/DocumentStyle";
import type { FontFamily } from "../../contracts/FontFamily";
import type { PaperLayout } from "../../contracts/PaperLayout";
import type { ParagraphStyle } from "../../contracts/ParagraphStyle";
import type { SectionSetup } from "../../contracts/SectionSetup";
import { t } from "../../i18n/index.ts";

export type Full<T> = { [K in keyof T]-?: Exclude<T[K], undefined> };
export type ResolvedStyle = Full<ParagraphStyle>;

type Preset = { styles: Record<string, ParagraphStyle>; page: SectionSetup };
export const PRESETS = presetsJson as unknown as Record<"apa7" | "mla9" | "chicago17" | "ieee", Preset> & { ieee_conference: PaperLayout };

export const STYLE_IDS = ["normal", "title", "heading1", "heading2", "heading3", "heading4", "heading5", "heading6",
  "quote", "caption", "abstract", "references", "toc"] as const;
export type StyleId = (typeof STYLE_IDS)[number];
/** The styles' names, in the interface language (read when shown). */
export const STYLE_NAMES: Record<StyleId, string> = Object.defineProperties({} as Record<StyleId, string>,
  Object.fromEntries(STYLE_IDS.map((id) => [id, { enumerable: true, get: () => t(`ribbon.styleNames.${id}`) }])));

export const FONTS: { id: FontFamily; name: string; css: string }[] = [
  { id: "times", name: "Times New Roman", css: "\"Times New Roman\", \"Liberation Serif\", Tinos, Times, serif" },
  { id: "source_serif", name: "Source Serif 4", css: "\"Source Serif 4\", \"Source Serif Pro\", Georgia, serif" },
  { id: "arial", name: "Arial", css: "Arial, \"Liberation Sans\", Arimo, Helvetica, sans-serif" },
  { id: "courier", name: "Courier New", css: "\"Courier New\", \"Liberation Mono\", Cousine, monospace" },
];
export const fontCss = (f: string | null | undefined) => FONTS.find((x) => x.id === f)?.css ?? FONTS[0]!.css;
export const FONT_SIZES = [8, 9, 10, 10.5, 11, 12, 13, 14, 16, 18, 20, 24, 28, 36, 48, 72];

const KEYS: (keyof ParagraphStyle)[] = ["font", "size", "bold", "italic", "underline", "small_caps", "color", "align",
  "line_spacing", "space_before", "space_after", "indent_left", "indent_right", "indent_first", "keep_next",
  "keep_lines", "page_break_before", "widow_control"];

function overlay(base: ParagraphStyle, over: ParagraphStyle | undefined): ParagraphStyle {
  const out: Record<string, unknown> = { ...base };
  for (const k of KEYS) if (over?.[k] !== undefined && over[k] !== null) out[k] = over[k];
  return out as ParagraphStyle;
}

/** The style guide a paper's styles start from. */
export function guideOf(s: DocumentSettings): DocumentStyle {
  return s.layout?.preset ?? s.style;
}

/** Every named style, every field set — as the export resolves them. */
export function resolveStyles(s: DocumentSettings): Record<StyleId, ResolvedStyle> {
  const preset = PRESETS[guideOf(s)].styles;
  const user = s.layout?.styles ?? {};
  const normalPreset = preset.normal!;
  const normal = overlay(normalPreset, user.normal);
  const out = {} as Record<StyleId, ResolvedStyle>;
  for (const id of STYLE_IDS) {
    const p = preset[id] ?? {};
    const differs: ParagraphStyle = {};
    for (const k of KEYS) if (p[k] !== normalPreset[k]) (differs as Record<string, unknown>)[k] = p[k];
    out[id] = (id === "normal" ? normal : overlay(overlay(normal, differs), user[id])) as ResolvedStyle;
  }
  return out;
}

/** The first section's page as the export sets it up. */
export function resolvePage(s: DocumentSettings): SectionSetup {
  const base = PRESETS[guideOf(s)].page;
  const out: Record<string, unknown> = { ...base };
  for (const [k, v] of Object.entries(s.layout?.page ?? {})) if (v !== undefined && v !== null) out[k] = v;
  return out as SectionSetup;
}

const SIZES: Record<string, [number, number]> = { letter: [612, 792], a4: [595.28, 841.89], legal: [612, 1008], a5: [419.53, 595.28] };

/** Page width and height in points, as laid out. */
export function pageSize(p: SectionSetup): [number, number] {
  const [w, h] = p.size === "custom" ? [p.width ?? 612, p.height ?? 792] : SIZES[p.size ?? "letter"] ?? [612, 792];
  return p.orientation === "landscape" ? [Math.max(w, h), Math.min(w, h)] : [w, h];
}

/** The layout with one style's changes replaced (an empty change removes the entry). */
export function withStyle(s: DocumentSettings, id: StyleId, change: ParagraphStyle): PaperLayout {
  const layout: PaperLayout = { page: {}, styles: {}, ...s.layout };
  const styles = { ...layout.styles };
  const clean = Object.fromEntries(Object.entries(change).filter(([, v]) => v !== undefined && v !== null));
  if (Object.keys(clean).length) styles[id] = clean as ParagraphStyle;
  else delete styles[id];
  return { ...layout, styles };
}

/** What a paragraph's own formatting would make of a style: the change to keep. */
export function styleFromParagraph(attrs: Record<string, unknown>, marks: Record<string, unknown>): ParagraphStyle {
  const out: Record<string, unknown> = {};
  const num = (from: string, to: keyof ParagraphStyle) => { if (typeof attrs[from] === "number") out[to] = attrs[from]; };
  if (typeof attrs.textAlign === "string") out.align = attrs.textAlign;
  num("lineHeight", "line_spacing");
  num("spaceBefore", "space_before");
  num("spaceAfter", "space_after");
  num("indentLeft", "indent_left");
  num("indentRight", "indent_right");
  num("indentFirst", "indent_first");
  for (const [a, b] of [["keepNext", "keep_next"], ["keepLines", "keep_lines"], ["pageBreakBefore", "page_break_before"], ["widowControl", "widow_control"]] as const) {
    if (typeof attrs[a] === "boolean") out[b] = attrs[a];
  }
  if (typeof marks.fontFamily === "string") out.font = marks.fontFamily;
  if (typeof marks.fontSize === "number") out.size = marks.fontSize;
  if (typeof marks.color === "string") out.color = marks.color;
  for (const k of ["bold", "italic", "underline"] as const) if (marks[k] === true) out[k] = true;
  if (marks.smallCaps === true) out.small_caps = true;
  return out as ParagraphStyle;
}

function styleCss(s: ResolvedStyle): string {
  return [
    `font-family:${fontCss(s.font)}`, `font-size:${s.size}pt`, `font-weight:${s.bold ? 700 : 400}`,
    `font-style:${s.italic ? "italic" : "normal"}`, s.underline ? "text-decoration:underline" : "",
    s.small_caps ? "font-variant:small-caps" : "", `color:${s.color}`, `text-align:${s.align}`,
    `line-height:${Math.round(s.line_spacing * 1.15 * 1000) / 1000}`, `margin:${s.space_before}pt ${s.indent_right}pt ${s.space_after}pt ${s.indent_left}pt`,
    `text-indent:${s.indent_first}pt`,
  ].filter(Boolean).join(";");
}

const SELECTORS: Record<StyleId, string> = {
  normal: "p:not([data-style])", title: "p[data-style=title]", heading1: "h1", heading2: "h2", heading3: "h3", heading4: "h4",
  heading5: "h5", heading6: "h6", quote: "blockquote p:not([data-style]), p[data-style=quote]", caption: "p[data-caption], p[data-style=caption]",
  abstract: "p[data-style=abstract]", references: "p[data-style=references]", toc: ".fo-toc-entry",
};

/** CSS that draws the paper's named styles in the editor (scoped to `scope`). Document colours
 *  are the student's content, written into the page as they are. */
export function stylesCss(s: DocumentSettings, scope: string): string {
  const r = resolveStyles(s);
  return STYLE_IDS.map((id) => SELECTORS[id].split(", ").map((sel) => `${scope} ${sel}`).join(", ") + `{${styleCss(r[id])}}`).join("\n")
    + `\n${scope} li p:not([data-style]){text-indent:0;margin-left:0}`
    // A text box's paragraphs have no first-line indent, as in Word (the exports agree).
    + `\n${scope} .fo-textbox p:not([data-style]){text-indent:0}`;
}

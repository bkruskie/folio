// The ribbon's controls that read the paper as they draw (ADR-0062): typeface, size, marks and
// colours (Home › Font), lists, alignment, spacing and indents (Home › Paragraph), the paragraph
// style (Home › Styles), the table grid (Insert › Tables), quick page setup (Layout) and the
// citation style (References). They do what the paper's own format bar did (LayoutBar.tsx), on
// the paper published to the chrome; with no paper open they are shown disabled.
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { useEditorState, type Editor } from "@tiptap/react";
import {
  AlignCenter, AlignJustify, AlignLeft, AlignRight, ArrowUpDown, BadgeCheck, Baseline, Bold, BookMarked, BookOpen, Captions, CaseSensitive,
  ChevronDown, CircleCheck, Columns2, Columns3, File, FilePlus, FileX, Frame, Heading1, Heading2, Heading3, Heading4, Heading5, Heading6,
  Highlighter, IndentDecrease, IndentIncrease, Italic, List, ListOrdered, Maximize, Minimize, Minus, PanelsTopLeft, Pilcrow, Quote,
  RectangleHorizontal, RectangleVertical, Rows2, Ruler, SeparatorHorizontal, Sparkles, Square, Strikethrough, Subscript, Superscript,
  TriangleAlert, Type, Underline, type LucideIcon,
} from "lucide-react";
import { documentHighlight, documentText } from "../../tokens/tokens.ts";
import { FONTS, FONT_SIZES, PRESETS, STYLE_IDS, STYLE_NAMES, resolvePage, resolveStyles, type StyleId } from "../paper/layout.ts";
import { selectionLook, setBlockAttrs, setParentAttrs } from "../paper/layoutExtensions.ts";
import { BULLETS, NUMBERS, TablePicker } from "../paper/LayoutBar.tsx";
import { insertBlockAtCaret } from "../paper/mathcode.ts";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { SectionSetup } from "../../contracts/SectionSetup";
import { keyLabel } from "../commands.ts";
import { requestStyleChange, usePaperChrome, type PaperChrome } from "./paperBridge.ts";
import { RibbonMenu, type MenuEntry, type RibbonItem } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";

const I = { size: 16, "aria-hidden": true, focusable: false } as const;
const P = RS.paper;

/** A control that needs the paper: disabled, with the reason, while none is open. */
function Need({ label, children }: { label: string; children: (p: PaperChrome) => ReactNode }) {
  const p = usePaperChrome();
  if (!p || p.readOnly) {
    return <select aria-label={label} disabled title={p ? P.readOnly : P.notOpen} className="fo-rb-select"><option>{label}</option></select>;
  }
  return <>{children(p)}</>;
}

function useLook(editor: Editor) {
  return useEditorState({
    editor,
    selector: ({ editor: e }) => {
      const look = selectionLook(e);
      return {
        bold: e.isActive("bold"), italic: e.isActive("italic"), underline: e.isActive("underline"), strike: e.isActive("strike"),
        sup: e.isActive("superscript"), sub: e.isActive("subscript"), caps: e.isActive("smallCaps"),
        align: (look.block.textAlign as string | null) ?? null, line: (look.block.lineHeight as number | null) ?? null,
        style: look.blockType === "heading" ? `heading${look.block.level as number}` : ((look.block.styleId as string | null) ?? "normal"),
        font: (look.textStyle.fontFamily as string | null) ?? "", size: (look.textStyle.fontSize as number | null) ?? null,
        color: (look.textStyle.color as string | null) ?? null, bullet: e.isActive("bulletList"), ordered: e.isActive("orderedList"),
        inTable: e.isActive("table"),
      };
    },
  });
}

const tool = (label: string, on: boolean | undefined, run: () => void, icon: ReactNode, key?: string) => (
  <button type="button" className="fo-rb-btn" aria-label={label} data-tip={key ? `${label} (${keyLabel(key)})` : label} aria-pressed={on}
    {...(key ? { "aria-keyshortcuts": keyLabel(key, false).replace(/Ctrl/g, "Control") } : {})}
    onMouseDown={(e) => e.preventDefault()} onClick={run}>{icon}</button>
);

function textStyle(editor: Editor, attrs: Record<string, unknown>) {
  const cur = editor.getAttributes("textStyle");
  const next = { fontFamily: null, fontSize: null, color: null, ...cur, ...attrs };
  if (next.fontFamily === null && next.fontSize === null && next.color === null) editor.chain().focus().unsetMark("textStyle").run();
  else editor.chain().focus().setMark("textStyle", next).run();
}

/** Home › Styles: the paragraph style, as a ▾ button showing the current one. */
export function StyleTool() {
  return <Need label="Paragraph style">{(p) => <StyleMenu p={p} />}</Need>;
}
const STYLE_ICON: Partial<Record<string, LucideIcon>> = {
  normal: Pilcrow, title: Type, heading1: Heading1, heading2: Heading2, heading3: Heading3, heading4: Heading4, heading5: Heading5, heading6: Heading6,
  quote: Quote, caption: Captions, abstract: AlignJustify, references: BookOpen,
};
function StyleMenu({ p }: { p: PaperChrome }) {
  const s = useLook(p.editor);
  const set = (id: string) => {
    const c = p.editor.chain().focus();
    if (id.startsWith("heading")) { c.setHeading({ level: Number(id.slice(7)) as 1 | 2 | 3 | 4 | 5 | 6 }).run(); return; }
    if (p.editor.isActive("heading")) c.setParagraph().run();
    setBlockAttrs(p.editor, { styleId: id === "normal" ? null : id });
    p.editor.commands.focus();
  };
  const name = STYLE_NAMES[s.style as StyleId] ?? s.style;
  return <RibbonMenu item={{ menu: "style", label: `Paragraph style: ${name}`, short: name, icon: STYLE_ICON[s.style] ?? Pilcrow, big: true,
    entries: () => STYLE_IDS.filter((id) => id !== "toc").map((id) => ({ label: STYLE_NAMES[id], icon: STYLE_ICON[id], checked: id === s.style, run: () => set(id) })) }} onUsed={() => {}} />;
}

/** Home › Font. */
export function FontTool() {
  return <Need label="Typeface">{(p) => <FontControls p={p} />}</Need>;
}
function FontControls({ p }: { p: PaperChrome }) {
  const e = p.editor;
  const s = useLook(e);
  const styles = useMemo(() => resolveStyles(p.settings), [p.settings]);
  const c = () => e.chain().focus();
  return (
    <span className="fo-rb-cluster">
      <span className="fo-rb-line">
        <select aria-label="Typeface" className="fo-rb-select fo-rb-font" value={s.font}
          title={s.font ? FONTS.find((f) => f.id === s.font)?.name : `${FONTS.find((f) => f.id === styles.normal.font)?.name ?? ""} (as the paper's style)`} onChange={(ev) => textStyle(e, { fontFamily: ev.target.value || null })}>
          <option value="">{FONTS.find((f) => f.id === styles.normal.font)?.name ?? "Style's typeface"}</option>
          {FONTS.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
        </select>
        <input className="fo-size fo-rb-size" aria-label="Font size in points" list="fo-rb-font-sizes" inputMode="decimal"
          value={s.size ?? ""} placeholder={String(styles.normal.size)}
          onChange={(ev) => {
            const v = Number(ev.target.value);
            if (!ev.target.value) textStyle(e, { fontSize: null });
            else if (v >= 1 && v <= 400) textStyle(e, { fontSize: Math.round(v * 2) / 2 });
          }} />
        <datalist id="fo-rb-font-sizes">{FONT_SIZES.map((z) => <option key={z} value={z} />)}</datalist>
      </span>
      <span className="fo-rb-line">
        {tool("Bold", s.bold, () => c().toggleBold().run(), <Bold {...I} />, "Mod+B")}
        {tool("Italic", s.italic, () => c().toggleItalic().run(), <Italic {...I} />, "Mod+I")}
        {tool("Underline", s.underline, () => c().toggleUnderline().run(), <Underline {...I} />, "Mod+U")}
        {tool("Strikethrough", s.strike, () => c().toggleStrike().run(), <Strikethrough {...I} />, "Mod+Shift+X")}
        {tool("Superscript", s.sup, () => c().toggleMark("superscript").run(), <Superscript {...I} />, "Mod+.")}
        {tool("Subscript", s.sub, () => c().toggleMark("subscript").run(), <Subscript {...I} />, "Mod+,")}
        {tool("Small capitals", s.caps, () => c().toggleMark("smallCaps").run(), <CaseSensitive {...I} />)}
        <ColourSplit kind="text" current={s.color} apply={(v) => textStyle(e, { color: v })} />
        <ColourSplit kind="highlight" current={null} apply={(v) => (v ? c().setMark("highlight", { color: v }).run() : c().unsetMark("highlight").run())} />
      </span>
    </span>
  );
}

const LINES: [number, string][] = [[1, "Single"], [1.15, "1.15"], [1.5, "1.5"], [2, "Double"]];

/** Home › Paragraph. */
export function ParagraphTool() {
  return <Need label="Line spacing">{(p) => <ParagraphControls p={p} />}</Need>;
}
function ParagraphControls({ p }: { p: PaperChrome }) {
  const e = p.editor;
  const s = useLook(e);
  const align = (a: string | null) => { setBlockAttrs(e, { textAlign: a }); e.commands.focus(); };
  const indent = (by: number) => {
    const cur = (selectionLook(e).block.indentLeft as number | null) ?? 0;
    setBlockAttrs(e, { indentLeft: Math.max(0, Math.min(720, cur + by)) || null });
  };
  const lineName = s.line === null ? "Spacing" : LINES.find(([v]) => v === s.line)?.[1] ?? `${s.line}`;
  return (
    <span className="fo-rb-cluster">
      <span className="fo-rb-line">
        <ListSplit editor={e} kind="bullet" on={s.bullet} />
        <ListSplit editor={e} kind="ordered" on={s.ordered} />
        {tool("Decrease indent", undefined, () => indent(-36), <IndentDecrease {...I} />)}
        {tool("Increase indent", undefined, () => indent(36), <IndentIncrease {...I} />)}
      </span>
      <span className="fo-rb-line">
        {tool("Align left", s.align === "left", () => align("left"), <AlignLeft {...I} />, "Mod+Shift+L")}
        {tool("Centre", s.align === "center", () => align("center"), <AlignCenter {...I} />, "Mod+Shift+E")}
        {tool("Align right", s.align === "right", () => align("right"), <AlignRight {...I} />, "Mod+Shift+R")}
        {tool("Justify", s.align === "justify", () => align("justify"), <AlignJustify {...I} />, "Mod+Shift+J")}
        <RibbonMenu onUsed={() => {}} item={{ menu: "spacing", label: `Line spacing: ${lineName}`, short: lineName, icon: ArrowUpDown,
          entries: () => [
            { label: "As the style sets", checked: s.line === null, run: () => setBlockAttrs(e, { lineHeight: null }) },
            ...LINES.map(([v, l]) => ({ label: l, checked: s.line === v, run: () => setBlockAttrs(e, { lineHeight: v }) })),
            { sep: true, label: "", run: () => {} },
            { label: "Line spacing options…", icon: Pilcrow, run: () => p.act.dialog("paragraph") },
          ] }} />
      </span>
    </span>
  );
}

/** Insert › Tables: a grid to choose the new table's size. */
export function TableTool() {
  return <Need label="Insert table">{(p) => <TablePicker onPick={(r, k) => p.editor.chain().focus().insertTable({ rows: r, cols: k, withHeaderRow: true }).run()} />}</Need>;
}

/** Whether the cursor is in a table (for the contextual Table tab). */
export function useInTable(p: PaperChrome | null): boolean {
  return useEditorState({ editor: p?.editor ?? null, selector: (x) => !!x.editor?.isActive("table") }) ?? false;
}

/** Layout › Paragraph: indents (inches) and spacing (points) of the selected paragraphs, as in Word. */
export function IndentSpacingTool() {
  return <Need label="Indent left">{(p) => <IndentSpacing p={p} />}</Need>;
}
function IndentSpacing({ p }: { p: PaperChrome }) {
  const e = p.editor;
  const b = useEditorState({ editor: e, selector: ({ editor: x }) => {
    const k = selectionLook(x).block;
    return { l: k.indentLeft as number | null, r: k.indentRight as number | null, before: k.spaceBefore as number | null, after: k.spaceAfter as number | null };
  } });
  const st = resolveStyles(p.settings).normal;
  const field = (label: string, unit: string, value: number, step: number, min: number, max: number, set: (v: number) => void, toUnit: (pt: number) => number, fromUnit: (v: number) => number) => (
    <label className="fo-rb-num"><span>{label}</span>
      <input type="number" aria-label={`${label} (${unit})`} step={step} min={min} max={max} value={Math.round(toUnit(value) * 100) / 100}
        onChange={(ev) => { const v = Number(ev.target.value); if (Number.isFinite(v)) set(Math.max(fromUnit(min), Math.min(fromUnit(max), fromUnit(v)))); }} />
      <span className="fo-muted">{unit}</span></label>
  );
  const inch = (pt: number) => pt / 72;
  const pt = (v: number) => v;
  return (
    <span className="fo-rb-cluster">
      <span className="fo-rb-line"><span className="fo-rb-numhead">{P.indent}</span>
        {field(P.left, "in", b.l ?? st.indent_left, 0.1, -2, 10, (v) => setBlockAttrs(e, { indentLeft: v || null }), inch, (v) => Math.round(v * 72))}
        {field(P.right, "in", b.r ?? st.indent_right, 0.1, 0, 10, (v) => setBlockAttrs(e, { indentRight: v || null }), inch, (v) => Math.round(v * 72))}
      </span>
      <span className="fo-rb-line"><span className="fo-rb-numhead">{P.spacing}</span>
        {field(P.before, "pt", b.before ?? st.space_before, 6, 0, 200, (v) => setBlockAttrs(e, { spaceBefore: v }), pt, pt)}
        {field(P.after, "pt", b.after ?? st.space_after, 6, 0, 200, (v) => setBlockAttrs(e, { spaceAfter: v }), pt, pt)}
      </span>
    </span>
  );
}

const MARGINS: [string, number[], LucideIcon][] = [["Normal (1 in all round)", [72, 72, 72, 72], Square], ["Narrow (0.5 in)", [36, 36, 36, 36], Maximize], ["Moderate (1 in, 0.75 in sides)", [72, 72, 54, 54], Frame], ["Wide (2 in sides)", [72, 72, 144, 144], Minimize]];
const SIZES: [NonNullable<SectionSetup["size"]>, string][] = [["letter", "US Letter (8.5 × 11 in)"], ["a4", "A4 (210 × 297 mm)"], ["legal", "Legal (8.5 × 14 in)"], ["a5", "A5 (148 × 210 mm)"]];
const STYLES: [DocumentSettings["style"], string][] = [["apa7", "APA 7"], ["mla9", "MLA 9"], ["chicago17", "Chicago 17"], ["ieee", "IEEE"]];

/** Layout's ▾ menus (margins, orientation, size, columns, breaks, line numbers) and References'
 *  citation style, built on the open paper. */
export function paperMenus(p: PaperChrome | null): Record<string, RibbonItem> {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const page = p ? resolvePage(p.settings) : null;
  const set = (change: Partial<SectionSetup> | null) => {
    if (!p) return;
    const next: DocumentSettings = { ...p.settings, layout: { styles: {}, ...p.settings.layout, page: change ? { ...(p.settings.layout?.page ?? {}), ...change } : {} } };
    void p.onSettings(next).catch(() => {});
  };
  const m = page ? [page.margin_top, page.margin_bottom, page.margin_left, page.margin_right].join(",") : "";
  const ed = p?.editor;
  const menu = (id: string, label: string, icon: LucideIcon, entries: () => MenuEntry[], big = true, short?: string): RibbonItem =>
    ({ menu: id, label, short, icon, big, edits: true, unavailable: why, entries });
  return {
    margins: menu("margins", P.margins, PanelsTopLeft, () => [
      ...MARGINS.map(([n, v, icon]) => ({ label: n, icon, checked: v.join(",") === m, run: () => set({ margin_top: v[0]!, margin_bottom: v[1]!, margin_left: v[2]!, margin_right: v[3]! }) })),
      { sep: true, label: "", run: () => {} },
      { label: "Custom margins…", icon: Ruler, run: () => p?.act.dialog("page") },
    ]),
    orientation: menu("orientation", P.orientation, RectangleVertical, () => [
      { label: P.portrait, icon: RectangleVertical, checked: (page?.orientation ?? "portrait") === "portrait", run: () => set({ orientation: "portrait" }) },
      { label: P.landscape, icon: RectangleHorizontal, checked: page?.orientation === "landscape", run: () => set({ orientation: "landscape" }) },
    ]),
    size: menu("size", P.size, File, () => [
      ...SIZES.map(([v, l]) => ({ label: l, checked: (page?.size ?? "letter") === v, run: () => set({ size: v }) })),
      { sep: true, label: "", run: () => {} },
      { label: "Custom size…", icon: Ruler, run: () => p?.act.dialog("page") },
    ], true, "Size"),
    columns: menu("columns", P.columns, Columns2, () => [
      { label: "One", icon: Square, checked: (page?.columns ?? 1) === 1, run: () => set({ columns: 1 }) },
      { label: "Two", icon: Columns2, checked: page?.columns === 2, run: () => set({ columns: 2 }) },
      { label: "Three", icon: Columns3, checked: page?.columns === 3, run: () => set({ columns: 3 }) },
      { sep: true, label: "", run: () => {} },
      { label: "More columns…", icon: Ruler, run: () => p?.act.dialog("page") },
    ]),
    breaks: menu("breaks", P.breaks, SeparatorHorizontal, () => [
      { label: P.pageBreak, icon: FileX, shortcut: "Mod+Enter", run: () => { if (ed) insertBlockAtCaret(ed, "pageBreak", {}); } },
      { sep: true, label: "", run: () => {} },
      { label: P.sectionNext, icon: FilePlus, run: () => { if (ed) insertBlockAtCaret(ed, "sectionBreak", { kind: "nextPage", setup: null }); } },
      { label: P.sectionCont, icon: Rows2, run: () => { if (ed) insertBlockAtCaret(ed, "sectionBreak", { kind: "continuous", setup: null }); } },
      { label: P.sectionOdd, icon: BookOpen, run: () => { if (ed) insertBlockAtCaret(ed, "sectionBreak", { kind: "oddPage", setup: null }); } },
      { label: P.sectionEven, icon: BookMarked, run: () => { if (ed) insertBlockAtCaret(ed, "sectionBreak", { kind: "evenPage", setup: null }); } },
    ], false),
    lineNumbers: menu("lineNumbers", P.lineNumbers, ListOrdered, () => [
      { label: "None", icon: Minus, checked: !page?.line_numbers, run: () => set({ line_numbers: false }) },
      { label: "Continuous", icon: ListOrdered, checked: !!page?.line_numbers && (page.line_number_restart ?? "page") === "continuous", run: () => set({ line_numbers: true, line_number_restart: "continuous" }) },
      { label: "Restart each page", icon: File, checked: !!page?.line_numbers && (page.line_number_restart ?? "page") === "page", run: () => set({ line_numbers: true, line_number_restart: "page" }) },
      { label: "Restart each section", icon: SeparatorHorizontal, checked: !!page?.line_numbers && page.line_number_restart === "section", run: () => set({ line_numbers: true, line_number_restart: "section" }) },
    ], false),
    citeStyle: menu("citeStyle", P.citationStyle, BookOpen, () => STYLES.map(([v, l]) => ({ label: l, checked: p?.settings.style === v,
      run: () => requestStyleChange(v) })), true,
      STYLES.find(([v]) => v === p?.settings.style)?.[1] ?? "Style"),
    styleRules: menu("styleRules", P.styleRules, BadgeCheck, () => {
      const preset = p ? PRESETS[p.settings.style].page : null;
      const differs = !!p && Object.keys(p.settings.layout?.page ?? {}).length > 0;
      return [
        { label: preset ? `${STYLES.find(([v]) => v === p!.settings.style)?.[1]}: ${inchText(preset.margin_left)} margins, ${preset.size === "a4" ? "A4" : "US Letter"}` : "", icon: BadgeCheck, disabled: true, run: () => {} },
        { label: differs ? P.styleDiffers : P.styleMeets, icon: differs ? TriangleAlert : CircleCheck, disabled: true, run: () => {} },
        { sep: true, label: "", run: () => {} },
        { label: P.applyStyle, icon: Sparkles, disabled: !differs, run: () => set(null) },
      ];
    }, true, P.styleRulesShort),
  };
}
const inchText = (pt: number | undefined) => (pt == null ? "style" : `${Math.round((pt / 72) * 100) / 100} in`);

/** A list button with its ▾ chooser of marker styles, as Word's split buttons. */
function ListSplit({ editor, kind, on }: { editor: Editor; kind: "bullet" | "ordered"; on: boolean }) {
  const bullet = kind === "bullet";
  const L = bullet ? P.bullets : P.numbering;
  const c = () => editor.chain().focus();
  const pick = (v: string) => {
    if (v === "restart" || v === "continue") { setParentAttrs(editor, "orderedList", { continueNumbering: v === "continue" ? true : null }); return; }
    if (bullet) { if (!editor.isActive("bulletList")) c().toggleBulletList().run(); setParentAttrs(editor, "bulletList", { listStyle: v || null }); }
    else { if (!editor.isActive("orderedList")) c().toggleOrderedList().run(); setParentAttrs(editor, "orderedList", { listStyle: v || null }); }
  };
  const Icon = bullet ? List : ListOrdered;
  return (
    <span className="fo-rb-split">
      {tool(L.toggle, on, () => (bullet ? c().toggleBulletList().run() : c().toggleOrderedList().run()), <Icon {...I} />, bullet ? "Mod+Shift+8" : "Mod+Shift+7")}
      <RibbonMenu onUsed={() => {}} item={{ menu: `${kind}-styles`, label: L.styles, short: "", icon: ChevronDown, entries: () => [
        ...(bullet ? BULLETS : NUMBERS).map(([v, l]) => ({ label: l, run: () => pick(v) })),
        ...(bullet ? [] : [{ sep: true, label: "", run: () => {} }, { label: L.restart, disabled: !on, run: () => pick("restart") }, { label: L.continue, disabled: !on, run: () => pick("continue") }]),
      ] }} />
    </span>
  );
}

// Font colour and text highlight colour, as Word's split buttons (ADR-0062): the main part applies
// the colour last used (shown as the bar under the icon); ▾ opens the palette: automatic / no
// colour, the paper's colours, the ones used lately and More colours…. These are the student's
// formatting of the paper, saved with it and written by the exports; not source highlights.
const lastColour: Record<"text" | "highlight", string> = { text: documentText.Red, highlight: documentHighlight.Gold };
const recentColours: Record<"text" | "highlight", string[]> = { text: [], highlight: [] };

function ColourSplit({ kind, current, apply }: { kind: "text" | "highlight"; current: string | null; apply: (v: string | null) => void }) {
  const [open, setOpen] = useState(false);
  const [last, setLast] = useState(lastColour[kind]);
  const [hex, setHex] = useState(last);
  const root = useRef<HTMLSpanElement>(null);
  const C = kind === "text" ? P.colourText : P.colourHighlight;
  const palette = kind === "text" ? documentText : documentHighlight;
  useEffect(() => {
    if (!open) return;
    const away = (ev: MouseEvent) => { if (!root.current?.contains(ev.target as Node)) setOpen(false); };
    document.addEventListener("mousedown", away);
    setTimeout(() => root.current?.querySelector<HTMLElement>(".fo-colour-pop button")?.focus(), 0);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);
  const use = (v: string | null) => {
    if (v) {
      lastColour[kind] = v; setLast(v);
      recentColours[kind] = [v, ...recentColours[kind].filter((x) => x.toLowerCase() !== v.toLowerCase())].slice(0, 6);
    }
    apply(v);
    setOpen(false);
  };
  const Icon = kind === "text" ? Baseline : Highlighter;
  const name = (v: string) => Object.entries(palette).find(([, h]) => h.toLowerCase() === v.toLowerCase())?.[0] ?? v.toUpperCase();
  const swatch = (n: string, v: string) => (
    <button key={`${n}${v}`} type="button" className="fo-swatch" aria-label={n} title={n} aria-pressed={current?.toLowerCase() === v.toLowerCase()}
      ref={(el) => { if (el) el.style.setProperty("--swatch", v); }} onMouseDown={(ev) => ev.preventDefault()} onClick={() => use(v)} />
  );
  return (
    <span className="fo-swatches fo-rb-split fo-colour" ref={root}
      onKeyDown={(ev) => { if (ev.key === "Escape" && open) { ev.preventDefault(); ev.stopPropagation(); setOpen(false); root.current?.querySelector<HTMLElement>(".fo-rb-split-more")?.focus(); } }}>
      <button type="button" className="fo-rb-btn" aria-label={`${C.label}: ${name(last)}`} data-tip={`${C.label}: ${name(last)}`}
        onMouseDown={(ev) => ev.preventDefault()} onClick={() => use(last)}>
        <span className="fo-colour-icon" ref={(el) => { if (el) el.style.setProperty("--bar", last); }}><Icon {...I} /><span className="fo-colour-bar" aria-hidden="true" /></span>
      </button>
      <button type="button" className="fo-rb-split-more" aria-label={C.more} data-tip={C.more} aria-expanded={open} aria-haspopup="true"
        onMouseDown={(ev) => ev.preventDefault()} onClick={() => setOpen(!open)}>
        <ChevronDown size={12} aria-hidden="true" focusable="false" />
      </button>
      {open ? (
        <span className="fo-swatch-pop fo-colour-pop" role="group" aria-label={C.more}>
          <button type="button" className="fo-colour-auto" onMouseDown={(ev) => ev.preventDefault()} onClick={() => use(null)}>{C.none}</button>
          <span className="fo-colour-head">{P.colourPaper}</span>
          <span className="fo-colour-row">{Object.entries(palette).map(([n, v]) => swatch(n, v))}</span>
          {recentColours[kind].length ? <><span className="fo-colour-head">{P.colourRecent}</span>
            <span className="fo-colour-row">{recentColours[kind].map((v) => swatch(name(v), v))}</span></> : null}
          <span className="fo-colour-head">{P.colourMore}</span>
          <span className="fo-colour-custom">
            <input type="color" aria-label={P.colourPick} value={/^#[0-9a-f]{6}$/i.test(hex) ? hex : "#000000"} onChange={(ev) => setHex(ev.target.value)} />
            <input aria-label={P.colourHex} value={hex} maxLength={7} onChange={(ev) => setHex(ev.target.value)} />
            <button type="button" disabled={!/^#[0-9a-f]{6}$/i.test(hex)} onMouseDown={(ev) => ev.preventDefault()} onClick={() => use(hex)}>{P.colourApply}</button>
          </span>
        </span>
      ) : null}
    </span>
  );
}

// The paper's menus and formatting toolbar (ADR-0047): File, Edit, View, Insert, Format and
// Tools like Docs and Word, a compact toolbar, keyboard shortcuts, and the dialogs for
// paragraphs, page setup and sections, headers and footers, styles and presets, tables, links,
// bookmarks, cross-references, symbols, word count and the shortcut list. Every change goes
// into the paper (formatting) or its settings (page setup, styles) and is checked by the core.
import { useEffect, useMemo, useRef, useState } from "react";
import { useEditorState, type Editor } from "@tiptap/react";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { HeaderFooterText } from "../../contracts/HeaderFooterText";
import type { ParagraphStyle } from "../../contracts/ParagraphStyle";
import type { ReferenceEntry } from "../../contracts/ReferenceEntry";
import type { SectionSetup } from "../../contracts/SectionSetup";
import { documentHighlight, documentText } from "../../tokens/tokens.ts";
import { insertBlockAtCaret } from "./mathcode.ts";
import { useToolbarFit } from "./toolbarFit.ts";
import {
  AlignCenter, AlignJustify, AlignLeft, AlignRight, Baseline, Bold, CaseSensitive, FileCog, Highlighter, IndentDecrease, IndentIncrease,
  Italic, Link, List, ListOrdered, Paintbrush, Pilcrow, RemoveFormatting, Strikethrough, Subscript, Superscript, Table2, Type, Underline,
} from "lucide-react";
/** Toolbar icons: 16 px, hidden from screen readers (each button has its name). */
const ICON = { size: 16, "aria-hidden": true, focusable: false } as const;
import {
  FONTS, FONT_SIZES, PRESETS, STYLE_IDS, STYLE_NAMES, pageSize, resolvePage, resolveStyles, styleFromParagraph, withStyle,
  type StyleId,
} from "./layout.ts";
import {
  clearFormatting, copyFormat, pasteFormat, selectionLook, setBlockAttrs, setParentAttrs, targets, type PaintedFormat,
} from "./layoutExtensions.ts";
import { t, useT } from "../../i18n/index.ts";

export type View = { print: boolean; zoom: number; ruler: boolean };
export type DialogName = "paragraph" | "page" | "styles" | "table" | "link" | "bookmark" | "xref" | "symbol" | "count" | "shortcuts" | null;

export interface LayoutBarProps {
  editor: Editor;
  settings: DocumentSettings;
  onSettings: (s: DocumentSettings) => Promise<void>;
  view: View;
  onView: (v: View) => void;
  /** Panels and commands the paper already has (export lives in the project menu). */
  commands: { find: () => void; cite: () => void; note: () => void; figure: () => void; comment: () => void; titlePage: () => void; save: () => void };
  references?: ((style: DocumentSettings["style"]) => Promise<ReferenceEntry[]>) | undefined;
  /** The window draws the ribbon (ADR-0065): leave the menus and the format toolbar out, keep the
   *  ruler, the dialogs and the shortcuts, and hand the ribbon what opens them. */
  bare?: boolean | undefined;
  onApi?: ((a: { dialog: (d: Exclude<DialogName, null>) => void; painter: boolean; applyPainter: () => void }) => void) | undefined;
}

/** Keyboard shortcuts, shown in Tools ▸ Keyboard shortcuts and on the menus. */
export const shortcuts = (): [string, string][] => [
  [t("layout.bold"), "Mod+B"], [t("layout.italic"), "Mod+I"], [t("layout.underline"), "Mod+U"], [t("layout.strikethrough"), "Mod+Shift+X"],
  [t("layout.superscript"), "Mod+."], [t("layout.subscript"), "Mod+,"], [t("layout.clearFormatting"), "Mod+\\"], [t("layout.alignLeft"), "Mod+Shift+L"],
  [t("layout.centre2"), "Mod+Shift+E"], [t("layout.alignRight"), "Mod+Shift+R"], [t("layout.justify"), "Mod+Shift+J"], [t("layout.normalText"), "Mod+Alt+0"],
  [t("layout.heading16"), "Mod+Alt+1…6"], [t("layout.bulletedList"), "Mod+Shift+8"], [t("layout.numberedList"), "Mod+Shift+7"],
  [t("layout.insertLink"), "Mod+K"], [t("layout.pageBreak"), "Mod+Enter"], [t("layout.find2"), "Mod+F"], [t("layout.undo"), "Mod+Z"], [t("layout.redo"), "Mod+Shift+Z"],
  [t("layout.saveNow"), "Mod+S"], [t("layout.zoomInOut"), "Mod+= / Mod+-"], [t("layout.keyboardShortcuts2"), "Mod+/"],
];
const mod = typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘" : "Ctrl";
const keys = (k: string) => k.replaceAll("Mod", mod);

export const SYMBOLS = "§¶†‡•…–—‘’“”«»‹›°±×÷≈≠≤≥∞√∑∏∂∆∫µπαβγδεθλσφωΩΣΔ€£¥¢©®™←→↑↓↔⇒⇔∈∉∩∪⊂⊃∀∃¬∧∨½¼¾²³¹ºª¿¡ÆæŒœßðþ".split("");

type Item = { label: string; run?: () => void; key?: string; checked?: boolean; disabled?: boolean; sep?: boolean };

export function LayoutBar({ editor, settings, onSettings, view, onView, commands, references, bare, onApi }: LayoutBarProps) {
  const t = useT();
  const [dialog, setDialog] = useState<DialogName>(null);
  const [painter, setPainter] = useState<PaintedFormat | null>(null);
  const s = useEditorState({
    editor,
    selector: ({ editor: e }) => {
      const look = selectionLook(e);
      return {
        bold: e.isActive("bold"), italic: e.isActive("italic"), underline: e.isActive("underline"), strike: e.isActive("strike"),
        sup: e.isActive("superscript"), sub: e.isActive("subscript"), caps: e.isActive("smallCaps"),
        align: (look.block.textAlign as string | null) ?? null, line: (look.block.lineHeight as number | null) ?? null,
        style: look.blockType === "heading" ? `heading${look.block.level as number}` : ((look.block.styleId as string | null) ?? "normal"),
        font: (look.textStyle.fontFamily as string | null) ?? "", size: (look.textStyle.fontSize as number | null) ?? null,
        color: (look.textStyle.color as string | null) ?? null, inTable: e.isActive("table"), bullet: e.isActive("bulletList"),
        ordered: e.isActive("orderedList"), undo: e.can().undo(), redo: e.can().redo(), link: e.isActive("link"),
      };
    },
  });
  const styles = useMemo(() => resolveStyles(settings), [settings]);
  const c = () => editor.chain().focus();
  const setStyle = (id: string) => {
    if (id.startsWith("heading")) { c().setHeading({ level: Number(id.slice(7)) as 1 | 2 | 3 | 4 | 5 | 6 }).run(); return; }
    if (editor.isActive("heading")) c().setParagraph().run();
    setBlockAttrs(editor, { styleId: id === "normal" ? null : id });
    editor.commands.focus();
  };
  const textStyle = (attrs: Record<string, unknown>) => {
    const cur = editor.getAttributes("textStyle");
    const next = { fontFamily: null, fontSize: null, color: null, ...cur, ...attrs };
    if (next.fontFamily === null && next.fontSize === null && next.color === null) c().unsetMark("textStyle").run();
    else c().setMark("textStyle", next).run();
  };
  const align = (a: string | null) => { setBlockAttrs(editor, { textAlign: a }); editor.commands.focus(); };
  const indent = (by: number) => {
    const cur = (selectionLook(editor).block.indentLeft as number | null) ?? 0;
    setBlockAttrs(editor, { indentLeft: Math.max(0, Math.min(720, cur + by)) || null });
  };
  // Breaks and contents lists go in at the caret, and the caret stays in the text after them
  // (typing must never replace what was just inserted).
  const pageBreak = () => insertBlockAtCaret(editor, "pageBreak", {});
  const sectionBreak = (kind: string) => insertBlockAtCaret(editor, "sectionBreak", { kind, setup: null });
  const contents = (kind: string) => insertBlockAtCaret(editor, "tableOfContents", { kind, levels: 3, title: null });
  const zoom = (z: number) => onView({ ...view, zoom: Math.min(2, Math.max(0.5, Math.round(z * 100) / 100)) });
  const applyPainter = () => {
    if (painter) { pasteFormat(editor, painter); setPainter(null); }
    else setPainter(copyFormat(editor));
  };
  const painterRef = useRef(applyPainter);
  painterRef.current = applyPainter;
  useEffect(() => { onApi?.({ dialog: setDialog, painter: !!painter, applyPainter: () => painterRef.current() }); }, [onApi, painter]);

  // Keyboard shortcuts (those TipTap does not already give).
  useEffect(() => {
    const dom = editor.view.dom as HTMLElement;
    const onKey = (e: KeyboardEvent) => {
      const m = e.metaKey || e.ctrlKey;
      if (!m) return;
      const k = e.key.toLowerCase();
      const run = (f: () => void) => { e.preventDefault(); f(); };
      if (e.shiftKey && !e.altKey && k === "l") run(() => align("left"));
      else if (e.shiftKey && !e.altKey && k === "e") run(() => align("center"));
      else if (e.shiftKey && !e.altKey && k === "r") run(() => align("right"));
      else if (e.shiftKey && !e.altKey && k === "j") run(() => align("justify"));
      else if (!e.shiftKey && (k === "." || k === ">")) run(() => c().toggleMark("superscript").run());
      else if (!e.shiftKey && (k === "," || k === "<")) run(() => c().toggleMark("subscript").run());
      else if (k === "\\") run(() => clearFormatting(editor));
      else if (k === "k") run(() => setDialog("link"));
      else if (k === "enter") run(pageBreak);
      else if (k === "/") run(() => setDialog("shortcuts"));
      else if (k === "s") run(commands.save);
      else if (k === "=" || k === "+") run(() => zoom(view.zoom + 0.1));
      else if (k === "-") run(() => zoom(view.zoom - 0.1));
      else if (e.altKey && /^[0-6]$/.test(e.key)) run(() => setStyle(e.key === "0" ? "normal" : `heading${e.key}`));
      else if (k === "tab") return;
    };
    // Tab in a plain paragraph types a tab (lists and tables keep their own Tab).
    const onTab = (e: KeyboardEvent) => {
      if (e.key !== "Tab" || e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) return;
      if (editor.isActive("listItem") || editor.isActive("table")) return;
      e.preventDefault();
      editor.chain().insertContent("\t").run();
    };
    dom.addEventListener("keydown", onKey);
    dom.addEventListener("keydown", onTab);
    return () => { dom.removeEventListener("keydown", onKey); dom.removeEventListener("keydown", onTab); };
  });

  const menus: [string, Item[]][] = [
    [t("layout.file"), [
      { label: t("layout.titlePageAndCitationStyle"), run: commands.titlePage },
      { label: t("layout.pageSetup"), run: () => setDialog("page") },
      { label: t("layout.saveNow"), key: "Mod+S", run: commands.save },
      { label: t("layout.wordCount"), run: () => setDialog("count") },
    ]],
    [t("layout.edit"), [
      { label: t("layout.undo"), key: "Mod+Z", run: () => c().undo().run(), disabled: !s.undo },
      { label: t("layout.redo"), key: "Mod+Shift+Z", run: () => c().redo().run(), disabled: !s.redo },
      { sep: true, label: "" },
      { label: t("layout.selectAll"), key: "Mod+A", run: () => c().selectAll().run() },
      { label: t("layout.find"), key: "Mod+F", run: commands.find },
    ]],
    [t("layout.view"), [
      { label: t("layout.printLayout"), checked: view.print, run: () => onView({ ...view, print: true }) },
      { label: t("layout.webLayout"), checked: !view.print, run: () => onView({ ...view, print: false }) },
      { label: t("layout.ruler"), checked: view.ruler, run: () => onView({ ...view, ruler: !view.ruler }) },
      { sep: true, label: "" },
      { label: t("layout.zoomIn"), key: "Mod+=", run: () => zoom(view.zoom + 0.1) },
      { label: t("layout.zoomOut"), key: "Mod+-", run: () => zoom(view.zoom - 0.1) },
      { label: t("layout.actualSize100"), run: () => zoom(1) },
    ]],
    ["Insert", [
      { label: t("layout.table"), run: () => c().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() },
      { label: t("layout.figure"), run: commands.figure },
      { label: t("layout.citation"), run: commands.cite },
      { label: t("layout.footnote"), run: commands.note },
      { label: t("layout.link"), key: "Mod+K", run: () => setDialog("link") },
      { label: t("layout.bookmark"), run: () => setDialog("bookmark") },
      { label: t("layout.crossReference"), run: () => setDialog("xref") },
      { label: t("layout.symbol"), run: () => setDialog("symbol") },
      { sep: true, label: "" },
      { label: t("layout.horizontalLine"), run: () => c().setHorizontalRule().run() },
      { label: t("layout.pageBreak"), key: "Mod+Enter", run: pageBreak },
      { label: t("layout.sectionBreakNextPage"), run: () => sectionBreak("nextPage") },
      { label: t("layout.sectionBreakContinuous"), run: () => sectionBreak("continuous") },
      { label: t("layout.sectionBreakOddPage"), run: () => sectionBreak("oddPage") },
      { label: t("layout.sectionBreakEvenPage"), run: () => sectionBreak("evenPage") },
      { sep: true, label: "" },
      { label: t("layout.tableOfContents"), run: () => contents("contents") },
      { label: t("layout.listOfFigures"), run: () => contents("figures") },
      { label: t("layout.listOfTables"), run: () => contents("tables") },
      { label: t("insert.caption.lol"), run: () => contents("listings") },
      { label: t("layout.comment"), run: commands.comment },
    ]],
    [t("layout.format"), [
      { label: t("layout.paragraph"), run: () => setDialog("paragraph") },
      { label: t("layout.stylesAndPresets"), run: () => setDialog("styles") },
      { label: t("layout.tableProperties"), run: () => setDialog("table"), disabled: !s.inTable },
      { label: t("layout.pageSetupColumnsHeadersAnd"), run: () => setDialog("page") },
      { sep: true, label: "" },
      { label: t("layout.strikethrough"), key: "Mod+Shift+X", checked: s.strike, run: () => c().toggleStrike().run() },
      { label: t("layout.superscript"), key: "Mod+.", checked: s.sup, run: () => c().toggleMark("superscript").run() },
      { label: t("layout.subscript"), key: "Mod+,", checked: s.sub, run: () => c().toggleMark("subscript").run() },
      { label: t("layout.smallCapitals"), checked: s.caps, run: () => c().toggleMark("smallCaps").run() },
      { label: t("layout.clearFormatting"), key: "Mod+\\", run: () => clearFormatting(editor) },
      { label: painter ? t("layout.pasteFormatting") : t("layout.copyFormatting"), run: applyPainter },
    ]],
    [t("layout.tools"), [
      { label: t("layout.wordCount"), run: () => setDialog("count") },
      { label: t("layout.keyboardShortcuts"), key: "Mod+/", run: () => setDialog("shortcuts") },
    ]],
  ];

  const btn = (label: string, on: boolean | undefined, run: () => void, text: React.ReactNode, disabled = false, key?: string) => (
    <button type="button" aria-label={label} data-tip={key ? `${label} (${keys(key)})` : label} aria-pressed={on} disabled={disabled}
      {...(key ? { "aria-keyshortcuts": keys(key).replace(/⌘/g, "Meta").replace(/Ctrl/g, "Control") } : {})}
      onMouseDown={(e) => e.preventDefault()} onClick={run}>{text}</button>
  );
  const lineValue = s.line === null ? "" : String(s.line);
  const formatBar = useRef<HTMLDivElement>(null);
  useToolbarFit(formatBar);
  return (
    <>
      {bare ? null : <MenuBar menus={menus} />}
      {bare ? null : <div className="fo-toolbar fo-formatbar" role="toolbar" aria-label={t("layout.textAndParagraphFormatting")} ref={formatBar}>
        <select aria-label={t("layout.paragraphStyle")} value={s.style} onChange={(e) => setStyle(e.target.value)}>
          {STYLE_IDS.filter((id) => id !== "toc").map((id) => <option key={id} value={id}>{STYLE_NAMES[id]}</option>)}
        </select>
        <select aria-label={t("layout.typeface")} value={s.font} onChange={(e) => textStyle({ fontFamily: e.target.value || null })}>
          <option value="">{t("layout.style", { font: FONTS.find((f) => f.id === styles.normal.font)?.name ?? t("layout.stylesTypeface") })}</option>
          {FONTS.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
        </select>
        <input className="fo-size" aria-label={t("layout.fontSizeInPoints")} list="fo-font-sizes" inputMode="decimal"
          value={s.size ?? ""} placeholder={String(styles.normal.size)}
          onChange={(e) => {
            const v = Number(e.target.value);
            if (!e.target.value) textStyle({ fontSize: null });
            else if (v >= 1 && v <= 400) textStyle({ fontSize: Math.round(v * 2) / 2 });
          }} />
        <datalist id="fo-font-sizes">{FONT_SIZES.map((z) => <option key={z} value={z} />)}</datalist>
        {btn(t("layout.bold"), s.bold, () => c().toggleBold().run(), <Bold {...ICON} />, false, "Mod+B")}
        {btn(t("layout.italic"), s.italic, () => c().toggleItalic().run(), <Italic {...ICON} />, false, "Mod+I")}
        {btn(t("layout.underline"), s.underline, () => c().toggleUnderline().run(), <Underline {...ICON} />, false, "Mod+U")}
        {btn(t("layout.strikethrough"), s.strike, () => c().toggleStrike().run(), <Strikethrough {...ICON} />, false, "Mod+Shift+X")}
        {btn(t("layout.superscript"), s.sup, () => c().toggleMark("superscript").run(), <Superscript {...ICON} />, false, "Mod+.")}
        {btn(t("layout.subscript"), s.sub, () => c().toggleMark("subscript").run(), <Subscript {...ICON} />, false, "Mod+,")}
        {btn(t("layout.smallCapitals"), s.caps, () => c().toggleMark("smallCaps").run(), <CaseSensitive {...ICON} />)}
        <Swatches label={t("layout.textColour")} palette={documentText} value={s.color} onPick={(v) => textStyle({ color: v })} glyph={<Baseline {...ICON} />} />
        <Swatches label={t("layout.highlight")} palette={documentHighlight} value={null}
          onPick={(v) => (v ? c().setMark("highlight", { color: v }).run() : c().unsetMark("highlight").run())} glyph={<Highlighter {...ICON} />} />
        {btn(t("layout.clearFormatting"), undefined, () => clearFormatting(editor), <RemoveFormatting {...ICON} />, false, "Mod+\\")}
        {btn(painter ? t("layout.pasteFormattingOnTheSelection") : t("layout.copyFormattingFormatPainter"), !!painter, applyPainter, <Paintbrush {...ICON} />)}
        <span className="fo-sep" />
        {btn(t("layout.alignLeft"), s.align === "left", () => align("left"), <AlignLeft {...ICON} />, false, "Mod+Shift+L")}
        {btn(t("layout.centre2"), s.align === "center", () => align("center"), <AlignCenter {...ICON} />, false, "Mod+Shift+E")}
        {btn(t("layout.alignRight"), s.align === "right", () => align("right"), <AlignRight {...ICON} />, false, "Mod+Shift+R")}
        {btn(t("layout.justify"), s.align === "justify", () => align("justify"), <AlignJustify {...ICON} />, false, "Mod+Shift+J")}
        <select aria-label={t("layout.lineSpacing")} value={lineValue} onChange={(e) => {
          if (e.target.value === "custom") { setDialog("paragraph"); return; }
          setBlockAttrs(editor, { lineHeight: e.target.value ? Number(e.target.value) : null });
        }}>
          <option value="">{t("layout.spacingStyle")}</option>
          {["1", "1.15", "1.5", "2"].map((v) => <option key={v} value={v}>{v === "1" ? t("layout.single") : v === "2" ? t("layout.double") : v}</option>)}
          {s.line !== null && !["1", "1.15", "1.5", "2"].includes(lineValue) ? <option value={lineValue}>{lineValue}</option> : null}
          <option value="custom">{t("layout.custom")}</option>
        </select>
        {btn(t("layout.decreaseIndent"), undefined, () => indent(-36), <IndentDecrease {...ICON} />)}
        {btn(t("layout.increaseIndent"), undefined, () => indent(36), <IndentIncrease {...ICON} />)}
        <span className="fo-sep" />
        <ListStyle editor={editor} bullet={s.bullet} ordered={s.ordered} />
        <TablePicker onPick={(r, k) => c().insertTable({ rows: r, cols: k, withHeaderRow: true }).run()} />
        {s.inTable ? btn(t("layout.tableProperties2"), undefined, () => setDialog("table"), <><Table2 {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.table")}</span></>) : null}
        {btn(t("layout.insertLink"), s.link, () => setDialog("link"), <><Link {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.link2")}</span></>, false, "Mod+K")}
        {btn(t("layout.paragraphSettings"), undefined, () => setDialog("paragraph"), <><Pilcrow {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.paragraph")}</span></>)}
        {btn(t("layout.pageSetup2"), undefined, () => setDialog("page"), <><FileCog {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.page")}</span></>)}
        {btn(t("layout.styles2"), undefined, () => setDialog("styles"), <><Type {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.styles")}</span></>)}
      </div>}
      {view.ruler ? <Ruler editor={editor} settings={settings} zoom={view.zoom} /> : null}
      {dialog === "paragraph" ? <ParagraphDialog editor={editor} onClose={() => setDialog(null)} /> : null}
      {dialog === "page" ? <PageSetupDialog editor={editor} settings={settings} onSettings={onSettings} onClose={() => setDialog(null)} /> : null}
      {dialog === "styles" ? <StylesDialog editor={editor} settings={settings} onSettings={onSettings} onClose={() => setDialog(null)} /> : null}
      {dialog === "table" ? <TableDialog editor={editor} onClose={() => setDialog(null)} /> : null}
      {dialog === "link" ? <LinkDialog editor={editor} style={settings.style} onClose={() => setDialog(null)} /> : null}
      {dialog === "bookmark" ? <BookmarkDialog editor={editor} onClose={() => setDialog(null)} /> : null}
      {dialog === "xref" ? <CrossRefDialog editor={editor} style={settings.style} onClose={() => setDialog(null)} /> : null}
      {dialog === "symbol" ? <SymbolDialog onPick={(ch) => { c().insertContent(ch).run(); }} onClose={() => setDialog(null)} /> : null}
      {dialog === "count" ? <WordCountDialog editor={editor} settings={settings} references={references} onClose={() => setDialog(null)} /> : null}
      {dialog === "shortcuts" ? <ShortcutsDialog onClose={() => setDialog(null)} /> : null}
    </>
  );
}

/** A menu bar: arrow keys move between menus and items, Escape closes, Enter runs. */
export function MenuBar({ menus }: { menus: [string, Item[]][] }) {
  const t = useT();
  const [open, setOpen] = useState<number | null>(null);
  const bar = useRef<HTMLDivElement>(null);
  const focusItem = (i: number) => {
    const items = bar.current?.querySelectorAll<HTMLButtonElement>(`[data-menu="${i}"] [role^="menuitem"]:not([disabled])`);
    items?.[0]?.focus();
  };
  useEffect(() => { if (open !== null) focusItem(open); }, [open]);
  useEffect(() => {
    if (open === null) return;
    const close = (e: MouseEvent) => { if (!bar.current?.contains(e.target as globalThis.Node)) setOpen(null); };
    const esc = (e: KeyboardEvent) => { if (e.key === "Escape") setOpen(null); };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", esc);
    return () => { document.removeEventListener("mousedown", close); document.removeEventListener("keydown", esc); };
  }, [open]);
  const tops = () => bar.current?.querySelectorAll<HTMLButtonElement>(".fo-menu-top") ?? [];
  return (
    <div className="fo-menubar" role="menubar" aria-label={t("layout.paperMenus")} ref={bar}>
      {menus.map(([name, items], i) => (
        <div key={name} className="fo-menu" data-menu={i}>
          <button type="button" role="menuitem" className="fo-menu-top" aria-haspopup="menu" aria-expanded={open === i}
            onMouseDown={(e) => e.preventDefault()} onClick={() => setOpen(open === i ? null : i)}
            onKeyDown={(e) => {
              const n = menus.length;
              if (e.key === "ArrowRight") { e.preventDefault(); tops()[(i + 1) % n]?.focus(); if (open !== null) setOpen((i + 1) % n); }
              if (e.key === "ArrowLeft") { e.preventDefault(); tops()[(i + n - 1) % n]?.focus(); if (open !== null) setOpen((i + n - 1) % n); }
              if (e.key === "ArrowDown") { e.preventDefault(); setOpen(i); }
            }}>{name}</button>
          {open === i ? (
            <div role="menu" aria-label={name} className="fo-menu-list" onKeyDown={(e) => {
              const els = [...(e.currentTarget.querySelectorAll<HTMLButtonElement>("[role^=menuitem]:not([disabled])"))];
              const at = els.indexOf(document.activeElement as HTMLButtonElement);
              if (e.key === "ArrowDown") { e.preventDefault(); els[(at + 1) % els.length]?.focus(); }
              if (e.key === "ArrowUp") { e.preventDefault(); els[(at - 1 + els.length) % els.length]?.focus(); }
              if (e.key === "Escape") { e.preventDefault(); setOpen(null); tops()[i]?.focus(); }
              if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
                e.preventDefault();
                const n = menus.length;
                const next = e.key === "ArrowRight" ? (i + 1) % n : (i + n - 1) % n;
                setOpen(next);
              }
            }}>
              {items.map((it, k) => it.sep ? <div key={k} role="separator" className="fo-menu-sep" /> : (
                <button key={k} type="button" role={it.checked === undefined ? "menuitem" : "menuitemcheckbox"}
                  aria-checked={it.checked} disabled={it.disabled} onMouseDown={(e) => e.preventDefault()}
                  onClick={() => { setOpen(null); it.run?.(); }}>
                  <span className="fo-menu-check" aria-hidden="true">{it.checked ? "✓" : ""}</span>
                  <span className="fo-grow">{it.label}</span>
                  {it.key ? <kbd>{keys(it.key)}</kbd> : null}
                </button>
              ))}
            </div>
          ) : null}
        </div>
      ))}
    </div>
  );
}

/** A palette of document colours from the tokens, plus a custom colour. */
export function Swatches({ label, palette, value, onPick, glyph }: {
  label: string; palette: Record<string, string>; value: string | null; onPick: (v: string | null) => void; glyph: React.ReactNode;
}) {
  const t = useT();
  const [open, setOpen] = useState(false);
  return (
    <span className="fo-swatches">
      <button type="button" aria-label={label} data-tip={label} aria-expanded={open} onMouseDown={(e) => e.preventDefault()} onClick={() => setOpen(!open)}>
        <span aria-hidden="true">{glyph}</span>
      </button>
      {open ? (
        <div className="fo-swatch-pop" role="group" aria-label={label}>
          {Object.entries(palette).map(([name, hex]) => (
            <button key={name} type="button" className="fo-swatch" aria-label={name} title={name} aria-pressed={value?.toLowerCase() === hex.toLowerCase()}
              data-colour={hex} ref={(el) => { if (el) el.style.setProperty("--swatch", hex); }}
              onMouseDown={(e) => e.preventDefault()} onClick={() => { onPick(hex); setOpen(false); }} />
          ))}
          <label className="fo-swatch-custom">{t("layout.custom2")}{" "}<input type="color" aria-label={t("layout.custom3", { labelToLowerCase: label.toLowerCase() })}
            onChange={(e) => onPick(e.target.value)} /></label>
          <button type="button" className="fo-quiet" onClick={() => { onPick(null); setOpen(false); }}>{t("layout.noneAsTheStyle")}</button>
        </div>
      ) : null}
    </span>
  );
}

export const BULLETS: [string, string][] = [["disc", "• Disc"], ["circle", "◦ Circle"], ["square", "▪ Square"], ["dash", "– Dash"]];
export const NUMBERS: [string, string][] = [["decimal", "1. 2. 3."], ["decimalParen", "1) 2) 3)"], ["lowerAlpha", "a. b. c."], ["lowerAlphaParen", "a) b) c)"],
  ["upperAlpha", "A. B. C."], ["lowerRoman", "i. ii. iii."], ["lowerRomanParen", "i) ii) iii)"], ["upperRoman", "I. II. III."], ["outline", "1. 1.1. 1.1.1."]];

export function ListStyle({ editor, bullet, ordered }: { editor: Editor; bullet: boolean; ordered: boolean }) {
  const t = useT();
  const c = () => editor.chain().focus();
  const pickBullet = (v: string) => {
    if (!editor.isActive("bulletList")) c().toggleBulletList().run();
    setParentAttrs(editor, "bulletList", { listStyle: v || null });
  };
  const pickNumber = (v: string) => {
    if (v === "restart" || v === "continue") { setParentAttrs(editor, "orderedList", { continueNumbering: v === "continue" ? true : null }); return; }
    if (!editor.isActive("orderedList")) c().toggleOrderedList().run();
    setParentAttrs(editor, "orderedList", { listStyle: v || null });
  };
  return (
    <>
      <button type="button" aria-label={t("layout.bulletedList")} data-tip={t("layout.bulletedList2", { keysModShift: keys("Mod+Shift+8") })} aria-pressed={bullet}
        onMouseDown={(e) => e.preventDefault()} onClick={() => c().toggleBulletList().run()}><List {...ICON} /></button>
      <select aria-label={t("layout.bulletStyle")} value="" onChange={(e) => pickBullet(e.target.value)}>
        <option value="" disabled>{t("layout.bullets")}</option>
        {BULLETS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
      <button type="button" aria-label={t("layout.numberedList")} data-tip={t("layout.numberedList2", { keysModShift: keys("Mod+Shift+7") })} aria-pressed={ordered}
        onMouseDown={(e) => e.preventDefault()} onClick={() => c().toggleOrderedList().run()}><ListOrdered {...ICON} /></button>
      <select aria-label={t("layout.numberingStyle")} value="" onChange={(e) => pickNumber(e.target.value)}>
        <option value="" disabled>{t("layout.numbering")}</option>
        {NUMBERS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        <option value="restart" disabled={!ordered}>{t("layout.restartAtTheListS")}</option>
        <option value="continue" disabled={!ordered}>{t("layout.continueFromTheListBefore")}</option>
      </select>
    </>
  );
}

/** A grid to choose a new table's size. */
export function TablePicker({ onPick }: { onPick: (rows: number, cols: number) => void }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState<[number, number]>([2, 2]);
  return (
    <span className="fo-swatches">
      <button type="button" aria-label={t("layout.insertTable")} aria-expanded={open} onMouseDown={(e) => e.preventDefault()} onClick={() => setOpen(!open)}><Table2 {...ICON} /><span className="fo-tw fo-tw-2">{t("layout.table2")}</span></button>
      {open ? (
        <div className="fo-swatch-pop fo-tablegrid" role="grid" aria-label={t("layout.tableSizeRowsByColumns", { at: at[0], at2: at[1] })}
          onKeyDown={(e) => {
            const [r, k] = at;
            if (e.key === "ArrowDown") setAt([Math.min(10, r + 1), k]);
            if (e.key === "ArrowUp") setAt([Math.max(1, r - 1), k]);
            if (e.key === "ArrowRight") setAt([r, Math.min(10, k + 1)]);
            if (e.key === "ArrowLeft") setAt([r, Math.max(1, k - 1)]);
            if (e.key === "Enter") { e.preventDefault(); onPick(r, k); setOpen(false); }
            if (e.key === "Escape") setOpen(false);
          }}>
          {Array.from({ length: 10 }, (_, r) => (
            <div role="row" key={r}>
              {Array.from({ length: 10 }, (_, k) => (
                <button key={k} type="button" role="gridcell" aria-label={t("layout.by", { r: r + 1, k: k + 1 })} tabIndex={r === 0 && k === 0 ? 0 : -1}
                  aria-selected={r < at[0] && k < at[1]} onMouseEnter={() => setAt([r + 1, k + 1])}
                  onMouseDown={(e) => e.preventDefault()} onClick={() => { onPick(r + 1, k + 1); setOpen(false); }} />
              ))}
            </div>
          ))}
          <div className="fo-muted" aria-live="polite">{at[0]} × {at[1]}</div>
        </div>
      ) : null}
    </span>
  );
}

/** The ruler: the current paragraph's indents (drag or arrow keys) and its tab stops (click to
 *  add, double-click a stop to remove it). */
export function Ruler({ editor, settings, zoom }: { editor: Editor; settings: DocumentSettings; zoom: number }) {
  const t = useT();
  const look = useEditorState({ editor, selector: ({ editor: e }) => selectionLook(e).block });
  const page = resolvePage(settings);
  const [w] = pageSize(page);
  const left = page.margin_left ?? 72;
  const right = page.margin_right ?? 72;
  const width = w - left - right;
  const style = resolveStyles(settings).normal;
  const indL = (look.indentLeft as number | null) ?? style.indent_left;
  const indR = (look.indentRight as number | null) ?? style.indent_right;
  const first = (look.indentFirst as number | null) ?? style.indent_first;
  const tabs = (look.tabs as number[] | null) ?? [];
  const bar = useRef<HTMLDivElement>(null);
  // The ruler is drawn over the page itself (ADR-0062): it measures the sheet and its text column
  // where they are on screen, so it stays on the page's edges at every zoom, text size, window
  // width and with any panel open. 0 is the left margin; the margins are shaded.
  const [box, setBox] = useState<{ x: number; w: number; text: number; k: number } | null>(null);
  useEffect(() => {
    const prose = editor.view.dom as HTMLElement;
    const sheet = prose.closest<HTMLElement>(".fo-sheet");
    const scroller = sheet?.parentElement ?? null;
    const measure = () => {
      const b = bar.current?.getBoundingClientRect();
      if (!b || !sheet) return;
      const s = sheet.getBoundingClientRect();
      const t = prose.getBoundingClientRect();
      if (!s.width || !t.width) return;
      const next = { x: Math.round((s.left - b.left) * 10) / 10, w: Math.round(s.width * 10) / 10, text: Math.round((t.left - s.left) * 10) / 10, k: t.width / width };
      setBox((cur) => (cur && cur.x === next.x && cur.w === next.w && cur.text === next.text && Math.abs(cur.k - next.k) < 1e-4 ? cur : next));
    };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    for (const el of [bar.current, sheet, prose, scroller]) if (el) ro.observe(el);
    scroller?.addEventListener("scroll", measure, { passive: true });
    window.addEventListener("resize", measure);
    return () => { ro.disconnect(); scroller?.removeEventListener("scroll", measure); window.removeEventListener("resize", measure); };
  }, [editor, width, zoom]);
  const k = box?.k ?? zoom;
  const px = (pt: number) => (box?.text ?? 0) + pt * k;
  const at = (clientX: number) => {
    const t = (editor.view.dom as HTMLElement).getBoundingClientRect();
    if (!t.width) return 0;
    return Math.round(((clientX - t.left) / k) / 3) * 3;
  };
  const drag = (set: (pt: number) => void) => (e: React.PointerEvent) => {
    e.preventDefault();
    const move = (ev: PointerEvent) => set(at(ev.clientX));
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const clamp = (v: number) => Math.max(-144, Math.min(width - 36, v));
  const marker = (label: string, value: number, x: number, set: (v: number) => void, cls: string) => (
    <span role="slider" tabIndex={0} aria-label={label} aria-valuemin={-144} aria-valuemax={Math.round(width)} aria-valuenow={Math.round(value)}
      aria-valuetext={t("layout.inches", { valueToFixed: (value / 72).toFixed(2) })} className={`fo-ruler-mark ${cls}`}
      ref={(el) => { if (el) el.style.setProperty("--at", `${px(x)}px`); }}
      onPointerDown={drag((pt) => set(clamp(pt)))}
      onKeyDown={(e) => {
        if (e.key === "ArrowLeft") { e.preventDefault(); set(clamp(value - 6)); }
        if (e.key === "ArrowRight") { e.preventDefault(); set(clamp(value + 6)); }
      }} />
  );
  // Half-inch ticks across the whole page, numbered in inches from the left margin.
  const ticks: number[] = [];
  for (let i = -Math.floor(left / 36); i * 36 <= width + right; i += 1) ticks.push(i);
  return (
    <div className="fo-ruler" aria-label={t("layout.ruler")} role="group" ref={bar}>
      <div className="fo-ruler-track" data-measured={box ? "" : undefined}
        ref={(el) => { if (el && box) { el.style.setProperty("--x", `${box.x}px`); el.style.setProperty("--pw", `${box.w}px`); } }}
        onClick={(e) => {
          if ((e.target as HTMLElement).classList.contains("fo-ruler-mark")) return;
          const pt = at(e.clientX);
          if (pt > 0 && pt < width) setBlockAttrs(editor, { tabs: [...tabs, pt].sort((a, b) => a - b).slice(0, 20) });
        }}>
        <span className="fo-ruler-margin" aria-hidden="true" ref={(el) => { if (el) { el.style.setProperty("--at", "0px"); el.style.setProperty("--len", `${px(0)}px`); } }} />
        <span className="fo-ruler-margin" aria-hidden="true" ref={(el) => { if (el) { el.style.setProperty("--at", `${px(width)}px`); el.style.setProperty("--len", `calc(100% - ${px(width)}px)`); } }} />
        {ticks.map((i) => (
          <span key={i} className={i % 2 === 0 ? "fo-ruler-tick fo-ruler-inch" : "fo-ruler-tick"} aria-hidden="true"
            ref={(el) => { if (el) el.style.setProperty("--at", `${px(i * 36)}px`); }}>{i % 2 === 0 && i !== 0 ? Math.abs(i / 2) : ""}</span>
        ))}
        {marker(t("layout.leftIndent"), indL, indL, (v) => setBlockAttrs(editor, { indentLeft: v }), "fo-ruler-left")}
        {marker(t("layout.firstLineIndent"), first, indL + first, (v) => setBlockAttrs(editor, { indentFirst: v - indL }), "fo-ruler-first")}
        {marker(t("layout.rightIndent"), indR, width - indR, (v) => setBlockAttrs(editor, { indentRight: Math.max(0, width - v) }), "fo-ruler-right")}
        {tabs.map((tx) => (
          <span key={tx} className="fo-ruler-tab" role="button" tabIndex={0} aria-label={t("layout.tabStopAtInchesPress", { txToFixed: (tx / 72).toFixed(2) })}
            ref={(el) => { if (el) el.style.setProperty("--at", `${px(tx)}px`); }}
            onDoubleClick={(e) => { e.stopPropagation(); setBlockAttrs(editor, { tabs: tabs.filter((x) => x !== tx) }); }}
            onKeyDown={(e) => { if (e.key === "Delete" || e.key === "Backspace") setBlockAttrs(editor, { tabs: tabs.filter((x) => x !== tx) }); }} />
        ))}
      </div>
    </div>
  );
}

// ---- dialogs -----------------------------------------------------------------------------------

export function Dialog({ title, children, onClose, onSubmit, submit = t("layout.apply"), error }: {
  title: string; children: React.ReactNode; onClose: () => void; onSubmit?: () => void | Promise<void>; submit?: string; error?: string | null;
}) {
  const t = useT();
  const id = useMemo(() => `fo-dlg-${Math.random().toString(36).slice(2)}`, []);
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
      <div className="fo-dialog fo-dialog-wide" role="dialog" aria-modal="true" aria-labelledby={id}>
      <form onSubmit={(e) => { e.preventDefault(); void onSubmit?.(); }}>
        <h2 id={id}>{title}</h2>
        {children}
        {error ? <p className="fo-muted" role="alert">{error}</p> : null}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-secondary" onClick={onClose}>{onSubmit ? t("layout.cancel") : t("layout.close")}</button>
          {onSubmit ? <button type="submit" className="fo-primary">{submit}</button> : null}
        </div>
      </form>
      </div>
    </div>
  );
}

const failure = (e: unknown) => (e instanceof Error ? e.message : (e as { summary?: string }).summary ?? t("layout.notSaved"));

/** A number field in points (empty: as the style sets it). */
function Pt({ label, value, onChange, min = -144, max = 720, step = 1, unit = "pt", hint, wide }: {
  label: string; value: number | null | undefined; onChange: (v: number | null) => void; min?: number; max?: number; step?: number; unit?: string; hint?: string; wide?: boolean;
}) {
  return (
    <label className="fo-field fo-field-inline">
      <span>{label}</span>
      <input type="number" className={wide ? "fo-num-wide" : undefined} aria-label={label} value={value ?? ""} min={min} max={max} step={step} placeholder={hint ?? t("layout.hintStyle")}
        onChange={(e) => onChange(e.target.value === "" ? null : Number(e.target.value))} />
      <span className="fo-muted">{unit}</span>
    </label>
  );
}

function Tri({ label, value, onChange }: { label: string; value: boolean | null | undefined; onChange: (v: boolean | null) => void }) {
  const t = useT();
  return (
    <label className="fo-field fo-field-inline">
      <span>{label}</span>
      <select value={value === null || value === undefined ? "" : value ? "yes" : "no"} onChange={(e) => onChange(e.target.value === "" ? null : e.target.value === "yes")}>
        <option value="">{t("layout.asTheStyle")}</option><option value="yes">{t("layout.yes")}</option><option value="no">{t("layout.no")}</option>
      </select>
    </label>
  );
}

export function ParagraphDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const start = selectionLook(editor).block;
  const [a, setA] = useState<Record<string, unknown>>(() => ({ ...start }));
  const set = (k: string) => (v: unknown) => setA({ ...a, [k]: v });
  const n = (k: string) => a[k] as number | null;
  const b = (k: string) => a[k] as boolean | null;
  const firstKind = n("indentFirst") === null ? "" : (n("indentFirst") ?? 0) < 0 ? "hanging" : "first";
  const [tabText, setTabText] = useState(((start.tabs as number[] | null) ?? []).join(", "));
  const apply = () => {
    const tabs = tabText.split(/[,\s]+/).filter(Boolean).map(Number).filter((x) => x >= 0 && x <= 1440);
    setBlockAttrs(editor, {
      textAlign: a.textAlign ?? null, lineHeight: n("lineHeight"), spaceBefore: n("spaceBefore"), spaceAfter: n("spaceAfter"),
      indentLeft: n("indentLeft"), indentRight: n("indentRight"), indentFirst: n("indentFirst"), keepNext: b("keepNext"),
      keepLines: b("keepLines"), pageBreakBefore: b("pageBreakBefore"), widowControl: b("widowControl"), tabs: tabs.length ? tabs.slice(0, 20) : null,
    });
    editor.commands.focus();
    onClose();
  };
  return (
    <Dialog title={t("layout.paragraph2")} onClose={onClose} onSubmit={apply}>
      <p className="fo-muted">{t("layout.emptyFieldsFollowTheParagraph")}</p>
      <fieldset><legend>{t("layout.alignmentAndSpacing")}</legend>
        <label className="fo-field fo-field-inline"><span>{t("layout.alignment")}</span>
          <select value={(a.textAlign as string | null) ?? ""} onChange={(e) => set("textAlign")(e.target.value || null)} autoFocus>
            <option value="">{t("layout.asTheStyle")}</option><option value="left">{t("layout.left")}</option><option value="center">{t("layout.centred")}</option>
            <option value="right">{t("layout.right")}</option><option value="justify">{t("layout.justified")}</option>
          </select></label>
        <label className="fo-field fo-field-inline"><span>{t("layout.lineSpacing")}</span>
          <select value={n("lineHeight") === null ? "" : [1, 1.15, 1.5, 2].includes(n("lineHeight")!) ? String(n("lineHeight")) : "custom"}
            onChange={(e) => set("lineHeight")(e.target.value === "" ? null : e.target.value === "custom" ? (n("lineHeight") ?? 1.25) : Number(e.target.value))}>
            <option value="">{t("layout.asTheStyle")}</option><option value="1">{t("layout.single")}</option><option value="1.15">1.15</option>
            <option value="1.5">{t("layout.15Lines")}</option><option value="2">{t("layout.double")}</option><option value="custom">{t("layout.multiple")}</option>
          </select></label>
        {n("lineHeight") !== null && ![1, 1.15, 1.5, 2].includes(n("lineHeight")!) ?
          <Pt label={t("layout.multipleOfSingle")} value={n("lineHeight")} onChange={set("lineHeight")} min={0.5} max={5} step={0.05} unit="×" /> : null}
        <Pt label={t("layout.spaceBefore")} value={n("spaceBefore")} onChange={set("spaceBefore")} min={0} />
        <Pt label={t("layout.spaceAfter")} value={n("spaceAfter")} onChange={set("spaceAfter")} min={0} />
      </fieldset>
      <fieldset><legend>{t("layout.indents")}</legend>
        <Pt label={t("layout.left")} value={n("indentLeft")} onChange={set("indentLeft")} />
        <Pt label={t("layout.right")} value={n("indentRight")} onChange={set("indentRight")} />
        <label className="fo-field fo-field-inline"><span>{t("layout.special")}</span>
          <select value={firstKind} onChange={(e) => {
            const v = Math.abs(n("indentFirst") ?? 36) || 36;
            set("indentFirst")(e.target.value === "" ? null : e.target.value === "none" ? 0 : e.target.value === "hanging" ? -v : v);
          }}>
            <option value="">{t("layout.asTheStyle")}</option><option value="none">{t("layout.none")}</option><option value="first">{t("layout.firstLine")}</option><option value="hanging">{t("layout.hanging")}</option>
          </select></label>
        {n("indentFirst") !== null && n("indentFirst") !== 0 ?
          <Pt label={t("layout.by2")} value={Math.abs(n("indentFirst")!)} min={0} onChange={(v) => set("indentFirst")(v === null ? null : firstKind === "hanging" ? -v : v)} /> : null}
        <label className="fo-field fo-field-inline"><span>{t("layout.tabStops")}</span>
          <input aria-label={t("layout.tabStops")} value={tabText} onChange={(e) => setTabText(e.target.value)} placeholder="e.g. 72, 216" aria-describedby="fo-tabs-hint" />
          <span className="fo-muted" id="fo-tabs-hint">{t("layout.pointsFromTheLeftMargin")}</span></label>
      </fieldset>
      <fieldset><legend>{t("layout.lineAndPageBreaks")}</legend>
        <Tri label={t("layout.widowAndOrphanControl")} value={b("widowControl")} onChange={set("widowControl")} />
        <Tri label={t("layout.keepWithNext")} value={b("keepNext")} onChange={set("keepNext")} />
        <Tri label={t("layout.keepLinesTogether")} value={b("keepLines")} onChange={set("keepLines")} />
        <Tri label={t("layout.pageBreakBefore")} value={b("pageBreakBefore")} onChange={set("pageBreakBefore")} />
      </fieldset>
    </Dialog>
  );
}

/** The section the cursor is in: the section break before it (null for the first section). */
function sectionAt(editor: Editor): { pos: number; setup: SectionSetup; kind: string } | null {
  const at = editor.state.selection.from;
  let found: { pos: number; setup: SectionSetup; kind: string } | null = null;
  editor.state.doc.descendants((n, pos) => {
    if (pos >= at) return false;
    if (n.type.name === "sectionBreak") found = { pos, setup: (n.attrs.setup as SectionSetup | null) ?? {}, kind: n.attrs.kind as string };
    return n.type.name !== "sectionBreak";
  });
  return found;
}

const sizeNames = (): [string, string][] => [["letter", t("layout.usLetter")], ["a4", "A4 (210 × 297 mm)"], ["legal", t("layout.legal")], ["a5", "A5 (148 × 210 mm)"], ["custom", t("layout.custom")]];
const margins = (): [string, number[]][] => [[t("layout.marginsNormal"), [72, 72, 72, 72]], [t("layout.marginsNarrow"), [36, 36, 36, 36]], [t("layout.moderate"), [72, 72, 54, 54]], [t("layout.wide"), [72, 72, 144, 144]]];

function HfFields({ label, value, onChange }: { label: string; value: HeaderFooterText | undefined; onChange: (v: HeaderFooterText | undefined) => void }) {
  const t = useT();
  const v = value ?? { left: "", center: "", right: "" };
  const set = (k: keyof HeaderFooterText) => (e: React.ChangeEvent<HTMLInputElement>) => onChange({ ...v, [k]: e.target.value });
  return (
    <div className="fo-hf-row" role="group" aria-label={label}>
      <span>{label}</span>
      <input aria-label={t("layout.left2", { label })} value={v.left} maxLength={200} onChange={set("left")} />
      <input aria-label={t("layout.centre", { label })} value={v.center} maxLength={200} onChange={set("center")} />
      <input aria-label={t("layout.right2", { label })} value={v.right} maxLength={200} onChange={set("right")} />
    </div>
  );
}

export function PageSetupDialog({ editor, settings, onSettings, onClose }: {
  editor: Editor; settings: DocumentSettings; onSettings: (s: DocumentSettings) => Promise<void>; onClose: () => void;
}) {
  const t = useT();
  const section = useMemo(() => sectionAt(editor), [editor]);
  const [scope, setScope] = useState<"paper" | "section">(section ? "section" : "paper");
  const base = resolvePage(settings);
  const [p, setP] = useState<SectionSetup>(() => (scope === "section" && section ? { ...section.setup } : { ...(settings.layout?.page ?? {}) }));
  const [kind, setKind] = useState(section?.kind ?? "nextPage");
  const [error, setError] = useState<string | null>(null);
  const shown = { ...base, ...Object.fromEntries(Object.entries(p).filter(([, v]) => v !== undefined && v !== null)) } as SectionSetup;
  const set = <K extends keyof SectionSetup>(k: K) => (v: SectionSetup[K] | null) => {
    const next = { ...p };
    if (v === null || v === undefined) delete next[k]; else next[k] = v as never;
    setP(next);
  };
  const apply = async () => {
    setError(null);
    try {
      if (scope === "section" && section) {
        editor.view.dispatch(editor.state.tr.setNodeAttribute(section.pos, "setup", Object.keys(p).length ? p : null).setNodeAttribute(section.pos, "kind", kind));
      } else {
        await onSettings({ ...settings, layout: { styles: {}, ...settings.layout, page: p } });
      }
      onClose();
    } catch (e) { setError(failure(e)); }
  };
  return (
    <Dialog title={t("layout.pageSetup2")} onClose={onClose} onSubmit={apply} error={error}>
      {section ? (
        <label className="fo-field fo-field-inline"><span>{t("layout.applyTo")}</span>
          <select value={scope} onChange={(e) => { const sc = e.target.value as "paper" | "section"; setScope(sc); setP(sc === "section" ? { ...section.setup } : { ...(settings.layout?.page ?? {}) }); }}>
            <option value="section">{t("layout.thisSectionFromTheSection")}</option>
            <option value="paper">{t("layout.theFirstSectionAndWhat")}</option>
          </select></label>
      ) : null}
      {section ? (
        <p className="fo-field-note">{scope === "section" ? t("layout.scopeSectionNote") : t("layout.scopePaperNote")}</p>
      ) : <p className="fo-muted">{t("layout.theseSettingsApplyToThe")}</p>}
      {scope === "section" && section ? (
        <label className="fo-field fo-field-inline"><span>{t("layout.sectionStarts")}</span>
          <select value={kind} onChange={(e) => setKind(e.target.value)}>
            <option value="nextPage">{t("layout.onTheNextPage")}</option><option value="continuous">{t("layout.onTheSamePageContinuous")}</option>
            <option value="oddPage">{t("layout.onTheNextOddPage")}</option><option value="evenPage">{t("layout.onTheNextEvenPage")}</option>
          </select></label>
      ) : null}
      <fieldset><legend>{t("layout.paper")}</legend>
        <label className="fo-field fo-field-inline"><span>{t("layout.size")}</span>
          <select value={shown.size ?? "letter"} onChange={(e) => set("size")(e.target.value as SectionSetup["size"] & string)} autoFocus>
            {sizeNames().map(([v, l]) => <option key={v} value={v}>{l}</option>)}
          </select></label>
        {shown.size === "custom" ? <>
          <Pt label={t("layout.width")} value={p.width ?? null} onChange={(v) => set("width")(v)} min={144} max={1728} unit="pt" hint="612" />
          <Pt label={t("layout.height")} value={p.height ?? null} onChange={(v) => set("height")(v)} min={144} max={1728} unit="pt" hint="792" />
        </> : null}
        <label className="fo-field fo-field-inline"><span>{t("layout.orientation")}</span>
          <select value={shown.orientation ?? "portrait"} onChange={(e) => set("orientation")(e.target.value as "portrait" | "landscape")}>
            <option value="portrait">{t("layout.portrait")}</option><option value="landscape">{t("layout.landscape")}</option>
          </select></label>
      </fieldset>
      <fieldset><legend>{t("layout.margins")}</legend>
        <label className="fo-field fo-field-inline"><span>{t("layout.preset")}</span>
          <select value="" onChange={(e) => {
            const m = margins().find(([l]) => l === e.target.value)?.[1];
            if (m) setP({ ...p, margin_top: m[0]!, margin_bottom: m[1]!, margin_left: m[2]!, margin_right: m[3]! });
          }}>
            <option value="">{t("layout.choose")}</option>{margins().map(([l]) => <option key={l}>{l}</option>)}
          </select></label>
        <Pt label={t("layout.top")} value={p.margin_top ?? null} onChange={set("margin_top")} min={0} max={288} hint={String(shown.margin_top)} />
        <Pt label={t("layout.bottom")} value={p.margin_bottom ?? null} onChange={set("margin_bottom")} min={0} max={288} hint={String(shown.margin_bottom)} />
        <Pt label={shown.mirror_margins ? t("layout.inside") : t("layout.left")} value={p.margin_left ?? null} onChange={set("margin_left")} min={0} max={288} hint={String(shown.margin_left)} />
        <Pt label={shown.mirror_margins ? t("layout.outside") : t("layout.right")} value={p.margin_right ?? null} onChange={set("margin_right")} min={0} max={288} hint={String(shown.margin_right)} />
        <Pt label={t("layout.gutter")} value={p.gutter ?? null} onChange={set("gutter")} min={0} max={144} hint="0" />
        <label className="fo-check"><input type="checkbox" checked={!!shown.mirror_margins} onChange={(e) => set("mirror_margins")(e.target.checked)} />{" "}{t("layout.mirrorMarginsFacingPages")}</label>
      </fieldset>
      <fieldset><legend>{t("layout.columns")}</legend>
        <label className="fo-field fo-field-inline"><span>{t("layout.columns")}</span>
          <select value={shown.columns ?? 1} onChange={(e) => set("columns")(Number(e.target.value))}>
            <option value={1}>{t("layout.one")}</option><option value={2}>{t("layout.two")}</option><option value={3}>{t("layout.three")}</option>
          </select></label>
        <Pt label={t("layout.spaceBetween")} value={p.column_gap ?? null} onChange={set("column_gap")} min={0} max={144} hint="36" />
      </fieldset>
      <fieldset><legend>{t("layout.headersAndFooters")}</legend>
        <p className="fo-muted">{t("layout.leftCentreAndRightFields", { fields: "{page}, {pages}, {title}, {author}, {running_head}" })}</p>
        <HfFields label={t("layout.header")} value={p.header} onChange={(v) => set("header")(v ?? null)} />
        <HfFields label={t("layout.footer")} value={p.footer} onChange={(v) => set("footer")(v ?? null)} />
        <label className="fo-check"><input type="checkbox" checked={!!shown.different_first_page} onChange={(e) => set("different_first_page")(e.target.checked)} />{" "}{t("layout.differentFirstPage")}</label>
        {shown.different_first_page ? <>
          <HfFields label={t("layout.firstPageHeader")} value={p.first_header} onChange={(v) => set("first_header")(v ?? null)} />
          <HfFields label={t("layout.firstPageFooter")} value={p.first_footer} onChange={(v) => set("first_footer")(v ?? null)} />
        </> : null}
        <label className="fo-check"><input type="checkbox" checked={!!shown.different_odd_even} onChange={(e) => set("different_odd_even")(e.target.checked)} />{" "}{t("layout.differentOddAndEvenPages")}</label>
        {shown.different_odd_even ? <>
          <HfFields label={t("layout.evenPageHeader")} value={p.even_header} onChange={(v) => set("even_header")(v ?? null)} />
          <HfFields label={t("layout.evenPageFooter")} value={p.even_footer} onChange={(v) => set("even_footer")(v ?? null)} />
        </> : null}
      </fieldset>
      <fieldset><legend>{t("layout.pageNumbersAndLineNumbers")}</legend>
        <label className="fo-field fo-field-inline"><span>{t("layout.numberFormat")}</span>
          <select value={shown.page_number_format ?? "decimal"} onChange={(e) => set("page_number_format")(e.target.value as SectionSetup["page_number_format"] & string)}>
            <option value="decimal">1, 2, 3</option><option value="lower_roman">{t("layout.iIiIii")}</option><option value="upper_roman">{t("layout.iIiIii2")}</option>
            <option value="lower_letter">a, b, c</option><option value="upper_letter">A, B, C</option>
          </select></label>
        <Pt label={t("layout.restartAt")} value={p.page_number_start ?? null} onChange={(v) => set("page_number_start")(v === null ? null : Math.max(0, Math.round(v)))} min={0} max={100000} unit="" hint={t("layout.hintContinue")} wide />
        <label className="fo-check"><input type="checkbox" checked={!!shown.line_numbers} onChange={(e) => set("line_numbers")(e.target.checked)} />{" "}{t("layout.lineNumbers")}</label>
        {shown.line_numbers ? (
          <label className="fo-field fo-field-inline"><span>{t("layout.restartLineNumbers")}</span>
            <select value={shown.line_number_restart ?? "page"} onChange={(e) => set("line_number_restart")(e.target.value as SectionSetup["line_number_restart"] & string)}>
              <option value="page">{t("layout.eachPage")}</option><option value="section">{t("layout.eachSection")}</option><option value="continuous">{t("layout.never")}</option>
            </select></label>
        ) : null}
      </fieldset>
    </Dialog>
  );
}

const STYLE_FIELDS: { key: keyof ParagraphStyle; label: string; kind: "pt" | "bool" | "align" | "font" | "colour" | "line" | "size" }[] = [
  { key: "font", get label() { return t("layout.typeface"); }, kind: "font" }, { key: "size", get label() { return t("layout.size"); }, kind: "size" }, { key: "bold", get label() { return t("layout.bold"); }, kind: "bool" },
  { key: "italic", get label() { return t("layout.italic"); }, kind: "bool" }, { key: "underline", get label() { return t("layout.underline"); }, kind: "bool" }, { key: "small_caps", get label() { return t("layout.smallCapitals"); }, kind: "bool" },
  { key: "color", get label() { return t("layout.colour"); }, kind: "colour" }, { key: "align", get label() { return t("layout.alignment"); }, kind: "align" }, { key: "line_spacing", get label() { return t("layout.lineSpacing"); }, kind: "line" },
  { key: "space_before", get label() { return t("layout.spaceBefore"); }, kind: "pt" }, { key: "space_after", get label() { return t("layout.spaceAfter"); }, kind: "pt" }, { key: "indent_left", get label() { return t("layout.leftIndent"); }, kind: "pt" },
  { key: "indent_right", get label() { return t("layout.rightIndent"); }, kind: "pt" }, { key: "indent_first", get label() { return t("layout.firstLineNegativeHanging"); }, kind: "pt" },
  { key: "keep_next", get label() { return t("layout.keepWithNext"); }, kind: "bool" }, { key: "keep_lines", get label() { return t("layout.keepLinesTogether"); }, kind: "bool" },
  { key: "page_break_before", get label() { return t("layout.pageBreakBefore"); }, kind: "bool" }, { key: "widow_control", get label() { return t("layout.widowAndOrphanControl"); }, kind: "bool" },
];

export function StylesDialog({ editor, settings, onSettings, onClose }: {
  editor: Editor; settings: DocumentSettings; onSettings: (s: DocumentSettings) => Promise<void>; onClose: () => void;
}) {
  const t = useT();
  const [layout, setLayout] = useState(settings.layout ?? { page: {}, styles: {} });
  const [id, setId] = useState<StyleId>(() => {
    const look = selectionLook(editor);
    return (look.blockType === "heading" ? `heading${look.block.level as number}` : (look.block.styleId as StyleId | null) ?? "normal") as StyleId;
  });
  const [error, setError] = useState<string | null>(null);
  const draft: DocumentSettings = { ...settings, layout };
  const resolved = resolveStyles(draft)[id];
  const own = layout.styles?.[id] ?? {};
  const setField = (k: keyof ParagraphStyle, v: unknown) => {
    const next: Record<string, unknown> = { ...own };
    if (v === null || v === "" || v === undefined) delete next[k]; else next[k] = v;
    setLayout(withStyle(draft, id, next as ParagraphStyle));
  };
  const fromSelection = () => {
    const look = selectionLook(editor);
    const marks = Object.fromEntries(editor.state.selection.$from.marks().map((m) => [m.type.name, m.type.name === "textStyle" ? null : true]));
    const change = styleFromParagraph(look.block, { ...marks, ...look.textStyle });
    setLayout(withStyle(draft, id, { ...own, ...change }));
  };
  const preset = (k: string) => {
    if (k === "ieee_conference") setLayout({ ...PRESETS.ieee_conference });
    else setLayout({ preset: k as DocumentSettings["style"], page: {}, styles: {} });
  };
  const save = async () => {
    setError(null);
    try { await onSettings({ ...settings, layout }); onClose(); } catch (e) { setError(failure(e)); }
  };
  return (
    <Dialog title={t("layout.stylesAndPresets2")} onClose={onClose} onSubmit={save} submit={t("layout.saveStyles")} error={error}>
      <label className="fo-field fo-field-inline"><span>{t("layout.styleGuidePreset")}</span>
        <select value="" onChange={(e) => e.target.value && preset(e.target.value)}>
          <option value="">{t("layout.applyAPreset")}</option><option value="apa7">{t("layout.apa7")}</option><option value="mla9">{t("layout.mla9")}</option>
          <option value="chicago17">{t("layout.chicago17")}</option><option value="ieee">{t("layout.ieeeStudentPaper")}</option><option value="ieee_conference">{t("layout.ieeeConferenceTwoColumns10")}</option>
        </select></label>
      <p className="fo-muted">{t("layout.aPresetReplacesYourStyle")}</p>
      <label className="fo-field fo-field-inline"><span>{t("layout.style2")}</span>
        <select value={id} onChange={(e) => setId(e.target.value as StyleId)} autoFocus>
          {STYLE_IDS.map((s) => <option key={s} value={s}>{STYLE_NAMES[s]}{layout.styles?.[s] ? t("layout.changed") : ""}</option>)}
        </select></label>
      <div className="fo-dialog-row">
        <button type="button" onClick={fromSelection}>{t("layout.updateToMatchTheSelection")}</button>
        <button type="button" onClick={() => setLayout(withStyle(draft, id, {}))} disabled={!layout.styles?.[id]}>{t("layout.resetToTheStyleGuide")}</button>
      </div>
      <p className="fo-muted">{t("layout.fieldsShowTheStyleAs")}</p>
      <div className="fo-style-grid">
        {STYLE_FIELDS.map((f) => {
          const v = resolved[f.key];
          const changed = own[f.key] !== undefined;
          const lab = `${f.label}${changed ? " (changed)" : ""}`;
          if (f.kind === "bool") return <label key={f.key} className="fo-check"><input type="checkbox" checked={!!v} onChange={(e) => setField(f.key, e.target.checked)} /> {lab}</label>;
          if (f.kind === "font") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v)} onChange={(e) => setField(f.key, e.target.value)}>{FONTS.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}</select></label>;
          if (f.kind === "align") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v)} onChange={(e) => setField(f.key, e.target.value)}><option value="left">{t("layout.left")}</option><option value="center">{t("layout.centred")}</option><option value="right">{t("layout.right")}</option><option value="justify">{t("layout.justified")}</option></select></label>;
          if (f.kind === "colour") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v).toUpperCase()} onChange={(e) => setField(f.key, e.target.value)}>{Object.entries(documentText).map(([n, h]) => <option key={h} value={h.toUpperCase()}>{n}</option>)}{!Object.values(documentText).map((h) => h.toUpperCase()).includes(String(v).toUpperCase()) ? <option value={String(v).toUpperCase()}>{String(v)}</option> : null}</select></label>;
          const range = f.kind === "size" ? { min: 1, max: 400, step: 0.5 } : f.kind === "line" ? { min: 0.5, max: 5, step: 0.05 } : { min: f.key === "indent_first" ? -720 : f.key.startsWith("space") ? 0 : -144, max: 720, step: 1 };
          return <Pt key={f.key} label={lab} value={v as number} onChange={(x) => setField(f.key, x)} {...range} unit={f.kind === "line" ? "×" : "pt"} />;
        })}
      </div>
    </Dialog>
  );
}

export function TableDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const tableAttrs = () => {
    const { $from } = editor.state.selection;
    for (let d = $from.depth; d > 0; d -= 1) if ($from.node(d).type.name === "table") return $from.node(d).attrs;
    return {};
  };
  const cellAttrs = () => {
    const { $from } = editor.state.selection;
    for (let d = $from.depth; d > 0; d -= 1) if (["tableCell", "tableHeader"].includes($from.node(d).type.name)) return $from.node(d).attrs;
    return {};
  };
  const tx = tableAttrs();
  const cell = cellAttrs();
  const [title, setTitle] = useState((tx.tableTitle as string | null) ?? "");
  const [borders, setBorders] = useState((tx.borders as string | null) ?? "academic");
  const [repeat, setRepeat] = useState(tx.repeatHeader !== false);
  const [width, setWidth] = useState<number | null>(((cell.colwidth as number[] | null) ?? [])[0] ?? null);
  const c = () => editor.chain().focus();
  const apply = () => {
    setParentAttrs(editor, "table", { tableTitle: title.trim() || null, borders: borders === "academic" ? null : borders, repeatHeader: repeat ? null : false });
    if (width !== null) c().setCellAttribute("colwidth", [Math.max(20, Math.min(2000, width))]).run();
    onClose();
  };
  const cellBtn = (label: string, run: () => void) => <button type="button" onClick={run}>{label}</button>;
  return (
    <Dialog title={t("layout.table2")} onClose={onClose} onSubmit={apply}>
      <label className="fo-field"><span>{t("layout.titleNumberedLikeFiguresTable")}</span>
        <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} autoFocus /></label>
      <label className="fo-field fo-field-inline"><span>{t("layout.borders")}</span>
        <select value={borders} onChange={(e) => setBorders(e.target.value)}>
          <option value="academic">{t("layout.academicRulesAboveBelowAnd")}</option><option value="all">{t("layout.allCells")}</option>
          <option value="outer">{t("layout.outsideOnly")}</option><option value="horizontal">{t("layout.betweenRows")}</option><option value="none">{t("layout.none")}</option>
        </select></label>
      {borders === "academic" ? <p className="fo-field-note">{t("layout.academicNote")}</p> : null}
      <label className="fo-check"><input type="checkbox" checked={repeat} onChange={(e) => setRepeat(e.target.checked)} />{" "}{t("layout.repeatTheHeaderRowOn")}</label>
      <Pt label={t("layout.thisColumnSWidth")} value={width} onChange={setWidth} min={20} max={2000} unit="px" hint={t("layout.hintEven")} />
      <fieldset><legend>{t("layout.rowsColumnsAndCells")}</legend>
        <div className="fo-dialog-row">
          {cellBtn(t("layout.rowAbove"), () => c().addRowBefore().run())}{cellBtn(t("layout.rowBelow"), () => c().addRowAfter().run())}{cellBtn(t("layout.deleteRow"), () => c().deleteRow().run())}
          {cellBtn(t("layout.columnLeft"), () => c().addColumnBefore().run())}{cellBtn(t("layout.columnRight"), () => c().addColumnAfter().run())}{cellBtn(t("layout.deleteColumn"), () => c().deleteColumn().run())}
        </div>
        <div className="fo-dialog-row">
          {cellBtn(t("layout.mergeCells"), () => c().mergeCells().run())}{cellBtn(t("layout.splitCell"), () => c().splitCell().run())}
          {cellBtn(t("layout.headerRowOnOff"), () => c().toggleHeaderRow().run())}{cellBtn(t("layout.deleteTable"), () => { c().deleteTable().run(); onClose(); })}
        </div>
        <div className="fo-dialog-row">
          <label className="fo-field fo-field-inline"><span>{t("layout.cellAlignment")}</span>
            <select defaultValue={(cell.align as string | null) ?? ""} onChange={(e) => c().setCellAttribute("align", e.target.value || null).run()}>
              <option value="">{t("layout.left")}</option><option value="center">{t("layout.centred")}</option><option value="right">{t("layout.right")}</option></select></label>
          <label className="fo-field fo-field-inline"><span>{t("layout.vertical")}</span>
            <select defaultValue={(cell.valign as string | null) ?? ""} onChange={(e) => c().setCellAttribute("valign", e.target.value || null).run()}>
              <option value="">{t("layout.top")}</option><option value="middle">{t("layout.middle")}</option><option value="bottom">{t("layout.bottom")}</option></select></label>
          <label className="fo-field fo-field-inline"><span>{t("layout.shading")}</span>
            <select defaultValue={(cell.background as string | null) ?? ""} onChange={(e) => c().setCellAttribute("background", e.target.value || null).run()}>
              <option value="">{t("layout.none")}</option>{Object.entries(documentHighlight).map(([n, h]) => <option key={h} value={h}>{n}</option>)}</select></label>
        </div>
      </fieldset>
    </Dialog>
  );
}

export function LinkDialog({ editor, style, onClose }: { editor: Editor; style: string; onClose: () => void }) {
  const t = useT();
  const { from, to } = editor.state.selection;
  const [text, setText] = useState(editor.state.doc.textBetween(from, to, " "));
  const [href, setHref] = useState((editor.getAttributes("link").href as string | undefined) ?? "");
  const [error, setError] = useState<string | null>(null);
  const places = targets(editor.state.doc, style);
  const ok = (h: string) => /^(https?:\/\/|mailto:)/i.test(h) || /^#(seg_[0-9a-f]{32}|[A-Za-z][A-Za-z0-9_-]{0,39})$/.test(h);
  const apply = () => {
    const h = href.trim();
    if (!ok(h)) { setError(t("layout.aLinkGoesToAn")); return; }
    const words = text || h;
    const c = editor.chain().focus();
    if (from === to || words !== editor.state.doc.textBetween(from, to, " ")) {
      c.insertContentAt({ from, to }, { type: "text", text: words, marks: [{ type: "link", attrs: { href: h } }] }).run();
    } else c.extendMarkRange("link").setLink({ href: h }).run();
    onClose();
  };
  return (
    <Dialog title={t("layout.link2")} onClose={onClose} onSubmit={apply} error={error}>
      <label className="fo-field"><span>{t("layout.textToShow")}</span><input value={text} onChange={(e) => setText(e.target.value)} autoFocus /></label>
      <label className="fo-field"><span>{t("layout.address")}</span><input value={href} onChange={(e) => setHref(e.target.value)} placeholder={t("layout.https")} /></label>
      {places.length ? (
        <label className="fo-field"><span>{t("layout.orAPlaceInThis")}</span>
          <select value="" onChange={(e) => setHref(e.target.value)}>
            <option value="">{t("layout.choose")}</option>
            {places.map((p) => <option key={p.segmentId} value={`#${p.segmentId}`}>{p.label}{p.text && p.text !== p.label ? ` — ${p.text}` : ""}</option>)}
          </select></label>
      ) : null}
      {editor.isActive("link") ? <button type="button" className="fo-quiet" onClick={() => { editor.chain().focus().extendMarkRange("link").unsetLink().run(); onClose(); }}>{t("layout.removeLink")}</button> : null}
    </Dialog>
  );
}

export function BookmarkDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const [name, setName] = useState((selectionLook(editor).block.bookmark as string | null) ?? "");
  const [error, setError] = useState<string | null>(null);
  const apply = () => {
    const n = name.trim();
    if (n && !/^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(n)) { setError(t("layout.aBookmarkNameStartsWith")); return; }
    setBlockAttrs(editor, { bookmark: n || null });
    onClose();
  };
  return (
    <Dialog title={t("layout.bookmarkThisPassage")} onClose={onClose} onSubmit={apply} error={error}>
      <p className="fo-muted">{t("layout.linksAndCrossReferencesCan")}</p>
      <label className="fo-field"><span>{t("layout.nameEmptyRemovesIt")}</span><input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} autoFocus /></label>
    </Dialog>
  );
}

export function CrossRefDialog({ editor, style, onClose }: { editor: Editor; style: string; onClose: () => void }) {
  const t = useT();
  const places = targets(editor.state.doc, style);
  const [target, setTarget] = useState(places[0]?.segmentId ?? "");
  const [show, setShow] = useState("label");
  const apply = () => {
    if (!target) return;
    editor.chain().focus().insertContent({ type: "crossRef", attrs: { targetId: target, show } }).run();
    onClose();
  };
  return (
    <Dialog title={t("layout.crossReference2")} onClose={onClose} {...(places.length ? { onSubmit: apply } : {})} submit="Insert">
      {!places.length ? <p className="fo-muted">{t("layout.addAHeadingFigureTable")}</p> : <>
        <label className="fo-field"><span>{t("layout.referTo")}</span>
          <select value={target} onChange={(e) => setTarget(e.target.value)} autoFocus>
            {places.map((p) => <option key={p.segmentId} value={p.segmentId}>{p.kind === "heading" ? t("layout.heading") : p.kind === "bookmark" ? t("layout.bookmark2") : ""} {p.label}{p.text && p.text !== p.label ? ` — ${p.text}` : ""}</option>)}
          </select></label>
        <label className="fo-field"><span>{t("layout.show")}</span>
          <select value={show} onChange={(e) => setShow(e.target.value)}>
            <option value="label">{t("layout.itsLabelFigure2Table")}</option><option value="text">{t("layout.itsTitle")}</option>
            <option value="page">{t("layout.itsPageNumber")}</option><option value="labelPage">{t("layout.labelAndPageTable1")}</option>
          </select></label>
        {show === "label" || show === "labelPage" ? <p className="fo-field-note">{show === "label" ? t("layout.showLabelNote") : t("layout.showLabelPageNote")}</p> : null}
        <p className="fo-muted">{t("layout.numbersFollowThePaperS")}</p>
      </>}
    </Dialog>
  );
}

export function SymbolDialog({ onPick, onClose }: { onPick: (ch: string) => void; onClose: () => void }) {
  const t = useT();
  const [code, setCode] = useState("");
  const fromCode = () => {
    const n = parseInt(code.replace(/^U\+/i, ""), 16);
    if (n > 31 && n < 0x110000) onPick(String.fromCodePoint(n));
  };
  return (
    <Dialog title={t("layout.symbolsAndSpecialCharacters")} onClose={onClose}>
      <div className="fo-symbols" role="group" aria-label={t("layout.symbols")}>
        {SYMBOLS.map((ch) => (
          <button key={ch} type="button" aria-label={t("layout.insertU", { ch, chCodePointAtToString: ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0") })}
            onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(ch)}>{ch}</button>
        ))}
      </div>
      <label className="fo-field fo-field-inline"><span>{t("layout.byUnicodeCode")}</span>
        <input value={code} onChange={(e) => setCode(e.target.value)} placeholder="U+00A7" />
        <button type="button" onClick={fromCode}>{t("layout.insert")}</button></label>
    </Dialog>
  );
}

/** Words, characters and paragraphs of the paper's text (citations and cross-references are not
 *  words); notes and the reference list separately. */
export function countText(editor: Editor) {
  let body = "";
  let notes = "";
  let paragraphs = 0;
  editor.state.doc.descendants((n) => {
    if (n.isTextblock) {
      if (n.textContent.trim()) paragraphs += 1;
      n.forEach((c) => {
        if (c.isText) body += c.text;
        else if (c.type.name === "footnote") notes += ` ${String(c.attrs.text ?? "")}`;
      });
      body += "\n";
      return false;
    }
    return true;
  });
  const words = (tx: string) => (tx.match(/\S+/g) ?? []).length;
  return { words: words(body), chars: body.replace(/\n/g, "").length, charsNoSpaces: body.replace(/\s/g, "").length, paragraphs, noteWords: words(notes) };
}

export function WordCountDialog({ editor, settings, references, onClose }: {
  editor: Editor; settings: DocumentSettings; references?: ((s: DocumentSettings["style"]) => Promise<ReferenceEntry[]>) | undefined; onClose: () => void;
}) {
  const t = useT();
  const n = countText(editor);
  const [refs, setRefs] = useState<number | null | "none">(references ? null : "none");
  useEffect(() => {
    if (!references) return;
    let live = true;
    references(settings.style).then((r) => {
      if (live) setRefs(r.filter((e) => e.listed).reduce((a, e) => a + (e.text.match(/\S+/g) ?? []).length, 0));
    }, () => { if (live) setRefs("none"); });
    return () => { live = false; };
  }, [references, settings.style]);
  return (
    <Dialog title={t("layout.wordCount2")} onClose={onClose}>
      <table className="fo-count">
        <tbody>
          <tr><th scope="row">{t("layout.wordsTextWithoutReferences")}</th><td>{n.words}</td></tr>
          <tr><th scope="row">{t("layout.wordsInFootnotes")}</th><td>{n.noteWords}</td></tr>
          <tr><th scope="row">{t("layout.wordsInTheReferenceList")}</th><td>{refs === null ? t("layout.counting") : refs === "none" ? t("layout.notAvailableHere") : refs}</td></tr>
          <tr><th scope="row">{t("layout.wordsWithReferences")}</th><td>{typeof refs === "number" ? n.words + refs : "—"}</td></tr>
          <tr><th scope="row">{t("layout.charactersWithSpaces")}</th><td>{n.chars}</td></tr>
          <tr><th scope="row">{t("layout.charactersNoSpaces")}</th><td>{n.charsNoSpaces}</td></tr>
          <tr><th scope="row">{t("layout.paragraphs")}</th><td>{n.paragraphs}</td></tr>
        </tbody>
      </table>
      <p className="fo-muted">{t("layout.citationsAndCrossReferencesAre")}</p>
    </Dialog>
  );
}

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  const t = useT();
  return (
    <Dialog title={t("layout.keyboardShortcuts2")} onClose={onClose}>
      <table className="fo-count"><tbody>
        {shortcuts().map(([what, k]) => <tr key={what}><th scope="row">{what}</th><td><kbd>{keys(k)}</kbd></td></tr>)}
      </tbody></table>
      <p className="fo-muted">{t("layout.menusTabToTheMenu")}</p>
    </Dialog>
  );
}


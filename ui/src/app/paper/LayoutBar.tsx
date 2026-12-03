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
  /** The window draws the ribbon (ADR-0062): leave the menus and the format toolbar out, keep the
   *  ruler, the dialogs and the shortcuts, and hand the ribbon what opens them. */
  bare?: boolean | undefined;
  onApi?: ((a: { dialog: (d: Exclude<DialogName, null>) => void; painter: boolean; applyPainter: () => void }) => void) | undefined;
}

/** Keyboard shortcuts, shown in Tools ▸ Keyboard shortcuts and on the menus. */
export const SHORTCUTS: [string, string][] = [
  ["Bold", "Mod+B"], ["Italic", "Mod+I"], ["Underline", "Mod+U"], ["Strikethrough", "Mod+Shift+X"],
  ["Superscript", "Mod+."], ["Subscript", "Mod+,"], ["Clear formatting", "Mod+\\"], ["Align left", "Mod+Shift+L"],
  ["Centre", "Mod+Shift+E"], ["Align right", "Mod+Shift+R"], ["Justify", "Mod+Shift+J"], ["Normal text", "Mod+Alt+0"],
  ["Heading 1–6", "Mod+Alt+1…6"], ["Bulleted list", "Mod+Shift+8"], ["Numbered list", "Mod+Shift+7"],
  ["Insert link", "Mod+K"], ["Page break", "Mod+Enter"], ["Find", "Mod+F"], ["Undo", "Mod+Z"], ["Redo", "Mod+Shift+Z"],
  ["Save now", "Mod+S"], ["Zoom in / out", "Mod+= / Mod+-"], ["Keyboard shortcuts", "Mod+/"],
];
const mod = typeof navigator !== "undefined" && /Mac/.test(navigator.platform) ? "⌘" : "Ctrl";
const keys = (k: string) => k.replaceAll("Mod", mod);

export const SYMBOLS = "§¶†‡•…–—‘’“”«»‹›°±×÷≈≠≤≥∞√∑∏∂∆∫µπαβγδεθλσφωΩΣΔ€£¥¢©®™←→↑↓↔⇒⇔∈∉∩∪⊂⊃∀∃¬∧∨½¼¾²³¹ºª¿¡ÆæŒœßðþ".split("");

type Item = { label: string; run?: () => void; key?: string; checked?: boolean; disabled?: boolean; sep?: boolean };

export function LayoutBar({ editor, settings, onSettings, view, onView, commands, references, bare, onApi }: LayoutBarProps) {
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
    ["File", [
      { label: "Title page and citation style…", run: commands.titlePage },
      { label: "Page setup…", run: () => setDialog("page") },
      { label: "Save now", key: "Mod+S", run: commands.save },
      { label: "Word count…", run: () => setDialog("count") },
    ]],
    ["Edit", [
      { label: "Undo", key: "Mod+Z", run: () => c().undo().run(), disabled: !s.undo },
      { label: "Redo", key: "Mod+Shift+Z", run: () => c().redo().run(), disabled: !s.redo },
      { sep: true, label: "" },
      { label: "Select all", key: "Mod+A", run: () => c().selectAll().run() },
      { label: "Find…", key: "Mod+F", run: commands.find },
    ]],
    ["View", [
      { label: "Print layout", checked: view.print, run: () => onView({ ...view, print: true }) },
      { label: "Web layout", checked: !view.print, run: () => onView({ ...view, print: false }) },
      { label: "Ruler", checked: view.ruler, run: () => onView({ ...view, ruler: !view.ruler }) },
      { sep: true, label: "" },
      { label: "Zoom in", key: "Mod+=", run: () => zoom(view.zoom + 0.1) },
      { label: "Zoom out", key: "Mod+-", run: () => zoom(view.zoom - 0.1) },
      { label: "Actual size (100%)", run: () => zoom(1) },
    ]],
    ["Insert", [
      { label: "Table…", run: () => c().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() },
      { label: "Figure…", run: commands.figure },
      { label: "Citation…", run: commands.cite },
      { label: "Footnote…", run: commands.note },
      { label: "Link…", key: "Mod+K", run: () => setDialog("link") },
      { label: "Bookmark…", run: () => setDialog("bookmark") },
      { label: "Cross-reference…", run: () => setDialog("xref") },
      { label: "Symbol…", run: () => setDialog("symbol") },
      { sep: true, label: "" },
      { label: "Horizontal line", run: () => c().setHorizontalRule().run() },
      { label: "Page break", key: "Mod+Enter", run: pageBreak },
      { label: "Section break (next page)", run: () => sectionBreak("nextPage") },
      { label: "Section break (continuous)", run: () => sectionBreak("continuous") },
      { label: "Section break (odd page)", run: () => sectionBreak("oddPage") },
      { label: "Section break (even page)", run: () => sectionBreak("evenPage") },
      { sep: true, label: "" },
      { label: "Table of contents", run: () => contents("contents") },
      { label: "List of figures", run: () => contents("figures") },
      { label: "List of tables", run: () => contents("tables") },
      { label: "Comment", run: commands.comment },
    ]],
    ["Format", [
      { label: "Paragraph…", run: () => setDialog("paragraph") },
      { label: "Styles and presets…", run: () => setDialog("styles") },
      { label: "Table properties…", run: () => setDialog("table"), disabled: !s.inTable },
      { label: "Page setup, columns, headers and footers…", run: () => setDialog("page") },
      { sep: true, label: "" },
      { label: "Strikethrough", key: "Mod+Shift+X", checked: s.strike, run: () => c().toggleStrike().run() },
      { label: "Superscript", key: "Mod+.", checked: s.sup, run: () => c().toggleMark("superscript").run() },
      { label: "Subscript", key: "Mod+,", checked: s.sub, run: () => c().toggleMark("subscript").run() },
      { label: "Small capitals", checked: s.caps, run: () => c().toggleMark("smallCaps").run() },
      { label: "Clear formatting", key: "Mod+\\", run: () => clearFormatting(editor) },
      { label: painter ? "Paste formatting" : "Copy formatting", run: applyPainter },
    ]],
    ["Tools", [
      { label: "Word count…", run: () => setDialog("count") },
      { label: "Keyboard shortcuts…", key: "Mod+/", run: () => setDialog("shortcuts") },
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
      {bare ? null : <div className="fo-toolbar fo-formatbar" role="toolbar" aria-label="Text and paragraph formatting" ref={formatBar}>
        <select aria-label="Paragraph style" value={s.style} onChange={(e) => setStyle(e.target.value)}>
          {STYLE_IDS.filter((id) => id !== "toc").map((id) => <option key={id} value={id}>{STYLE_NAMES[id]}</option>)}
        </select>
        <select aria-label="Typeface" value={s.font} onChange={(e) => textStyle({ fontFamily: e.target.value || null })}>
          <option value="">{FONTS.find((f) => f.id === styles.normal.font)?.name ?? "Style's typeface"} (style)</option>
          {FONTS.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
        </select>
        <input className="fo-size" aria-label="Font size in points" list="fo-font-sizes" inputMode="decimal"
          value={s.size ?? ""} placeholder={String(styles.normal.size)}
          onChange={(e) => {
            const v = Number(e.target.value);
            if (!e.target.value) textStyle({ fontSize: null });
            else if (v >= 1 && v <= 400) textStyle({ fontSize: Math.round(v * 2) / 2 });
          }} />
        <datalist id="fo-font-sizes">{FONT_SIZES.map((z) => <option key={z} value={z} />)}</datalist>
        {btn("Bold", s.bold, () => c().toggleBold().run(), <Bold {...ICON} />, false, "Mod+B")}
        {btn("Italic", s.italic, () => c().toggleItalic().run(), <Italic {...ICON} />, false, "Mod+I")}
        {btn("Underline", s.underline, () => c().toggleUnderline().run(), <Underline {...ICON} />, false, "Mod+U")}
        {btn("Strikethrough", s.strike, () => c().toggleStrike().run(), <Strikethrough {...ICON} />, false, "Mod+Shift+X")}
        {btn("Superscript", s.sup, () => c().toggleMark("superscript").run(), <Superscript {...ICON} />, false, "Mod+.")}
        {btn("Subscript", s.sub, () => c().toggleMark("subscript").run(), <Subscript {...ICON} />, false, "Mod+,")}
        {btn("Small capitals", s.caps, () => c().toggleMark("smallCaps").run(), <CaseSensitive {...ICON} />)}
        <Swatches label="Text colour" palette={documentText} value={s.color} onPick={(v) => textStyle({ color: v })} glyph={<Baseline {...ICON} />} />
        <Swatches label="Highlight" palette={documentHighlight} value={null}
          onPick={(v) => (v ? c().setMark("highlight", { color: v }).run() : c().unsetMark("highlight").run())} glyph={<Highlighter {...ICON} />} />
        {btn("Clear formatting", undefined, () => clearFormatting(editor), <RemoveFormatting {...ICON} />, false, "Mod+\\")}
        {btn(painter ? "Paste formatting on the selection" : "Copy formatting (format painter)", !!painter, applyPainter, <Paintbrush {...ICON} />)}
        <span className="fo-sep" />
        {btn("Align left", s.align === "left", () => align("left"), <AlignLeft {...ICON} />, false, "Mod+Shift+L")}
        {btn("Centre", s.align === "center", () => align("center"), <AlignCenter {...ICON} />, false, "Mod+Shift+E")}
        {btn("Align right", s.align === "right", () => align("right"), <AlignRight {...ICON} />, false, "Mod+Shift+R")}
        {btn("Justify", s.align === "justify", () => align("justify"), <AlignJustify {...ICON} />, false, "Mod+Shift+J")}
        <select aria-label="Line spacing" value={lineValue} onChange={(e) => {
          if (e.target.value === "custom") { setDialog("paragraph"); return; }
          setBlockAttrs(editor, { lineHeight: e.target.value ? Number(e.target.value) : null });
        }}>
          <option value="">Spacing (style)</option>
          {["1", "1.15", "1.5", "2"].map((v) => <option key={v} value={v}>{v === "1" ? "Single" : v === "2" ? "Double" : v}</option>)}
          {s.line !== null && !["1", "1.15", "1.5", "2"].includes(lineValue) ? <option value={lineValue}>{lineValue}</option> : null}
          <option value="custom">Custom…</option>
        </select>
        {btn("Decrease indent", undefined, () => indent(-36), <IndentDecrease {...ICON} />)}
        {btn("Increase indent", undefined, () => indent(36), <IndentIncrease {...ICON} />)}
        <span className="fo-sep" />
        <ListStyle editor={editor} bullet={s.bullet} ordered={s.ordered} />
        <TablePicker onPick={(r, k) => c().insertTable({ rows: r, cols: k, withHeaderRow: true }).run()} />
        {s.inTable ? btn("Table properties", undefined, () => setDialog("table"), <><Table2 {...ICON} /><span className="fo-tw fo-tw-2">Table…</span></>) : null}
        {btn("Insert link", s.link, () => setDialog("link"), <><Link {...ICON} /><span className="fo-tw fo-tw-2">Link</span></>, false, "Mod+K")}
        {btn("Paragraph settings", undefined, () => setDialog("paragraph"), <><Pilcrow {...ICON} /><span className="fo-tw fo-tw-2">Paragraph…</span></>)}
        {btn("Page setup", undefined, () => setDialog("page"), <><FileCog {...ICON} /><span className="fo-tw fo-tw-2">Page…</span></>)}
        {btn("Styles", undefined, () => setDialog("styles"), <><Type {...ICON} /><span className="fo-tw fo-tw-2">Styles…</span></>)}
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
    <div className="fo-menubar" role="menubar" aria-label="Paper menus" ref={bar}>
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
          <label className="fo-swatch-custom">Custom <input type="color" aria-label={`Custom ${label.toLowerCase()}`}
            onChange={(e) => onPick(e.target.value)} /></label>
          <button type="button" className="fo-link" onClick={() => { onPick(null); setOpen(false); }}>None (as the style)</button>
        </div>
      ) : null}
    </span>
  );
}

export const BULLETS: [string, string][] = [["disc", "• Disc"], ["circle", "◦ Circle"], ["square", "▪ Square"], ["dash", "– Dash"]];
export const NUMBERS: [string, string][] = [["decimal", "1. 2. 3."], ["decimalParen", "1) 2) 3)"], ["lowerAlpha", "a. b. c."], ["lowerAlphaParen", "a) b) c)"],
  ["upperAlpha", "A. B. C."], ["lowerRoman", "i. ii. iii."], ["lowerRomanParen", "i) ii) iii)"], ["upperRoman", "I. II. III."], ["outline", "1. 1.1. 1.1.1."]];

export function ListStyle({ editor, bullet, ordered }: { editor: Editor; bullet: boolean; ordered: boolean }) {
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
      <button type="button" aria-label="Bulleted list" data-tip={`Bulleted list (${keys("Mod+Shift+8")})`} aria-pressed={bullet}
        onMouseDown={(e) => e.preventDefault()} onClick={() => c().toggleBulletList().run()}><List {...ICON} /></button>
      <select aria-label="Bullet style" value="" onChange={(e) => pickBullet(e.target.value)}>
        <option value="" disabled>Bullets</option>
        {BULLETS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
      </select>
      <button type="button" aria-label="Numbered list" data-tip={`Numbered list (${keys("Mod+Shift+7")})`} aria-pressed={ordered}
        onMouseDown={(e) => e.preventDefault()} onClick={() => c().toggleOrderedList().run()}><ListOrdered {...ICON} /></button>
      <select aria-label="Numbering style" value="" onChange={(e) => pickNumber(e.target.value)}>
        <option value="" disabled>Numbering</option>
        {NUMBERS.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
        <option value="restart" disabled={!ordered}>Restart at the list's first number</option>
        <option value="continue" disabled={!ordered}>Continue from the list before</option>
      </select>
    </>
  );
}

/** A grid to choose a new table's size. */
export function TablePicker({ onPick }: { onPick: (rows: number, cols: number) => void }) {
  const [open, setOpen] = useState(false);
  const [at, setAt] = useState<[number, number]>([2, 2]);
  return (
    <span className="fo-swatches">
      <button type="button" aria-label="Insert table" aria-expanded={open} onMouseDown={(e) => e.preventDefault()} onClick={() => setOpen(!open)}><Table2 {...ICON} /><span className="fo-tw fo-tw-2">Table</span></button>
      {open ? (
        <div className="fo-swatch-pop fo-tablegrid" role="grid" aria-label={`Table size: ${at[0]} rows by ${at[1]} columns`}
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
                <button key={k} type="button" role="gridcell" aria-label={`${r + 1} by ${k + 1}`} tabIndex={r === 0 && k === 0 ? 0 : -1}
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
      aria-valuetext={`${(value / 72).toFixed(2)} inches`} className={`fo-ruler-mark ${cls}`}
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
    <div className="fo-ruler" aria-label="Ruler" role="group" ref={bar}>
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
        {marker("Left indent", indL, indL, (v) => setBlockAttrs(editor, { indentLeft: v }), "fo-ruler-left")}
        {marker("First-line indent", first, indL + first, (v) => setBlockAttrs(editor, { indentFirst: v - indL }), "fo-ruler-first")}
        {marker("Right indent", indR, width - indR, (v) => setBlockAttrs(editor, { indentRight: Math.max(0, width - v) }), "fo-ruler-right")}
        {tabs.map((t) => (
          <span key={t} className="fo-ruler-tab" role="button" tabIndex={0} aria-label={`Tab stop at ${(t / 72).toFixed(2)} inches; press Delete to remove`}
            ref={(el) => { if (el) el.style.setProperty("--at", `${px(t)}px`); }}
            onDoubleClick={(e) => { e.stopPropagation(); setBlockAttrs(editor, { tabs: tabs.filter((x) => x !== t) }); }}
            onKeyDown={(e) => { if (e.key === "Delete" || e.key === "Backspace") setBlockAttrs(editor, { tabs: tabs.filter((x) => x !== t) }); }} />
        ))}
      </div>
    </div>
  );
}

// ---- dialogs -----------------------------------------------------------------------------------

export function Dialog({ title, children, onClose, onSubmit, submit = "Apply", error }: {
  title: string; children: React.ReactNode; onClose: () => void; onSubmit?: () => void | Promise<void>; submit?: string; error?: string | null;
}) {
  const id = useMemo(() => `fo-dlg-${Math.random().toString(36).slice(2)}`, []);
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
      <div className="fo-dialog fo-dialog-wide" role="dialog" aria-modal="true" aria-labelledby={id}>
      <form onSubmit={(e) => { e.preventDefault(); void onSubmit?.(); }}>
        <h2 id={id}>{title}</h2>
        {children}
        {error ? <p className="fo-muted" role="alert">{error}</p> : null}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-secondary" onClick={onClose}>{onSubmit ? "Cancel" : "Close"}</button>
          {onSubmit ? <button type="submit" className="fo-primary">{submit}</button> : null}
        </div>
      </form>
      </div>
    </div>
  );
}

const failure = (e: unknown) => (e instanceof Error ? e.message : (e as { summary?: string }).summary ?? "Not saved.");

/** A number field in points (empty: as the style sets it). */
function Pt({ label, value, onChange, min = -144, max = 720, step = 1, unit = "pt", hint }: {
  label: string; value: number | null | undefined; onChange: (v: number | null) => void; min?: number; max?: number; step?: number; unit?: string; hint?: string;
}) {
  return (
    <label className="fo-field fo-field-inline">
      <span>{label}</span>
      <input type="number" aria-label={label} value={value ?? ""} min={min} max={max} step={step} placeholder={hint ?? "style"}
        onChange={(e) => onChange(e.target.value === "" ? null : Number(e.target.value))} />
      <span className="fo-muted">{unit}</span>
    </label>
  );
}

function Tri({ label, value, onChange }: { label: string; value: boolean | null | undefined; onChange: (v: boolean | null) => void }) {
  return (
    <label className="fo-field fo-field-inline">
      <span>{label}</span>
      <select value={value === null || value === undefined ? "" : value ? "yes" : "no"} onChange={(e) => onChange(e.target.value === "" ? null : e.target.value === "yes")}>
        <option value="">As the style</option><option value="yes">Yes</option><option value="no">No</option>
      </select>
    </label>
  );
}

export function ParagraphDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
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
    <Dialog title="Paragraph" onClose={onClose} onSubmit={apply}>
      <p className="fo-muted">Empty fields follow the paragraph's style. This is formatting: it is recorded as formatting, not as writing.</p>
      <fieldset><legend>Alignment and spacing</legend>
        <label className="fo-field fo-field-inline"><span>Alignment</span>
          <select value={(a.textAlign as string | null) ?? ""} onChange={(e) => set("textAlign")(e.target.value || null)} autoFocus>
            <option value="">As the style</option><option value="left">Left</option><option value="center">Centred</option>
            <option value="right">Right</option><option value="justify">Justified</option>
          </select></label>
        <label className="fo-field fo-field-inline"><span>Line spacing</span>
          <select value={n("lineHeight") === null ? "" : [1, 1.15, 1.5, 2].includes(n("lineHeight")!) ? String(n("lineHeight")) : "custom"}
            onChange={(e) => set("lineHeight")(e.target.value === "" ? null : e.target.value === "custom" ? (n("lineHeight") ?? 1.25) : Number(e.target.value))}>
            <option value="">As the style</option><option value="1">Single</option><option value="1.15">1.15</option>
            <option value="1.5">1.5 lines</option><option value="2">Double</option><option value="custom">Multiple…</option>
          </select></label>
        {n("lineHeight") !== null && ![1, 1.15, 1.5, 2].includes(n("lineHeight")!) ?
          <Pt label="Multiple of single" value={n("lineHeight")} onChange={set("lineHeight")} min={0.5} max={5} step={0.05} unit="×" /> : null}
        <Pt label="Space before" value={n("spaceBefore")} onChange={set("spaceBefore")} min={0} />
        <Pt label="Space after" value={n("spaceAfter")} onChange={set("spaceAfter")} min={0} />
      </fieldset>
      <fieldset><legend>Indents</legend>
        <Pt label="Left" value={n("indentLeft")} onChange={set("indentLeft")} />
        <Pt label="Right" value={n("indentRight")} onChange={set("indentRight")} />
        <label className="fo-field fo-field-inline"><span>Special</span>
          <select value={firstKind} onChange={(e) => {
            const v = Math.abs(n("indentFirst") ?? 36) || 36;
            set("indentFirst")(e.target.value === "" ? null : e.target.value === "none" ? 0 : e.target.value === "hanging" ? -v : v);
          }}>
            <option value="">As the style</option><option value="none">None</option><option value="first">First line</option><option value="hanging">Hanging</option>
          </select></label>
        {n("indentFirst") !== null && n("indentFirst") !== 0 ?
          <Pt label="By" value={Math.abs(n("indentFirst")!)} min={0} onChange={(v) => set("indentFirst")(v === null ? null : firstKind === "hanging" ? -v : v)} /> : null}
        <label className="fo-field fo-field-inline"><span>Tab stops</span>
          <input aria-label="Tab stops" value={tabText} onChange={(e) => setTabText(e.target.value)} placeholder="e.g. 72, 216" aria-describedby="fo-tabs-hint" />
          <span className="fo-muted" id="fo-tabs-hint">points from the left margin (72 pt = 1 in)</span></label>
      </fieldset>
      <fieldset><legend>Line and page breaks</legend>
        <Tri label="Widow and orphan control" value={b("widowControl")} onChange={set("widowControl")} />
        <Tri label="Keep with next" value={b("keepNext")} onChange={set("keepNext")} />
        <Tri label="Keep lines together" value={b("keepLines")} onChange={set("keepLines")} />
        <Tri label="Page break before" value={b("pageBreakBefore")} onChange={set("pageBreakBefore")} />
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

const SIZE_NAMES: [string, string][] = [["letter", "US Letter (8.5 × 11 in)"], ["a4", "A4 (210 × 297 mm)"], ["legal", "Legal (8.5 × 14 in)"], ["a5", "A5 (148 × 210 mm)"], ["custom", "Custom…"]];
const MARGINS: [string, number[]][] = [["Normal (1 in)", [72, 72, 72, 72]], ["Narrow (0.5 in)", [36, 36, 36, 36]], ["Moderate", [72, 72, 54, 54]], ["Wide", [72, 72, 144, 144]]];

function HfFields({ label, value, onChange }: { label: string; value: HeaderFooterText | undefined; onChange: (v: HeaderFooterText | undefined) => void }) {
  const v = value ?? { left: "", center: "", right: "" };
  const set = (k: keyof HeaderFooterText) => (e: React.ChangeEvent<HTMLInputElement>) => onChange({ ...v, [k]: e.target.value });
  return (
    <div className="fo-hf-row" role="group" aria-label={label}>
      <span>{label}</span>
      <input aria-label={`${label}, left`} value={v.left} maxLength={200} onChange={set("left")} />
      <input aria-label={`${label}, centre`} value={v.center} maxLength={200} onChange={set("center")} />
      <input aria-label={`${label}, right`} value={v.right} maxLength={200} onChange={set("right")} />
    </div>
  );
}

export function PageSetupDialog({ editor, settings, onSettings, onClose }: {
  editor: Editor; settings: DocumentSettings; onSettings: (s: DocumentSettings) => Promise<void>; onClose: () => void;
}) {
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
    <Dialog title="Page setup" onClose={onClose} onSubmit={apply} error={error}>
      {section ? (
        <label className="fo-field fo-field-inline"><span>Apply to</span>
          <select value={scope} onChange={(e) => { const sc = e.target.value as "paper" | "section"; setScope(sc); setP(sc === "section" ? { ...section.setup } : { ...(settings.layout?.page ?? {}) }); }}>
            <option value="section">This section (from the section break before the cursor)</option>
            <option value="paper">The first section and what later sections inherit</option>
          </select></label>
      ) : <p className="fo-muted">These settings apply to the whole paper; insert a section break to change them for part of it.</p>}
      {scope === "section" && section ? (
        <label className="fo-field fo-field-inline"><span>Section starts</span>
          <select value={kind} onChange={(e) => setKind(e.target.value)}>
            <option value="nextPage">On the next page</option><option value="continuous">On the same page (continuous)</option>
            <option value="oddPage">On the next odd page</option><option value="evenPage">On the next even page</option>
          </select></label>
      ) : null}
      <fieldset><legend>Paper</legend>
        <label className="fo-field fo-field-inline"><span>Size</span>
          <select value={shown.size ?? "letter"} onChange={(e) => set("size")(e.target.value as SectionSetup["size"] & string)} autoFocus>
            {SIZE_NAMES.map(([v, l]) => <option key={v} value={v}>{l}</option>)}
          </select></label>
        {shown.size === "custom" ? <>
          <Pt label="Width" value={p.width ?? null} onChange={(v) => set("width")(v)} min={144} max={1728} unit="pt" hint="612" />
          <Pt label="Height" value={p.height ?? null} onChange={(v) => set("height")(v)} min={144} max={1728} unit="pt" hint="792" />
        </> : null}
        <label className="fo-field fo-field-inline"><span>Orientation</span>
          <select value={shown.orientation ?? "portrait"} onChange={(e) => set("orientation")(e.target.value as "portrait" | "landscape")}>
            <option value="portrait">Portrait</option><option value="landscape">Landscape</option>
          </select></label>
      </fieldset>
      <fieldset><legend>Margins</legend>
        <label className="fo-field fo-field-inline"><span>Preset</span>
          <select value="" onChange={(e) => {
            const m = MARGINS.find(([l]) => l === e.target.value)?.[1];
            if (m) setP({ ...p, margin_top: m[0]!, margin_bottom: m[1]!, margin_left: m[2]!, margin_right: m[3]! });
          }}>
            <option value="">Choose…</option>{MARGINS.map(([l]) => <option key={l}>{l}</option>)}
          </select></label>
        <Pt label="Top" value={p.margin_top ?? null} onChange={set("margin_top")} min={0} max={288} hint={String(shown.margin_top)} />
        <Pt label="Bottom" value={p.margin_bottom ?? null} onChange={set("margin_bottom")} min={0} max={288} hint={String(shown.margin_bottom)} />
        <Pt label={shown.mirror_margins ? "Inside" : "Left"} value={p.margin_left ?? null} onChange={set("margin_left")} min={0} max={288} hint={String(shown.margin_left)} />
        <Pt label={shown.mirror_margins ? "Outside" : "Right"} value={p.margin_right ?? null} onChange={set("margin_right")} min={0} max={288} hint={String(shown.margin_right)} />
        <Pt label="Gutter" value={p.gutter ?? null} onChange={set("gutter")} min={0} max={144} hint="0" />
        <label className="fo-check"><input type="checkbox" checked={!!shown.mirror_margins} onChange={(e) => set("mirror_margins")(e.target.checked)} /> Mirror margins (facing pages)</label>
      </fieldset>
      <fieldset><legend>Columns</legend>
        <label className="fo-field fo-field-inline"><span>Columns</span>
          <select value={shown.columns ?? 1} onChange={(e) => set("columns")(Number(e.target.value))}>
            <option value={1}>One</option><option value={2}>Two</option><option value={3}>Three</option>
          </select></label>
        <Pt label="Space between" value={p.column_gap ?? null} onChange={set("column_gap")} min={0} max={144} hint="36" />
      </fieldset>
      <fieldset><legend>Headers and footers</legend>
        <p className="fo-muted">Left, centre and right. Fields: {"{page}"}, {"{pages}"}, {"{title}"}, {"{author}"}, {"{running_head}"}. Leave the header unset to keep your style guide's page number.</p>
        <HfFields label="Header" value={p.header} onChange={(v) => set("header")(v ?? null)} />
        <HfFields label="Footer" value={p.footer} onChange={(v) => set("footer")(v ?? null)} />
        <label className="fo-check"><input type="checkbox" checked={!!shown.different_first_page} onChange={(e) => set("different_first_page")(e.target.checked)} /> Different first page</label>
        {shown.different_first_page ? <>
          <HfFields label="First-page header" value={p.first_header} onChange={(v) => set("first_header")(v ?? null)} />
          <HfFields label="First-page footer" value={p.first_footer} onChange={(v) => set("first_footer")(v ?? null)} />
        </> : null}
        <label className="fo-check"><input type="checkbox" checked={!!shown.different_odd_even} onChange={(e) => set("different_odd_even")(e.target.checked)} /> Different odd and even pages</label>
        {shown.different_odd_even ? <>
          <HfFields label="Even-page header" value={p.even_header} onChange={(v) => set("even_header")(v ?? null)} />
          <HfFields label="Even-page footer" value={p.even_footer} onChange={(v) => set("even_footer")(v ?? null)} />
        </> : null}
      </fieldset>
      <fieldset><legend>Page numbers and line numbers</legend>
        <label className="fo-field fo-field-inline"><span>Number format</span>
          <select value={shown.page_number_format ?? "decimal"} onChange={(e) => set("page_number_format")(e.target.value as SectionSetup["page_number_format"] & string)}>
            <option value="decimal">1, 2, 3</option><option value="lower_roman">i, ii, iii</option><option value="upper_roman">I, II, III</option>
            <option value="lower_letter">a, b, c</option><option value="upper_letter">A, B, C</option>
          </select></label>
        <Pt label="Restart at" value={p.page_number_start ?? null} onChange={(v) => set("page_number_start")(v === null ? null : Math.max(0, Math.round(v)))} min={0} max={100000} unit="" hint="continue" />
        <label className="fo-check"><input type="checkbox" checked={!!shown.line_numbers} onChange={(e) => set("line_numbers")(e.target.checked)} /> Line numbers</label>
        {shown.line_numbers ? (
          <label className="fo-field fo-field-inline"><span>Restart line numbers</span>
            <select value={shown.line_number_restart ?? "page"} onChange={(e) => set("line_number_restart")(e.target.value as SectionSetup["line_number_restart"] & string)}>
              <option value="page">Each page</option><option value="section">Each section</option><option value="continuous">Never</option>
            </select></label>
        ) : null}
      </fieldset>
    </Dialog>
  );
}

const STYLE_FIELDS: { key: keyof ParagraphStyle; label: string; kind: "pt" | "bool" | "align" | "font" | "colour" | "line" | "size" }[] = [
  { key: "font", label: "Typeface", kind: "font" }, { key: "size", label: "Size", kind: "size" }, { key: "bold", label: "Bold", kind: "bool" },
  { key: "italic", label: "Italic", kind: "bool" }, { key: "underline", label: "Underline", kind: "bool" }, { key: "small_caps", label: "Small capitals", kind: "bool" },
  { key: "color", label: "Colour", kind: "colour" }, { key: "align", label: "Alignment", kind: "align" }, { key: "line_spacing", label: "Line spacing", kind: "line" },
  { key: "space_before", label: "Space before", kind: "pt" }, { key: "space_after", label: "Space after", kind: "pt" }, { key: "indent_left", label: "Left indent", kind: "pt" },
  { key: "indent_right", label: "Right indent", kind: "pt" }, { key: "indent_first", label: "First line (negative: hanging)", kind: "pt" },
  { key: "keep_next", label: "Keep with next", kind: "bool" }, { key: "keep_lines", label: "Keep lines together", kind: "bool" },
  { key: "page_break_before", label: "Page break before", kind: "bool" }, { key: "widow_control", label: "Widow and orphan control", kind: "bool" },
];

export function StylesDialog({ editor, settings, onSettings, onClose }: {
  editor: Editor; settings: DocumentSettings; onSettings: (s: DocumentSettings) => Promise<void>; onClose: () => void;
}) {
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
    <Dialog title="Styles and presets" onClose={onClose} onSubmit={save} submit="Save styles" error={error}>
      <label className="fo-field fo-field-inline"><span>Style guide preset</span>
        <select value="" onChange={(e) => e.target.value && preset(e.target.value)}>
          <option value="">Apply a preset…</option><option value="apa7">APA 7</option><option value="mla9">MLA 9</option>
          <option value="chicago17">Chicago 17</option><option value="ieee">IEEE (student paper)</option><option value="ieee_conference">IEEE conference (two columns, 10 pt)</option>
        </select></label>
      <p className="fo-muted">A preset replaces your style changes and page setup when you save.</p>
      <label className="fo-field fo-field-inline"><span>Style</span>
        <select value={id} onChange={(e) => setId(e.target.value as StyleId)} autoFocus>
          {STYLE_IDS.map((s) => <option key={s} value={s}>{STYLE_NAMES[s]}{layout.styles?.[s] ? " (changed)" : ""}</option>)}
        </select></label>
      <div className="fo-dialog-row">
        <button type="button" onClick={fromSelection}>Update to match the selection</button>
        <button type="button" onClick={() => setLayout(withStyle(draft, id, {}))} disabled={!layout.styles?.[id]}>Reset to the style guide</button>
      </div>
      <p className="fo-muted">Fields show the style as it is now; what you change applies to every paragraph in this style, in this paper only. Normal's changes reach every style that does not set its own.</p>
      <div className="fo-style-grid">
        {STYLE_FIELDS.map((f) => {
          const v = resolved[f.key];
          const changed = own[f.key] !== undefined;
          const lab = `${f.label}${changed ? " (changed)" : ""}`;
          if (f.kind === "bool") return <label key={f.key} className="fo-check"><input type="checkbox" checked={!!v} onChange={(e) => setField(f.key, e.target.checked)} /> {lab}</label>;
          if (f.kind === "font") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v)} onChange={(e) => setField(f.key, e.target.value)}>{FONTS.map((x) => <option key={x.id} value={x.id}>{x.name}</option>)}</select></label>;
          if (f.kind === "align") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v)} onChange={(e) => setField(f.key, e.target.value)}><option value="left">Left</option><option value="center">Centred</option><option value="right">Right</option><option value="justify">Justified</option></select></label>;
          if (f.kind === "colour") return <label key={f.key} className="fo-field fo-field-inline"><span>{lab}</span><select value={String(v).toUpperCase()} onChange={(e) => setField(f.key, e.target.value)}>{Object.entries(documentText).map(([n, h]) => <option key={h} value={h.toUpperCase()}>{n}</option>)}{!Object.values(documentText).map((h) => h.toUpperCase()).includes(String(v).toUpperCase()) ? <option value={String(v).toUpperCase()}>{String(v)}</option> : null}</select></label>;
          const range = f.kind === "size" ? { min: 1, max: 400, step: 0.5 } : f.kind === "line" ? { min: 0.5, max: 5, step: 0.05 } : { min: f.key === "indent_first" ? -720 : f.key.startsWith("space") ? 0 : -144, max: 720, step: 1 };
          return <Pt key={f.key} label={lab} value={v as number} onChange={(x) => setField(f.key, x)} {...range} unit={f.kind === "line" ? "×" : "pt"} />;
        })}
      </div>
    </Dialog>
  );
}

export function TableDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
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
  const t = tableAttrs();
  const cell = cellAttrs();
  const [title, setTitle] = useState((t.tableTitle as string | null) ?? "");
  const [borders, setBorders] = useState((t.borders as string | null) ?? "academic");
  const [repeat, setRepeat] = useState(t.repeatHeader !== false);
  const [width, setWidth] = useState<number | null>(((cell.colwidth as number[] | null) ?? [])[0] ?? null);
  const c = () => editor.chain().focus();
  const apply = () => {
    setParentAttrs(editor, "table", { tableTitle: title.trim() || null, borders: borders === "academic" ? null : borders, repeatHeader: repeat ? null : false });
    if (width !== null) c().setCellAttribute("colwidth", [Math.max(20, Math.min(2000, width))]).run();
    onClose();
  };
  const cellBtn = (label: string, run: () => void) => <button type="button" onClick={run}>{label}</button>;
  return (
    <Dialog title="Table" onClose={onClose} onSubmit={apply}>
      <label className="fo-field"><span>Title (numbered like figures: "Table 1")</span>
        <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} autoFocus /></label>
      <label className="fo-field fo-field-inline"><span>Borders</span>
        <select value={borders} onChange={(e) => setBorders(e.target.value)}>
          <option value="academic">Academic (rules above, below and under the header)</option><option value="all">All cells</option>
          <option value="outer">Outside only</option><option value="horizontal">Between rows</option><option value="none">None</option>
        </select></label>
      <label className="fo-check"><input type="checkbox" checked={repeat} onChange={(e) => setRepeat(e.target.checked)} /> Repeat the header row on each page</label>
      <Pt label="This column's width" value={width} onChange={setWidth} min={20} max={2000} unit="px" hint="even" />
      <fieldset><legend>Rows, columns and cells</legend>
        <div className="fo-dialog-row">
          {cellBtn("Row above", () => c().addRowBefore().run())}{cellBtn("Row below", () => c().addRowAfter().run())}{cellBtn("Delete row", () => c().deleteRow().run())}
          {cellBtn("Column left", () => c().addColumnBefore().run())}{cellBtn("Column right", () => c().addColumnAfter().run())}{cellBtn("Delete column", () => c().deleteColumn().run())}
        </div>
        <div className="fo-dialog-row">
          {cellBtn("Merge cells", () => c().mergeCells().run())}{cellBtn("Split cell", () => c().splitCell().run())}
          {cellBtn("Header row on/off", () => c().toggleHeaderRow().run())}{cellBtn("Delete table", () => { c().deleteTable().run(); onClose(); })}
        </div>
        <div className="fo-dialog-row">
          <label className="fo-field fo-field-inline"><span>Cell alignment</span>
            <select defaultValue={(cell.align as string | null) ?? ""} onChange={(e) => c().setCellAttribute("align", e.target.value || null).run()}>
              <option value="">Left</option><option value="center">Centred</option><option value="right">Right</option></select></label>
          <label className="fo-field fo-field-inline"><span>Vertical</span>
            <select defaultValue={(cell.valign as string | null) ?? ""} onChange={(e) => c().setCellAttribute("valign", e.target.value || null).run()}>
              <option value="">Top</option><option value="middle">Middle</option><option value="bottom">Bottom</option></select></label>
          <label className="fo-field fo-field-inline"><span>Shading</span>
            <select defaultValue={(cell.background as string | null) ?? ""} onChange={(e) => c().setCellAttribute("background", e.target.value || null).run()}>
              <option value="">None</option>{Object.entries(documentHighlight).map(([n, h]) => <option key={h} value={h}>{n}</option>)}</select></label>
        </div>
      </fieldset>
    </Dialog>
  );
}

export function LinkDialog({ editor, style, onClose }: { editor: Editor; style: string; onClose: () => void }) {
  const { from, to } = editor.state.selection;
  const [text, setText] = useState(editor.state.doc.textBetween(from, to, " "));
  const [href, setHref] = useState((editor.getAttributes("link").href as string | undefined) ?? "");
  const [error, setError] = useState<string | null>(null);
  const places = targets(editor.state.doc, style);
  const ok = (h: string) => /^(https?:\/\/|mailto:)/i.test(h) || /^#(seg_[0-9a-f]{32}|[A-Za-z][A-Za-z0-9_-]{0,39})$/.test(h);
  const apply = () => {
    const h = href.trim();
    if (!ok(h)) { setError("A link goes to an https://, http:// or mailto: address, or to a place in the paper."); return; }
    const words = text || h;
    const c = editor.chain().focus();
    if (from === to || words !== editor.state.doc.textBetween(from, to, " ")) {
      c.insertContentAt({ from, to }, { type: "text", text: words, marks: [{ type: "link", attrs: { href: h } }] }).run();
    } else c.extendMarkRange("link").setLink({ href: h }).run();
    onClose();
  };
  return (
    <Dialog title="Link" onClose={onClose} onSubmit={apply} error={error}>
      <label className="fo-field"><span>Text to show</span><input value={text} onChange={(e) => setText(e.target.value)} autoFocus /></label>
      <label className="fo-field"><span>Address</span><input value={href} onChange={(e) => setHref(e.target.value)} placeholder="https://…" /></label>
      {places.length ? (
        <label className="fo-field"><span>Or a place in this paper</span>
          <select value="" onChange={(e) => setHref(e.target.value)}>
            <option value="">Choose…</option>
            {places.map((p) => <option key={p.segmentId} value={`#${p.segmentId}`}>{p.label}{p.text && p.text !== p.label ? ` — ${p.text}` : ""}</option>)}
          </select></label>
      ) : null}
      {editor.isActive("link") ? <button type="button" className="fo-link" onClick={() => { editor.chain().focus().extendMarkRange("link").unsetLink().run(); onClose(); }}>Remove link</button> : null}
    </Dialog>
  );
}

export function BookmarkDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const [name, setName] = useState((selectionLook(editor).block.bookmark as string | null) ?? "");
  const [error, setError] = useState<string | null>(null);
  const apply = () => {
    const n = name.trim();
    if (n && !/^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(n)) { setError("A bookmark name starts with a letter and has up to 40 letters, digits, - or _."); return; }
    setBlockAttrs(editor, { bookmark: n || null });
    onClose();
  };
  return (
    <Dialog title="Bookmark this passage" onClose={onClose} onSubmit={apply} error={error}>
      <p className="fo-muted">Links and cross-references can point at a bookmarked passage.</p>
      <label className="fo-field"><span>Name (empty removes it)</span><input value={name} maxLength={40} onChange={(e) => setName(e.target.value)} autoFocus /></label>
    </Dialog>
  );
}

export function CrossRefDialog({ editor, style, onClose }: { editor: Editor; style: string; onClose: () => void }) {
  const places = targets(editor.state.doc, style);
  const [target, setTarget] = useState(places[0]?.segmentId ?? "");
  const [show, setShow] = useState("label");
  const apply = () => {
    if (!target) return;
    editor.chain().focus().insertContent({ type: "crossRef", attrs: { targetId: target, show } }).run();
    onClose();
  };
  return (
    <Dialog title="Cross-reference" onClose={onClose} {...(places.length ? { onSubmit: apply } : {})} submit="Insert">
      {!places.length ? <p className="fo-muted">Add a heading, figure, table or bookmark first; a cross-reference points at something in the paper.</p> : <>
        <label className="fo-field"><span>Refer to</span>
          <select value={target} onChange={(e) => setTarget(e.target.value)} autoFocus>
            {places.map((p) => <option key={p.segmentId} value={p.segmentId}>{p.kind === "heading" ? "Heading" : p.kind === "bookmark" ? "Bookmark" : ""} {p.label}{p.text && p.text !== p.label ? ` — ${p.text}` : ""}</option>)}
          </select></label>
        <label className="fo-field"><span>Show</span>
          <select value={show} onChange={(e) => setShow(e.target.value)}>
            <option value="label">Its label ("Figure 2", "Table 1") or heading</option><option value="text">Its title</option>
            <option value="page">Its page number</option><option value="labelPage">Label and page ("Table 1 on page 4")</option>
          </select></label>
        <p className="fo-muted">Numbers follow the paper's order and update as it changes; page numbers are filled in when you export.</p>
      </>}
    </Dialog>
  );
}

export function SymbolDialog({ onPick, onClose }: { onPick: (ch: string) => void; onClose: () => void }) {
  const [code, setCode] = useState("");
  const fromCode = () => {
    const n = parseInt(code.replace(/^U\+/i, ""), 16);
    if (n > 31 && n < 0x110000) onPick(String.fromCodePoint(n));
  };
  return (
    <Dialog title="Symbols and special characters" onClose={onClose}>
      <div className="fo-symbols" role="group" aria-label="Symbols">
        {SYMBOLS.map((ch) => (
          <button key={ch} type="button" aria-label={`Insert ${ch} (U+${ch.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")})`}
            onMouseDown={(e) => e.preventDefault()} onClick={() => onPick(ch)}>{ch}</button>
        ))}
      </div>
      <label className="fo-field fo-field-inline"><span>By Unicode code</span>
        <input value={code} onChange={(e) => setCode(e.target.value)} placeholder="U+00A7" />
        <button type="button" onClick={fromCode}>Insert</button></label>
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
  const words = (t: string) => (t.match(/\S+/g) ?? []).length;
  return { words: words(body), chars: body.replace(/\n/g, "").length, charsNoSpaces: body.replace(/\s/g, "").length, paragraphs, noteWords: words(notes) };
}

export function WordCountDialog({ editor, settings, references, onClose }: {
  editor: Editor; settings: DocumentSettings; references?: ((s: DocumentSettings["style"]) => Promise<ReferenceEntry[]>) | undefined; onClose: () => void;
}) {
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
    <Dialog title="Word count" onClose={onClose}>
      <table className="fo-count">
        <tbody>
          <tr><th scope="row">Words (text, without references)</th><td>{n.words}</td></tr>
          <tr><th scope="row">Words in footnotes</th><td>{n.noteWords}</td></tr>
          <tr><th scope="row">Words in the reference list</th><td>{refs === null ? "Counting…" : refs === "none" ? "Not available here" : refs}</td></tr>
          <tr><th scope="row">Words with references</th><td>{typeof refs === "number" ? n.words + refs : "—"}</td></tr>
          <tr><th scope="row">Characters (with spaces)</th><td>{n.chars}</td></tr>
          <tr><th scope="row">Characters (no spaces)</th><td>{n.charsNoSpaces}</td></tr>
          <tr><th scope="row">Paragraphs</th><td>{n.paragraphs}</td></tr>
        </tbody>
      </table>
      <p className="fo-muted">Citations and cross-references are not counted as words; the reference list is the one your exports print.</p>
    </Dialog>
  );
}

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose}>
      <table className="fo-count"><tbody>
        {SHORTCUTS.map(([what, k]) => <tr key={what}><th scope="row">{what}</th><td><kbd>{keys(k)}</kbd></td></tr>)}
      </tbody></table>
      <p className="fo-muted">Menus: Tab to the menu bar, then arrow keys; Escape closes a menu. Tab in a paragraph types a tab; in lists and tables it moves.</p>
    </Dialog>
  );
}


// The paper's tools as window commands (ADR-0062): the ribbon draws them and the command palette
// lists them, so every tool that was on the paper's own toolbars and menus is reachable both ways.
// Each runs what the paper's toolbar ran; while no paper is open they say why they cannot run.
import {
  Asterisk, BookA, Bookmark, Braces, Columns3, RemoveFormatting, FileCog, FileText, GitCompare, Globe, Hash, History, ImagePlus, Keyboard, Layers,
  Link, Link2, ListTree, Minus, MessageSquarePlus, MessagesSquare, Omega, PanelTop, Pilcrow, Printer, Quote, Radical, Redo2, Ruler,
  Save, Search, SeparatorHorizontal, SpellCheck, SquareFunction, Table2, TextSelect, Type, Undo2, ZoomIn, ZoomOut, Paintbrush, Rows3,
  Trash2, Scan, ImageIcon, TableProperties, File, MoveHorizontal, FilePlus2, PanelBottom, CalendarDays, SquarePi, ArrowDownToLine, ArrowLeftRight, Settings2,
} from "lucide-react";
import type { Command } from "../commands.ts";
import { insertBlockAtCaret } from "../paper/mathcode.ts";
import { clearFormatting } from "../paper/layoutExtensions.ts";
import type { PaperChrome, PaperPanel } from "./paperBridge.ts";
import { RS } from "./ribbonStrings.ts";
import { announce } from "../../components/guide.tsx";
import { fitZoom } from "./ZoomControl.tsx";

const P = RS.paper;

/** Commands for the open paper; `paper` is null when none is open. */
export function paperCommands(paper: PaperChrome | null): Command[] {
  const why = paper ? undefined : P.notOpen;
  const edit = paper?.readOnly ? P.readOnly : why;
  const ed = paper?.editor;
  const c = () => ed!.chain().focus();
  const panel = (p: PaperPanel) => () => paper?.setPanel(paper.panel === p ? null : p);
  const zoom = (z: number) => { if (paper) paper.onView({ ...paper.view, zoom: Math.min(2, Math.max(0.5, Math.round(z * 100) / 100)) }); };
  const g = P.group;
  const list: Command[] = [
    // Insert and references.
    { id: "p-cite", group: g, label: P.cite, icon: Quote, keywords: "citation reference insert quote evidence claim", edits: true, unavailable: edit, run: () => paper?.act.cite() },
    { id: "p-footnote", group: g, label: P.footnote, icon: Asterisk, keywords: "note endnote", edits: true, unavailable: edit, run: () => paper?.act.note() },
    { id: "p-figure", group: g, label: P.figure, icon: ImagePlus, keywords: "picture image chart insert", edits: true, unavailable: edit, run: () => paper?.act.figure() },
    { id: "p-comment", group: g, label: P.comment, icon: MessageSquarePlus, keywords: "annotate note review", edits: true, unavailable: edit, run: () => paper?.act.comment() },
    { id: "p-equation", group: g, label: P.equation, icon: Radical, keywords: "math formula latex", edits: true, unavailable: edit, run: () => paper?.act.equation() },
    { id: "p-eqref", group: g, label: P.eqref, icon: SquareFunction, keywords: "equation reference number", edits: true, unavailable: edit, run: () => paper?.act.equationRef() },
    { id: "p-code", group: g, label: P.code, icon: Braces, keywords: "python program listing run", edits: true, unavailable: edit, run: () => paper?.act.code() },
    { id: "p-table", group: g, label: P.table, icon: Table2, keywords: "grid insert", edits: true, unavailable: edit, run: () => c().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() },
    { id: "p-table-props", group: g, label: P.tableProps, icon: TableProperties, keywords: "table borders header", edits: true, unavailable: edit, run: () => paper?.act.dialog("table") },
    { id: "p-add-row", group: g, label: P.addRow, icon: Rows3, edits: true, unavailable: edit, run: () => c().addRowAfter().run() },
    { id: "p-add-col", group: g, label: P.addCol, icon: Columns3, edits: true, unavailable: edit, run: () => c().addColumnAfter().run() },
    { id: "p-del-table", group: g, label: P.delTable, icon: Trash2, edits: true, unavailable: edit, run: () => c().deleteTable().run() },
    { id: "p-link", group: g, label: P.link, shortcut: "Mod+K", icon: Link, keywords: "url hyperlink web", edits: true, unavailable: edit, run: () => paper?.act.dialog("link") },
    { id: "p-bookmark", group: g, label: P.bookmark, icon: Bookmark, keywords: "anchor", edits: true, unavailable: edit, run: () => paper?.act.dialog("bookmark") },
    { id: "p-xref", group: g, label: P.xref, icon: Link2, keywords: "cross reference figure table number", edits: true, unavailable: edit, run: () => paper?.act.dialog("xref") },
    { id: "p-symbol", group: g, label: P.symbol, icon: Omega, keywords: "character special", edits: true, unavailable: edit, run: () => paper?.act.dialog("symbol") },
    { id: "p-hr", group: g, label: P.hr, icon: Minus, keywords: "rule line divider", edits: true, unavailable: edit, run: () => c().setHorizontalRule().run() },
    { id: "p-next-footnote", group: g, label: P.nextFootnoteLong, icon: ArrowDownToLine, keywords: "note go", unavailable: why, run: () => {
      if (!ed) return;
      let to = -1;
      ed.state.doc.descendants((n, pos) => { if (to < 0 && n.type.name === "footnote" && pos > ed.state.selection.from) to = pos; return to < 0; });
      if (to < 0) { announce(P.noFootnote); return; }
      ed.chain().setTextSelection(to).focus().run();
      (ed.view.nodeDOM(to) as HTMLElement | null)?.scrollIntoView?.({ block: "center" });
    } },
    { id: "p-blankpage", group: g, label: P.blankPageLong, icon: FilePlus2, keywords: "empty page", edits: true, unavailable: edit,
      run: () => { insertBlockAtCaret(ed!, "pageBreak", {}); insertBlockAtCaret(ed!, "pageBreak", {}); } },
    { id: "p-footer", group: g, label: P.footerLong, icon: PanelBottom, keywords: "footer page bottom", edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-pagenum", group: g, label: P.pageNumberLong, icon: Hash, keywords: "page numbers numbering position format", edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-date", group: g, label: P.date, icon: CalendarDays, keywords: "today time", edits: true, unavailable: edit,
      run: () => c().insertContent(new Date().toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" })).run() },
    { id: "p-lean", group: g, label: P.lean, icon: SquarePi, keywords: "proof theorem lean4 mathlib", edits: true, unavailable: edit,
      run: () => c().insertContent({ type: "codeBlock", attrs: { language: "lean", lineNumbers: true } }).run() },
    { id: "p-pagebreak", group: g, label: P.pageBreak, shortcut: "Mod+Enter", icon: SeparatorHorizontal, keywords: "new page", edits: true, unavailable: edit, run: () => insertBlockAtCaret(ed!, "pageBreak", {}) },
    ...(([["nextPage", P.sectionNext], ["continuous", P.sectionCont], ["oddPage", P.sectionOdd], ["evenPage", P.sectionEven]] as const).map(([kind, label]): Command => ({
      id: `p-section-${kind}`, group: g, label, icon: SeparatorHorizontal, keywords: "section columns layout", edits: true, unavailable: edit,
      run: () => insertBlockAtCaret(ed!, "sectionBreak", { kind, setup: null }),
    }))),
    ...(([["contents", P.toc, ListTree], ["figures", P.lof, ImageIcon], ["tables", P.lot, Table2]] as const).map(([kind, label, icon]): Command => ({
      id: `p-toc-${kind}`, group: g, label, icon, keywords: "contents list headings", edits: true, unavailable: edit,
      run: () => insertBlockAtCaret(ed!, "tableOfContents", { kind, levels: 3, title: null }),
    }))),
    // Page and paragraph.
    { id: "p-titlepage", group: g, label: P.titlePage, icon: FileText, keywords: "title page author course style apa mla", edits: true, unavailable: edit, run: () => paper?.act.titlePage() },
    { id: "p-pagesetup", group: g, label: P.pageSetup, icon: FileCog, keywords: "margins orientation size columns", edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-headers", group: g, label: P.headers, icon: PanelTop, keywords: "header footer page number running head", edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-font", group: g, label: P.font, icon: Type, keywords: "typeface size colour bold italic small capitals superscript", edits: true, unavailable: edit, run: () => paper?.act.font() },
    { id: "p-paragraph", group: g, label: P.paragraph, icon: Pilcrow, keywords: "indent spacing", edits: true, unavailable: edit, run: () => paper?.act.dialog("paragraph") },
    { id: "p-styles", group: g, label: P.styles, icon: Type, keywords: "heading presets", edits: true, unavailable: edit, run: () => paper?.act.dialog("styles") },
    { id: "p-painter", group: g, label: paper?.painter ? P.painterPaste : P.painterCopy, icon: Paintbrush, pressed: !!paper?.painter, edits: true, unavailable: edit, run: () => paper?.applyPainter() },
    { id: "p-clear", group: g, label: P.clear, shortcut: "Mod+\\", icon: RemoveFormatting, edits: true, unavailable: edit, run: () => { if (ed) clearFormatting(ed); } },
    { id: "p-undo", group: g, label: P.undo, shortcut: "Mod+Z", icon: Undo2, edits: true, unavailable: edit, run: () => c().undo().run() },
    { id: "p-redo", group: g, label: P.redo, shortcut: "Mod+Shift+Z", icon: Redo2, edits: true, unavailable: edit, run: () => c().redo().run() },
    { id: "p-save", group: g, label: P.save, shortcut: "Mod+S", icon: Save, edits: true, unavailable: edit, run: () => paper?.act.save() },
    { id: "p-find", group: g, label: P.findLong, shortcut: "Mod+F", icon: Search, keywords: "search", unavailable: why, run: () => paper?.act.find() },
    { id: "p-selectall", group: g, label: P.selectAll, shortcut: "Mod+A", icon: TextSelect, unavailable: why, run: () => c().selectAll().run() },
    { id: "p-wordcount", group: g, label: P.wordCount, icon: Hash, keywords: "words characters pages count", unavailable: why, run: () => paper?.act.dialog("count") },
    { id: "p-keys", group: g, label: P.paperKeys, icon: Keyboard, unavailable: why, run: () => paper?.act.dialog("shortcuts") },
    // Review.
    { id: "p-writing", group: g, label: P.writing, icon: SpellCheck, keywords: "grammar spelling style proofread", pressed: paper?.panel === "writing",
      edits: true, unavailable: edit ?? (paper?.writing ? undefined : "The writing check needs the desktop app."), run: panel("writing") },
    { id: "p-writing-settings", group: g, label: "Writing check settings…", icon: Settings2, keywords: "rules dictionary dialect ignore", edits: true,
      unavailable: edit ?? (paper?.writing ? undefined : "The writing check needs the desktop app."), run: () => paper?.act.writingSettings() },
    { id: "p-synonyms", group: g, label: P.synonyms, shortcut: "Shift+F7", icon: ArrowLeftRight, keywords: "thesaurus word", pressed: paper?.panel === "synonyms",
      edits: true, unavailable: edit ?? (paper?.synonyms ? undefined : "The thesaurus is not available here."), run: panel("synonyms") },
    { id: "p-comments", group: g, label: P.comments, icon: MessagesSquare, keywords: "notes review", pressed: paper?.panel === "comments", unavailable: why, run: panel("comments") },
    { id: "p-history", group: g, label: P.history, icon: History, keywords: "passage provenance where from", pressed: paper?.panel === "history", unavailable: why, run: panel("history") },
    { id: "p-versions", group: g, label: P.versions, icon: Layers, keywords: "restore saves", pressed: paper?.panel === "versions", unavailable: why, run: panel("versions") },
    { id: "p-compare", group: g, label: P.compare, icon: GitCompare, keywords: "diff changes", pressed: paper?.panel === "compare", unavailable: why, run: panel("compare") },
    // View.
    { id: "p-print", group: g, label: P.print, icon: Printer, keywords: "pages", pressed: !!paper?.view.print, unavailable: why, run: () => paper?.onView({ ...paper.view, print: true }) },
    { id: "p-web", group: g, label: P.web, icon: Globe, pressed: paper ? !paper.view.print : false, unavailable: why, run: () => paper?.onView({ ...paper.view, print: false }) },
    { id: "p-ruler", group: g, label: P.ruler, icon: Ruler, pressed: !!paper?.view.ruler, unavailable: why, run: () => paper?.onView({ ...paper.view, ruler: !paper.view.ruler }) },
    { id: "p-zoom-in", group: g, label: P.zoomIn, shortcut: "Mod+=", icon: ZoomIn, unavailable: why, run: () => zoom((paper?.view.zoom ?? 1) + 0.1) },
    { id: "p-zoom-out", group: g, label: P.zoomOut, shortcut: "Mod+-", icon: ZoomOut, unavailable: why, run: () => zoom((paper?.view.zoom ?? 1) - 0.1) },
    { id: "p-zoom-100", group: g, label: P.zoom100, icon: Scan, unavailable: why, run: () => zoom(1) },
    { id: "p-zoom-page", group: g, label: P.zoomPage, icon: File, unavailable: why, run: () => { const z = fitZoom("page"); if (z) zoom(z); } },
    { id: "p-zoom-width", group: g, label: P.zoomWidth, icon: MoveHorizontal, unavailable: why, run: () => { const z = fitZoom("width"); if (z) zoom(z); } },
  ];
  return list;
}

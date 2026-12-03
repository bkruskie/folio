// What is on each ribbon tab (ADR-0062). Tools are named by their command id (App.tsx, the wiring
// files and paperCommands.ts), so the ribbon and the command palette always run the same thing;
// a tool whose command is not there (not available in this build) is simply not drawn. Every
// action that used to be in the project panel, the top bar or the paper's menus and toolbars has
// a place here. Sizes as in Word: `big` (icon above its word) for a group's main tools, `row`
// (icon and word) for the others, icon alone where the picture says it (bold, align…).
import {
  BookOpen, Clipboard, Columns3, Eye, FileSearch, GraduationCap, Highlighter, History, Image as ImageIcon, Library, Link, ListTree,
  MessageSquare, Network, PanelTop, PanelsTopLeft, Pilcrow, Quote, Search, SeparatorHorizontal, ShieldCheck, Sigma, SpellCheck, Table2,
  Type, Users, Bookmark, BookA, HelpCircle, Maximize2, SquareCheck, ZoomIn, Columns2, Omega, BadgeCheck, Radical, SquareFunction, Sigma as SigmaIcon, Divide, Triangle, Infinity as InfinityIcon, Superscript, Heading, Heading1, Heading2, Heading3, Languages,
} from "lucide-react";
import type { RibbonItem, RibbonTab } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";
import { FontTool, IndentSpacingTool, ParagraphTool, StyleTool, TableTool, paperMenus } from "./PaperTools.tsx";
import type { PaperChrome } from "./paperBridge.ts";
import { SYMBOLS } from "../paper/LayoutBar.tsx";
import { insertBlockAtCaret } from "../paper/mathcode.ts";

const G = RS.groups;
const P = RS.paper;
const T = RS.tabs;

/** The ribbon's tabs; the contextual Table tab while the cursor is in a table. */
/** Research menus drawn by the window (they need its views): Import ▾ and Maps ▾. */
export interface ResearchMenus { importMenu?: RibbonItem | undefined; mapsMenu?: RibbonItem | undefined; languageMenu?: RibbonItem | undefined }

export function ribbonTabs({ inTable, paper, research }: { inTable: boolean; paper: PaperChrome | null; research: ResearchMenus }): RibbonTab[] {
  const menus = { ...paperMenus(paper), ...insertMenus(paper), ...referenceMenus(paper) };
  const tabs: RibbonTab[] = [
    { id: "home", label: T.home.label, tip: T.home.tip, groups: [
      { id: "clipboard", label: G.clipboard, icon: Clipboard, items: [{ cmd: "p-undo" }, { cmd: "p-painter" }, { cmd: "p-redo" }, { cmd: "p-clear" }] },
      { id: "font", label: G.font, icon: Type, launcher: { cmd: "p-font", label: RS.launcher.font }, items: [{ custom: "font", label: G.font, edits: true, render: () => <FontTool /> }] },
      { id: "paragraph", label: G.paragraph, icon: Pilcrow, launcher: { cmd: "p-paragraph", label: RS.launcher.paragraph }, items: [{ custom: "paragraph", label: G.paragraph, edits: true, render: () => <ParagraphTool /> }] },
      { id: "styles", label: G.styles, icon: Type, launcher: { cmd: "p-styles", label: RS.launcher.styles }, items: [{ custom: "style", label: G.styles, edits: true, render: () => <StyleTool /> }] },
      { id: "editing", label: G.editing, icon: Search, items: [{ cmd: "p-find", short: P.find, row: true }, { cmd: "p-selectall", short: P.selectAll, row: true }] },
    ] },
    { id: "insert", label: T.insert.label, tip: T.insert.tip, groups: [
      { id: "pages", label: G.pages, icon: PanelTop, items: [{ cmd: "p-titlepage", short: P.titlePageShort, big: true }, { cmd: "p-blankpage", short: P.blankPage, row: true }, { cmd: "p-pagebreak", short: P.pageBreak, row: true }] },
      { id: "tables", label: G.tables, icon: Table2, items: [{ custom: "table", label: G.tables, edits: true, big: true, render: () => <TableTool /> }] },
      { id: "illustrations", label: G.illustrations, icon: ImageIcon, items: [{ cmd: "p-figure", short: P.figureShort, big: true }] },
      { id: "links", label: G.links, icon: Link, items: [{ cmd: "p-link", short: P.linkShort, big: true }, { cmd: "p-bookmark", short: "Bookmark", row: true }, { cmd: "p-xref", short: P.xrefShort, row: true }] },
      { id: "comments", label: G.comments, icon: MessageSquare, items: [{ cmd: "p-comment", short: P.commentShort, big: true }] },
      { id: "headers", label: G.headers, icon: PanelTop, items: [{ cmd: "p-headers", short: P.header, row: true }, { cmd: "p-footer", short: P.footer, row: true }, { cmd: "p-pagenum", short: P.pageNumber, row: true }] },
      { id: "text", label: G.text, icon: Bookmark, items: [{ cmd: "p-footnote", short: P.footnoteShort, row: true }, { cmd: "p-date", short: P.dateShort, row: true }, { cmd: "p-hr", short: "Line", row: true }, { cmd: "p-code", short: P.codeShort, row: true }, { cmd: "p-lean", short: P.leanShort, row: true }] },
      { id: "symbols", label: G.symbols, icon: Omega, items: [menus.equation!, menus.symbol!] },
      { id: "cite", label: G.citations, icon: Quote, items: [{ cmd: "p-cite", short: P.citeShort, big: true }] },
    ] },
    { id: "layout", label: T.layout.label, tip: T.layout.tip, groups: [
      { id: "setup", label: G.setup, icon: PanelsTopLeft, launcher: { cmd: "p-pagesetup", label: RS.launcher.setup }, items: [menus.margins!, menus.orientation!, menus.size!, menus.columns!, menus.breaks!, menus.lineNumbers!] },
      { id: "paragraph", label: G.paragraph, icon: Pilcrow, launcher: { cmd: "p-paragraph", label: RS.launcher.paragraph }, items: [{ custom: "indents", label: G.paragraph, edits: true, render: () => <IndentSpacingTool /> }] },
      { id: "stylerules", label: G.styleRules, icon: BadgeCheck, items: [menus.styleRules!] },
    ] },
    { id: "references", label: T.references.label, tip: T.references.tip, groups: [
      { id: "contents", label: G.contents, icon: ListTree, items: [menus.toc!, menus.addText!] },
      { id: "footnotes", label: G.footnotes, icon: Bookmark, items: [{ cmd: "p-footnote", short: P.insertFootnote, big: true }, { cmd: "p-next-footnote", short: P.nextFootnote, row: true }] },
      { id: "citations", label: G.citationsBib, icon: Quote, items: [{ cmd: "p-cite", short: P.insertCitation, big: true }, { cmd: "sources-panel", short: P.manageSources, row: true },
        { ...menus.citeStyle!, big: false }, { cmd: "bibliography", short: P.bibliography, row: true }] },
      { id: "check", label: G.check, icon: BookOpen, items: [{ cmd: "cite", short: "Citation check", big: true }] },
      { id: "captions", label: G.captions, icon: ImageIcon, items: [{ cmd: "p-toc-figures", short: P.tableOfFigures, big: true }, { cmd: "p-toc-tables", short: P.listOfTables, row: true }, { cmd: "p-xref", short: P.xrefShort, row: true }] },
    ] },
    { id: "research", label: T.research.label, tip: T.research.tip, groups: [
      { id: "sources", label: G.sources, icon: Library, items: [{ cmd: "source-manager", short: "Sources", big: true }, research.importMenu!,
        { cmd: "source-details", short: "Source details", row: true }, { cmd: "source", short: "Read source", row: true }, { cmd: "cite-source", short: "Cite this source", row: true }] },
      { id: "evidence", label: G.evidence, icon: Highlighter, items: [{ cmd: "evidence", short: "Evidence", big: true }, { cmd: "add-claim", short: "Claims", big: true }] },
      { id: "maps", label: G.maps, icon: Network, items: [research.mapsMenu!, { cmd: "insights", short: "Insights", row: true }] },
      { id: "learning", label: G.learning, icon: GraduationCap, items: [{ cmd: "learning-review", short: "Learning review", big: true }, { cmd: "learning", short: "Concepts", row: true }, { cmd: "mark-concept", short: "Mark concept", row: true }, { cmd: "add-question", short: "Questions", row: true }] },
      { id: "lookup", label: G.lookup, icon: BookA, items: [{ cmd: "reference", short: "Reference", big: true }, { cmd: "p-synonyms", short: "Synonyms", row: true }] },
    ] },
    { id: "review", label: T.review.label, tip: T.review.tip, groups: [
      { id: "proofing", label: G.proofing, icon: SpellCheck, launcher: { cmd: "p-writing-settings", label: RS.launcher.proofing },
        items: [{ cmd: "p-writing", short: P.writingShort, big: true }, { cmd: "p-synonyms", short: "Thesaurus", row: true }, { cmd: "p-wordcount", short: "Word count", row: true }] },
      { id: "language", label: G.language, icon: Languages, items: research.languageMenu ? [research.languageMenu] : [] },
      { id: "comments", label: G.comments, icon: MessageSquare, items: [{ cmd: "p-comment", short: "New Comment", big: true }, { cmd: "p-comments", short: "Show comments", row: true }] },
      { id: "tracking", label: G.tracking, icon: History, items: [{ cmd: "p-history", short: "Passage History", big: true }, { cmd: "p-versions", short: P.versions, big: true }, { cmd: "p-compare", short: P.compareShort, row: true }] },
      { id: "integrity", label: G.integrity, icon: ShieldCheck, items: [{ cmd: "originality", short: "Originality", big: true }, { cmd: "checkpoint", short: "Checkpoint", big: true },
        { cmd: "provenance-report", short: "Provenance report", row: true }, { cmd: "ai-statement", short: "AI usage statement", row: true }] },
      { id: "group", label: G.group, icon: Users, items: [{ cmd: "group", short: "Group", big: true }, { cmd: "pass-on", short: "Pass to member", row: true }, { cmd: "receive", short: "Receive", row: true }] },
    ] },
    // As Word's View tab: how you look at the paper, nothing else (settings are in File › Options).
    { id: "view", label: T.view.label, tip: T.view.tip, groups: [
      { id: "views", label: G.views, icon: Eye, items: [{ cmd: "p-print", short: "Print Layout", big: true }, { cmd: "p-web", short: "Web Layout", big: true }, { cmd: "outline", short: "Outline", row: true }] },
      { id: "immersive", label: G.immersive, icon: Maximize2, items: [{ cmd: "writing", short: "Focus", big: true }] },
      { id: "show", label: G.show, icon: SquareCheck, items: [{ cmd: "p-ruler", short: P.ruler, check: true }, { cmd: "outline", short: "Navigation pane", check: true }] },
      { id: "zoom", label: G.zoom, icon: ZoomIn, items: [{ cmd: "zoom", short: "Zoom", big: true }, { cmd: "p-zoom-100", short: P.zoom100Short, big: true }, { cmd: "p-zoom-page", short: "One page", row: true }, { cmd: "p-zoom-width", short: "Page width", row: true }] },
      { id: "window", label: G.window, icon: Columns2, items: [{ cmd: "split", short: "Split", big: true }, { cmd: "sources-panel", short: "Sources panel", row: true }, { cmd: "right", short: "Side panel", row: true }] },
    ] },
    { id: "help", label: T.help.label, tip: T.help.tip, groups: [
      { id: "help", label: G.help, icon: HelpCircle, items: [{ cmd: "guide", short: "Guide", big: true }, { cmd: "palette", short: "Actions", big: true }, { cmd: "keys", short: "Shortcuts", big: true }, { cmd: "tour", short: "Tour", big: true }, { cmd: "keytips-list", short: "KeyTips", big: true }] },
    ] },
  ];
  if (inTable) {
    tabs.push({ id: "table", label: T.table.label, tip: T.table.tip, contextual: true, groups: [
      { id: "rowsCols", label: G.rowsCols, icon: Table2, items: [{ cmd: "p-add-row", short: "Row", big: true }, { cmd: "p-add-col", short: "Column", big: true }, { cmd: "p-del-table", short: "Delete", row: true }] },
      { id: "tableProps", label: G.tableProps, icon: FileSearch, items: [{ cmd: "p-table-props", short: P.tablePropsShort, big: true }] },
    ] });
  }
  return tabs;
}

/** Insert › Symbols: Equation ▾ (display, inline, a reference, common formulas) and Symbol ▾. */
function insertMenus(p: PaperChrome | null): Record<string, RibbonItem> {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const ins = (ch: string) => { p?.editor.chain().focus().insertContent(ch).run(); };
  const formulas: [string, string, typeof Radical][] = [
    ["Quadratic formula", "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", Radical],
    ["Pythagorean theorem", "a^2 + b^2 = c^2", Triangle],
    ["Sum", "\\sum_{i=1}^{n} x_i", SigmaIcon],
    ["Mean", "\\bar{x} = \\frac{1}{n} \\sum_{i=1}^{n} x_i", Divide],
    ["Integral", "\\int_{a}^{b} f(x)\\,dx", InfinityIcon],
    ["Exponential growth", "N(t) = N_0 e^{rt}", Superscript],
  ];
  const common = "§¶†…–—°±×÷≈≠≤≥→αβπΣ€£".split("");
  return {
    equation: { menu: "equation", label: P.equation, short: P.equationShort, icon: Radical, big: true, edits: true, unavailable: why, entries: () => [
      { label: P.displayEquation, icon: Radical, run: () => p?.act.equation() },
      { label: P.inlineEquation, icon: SquareFunction, run: () => p?.act.equationInline() },
      { label: P.eqref, icon: Link, run: () => p?.act.equationRef() },
      { sep: true, label: "", run: () => {} },
      ...formulas.map(([l, latex, icon]) => ({ label: l, icon, run: () => p?.act.formula(latex) })),
    ] },
    symbol: { menu: "symbol", label: P.symbolLong, short: "Symbol", icon: Omega, big: true, edits: true, unavailable: why, entries: () => [
      ...common.filter((ch) => SYMBOLS.includes(ch)).map((ch) => ({ label: `${ch}  ${SYMBOL_NAMES[ch] ?? ""}`.trim(), run: () => ins(ch) })),
      { sep: true, label: "", run: () => {} },
      { label: P.moreSymbols, icon: Omega, run: () => p?.act.dialog("symbol") },
    ] },
  };
}
const SYMBOL_NAMES: Record<string, string> = {
  "§": "section", "¶": "paragraph", "†": "dagger", "…": "ellipsis", "–": "en dash", "—": "em dash", "°": "degree", "±": "plus or minus", "×": "times",
  "÷": "divided by", "≈": "approximately", "≠": "not equal", "≤": "less or equal", "≥": "greater or equal", "→": "arrow", "α": "alpha", "β": "beta",
  "π": "pi", "Σ": "sigma", "€": "euro", "£": "pound",
};

/** References › Table of contents ▾ (the lists Folio builds and keeps up to date) and Add text ▾
 *  (the heading level of the current paragraph, which is what the contents list reads). */
function referenceMenus(p: PaperChrome | null): Record<string, RibbonItem> {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const ed = p?.editor;
  const level = (l: 0 | 1 | 2 | 3) => { if (!ed) return; const c = ed.chain().focus(); if (l === 0) c.setParagraph().run(); else c.setHeading({ level: l }).run(); };
  const cur = ed ? (ed.isActive("heading") ? Number(ed.getAttributes("heading").level) : 0) : -1;
  return {
    toc: { menu: "toc", label: P.tocLong, short: "Table of Contents", icon: ListTree, big: true, edits: true, unavailable: why, entries: () => [
      { label: P.toc, icon: ListTree, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "contents", levels: 3, title: null }); } },
      { label: P.lof, icon: ImageIcon, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "figures", levels: 3, title: null }); } },
      { label: P.lot, icon: Table2, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "tables", levels: 3, title: null }); } },
      { sep: true, label: "", run: () => {} },
      { label: P.tocUpdates, disabled: true, run: () => {} },
    ] },
    addText: { menu: "addText", label: P.addTextLong, short: P.addText, icon: Heading, edits: true, unavailable: why, entries: () => [
      { label: P.notInContents, icon: Pilcrow, checked: cur === 0, run: () => level(0) },
      { label: "Level 1", icon: Heading1, checked: cur === 1, run: () => level(1) },
      { label: "Level 2", icon: Heading2, checked: cur === 2, run: () => level(2) },
      { label: "Level 3", icon: Heading3, checked: cur === 3, run: () => level(3) },
    ] },
  };
}

// What is on each ribbon tab (ADR-0065). Tools are named by their command id (App.tsx, the wiring
// files and paperCommands.ts), so the ribbon and the command palette always run the same thing;
// a tool whose command is not there (not available in this build) is simply not drawn. Every
// action that used to be in the project panel, the top bar or the paper's menus and toolbars has
// a place here. Sizes as in Word: `big` (icon above its word) for a group's main tools, `row`
// (icon and word) for the others, icon alone where the picture says it (bold, align…).
import { t } from "../../i18n/index.ts";
import {
  BookOpen, Clipboard, Columns3, Eye, FileSearch, GraduationCap, Highlighter, History, Image as ImageIcon, Library, Link, ListTree,
  MessageSquare, Network, PanelTop, PanelsTopLeft, Pilcrow, Quote, Search, SeparatorHorizontal, ShieldCheck, Sigma, SpellCheck, Table2,
  Type, Users, Bookmark, BookA, HelpCircle, Maximize2, SquareCheck, ZoomIn, Columns2, Omega, BadgeCheck, Radical, SquareFunction, Sigma as SigmaIcon, Divide, Triangle, Infinity as InfinityIcon, Superscript, Heading, Heading1, Heading2, Heading3, Languages, Sparkles, Play, CircleCheck,
  MessageSquareQuote, Images, FileImage, ImagePlus, BookMarked,
} from "lucide-react";
import { Code2 } from "lucide-react";
import type { RibbonItem, RibbonTab } from "./Ribbon.tsx";
import { RS } from "./ribbonStrings.ts";
import { FontTool, IndentSpacingTool, ParagraphTool, StyleTool, TableTool, paperMenus } from "./PaperTools.tsx";
import type { PaperChrome } from "./paperBridge.ts";
import { SYMBOLS } from "../paper/LayoutBar.tsx";
import { insertBlockAtCaret } from "../paper/mathcode.ts";
import { TOUR_CHAPTERS, resumeTour, startTour, tourChapterName, tourState } from "../guide/Tour.tsx";
import { commentsMenu } from "../comments/commentsRibbon.tsx";
import { hyphenationMenu, notesMenu } from "../refs/refsCommands.tsx";

const G = RS.groups;
const P = RS.paper;
const T = RS.tabs;

/** The ribbon's tabs; the contextual Table tab while the cursor is in a table. */
/** Research menus drawn by the window (they need its views): Import ▾ and Maps ▾. */
export interface ResearchMenus { importMenu?: RibbonItem | undefined; mapsMenu?: RibbonItem | undefined; languageMenu?: RibbonItem | undefined }

export function ribbonTabs({ paper, research }: { paper: PaperChrome | null; research: ResearchMenus }): RibbonTab[] {
  const menus = { ...paperMenus(paper), ...insertMenus(paper), ...referenceMenus(paper) };
  const tabs: RibbonTab[] = [
    { id: "home", label: T.home.label, tip: T.home.tip, groups: [
      { id: "clipboard", label: G.clipboard, icon: Clipboard, items: [{ cmd: "p-undo" }, { cmd: "p-painter" }, { cmd: "p-redo" }, { cmd: "p-clear" }] },
      { id: "font", label: G.font, icon: Type, launcher: { cmd: "p-font", label: RS.launcher.font }, items: [{ custom: "font", label: G.font, edits: true, render: () => <FontTool /> }] },
      { id: "paragraph", label: G.paragraph, icon: Pilcrow, launcher: { cmd: "p-paragraph", label: RS.launcher.paragraph }, items: [{ custom: "paragraph", label: G.paragraph, edits: true, render: () => <ParagraphTool /> }] },
      { id: "styles", label: G.styles, icon: Type, launcher: { cmd: "p-styles", label: RS.launcher.styles }, items: [{ custom: "style", label: G.styles, edits: true, render: () => <StyleTool /> }] },
      { id: "editing", label: G.editing, icon: Search, items: [{ cmd: "p-find", short: P.find, row: true }, { cmd: "search", short: t("search.ribbonShort"), row: true }, { cmd: "p-selectall", short: P.selectAll, row: true }] },
    ] },
    { id: "insert", label: T.insert.label, tip: T.insert.tip, groups: [
      { id: "pages", label: G.pages, icon: PanelTop, items: [{ cmd: "p-titlepage", short: P.titlePageShort, big: true }, { cmd: "p-blankpage", short: P.blankPage, row: true }, { cmd: "p-pagebreak", short: P.pageBreak, row: true }] },
      { id: "tables", label: G.tables, icon: Table2, items: [{ custom: "table", label: G.tables, edits: true, big: true, render: () => <TableTool /> }] },
      // Insert › Picture ▾ (ADR-0074): from a file on the computer, or from your figures and pictures.
      { id: "illustrations", label: G.illustrations, icon: ImageIcon, items: [pictureMenu(paper)] },
      { id: "links", label: G.links, icon: Link, items: [{ cmd: "p-link", short: P.linkShort, big: true }, { cmd: "p-bookmark", short: RS.rb.bookmark, row: true }, { cmd: "p-xref", short: P.xrefShort, row: true }] },
      { id: "comments", label: G.comments, icon: MessageSquare, items: [{ cmd: "p-comment", short: P.commentShort, big: true }] },
      { id: "headers", label: G.headers, icon: PanelTop, items: [{ cmd: "p-headers", short: P.header, row: true }, { cmd: "p-footer", short: P.footer, row: true }, { cmd: "p-pagenum", short: P.pageNumber, row: true }] },
      { id: "text", label: G.text, icon: Bookmark, items: [{ cmd: "p-textbox", short: t("insert.textBox.short"), big: true }, { cmd: "p-footnote", short: P.footnoteShort, row: true }, { cmd: "p-date", short: P.dateShort, row: true }, { cmd: "p-hr", short: RS.rb.line, row: true }, { cmd: "p-code", short: P.codeShort, row: true }, { cmd: "p-lean", short: P.leanShort, row: true }] },
      { id: "symbols", label: G.symbols, icon: Omega, items: [menus.equation!, menus.symbol!] },
      { id: "cite", label: G.citations, icon: Quote, items: [{ cmd: "p-cite", short: P.citeShort, big: true }] },
    ] },
    { id: "layout", label: T.layout.label, tip: T.layout.tip, groups: [
      { id: "setup", label: G.setup, icon: PanelsTopLeft, launcher: { cmd: "p-pagesetup", label: RS.launcher.setup }, items: [menus.margins!, menus.orientation!, menus.size!, menus.columns!, menus.breaks!, menus.lineNumbers!, hyphenationMenu(paper)] },
      { id: "paragraph", label: G.paragraph, icon: Pilcrow, launcher: { cmd: "p-paragraph", label: RS.launcher.paragraph }, items: [{ custom: "indents", label: G.paragraph, edits: true, render: () => <IndentSpacingTool /> }] },
      { id: "stylerules", label: G.styleRules, icon: BadgeCheck, items: [menus.styleRules!] },
    ] },
    { id: "references", label: T.references.label, tip: T.references.tip, groups: [
      { id: "contents", label: G.contents, icon: ListTree, items: [menus.toc!, menus.addText!] },
      // Footnotes and endnotes (ADR-0072): the ↘ opens Footnote and Endnote, as in Word.
      { id: "footnotes", label: G.footnotes, icon: Bookmark, launcher: { cmd: "p-notes-dialog", label: t("refs.launcher") }, items: [{ cmd: "p-footnote", short: P.insertFootnote, big: true },
        { cmd: "p-endnote", short: t("refs.endnoteShort"), row: true }, notesMenu(paper)] },
      { id: "citations", label: G.citationsBib, icon: Quote, launcher: { cmd: "style-change", label: RS.launcher.citeStyle }, items: [{ cmd: "p-cite", short: P.insertCitation, big: true }, { cmd: "source-manager", short: P.manageSources, row: true },
        { ...menus.citeStyle!, big: false }, { cmd: "bibliography", short: P.bibliography, row: true }] },
      { id: "check", label: G.check, icon: BookOpen, items: [{ cmd: "cite", short: RS.rb.citationCheck, big: true }] },
      { id: "captions", label: G.captions, icon: ImageIcon, items: [{ cmd: "p-caption", short: t("insert.caption.short"), big: true }, { cmd: "p-toc-figures", short: P.tableOfFigures, row: true }, { cmd: "p-toc-tables", short: P.listOfTables, row: true }, { cmd: "p-xref", short: P.xrefShort, row: true }] },
      { id: "index", label: t("refs.group.index"), icon: BookMarked, items: [{ cmd: "p-mark-entry", short: t("refs.markShort"), big: true },
        { cmd: "p-insert-index", short: t("refs.insertIndexShort"), row: true }, { cmd: "p-update-index", short: t("refs.updateIndexShort"), row: true }] },
    ] },
    { id: "research", label: T.research.label, tip: T.research.tip, groups: [
      { id: "sources", label: G.sources, icon: Library, launcher: { cmd: "source-manager", label: RS.launcher.sources }, items: [{ cmd: "source-manager", short: RS.rb.sources, big: true }, research.importMenu!,
        { cmd: "source-details", short: RS.rb.sourceDetails, row: true }, { cmd: "source", short: RS.rb.readSource, row: true }, { cmd: "cite-source", short: RS.rb.citeSource, row: true }] },
      { id: "evidence", label: G.evidence, icon: Highlighter, items: [{ cmd: "evidence", short: RS.rb.evidence, big: true }, { cmd: "add-claim", short: RS.rb.claims, big: true }] },
      { id: "maps", label: G.maps, icon: Network, items: [research.mapsMenu!, { cmd: "insights", short: RS.rb.insights, row: true }] },
      { id: "learning", label: G.learning, icon: GraduationCap, items: [{ cmd: "p-concept", short: RS.rb.concept, big: true }, { cmd: "learning-review", short: RS.rb.learningReview, big: true },
        { cmd: "concept-layer", short: RS.rb.showConcepts, check: true }, { cmd: "learning", short: RS.rb.concepts, row: true }, { cmd: "add-question", short: RS.rb.question, row: true }] },
      { id: "lookup", label: G.lookup, icon: BookA, items: [{ cmd: "reference", short: RS.rb.reference, big: true }, { cmd: "p-synonyms", short: RS.rb.synonyms, row: true }] },
    ] },
    { id: "review", label: T.review.label, tip: T.review.tip, groups: [
      { id: "proofing", label: G.proofing, icon: SpellCheck, launcher: { cmd: "p-writing-settings", label: RS.launcher.proofing },
        items: [{ cmd: "p-writing", short: P.writingShort, big: true }, { cmd: "p-synonyms", short: RS.rb.thesaurus, row: true }, { cmd: "p-wordcount", short: RS.rb.wordCount, row: true }] },
      { id: "language", label: G.language, icon: Languages, items: research.languageMenu ? [research.languageMenu] : [] },
      { id: "comments", label: G.comments, icon: MessageSquare, items: [{ cmd: "p-comment", short: RS.rb.newComment, big: true },
        { cmd: "p-comment-delete", short: t("comments.ribbon.delete"), row: true }, { cmd: "p-comment-prev", short: t("comments.ribbon.prev"), row: true },
        { cmd: "p-comment-next", short: t("comments.ribbon.next"), row: true }, { ...commentsMenu(paper), big: true }] },
      { id: "tracking", label: G.tracking, icon: History, items: [{ cmd: "p-history", short: RS.rb.passageHistory, big: true }, { cmd: "p-versions", short: P.versions, big: true }, { cmd: "p-compare", short: P.compareShort, row: true },
        { cmd: "replay", short: t("replay.short"), row: true }] },
      { id: "integrity", label: G.integrity, icon: ShieldCheck, items: [{ cmd: "originality", short: RS.rb.originality, big: true }, { cmd: "checkpoint", short: RS.rb.checkpoint, big: true },
        { cmd: "provenance-report", short: RS.rb.provenance, row: true }, { cmd: "ai-statement", short: RS.rb.aiStatement, row: true },
        { cmd: "overview", short: t("insight.rb.overview"), row: true }, { cmd: "statistics", short: t("insight.rb.statistics"), row: true }] },
      { id: "group", label: G.group, icon: Users, launcher: { cmd: "group-details", label: t("gw.launcher") }, items: [{ cmd: "group", short: RS.rb.group, big: true }, { cmd: "pass-on", short: RS.rb.passOn, row: true }, { cmd: "receive", short: RS.rb.receive, row: true }] },
      // Instructor feedback (ADR-0070): give it in review mode; open it as the student.
      { id: "feedback", label: t("feedback.ribbon.group"), icon: MessageSquareQuote, items: [{ cmd: "feedback", short: t("feedback.ribbon.feedback"), big: true }, { cmd: "feedback-open", short: t("feedback.ribbon.open"), row: true }] },
    ] },
    // As Word's View tab: how you look at the paper, nothing else (settings are in File › Options).
    { id: "view", label: T.view.label, tip: T.view.tip, groups: [
      { id: "views", label: G.views, icon: Eye, items: [{ cmd: "p-print", short: RS.rb.printLayout, big: true }, { cmd: "p-web", short: RS.rb.webLayout, big: true }, { cmd: "outline", short: RS.rb.outline, row: true }] },
      { id: "immersive", label: G.immersive, icon: Maximize2, items: [{ cmd: "writing", short: RS.rb.focus, big: true }] },
      { id: "show", label: G.show, icon: SquareCheck, items: [{ cmd: "p-ruler", short: P.ruler, check: true }, { cmd: "outline", short: RS.rb.navPane, check: true },
        { cmd: "p-comments-show", short: t("comments.ribbon.showCheck"), check: true }] },
      { id: "zoom", label: G.zoom, icon: ZoomIn, items: [{ cmd: "zoom", short: RS.rb.zoom, big: true }, { cmd: "p-zoom-100", short: P.zoom100Short, big: true }, { cmd: "p-zoom-page", short: RS.rb.onePage, row: true }, { cmd: "p-zoom-width", short: RS.rb.pageWidth, row: true }] },
      { id: "window", label: G.window, icon: Columns2, items: [{ cmd: "split", short: RS.rb.split, big: true }, { cmd: "sources-panel", short: RS.rb.sourcesPanel, row: true }, { cmd: "right", short: RS.rb.sidePanel, row: true }] },
    ] },
    { id: "help", label: T.help.label, tip: T.help.tip, groups: [
      { id: "help", label: G.help, icon: HelpCircle, items: [{ cmd: "guide", short: RS.rb.guide, big: true }, { cmd: "palette", short: RS.rb.actions, big: true }, { cmd: "keys", short: RS.rb.shortcuts, big: true }, tourMenu(), { cmd: "keytips-list", short: RS.rb.keytips, big: true }] },
    ] },
  ];
  return tabs;
}

/** Help › Tour ▾: each chapter of the tour (ADR-0068), and Resume when one was paused. */
function tourMenu(): RibbonItem {
  return { menu: "tour", label: t("tour.menuLong"), short: RS.rb.tour, icon: Sparkles, big: true, entries: () => {
    const s = tourState();
    return [
      ...(s.paused ? [{ label: t("tour.resume", { chapter: tourChapterName(s.paused.chapter) }), icon: Play, run: resumeTour }, { sep: true, label: "", run: () => {} }] : []),
      ...TOUR_CHAPTERS.map((c) => ({ label: s.done.includes(c.id) ? t("tour.chapterDone", { chapter: tourChapterName(c.id) }) : tourChapterName(c.id), icon: s.done.includes(c.id) ? CircleCheck : Sparkles, run: () => startTour(c.id) })),
    ];
  } };
}

/** Insert › Picture ▾ (ADR-0074): a picture file from the computer (desktop app), or a saved
 *  figure or picture source of the project. */
function pictureMenu(p: PaperChrome | null): RibbonItem {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  return { menu: "picture", label: t("insert.picture.menuLong"), short: t("insert.picture.short"), icon: Images, big: true, edits: true, unavailable: why, entries: () => [
    { label: p?.pictureFile ? t("insert.picture.fromFile") : t("insert.picture.fromFileDesktop"), icon: FileImage, disabled: !p?.pictureFile, run: () => p?.act.picture?.() },
    { label: t("insert.picture.fromProject"), icon: ImagePlus, run: () => p?.act.figure() },
  ] };
}

/** Insert › Symbols: Equation ▾ (display, inline, a reference, common formulas) and Symbol ▾. */
function insertMenus(p: PaperChrome | null): Record<string, RibbonItem> {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const ins = (ch: string) => { p?.editor.chain().focus().insertContent(ch).run(); };
  const formulas: [string, string, typeof Radical][] = [
    [RS.eqn.quadratic, "x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}", Radical],
    [RS.eqn.pythagoras, "a^2 + b^2 = c^2", Triangle],
    [RS.eqn.sum, "\\sum_{i=1}^{n} x_i", SigmaIcon],
    [RS.eqn.mean, "\\bar{x} = \\frac{1}{n} \\sum_{i=1}^{n} x_i", Divide],
    [RS.eqn.integral, "\\int_{a}^{b} f(x)\\,dx", InfinityIcon],
    [RS.eqn.growth, "N(t) = N_0 e^{rt}", Superscript],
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
    symbol: { menu: "symbol", label: P.symbolLong, short: RS.rb.symbol, icon: Omega, big: true, edits: true, unavailable: why, entries: () => [
      ...common.filter((ch) => SYMBOLS.includes(ch)).map((ch) => ({ label: `${ch}  ${SYMBOL_NAMES()[ch] ?? ""}`.trim(), run: () => ins(ch) })),
      { sep: true, label: "", run: () => {} },
      { label: P.moreSymbols, icon: Omega, run: () => p?.act.dialog("symbol") },
    ] },
  };
}
const SYMBOL_NAMES = (): Record<string, string> => ({
  "§": RS.sym.section, "¶": RS.sym.paragraph, "†": RS.sym.dagger, "…": RS.sym.ellipsis, "–": RS.sym.endash, "—": RS.sym.emdash, "°": RS.sym.degree, "±": RS.sym.pm, "×": RS.sym.times,
  "÷": RS.sym.divided, "≈": RS.sym.approx, "≠": RS.sym.ne, "≤": RS.sym.le, "≥": RS.sym.ge, "→": RS.sym.arrow, "α": RS.sym.alpha, "β": RS.sym.beta,
  "π": RS.sym.pi, "Σ": RS.sym.sigma, "€": RS.sym.euro, "£": RS.sym.pound,
});

/** References › Table of contents ▾ (the lists Folio builds and keeps up to date) and Add text ▾
 *  (the heading level of the current paragraph, which is what the contents list reads). */
function referenceMenus(p: PaperChrome | null): Record<string, RibbonItem> {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const ed = p?.editor;
  const level = (l: 0 | 1 | 2 | 3) => { if (!ed) return; const c = ed.chain().focus(); if (l === 0) c.setParagraph().run(); else c.setHeading({ level: l }).run(); };
  const cur = ed ? (ed.isActive("heading") ? Number(ed.getAttributes("heading").level) : 0) : -1;
  return {
    toc: { menu: "toc", label: P.tocLong, short: RS.rb.toc, icon: ListTree, big: true, edits: true, unavailable: why, entries: () => [
      { label: P.toc, icon: ListTree, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "contents", levels: 3, title: null }); } },
      { label: P.lof, icon: ImageIcon, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "figures", levels: 3, title: null }); } },
      { label: P.lot, icon: Table2, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "tables", levels: 3, title: null }); } },
      // Captioned code listings (wave 17), kept up to date like the lists of figures and tables.
      { label: t("insert.caption.lol"), icon: Code2, run: () => { if (ed) insertBlockAtCaret(ed, "tableOfContents", { kind: "listings", levels: 3, title: null }); } },
      { sep: true, label: "", run: () => {} },
      { label: P.tocUpdates, disabled: true, run: () => {} },
    ] },
    addText: { menu: "addText", label: P.addTextLong, short: P.addText, icon: Heading, edits: true, unavailable: why, entries: () => [
      { label: P.notInContents, icon: Pilcrow, checked: cur === 0, run: () => level(0) },
      { label: RS.rb.level(1), icon: Heading1, checked: cur === 1, run: () => level(1) },
      { label: RS.rb.level(2), icon: Heading2, checked: cur === 2, run: () => level(2) },
      { label: RS.rb.level(3), icon: Heading3, checked: cur === 3, run: () => level(3) },
    ] },
  };
}

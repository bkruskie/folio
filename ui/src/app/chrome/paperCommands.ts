// The paper's tools as window commands (ADR-0065): the ribbon draws them and the command palette
// lists them, so every tool that was on the paper's own toolbars and menus is reachable both ways.
// Each runs what the paper's toolbar ran; while no paper is open they say why they cannot run.
import {
  Asterisk, BookA, Bookmark, Braces, Columns3, RemoveFormatting, FileCog, FileText, GitCompare, Globe, Hash, History, ImagePlus, Keyboard, Layers,
  Link, Link2, ListTree, Minus, MessageSquarePlus, MessagesSquare, Omega, PanelTop, Pilcrow, Printer, Quote, Radical, Redo2, Ruler,
  Save, Search, SeparatorHorizontal, SpellCheck, SquareFunction, Table2, TextSelect, Type, Undo2, ZoomIn, ZoomOut, Paintbrush, Rows3,
  Trash2, Lightbulb, Scan, ImageIcon, TableProperties, File, MoveHorizontal, FilePlus2, PanelBottom, CalendarDays, SquarePi, ArrowDownToLine, ArrowLeftRight, Settings2,
} from "lucide-react";
import type { Command } from "../commands.ts";
import { insertBlockAtCaret } from "../paper/mathcode.ts";
import { insertTextBox } from "../paper/insertObjects.ts";
import { clearFormatting } from "../paper/layoutExtensions.ts";
import type { PaperChrome, PaperPanel } from "./paperBridge.ts";
import { RS } from "./ribbonStrings.ts";
import { announce } from "../../components/guide.tsx";
import { fitZoom, setPaperZoom } from "./ZoomControl.tsx";
import { t } from "../../i18n/index.ts";
import { markSelectionInPaper } from "../paper/ConceptTools.tsx";
import { markSelectionAsConcept } from "../learning/ConceptDialog.tsx";
import { conceptStore } from "../learning/conceptStore.ts";
import { MARK_KEYS } from "../learning/ConceptLayer.tsx";
import { commentPrefs, commentsController, setCommentPrefs } from "../comments/prefs.ts";
import { ChevronLeft, ChevronRight, MessageSquareX, MessageSquareText, FileImage, TextCursorInput, Captions } from "lucide-react";
import { redoDelete, undoDelete } from "../comments/undo.ts";
import { refsCommands } from "../refs/refsCommands.tsx";

const P = RS.paper;

/** Commands for the open paper; `paper` is null when none is open. */
export function paperCommands(paper: PaperChrome | null): Command[] {
  const why = paper ? undefined : P.notOpen;
  const edit = paper?.readOnly ? P.readOnly : why;
  const ed = paper?.editor;
  const c = () => ed!.chain().focus();
  const panel = (p: PaperPanel) => () => paper?.setPanel(paper.panel === p ? null : p);
  const zoom = (z: number) => { if (paper) setPaperZoom(z); };
  const g = P.group;
  const list: Command[] = [
    // Insert and references.
    { id: "p-cite", group: g, label: P.cite, icon: Quote, keywords: RS.kw["p-cite"], edits: true, unavailable: edit, run: () => paper?.act.cite() },
    { id: "p-footnote", group: g, label: P.footnote, shortcut: "Mod+Alt+F", global: true, icon: Asterisk, keywords: RS.kw["p-footnote"], edits: true, unavailable: edit, run: () => paper?.act.note() },
    { id: "p-figure", group: g, label: P.figure, icon: ImagePlus, keywords: RS.kw["p-figure"], edits: true, unavailable: edit, run: () => paper?.act.figure() },
    // Insert › Picture › From a file, Insert › Text box, References › Insert caption (ADR-0074).
    { id: "p-picture-file", group: g, label: t("insert.cmd.pictureFile"), icon: FileImage, keywords: t("insert.kw.pictureFile"), edits: true,
      unavailable: edit ?? (paper?.pictureFile ? undefined : t("insert.why.desktopOnly")), run: () => paper?.act.picture?.() },
    { id: "p-textbox", group: g, label: t("insert.cmd.textBox"), icon: TextCursorInput, keywords: t("insert.kw.textBox"), edits: true, unavailable: edit,
      run: () => { if (ed) insertTextBox(ed); } },
    { id: "p-caption", group: g, label: t("insert.cmd.caption"), icon: Captions, keywords: t("insert.kw.caption"), edits: true, unavailable: edit,
      run: () => paper?.act.caption?.() },
    { id: "p-comment", group: g, label: P.comment, shortcut: "Mod+Alt+M", global: true, icon: MessageSquarePlus, keywords: RS.kw["p-comment"], edits: true, unavailable: paper?.annotate ? why : edit, run: () => paper?.act.comment() },
    { id: "p-equation", group: g, label: P.equation, icon: Radical, keywords: RS.kw["p-equation"], edits: true, unavailable: edit, run: () => paper?.act.equation() },
    { id: "p-eqref", group: g, label: P.eqref, icon: SquareFunction, keywords: RS.kw["p-eqref"], edits: true, unavailable: edit, run: () => paper?.act.equationRef() },
    { id: "p-code", group: g, label: P.code, icon: Braces, keywords: RS.kw["p-code"], edits: true, unavailable: edit, run: () => paper?.act.code() },
    { id: "p-table", group: g, label: P.table, icon: Table2, keywords: RS.kw["p-table"], edits: true, unavailable: edit, run: () => c().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run() },
    { id: "p-table-props", group: g, label: P.tableProps, icon: TableProperties, keywords: RS.kw["p-table-props"], edits: true, unavailable: edit, run: () => paper?.act.dialog("table") },
    { id: "p-add-row", group: g, label: P.addRow, icon: Rows3, edits: true, unavailable: edit, run: () => c().addRowAfter().run() },
    { id: "p-add-col", group: g, label: P.addCol, icon: Columns3, edits: true, unavailable: edit, run: () => c().addColumnAfter().run() },
    { id: "p-del-table", group: g, label: P.delTable, icon: Trash2, edits: true, unavailable: edit, run: () => c().deleteTable().run() },
    { id: "p-link", group: g, label: P.link, shortcut: "Mod+K", icon: Link, keywords: RS.kw["p-link"], edits: true, unavailable: edit, run: () => paper?.act.dialog("link") },
    { id: "p-bookmark", group: g, label: P.bookmark, icon: Bookmark, keywords: RS.kw["p-bookmark"], edits: true, unavailable: edit, run: () => paper?.act.dialog("bookmark") },
    { id: "p-xref", group: g, label: P.xref, icon: Link2, keywords: RS.kw["p-xref"], edits: true, unavailable: edit, run: () => paper?.act.dialog("xref") },
    { id: "p-symbol", group: g, label: P.symbol, icon: Omega, keywords: RS.kw["p-symbol"], edits: true, unavailable: edit, run: () => paper?.act.dialog("symbol") },
    { id: "p-hr", group: g, label: P.hr, icon: Minus, keywords: RS.kw["p-hr"], edits: true, unavailable: edit, run: () => c().setHorizontalRule().run() },
    { id: "p-next-footnote", group: g, label: P.nextFootnoteLong, icon: ArrowDownToLine, keywords: RS.kw["p-next-footnote"], unavailable: why, run: () => {
      if (!ed) return;
      let to = -1;
      ed.state.doc.descendants((n, pos) => { if (to < 0 && n.type.name === "footnote" && pos > ed.state.selection.from) to = pos; return to < 0; });
      if (to < 0) { announce(P.noFootnote); return; }
      ed.chain().setTextSelection(to).focus().run();
      (ed.view.nodeDOM(to) as HTMLElement | null)?.scrollIntoView?.({ block: "center" });
    } },
    { id: "p-blankpage", group: g, label: P.blankPageLong, icon: FilePlus2, keywords: RS.kw["p-blankpage"], edits: true, unavailable: edit,
      run: () => { insertBlockAtCaret(ed!, "pageBreak", {}); insertBlockAtCaret(ed!, "pageBreak", {}); } },
    { id: "p-footer", group: g, label: P.footerLong, icon: PanelBottom, keywords: RS.kw["p-footer"], edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-pagenum", group: g, label: P.pageNumberLong, icon: Hash, keywords: RS.kw["p-pagenum"], edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-date", group: g, label: P.date, icon: CalendarDays, keywords: RS.kw["p-date"], edits: true, unavailable: edit,
      run: () => c().insertContent(new Date().toLocaleDateString(undefined, { year: "numeric", month: "long", day: "numeric" })).run() },
    { id: "p-lean", group: g, label: P.lean, icon: SquarePi, keywords: RS.kw["p-lean"], edits: true, unavailable: edit,
      run: () => c().insertContent({ type: "codeBlock", attrs: { language: "lean", lineNumbers: true } }).run() },
    { id: "p-pagebreak", group: g, label: P.pageBreak, shortcut: "Mod+Enter", icon: SeparatorHorizontal, keywords: RS.kw["p-pagebreak"], edits: true, unavailable: edit, run: () => insertBlockAtCaret(ed!, "pageBreak", {}) },
    ...(([["nextPage", P.sectionNext], ["continuous", P.sectionCont], ["oddPage", P.sectionOdd], ["evenPage", P.sectionEven]] as const).map(([kind, label]): Command => ({
      id: `p-section-${kind}`, group: g, label, icon: SeparatorHorizontal, keywords: RS.kw["p-section"], edits: true, unavailable: edit,
      run: () => insertBlockAtCaret(ed!, "sectionBreak", { kind, setup: null }),
    }))),
    ...(([["contents", P.toc, ListTree], ["figures", P.lof, ImageIcon], ["tables", P.lot, Table2]] as const).map(([kind, label, icon]): Command => ({
      id: `p-toc-${kind}`, group: g, label, icon, keywords: RS.kw["p-toc"], edits: true, unavailable: edit,
      run: () => insertBlockAtCaret(ed!, "tableOfContents", { kind, levels: 3, title: null }),
    }))),
    // Research › Learning: the selected words as a concept in one step (the paper's Concept tool).
    { id: "p-concept", group: g, label: t("paper.markTheSelectedWordsAs", { MARK_KEYS }), icon: Lightbulb, keywords: RS.kw["p-concept"],
      unavailable: why ?? (conceptStore().api ? undefined : t("learning.notAvailableHere")),
      run: () => { if (ed && !ed.state.selection.empty) markSelectionInPaper(ed); else markSelectionAsConcept(); } },
    // Page and paragraph.
    { id: "p-titlepage", group: g, label: P.titlePage, icon: FileText, keywords: RS.kw["p-titlepage"], edits: true, unavailable: edit, run: () => paper?.act.titlePage() },
    { id: "p-pagesetup", group: g, label: P.pageSetup, icon: FileCog, keywords: RS.kw["p-pagesetup"], edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-headers", group: g, label: P.headers, icon: PanelTop, keywords: RS.kw["p-headers"], edits: true, unavailable: edit, run: () => paper?.act.dialog("page") },
    { id: "p-font", group: g, label: P.font, icon: Type, keywords: RS.kw["p-font"], edits: true, unavailable: edit, run: () => paper?.act.font() },
    { id: "p-paragraph", group: g, label: P.paragraph, icon: Pilcrow, keywords: RS.kw["p-paragraph"], edits: true, unavailable: edit, run: () => paper?.act.dialog("paragraph") },
    { id: "p-styles", group: g, label: P.styles, icon: Type, keywords: RS.kw["p-styles"], edits: true, unavailable: edit, run: () => paper?.act.dialog("styles") },
    { id: "p-painter", group: g, label: paper?.painter ? P.painterPaste : P.painterCopy, icon: Paintbrush, pressed: !!paper?.painter, edits: true, unavailable: edit, run: () => paper?.applyPainter() },
    { id: "p-clear", group: g, label: P.clear, shortcut: "Mod+\\", icon: RemoveFormatting, edits: true, unavailable: edit, run: () => { if (ed) clearFormatting(ed); } },
    // A comment just deleted comes back first, when that was the last thing done (ADR-0072).
    { id: "p-undo", group: g, label: P.undo, shortcut: "Mod+Z", icon: Undo2, edits: true, unavailable: edit, run: () => { if (!undoDelete()) c().undo().run(); } },
    { id: "p-redo", group: g, label: P.redo, shortcut: "Mod+Shift+Z", icon: Redo2, edits: true, unavailable: edit, run: () => { if (!redoDelete()) c().redo().run(); } },
    { id: "p-save", group: g, label: P.save, shortcut: "Mod+S", icon: Save, edits: true, unavailable: edit, run: () => paper?.act.save() },
    { id: "p-find", group: g, label: P.findLong, shortcut: "Mod+F", icon: Search, keywords: RS.kw["p-find"], unavailable: why, run: () => paper?.act.find() },
    { id: "p-selectall", group: g, label: P.selectAll, shortcut: "Mod+A", icon: TextSelect, unavailable: why, run: () => c().selectAll().run() },
    { id: "p-wordcount", group: g, label: P.wordCount, icon: Hash, keywords: RS.kw["p-wordcount"], unavailable: why, run: () => paper?.act.dialog("count") },
    { id: "p-keys", group: g, label: P.paperKeys, icon: Keyboard, unavailable: why, run: () => paper?.act.dialog("shortcuts") },
    // Review.
    { id: "p-writing", group: g, label: P.writing, shortcut: "F7", global: true, icon: SpellCheck, keywords: RS.kw["p-writing"], pressed: paper?.panel === "writing",
      edits: true, unavailable: edit ?? (paper?.writing ? undefined : RS.cmd.writingNeedsDesktop), run: panel("writing") },
    { id: "p-writing-settings", group: g, label: RS.cmd.writingSettings, icon: Settings2, keywords: RS.kw["p-writing-settings"], edits: true,
      unavailable: edit ?? (paper?.writing ? undefined : RS.cmd.writingNeedsDesktop), run: () => paper?.act.writingSettings() },
    { id: "p-synonyms", group: g, label: P.synonyms, shortcut: "Shift+F7", icon: ArrowLeftRight, keywords: RS.kw["p-synonyms"], pressed: paper?.panel === "synonyms",
      edits: true, unavailable: edit ?? (paper?.synonyms ? undefined : RS.cmd.noThesaurus), run: panel("synonyms") },
    { id: "p-comments", group: g, label: P.comments, icon: MessagesSquare, keywords: RS.kw["p-comments"], pressed: paper?.panel === "comments", unavailable: why,
      run: () => { if (!paper) return; if (paper.panel === "comments") paper.setPanel(null); else { setCommentPrefs({ mode: "panel" }); paper.setPanel("comments"); } } },
    // Review › Comments (ADR-0066): Delete (withdraws your own comment; it stays on record), Previous, Next, and View › Show › Comments.
    ...commentCommands(paper, why, edit),
    // References › Endnotes and Index, Layout › Hyphenation (ADR-0072).
    ...refsCommands(paper),
    { id: "p-history", group: g, label: P.history, icon: History, keywords: RS.kw["p-history"], pressed: paper?.panel === "history", unavailable: why, run: panel("history") },
    { id: "p-versions", group: g, label: P.versions, icon: Layers, keywords: RS.kw["p-versions"], pressed: paper?.panel === "versions", unavailable: why, run: panel("versions") },
    { id: "p-compare", group: g, label: P.compare, icon: GitCompare, keywords: RS.kw["p-compare"], pressed: paper?.panel === "compare", unavailable: why, run: panel("compare") },
    // View.
    { id: "p-print", group: g, label: P.print, icon: Printer, keywords: RS.kw["p-print"], pressed: !!paper?.view.print, unavailable: why, run: () => paper?.onView({ ...paper.view, print: true }) },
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

/** Review › Comments: Delete, Previous and Next act on the comments the paper shows now; View ›
 *  Show › Comments shows or hides them (ADR-0066). */
function commentCommands(paper: PaperChrome | null, why: string | undefined, edit: string | undefined): Command[] {
  const g = P.group;
  const c = commentsController();
  const none = why ?? (!c || !c.count ? t("comments.why.none") : undefined);
  const prefs = commentPrefs();
  return [
    { id: "p-comment-delete", group: g, label: t("comments.cmd.delete"), shortcut: "Alt+Delete", global: true, icon: MessageSquareX, keywords: t("comments.kw.delete"), edits: true,
      unavailable: edit ?? none ?? (!c?.active ? t("comments.why.select") : !c.activeIsMine ? t("comments.why.notMine") : undefined),
      run: () => commentsController()?.withdrawActive() },
    { id: "p-comment-prev", group: g, label: t("comments.cmd.prev"), shortcut: "Alt+PageUp", global: true, icon: ChevronLeft, keywords: t("comments.kw.nav"), unavailable: none, run: () => commentsController()?.prev() },
    { id: "p-comment-next", group: g, label: t("comments.cmd.next"), shortcut: "Alt+PageDown", global: true, icon: ChevronRight, keywords: t("comments.kw.nav"), unavailable: none, run: () => commentsController()?.next() },
    { id: "p-comments-show", group: g, label: t("comments.cmd.show"), icon: MessageSquareText, keywords: t("comments.kw.show"), unavailable: why,
      pressed: prefs.mode !== "hidden",
      run: () => {
        const p = commentPrefs();
        if (p.mode === "hidden") setCommentPrefs({ mode: lastShown });
        else { lastShown = p.mode; setCommentPrefs({ mode: "hidden" }); if (paper?.panel === "comments") paper.setPanel(null); }
      } },
  ];
}
let lastShown: "margin" | "panel" = "margin";

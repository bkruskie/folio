// References › Footnotes (endnotes, the ↘ Footnote and Endnote dialog, Next ▾), References › Index
// (Mark Entry, Insert Index, Update Index) and Layout › Hyphenation ▾ as window commands and ribbon
// items (ADR-0072). Each says why it cannot run while no paper is open or the paper is read-only.
import {
  ArrowDownToLine, ArrowUpToLine, BookMarked, FileStack, ListOrdered, RefreshCw, Rows4, SquareAsterisk, Tag, WrapText, Ban, Pilcrow, FileX2, FileCheck2, Languages,
} from "lucide-react";
import type { Command } from "../commands.ts";
import type { RibbonItem } from "../chrome/Ribbon.tsx";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import { RS } from "../chrome/ribbonStrings.ts";
import { announce } from "../../components/guide.tsx";
import { t } from "../../i18n/index.ts";
import { goToNote, type NoteKind } from "./notes.ts";
import { hasIndex } from "./indexing.ts";
import { refreshLayout } from "../paper/layoutExtensions.ts";
import { hyphenationOf, languageName, languageOf, paragraphRefuses, pdfHyphenates, toggleParagraphHyphenation, withHyphenation } from "./hyphenation.ts";
import { openRefsDialog } from "./RefsDialogs.tsx";

const P = RS.paper;

export function refsCommands(paper: PaperChrome | null): Command[] {
  const why = paper ? undefined : P.notOpen;
  const edit = paper?.readOnly ? P.readOnly : why;
  const ed = paper?.editor;
  const g = P.group;
  return [
    { id: "p-endnote", group: g, label: t("refs.endnote"), shortcut: "Mod+Alt+D", global: true, icon: SquareAsterisk, keywords: t("refs.endnoteKw"), edits: true, unavailable: edit,
      run: () => openRefsDialog("endnote") },
    { id: "p-notes-dialog", group: g, label: t("refs.dialog"), icon: FileStack, keywords: t("refs.dialogKw"), edits: true, unavailable: edit, run: () => openRefsDialog("notes") },
    { id: "p-mark-entry", group: g, label: t("refs.mark"), shortcut: "Alt+Shift+X", global: true, icon: Tag, keywords: t("refs.markKw"), edits: true,
      unavailable: edit, run: () => openRefsDialog("mark") },
    { id: "p-insert-index", group: g, label: t("refs.insertIndex"), icon: BookMarked, keywords: t("refs.insertIndexKw"), edits: true, unavailable: edit,
      run: () => openRefsDialog("index") },
    { id: "p-update-index", group: g, label: t("refs.updateIndex"), icon: RefreshCw, keywords: t("refs.insertIndexKw"),
      unavailable: why ?? (ed && !hasIndex(ed.state.doc) ? t("refs.noIndex") : undefined),
      run: () => { if (ed) { refreshLayout(ed); announce(t("refs.updated")); } } },
    ...(["none", "automatic"] as const).map((h): Command => ({
      id: `p-hyph-${h}`, group: g, label: `${t("refs.hyph")}: ${t(`refs.hyph.${h}`)}`, icon: h === "none" ? Ban : WrapText, keywords: t("refs.hyphKw"), edits: true, unavailable: edit,
      pressed: paper ? hyphenationOf(paper.settings) === h : undefined,
      run: () => {
        if (!paper || hyphenationOf(paper.settings) === h) return;
        void paper.onSettings(withHyphenation(paper.settings, h)).then(() => announce(t(`refs.hyph.done.${h}`)), () => {});
      },
    })),
    { id: "p-hyph-options", group: g, label: t("refs.hyphOptions"), icon: Languages, keywords: t("refs.hyphKw"), edits: true, unavailable: edit, run: () => openRefsDialog("hyph") },
    { id: "p-hyph-para", group: g, label: t("refs.hyph.para"), icon: Pilcrow, keywords: t("refs.hyphKw"), edits: true, unavailable: edit,
      pressed: ed ? paragraphRefuses(ed) : undefined,
      run: () => { if (ed) announce(t(toggleParagraphHyphenation(ed) ? "refs.hyph.done.paraOn" : "refs.hyph.done.paraOff")); } },
  ];
}

/** References › Footnotes › Next Footnote ▾ (as Word): next or previous footnote or endnote. */
export function notesMenu(p: PaperChrome | null): RibbonItem {
  const why = p ? undefined : P.notOpen;
  const go = (kind: NoteKind, dir: 1 | -1) => () => { if (p && !goToNote(p.editor, kind, dir)) announce(t(`refs.none.${kind}`)); };
  return { menu: "nextNote", label: t("refs.nextMenu"), short: P.nextFootnote, icon: ArrowDownToLine, unavailable: why, entries: () => [
    { label: t("refs.next.footnote"), icon: ArrowDownToLine, run: go("footnote", 1) },
    { label: t("refs.prev.footnote"), icon: ArrowUpToLine, run: go("footnote", -1) },
    { label: t("refs.next.endnote"), icon: ListOrdered, run: go("endnote", 1) },
    { label: t("refs.prev.endnote"), icon: Rows4, run: go("endnote", -1) },
  ] };
}

/** Layout › Page Setup › Hyphenation ▾ (as Word): None, Automatic, and the paragraph's own setting. */
export function hyphenationMenu(p: PaperChrome | null): RibbonItem {
  const why = p ? (p.readOnly ? P.readOnly : undefined) : P.notOpen;
  const cur = p ? hyphenationOf(p.settings) : "none";
  const set = (h: "none" | "automatic") => () => {
    if (!p || cur === h) return;
    void p.onSettings(withHyphenation(p.settings, h)).then(() => announce(t(`refs.hyph.done.${h}`)), () => {});
  };
  return { menu: "hyphenation", label: t("refs.hyphLong"), short: t("refs.hyph"), icon: WrapText, edits: true, unavailable: why, entries: () => [
    { label: t("refs.hyph.none"), icon: Ban, checked: cur === "none", run: set("none") },
    { label: t("refs.hyph.automatic"), icon: WrapText, checked: cur === "automatic", run: set("automatic") },
    { sep: true, label: "", run: () => {} },
    { label: t("refs.hyph.para"), icon: Pilcrow, checked: p ? paragraphRefuses(p.editor) : false,
      run: () => { if (p) announce(t(toggleParagraphHyphenation(p.editor) ? "refs.hyph.done.paraOn" : "refs.hyph.done.paraOff")); } },
    { sep: true, label: "", run: () => {} },
    { label: t("refs.hyphOptions"), icon: Languages, run: () => openRefsDialog("hyph") },
    // What the PDF does with the paper's language (patterns for English and Spanish).
    { label: pdfLine(p), icon: p && !pdfHyphenates(languageOf(p.settings)) ? FileX2 : FileCheck2, disabled: true, run: () => {} },
  ] };
}

function pdfLine(p: PaperChrome | null): string {
  const lang = p ? languageOf(p.settings) : "";
  const name = languageName(lang);
  return pdfHyphenates(lang) ? t("refs.hyph.pdfYes", { language: name }) : t("refs.hyph.pdfNo", { language: name });
}

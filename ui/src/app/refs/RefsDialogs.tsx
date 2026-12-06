// The dialogs of References › Footnotes and References › Index (ADR-0072): Insert endnote (its
// words), Footnote and Endnote (numbering, where endnotes go, converting), and Mark Index Entry.
// They act on the open paper through the editor (saved and recorded as any edit is) and its
// settings. Opened from the ribbon, the command palette or a shortcut; the window mounts the host.
import { useState, useSyncExternalStore } from "react";
import type { Editor } from "@tiptap/core";
import { useT } from "../../i18n/index.ts";
import { announce } from "../../components/guide.tsx";
import { Dialog } from "../paper/LayoutBar.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { usePaperChrome, type PaperChrome } from "../chrome/paperBridge.ts";
import type { EndnotePlace } from "../../contracts/EndnotePlace";
import type { NumberFormat } from "../../contracts/NumberFormat";
import { ENDNOTE_PLACES, NUMBER_FORMATS, convertNotes, formatNumber, insertNote, kindOf, noteAtCursor, noteSetup, notesIn, withNotes, type Conversion } from "./notes.ts";
import { cleanTerm, entryProblem, markEntry, trimmedSelection } from "./indexing.ts";

export type RefsDialog = "endnote" | "notes" | "mark";
let open: RefsDialog | null = null;
const listeners = new Set<() => void>();
const set = (d: RefsDialog | null) => { open = d; for (const l of listeners) l(); };
export function openRefsDialog(d: RefsDialog): void { set(d); }
const snap = () => open;
const sub = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

/** Mounted once by the window: shows the dialog asked for, for the paper that is open. */
export function RefsDialogs() {
  const which = useSyncExternalStore(sub, snap, snap);
  const paper = usePaperChrome();
  if (!which || !paper || paper.readOnly) return null;
  const close = () => { set(null); if (!paper.editor.isDestroyed) paper.editor.commands.focus(); };
  if (which === "endnote") return <EndnoteDialog editor={paper.editor} onClose={close} />;
  if (which === "notes") return <NotesDialog paper={paper} onClose={close} />;
  return <MarkEntryDialog editor={paper.editor} onClose={close} />;
}

function EndnoteDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  const add = () => {
    if (!insertNote(editor, "endnote", text)) return;
    const s = (editor.storage as unknown as { folioNotes?: { setup: { endnotes: NumberFormat } } }).folioNotes?.setup.endnotes ?? "lower_roman";
    const n = notesIn(editor.state.doc).filter((x) => x.kind === "endnote" && x.pos < editor.state.selection.from).length;
    announce(t("refs.endnoteAdded", { label: formatNumber(Math.max(1, n), s) }));
    onClose();
  };
  return (
    <Dialog title={t("refs.endnoteTitle")} onClose={onClose} onSubmit={add} submit={t("refs.insert")}>
      <p className="fo-muted">{t("refs.info")}<InfoTip title={t("refs.endnotes")} text={t("refs.info")} anchor="endnotes" /></p>
      <label className="fo-field"><span>{t("refs.noteText")}</span>
        <textarea className="fo-refs-note" autoFocus maxLength={4000} value={text} onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); add(); } }} /></label>
    </Dialog>
  );
}

function NotesDialog({ paper, onClose }: { paper: PaperChrome; onClose: () => void }) {
  const t = useT();
  const start = noteSetup(paper.settings);
  const [foot, setFoot] = useState<NumberFormat>(start.footnotes);
  const [end, setEnd] = useState<NumberFormat>(start.endnotes);
  const [place, setPlace] = useState<EndnotePlace>(start.place);
  const [error, setError] = useState<string | null>(null);
  const [, redraw] = useState(0);
  const ed = paper.editor;
  const notes = notesIn(ed.state.doc);
  const here = noteAtCursor(ed.state);
  const convert = (how: Conversion, only?: number) => {
    const n = convertNotes(ed, how, only);
    announce(t("refs.converted", { count: n }));
    redraw((x) => x + 1);
  };
  const apply = async () => {
    try {
      await paper.onSettings(withNotes(paper.settings, { footnotes: foot, endnotes: end, place }));
      announce(t("refs.saved"));
      onClose();
    } catch (e) { setError(e instanceof Error ? e.message : String((e as { summary?: string }).summary ?? e)); }
  };
  const fmt = (v: NumberFormat, on: (f: NumberFormat) => void, label: string, name: string) => (
    <label className="fo-field fo-field-inline"><span>{label}</span>
      <select aria-label={name} value={v} onChange={(e) => on(e.target.value as NumberFormat)}>
        {NUMBER_FORMATS.map((f) => <option key={f} value={f}>{t(`refs.fmt.${f}`)}</option>)}
      </select></label>
  );
  const foots = notes.filter((x) => x.kind === "footnote").length;
  const ends = notes.length - foots;
  return (
    <Dialog title={t("refs.dialog")} onClose={onClose} onSubmit={apply} error={error}>
      <p className="fo-muted">{t("refs.counts", { foot: foots, end: ends })}<InfoTip title={t("refs.dialog")} text={t("refs.info")} anchor="endnotes" /></p>
      <fieldset><legend>{t("refs.location")}</legend>
        <div className="fo-refs-grid">
          <span>{t("refs.footnotes")}</span><span>{t("refs.footBottom")}</span>
          <label htmlFor="fo-refs-place">{t("refs.endnotes")}</label>
          <select id="fo-refs-place" aria-label={t("refs.placeLabel")} value={place} onChange={(e) => setPlace(e.target.value as EndnotePlace)}>
            {ENDNOTE_PLACES.map((p) => <option key={p} value={p}>{t(`refs.place.${p}`)}</option>)}
          </select>
        </div>
      </fieldset>
      <fieldset><legend>{t("refs.format")}</legend>
        {fmt(foot, setFoot, t("refs.footnotes"), t("refs.fmtFoot"))}
        {fmt(end, setEnd, t("refs.endnotes"), t("refs.fmtEnd"))}
      </fieldset>
      <fieldset><legend>{t("refs.convert")}</legend>
        <div className="fo-refs-convert">
          {here ? <button type="button" className="fo-secondary" onClick={() => convert("swap", here.pos)}>
            {kindOf(here.node) === "footnote" ? t("refs.convert.thisToEnd") : t("refs.convert.thisToFoot")}</button> : null}
          <button type="button" className="fo-secondary" disabled={!foots} onClick={() => convert("toEnd")}>{t("refs.convert.toEnd")}</button>
          <button type="button" className="fo-secondary" disabled={!ends} onClick={() => convert("toFoot")}>{t("refs.convert.toFoot")}</button>
          <button type="button" className="fo-secondary" disabled={!foots || !ends} onClick={() => convert("swap")}>{t("refs.convert.swap")}</button>
        </div>
      </fieldset>
    </Dialog>
  );
}

function MarkEntryDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const { from, to } = editor.state.selection;
  // The selected words without the spaces and punctuation around them ("heat." gives "heat").
  const [term, setTerm] = useState(() => cleanTerm(trimmedSelection(editor.state.doc, from, to).words));
  const [subentry, setSub] = useState("");
  // Only punctuation or spaces selected: say so at once (an entry needs words).
  const [error, setError] = useState<string | null>(() => {
    if (from === to || !editor.state.doc.textBetween(from, to, " ").trim()) return t("refs.selectFirst");
    return term ? null : t("refs.termPunctOnly");
  });
  const mark = (all: boolean) => {
    if (from === to) { setError(t("refs.selectFirst")); return; }
    // An empty entry from a selection of only punctuation says why (not just "write one").
    const bad = !term.trim() && editor.state.doc.textBetween(from, to, " ").trim() ? t("refs.termPunctOnly") : entryProblem(term, subentry);
    if (bad) { setError(bad); return; }
    const n = markEntry(editor, term, subentry || null, all);
    announce(t("refs.marked", { count: n }));
    onClose();
  };
  return (
    <Dialog title={t("refs.markDialog")} onClose={onClose} onSubmit={() => mark(false)} submit={t("refs.markOne")} error={error}>
      <p className="fo-muted">{t("refs.markInfo")}<InfoTip title={t("refs.markDialog")} text={t("refs.markInfo")} anchor="index" /></p>
      <label className="fo-field"><span>{t("refs.main")}</span>
        <input autoFocus value={term} maxLength={200} onChange={(e) => { setTerm(e.target.value); setError(null); }} /></label>
      <label className="fo-field"><span>{t("refs.sub")}</span>
        <input value={subentry} maxLength={200} onChange={(e) => { setSub(e.target.value); setError(null); }} /></label>
      <div className="fo-refs-convert">
        <button type="button" className="fo-secondary" data-tip={t("refs.markAllTip")} onClick={() => mark(true)} disabled={from === to}>{t("refs.markAll")}</button>
      </div>
    </Dialog>
  );
}

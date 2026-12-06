// The dialogs of References › Footnotes and References › Index (ADR-0072): Insert endnote (its
// words), Footnote and Endnote (numbering, where endnotes go, converting), and Mark Index Entry.
// They act on the open paper through the editor (saved and recorded as any edit is) and its
// settings. Opened from the ribbon, the command palette or a shortcut; the window mounts the host.
// ADR-0076 adds the Index dialog (columns, letter headings), Mark Entry's "Cross-reference: See …"
// and Hyphenation Options (automatic, the paper's language, what the PDF can hyphenate).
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
import { cleanTerm, entryProblem, indexLook, insertIndex, markEntry, seeProblem, setIndexLook, trimmedSelection } from "./indexing.ts";
import { PAPER_LANGUAGES, hyphenationOf, languageName, languageOf, pdfHyphenates, withHyphenation, withLanguage } from "./hyphenation.ts";

export type RefsDialog = "endnote" | "notes" | "mark" | "index" | "hyph";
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
  if (which === "index") return <IndexDialog editor={paper.editor} onClose={close} />;
  if (which === "hyph") return <HyphenationDialog paper={paper} onClose={close} />;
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
  // Word's Options: the current page, or a cross-reference ("See …") instead of a page.
  const [crossRef, setCrossRef] = useState(false);
  const [see, setSee] = useState("");
  // Only punctuation or spaces selected: say so at once (an entry needs words).
  const [error, setError] = useState<string | null>(() => {
    if (from === to || !editor.state.doc.textBetween(from, to, " ").trim()) return t("refs.selectFirst");
    return term ? null : t("refs.termPunctOnly");
  });
  const mark = (all: boolean) => {
    if (from === to) { setError(t("refs.selectFirst")); return; }
    // An empty entry from a selection of only punctuation says why (not just "write one").
    const bad = !term.trim() && editor.state.doc.textBetween(from, to, " ").trim() ? t("refs.termPunctOnly") : entryProblem(term, subentry) ?? (crossRef ? seeProblem(see) : null);
    if (bad) { setError(bad); return; }
    const n = markEntry(editor, term, subentry || null, all, crossRef ? see : null);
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
      <fieldset><legend>{t("refs.options")}</legend>
        <label className="fo-check"><input type="radio" name="fo-xe-opt" checked={!crossRef} onChange={() => { setCrossRef(false); setError(null); }} /> {t("refs.currentPage")}</label>
        <label className="fo-check"><input type="radio" name="fo-xe-opt" checked={crossRef} onChange={() => { setCrossRef(true); setError(null); }} /> {t("refs.crossRef")}</label>
        <label className="fo-field fo-field-inline fo-refs-see"><span>{t("refs.seeWord")}</span>
          <input aria-label={t("refs.seeLabel")} value={see} maxLength={200} disabled={!crossRef} placeholder={t("refs.seePlaceholder")}
            onChange={(e) => { setSee(e.target.value); setError(null); }} /></label>
      </fieldset>
      <div className="fo-refs-convert">
        <button type="button" className="fo-secondary" data-tip={t("refs.markAllTip")} onClick={() => mark(true)} disabled={from === to}>{t("refs.markAll")}</button>
      </div>
    </Dialog>
  );
}

/** References › Insert Index (as Word's Index dialog): one or two columns, letter headings. With an
 *  index in the paper already, OK sets that index out as chosen (one undoable step). */
function IndexDialog({ editor, onClose }: { editor: Editor; onClose: () => void }) {
  const t = useT();
  const existing = indexLook(editor.state.doc);
  const [columns, setColumns] = useState<1 | 2>(existing?.columns ?? 1);
  const [letters, setLetters] = useState(existing?.letters ?? false);
  const ok = () => {
    if (existing) { setIndexLook(editor, { columns, letters }); announce(t("refs.indexChanged")); }
    else { insertIndex(editor, { columns, letters }); announce(t("refs.indexInserted")); }
    onClose();
  };
  return (
    <Dialog title={t("refs.indexDialog")} onClose={onClose} onSubmit={ok} submit={existing ? t("layout.apply") : t("refs.insert")}>
      <p className="fo-muted">{existing ? t("refs.indexHas") : t("refs.indexInfo")}<InfoTip title={t("refs.indexDialog")} text={t("refs.indexInfo")} anchor="index" /></p>
      <label className="fo-field fo-field-inline"><span>{t("refs.columns")}</span>
        <select aria-label={t("refs.columns")} value={columns} onChange={(e) => setColumns(e.target.value === "2" ? 2 : 1)}>
          <option value="1">1</option><option value="2">2</option>
        </select></label>
      <label className="fo-check"><input type="checkbox" checked={letters} onChange={(e) => setLetters(e.target.checked)} /> {t("refs.letters")}</label>
      <div className={`fo-refs-preview${columns === 2 ? " fo-refs-preview-2" : ""}`} aria-hidden="true">
        {letters ? <p className="fo-index-letter">A</p> : null}<p>{t("refs.preview.a1")}</p><p>{t("refs.preview.a2")}</p>
        {letters ? <p className="fo-index-letter">C</p> : null}<p>{t("refs.preview.c1")}</p><p>{t("refs.preview.c2")}</p>
      </div>
    </Dialog>
  );
}

/** Layout › Hyphenation › Hyphenation Options: automatic or not, and the paper's language (Word
 *  hyphenates in the text's language; Folio's PDF has patterns for English and Spanish). */
function HyphenationDialog({ paper, onClose }: { paper: PaperChrome; onClose: () => void }) {
  const t = useT();
  const [auto, setAuto] = useState(hyphenationOf(paper.settings) === "automatic");
  const [lang, setLang] = useState(languageOf(paper.settings));
  const [error, setError] = useState<string | null>(null);
  const label = languageName;
  const apply = async () => {
    try {
      await paper.onSettings(withLanguage(withHyphenation(paper.settings, auto ? "automatic" : "none"), lang));
      announce(t(auto ? "refs.hyph.done.automatic" : "refs.hyph.done.none"));
      onClose();
    } catch (e) { setError(e instanceof Error ? e.message : String((e as { summary?: string }).summary ?? e)); }
  };
  return (
    <Dialog title={t("refs.hyphOptions")} onClose={onClose} onSubmit={apply} error={error}>
      <label className="fo-check"><input type="checkbox" checked={auto} onChange={(e) => setAuto(e.target.checked)} /> {t("refs.hyphAuto")}</label>
      <label className="fo-field fo-field-inline"><span>{t("refs.language")}</span>
        <select aria-label={t("refs.language")} value={lang} onChange={(e) => setLang(e.target.value)}>
          {PAPER_LANGUAGES.map((l) => <option key={l} value={l}>{label(l)}</option>)}
        </select></label>
      <p className="fo-muted" role="status">{pdfHyphenates(lang) ? t("refs.hyph.pdfYes", { language: label(lang) }) : t("refs.hyph.pdfNo", { language: label(lang) })}
        <InfoTip title={t("refs.hyphOptions")} text={t("refs.hyphInfo")} anchor="hyphenation" /></p>
    </Dialog>
  );
}

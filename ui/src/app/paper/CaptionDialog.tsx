// References › Insert caption (ADR-0074), as Word's Caption dialog: the label (Figure, Table,
// Equation, Listing), the caption's words and where it goes. The number is never typed: it is
// the object's place in the paper (ADR-0042), so captions renumber themselves when a figure or
// table is moved, added or removed. The caption belongs to the picture, table, equation or code
// block at or next to the cursor. Numbering… (wave 17) is Word's Caption Numbering: include the
// chapter (from Heading 1) with "-" or "." between, per label.
import { useMemo, useState } from "react";
import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import type { ChapterSeparator } from "../../contracts/ChapterSeparator";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import { useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { SEPARATORS, captionSetup, withCaptionNumbering, type NumberedKind } from "./captionNumbers.ts";
import { CAPTION_LABELS, captionHere, captionLabelAt, captionOf, captionTargets, setCaption, type CaptionLabel } from "./insertObjects.ts";

export function CaptionDialog({ editor, style, settings, onSettings, onClose }: {
  editor: Editor; style: string; settings?: DocumentSettings | undefined;
  onSettings?: ((next: DocumentSettings) => Promise<void>) | undefined; onClose: () => void;
}) {
  const t = useT();
  const [targets, here] = useMemo(() => {
    const sel = editor.state.selection;
    const node = sel instanceof NodeSelection ? sel.node : null;
    return [captionTargets(editor.state.doc, { from: sel.from, to: sel.to, node }), captionHere(editor.state.doc, { from: sel.from, node })] as const;
  }, [editor]);
  const first = here ?? CAPTION_LABELS.find((l) => targets[l] != null) ?? "figure";
  const [label, setLabel] = useState<CaptionLabel>(first);
  const [numbering, setNumbering] = useState(false);
  const setup = captionSetup(settings);
  const pos = targets[label];
  const now = pos != null ? captionOf(editor.state.doc, pos) : null;
  const [title, setTitle] = useState(now?.title ?? "");
  const [position, setPosition] = useState<"style" | "above" | "below">(now?.position ?? "style");
  const choose = (l: CaptionLabel) => {
    setLabel(l);
    const p = targets[l];
    const c = p != null ? captionOf(editor.state.doc, p) : null;
    setTitle(c?.title ?? "");
    setPosition(c?.position ?? "style");
  };
  const number = pos != null ? captionLabelAt(editor.state.doc, pos, style, setup) : null;
  const equation = label === "equation";
  const listing = label === "listing";
  const needsTitle = (label === "table" || listing) && !title.trim();
  const missing = pos == null ? t(`insert.caption.none.${label}`) : null;
  const numberedKind: NumberedKind | null = label === "equation" ? null : label;
  const chaptered = numberedKind ? setup[numberedKind] : undefined;
  const apply = () => {
    if (pos == null || needsTitle) return;
    if (setCaption(editor, pos, title, position === "style" || listing ? null : position)) onClose();
  };
  const styleSays = label === "figure" && style === "apa7" ? t("insert.caption.styleAbove") : label === "table" ? t("insert.caption.styleAbove") : t("insert.caption.styleBelow");
  const wordsLabel = label === "figure" ? "insert.caption.figureWords" : listing ? "insert.caption.listingWords" : "insert.caption.tableWords";
  if (numbering && numberedKind && onSettings && settings) {
    return <NumberingDialog kind={numberedKind} label={t(`insert.caption.labels.${label}`)} settings={settings} onSettings={onSettings}
      editor={editor} style={style} onClose={() => setNumbering(false)} />;
  }
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}>
      <div role="dialog" aria-modal="true" aria-labelledby="fo-caption-h">
        <form className="fo-dialog fo-caption-dialog" onSubmit={(e) => { e.preventDefault(); apply(); }}>
          <h2 id="fo-caption-h">{t("insert.caption.title")} <InfoTip title={t("insert.caption.title")} text={t("insert.caption.info")} anchor="insert-caption" /></h2>
          <label className="fo-field"><span>{t("insert.caption.label")}</span>
            <select value={label} onChange={(e) => choose(e.target.value as CaptionLabel)} autoFocus>
              {CAPTION_LABELS.map((l) => <option key={l} value={l}>{t(`insert.caption.labels.${l}`)}</option>)}
            </select>
          </label>
          {missing ? <p className="fo-muted" role="status">{missing}</p> : (
            <>
              <div className="fo-caption-preview" aria-live="polite">
                <span className="fo-label">{t("insert.caption.preview")}</span>
                <span className="fo-caption-sample"><strong>{number}</strong>{equation ? null : <> <em>{title.trim() || t("insert.caption.noWords")}</em></>}</span>
              </div>
              {equation ? <p className="fo-muted">{t("insert.caption.equationNote")}</p> : (
                <>
                  <label className="fo-field"><span>{t(wordsLabel)}</span>
                    <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} placeholder={t("insert.caption.wordsHint")} /></label>
                  {needsTitle && !listing ? <p className="fo-muted">{t("insert.caption.tableNeedsWords")}</p> : null}
                  {listing ? <p className="fo-muted">{t("insert.caption.listingNote")}</p> : (
                    <fieldset className="fo-field fo-caption-position">
                      <legend>{t("insert.caption.position")}</legend>
                      <label><input type="radio" name="fo-cap-pos" checked={position === "style"} onChange={() => setPosition("style")} /> {t("insert.caption.posStyle", { where: styleSays })}</label>
                      <label><input type="radio" name="fo-cap-pos" checked={position === "above"} onChange={() => setPosition("above")} /> {t("insert.caption.posAbove")}</label>
                      <label><input type="radio" name="fo-cap-pos" checked={position === "below"} onChange={() => setPosition("below")} /> {t("insert.caption.posBelow")}</label>
                    </fieldset>
                  )}
                </>
              )}
              <p className="fo-muted">{chaptered && number ? t("insert.caption.numberedChapter", { example: number }) : t("insert.caption.numbering")}</p>
            </>
          )}
          <div className="fo-dialog-actions">
            {numberedKind && onSettings && settings
              ? <button type="button" className="fo-secondary fo-caption-numbering" onClick={() => setNumbering(true)}>{t("insert.caption.numberingBtn")}</button> : null}
            <button type="button" className="fo-secondary" onClick={onClose}>{t("insert.caption.cancel")}</button>
            <button type="submit" className="fo-primary" disabled={pos == null || needsTitle}>{t("insert.caption.insert")}</button>
          </div>
        </form>
      </div>
    </div>
  );
}

/** Word's Caption Numbering for one label: format 1, 2, 3; include the chapter number (from
 *  Heading 1) with a hyphen or a period between. Saved in the paper's settings. */
export function NumberingDialog({ kind, label, settings, onSettings, editor, style, onClose }: {
  kind: NumberedKind; label: string; settings: DocumentSettings; onSettings: (next: DocumentSettings) => Promise<void>;
  editor: Editor; style: string; onClose: () => void;
}) {
  const t = useT();
  const current = captionSetup(settings)[kind] ?? null;
  const [chapter, setChapter] = useState(current != null);
  const [sep, setSep] = useState<ChapterSeparator>(current ?? "hyphen");
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const hasHeading = useMemo(() => {
    let found = false;
    editor.state.doc.descendants((n) => { if (found) return false; if (n.type.name === "heading" && n.attrs.level === 1) found = true; return !found; });
    return found;
  }, [editor]);
  const word = label;
  const example = `${word} ${chapter ? `2${sep === "hyphen" ? "-" : "."}1` : "1"}`;
  const save = async () => {
    setBusy(true);
    try {
      await onSettings(withCaptionNumbering(settings, kind, chapter ? sep : null));
      onClose();
    } catch { setProblem(t("insert.numbering.failed")); } finally { setBusy(false); }
  };
  void style;
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}>
      <div role="dialog" aria-modal="true" aria-labelledby="fo-numbering-h">
        <form className="fo-dialog fo-caption-dialog fo-numbering-dialog" onSubmit={(e) => { e.preventDefault(); void save(); }}>
          <h2 id="fo-numbering-h">{t("insert.numbering.title")} <InfoTip title={t("insert.numbering.title")} text={t("insert.numbering.info")} anchor="caption-numbering" /></h2>
          <p className="fo-muted">{t("insert.numbering.for", { label })}</p>
          {/* Folio numbers 1, 2, 3 only (IEEE tables keep their Roman numerals): shown, not a choice. */}
          <p className="fo-numbering-fact"><span className="fo-label">{t("insert.numbering.format")}</span> {t("insert.numbering.formatValue")}</p>
          <label className="fo-check"><input type="checkbox" checked={chapter} onChange={(e) => setChapter(e.target.checked)} autoFocus /> {t("insert.numbering.chapter")}</label>
          {chapter ? <p className="fo-numbering-fact"><span className="fo-label">{t("insert.numbering.startsWith")}</span> {t("insert.numbering.heading1")}</p> : null}
          <fieldset className="fo-field fo-caption-position" disabled={!chapter}>
            <legend>{t("insert.numbering.separator")}</legend>
            {SEPARATORS.map((s) => (
              <label key={s}><input type="radio" name="fo-num-sep" checked={sep === s} onChange={() => setSep(s)} /> {t(`insert.numbering.sep.${s}`)}</label>
            ))}
          </fieldset>
          <div className="fo-caption-preview" id="fo-numbering-ex" aria-live="polite">
            <span className="fo-caption-sample">{t("insert.numbering.example", { label: example })}</span>
          </div>
          {chapter && !hasHeading ? <p className="fo-muted" role="status">{t("insert.numbering.noHeading")}</p> : null}
          {problem ? <p className="fo-field-need" role="alert">{problem}</p> : null}
          <div className="fo-dialog-actions">
            <button type="button" className="fo-secondary" onClick={onClose}>{t("insert.numbering.cancel")}</button>
            <button type="submit" className="fo-primary" disabled={busy}>{t("insert.numbering.ok")}</button>
          </div>
        </form>
      </div>
    </div>
  );
}

// References › Insert caption (ADR-0074), as Word's Caption dialog: the label (Figure, Table,
// Equation), the caption's words and where it goes. The number is never typed: it is the
// object's place in the paper (ADR-0042), so captions renumber themselves when a figure or
// table is moved, added or removed. The caption belongs to the picture, table or equation at or
// next to the cursor.
import { useMemo, useState } from "react";
import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import { useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { CAPTION_LABELS, captionHere, captionLabelAt, captionOf, captionTargets, setCaption, type CaptionLabel } from "./insertObjects.ts";

export function CaptionDialog({ editor, style, onClose }: { editor: Editor; style: string; onClose: () => void }) {
  const t = useT();
  const [targets, here] = useMemo(() => {
    const sel = editor.state.selection;
    const node = sel instanceof NodeSelection ? sel.node : null;
    return [captionTargets(editor.state.doc, { from: sel.from, to: sel.to, node }), captionHere(editor.state.doc, { from: sel.from, node })] as const;
  }, [editor]);
  const first = here ?? CAPTION_LABELS.find((l) => targets[l] != null) ?? "figure";
  const [label, setLabel] = useState<CaptionLabel>(first);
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
  const number = pos != null ? captionLabelAt(editor.state.doc, pos, style) : null;
  const equation = label === "equation";
  const needsTitle = label === "table" && !title.trim();
  const missing = pos == null ? t(`insert.caption.none.${label}`) : null;
  const apply = () => {
    if (pos == null || needsTitle) return;
    if (setCaption(editor, pos, title, position === "style" ? null : position)) onClose();
  };
  const styleSays = label === "figure" && style === "apa7" ? t("insert.caption.styleAbove") : label === "table" ? t("insert.caption.styleAbove") : t("insert.caption.styleBelow");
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
                  <label className="fo-field"><span>{t(label === "figure" ? "insert.caption.figureWords" : "insert.caption.tableWords")}</span>
                    <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} placeholder={t("insert.caption.wordsHint")} /></label>
                  {needsTitle ? <p className="fo-muted">{t("insert.caption.tableNeedsWords")}</p> : null}
                  <fieldset className="fo-field fo-caption-position">
                    <legend>{t("insert.caption.position")}</legend>
                    <label><input type="radio" name="fo-cap-pos" checked={position === "style"} onChange={() => setPosition("style")} /> {t("insert.caption.posStyle", { where: styleSays })}</label>
                    <label><input type="radio" name="fo-cap-pos" checked={position === "above"} onChange={() => setPosition("above")} /> {t("insert.caption.posAbove")}</label>
                    <label><input type="radio" name="fo-cap-pos" checked={position === "below"} onChange={() => setPosition("below")} /> {t("insert.caption.posBelow")}</label>
                  </fieldset>
                </>
              )}
              <p className="fo-muted">{t("insert.caption.numbering")}</p>
            </>
          )}
          <div className="fo-dialog-actions">
            <button type="button" className="fo-secondary" onClick={onClose}>{t("insert.caption.cancel")}</button>
            <button type="submit" className="fo-primary" disabled={pos == null || needsTitle}>{t("insert.caption.insert")}</button>
          </div>
        </form>
      </div>
    </div>
  );
}

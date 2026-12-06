// Picture Format › Crop › Crop margins… and the Width field (wave 17). The crop is kept as the
// picture's attributes (per cent cut from each side of the original); the picture file in the
// project is never changed, so the crop can be changed or removed at any time, and Word users
// can undo it too (the DOCX keeps the whole picture with Word's own crop).
import { useEffect, useRef, useState } from "react";
import type { Editor } from "@tiptap/core";
import { useT } from "../../i18n/index.ts";
import { FigureModal, backToPaper } from "./FigureDialogs.tsx";
import { NO_CROP, SIDES, cropOf, cropOk, cropPicture, currentWidth, paintTransform, resizePicture, type Crop, type Side } from "./pictureTransform.ts";

export function CropDialog({ editor, pos, onClose }: { editor: Editor; pos: number; onClose: () => void }) {
  const t = useT();
  const node = editor.state.doc.nodeAt(pos);
  const attrs = (node?.attrs ?? {}) as Record<string, unknown>;
  const [crop, setCrop] = useState<Crop>(() => cropOf(attrs));
  const ok = cropOk(crop);
  const box = useRef<HTMLSpanElement>(null);
  const clip = useRef<HTMLSpanElement>(null);
  const img = useRef<HTMLImageElement>(null);
  // The picture as the paper has it (already loaded there), previewed with this crop.
  const src = (editor.view.nodeDOM(pos) as HTMLElement | null)?.querySelector<HTMLImageElement>(".fo-figure-img")?.src ?? "";
  const [natural, setNatural] = useState<[number, number] | null>(null);
  useEffect(() => {
    if (!box.current || !clip.current || !img.current) return;
    const preview = { ...attrs, cropTop: crop.top, cropRight: crop.right, cropBottom: crop.bottom, cropLeft: crop.left };
    paintTransform(box.current, clip.current, img.current, ok ? preview : attrs, natural, true);
    if (box.current.style.width) box.current.style.width = `min(100%, 320px)`;
    // attrs is read once for the picture this dialog opened on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [crop, natural, ok]);
  const close = () => { onClose(); backToPaper(editor, pos); };
  const apply = () => { if (ok && cropPicture(editor, pos, crop)) close(); };
  const set = (s: Side, v: string) => {
    const n = Number(v);
    setCrop((c) => ({ ...c, [s]: Number.isFinite(n) ? Math.min(90, Math.max(0, n)) : 0 }));
  };
  return (
    <FigureModal id="fo-crop-h" title={t("insert.crop.title")} info={t("insert.crop.info")} anchor="picture-resize-crop" onClose={close} onSubmit={apply}
      actions={<>
        <button type="button" className="fo-secondary fo-caption-numbering" onClick={() => setCrop(NO_CROP)}>{t("insert.crop.none")}</button>
        <button type="button" className="fo-secondary" onClick={close}>{t("insert.crop.cancel")}</button>
        <button type="submit" className="fo-primary" disabled={!ok}>{t("insert.crop.ok")}</button>
      </>}>
      <div className="fo-crop-grid">
        {SIDES.map((s, i) => (
          <div key={s} className="fo-field"><label htmlFor={`fo-crop-${s}`}>{t(`insert.crop.${s}`)}</label>
            <span className="fo-pic-size">
              <input id={`fo-crop-${s}`} type="number" min={0} max={90} step="any" value={crop[s]} autoFocus={i === 0} aria-describedby="fo-crop-unit"
                onChange={(e) => set(s, e.target.value)} /> <span aria-hidden="true">{t("insert.size.pct")}</span>
            </span>
          </div>
        ))}
      </div>
      <p className="fo-muted" id="fo-crop-unit">{t("insert.crop.unit")}</p>
      {!ok ? <p className="fo-field-need" role="alert">{t("insert.crop.tooMuch")}</p> : null}
      {src ? (
        <figure className="fo-crop-preview" aria-label={t("insert.crop.preview")}>
          <span className="fo-figure-frame" ref={box}>
            <span className="fo-figure-clip" ref={clip}>
              <img ref={img} className="fo-figure-img" src={src} alt="" onLoad={(e) => setNatural([e.currentTarget.naturalWidth, e.currentTarget.naturalHeight])} />
            </span>
          </span>
        </figure>
      ) : null}
    </FigureModal>
  );
}

/** Picture Format › Size: the picture's width in per cent of the column. Arrow keys change it by
 *  1 (Shift: 10) at once; typing applies on Enter or when leaving the field. */
export function PictureWidthField({ editor, pos }: { editor: Editor; pos: number }) {
  const t = useT();
  const node = editor.state.doc.nodeAt(pos);
  const now = node ? Math.round(currentWidth(editor, pos, node)) : 100;
  const [text, setText] = useState(String(now));
  useEffect(() => { setText(String(now)); }, [now, pos]);
  const apply = (v: number) => {
    if (!Number.isFinite(v)) { setText(String(now)); return; }
    const w = Math.min(100, Math.max(10, Math.round(v)));
    setText(String(w));
    resizePicture(editor, pos, w);
  };
  return (
    <span className="fo-pic-size">
      <label htmlFor="fo-pic-width">{t("insert.size.field")}</label>
      <input id="fo-pic-width" type="number" min={10} max={100} step={1} value={text} title={t("insert.size.fieldLong")} aria-label={t("insert.size.fieldLong")}
        onChange={(e) => setText(e.target.value)}
        onBlur={() => { if (Number(text) !== now) apply(Number(text)); }}
        onKeyDown={(e) => {
          if (e.key === "ArrowUp" || e.key === "ArrowDown") {
            e.preventDefault();
            e.stopPropagation();
            apply((Number(text) || now) + (e.key === "ArrowUp" ? 1 : -1) * (e.shiftKey ? 10 : 1));
          } else if (e.key === "Enter") { e.preventDefault(); apply(Number(text)); }
        }} />
      <span aria-hidden="true">{t("insert.size.pct")}</span>
    </span>
  );
}

// Home › Font's dialog launcher (ADR-0062): every text format the paper supports, in one place,
// with a preview: typeface, size, colour, bold, italic, underline, strikethrough, small capitals,
// and raised or lowered text. Applied to the selection through the editor (saved and recorded as
// any typing is). Formats the paper and its exports do not support are not offered.
import { useMemo, useState } from "react";
import type { Editor } from "@tiptap/react";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import { FONTS, resolveStyles } from "../paper/layout.ts";
import { Dialog } from "../paper/LayoutBar.tsx";
import { RS } from "./ribbonStrings.ts";

const F = RS.font;

export function FontDialog({ editor, settings, onClose }: { editor: Editor; settings: DocumentSettings; onClose: () => void }) {
  const ts = editor.getAttributes("textStyle") as { fontFamily?: string | null; fontSize?: number | null; color?: string | null };
  const styles = useMemo(() => resolveStyles(settings), [settings]);
  const [font, setFont] = useState(ts.fontFamily ?? "");
  const [size, setSize] = useState(ts.fontSize ? String(ts.fontSize) : "");
  const [color, setColor] = useState<string | null>(ts.color ?? null);
  const [marks, setMarks] = useState({
    bold: editor.isActive("bold"), italic: editor.isActive("italic"), underline: editor.isActive("underline"),
    strike: editor.isActive("strike"), smallCaps: editor.isActive("smallCaps"),
  });
  const [position, setPosition] = useState<"normal" | "superscript" | "subscript">(editor.isActive("superscript") ? "superscript" : editor.isActive("subscript") ? "subscript" : "normal");
  const sizeNum = Number(size);
  const sizeOk = !size || (sizeNum >= 1 && sizeNum <= 400);
  const apply = () => {
    if (!sizeOk) return;
    const c = editor.chain().focus();
    const attrs = { fontFamily: font || null, fontSize: size ? Math.round(sizeNum * 2) / 2 : null, color };
    if (attrs.fontFamily === null && attrs.fontSize === null && attrs.color === null) c.unsetMark("textStyle"); else c.setMark("textStyle", attrs);
    for (const [m, on] of Object.entries(marks)) { if (on) c.setMark(m); else c.unsetMark(m); }
    c.unsetMark("superscript").unsetMark("subscript");
    if (position !== "normal") c.setMark(position);
    c.run();
    onClose();
  };
  const css = FONTS.find((f) => f.id === (font || styles.normal.font))?.css;
  const preview = (el: HTMLSpanElement | null) => {
    if (!el) return;
    el.style.fontFamily = css ?? "";
    el.style.fontSize = `${size && sizeOk ? sizeNum : styles.normal.size}pt`;
    el.style.color = color ?? "";
    el.style.fontWeight = marks.bold ? "700" : "400";
    el.style.fontStyle = marks.italic ? "italic" : "normal";
    el.style.textDecoration = [marks.underline ? "underline" : "", marks.strike ? "line-through" : ""].filter(Boolean).join(" ") || "none";
    el.style.fontVariant = marks.smallCaps ? "small-caps" : "normal";
    el.style.verticalAlign = position === "superscript" ? "super" : position === "subscript" ? "sub" : "baseline";
  };
  const box = (k: keyof typeof marks, label: string) => (
    <label className="fo-check"><input type="checkbox" checked={marks[k]} onChange={(e) => setMarks({ ...marks, [k]: e.target.checked })} />{label}</label>
  );
  return (
    <Dialog title={F.title} onClose={onClose} onSubmit={apply} error={sizeOk ? null : F.sizeRange}>
      <div className="fo-font-grid">
        <label className="fo-field"><span>{F.typeface}</span>
          <select value={font} onChange={(e) => setFont(e.target.value)} autoFocus>
            <option value="">{FONTS.find((f) => f.id === styles.normal.font)?.name ?? ""} {F.asStyle}</option>
            {FONTS.map((f) => <option key={f.id} value={f.id}>{f.name}</option>)}
          </select></label>
        <label className="fo-field"><span>{F.size}</span>
          <input inputMode="decimal" value={size} placeholder={String(styles.normal.size)} onChange={(e) => setSize(e.target.value)} /></label>
        <label className="fo-field"><span>{F.colour}</span>
          <span className="fo-font-colour">
            <input type="color" aria-label={F.colour} value={color ?? "#000000"} onChange={(e) => setColor(e.target.value)} />
            <button type="button" className="fo-link" onClick={() => setColor(null)}>{F.asStyle}</button>
          </span></label>
      </div>
      <fieldset><legend>{F.effects}</legend>
        <div className="fo-font-checks">
          {box("bold", "Bold")}{box("italic", "Italic")}{box("underline", "Underline")}{box("strike", "Strikethrough")}{box("smallCaps", "Small capitals")}
        </div>
      </fieldset>
      <fieldset><legend>{F.position}</legend>
        <div className="fo-font-checks">
          {(["normal", "superscript", "subscript"] as const).map((v) => (
            <label key={v} className="fo-check"><input type="radio" name="fo-font-pos" checked={position === v} onChange={() => setPosition(v)} />{F.positions[v]}</label>
          ))}
        </div>
      </fieldset>
      <div className="fo-font-preview" aria-label={F.preview} role="img"><span ref={preview}>{F.sample}</span></div>
    </Dialog>
  );
}

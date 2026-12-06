// Picture Format › Alt text and Credit (wave 16): small dialogs, like the Caption dialog, for the
// selected picture. The figure on the page shows only what prints; its words are edited here.
// - Alt text: what the picture shows for readers who cannot see it (required to save).
// - Credit: the source the figure credits and the page as printed; the credit itself is written
//   by the citation engine in the paper's style (previewed here), never typed or invented.
import type { CaptionSetup } from "../../contracts/CaptionSetup";
import { captionNumbers } from "./captionNumbers.ts";
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Editor } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import type { SourceView } from "../../contracts/SourceView";
import type { DocumentsApi } from "../../data/documents.ts";
import type { FigureCaption } from "../../data/review.ts";
import { t as tt, useT } from "../../i18n/index.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { figureNumberAt } from "./review.ts";

/** The modal frame shared by the figure dialogs: centred, Esc closes, focus goes back to the
 *  paper when it closes. */
export function FigureModal({ title, info, anchor, onClose, onSubmit, children, actions, wide, id }: {
  title: string; info: string; anchor: string; onClose: () => void; onSubmit: () => void;
  children: ReactNode; actions: ReactNode; wide?: boolean; id: string;
}) {
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onClose(); } }}
      onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div role="dialog" aria-modal="true" aria-labelledby={id}>
        <form className={`fo-dialog fo-figure-dialog${wide ? " fo-figure-dialog-wide" : ""}`} onSubmit={(e) => { e.preventDefault(); onSubmit(); }}>
          <h2><span id={id}>{title}</span> <InfoTip title={title} text={info} anchor={anchor} /></h2>
          {children}
          <div className="fo-dialog-actions">{actions}</div>
        </form>
      </div>
    </div>
  );
}

/** Close a figure dialog: the picture stays selected and the paper has the keyboard again. */
export function backToPaper(editor: Editor, pos: number | null): void {
  if (pos != null && editor.state.doc.nodeAt(pos)?.type.name === "image") {
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, pos)));
  }
  editor.view.focus();
}

/** Set attributes of the picture at `pos` (a formatting change), keeping it selected. */
function setPictureAttrs(editor: Editor, pos: number, attrs: Record<string, unknown>): boolean {
  const node = editor.state.doc.nodeAt(pos);
  if (!node || node.type.name !== "image") return false;
  const tr = editor.state.tr.setNodeMarkup(pos, undefined, { ...node.attrs, ...attrs });
  tr.setSelection(NodeSelection.create(tr.doc, pos));
  editor.view.dispatch(tr);
  return true;
}

export function AltTextDialog({ editor, pos, onClose }: { editor: Editor; pos: number; onClose: () => void }) {
  const t = useT();
  const node = editor.state.doc.nodeAt(pos);
  const [alt, setAlt] = useState(String(node?.attrs.alt ?? ""));
  const close = () => { onClose(); backToPaper(editor, pos); };
  const empty = !alt.trim();
  const save = () => {
    if (empty) return;
    setPictureAttrs(editor, pos, { alt: alt.trim().slice(0, 4000) });
    close();
  };
  return (
    <FigureModal id="fo-alt-h" title={t("insert.alt.title")} info={t("insert.alt.info")} anchor="picture-figure" onClose={close} onSubmit={save}
      actions={<>
        <button type="button" className="fo-secondary" onClick={close}>{t("insert.dialog.cancel")}</button>
        <button type="submit" className="fo-primary" disabled={empty}>{t("insert.alt.save")}</button>
      </>}>
      <label className="fo-field"><span>{t("insert.alt.label")}</span>
        <textarea value={alt} maxLength={4000} rows={4} onChange={(e) => setAlt(e.target.value)} autoFocus
          aria-invalid={empty} aria-describedby={empty ? "fo-alt-need" : undefined} /></label>
      {empty ? <p id="fo-alt-need" className="fo-field-need" role="status">{t("insert.alt.required")}</p> : null}
    </FigureModal>
  );
}

/** A source as the credit list names it: its title and first author when recorded. */
export function sourceLabel(s: SourceView): string {
  const who = s.fields.authors[0]?.family ?? "";
  const title = s.fields.title?.trim() || tt("insert.picture.untitledSource");
  return who ? `${title} (${who})` : title;
}

export function CreditDialog({ editor, pos, api, style, onClose }: {
  editor: Editor; pos: number; api: Pick<DocumentsApi, "figureCaption" | "sources">; style: string; onClose: () => void;
}) {
  const t = useT();
  const node = editor.state.doc.nodeAt(pos);
  const attrs = (node?.attrs ?? {}) as Record<string, unknown>;
  const [sources, setSources] = useState<SourceView[]>([]);
  const [source, setSource] = useState<string>(String(attrs.sourceId ?? ""));
  const [page, setPage] = useState<string>(String(attrs.figurePage ?? ""));
  const [preview, setPreview] = useState<FigureCaption | null>(null);
  const number = useRef(figureNumberAt(editor.state.doc, pos)).current;
  // With chapters where the paper numbers figures so (wave 17), as the page shows it.
  const chapter = useRef((() => {
    const setup = (editor.storage as unknown as { crossRef?: { captions?: CaptionSetup } }).crossRef?.captions ?? {};
    const c = captionNumbers(editor.state.doc, setup).get(pos);
    return c && c.chapter != null && c.separator ? { chapter: c.chapter, separator: c.separator, n: c.n } : null;
  })()).current;
  const figure = !!attrs.figure;
  useEffect(() => {
    let live = true;
    api.sources?.().then((l) => { if (live) setSources(l); }, () => {});
    return () => { live = false; };
  }, [api]);
  useEffect(() => {
    if (!figure) return;
    let live = true;
    api.figureCaption(style, chapter?.n ?? number, { ...attrs, sourceId: source || null, figurePage: page.trim() || null }, chapter)
      .then((c) => { if (live) setPreview(c); }, () => { if (live) setPreview(null); });
    return () => { live = false; };
    // attrs is read once for the picture this dialog opened on.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [api, style, number, chapter, source, page, figure]);
  const close = () => { onClose(); backToPaper(editor, pos); };
  const save = () => {
    setPictureAttrs(editor, pos, { sourceId: source || null, figurePage: page.trim().slice(0, 40) || null });
    close();
  };
  return (
    <FigureModal id="fo-credit-h" title={t("insert.credit.title")} info={t("insert.credit.info")} anchor="picture-figure" onClose={close} onSubmit={save}
      actions={<>
        <button type="button" className="fo-secondary" onClick={close}>{t("insert.dialog.cancel")}</button>
        <button type="submit" className="fo-primary">{t("insert.credit.save")}</button>
      </>}>
      {figure ? null : <p className="fo-muted" role="status">{t("insert.credit.notFigure")}</p>}
      <label className="fo-field"><span>{t("insert.picture.creditSource")}</span>
        <select value={source} onChange={(e) => setSource(e.target.value)} autoFocus>
          <option value="">{t("insert.picture.noSourceYet")}</option>
          {sources.map((x) => <option key={x.id} value={x.id}>{sourceLabel(x)}</option>)}
          {source && !sources.some((x) => x.id === source) ? <option value={source}>{t("insert.picture.untitledSource")}</option> : null}
        </select>
      </label>
      <label className="fo-field"><span>{t("paper.pageInTheSourceAs")}</span>
        <input value={page} maxLength={40} onChange={(e) => setPage(e.target.value)} /></label>
      {figure && preview ? (
        <div className="fo-caption-preview" aria-live="polite">
          <span className="fo-label">{t("insert.credit.preview")}</span>
          {preview.credit ? <span className="fo-caption-sample">{style === "ieee" ? t("paper.reproducedFromN", { credit: preview.credit }) : preview.credit}</span> : null}
          {preview.note ? <span className="fo-muted">{preview.note}</span> : null}
          {preview.missing.length ? <span className="fo-muted">{t("paper.theSourceHasNoThe", { previewMissingJoin: preview.missing.join(", ") })}</span> : null}
        </div>
      ) : null}
    </FigureModal>
  );
}

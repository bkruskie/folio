// Place a Glass Screen figure (or a whole picture source) in the paper: one image node carrying
// the student's title, the printed page and the source it credits. Its label is numbered by its
// place and its credit written by the citation engine in the paper's style whenever the paper
// is shown or exported, so figures renumber when moved and credits follow a change of style.
// The alt text is the student's own description; a model's reading is shown only as a
// suggestion, and goes into the alt text only if the student copies it.
import { useEffect, useMemo, useState } from "react";
import type { Editor } from "@tiptap/core";
import type { AssetSummary } from "../../contracts/AssetSummary";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import type { DocumentStyle } from "../../contracts/DocumentStyle";
import type { EvidenceView } from "../../contracts/EvidenceView";
import type { FigureView } from "../../contracts/FigureView";
import type { ModelReading } from "../../contracts/ModelReading";
import type { DocumentsApi } from "../../data/documents.ts";
import type { FigureCaption, Placement } from "../../data/review.ts";
import type { SourceView } from "../../contracts/SourceView";
import { failureText } from "../../data/transport.ts";
import { ORIGIN_META, UNREPORTED_META, noteOrigin } from "./extensions.ts";
import { figureNumberAt, figurePlace } from "./review.ts";
import { useT } from "../../i18n/index.ts";
import { FigureModal, sourceLabel } from "./FigureDialogs.tsx";

type Choice = { kind: "figure"; f: FigureView; label: string } | { kind: "picture"; a: AssetSummary };

/** Insert placed nodes after the block holding the cursor. A figure's words come from the
 *  student's saved evidence; a picture file's origin is not named (left unreported). */
export function insertPlacement(editor: Editor, p: Placement, alt: string, more: { imported?: boolean; sourceId?: string | null } = {}): void {
  const credit = (a: Record<string, unknown>) => {
    if (more.sourceId === undefined) return a;
    const { sourceId: _old, ...rest } = a;
    return more.sourceId ? { ...rest, sourceId: more.sourceId } : rest;
  };
  const nodes = p.nodes.map((n) => (n.type === "image" ? { ...n, attrs: credit({ ...(n.attrs as Record<string, unknown>), alt }) } : n));
  const at = figurePlace(editor.state.doc, editor.state.selection.to);
  const origin: ChangeOrigin | null = p.evidence_id ? { type: "pasted_internal", from: "evidence", ref_id: p.evidence_id } : null;
  editor.chain().command(({ tr }) => {
    if (origin) tr.setMeta(ORIGIN_META, origin);
    else tr.setMeta(UNREPORTED_META, true);
    return true;
  }).insertContentAt(at, nodes).run();
  // A picture brought in from the computer is recorded as imported (ADR-0074): the core checks
  // the passage is that picture and records `document.picture_inserted` with origin "imported".
  if (more.imported) {
    for (const n of nodes) {
      const seg = (n.attrs as { segmentId?: string } | undefined)?.segmentId;
      if (n.type === "image" && seg) noteOrigin(editor, seg, { type: "imported", asset_id: p.asset_id });
    }
  }
}

export function FigurePicker({ api, editor, evidence, style, onDone, onProblem, preset }: {
  api: DocumentsApi; editor: Editor; evidence: EvidenceView[]; style: DocumentStyle;
  onDone: () => void; onProblem: (e: unknown) => void;
  /** A picture just imported from the computer (Insert › Picture › From a file, ADR-0074). */
  preset?: AssetSummary | undefined;
}) {
  const t = useT();
  const [figures, setFigures] = useState<FigureView[] | null>(null);
  const [pictures, setPictures] = useState<AssetSummary[]>([]);
  const [choice, setChoice] = useState<Choice | null>(preset ? { kind: "picture", a: preset } : null);
  // Who to credit for a picture file: its source (as the library links it) unless the student
  // chooses another source here, or none. `undefined`: as the library links it.
  const [sources, setSources] = useState<SourceView[]>([]);
  const [credit, setCredit] = useState<string | null | undefined>(undefined);
  const [creditPreview, setCreditPreview] = useState<FigureCaption | null>(null);
  useEffect(() => {
    let live = true;
    api.sources?.().then((l) => { if (live) setSources(l); }, () => {});
    return () => { live = false; };
  }, [api]);
  const [title, setTitle] = useState("");
  const [page, setPage] = useState("");
  const [alt, setAlt] = useState("");
  const [readings, setReadings] = useState<ModelReading[]>([]);
  const [preview, setPreview] = useState<Placement | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    Promise.all([api.figures(), api.pictures()]).then(([f, p]) => { if (live) { setFigures(f); setPictures(p); } },
      (e) => { if (live) { setFigures([]); setError(failureText(e)); } });
    return () => { live = false; };
  }, [api]);

  const number = useMemo(() => figureNumberAt(editor.state.doc, figurePlace(editor.state.doc, editor.state.selection.to)), [editor, choice]);
  const request = useMemo(() => choice ? {
    evidence_id: choice.kind === "figure" ? choice.f.evidence_id : null,
    asset_id: choice.kind === "picture" ? choice.a.id : null,
    style, number, title, page: page.trim() || null,
  } : null, [choice, style, number, title, page]);

  useEffect(() => {
    if (!request) { setPreview(null); return; }
    let live = true;
    api.placement(request).then((p) => { if (live) { setPreview(p); setError(null); } }, (e) => { if (live) { setPreview(null); setError(failureText(e)); } });
    return () => { live = false; };
  }, [api, request]);

  const choose = (c: Choice) => {
    setChoice(c);
    setCredit(undefined);
    setTitle("");
    setPage("");
    setReadings([]);
    // The alt text starts from the student's own description, never from a model.
    setAlt(c.kind === "figure" ? c.f.your_description ?? "" : "");
    if (c.kind === "figure") api.readings(c.f.evidence_id).then(setReadings, () => setReadings([]));
  };
  // The credit as it will read with the source the student chose (the core writes it).
  useEffect(() => {
    if (!preview || credit === undefined) { setCreditPreview(null); return; }
    const image = preview.nodes.find((n) => n.type === "image");
    const attrs: Record<string, unknown> = { ...((image?.attrs as Record<string, unknown>) ?? {}), sourceId: credit };
    let live = true;
    api.figureCaption(style, number, attrs).then((c) => { if (live) setCreditPreview(c); }, () => { if (live) setCreditPreview(null); });
    return () => { live = false; };
  }, [api, preview, credit, style, number]);
  const insert = async () => {
    if (!request) return;
    try {
      insertPlacement(editor, await api.placement(request), alt.trim(), { imported: !!preset && choice?.kind === "picture" && choice.a.id === preset.id, ...(credit !== undefined ? { sourceId: credit } : {}) });
      onDone();
    } catch (e) { onProblem(e); }
  };
  const shown = creditPreview
    ? { credit: creditPreview.credit, note: creditPreview.note, missing: creditPreview.missing }
    : preview ? { credit: preview.credit, note: preview.note, missing: preview.missing } : null;
  const labelOf = (f: FigureView) => evidence.find((e) => e.id === f.evidence_id)?.text ?? t("paper.figure2");
  const latest = readings[readings.length - 1];
  // A preview of the picture itself (the figure's region, or the whole picture file).
  const [picture, setPicture] = useState<string | null>(null);
  const shownAsset = preview?.asset_id ?? (choice?.kind === "picture" ? choice.a.id : null);
  const shownEvidence = preview?.evidence_id ?? (choice?.kind === "figure" ? choice.f.evidence_id : null);
  useEffect(() => {
    setPicture(null);
    if (!shownAsset || !api.imageUrl) return;
    let live = true;
    api.imageUrl({ evidenceId: shownEvidence, assetId: shownAsset }).then((u) => { if (live) setPicture(u); }, () => {});
    return () => { live = false; };
  }, [api, shownAsset, shownEvidence]);
  const close = () => { onDone(); editor.view.focus(); };
  const altMissing = !alt.trim();

  return (
    <FigureModal id="fo-place-h" title={t("paper.placeAFigure")} info={t("paper.fromYourSavedFiguresOr")} anchor="picture-from-file" wide
      onClose={close} onSubmit={() => { if (!altMissing) void insert(); }}
      actions={<>
        <button type="button" className="fo-secondary" onClick={close}>{t("insert.dialog.cancel")}</button>
        {choice ? <button type="submit" className="fo-primary" disabled={!preview || altMissing}>{t("paper.insertFigure")}</button> : null}
      </>}>
      {error ? <p className="fo-muted" role="alert">{error}</p> : null}
      {!choice ? (
        figures == null ? <p className="fo-muted">{t("paper.loading")}</p>
          : !figures.length && !pictures.length ? <p className="fo-muted">{t("paper.noFiguresYetOpenA")}</p> : <div className="fo-place-list">
            <p className="fo-muted">{t("insert.place.choose")}</p>
            {figures.length ? <div className="fo-label">{t("paper.savedFigures")}</div> : null}
            <ul className="fo-citelist">
              {figures.map((f) => (
                <li key={f.evidence_id}><span>{labelOf(f)} <span className="fo-muted">{f.your_description ? t("paper.hasYourDescription") : t("paper.noDescriptionYet")}</span></span>
                  <button type="button" onClick={() => choose({ kind: "figure", f, label: labelOf(f) })}>{t("paper.choose")}</button></li>
              ))}
            </ul>
            {pictures.length ? <div className="fo-label">{t("paper.wholePictures")}</div> : null}
            <ul className="fo-citelist">
              {pictures.map((a) => (
                <li key={a.id}><span>{a.name}</span><button type="button" onClick={() => choose({ kind: "picture", a })}>{t("paper.choose")}</button></li>
              ))}
            </ul>
          </div>
      ) : (
        <div className="fo-place-grid">
          <figure className="fo-place-preview" aria-label={t("insert.place.preview")}>
            {picture ? <img src={picture} alt={alt.trim() || t("insert.place.preview")} /> : <div className="fo-place-preview-empty fo-muted">{t("paper.loadingThePicture")}</div>}
            <figcaption className="fo-muted">{choice.kind === "figure" ? choice.label : choice.a.name} {t("paper.hereNumberedByItsPlace", { label: preview?.label ?? t("paper.figureN", { number }) })}</figcaption>
            <button type="button" className="fo-secondary" onClick={() => setChoice(null)}>{t("paper.chooseAnother")}</button>
          </figure>
          <div className="fo-figure-form">
            <label className="fo-field"><span>{t("paper.title")}</span>
              <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} placeholder={t("paper.whatTheFigureShows")} autoFocus /></label>
            <label className="fo-field"><span>{t("paper.altTextForReadersWho")}</span>
              <textarea value={alt} maxLength={4000} rows={3} onChange={(e) => setAlt(e.target.value)} aria-invalid={altMissing}
                aria-describedby={altMissing ? "fo-place-alt-need" : undefined} /></label>
            {altMissing ? <p id="fo-place-alt-need" className="fo-field-need" role="status">{t("insert.place.altNeeded")}</p> : null}
            {latest ? (
              <div className="fo-suggested">
                <div><span className="fo-tag" data-tone="warn">{t("paper.suggestedNotAFact")}</span> <span className="fo-muted">{t("paper.modelRead", { model: latest.model })}</span></div>
                <div className="fo-hist-text">{latest.text}</div>
                <button type="button" className="fo-secondary" onClick={() => setAlt(latest.text)}>{t("paper.copyIntoAltText")}</button>
              </div>
            ) : null}
            <label className="fo-field"><span>{t("paper.pageInTheSourceAs")}</span>
              <input value={page} maxLength={40} onChange={(e) => setPage(e.target.value)} />
              {choice.kind === "figure" && choice.f.area.page ? <span className="fo-muted">{t("paper.itIsOnPageOf", { page: choice.f.area.page })}</span> : null}</label>
            {choice.kind === "picture" ? (
              <label className="fo-field"><span>{t("insert.picture.creditSource")}</span>
                <select value={credit === undefined ? (preview?.source_id ?? "") : (credit ?? "")} onChange={(e) => setCredit(e.target.value || null)}>
                  <option value="">{t("insert.picture.noSourceYet")}</option>
                  {sources.map((x) => <option key={x.id} value={x.id}>{sourceLabel(x)}</option>)}
                </select>
              </label>
            ) : null}
            {shown ? (
              <div className="fo-figure-preview fo-caption-preview">
                <span className="fo-label">{t("paper.credit")}</span>
                {shown.credit ? <span className="fo-caption-sample">{style === "ieee" ? t("paper.reproducedFromN", { credit: shown.credit }) : shown.credit}</span> : null}
                {shown.note ? <span className="fo-muted">{shown.note}</span> : null}
                {shown.missing.length ? <span className="fo-muted">{t("paper.theSourceHasNoThe", { previewMissingJoin: shown.missing.join(", ") })}</span> : null}
              </div>
            ) : null}
          </div>
        </div>
      )}
    </FigureModal>
  );
}

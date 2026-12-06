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
import { t, useT } from "../../i18n/index.ts";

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
  // A picture brought in from the computer is recorded as imported (ADR-0073): the core checks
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
  /** A picture just imported from the computer (Insert › Picture › From a file, ADR-0073). */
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

  return (
    <div className="fo-citepick" role="dialog" aria-label={t("paper.placeAFigure")}>
      <div className="fo-citepick-head"><strong>{t("paper.placeAFigure")}</strong>
        <span className="fo-muted">{t("paper.fromYourSavedFiguresOr")}</span>
        <span className="fo-grow" /><button className="fo-quiet" onClick={onDone}>{t("paper.close")}</button></div>
      {error ? <p className="fo-muted" role="alert">{error}</p> : null}
      {!choice ? (
        figures == null ? <p className="fo-muted">{t("paper.loading")}</p>
          : !figures.length && !pictures.length ? <p className="fo-muted">{t("paper.noFiguresYetOpenA")}</p> : <>
            {figures.length ? <div className="fo-label">{t("paper.savedFigures")}</div> : null}
            <ul className="fo-citelist">
              {figures.map((f) => (
                <li key={f.evidence_id}><span>{labelOf(f)} <span className="fo-muted">{f.your_description ? t("paper.hasYourDescription") : t("paper.noDescriptionYet")}</span></span>
                  <button onClick={() => choose({ kind: "figure", f, label: labelOf(f) })}>{t("paper.choose")}</button></li>
              ))}
            </ul>
            {pictures.length ? <div className="fo-label">{t("paper.wholePictures")}</div> : null}
            <ul className="fo-citelist">
              {pictures.map((a) => (
                <li key={a.id}><span>{a.name}</span><button onClick={() => choose({ kind: "picture", a })}>{t("paper.choose")}</button></li>
              ))}
            </ul>
          </>
      ) : (
        <form className="fo-figure-form" onSubmit={(e) => { e.preventDefault(); void insert(); }}>
          <div className="fo-muted">{choice.kind === "figure" ? choice.label : choice.a.name} {" "}{t("paper.hereNumberedByItsPlace", { label: preview?.label ?? t("paper.figureN", { number }) })}{" "}<button type="button" className="fo-quiet" onClick={() => setChoice(null)}>{t("paper.chooseAnother")}</button></div>
          <label className="fo-field"><span>{t("paper.title")}</span>
            <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} placeholder={t("paper.whatTheFigureShows")} autoFocus /></label>
          <label className="fo-field"><span>{t("paper.pageInTheSourceAs")}</span>
            <input value={page} maxLength={40} onChange={(e) => setPage(e.target.value)} />
            {choice.kind === "figure" && choice.f.area.page ? <span className="fo-muted">{t("paper.itIsOnPageOf", { page: choice.f.area.page })}</span> : null}</label>
          <label className="fo-field"><span>{t("paper.altTextForReadersWho")}</span>
            <textarea value={alt} maxLength={4000} rows={2} onChange={(e) => setAlt(e.target.value)} />
            {!alt.trim() ? <span className="fo-muted">{t("paper.emptyWriteWhatTheFigure")}</span> : null}</label>
          {latest ? (
            <div className="fo-suggested">
              <div><span className="fo-tag" data-tone="warn">{t("paper.suggestedNotAFact")}</span> <span className="fo-muted">{t("paper.modelRead", { model: latest.model })}</span></div>
              <div className="fo-hist-text">{latest.text}</div>
              <button type="button" onClick={() => setAlt(latest.text)}>{t("paper.copyIntoAltText")}</button>
            </div>
          ) : null}
          {choice.kind === "picture" && sources.length ? (
            <label className="fo-field"><span>{t("insert.picture.creditSource")}</span>
              <select value={credit === undefined ? (preview?.source_id ?? "") : (credit ?? "")} onChange={(e) => setCredit(e.target.value || null)}>
                <option value="">{t("insert.picture.noSourceYet")}</option>
                {sources.map((x) => <option key={x.id} value={x.id}>{sourceLabel(x)}</option>)}
              </select>
            </label>
          ) : null}
          {shown ? (
            <div className="fo-figure-preview">
              <div className="fo-label">{t("paper.credit")}</div>
              {shown.credit ? <div className="fo-hist-text">{style === "ieee" ? t("paper.reproducedFromN", { credit: shown.credit }) : shown.credit}</div> : null}
              {shown.note ? <p className="fo-muted">{shown.note}</p> : null}
              {shown.missing.length ? <p className="fo-muted">{t("paper.theSourceHasNoThe", { previewMissingJoin: shown.missing.join(", ") })}</p> : null}
            </div>
          ) : null}
          <div className="fo-dialog-actions">
            <button type="submit" className="fo-primary" disabled={!preview}>{t("paper.insertFigure")}</button>
          </div>
        </form>
      )}
    </div>
  );
}

/** A source as the credit list names it: its title and first author when recorded. */
function sourceLabel(s: SourceView): string {
  const who = s.fields.authors[0]?.family ?? "";
  const title = s.fields.title?.trim() || t("insert.picture.untitledSource");
  return who ? `${title} (${who})` : title;
}

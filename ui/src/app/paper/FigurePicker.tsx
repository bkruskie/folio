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
import type { Placement } from "../../data/review.ts";
import { failureText } from "../../data/transport.ts";
import { ORIGIN_META, UNREPORTED_META } from "./extensions.ts";
import { figureNumberAt, figurePlace } from "./review.ts";

type Choice = { kind: "figure"; f: FigureView; label: string } | { kind: "picture"; a: AssetSummary };

/** Insert placed nodes after the block holding the cursor. A figure's words come from the
 *  student's saved evidence; a picture file's origin is not named (left unreported). */
export function insertPlacement(editor: Editor, p: Placement, alt: string): void {
  const nodes = p.nodes.map((n) => (n.type === "image" ? { ...n, attrs: { ...(n.attrs as object), alt } } : n));
  const at = figurePlace(editor.state.doc, editor.state.selection.to);
  const origin: ChangeOrigin | null = p.evidence_id ? { type: "pasted_internal", from: "evidence", ref_id: p.evidence_id } : null;
  editor.chain().command(({ tr }) => {
    if (origin) tr.setMeta(ORIGIN_META, origin);
    else tr.setMeta(UNREPORTED_META, true);
    return true;
  }).insertContentAt(at, nodes).run();
}

export function FigurePicker({ api, editor, evidence, style, onDone, onProblem }: {
  api: DocumentsApi; editor: Editor; evidence: EvidenceView[]; style: DocumentStyle;
  onDone: () => void; onProblem: (e: unknown) => void;
}) {
  const [figures, setFigures] = useState<FigureView[] | null>(null);
  const [pictures, setPictures] = useState<AssetSummary[]>([]);
  const [choice, setChoice] = useState<Choice | null>(null);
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
    setTitle("");
    setPage("");
    setReadings([]);
    // The alt text starts from the student's own description, never from a model.
    setAlt(c.kind === "figure" ? c.f.your_description ?? "" : "");
    if (c.kind === "figure") api.readings(c.f.evidence_id).then(setReadings, () => setReadings([]));
  };
  const insert = async () => {
    if (!request) return;
    try {
      insertPlacement(editor, await api.placement(request), alt.trim());
      onDone();
    } catch (e) { onProblem(e); }
  };
  const labelOf = (f: FigureView) => evidence.find((e) => e.id === f.evidence_id)?.text ?? "Figure";
  const latest = readings[readings.length - 1];

  return (
    <div className="fo-citepick" role="dialog" aria-label="Place a figure">
      <div className="fo-citepick-head"><strong>Place a figure</strong>
        <span className="fo-muted">From your saved figures or picture sources. The credit comes from the source's details.</span>
        <span className="fo-grow" /><button className="fo-link" onClick={onDone}>Close</button></div>
      {error ? <p className="fo-muted" role="alert">{error}</p> : null}
      {!choice ? (
        figures == null ? <p className="fo-muted">Loading…</p>
          : !figures.length && !pictures.length ? <p className="fo-muted">No figures yet. Open a picture or PDF and save a figure with Glass Screen first.</p> : <>
            {figures.length ? <div className="fo-label">Saved figures</div> : null}
            <ul className="fo-citelist">
              {figures.map((f) => (
                <li key={f.evidence_id}><span>{labelOf(f)} <span className="fo-muted">{f.your_description ? "has your description" : "no description yet"}</span></span>
                  <button onClick={() => choose({ kind: "figure", f, label: labelOf(f) })}>Choose</button></li>
              ))}
            </ul>
            {pictures.length ? <div className="fo-label">Whole pictures</div> : null}
            <ul className="fo-citelist">
              {pictures.map((a) => (
                <li key={a.id}><span>{a.name}</span><button onClick={() => choose({ kind: "picture", a })}>Choose</button></li>
              ))}
            </ul>
          </>
      ) : (
        <form className="fo-figure-form" onSubmit={(e) => { e.preventDefault(); void insert(); }}>
          <div className="fo-muted">{choice.kind === "figure" ? choice.label : choice.a.name} · {preview?.label ?? `Figure ${number}`} here (numbered by its place)
            {" "}<button type="button" className="fo-link" onClick={() => setChoice(null)}>Choose another</button></div>
          <label className="fo-field"><span>Title</span>
            <input value={title} maxLength={500} onChange={(e) => setTitle(e.target.value)} placeholder="What the figure shows" autoFocus /></label>
          <label className="fo-field"><span>Page in the source, as printed (optional)</span>
            <input value={page} maxLength={40} onChange={(e) => setPage(e.target.value)} />
            {choice.kind === "figure" && choice.f.area.page ? <span className="fo-muted">It is on page {choice.f.area.page} of the PDF file; the printed page number may differ.</span> : null}</label>
          <label className="fo-field"><span>Alt text (for readers who cannot see the picture)</span>
            <textarea value={alt} maxLength={4000} rows={2} onChange={(e) => setAlt(e.target.value)} />
            {!alt.trim() ? <span className="fo-muted">Empty. Write what the figure shows.</span> : null}</label>
          {latest ? (
            <div className="fo-suggested">
              <div><span className="fo-tag" data-tone="warn">Suggested, not a fact</span> <span className="fo-muted">{latest.model} read:</span></div>
              <div className="fo-hist-text">{latest.text}</div>
              <button type="button" onClick={() => setAlt(latest.text)}>Copy into alt text</button>
            </div>
          ) : null}
          {preview ? (
            <div className="fo-figure-preview">
              <div className="fo-label">Credit</div>
              {preview.credit ? <div className="fo-hist-text">{style === "ieee" ? `Reproduced from [n] — ${preview.credit}` : preview.credit}</div> : null}
              {preview.note ? <p className="fo-muted">{preview.note}</p> : null}
              {preview.missing.length ? <p className="fo-muted">The source has no {preview.missing.join(", ")}; the credit leaves it out. Add it to the source to complete the credit.</p> : null}
            </div>
          ) : null}
          <div className="fo-dialog-actions">
            <button type="submit" className="fo-primary" disabled={!preview}>Insert figure</button>
          </div>
        </form>
      )}
    </div>
  );
}

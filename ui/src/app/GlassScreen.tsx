// Glass Screen: a picture or PDF page as a source. Drag over it to choose a region and save it as
// figure evidence. Each figure keeps three layers apart: what Folio read from its pixels (visible,
// observed), what a vision model says (suggested, never a fact), and your own description
// (declared). Only a number Folio read in the figure, confirmed by you, can back a statistic.
import { RegionWordsLine } from "./OcrWords.tsx";
import { useCallback, useEffect, useRef, useState } from "react";
import { Badge } from "../components/guide.tsx";
import { Why } from "./Guide.tsx";
import type { AssetVisual } from "../contracts/AssetVisual";
import type { FigureArea } from "../contracts/FigureArea";
import type { FigureView } from "../contracts/FigureView";
import { failureText } from "../data/transport.ts";
import { areaFrom, type VisionApi, type VisionStatus } from "../data/vision.ts";
import "./glass.css";
import { formatDateTime } from "../i18n/index.ts";

export interface GlassAsset { id: string; name: string; media_type: string }

export function isVisual(mediaType: string): boolean {
  return mediaType.startsWith("image/") || mediaType === "application/pdf";
}

export function GlassScreen({ api, projectId, asset, onNotice }: {
  api: VisionApi; projectId: string; asset: GlassAsset; onNotice?: (text: string) => void;
}) {
  const pdf = asset.media_type === "application/pdf";
  const [visual, setVisual] = useState<AssetVisual | null>(null);
  const [status, setStatus] = useState<VisionStatus | null>(null);
  const [page, setPage] = useState(1);
  const [src, setSrc] = useState<string | null>(null);
  const [figures, setFigures] = useState<FigureView[]>([]);
  const [area, setArea] = useState<FigureArea | null>(null);
  const [description, setDescription] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const fail = useCallback((e: unknown) => setProblem(failureText(e)), []);

  const load = useCallback(async () => {
    try {
      const [v, s, f] = await Promise.all([api.visual(asset.id), api.status(), api.figures(asset.id)]);
      setVisual(v); setStatus(s); setFigures(f);
    } catch (e) { fail(e); }
  }, [api, asset.id, fail]);

  useEffect(() => { setPage(1); setArea(null); setProblem(null); void load(); }, [load]);
  useEffect(() => {
    const stop = api.watch(() => void load());
    return () => stop();
  }, [api, load]);
  useEffect(() => {
    let live = true;
    setSrc(null);
    (pdf ? api.pageImage(asset.id, page) : api.image(asset.id))
      .then((u) => { if (live) setSrc(u); })
      .catch((e) => { if (live) fail(e); });
    return () => { live = false; };
  }, [api, asset.id, pdf, page, fail]);

  const save = async () => {
    if (!area) return;
    setBusy(true);
    try {
      await api.capture(projectId, asset.id, area, description.trim() || null);
      setArea(null); setDescription("");
      onNotice?.("Saved as figure evidence. Folio read its visible text; check it against the picture.");
      await load();
    } catch (e) { fail(e); } finally { setBusy(false); }
  };

  const pages = visual?.pages ?? null;
  const onPage = figures.filter((f) => (pdf ? f.area.page === page : true));
  const detected = (visual?.figures ?? []).filter((f) => f.page === page);

  return (
    <section className="fo-glass" aria-label="Glass Screen">
      <div className="fo-glass-head">
        <strong>Glass Screen</strong>
        <span className="fo-muted">{originWord(visual)}</span>
        {pdf && pages ? (
          <span className="fo-glass-pages">
            <button className="fo-link" disabled={page <= 1} onClick={() => { setPage((p) => p - 1); setArea(null); }}>Previous page</button>
            <span>Page {page} of {pages}</span>
            <button className="fo-link" disabled={page >= pages} onClick={() => { setPage((p) => p + 1); setArea(null); }}>Next page</button>
          </span>
        ) : null}
      </div>
      {problem ? <div className="fo-glass-problem" role="alert">{problem} <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></div> : null}
      <ImageViewer
        src={src} alt={pdf ? `${asset.name}, page ${page}` : asset.name}
        area={area} onArea={(a) => setArea(a ? { ...a, page: pdf ? page : null } : null)}
        saved={onPage.map((f) => f.area)} detected={detected}
      />
      {area ? <RegionWordsLine api={api} assetId={asset.id} area={area} /> : null}
      <div className="fo-glass-actions" role="toolbar" aria-label="Save a figure">
        {area ? (
          <>
            <label className="fo-muted" htmlFor="fo-glass-desc">Your description (optional)</label>
            <input id="fo-glass-desc" value={description} maxLength={4000} onChange={(e) => setDescription(e.target.value)} placeholder="What this figure shows, in your words" />
            <button className="fo-primary" disabled={busy} onClick={() => void save()}>Save figure as evidence</button>
            <button className="fo-link" onClick={() => setArea(null)}>Clear selection</button>
          </>
        ) : (
          <>
            <span className="fo-muted">Drag over the {pdf ? "page" : "picture"} to choose a figure.</span>
            <button className="fo-link" onClick={() => setArea({ page: pdf ? page : null, x: 0, y: 0, w: 1, h: 1 })}>Select the whole {pdf ? "page" : "picture"}</button>
            {detected.length ? <span className="fo-muted">· {detected.length} {detected.length === 1 ? "picture" : "pictures"} found on this page (dashed); click one to select it.</span> : null}
          </>
        )}
      </div>
      {onPage.length ? (
        <ul className="fo-glass-figures" aria-label="Figures from this source">
          {onPage.map((f) => (
            <li key={f.evidence_id}>
              <FigurePanel api={api} projectId={projectId} figure={f} status={status} onChanged={() => void load()} />
            </li>
          ))}
        </ul>
      ) : null}
      {detected.length && !area ? (
        <div className="fo-glass-detected">
          {detected.map((d, i) => (
            <button key={i} className="fo-link" onClick={() => setArea(d)}>Select picture {i + 1}</button>
          ))}
        </div>
      ) : null}
    </section>
  );
}

function originWord(v: AssetVisual | null): string {
  if (!v) return "";
  switch (v.text_origin) {
    case "ocr": return "Text read by OCR: less certain than a text layer";
    case "none": return v.image ? "No text read (OCR unavailable)" : "No text";
    default: return v.image ? "" : "Text from the file's own text layer";
  }
}

/** The picture or page, with a drag-to-select region (as fractions of its size). */
export function ImageViewer({ src, alt, area, onArea, saved, detected }: {
  src: string | null; alt: string; area: FigureArea | null; onArea: (a: FigureArea | null) => void;
  saved: FigureArea[]; detected: FigureArea[];
}) {
  const box = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ start: { x: number; y: number }; end: { x: number; y: number } } | null>(null);
  const at = (e: React.PointerEvent) => {
    const r = box.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left) / Math.max(1, r.width), y: (e.clientY - r.top) / Math.max(1, r.height) };
  };
  const shown = drag ? areaFrom(drag.start, drag.end, null) : area;
  return (
    <div className="fo-glass-stage">
      {src ? (
        <div
          ref={box} className="fo-glass-frame" data-testid="glass-frame"
          onPointerDown={(e) => { if (e.button !== 0) return; box.current?.setPointerCapture?.(e.pointerId); const p = at(e); setDrag({ start: p, end: p }); }}
          onPointerMove={(e) => { if (drag) setDrag({ ...drag, end: at(e) }); }}
          onPointerUp={(e) => {
            if (!drag) return;
            const a = areaFrom(drag.start, at(e), null);
            setDrag(null);
            if (a) onArea(a);
          }}
        >
          <img src={src} alt={alt} draggable={false} />
          {detected.map((d, i) => <Box key={`d${i}`} a={d} kind="detected" />)}
          {saved.map((s, i) => <Box key={`s${i}`} a={s} kind="saved" />)}
          {shown ? <Box a={shown} kind="selected" /> : null}
        </div>
      ) : <p className="fo-muted">Drawing the picture…</p>}
    </div>
  );
}

function Box({ a, kind }: { a: FigureArea; kind: "selected" | "saved" | "detected" }) {
  return (
    <div className="fo-glass-box" data-kind={kind} aria-hidden="true"
      style={{ left: `${a.x * 100}%`, top: `${a.y * 100}%`, width: `${a.w * 100}%`, height: `${a.h * 100}%` }} />
  );
}

/** One figure's three layers, side by side and never merged. */
export function FigurePanel({ api, projectId, figure, status, onChanged }: {
  api: VisionApi; projectId: string; figure: FigureView; status: VisionStatus | null; onChanged: () => void;
}) {
  const [desc, setDesc] = useState(figure.your_description ?? "");
  const [number, setNumber] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  useEffect(() => { setDesc(figure.your_description ?? ""); }, [figure.your_description]);
  const run = async (p: Promise<unknown>) => {
    setProblem(null);
    try { await p; onChanged(); } catch (e) { setProblem(failureText(e)); }
  };
  const ask = async () => {
    setAsking(true);
    await run(api.ask(projectId, figure));
    setAsking(false);
  };
  const askReason = !status ? "Checking for a vision model…" : status.vision.ready ? null : status.vision.reason ?? "No vision model is set.";
  const r = figure.model_reading;
  return (
    <article className="fo-figure" aria-label="Figure">
      <div className="fo-figure-layer" data-layer="visible">
        <div className="fo-figure-title">Visible <Badge kind="observed">Observed</Badge> <Badge kind="ocr">OCR</Badge> <Why concept="basis" /></div>
        <p className="fo-muted">Read by Folio from the pixels (OCR){figure.area.page ? `, page ${figure.area.page}` : ""}. Check it against the picture.</p>
        {figure.visible_text ? <pre className="fo-figure-text" tabIndex={0} role="group" aria-label="Text read by OCR">{figure.visible_text}</pre>
          : <p className="fo-figure-none">{figure.visible_note ?? "No text was read."}</p>}
      </div>

      <div className="fo-figure-layer" data-layer="model">
        <div className="fo-figure-title">Model reads <Badge kind="suggested">Suggested, not a fact</Badge></div>
        {r ? (
          <>
            <p className="fo-figure-suggested">{r.text}</p>
            <p className="fo-muted">By {r.model} · assistant session {r.session_id.slice(-8)} · {formatDateTime(new Date(Number(r.at)))}</p>
          </>
        ) : <p className="fo-figure-none">No model has read this figure.</p>}
        <button className="fo-secondary" disabled={!!askReason || asking} aria-describedby={askReason ? `why-${figure.evidence_id}` : undefined} onClick={() => void ask()}>
          {asking ? "Glass Screen is reading…" : "Ask Glass Screen"}
        </button>
        {askReason ? <p className="fo-muted" id={`why-${figure.evidence_id}`}>{askReason}</p> : null}
      </div>

      <div className="fo-figure-layer" data-layer="yours">
        <div className="fo-figure-title">Your description <Badge kind="declared">Declared</Badge></div>
        <textarea aria-label="Your description" value={desc} rows={2} maxLength={4000} onChange={(e) => setDesc(e.target.value)} placeholder="What the figure shows, in your words" />
        <button className="fo-secondary" disabled={desc.trim() === (figure.your_description ?? "")} onClick={() => void run(api.describe(projectId, figure, desc))}>Save description</button>
      </div>

      <div className="fo-figure-number">
        {figure.confirmed_number ? (
          <p>Confirmed number: <strong>{figure.confirmed_number}</strong> (visible in the figure; it can back a statistic).</p>
        ) : (
          <form onSubmit={(e) => { e.preventDefault(); void run(api.confirmNumber(projectId, figure, number)).then(() => setNumber("")); }}>
            <label htmlFor={`num-${figure.evidence_id}`} className="fo-muted">To cite a number from this figure, type it as Folio read it:</label>
            <input id={`num-${figure.evidence_id}`} value={number} maxLength={40} onChange={(e) => setNumber(e.target.value)} placeholder="e.g. 37%" />
            <button className="fo-secondary" disabled={!number.trim() || !figure.visible_text}>Confirm number</button>
          </form>
        )}
      </div>
      {problem ? <p className="fo-glass-problem" role="alert">{problem}</p> : null}
    </article>
  );
}

// Glass Screen: a picture or PDF page as a source. Drag over it to choose a region and save it as
// figure evidence. Each figure keeps three layers apart: what Folio read from its pixels (visible,
// observed), what a vision model says (suggested, never a fact), and your own description
// (declared). Only a number Folio read in the figure, confirmed by you, can back a statistic.
import { RegionWordsLine } from "./OcrWords.tsx";
import { useCallback, useEffect, useRef, useState } from "react";
import { Badge } from "../components/guide.tsx";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { Check, ChevronLeft, ChevronRight, Eraser, Image as ImageIcon, Maximize, Save, ScanEye, Sparkles, X } from "lucide-react";
import type { AssetVisual } from "../contracts/AssetVisual";
import type { FigureArea } from "../contracts/FigureArea";
import type { FigureView } from "../contracts/FigureView";
import { failureText } from "../data/transport.ts";
import { areaFrom, type VisionApi, type VisionStatus } from "../data/vision.ts";
import "./glass.css";
import { formatDateTime, t, useT } from "../i18n/index.ts";

export interface GlassAsset { id: string; name: string; media_type: string }

export function isVisual(mediaType: string): boolean {
  return mediaType.startsWith("image/") || mediaType === "application/pdf";
}

export function GlassScreen({ api, projectId, asset, onNotice }: {
  api: VisionApi; projectId: string; asset: GlassAsset; onNotice?: (text: string) => void;
}) {
  const t = useT();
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
      onNotice?.(t("glass.savedNotice"));
      await load();
    } catch (e) { fail(e); } finally { setBusy(false); }
  };

  const pages = visual?.pages ?? null;
  const onPage = figures.filter((f) => (pdf ? f.area.page === page : true));
  const detected = (visual?.figures ?? []).filter((f) => f.page === page);

  return (
    <section className="fo-glass" aria-label={t("glass.title")}>
      <div className="fo-glass-head">
        <ScanEye size={16} aria-hidden="true" focusable="false" />
        <strong>{t("glass.title")}</strong>
        <InfoTip title={t("glass.title")} text={t("glass.about")} anchor="glass-screen" />
        <span className="fo-muted">{originWord(visual)}</span>
        {pdf && pages ? (
          <span className="fo-glass-pages">
            <button type="button" className="fo-iconbtn" aria-label={t("glass.prev")} data-tip={t("glass.prev")} disabled={page <= 1} onClick={() => { setPage((p) => p - 1); setArea(null); }}><ChevronLeft size={16} aria-hidden="true" focusable="false" /></button>
            <span>{t("glass.pageOf", { page, pages })}</span>
            <button type="button" className="fo-iconbtn" aria-label={t("glass.next")} data-tip={t("glass.next")} disabled={page >= pages} onClick={() => { setPage((p) => p + 1); setArea(null); }}><ChevronRight size={16} aria-hidden="true" focusable="false" /></button>
          </span>
        ) : null}
      </div>
      {problem ? <div className="fo-glass-problem" role="alert">{problem} <button type="button" className="fo-iconbtn" aria-label={t("glass.dismiss")} data-tip={t("glass.dismiss")} onClick={() => setProblem(null)}><X size={14} aria-hidden="true" focusable="false" /></button></div> : null}
      <ImageViewer
        src={src} alt={pdf ? t("glass.pageAlt", { name: asset.name, page }) : asset.name}
        area={area} onArea={(a) => setArea(a ? { ...a, page: pdf ? page : null } : null)}
        saved={onPage.map((f) => f.area)} detected={detected}
      />
      {area ? <RegionWordsLine api={api} assetId={asset.id} area={area} /> : null}
      <div className="fo-glass-actions" role="toolbar" aria-label={t("glass.saveToolbar")}>
        {area ? (
          <>
            <label className="fo-muted" htmlFor="fo-glass-desc">{t("glass.descLabel")}</label>
            <input id="fo-glass-desc" value={description} maxLength={4000} onChange={(e) => setDescription(e.target.value)} placeholder={t("glass.descPlaceholder")} />
            <button type="button" className="fo-primary" disabled={busy} onClick={() => void save()}><Save size={14} aria-hidden="true" focusable="false" />{t("glass.save")}</button>
            <button type="button" className="fo-quiet" aria-label={t("glass.clearLong")} onClick={() => setArea(null)}><Eraser size={14} aria-hidden="true" focusable="false" />{t("glass.clear")}</button>
          </>
        ) : (
          <>
            <span className="fo-muted">{pdf ? t("glass.dragPage") : t("glass.dragPicture")}</span>
            <button type="button" className="fo-secondary" aria-label={pdf ? t("glass.wholePageLong") : t("glass.wholePictureLong")} onClick={() => setArea({ page: pdf ? page : null, x: 0, y: 0, w: 1, h: 1 })}>
              <Maximize size={14} aria-hidden="true" focusable="false" />{pdf ? t("glass.wholePage") : t("glass.wholePicture")}</button>
            {detected.length ? <span className="fo-muted">{t("glass.found", { count: detected.length })}</span> : null}
          </>
        )}
      </div>
      {onPage.length ? (
        <ul className="fo-glass-figures" aria-label={t("glass.figures")}>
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
            <button key={i} type="button" className="fo-quiet" aria-label={t("glass.selectPictureLong", { n: i + 1 })} onClick={() => setArea(d)}><ImageIcon size={14} aria-hidden="true" focusable="false" />{t("glass.selectPicture", { n: i + 1 })}</button>
          ))}
        </div>
      ) : null}
    </section>
  );
}

function originWord(v: AssetVisual | null): string {
  if (!v) return "";
  switch (v.text_origin) {
    case "ocr": return t("glass.ocr");
    case "none": return v.image ? t("glass.noTextOcr") : t("glass.noText");
    default: return v.image ? "" : t("glass.textLayer");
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
      ) : <p className="fo-muted">{t("glass.drawing")}</p>}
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
  const t = useT();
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
  const askReason = !status ? t("glass.checking") : status.vision.ready ? null : status.vision.reason ?? t("glass.noVision");
  const r = figure.model_reading;
  return (
    <article className="fo-figure" aria-label={t("glass.figure")}>
      <div className="fo-figure-layer" data-layer="visible">
        <div className="fo-figure-title">{t("glass.visible")} <Badge kind="observed">{t("glass.observed")}</Badge> <Badge kind="ocr">OCR</Badge>
          {figure.area.page ? <span className="fo-muted">{t("glass.visiblePage", { page: figure.area.page })}</span> : null}
          <InfoTip title={t("glass.visibleTitle")} text={t("glass.visibleAbout")} anchor="glass-screen" /></div>
        {figure.visible_text ? <pre className="fo-figure-text" tabIndex={0} role="group" aria-label={t("glass.ocrText")}>{figure.visible_text}</pre>
          : <p className="fo-figure-none">{figure.visible_note ?? t("glass.noneRead")}</p>}
      </div>

      <div className="fo-figure-layer" data-layer="model">
        <div className="fo-figure-title">{t("glass.modelReads")} <Badge kind="suggested">{t("glass.suggested")}</Badge></div>
        {r ? (
          <>
            <p className="fo-figure-suggested">{r.text}</p>
            <p className="fo-muted">{t("glass.by", { model: r.model, session: r.session_id.slice(-8), when: formatDateTime(new Date(Number(r.at))) })}</p>
          </>
        ) : <p className="fo-figure-none">{t("glass.noModelYet")}</p>}
        <button type="button" className="fo-secondary" disabled={!!askReason || asking} aria-describedby={askReason ? `why-${figure.evidence_id}` : undefined} onClick={() => void ask()}>
          <Sparkles size={14} aria-hidden="true" focusable="false" />{asking ? t("glass.reading") : t("glass.ask")}
        </button>
        {askReason ? <p className="fo-muted" id={`why-${figure.evidence_id}`}>{askReason}</p> : null}
      </div>

      <div className="fo-figure-layer" data-layer="yours">
        <div className="fo-figure-title">{t("glass.yours")} <Badge kind="declared">{t("glass.declared")}</Badge></div>
        <textarea aria-label={t("glass.yours")} value={desc} rows={2} maxLength={4000} onChange={(e) => setDesc(e.target.value)} placeholder={t("glass.yoursPlaceholder")} />
        <button type="button" className="fo-secondary" disabled={desc.trim() === (figure.your_description ?? "")} onClick={() => void run(api.describe(projectId, figure, desc))}><Save size={14} aria-hidden="true" focusable="false" />{t("glass.saveDesc")}</button>
      </div>

      <div className="fo-figure-number">
        {figure.confirmed_number ? (
          <p><Check size={14} aria-hidden="true" focusable="false" /> {t("glass.confirmed")}: <strong>{figure.confirmed_number}</strong> <InfoTip title={t("glass.confirmed")} text={t("glass.confirmedAbout")} anchor="glass-screen" /></p>
        ) : (
          <form onSubmit={(e) => { e.preventDefault(); void run(api.confirmNumber(projectId, figure, number)).then(() => setNumber("")); }}>
            <label htmlFor={`num-${figure.evidence_id}`} className="fo-muted">{t("glass.numberLabel")}</label>
            <input id={`num-${figure.evidence_id}`} value={number} maxLength={40} onChange={(e) => setNumber(e.target.value)} placeholder={t("glass.numberPlaceholder")} />
            <button className="fo-secondary" disabled={!number.trim() || !figure.visible_text}><Check size={14} aria-hidden="true" focusable="false" />{t("glass.confirm")}</button>
          </form>
        )}
      </div>
      {problem ? <p className="fo-glass-problem" role="alert">{problem}</p> : null}
    </article>
  );
}

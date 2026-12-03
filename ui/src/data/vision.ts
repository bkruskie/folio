// Glass Screen client: pictures and PDF pages as sources, figures as evidence with three layers
// kept apart (visible, model reads, your description). The core owns all of it; a model's reading
// is only ever shown as a suggestion.
import type { AssetVisual } from "../contracts/AssetVisual";
import type { FigureArea } from "../contracts/FigureArea";
import type { FigureView } from "../contracts/FigureView";
import type { ModelReading } from "../contracts/ModelReading";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface VisionStatus {
  ocr: { available: boolean; reason: string | null };
  vision: { ready: boolean; model: string | null; reason: string | null };
  projectors: { model_id: string; projector_type: string | null }[];
}

export type OcrCrop = { data_url: string | null; reason?: string; region?: [number, number, number, number]; page?: number | null };
export type RegionWords = { kept: boolean; words: number; char_start: number | null; char_end: number | null; text: string | null };

export interface VisionApi {
  status(): Promise<VisionStatus>;
  visual(assetId: string): Promise<AssetVisual | null>;
  /** A picture source as stored, as a data URL. */
  image(assetId: string): Promise<string>;
  /** One PDF page drawn by Folio, as a data URL. */
  pageImage(assetId: string, page: number): Promise<string>;
  figures(assetId: string): Promise<FigureView[]>;
  /** The exact line(s) of an OCR quotation cut out of its picture or page (null with a reason
   *  when Folio did not keep OCR's word positions for that file). */
  ocrCrop?: (evidenceId: string) => Promise<OcrCrop>;
  /** The words of the source's OCR text inside a region of its picture or page. */
  regionWords?: (assetId: string, page: number | null, region: [number, number, number, number]) => Promise<RegionWords>;
  readings(evidenceId: string): Promise<ModelReading[]>;
  capture(projectId: string, assetId: string, area: FigureArea, description: string | null): Promise<FigureView>;
  describe(projectId: string, f: FigureView, description: string): Promise<FigureView>;
  confirmNumber(projectId: string, f: FigureView, number: string): Promise<FigureView>;
  /** Ask Glass Screen: the loaded vision model reads the figure (recorded as a suggestion). */
  ask(projectId: string, f: FigureView): Promise<FigureView>;
  /** Pair a model with its projector file in the native picker (desktop only). */
  pickProjector: ((modelId: string) => Promise<void>) | null;
  watch(onChanged: () => void): Subscription;
}

export function visionFrom(t: CoreTransport): VisionApi {
  const on = (type: string, project: string, f: FigureView, payload: unknown, withRevision = true) =>
    t.execute(makeCommand(type, project, payload, {
      record_id: f.evidence_id,
      expected_revision: withRevision ? Number(f.revision) : null,
    })) as Promise<FigureView>;
  return {
    status: () => t.query("vision.status"),
    visual: (asset_id) => t.query("asset.visual", { asset_id }),
    image: async (asset_id) => (await t.query("asset.image", { asset_id })).data_url,
    pageImage: async (asset_id, page) => (await t.query("asset.page_image", { asset_id, page, max_px: 1400 })).data_url,
    figures: (asset_id) => t.query("figures.list", { asset_id }),
    ocrCrop: (evidence_id) => t.query("evidence.ocr_crop", { evidence_id }),
    regionWords: (asset_id, page, region) => t.query("ocr.region_words", page ? { asset_id, page, region } : { asset_id, region }),
    readings: (evidence_id) => t.query("figure.readings", { evidence_id }),
    capture: (project, asset_id, area, description) =>
      t.execute(makeCommand("figure.capture", project, { asset_id, area, description })) as Promise<FigureView>,
    describe: (project, f, description) => on("figure.describe", project, f, { description }),
    confirmNumber: (project, f, number) => on("figure.confirm_number", project, f, { number }),
    ask: (project, f) => on("vision.read_figure", project, f, {}, false),
    pickProjector: t.pickProjectorDialog ? (id) => t.pickProjectorDialog!(id) : null,
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^(figure|asset|model\.projector)/.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** A region as the core keeps it: fractions of the picture or page, origin top left. */
export function areaFrom(
  start: { x: number; y: number },
  end: { x: number; y: number },
  page: number | null,
): FigureArea | null {
  const clamp = (v: number) => Math.min(1, Math.max(0, v));
  const x = clamp(Math.min(start.x, end.x)), y = clamp(Math.min(start.y, end.y));
  const w = clamp(Math.max(start.x, end.x)) - x, h = clamp(Math.max(start.y, end.y)) - y;
  // Too small to be a figure (a click, not a drag).
  if (w < 0.01 || h < 0.01) return null;
  return { page, x, y, w, h };
}

// The words of a source's OCR text inside a region drawn in Glass Screen (ADR-0055): Folio kept
// where Tesseract found each word, so a region can be matched to the exact words of the text it
// covers. Only what OCR read and where it read it; nothing guessed.
import { useEffect, useState } from "react";
import type { FigureArea } from "../contracts/FigureArea";
import type { RegionWords, VisionApi } from "../data/vision.ts";
import { useT } from "../i18n/index.ts";

export function RegionWordsLine({ api, assetId, area }: { api: VisionApi; assetId: string; area: FigureArea }) {
  const t = useT();
  const [r, setR] = useState<RegionWords | null>(null);
  useEffect(() => {
    if (!api.regionWords) return;
    let live = true;
    const t = setTimeout(() => {
      api.regionWords!(assetId, area.page ?? null, [area.x, area.y, area.w, area.h]).then((x) => { if (live) setR(x); }, () => { if (live) setR(null); });
    }, 150);
    return () => { live = false; clearTimeout(t); };
  }, [api, assetId, area.page, area.x, area.y, area.w, area.h]);
  if (!r || !r.kept) return null;
  return (
    <p className="fo-ocrwords" role="status">
      {r.words && r.text
        ? <>{t("ocrw.holds", { count: r.words, start: r.char_start ?? 0, end: r.char_end ?? 0 })} <q>{r.text.length > 240 ? `${r.text.slice(0, 240)}…` : r.text}</q></>
        : t("ocrw.none")}
    </p>
  );
}

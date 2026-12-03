// The words of a source's OCR text inside a region drawn in Glass Screen (ADR-0055): Folio kept
// where Tesseract found each word, so a region can be matched to the exact words of the text it
// covers. Only what OCR read and where it read it; nothing guessed.
import { useEffect, useState } from "react";
import type { FigureArea } from "../contracts/FigureArea";
import type { RegionWords, VisionApi } from "../data/vision.ts";

export function RegionWordsLine({ api, assetId, area }: { api: VisionApi; assetId: string; area: FigureArea }) {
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
        ? <>In the source's OCR text, this region holds {r.words === 1 ? "1 word" : `${r.words} words`} (characters {r.char_start}–{r.char_end}): <q>{r.text.length > 240 ? `${r.text.slice(0, 240)}…` : r.text}</q></>
        : "OCR found no words in this region."}
    </p>
  );
}

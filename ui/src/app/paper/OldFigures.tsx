// Older figures (a picture with written caption paragraphs, placed before Folio numbered and
// credited figures for you, ADR-0042) are offered for conversion when the paper opens. Nothing
// changes until the student confirms; the core keeps every caption word that is not Folio's
// label or credit as the figure's title, writes a new version and records the conversion.
import { useEffect, useState } from "react";
import type { DocumentsApi } from "../../data/documents.ts";
import type { OldFigure } from "../../data/review.ts";
import { t, useT } from "../../i18n/index.ts";

export interface OldFiguresProps {
  api: DocumentsApi;
  documentId: string;
  revision: number;
  /** Save pending edits, then convert these pictures (passage ids). */
  onConvert: (segmentIds: string[]) => Promise<void>;
}

/** Shown once per paper per session when it is dismissed. */
const dismissed = new Set<string>();

export function OldFiguresBanner({ api, documentId, revision, onConvert }: OldFiguresProps) {
  const t = useT();
  const [figures, setFigures] = useState<OldFigure[]>([]);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [hidden, setHidden] = useState(() => dismissed.has(documentId));

  useEffect(() => {
    let live = true;
    // A paper with no older figures shows nothing; an error here only hides the offer.
    api.oldFigures(documentId).then((r) => { if (live) setFigures(r.figures); }, () => { if (live) setFigures([]); });
    return () => { live = false; };
  }, [api, documentId, revision]);

  const ready = figures.filter((f) => !f.refused);
  if (hidden || !figures.length) return null;
  const n = ready.length;
  const convert = async () => {
    setBusy(true);
    setError(null);
    try { await onConvert(ready.map((f) => f.segment_id)); } catch (e) {
      setError(e instanceof Error ? e.message : (e as { summary?: string })?.summary ?? t("paper.theFiguresCouldNotBe"));
      setBusy(false);
    }
  };
  return (
    <section className="fo-oldfig" aria-label={t("paper.olderFigures")}>
      <p>
        {figures.length === 1 ? t("paper.thisPaperHas1Figure") : t("paper.thisPaperHasFigures", { figuresCount: figures.length })}{" "}{t("paper.placedBeforeFolioNumberedAnd")}{" "}{figures.length === 1 ? t("paper.itIs") : t("paper.theyAre")}{" "}{t("paper.numberedByPlaceAndCredited")}
      </p>
      <div className="fo-oldfig-actions">
        <button className="fo-link" aria-expanded={open} onClick={() => setOpen((o) => !o)}>{open ? t("paper.hideDetails") : t("paper.showWhatChanges")}</button>
        <button className="fo-primary" disabled={busy || !n} onClick={() => void convert()}>
          {busy ? t("paper.converting") : n === 1 ? t("paper.convert1Figure") : t("paper.convertFigures", { n })}
        </button>
        <button className="fo-link" onClick={() => { dismissed.add(documentId); setHidden(true); }}>{t("paper.notNow")}</button>
      </div>
      {error ? <p role="alert" className="fo-oldfig-error">{error}</p> : null}
      {open ? (
        <ol className="fo-oldfig-list">
          {figures.map((f) => (
            <li key={f.segment_id}>
              <div><span className="fo-oldfig-k">{t("paper.captionAsWritten")}</span> <span className="fo-oldfig-v">{f.caption_text}</span></div>
              {f.refused ? <div className="fo-oldfig-error">{f.refused}</div> : <>
                <div><span className="fo-oldfig-k">{t("paper.titleKept")}</span> <span className="fo-oldfig-v">{f.title || t("paper.noneTheCaptionWasOnly")}</span></div>
                {f.page ? <div><span className="fo-oldfig-k">{t("paper.page")}</span> <span className="fo-oldfig-v">{f.page}</span></div> : null}
                {f.credit_found ? <div className="fo-oldfig-note">{t("paper.folioSCreditIsWritten")}</div> : null}
              </>}
            </li>
          ))}
        </ol>
      ) : null}
    </section>
  );
}

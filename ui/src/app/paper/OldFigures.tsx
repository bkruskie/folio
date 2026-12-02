// Older figures (a picture with written caption paragraphs, placed before Folio numbered and
// credited figures for you, ADR-0042) are offered for conversion when the paper opens. Nothing
// changes until the student confirms; the core keeps every caption word that is not Folio's
// label or credit as the figure's title, writes a new version and records the conversion.
import { useEffect, useState } from "react";
import type { DocumentsApi } from "../../data/documents.ts";
import type { OldFigure } from "../../data/review.ts";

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
      setError(e instanceof Error ? e.message : (e as { summary?: string })?.summary ?? "The figures could not be converted. Nothing was changed.");
      setBusy(false);
    }
  };
  return (
    <section className="fo-oldfig" aria-label="Older figures">
      <p>
        {figures.length === 1 ? "This paper has 1 figure" : `This paper has ${figures.length} figures`} placed before Folio numbered
        and credited figures for you. Converted, {figures.length === 1 ? "it is" : "they are"} numbered by place and credited in your
        paper's style. Words in your captions that are not Folio's label or credit are kept as each figure's title.
      </p>
      <div className="fo-oldfig-actions">
        <button className="fo-link" aria-expanded={open} onClick={() => setOpen((o) => !o)}>{open ? "Hide details" : "Show what changes"}</button>
        <button className="fo-primary" disabled={busy || !n} onClick={() => void convert()}>
          {busy ? "Converting…" : n === 1 ? "Convert 1 figure" : `Convert ${n} figures`}
        </button>
        <button className="fo-link" onClick={() => { dismissed.add(documentId); setHidden(true); }}>Not now</button>
      </div>
      {error ? <p role="alert" className="fo-oldfig-error">{error}</p> : null}
      {open ? (
        <ol className="fo-oldfig-list">
          {figures.map((f) => (
            <li key={f.segment_id}>
              <div><span className="fo-oldfig-k">Caption as written</span> <span className="fo-oldfig-v">{f.caption_text}</span></div>
              {f.refused ? <div className="fo-oldfig-error">{f.refused}</div> : <>
                <div><span className="fo-oldfig-k">Title kept</span> <span className="fo-oldfig-v">{f.title || "(none: the caption was only Folio's label and credit)"}</span></div>
                {f.page ? <div><span className="fo-oldfig-k">Page</span> <span className="fo-oldfig-v">{f.page}</span></div> : null}
                {f.credit_found ? <div className="fo-oldfig-note">Folio's credit is written again from the source record.</div> : null}
              </>}
            </li>
          ))}
        </ol>
      ) : null}
    </section>
  );
}

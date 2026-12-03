// Encyclopedia extras (ADR-0063): pictures in an article, decoded from the file itself by the
// extractor child (never fetched from the network), and indexing an encyclopedia's whole
// articles in the background (with progress, stoppable from the task list, resumable).
import { useCallback, useEffect, useState } from "react";
import type { ArticleImage } from "../../contracts/ArticleImage";
import type { ArticlePicture } from "../../contracts/ArticlePicture";
import type { ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { announce } from "../../components/guide.tsx";

export function ArticlePictureView({ image, load }: { image: ArticleImage; load: (path: string) => Promise<ArticlePicture> }) {
  const [pic, setPic] = useState<ArticlePicture | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    load(image.path).then((p) => { if (live) setPic(p); }, (e) => { if (live) setWhy(failureText(e)); });
    return () => { live = false; };
  }, [image.path, load]);
  const alt = image.alt || "A picture from the article (no description in the file)";
  if (why) return <p className="fo-muted">Picture not shown: {why}</p>;
  if (!pic) return <p className="fo-muted" aria-busy="true">Loading a picture from the file…</p>;
  return (
    <figure className="fo-ref-figure">
      <img src={pic.data_url} width={pic.width} height={pic.height} alt={alt} />
      {image.alt ? <figcaption>{image.alt}</figcaption> : null}
    </figure>
  );
}

type Status = Awaited<ReturnType<NonNullable<ReferenceApi["fullTextStatus"]>>>;

export function WholeArticles({ api, packId }: { api: ReferenceApi; packId: string }) {
  const [status, setStatus] = useState<Status | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const load = useCallback(() => { api.fullTextStatus?.(packId).then(setStatus, () => setStatus(null)); }, [api, packId]);
  useEffect(load, [load]);
  useEffect(() => {
    if (status?.state !== "running") return;
    const t = setInterval(load, 2000);
    return () => clearInterval(t);
  }, [status?.state, load]);
  if (!status || status.state === "complete") return null;
  const start = async () => {
    try {
      await api.indexWholeArticles?.(packId);
      announce("Indexing the whole articles in the background. You can keep working.");
      setStatus({ ...status, state: "running" });
    } catch (e) { setProblem(failureText(e)); }
  };
  const pct = status.total ? Math.floor((status.done / status.total) * 100) : 0;
  return (
    <div className="fo-ref-notice">
      {status.state === "running" ? (
        <p role="status">Indexing whole articles: {status.done.toLocaleString()} of {status.total.toLocaleString()} ({pct}%). Stop it from the task list; it continues where it stopped.</p>
      ) : status.state === "capped" ? (
        <p>Whole articles are indexed up to Folio's size limit; the rest are found by their opening words.</p>
      ) : (
        <>
          <p>Only the opening of each article is searchable{status.state === "partial" ? ` (whole articles: ${status.done.toLocaleString()} of ${status.total.toLocaleString()} so far)` : ""}. Index the whole articles to find words anywhere in them. It runs in the background, on this computer.</p>
          <button type="button" className="fo-secondary" onClick={() => void start()}>{status.state === "partial" ? "Continue indexing whole articles" : "Index whole articles"}</button>
        </>
      )}
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
    </div>
  );
}

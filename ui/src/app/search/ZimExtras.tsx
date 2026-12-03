// Encyclopedia extras (ADR-0064): pictures in an article, decoded from the file itself by the
// extractor child (never fetched from the network), and indexing an encyclopedia's whole
// articles in the background (with progress, stoppable from the task list, resumable).
import { useCallback, useEffect, useState } from "react";
import type { ArticleImage } from "../../contracts/ArticleImage";
import type { ArticlePicture } from "../../contracts/ArticlePicture";
import type { ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { announce } from "../../components/guide.tsx";
import { t, useT } from "../../i18n/index.ts";

export function ArticlePictureView({ image, load }: { image: ArticleImage; load: (path: string) => Promise<ArticlePicture> }) {
  const t = useT();
  const [pic, setPic] = useState<ArticlePicture | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    load(image.path).then((p) => { if (live) setPic(p); }, (e) => { if (live) setWhy(failureText(e)); });
    return () => { live = false; };
  }, [image.path, load]);
  const alt = image.alt || t("search.zim.noAlt");
  if (why) return <p className="fo-muted">{t("search.zim.notShown", { why })}</p>;
  if (!pic) return <p className="fo-muted" aria-busy="true">{t("search.zim.loading")}</p>;
  return (
    <figure className="fo-ref-figure">
      <img src={pic.data_url} width={pic.width} height={pic.height} alt={alt} />
      {image.alt ? <figcaption>{image.alt}</figcaption> : null}
    </figure>
  );
}

type Status = Awaited<ReturnType<NonNullable<ReferenceApi["fullTextStatus"]>>>;

export function WholeArticles({ api, packId }: { api: ReferenceApi; packId: string }) {
  const t = useT();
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
      announce(t("search.zim.started"));
      setStatus({ ...status, state: "running" });
    } catch (e) { setProblem(failureText(e)); }
  };
  const pct = status.total ? Math.floor((status.done / status.total) * 100) : 0;
  return (
    <div className="fo-ref-notice">
      {status.state === "running" ? (
        <p role="status">{t("search.zim.running", { done: status.done, total: status.total, pct })}</p>
      ) : status.state === "capped" ? (
        <p>{t("search.zim.capped")}</p>
      ) : (
        <>
          <p>{status.state === "partial" ? t("search.zim.partial", { done: status.done, total: status.total }) : t("search.zim.openingOnly")}</p>
          <button type="button" className="fo-secondary" onClick={() => void start()}>{status.state === "partial" ? t("search.zim.continue") : t("search.zim.start")}</button>
        </>
      )}
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
    </div>
  );
}

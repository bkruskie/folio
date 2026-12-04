// Merge two sources (ADR-0066): the student chooses which record to keep and which of the other's
// details to take (only details the kept one lacks; taken details are checked again). Both
// records stay in the project and in the record; evidence, citations, figure credits and concepts
// move to the kept one. Folio never merges by itself.
import { useMemo, useState } from "react";
import { Merge as MergeIcon } from "lucide-react";
import type { LikelyDuplicate } from "../../contracts/LikelyDuplicate";
import type { SourceFields } from "../../contracts/SourceFields";
import type { SourceView } from "../../contracts/SourceView";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { failureText } from "../../data/transport.ts";
import { formatList, useT } from "../../i18n/index.ts";
import { Dialog } from "../paper/LayoutBar.tsx";
import { authorsShort, titleOf } from "./words.ts";

const FIELDS: (keyof SourceFields)[] = ["title", "authors", "issued", "container_title", "publisher", "volume", "issue", "pages", "doi", "isbn", "url", "retrieved", "edition"];

const has = (f: SourceFields, k: keyof SourceFields) => (k === "authors" ? f.authors.length > 0 : !!f[k]);
const show = (f: SourceFields, k: keyof SourceFields): string => (k === "authors" ? authorsShort(f.authors) : String(f[k] ?? ""));

export function MergeDialog({ api, projectId, sources, pair, onClose, onDone, rewritePaper }: {
  api: SourceMgrApi; projectId: string; sources: SourceView[];
  pair: LikelyDuplicate | { a: string; b: string };
  onClose: () => void; onDone: (message: string) => void;
  rewritePaper?: ((run: () => Promise<unknown>) => Promise<void>) | undefined;
}) {
  const t = useT();
  const [a, setA] = useState(pair.a);
  const [b, setB] = useState(pair.b);
  const [keepA, setKeepA] = useState(true);
  const [take, setTake] = useState<Set<string>>(new Set());
  const [reason, setReason] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const sa = sources.find((s) => s.id === a) ?? null;
  const sb = sources.find((s) => s.id === b) ?? null;
  const [keep, gone] = keepA ? [sa, sb] : [sb, sa];
  const offer = useMemo(() => (keep && gone ? FIELDS.filter((k) => !has(keep.fields, k) && has(gone.fields, k)) : []), [keep, gone]);
  const reasons = "reasons" in pair ? pair.reasons : [];
  const submit = async () => {
    if (!keep || !gone) { setProblem(t("srcmgr.mergeChooseTwo")); return; }
    try {
      const run = () => api.merge(projectId, keep, gone, offer.filter((k) => take.has(k)), reason.trim() || null);
      if (rewritePaper) await rewritePaper(run); else await run();
      onDone(t("srcmgr.merged", { gone: titleOf(gone), keep: titleOf(keep) }));
    } catch (e) { setProblem(failureText(e)); }
  };
  const pick = (value: string, set: (v: string) => void, label: string, other: string) => (
    <label className="fo-field"><span>{label}</span>
      <select value={value} onChange={(e) => { set(e.target.value); setTake(new Set()); }}>
        <option value="">{t("srcmgr.chooseSource")}</option>
        {sources.filter((s) => s.id !== other).map((s) => <option key={s.id} value={s.id}>{titleOf(s)}</option>)}
      </select></label>
  );
  return (
    <Dialog title={t("srcmgr.mergeTitle")} onClose={onClose} onSubmit={submit} submit={t("srcmgr.mergeButton")} error={problem}>
      {reasons.length ? <p className="fo-muted">{t("srcmgr.whyOffered", { reasons: formatList(reasons.map((r) => t("srcmgr.reason", { reason: r }))) })}</p> : null}
      <div className="fo-sm-merge">
        {pick(a, setA, t("srcmgr.first"), b)}
        {pick(b, setB, t("srcmgr.second"), a)}
      </div>
      {sa && sb ? (
        <>
          <fieldset className="fo-sm-keep"><legend>{t("srcmgr.whichToKeep")}</legend>
            <label className="fo-check"><input type="radio" name="keep" checked={keepA} onChange={() => { setKeepA(true); setTake(new Set()); }} />{titleOf(sa)}</label>
            <label className="fo-check"><input type="radio" name="keep" checked={!keepA} onChange={() => { setKeepA(false); setTake(new Set()); }} />{titleOf(sb)}</label>
          </fieldset>
          <table className="fo-sm-compare">
            <caption className="fo-muted">{t("srcmgr.compareCaption")}</caption>
            <thead><tr><th scope="col">{t("srcmgr.field")}</th><th scope="col">{t("srcmgr.kept")}</th><th scope="col">{t("srcmgr.mergedAway")}</th><th scope="col">{t("srcmgr.take")}</th></tr></thead>
            <tbody>
              {FIELDS.filter((k) => has(sa.fields, k) || has(sb.fields, k)).map((k) => (
                <tr key={k}>
                  <th scope="row">{t("srcmgr.fieldName", { field: k })}</th>
                  <td>{keep ? show(keep.fields, k) : ""}</td>
                  <td>{gone ? show(gone.fields, k) : ""}</td>
                  <td>{offer.includes(k) ? <input type="checkbox" aria-label={t("srcmgr.takeField", { field: t("srcmgr.fieldName", { field: k }) })} checked={take.has(k)}
                    onChange={(e) => setTake((s) => { const n = new Set(s); if (e.target.checked) n.add(k); else n.delete(k); return n; })} /> : null}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <label className="fo-field"><span>{t("srcmgr.mergeReason")}</span>
            <input value={reason} maxLength={500} onChange={(e) => setReason(e.target.value)} placeholder={t("srcmgr.mergeReasonHint")} /></label>
          <p className="fo-muted"><MergeIcon size={13} aria-hidden="true" /> {t("srcmgr.mergeKeepsBoth")}</p>
        </>
      ) : null}
    </Dialog>
  );
}

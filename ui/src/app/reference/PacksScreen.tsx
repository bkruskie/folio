// Packs: optional reference data the student installs (dictionary packs such as Wiktionary,
// Kiwix ZIM encyclopedias), each with its licence, attribution, version, date and fingerprint.
// Folio never downloads: "Open download page" opens the publisher's page in your browser (refused
// under strict isolation), and "Install from a file" checks the file before anything is recorded.
import { useEffect, useState } from "react";
import { BookOpen, ExternalLink, Library, Package, Trash2, Upload } from "lucide-react";
import type { PacksOverview } from "../../contracts/PacksOverview";
import type { PackView } from "../../contracts/PackView";
import { Dialog } from "../../components/index.tsx";
import type { PackProgress, ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { t, useT } from "../../i18n/index.ts";
import "./reference.css";

export function PacksScreen({ api, projectId, documentId, onClose }: {
  api: ReferenceApi; projectId: string | null; documentId: string | null; onClose: () => void;
}) {
  const t = useT();
  const [o, setO] = useState<PacksOverview | null>(null);
  const [progress, setProgress] = useState<PackProgress | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [removing, setRemoving] = useState<PackView | null>(null);
  const [licence, setLicence] = useState<string | null>(null);

  const load = async () => {
    try { setO(await api.packs(documentId)); } catch (e) { setProblem(failureText(e)); }
  };
  useEffect(() => { void load(); }, [api, documentId]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!api.onPack) return;
    const stop = api.onPack((p) => { setProgress(p); if (p.state !== "checking") void load(); });
    return () => stop();
  }, [api]); // eslint-disable-line react-hooks/exhaustive-deps

  const remove = async (p: PackView) => {
    setRemoving(null);
    try { await api.removePack(p.id); setNotice(t("reference.wasRemoved", { name: p.name })); await load(); } catch (e) { setProblem(failureText(e)); }
  };
  const openPage = async (id: string) => {
    try { await api.openOnline(id, ""); setNotice(t("reference.theDownloadPageOpenedIn")); } catch (e) { setProblem(failureText(e)); }
  };
  const spelling = async (p: PackView, on: boolean) => {
    if (!projectId || !documentId) return;
    try { await api.setSpelling(projectId, documentId, p.id, on); await load(); } catch (e) { setProblem(failureText(e)); }
  };

  return (
    <Dialog title={t("reference.referencePacks")} isOpen onClose={onClose}
      actions={<button type="button" className="fo-secondary" onClick={onClose}>{t("reference.done")}</button>}>
      <div className="fo-refpanel">
        <p className="fo-muted">{t("reference.packsAreOptionalDataYou")}</p>
        <div aria-live="polite">
          {progress ? <p className={progress.state === "refused" ? "fo-ref-problem" : "fo-ref-notice"} role="status">
            {progress.state === "checking" ? t("reference.checkingALargeEncyclopediaCan", { name: progress.name })
              : progress.state === "installed" ? t("reference.wasCheckedAndInstalled", { name: progress.name }) : t("reference.wasNotInstalled", { name: progress.name, progressSummary: progress.summary ?? "" })}
          </p> : null}
          {notice ? <p className="fo-ref-notice" role="status">{notice}</p> : null}
        </div>
        {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
        {api.installDialog ? <div><button type="button" className="fo-primary" onClick={() => { setProgress(null); void api.installDialog!().catch((e) => setProblem(failureText(e))); }}>
          <Upload size={14} aria-hidden="true" />{" "}{t("reference.installFromAFile")}</button></div> : null}

        <section className="fo-ref-section" aria-labelledby="fo-packs-installed">
          <h3 id="fo-packs-installed"><Package size={15} aria-hidden="true" />{" "}{t("reference.installed")}</h3>
          {o?.built_in ? (
            <div className="fo-ref-entry">
              <h4><BookOpen size={14} aria-hidden="true" /> {o.built_in.name} {o.built_in.edition} <span className="fo-ref-tag">{t("reference.builtIn")}</span></h4>
              <p className="fo-ref-attr">{t("reference.licence2", { attribution: o.built_in.attribution, licence: o.built_in.licence })}</p>
              <button type="button" className="fo-quiet" aria-expanded={licence !== null}
                onClick={async () => { if (licence !== null) { setLicence(null); return; } try { setLicence(await api.wordnetLicence()); } catch (e) { setProblem(failureText(e)); } }}>
                {licence !== null ? t("reference.hideTheLicence") : t("reference.showTheLicence")}</button>
              {licence !== null ? <pre className="fo-ref-licence">{licence}</pre> : null}
            </div>
          ) : null}
          {o && o.installed.length === 0 ? <p className="fo-muted">{t("reference.noPacksInstalled")}</p> : null}
          <ul className="fo-ref-list">
            {o?.installed.map((p) => (
              <li key={p.id}>
                <h4>{p.kind === "encyclopedia" ? <Library size={14} aria-hidden="true" /> : <BookOpen size={14} aria-hidden="true" />} {p.name} <span className="fo-muted">{t("reference.version", { version: p.version })}</span></h4>
                {p.problem ? <p className="fo-ref-problem" role="alert">{p.problem}</p> : null}
                <p className="fo-ref-attr">{p.attribution}</p>
                <p className="fo-ref-attr">{t("reference.licence3", { licence: p.licence })}{p.licence_url ? ` (${p.licence_url})` : ""}</p>
                <p className="fo-ref-attr">{t("reference.entries", { count: p.entries })}{p.data_date ? t("reference.dataOf", { data_date: p.data_date }) : ""} {" "}{t("reference.file", { file_name: p.file_name })}</p>
                <p className="fo-ref-attr">{t("reference.fingerprint")}{" "}<span className="fo-ref-mono">{p.fingerprint}</span></p>
                {p.kind === "dictionary" && projectId && documentId ? (
                  <label className="fo-ref-row">
                    <input type="checkbox" checked={p.spelling} onChange={(e) => void spelling(p, e.target.checked)} />
                    {t("reference.acceptThisPackSWords")}
                  </label>
                ) : null}
                {removing?.id === p.id ? (
                  <div className="fo-ref-row" role="group" aria-label={t("reference.remove", { name: p.name })}>
                    <span>{p.kind === "dictionary" ? t("reference.removeItFolioDeletesIts") : t("reference.removeItFolioForgetsIt")}</span>
                    <button type="button" className="fo-secondary" onClick={() => void remove(p)}>{t("reference.remove2")}</button>
                    <button type="button" className="fo-secondary" onClick={() => setRemoving(null)}>{t("reference.keep")}</button>
                  </div>
                ) : <button type="button" className="fo-secondary" onClick={() => setRemoving(p)} aria-label={t("reference.remove3", { name: p.name })}><Trash2 size={14} aria-hidden="true" />{" "}{t("reference.remove4")}</button>}
              </li>
            ))}
          </ul>
        </section>

        <section className="fo-ref-section" aria-labelledby="fo-packs-get">
          <h3 id="fo-packs-get"><ExternalLink size={15} aria-hidden="true" />{" "}{t("reference.whereToGetPacks")}</h3>
          {o?.strict_isolation ? <p className="fo-muted">{t("reference.strictNetworkIsolationIsOn2")}</p> : null}
          <ul className="fo-ref-list">
            {o?.sources.map((s) => (
              <li key={s.id}>
                <h4>{s.name}</h4>
                <p className="fo-muted">{s.description}</p>
                <p className="fo-ref-attr">{t("reference.licence3", { licence: s.licence })}</p>
                <ol>{s.steps.map((x) => <li key={x}>{x}</li>)}</ol>
                <button type="button" className="fo-secondary" disabled={o.strict_isolation} onClick={() => void openPage(s.id)}>
                  <ExternalLink size={14} aria-hidden="true" />{" "}{t("reference.openDownloadPage")}</button>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </Dialog>
  );
}

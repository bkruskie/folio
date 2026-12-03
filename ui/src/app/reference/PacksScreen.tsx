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
import "./reference.css";

export function PacksScreen({ api, projectId, documentId, onClose }: {
  api: ReferenceApi; projectId: string | null; documentId: string | null; onClose: () => void;
}) {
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
    try { await api.removePack(p.id); setNotice(`${p.name} was removed.`); await load(); } catch (e) { setProblem(failureText(e)); }
  };
  const openPage = async (id: string) => {
    try { await api.openOnline(id, ""); setNotice("The download page opened in your browser. Once the file is downloaded, choose Install from a file."); } catch (e) { setProblem(failureText(e)); }
  };
  const spelling = async (p: PackView, on: boolean) => {
    if (!projectId || !documentId) return;
    try { await api.setSpelling(projectId, documentId, p.id, on); await load(); } catch (e) { setProblem(failureText(e)); }
  };

  return (
    <Dialog title="Reference packs" isOpen onClose={onClose}
      actions={<button type="button" className="fo-secondary" onClick={onClose}>Done</button>}>
      <div className="fo-refpanel">
        <p className="fo-muted">Packs are optional data you choose to add. Once installed they work offline. Each keeps its own licence; Folio shows it with every entry.</p>
        <div aria-live="polite">
          {progress ? <p className={progress.state === "refused" ? "fo-ref-problem" : "fo-ref-notice"} role="status">
            {progress.state === "checking" ? `Checking ${progress.name}… (a large encyclopedia can take a few minutes)`
              : progress.state === "installed" ? `${progress.name} was checked and installed.` : `${progress.name} was not installed: ${progress.summary ?? ""}`}
          </p> : null}
          {notice ? <p className="fo-ref-notice" role="status">{notice}</p> : null}
        </div>
        {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
        {api.installDialog ? <div><button type="button" className="fo-primary" onClick={() => { setProgress(null); void api.installDialog!().catch((e) => setProblem(failureText(e))); }}>
          <Upload size={14} aria-hidden="true" /> Install from a file…</button></div> : null}

        <section className="fo-ref-section" aria-labelledby="fo-packs-installed">
          <h3 id="fo-packs-installed"><Package size={15} aria-hidden="true" /> Installed</h3>
          {o?.built_in ? (
            <div className="fo-ref-entry">
              <h4><BookOpen size={14} aria-hidden="true" /> {o.built_in.name} {o.built_in.edition} <span className="fo-ref-tag">built in</span></h4>
              <p className="fo-ref-attr">{o.built_in.attribution} · Licence: {o.built_in.licence}</p>
              <button type="button" className="fo-link" aria-expanded={licence !== null}
                onClick={async () => { if (licence !== null) { setLicence(null); return; } try { setLicence(await api.wordnetLicence()); } catch (e) { setProblem(failureText(e)); } }}>
                {licence !== null ? "Hide the licence" : "Show the licence"}</button>
              {licence !== null ? <pre className="fo-ref-licence">{licence}</pre> : null}
            </div>
          ) : null}
          {o && o.installed.length === 0 ? <p className="fo-muted">No packs installed.</p> : null}
          <ul className="fo-ref-list">
            {o?.installed.map((p) => (
              <li key={p.id}>
                <h4>{p.kind === "encyclopedia" ? <Library size={14} aria-hidden="true" /> : <BookOpen size={14} aria-hidden="true" />} {p.name} <span className="fo-muted">version {p.version}</span></h4>
                {p.problem ? <p className="fo-ref-problem" role="alert">{p.problem}</p> : null}
                <p className="fo-ref-attr">{p.attribution}</p>
                <p className="fo-ref-attr">Licence: {p.licence}{p.licence_url ? ` (${p.licence_url})` : ""}</p>
                <p className="fo-ref-attr">{p.entries.toLocaleString()} entries{p.data_date ? ` · data of ${p.data_date}` : ""} · file {p.file_name}</p>
                <p className="fo-ref-attr">Fingerprint <span className="fo-ref-mono">{p.fingerprint}</span></p>
                {p.kind === "dictionary" && projectId && documentId ? (
                  <label className="fo-ref-row">
                    <input type="checkbox" checked={p.spelling} onChange={(e) => void spelling(p, e.target.checked)} />
                    Accept this pack's words in this paper's spelling check (for recent words and slang your paper uses)
                  </label>
                ) : null}
                {removing?.id === p.id ? (
                  <div className="fo-ref-row" role="group" aria-label={`Remove ${p.name}?`}>
                    <span>{p.kind === "dictionary" ? "Remove it? Folio deletes its copy; your downloaded file stays." : "Remove it? Folio forgets it; the file stays where it is."}</span>
                    <button type="button" className="fo-secondary" onClick={() => void remove(p)}>Remove</button>
                    <button type="button" className="fo-secondary" onClick={() => setRemoving(null)}>Keep</button>
                  </div>
                ) : <button type="button" className="fo-secondary" onClick={() => setRemoving(p)} aria-label={`Remove ${p.name}`}><Trash2 size={14} aria-hidden="true" /> Remove…</button>}
              </li>
            ))}
          </ul>
        </section>

        <section className="fo-ref-section" aria-labelledby="fo-packs-get">
          <h3 id="fo-packs-get"><ExternalLink size={15} aria-hidden="true" /> Where to get packs</h3>
          {o?.strict_isolation ? <p className="fo-muted">Strict network isolation is on: Folio will not open download pages. You can still install a file you already have.</p> : null}
          <ul className="fo-ref-list">
            {o?.sources.map((s) => (
              <li key={s.id}>
                <h4>{s.name}</h4>
                <p className="fo-muted">{s.description}</p>
                <p className="fo-ref-attr">Licence: {s.licence}</p>
                <ol>{s.steps.map((x) => <li key={x}>{x}</li>)}</ol>
                <button type="button" className="fo-secondary" disabled={o.strict_isolation} onClick={() => void openPage(s.id)}>
                  <ExternalLink size={14} aria-hidden="true" /> Open download page</button>
              </li>
            ))}
          </ul>
        </section>
      </div>
    </Dialog>
  );
}

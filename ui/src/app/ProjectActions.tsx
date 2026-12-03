// Library actions for whole projects: save one as a single `.folio` file (optionally sealed with
// a password), open a `.folio` file as a new project or review one without adding it (read-only),
// duplicate, and each project's backups.
// Files are chosen in the system's own dialogs; this window never sees a folder or keeps a
// password after sending it.
import { useEffect, useState } from "react";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { PackagesApi } from "../data/packages.ts";
import { failureText } from "../data/transport.ts";
import { BackupsPanel } from "./BackupsPanel.tsx";
import { t, useT } from "../i18n/index.ts";
import "./packages.css";

export interface ProjectActionsProps {
  projects: ProjectSummary[];
  api: PackagesApi;
  onChanged: () => void;
  onProblem: (text: string) => void;
  onNotice: (text: string) => void;
}

/** A password prompt for a sealed file the core is holding. */
interface Locked { token: string; fileName: string; wrong: boolean }

export function ProjectActions({ projects, api, onChanged, onProblem, onNotice }: ProjectActionsProps) {
  const t = useT();
  const [exporting, setExporting] = useState<string | null>(null);
  const [backupsFor, setBackupsFor] = useState<string | null>(null);
  const [locked, setLocked] = useState<Locked | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    const a = api.onExported((r) => {
      setBusy(null);
      if (r.ok) onNotice(t("library.savedFilesRecordIntact", { file_name: r.file_name, rPackageEncrypted: r.package.encrypted ? ", sealed with your password" : "", entries: r.package.entries, rPackageRecord: r.package.record_intact ? "yes" : "no" }));
      else onProblem(r.summary);
    });
    const b = api.onImported((r) => {
      setBusy(null);
      if (r.ok && r.review) { setLocked(null); onNotice(t("library.reviewingReadOnlyNothingWas", { file_name: r.file_name, name: r.project.name })); onChanged(); return; }
      if (r.ok) { setLocked(null); onNotice(t("library.openedAs", { file_name: r.file_name, name: r.project.name })); onChanged(); return; }
      if (r.password && r.token) { setLocked({ token: r.token, fileName: r.file_name ?? "This file", wrong: r.password === "wrong" }); return; }
      setLocked(null);
      onProblem(r.summary);
    });
    return () => { a(); b(); };
  }, [api, onChanged, onNotice, onProblem]);

  const active = projects.filter((p) => p.status === "active");
  const duplicate = async (p: ProjectSummary) => {
    try {
      const r = await api.duplicate(p);
      onNotice(t("library.madeAFullCopyWith", { name: r.project.name }));
      onChanged();
    } catch (e) { onProblem(failureText(e)); }
  };

  return (
    <section className="fo-pkg" aria-label={t("library.filesAndBackups")}>
      <div className="fo-label">{t("library.filesAndBackups")}</div>
      {api.canUseFiles ? (
        <button className="fo-link" onClick={() => { setBusy("open"); api.openPackage().catch((e) => { setBusy(null); onProblem(failureText(e)); }); }}>
          {t("library.openAFolioFile")}
        </button>
      ) : null}
      {api.canUseFiles && api.reviewPackage ? (
        <button className="fo-link" onClick={() => { setBusy("open"); api.reviewPackage!().catch((e) => { setBusy(null); onProblem(failureText(e)); }); }}>
          {t("library.reviewAFolioFileRead")}
        </button>
      ) : <p className="fo-muted">{t("library.savingAndOpeningProjectFiles")}</p>}
      {busy === "open" ? <p className="fo-muted" role="status">{t("library.checkingTheFile")}</p> : null}
      {locked ? (
        <UnlockForm locked={locked}
          onSubmit={(pw) => { setBusy("open"); api.unlock(locked.token, pw).catch((e) => { setBusy(null); onProblem(failureText(e)); }); }}
          onCancel={() => { setLocked(null); void api.cancelUnlock(); }} />
      ) : null}
      <ul className="fo-list">
        {active.map((p) => (
          <li key={p.id} className="fo-pkg-row">
            <div className="fo-pkg-name">{p.name}</div>
            <div className="fo-pkg-actions">
              {api.canUseFiles ? <button className="fo-link" aria-expanded={exporting === p.id} onClick={() => setExporting(exporting === p.id ? null : p.id)}>{t("library.saveAsFolio")}</button> : null}
              <button className="fo-link" onClick={() => void duplicate(p)}>{t("library.duplicate")}</button>
              <button className="fo-link" aria-expanded={backupsFor === p.id} onClick={() => setBackupsFor(backupsFor === p.id ? null : p.id)}>{t("library.backups")}</button>
            </div>
            {exporting === p.id ? (
              <ExportForm name={p.name} busy={busy === p.id} onCancel={() => setExporting(null)}
                onSubmit={(pw) => {
                  setBusy(p.id);
                  setExporting(null);
                  api.exportProject(p.id, pw).catch((e) => { setBusy(null); onProblem(failureText(e)); });
                }} />
            ) : null}
            {busy === p.id ? <p className="fo-muted" role="status">{t("library.saving", { name: p.name })}</p> : null}
            {backupsFor === p.id ? <BackupsPanel project={p} api={api} onChanged={onChanged} onProblem={onProblem} onNotice={onNotice} /> : null}
          </li>
        ))}
      </ul>
    </section>
  );
}

/** Choose whether to seal the file. The password is typed twice and sent once, then forgotten. */
export function ExportForm({ name, busy, onSubmit, onCancel }: {
  name: string; busy: boolean; onSubmit: (password: string | null) => void; onCancel: () => void;
}) {
  const t = useT();
  const [seal, setSeal] = useState(false);
  const [pw, setPw] = useState("");
  const [again, setAgain] = useState("");
  const mismatch = seal && again.length > 0 && pw !== again;
  const ready = !busy && (!seal || (pw.length >= 8 && pw === again));
  return (
    <form className="fo-pkg-form" aria-label={t("library.saveAsAFolioFile", { name })}
      onSubmit={(e) => { e.preventDefault(); if (!ready) return; const p = seal ? pw : null; setPw(""); setAgain(""); onSubmit(p); }}>
      <p className="fo-muted">{t("library.oneFileWithEverythingThe")}</p>
      <label className="fo-check">
        <input type="checkbox" checked={seal} onChange={(e) => { setSeal(e.target.checked); setPw(""); setAgain(""); }} />
        <span>{t("library.protectItWithAPassword")}</span>
      </label>
      {seal ? (
        <>
          <label className="fo-muted" htmlFor="fo-pkg-pw">{t("library.passwordAtLeast8Characters")}</label>
          <input id="fo-pkg-pw" type="password" autoComplete="new-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
          <label className="fo-muted" htmlFor="fo-pkg-pw2">{t("library.typeItAgain")}</label>
          <input id="fo-pkg-pw2" type="password" autoComplete="new-password" value={again} maxLength={1024} onChange={(e) => setAgain(e.target.value)}
            aria-invalid={mismatch || undefined} aria-describedby="fo-pkg-pw-note" />
          <p id="fo-pkg-pw-note" className="fo-muted">{mismatch ? t("library.theTwoPasswordsAreDifferent") : t("library.withoutItNobodyCanOpen")}</p>
        </>
      ) : null}
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!ready}>{t("library.chooseWhereToSave")}</button>
        <button type="button" className="fo-link" onClick={onCancel}>{t("library.cancel")}</button>
      </div>
    </form>
  );
}

function UnlockForm({ locked, onSubmit, onCancel }: { locked: Locked; onSubmit: (pw: string) => void; onCancel: () => void }) {
  const t = useT();
  const [pw, setPw] = useState("");
  return (
    <form className="fo-pkg-form" aria-label={t("library.passwordForASealedFolio")}
      onSubmit={(e) => { e.preventDefault(); if (!pw) return; const p = pw; setPw(""); onSubmit(p); }}>
      <p className="fo-muted">{t("library.isSealedWithAPassword", { fileName: locked.fileName })}</p>
      {locked.wrong ? <p role="alert" className="fo-warn">{t("library.thatPasswordDoesNotOpen")}</p> : null}
      <label className="fo-muted" htmlFor="fo-unlock-pw">{t("library.password")}</label>
      <input id="fo-unlock-pw" type="password" autoComplete="current-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!pw}>{t("library.open")}</button>
        <button type="button" className="fo-link" onClick={onCancel}>{t("library.cancel")}</button>
      </div>
    </form>
  );
}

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
  const [exporting, setExporting] = useState<string | null>(null);
  const [backupsFor, setBackupsFor] = useState<string | null>(null);
  const [locked, setLocked] = useState<Locked | null>(null);
  const [busy, setBusy] = useState<string | null>(null);

  useEffect(() => {
    const a = api.onExported((r) => {
      setBusy(null);
      if (r.ok) onNotice(`Saved ${r.file_name}${r.package.encrypted ? ", sealed with your password" : ""}. ${r.package.entries} files, record intact: ${r.package.record_intact ? "yes" : "no"}.`);
      else onProblem(r.summary);
    });
    const b = api.onImported((r) => {
      setBusy(null);
      if (r.ok && r.review) { setLocked(null); onNotice(`Reviewing ${r.file_name} (“${r.project.name}”), read-only: nothing was added to your projects, and Folio's copy goes when you close it.`); onChanged(); return; }
      if (r.ok) { setLocked(null); onNotice(`Opened ${r.file_name} as “${r.project.name}”.`); onChanged(); return; }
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
      onNotice(`Made “${r.project.name}”, a full copy with its own record.`);
      onChanged();
    } catch (e) { onProblem(failureText(e)); }
  };

  return (
    <section className="fo-pkg" aria-label="Files and backups">
      <div className="fo-label">Files and backups</div>
      {api.canUseFiles ? (
        <button className="fo-link" onClick={() => { setBusy("open"); api.openPackage().catch((e) => { setBusy(null); onProblem(failureText(e)); }); }}>
          Open a .folio file…
        </button>
      ) : null}
      {api.canUseFiles && api.reviewPackage ? (
        <button className="fo-link" onClick={() => { setBusy("open"); api.reviewPackage!().catch((e) => { setBusy(null); onProblem(failureText(e)); }); }}>
          Review a .folio file (read-only)…
        </button>
      ) : <p className="fo-muted">Saving and opening project files needs the Folio desktop app.</p>}
      {busy === "open" ? <p className="fo-muted" role="status">Checking the file…</p> : null}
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
              {api.canUseFiles ? <button className="fo-link" aria-expanded={exporting === p.id} onClick={() => setExporting(exporting === p.id ? null : p.id)}>Save as .folio…</button> : null}
              <button className="fo-link" onClick={() => void duplicate(p)}>Duplicate</button>
              <button className="fo-link" aria-expanded={backupsFor === p.id} onClick={() => setBackupsFor(backupsFor === p.id ? null : p.id)}>Backups</button>
            </div>
            {exporting === p.id ? (
              <ExportForm name={p.name} busy={busy === p.id} onCancel={() => setExporting(null)}
                onSubmit={(pw) => {
                  setBusy(p.id);
                  setExporting(null);
                  api.exportProject(p.id, pw).catch((e) => { setBusy(null); onProblem(failureText(e)); });
                }} />
            ) : null}
            {busy === p.id ? <p className="fo-muted" role="status">Saving “{p.name}”…</p> : null}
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
  const [seal, setSeal] = useState(false);
  const [pw, setPw] = useState("");
  const [again, setAgain] = useState("");
  const mismatch = seal && again.length > 0 && pw !== again;
  const ready = !busy && (!seal || (pw.length >= 8 && pw === again));
  return (
    <form className="fo-pkg-form" aria-label={`Save ${name} as a Folio file`}
      onSubmit={(e) => { e.preventDefault(); if (!ready) return; const p = seal ? pw : null; setPw(""); setAgain(""); onSubmit(p); }}>
      <p className="fo-muted">One file with everything: the record, every source file and its text. You choose where it goes next.</p>
      <label className="fo-check">
        <input type="checkbox" checked={seal} onChange={(e) => { setSeal(e.target.checked); setPw(""); setAgain(""); }} />
        <span>Protect it with a password</span>
      </label>
      {seal ? (
        <>
          <label className="fo-muted" htmlFor="fo-pkg-pw">Password (at least 8 characters)</label>
          <input id="fo-pkg-pw" type="password" autoComplete="new-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
          <label className="fo-muted" htmlFor="fo-pkg-pw2">Type it again</label>
          <input id="fo-pkg-pw2" type="password" autoComplete="new-password" value={again} maxLength={1024} onChange={(e) => setAgain(e.target.value)}
            aria-invalid={mismatch || undefined} aria-describedby="fo-pkg-pw-note" />
          <p id="fo-pkg-pw-note" className="fo-muted">{mismatch ? "The two passwords are different." : "Without it nobody can open the file, Folio included. It is not stored anywhere."}</p>
        </>
      ) : null}
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!ready}>Choose where to save…</button>
        <button type="button" className="fo-link" onClick={onCancel}>Cancel</button>
      </div>
    </form>
  );
}

function UnlockForm({ locked, onSubmit, onCancel }: { locked: Locked; onSubmit: (pw: string) => void; onCancel: () => void }) {
  const [pw, setPw] = useState("");
  return (
    <form className="fo-pkg-form" aria-label="Password for a sealed Folio file"
      onSubmit={(e) => { e.preventDefault(); if (!pw) return; const p = pw; setPw(""); onSubmit(p); }}>
      <p className="fo-muted">{locked.fileName} is sealed with a password.</p>
      {locked.wrong ? <p role="alert" className="fo-warn">That password does not open it. Nothing was changed.</p> : null}
      <label className="fo-muted" htmlFor="fo-unlock-pw">Password</label>
      <input id="fo-unlock-pw" type="password" autoComplete="current-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!pw}>Open</button>
        <button type="button" className="fo-link" onClick={onCancel}>Cancel</button>
      </div>
    </form>
  );
}

// A project's automatic backups: the schedule (for every project), the backups kept, a check of
// each one, and restoring one as a new project beside the live one (never over it).
import { useCallback, useEffect, useState } from "react";
import type { BackupEntry } from "../contracts/BackupEntry";
import type { BackupSettings } from "../contracts/BackupSettings";
import type { ProjectSummary } from "../contracts/ProjectSummary";
import type { PackagesApi } from "../data/packages.ts";
import { failureText } from "../data/transport.ts";

export interface BackupsPanelProps {
  project: ProjectSummary;
  api: PackagesApi;
  onChanged: () => void;
  onProblem: (text: string) => void;
  onNotice: (text: string) => void;
}

const when = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
const size = (b: number) => b < 1024 * 1024 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / (1024 * 1024)).toFixed(1)} MB`;

export function BackupsPanel({ project, api, onChanged, onProblem, onNotice }: BackupsPanelProps) {
  const [list, setList] = useState<BackupEntry[] | null>(null);
  const [settings, setSettings] = useState<BackupSettings | null>(null);
  const [checked, setChecked] = useState<Record<string, string>>({});
  const [working, setWorking] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      const [l, s] = await Promise.all([api.backups(project.id), api.settings()]);
      setList(l);
      setSettings(s);
    } catch (e) { onProblem(failureText(e)); }
  }, [api, project.id, onProblem]);

  useEffect(() => { void load(); }, [load]);
  useEffect(() => {
    const stop = api.onBackup((r) => {
      setWorking(null);
      if (!r.ok) { onProblem(r.summary); return; }
      if (r.action === "backup") onNotice(`Backed up “${project.name}”.`);
      else { onNotice(`Restored as “${r.project.name}”. Your current project was not changed.`); onChanged(); }
      void load();
    });
    return () => stop();
  }, [api, load, onChanged, onNotice, onProblem, project.name]);

  const verify = async (b: BackupEntry) => {
    setChecked((c) => ({ ...c, [b.file]: "Checking…" }));
    try {
      const v = await api.verify(project.id, b.file);
      setChecked((c) => ({ ...c, [b.file]: v.ok ? `Verified: every file matches and the record is intact (${v.events ?? 0} events).` : `Failed: ${v.reason ?? "unknown reason"}` }));
    } catch (e) { setChecked((c) => ({ ...c, [b.file]: failureText(e) })); }
  };

  return (
    <div className="fo-backups" aria-label={`Backups of ${project.name}`}>
      {settings ? <ScheduleForm settings={settings} onSave={async (next) => {
        try { setSettings(await api.saveSettings(settings, next)); onNotice("Backup schedule saved."); } catch (e) { onProblem(failureText(e)); void load(); }
      }} /> : null}
      <div className="fo-pkg-actions">
        <button className="fo-link" disabled={working !== null} onClick={() => {
          setWorking("now");
          api.backUpNow(project.id).catch((e) => { setWorking(null); onProblem(failureText(e)); });
        }}>Back up now</button>
        {working ? <span className="fo-muted" role="status">Working…</span> : null}
      </div>
      {list === null ? null : list.length === 0 ? <p className="fo-muted">No backups yet.</p> : (
        <ul className="fo-list">
          {list.map((b) => (
            <li key={b.file} className="fo-backup">
              <span>{when(b.created_at)}</span>
              <span className="fo-muted">{size(b.bytes)}</span>
              <span className="fo-pkg-actions">
                <button className="fo-link" onClick={() => void verify(b)}>Check</button>
                <button className="fo-link" disabled={working !== null} onClick={() => {
                  setWorking(b.file);
                  api.restore(project.id, b.file).catch((e) => { setWorking(null); onProblem(failureText(e)); });
                }}>Restore as a new project</button>
              </span>
              {checked[b.file] ? <span className="fo-muted" role="status">{checked[b.file]}</span> : null}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

function ScheduleForm({ settings, onSave }: { settings: BackupSettings; onSave: (n: { enabled: boolean; interval_hours: number; keep: number }) => Promise<void> }) {
  const [enabled, setEnabled] = useState(settings.enabled);
  const [hours, setHours] = useState(String(settings.interval_hours));
  const [keep, setKeep] = useState(String(settings.keep));
  // Resync only when the stored settings actually change (a reload of the same revision must not
  // wipe what the student is typing).
  useEffect(() => { setEnabled(settings.enabled); setHours(String(settings.interval_hours)); setKeep(String(settings.keep)); },
    [settings.revision]);
  const h = Number(hours), k = Number(keep);
  const valid = Number.isInteger(h) && h >= 1 && h <= 720 && Number.isInteger(k) && k >= 1 && k <= 100;
  const changed = enabled !== settings.enabled || h !== settings.interval_hours || k !== settings.keep;
  return (
    <form className="fo-pkg-form" aria-label="Automatic backups" onSubmit={(e) => { e.preventDefault(); if (valid) void onSave({ enabled, interval_hours: h, keep: k }); }}>
      <label className="fo-check">
        <input type="checkbox" checked={enabled} onChange={(e) => setEnabled(e.target.checked)} />
        <span>Back up projects automatically (all projects)</span>
      </label>
      <label className="fo-muted" htmlFor="fo-bk-hours">Hours between backups of a changed project</label>
      <input id="fo-bk-hours" inputMode="numeric" value={hours} onChange={(e) => setHours(e.target.value)} disabled={!enabled} />
      <label className="fo-muted" htmlFor="fo-bk-keep">Backups kept per project</label>
      <input id="fo-bk-keep" inputMode="numeric" value={keep} onChange={(e) => setKeep(e.target.value)} />
      {!valid ? <p className="fo-warn" role="alert">Use 1 to 720 hours and keep 1 to 100 backups.</p> : null}
      <p className="fo-muted">Backups stay on this computer, in Folio's own folder, and are not password-protected.</p>
      <button type="submit" className="fo-primary" disabled={!valid || !changed}>Save schedule</button>
    </form>
  );
}

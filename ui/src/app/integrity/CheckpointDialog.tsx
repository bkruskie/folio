// "Checkpoint for my instructor" (audit 2026-12, O3): the record's fingerprint now, shown large
// and copyable, with what it is for in plain words. Making one is recorded (`record.checkpointed`).
// Later the instructor enters it in review mode ("Earlier fingerprint"): if this project still
// continues from it, everything up to it is exactly the record that existed when it was made.
import { useCallback, useEffect, useId, useState } from "react";
import { Copy, Stamp } from "lucide-react";
import type { Checkpoint, CheckpointMade, IntegrityApi } from "../../data/integrity.ts";
import { grouped } from "../../data/integrity.ts";
import { failureText } from "../../data/transport.ts";
import { Button, Dialog } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import { t, useT } from "../../i18n/index.ts";
import "./integrity.css";

function when(tx: number): string {
  return new Date(tx).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function CheckpointDialog({ api, projectId, onClose, readOnly }: {
  api: IntegrityApi; projectId: string; onClose: () => void;
  /** Review mode: checkpoints are listed but none can be made. */
  readOnly?: boolean;
}) {
  const t = useT();
  const [made, setMade] = useState<CheckpointMade | null>(null);
  const [list, setList] = useState<Checkpoint[] | null>(null);
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const noteId = useId();
  const load = useCallback(() => { api.checkpoints().then(setList, () => setList([])); }, [api]);
  useEffect(load, [load]);
  const make = async () => {
    setBusy(true); setProblem(null);
    try {
      const m = await api.checkpoint(projectId, note.trim() || undefined);
      setMade(m);
      announce(t("integrity.checkpointMadeItsFingerprintIs"));
      load();
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  const copy = async () => {
    if (!made) return;
    try { await navigator.clipboard.writeText(made.fingerprint); announce(t("integrity.fingerprintCopied")); }
    catch { setProblem(t("integrity.copyingIsNotAvailableHere")); }
  };
  return (
    <Dialog title={readOnly ? t("integrity.checkpointsInThisProject") : t("integrity.checkpointForMyInstructor")} isOpen onClose={onClose}
      actions={<>
        <Button onPress={onClose}>{t("integrity.close")}</Button>
        {!made && !readOnly ? <Button variant="primary" onPress={() => void make()} isPending={busy}>{t("integrity.makeACheckpoint")}</Button> : null}
      </>}>
      <div className="fo-checkpoint">
        {made ? (
          <>
            <p><strong>{t("integrity.handThisToYourInstructor")}</strong>{" "}{t("integrity.laterTheyCanCheckThe")}</p>
            <p className="fo-checkpoint-fp" aria-label={t("integrity.recordFingerprint")}>{grouped(made.fingerprint)}</p>
            <div className="fo-checkpoint-row">
              <Button onPress={() => void copy()}><Copy size={14} aria-hidden="true" />{" "}{t("integrity.copyFingerprint")}</Button>
              <span className="fo-muted">{t("integrity.coversTheRecordSFirst", { events: made.events })}</span>
            </div>
            <p className="fo-muted">
              {t("integrity.pasteItIntoYourCourse")}
            </p>
          </>
        ) : (
          <>
            {readOnly ? <p>
              {t("integrity.aCheckpointIsTheProject")}
            </p> : null}
            {readOnly ? null : <p>
              {t("integrity.aCheckpointIsYourProject")}
            </p>}
            {readOnly ? <p className="fo-muted">{t("integrity.thisProjectIsOpenFor")}</p> : (
              <div className="fo-checkpoint-row">
                <label htmlFor={noteId}>{t("integrity.whereItGoesOptional")}</label>
                <input id={noteId} value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} placeholder={t("integrity.eGHandedInWith")} />
              </div>
            )}
          </>
        )}
        {problem ? <p className="fo-capture-problem" role="alert">{problem}</p> : null}
        {list && list.length ? (
          <section aria-label={t("integrity.checkpointsMadeInThisProject")}>
            <h3 className="fo-label">{t("integrity.checkpointsMadeInThisProject")}</h3>
            <ul className="fo-checkpoint-list">
              {list.map((c) => (
                <li key={`${c.at}-${c.fingerprint}`}>
                  {when(c.at)} · <code>{c.fingerprint.slice(0, 16)}…</code> {" "}{t("integrity.event", { events: c.events })}
                  {c.note ? ` · “${c.note}”` : ""}
                  {c.still_in_record ? null : <strong>{" "}{t("integrity.notInThisRecordAny")}</strong>}
                </li>
              ))}
            </ul>
          </section>
        ) : null}
        {made || readOnly ? null : <p className="fo-muted"><Stamp size={14} aria-hidden="true" />{" "}{t("integrity.nothingAboutYourPaperS")}</p>}
      </div>
    </Dialog>
  );
}

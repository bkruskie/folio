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
import "./integrity.css";

function when(t: number): string {
  return new Date(t).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function CheckpointDialog({ api, projectId, onClose, readOnly }: {
  api: IntegrityApi; projectId: string; onClose: () => void;
  /** Review mode: checkpoints are listed but none can be made. */
  readOnly?: boolean;
}) {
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
      announce("Checkpoint made. Its fingerprint is shown; copy it and hand it to your instructor.");
      load();
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  const copy = async () => {
    if (!made) return;
    try { await navigator.clipboard.writeText(made.fingerprint); announce("Fingerprint copied."); }
    catch { setProblem("Copying is not available here: select the fingerprint and copy it."); }
  };
  return (
    <Dialog title={readOnly ? "Checkpoints in this project" : "Checkpoint for my instructor"} isOpen onClose={onClose}
      actions={<>
        <Button onPress={onClose}>Close</Button>
        {!made && !readOnly ? <Button variant="primary" onPress={() => void make()} isPending={busy}>Make a checkpoint</Button> : null}
      </>}>
      <div className="fo-checkpoint">
        {made ? (
          <>
            <p><strong>Hand this to your instructor;</strong> later they can check the project still continues from it.</p>
            <p className="fo-checkpoint-fp" aria-label="Record fingerprint">{grouped(made.fingerprint)}</p>
            <div className="fo-checkpoint-row">
              <Button onPress={() => void copy()}><Copy size={14} aria-hidden="true" /> Copy fingerprint</Button>
              <span className="fo-muted">Covers the record's first {made.events} events.</span>
            </div>
            <p className="fo-muted">
              Paste it into your course page, an email to your instructor, or the first page of a draft you hand in —
              anywhere that keeps it outside this computer. Your instructor opens the project for review in Folio and
              enters it under “Earlier fingerprint”. If it is found, everything up to it is exactly what was recorded
              today; a record changed or rebuilt before this point cannot contain it. Your work after it is checked
              as usual. Making a checkpoint is itself recorded.
            </p>
          </>
        ) : (
          <>
            {readOnly ? <p>
              A checkpoint is the project record's fingerprint at a moment the student chose: 64 characters that change
              if anything recorded up to then is changed. Enter one the student handed you under “Earlier fingerprint”
              to check the project still continues from it.
            </p> : null}
            {readOnly ? null : <p>
              A checkpoint is your project record's fingerprint right now: 64 characters that change if anything
              recorded so far is changed. Hand it to your instructor at milestones (a proposal, a first draft); later
              they can check the project still continues from it.
            </p>}
            {readOnly ? <p className="fo-muted">This project is open for review: no checkpoint can be made here.</p> : (
              <div className="fo-checkpoint-row">
                <label htmlFor={noteId}>Where it goes (optional)</label>
                <input id={noteId} value={note} maxLength={200} onChange={(e) => setNote(e.target.value)} placeholder="e.g. handed in with draft 1" />
              </div>
            )}
          </>
        )}
        {problem ? <p className="fo-capture-problem" role="alert">{problem}</p> : null}
        {list && list.length ? (
          <section aria-label="Checkpoints made in this project">
            <h3 className="fo-label">Checkpoints made in this project</h3>
            <ul className="fo-checkpoint-list">
              {list.map((c) => (
                <li key={`${c.at}-${c.fingerprint}`}>
                  {when(c.at)} · <code>{c.fingerprint.slice(0, 16)}…</code> · event {c.events}
                  {c.note ? ` · “${c.note}”` : ""}
                  {c.still_in_record ? null : <strong> · not in this record any more</strong>}
                </li>
              ))}
            </ul>
          </section>
        ) : null}
        {made || readOnly ? null : <p className="fo-muted"><Stamp size={14} aria-hidden="true" /> Nothing about your paper's words leaves this computer; only the fingerprint is shown.</p>}
      </div>
    </Dialog>
  );
}

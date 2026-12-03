// Receiving a project from a group member (ADR-0059): pick the file, then see — before anything
// is added — who passed it on and with what note, whether their signature verified, the key to
// compare with them, who held it since you had it, and what changed, per person and per passage.
// Continue from it, open it as a separate copy, or leave it.
import { useEffect, useState } from "react";
import { FolderInput, GitMerge, KeyRound, ShieldAlert, ShieldCheck } from "lucide-react";
import type { HandoffInspection } from "../../contracts/HandoffInspection";
import type { MergeDecision } from "../../contracts/MergeDecision";
import type { MergePlan } from "../../contracts/MergePlan";
import type { PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import { Button, Dialog } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import { ContributionTable, handoffWords, when } from "./GroupDialog.tsx";
import { keyChangeWords } from "./GroupKeys.tsx";
import { MergeView } from "./MergeView.tsx";
import "./people.css";

/** The link in the project library. */
export function ReceiveButton({ api, onProblem }: { api: PeopleApi; onProblem: (t: string) => void }) {
  if (!api.canUseFiles) return null;
  return (
    <button className="fo-link fo-people-receive" onClick={() => { announce("Checking the file…"); api.receive().catch((e) => onProblem(failureText(e))); }}>
      <FolderInput size={14} aria-hidden="true" /> Receive a project from a group member…
    </button>
  );
}

const CHANGE_WORD: Record<string, string> = { created: "wrote", edited: "changed", moved: "moved", split: "split", merged: "joined", deleted: "deleted" };

/** Always mounted: shows the inspection when a file was looked at, and the outcome. */
export function ReceiveHandoff({ api, onChanged, onNotice, onProblem }: {
  api: PeopleApi; onChanged: () => void; onNotice: (t: string) => void; onProblem: (t: string) => void;
}) {
  const [inspection, setInspection] = useState<HandoffInspection | null>(null);
  const [locked, setLocked] = useState<{ token: string; fileName: string; wrong: boolean } | null>(null);
  const [pw, setPw] = useState("");
  const [busy, setBusy] = useState(false);
  const [plan, setPlan] = useState<MergePlan | null>(null);

  useEffect(() => {
    const a = api.onInspected((r) => {
      setBusy(false);
      if (r.ok) { setLocked(null); setInspection(r.inspection); return; }
      if (r.password && r.token) { setLocked({ token: r.token, fileName: r.file_name ?? "This file", wrong: r.password === "wrong" }); return; }
      setLocked(null); onProblem(r.summary);
    });
    const b = api.onReceived((r) => {
      setBusy(false);
      if (!r.ok) { onProblem(r.summary); return; }
      const t = r.separate ? "Opened as a separate copy beside yours. Nothing in your copy changed." : "You hold the project now: it is open, and the hand-off is in the record.";
      onNotice(t); announce(t); setInspection(null); onChanged();
    });
    return () => { a(); b(); };
  }, [api, onChanged, onNotice, onProblem]);

  const close = () => { setInspection(null); setPlan(null); void api.cancel(); };
  const openMerge = async () => {
    if (!inspection) return;
    setBusy(true);
    try { setPlan(await api.mergePlan(inspection.token)); } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const combine = async (decisions: MergeDecision[]) => {
    if (!plan) return;
    setBusy(true);
    try {
      await api.merge(plan.token, decisions);
      const t = `Combined ${plan.from_name}'s copy with yours: both records are kept, and your ${decisions.length} choice${decisions.length === 1 ? " is" : "s are"} in the record.`;
      onNotice(t); announce(t); setPlan(null); setInspection(null); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const decide = (separate: boolean) => {
    if (!inspection) return;
    setBusy(true);
    api.decide(inspection.token, separate).catch((e) => { setBusy(false); onProblem(failureText(e)); });
  };
  const i = inspection;
  return (
    <>
      <Dialog title="Password for a sealed hand-off" isOpen={!!locked} onClose={() => { setLocked(null); setPw(""); void api.cancel(); }}
        actions={<Button variant="primary" disabledReason={pw ? undefined : "Type the password they gave you."}
          onPress={() => { if (!locked) return; const p = pw; setPw(""); setBusy(true); api.unlock(locked.token, p).catch((e) => { setBusy(false); onProblem(failureText(e)); }); }}>Open</Button>}>
        <p className="fo-muted">{locked?.fileName} is sealed with a password.</p>
        {locked?.wrong ? <p role="alert" className="fo-warn">That password does not open it. Nothing was changed.</p> : null}
        <label className="fo-muted" htmlFor="fo-recv-pw">Password</label>
        <input id="fo-recv-pw" type="password" autoComplete="current-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
      </Dialog>
      {plan ? <MergeView plan={plan} isOpen busy={busy} onCombine={(d) => void combine(d)} onCancel={() => setPlan(null)} /> : null}
      <Dialog title={i ? `${i.handoff.from_name || "A member"} passed you “${i.project_name}”` : "Hand-off"} isOpen={!!i && !plan} onClose={close}
        {...(i && i.continuity === "concurrent" ? { caution: "Both copies changed" } : {})}
        actions={i ? <>
          <Button onPress={close}>Not now</Button>
          {i.continuity !== "already_have" ? <Button onPress={() => decide(true)} isPending={busy}>Open as a separate copy</Button> : null}
          {i.can_merge ? <Button variant="primary" onPress={() => void openMerge()} isPending={busy}><GitMerge size={14} aria-hidden="true" /> Combine the copies…</Button> : null}
          {i.can_continue ? <Button variant="primary" onPress={() => decide(false)} isPending={busy}>Continue from it</Button> : null}
        </> : null}>
        {i ? (
          // Focusable, so keyboard users can scroll a long list of changes (the body scrolls).
          <div className="fo-people" tabIndex={0} role="group" aria-label="What this hand-off holds">
            <p className={i.signature_verified ? "fo-people-ok" : "fo-warn"}>
              {i.signature_verified ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}{" "}
              {i.signature_verified ? "Signed by the sender's key, over the whole record up to the hand-off. Nothing was changed after it was signed." : "The signature did not verify."}
            </p>
            <p>Sender's key: <span className="fo-people-fp">{i.sender_fingerprint}</span>
              {i.first_contact ? <> — <strong>the first time this computer sees it.</strong> Compare it with what {i.handoff.from_name || "they"} see{i.handoff.from_name ? "s" : ""} under Group on their computer before you rely on it.</> : <> — the key this computer knows for them.</>}</p>
            {i.handoff.note ? <blockquote className="fo-people-note">“{i.handoff.note}”</blockquote> : <p className="fo-muted">No note.</p>}
            <p className="fo-muted">Passed on {when(i.handoff.at)} as {i.file_name}.</p>
            <p role={i.can_continue ? undefined : "alert"} className={i.can_continue ? undefined : "fo-warn"}>{i.explanation}</p>
            {i.you_last_had_it != null ? <p className="fo-muted">You last had it on {when(i.you_last_had_it)}.</p> : null}

            {i.key_changes.length ? (<section aria-labelledby="fo-recv-keys">
              <h3 id="fo-recv-keys" className="fo-label"><KeyRound size={14} aria-hidden="true" /> Key changes</h3>
              <ul className="fo-people-list">{i.key_changes.map((k) => (
                <li key={k.id} className={k.kind === "replaced" && !k.confirmed_by ? "fo-warn" : undefined}>{keyChangeWords(k)}
                  {k.kind === "replaced" && !k.confirmed_by ? <> Compare <span className="fo-people-fp">{k.new_fingerprint}</span> with {k.name} in person, then confirm it under Group.</> : null}
                </li>))}
              </ul>
            </section>) : null}

            {i.held_by.length ? (<section aria-labelledby="fo-recv-held">
              <h3 id="fo-recv-held" className="fo-label">Who held it since</h3>
              <ol className="fo-people-list">{i.held_by.map((h) => <li key={h.id}>{handoffWords(h)}{h.note ? <span className="fo-muted"> — “{h.note}”</span> : null}</li>)}</ol>
            </section>) : null}

            <section aria-labelledby="fo-recv-who">
              <h3 id="fo-recv-who" className="fo-label">What changed {i.since_event ? "since you had it" : ""} ({i.events_new} recorded actions)</h3>
              <ContributionTable people={i.by_person} caption="Per person, counted from the record." />
            </section>

            <section aria-labelledby="fo-recv-passages">
              <h3 id="fo-recv-passages" className="fo-label">Passages of the paper</h3>
              {i.passages.length === 0 ? <p className="fo-muted">No passage changed.</p> : (
                <ul className="fo-people-passages">
                  {i.passages.slice(0, 60).map((p) => (
                    <li key={p.segment_id}>
                      <div className="fo-muted">{p.document_title || "Paper"} · {[...new Map(p.changes.map((s) => [`${s.name}:${s.change}`, s])).values()].map((s) => `${s.name} ${CHANGE_WORD[s.change] ?? s.change} it`).join(", ")}</div>
                      {p.before != null && p.before !== p.now ? <div><span className="fo-tag">When you had it</span> <span className="fo-people-before">{p.before || "(empty)"}</span></div> : null}
                      <div><span className="fo-tag">{p.now == null ? "Deleted" : p.before == null ? "New to you" : "Now"}</span> {p.now ?? ""}</div>
                    </li>
                  ))}
                  {i.passages.length > 60 ? <li className="fo-muted">… and {i.passages.length - 60} more passages.</li> : null}
                </ul>
              )}
            </section>
          </div>
        ) : null}
      </Dialog>
    </>
  );
}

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
import { t, useT } from "../../i18n/index.ts";
import "./people.css";

/** The link in the project library. */
export function ReceiveButton({ api, onProblem }: { api: PeopleApi; onProblem: (tx: string) => void }) {
  const t = useT();
  if (!api.canUseFiles) return null;
  return (
    <button className="fo-link fo-people-receive" onClick={() => { announce(t("people.checkingTheFile")); api.receive().catch((e) => onProblem(failureText(e))); }}>
      <FolderInput size={14} aria-hidden="true" />{" "}{t("people.receiveAProjectFromA")}
    </button>
  );
}

const CHANGE_WORD: Record<string, string> = { created: "wrote", edited: "changed", moved: "moved", split: "split", merged: "joined", deleted: "deleted" };

/** Always mounted: shows the inspection when a file was looked at, and the outcome. */
export function ReceiveHandoff({ api, onChanged, onNotice, onProblem }: {
  api: PeopleApi; onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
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
      const tx = r.separate ? "Opened as a separate copy beside yours. Nothing in your copy changed." : "You hold the project now: it is open, and the hand-off is in the record.";
      onNotice(tx); announce(tx); setInspection(null); onChanged();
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
      const tx = `Combined ${plan.from_name}'s copy with yours: both records are kept, and your ${decisions.length} choice${decisions.length === 1 ? " is" : "s are"} in the record.`;
      onNotice(tx); announce(tx); setPlan(null); setInspection(null); onChanged();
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
      <Dialog title={t("people.passwordForASealedHand")} isOpen={!!locked} onClose={() => { setLocked(null); setPw(""); void api.cancel(); }}
        actions={<Button variant="primary" disabledReason={pw ? undefined : t("people.typeThePasswordTheyGave")}
          onPress={() => { if (!locked) return; const p = pw; setPw(""); setBusy(true); api.unlock(locked.token, p).catch((e) => { setBusy(false); onProblem(failureText(e)); }); }}>{t("people.open")}</Button>}>
        <p className="fo-muted">{t("people.isSealedWithAPassword", { fileName: locked?.fileName })}</p>
        {locked?.wrong ? <p role="alert" className="fo-warn">{t("people.thatPasswordDoesNotOpen")}</p> : null}
        <label className="fo-muted" htmlFor="fo-recv-pw">{t("people.password")}</label>
        <input id="fo-recv-pw" type="password" autoComplete="current-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
      </Dialog>
      {plan ? <MergeView plan={plan} isOpen busy={busy} onCombine={(d) => void combine(d)} onCancel={() => setPlan(null)} /> : null}
      <Dialog title={i ? t("people.passedYou", { iHandoffFrom: i.handoff.from_name || "A member", project_name: i.project_name }) : t("people.handOff")} isOpen={!!i && !plan} onClose={close}
        {...(i && i.continuity === "concurrent" ? { caution: "Both copies changed" } : {})}
        actions={i ? <>
          <Button onPress={close}>{t("people.notNow")}</Button>
          {i.continuity !== "already_have" ? <Button onPress={() => decide(true)} isPending={busy}>{t("people.openAsASeparateCopy")}</Button> : null}
          {i.can_merge ? <Button variant="primary" onPress={() => void openMerge()} isPending={busy}><GitMerge size={14} aria-hidden="true" />{" "}{t("people.combineTheCopies")}</Button> : null}
          {i.can_continue ? <Button variant="primary" onPress={() => decide(false)} isPending={busy}>{t("people.continueFromIt")}</Button> : null}
        </> : null}>
        {i ? (
          // Focusable, so keyboard users can scroll a long list of changes (the body scrolls).
          <div className="fo-people" tabIndex={0} role="group" aria-label={t("people.whatThisHandOffHolds")}>
            <p className={i.signature_verified ? "fo-people-ok" : "fo-warn"}>
              {i.signature_verified ? <ShieldCheck size={14} aria-hidden="true" /> : <ShieldAlert size={14} aria-hidden="true" />}{" "}
              {i.signature_verified ? t("people.signedByTheSenderS") : t("people.theSignatureDidNotVerify")}
            </p>
            <p>{t("people.senderSKey")}{" "}<span className="fo-people-fp">{i.sender_fingerprint}</span>
              {i.first_contact ? <> — <strong>{t("people.theFirstTimeThisComputer")}</strong>{" "}{i.handoff.from_name ? t("people.compareItWithWhatNamed", { name: i.handoff.from_name }) : t("people.compareItWithWhatThey")}</> : <>{" "}{t("people.theKeyThisComputerKnows")}</>}</p>
            {i.handoff.note ? <blockquote className="fo-people-note">“{i.handoff.note}”</blockquote> : <p className="fo-muted">{t("people.noNote")}</p>}
            <p className="fo-muted">{t("people.passedOnAs", { whenIHandoff: when(i.handoff.at), file_name: i.file_name })}</p>
            <p role={i.can_continue ? undefined : "alert"} className={i.can_continue ? undefined : "fo-warn"}>{i.explanation}</p>
            {i.you_last_had_it != null ? <p className="fo-muted">{t("people.youLastHadItOn", { whenIYou: when(i.you_last_had_it) })}</p> : null}

            {i.key_changes.length ? (<section aria-labelledby="fo-recv-keys">
              <h3 id="fo-recv-keys" className="fo-label"><KeyRound size={14} aria-hidden="true" />{" "}{t("people.keyChanges")}</h3>
              <ul className="fo-people-list">{i.key_changes.map((k) => (
                <li key={k.id} className={k.kind === "replaced" && !k.confirmed_by ? "fo-warn" : undefined}>{keyChangeWords(k)}
                  {k.kind === "replaced" && !k.confirmed_by ? <>{" "}{t("people.compare")}{" "}<span className="fo-people-fp">{k.new_fingerprint}</span> {" "}{t("people.withInPersonThenConfirm", { name: k.name })}</> : null}
                </li>))}
              </ul>
            </section>) : null}

            {i.held_by.length ? (<section aria-labelledby="fo-recv-held">
              <h3 id="fo-recv-held" className="fo-label">{t("people.whoHeldItSince")}</h3>
              <ol className="fo-people-list">{i.held_by.map((h) => <li key={h.id}>{handoffWords(h)}{h.note ? <span className="fo-muted"> — “{h.note}”</span> : null}</li>)}</ol>
            </section>) : null}

            <section aria-labelledby="fo-recv-who">
              <h3 id="fo-recv-who" className="fo-label">{t("people.whatChanged")}{" "}{i.since_event ? t("people.sinceYouHadIt") : ""} {" "}{t("people.recordedActions", { events_new: i.events_new })}</h3>
              <ContributionTable people={i.by_person} caption={t("people.perPersonCountedFromThe")} />
            </section>

            <section aria-labelledby="fo-recv-passages">
              <h3 id="fo-recv-passages" className="fo-label">{t("people.passagesOfThePaper")}</h3>
              {i.passages.length === 0 ? <p className="fo-muted">{t("people.noPassageChanged")}</p> : (
                <ul className="fo-people-passages">
                  {i.passages.slice(0, 60).map((p) => (
                    <li key={p.segment_id}>
                      <div className="fo-muted">{p.document_title || t("people.paper")} · {[...new Map(p.changes.map((s) => [`${s.name}:${s.change}`, s])).values()].map((s) => `${s.name} ${CHANGE_WORD[s.change] ?? s.change} it`).join(", ")}</div>
                      {p.before != null && p.before !== p.now ? <div><span className="fo-tag">{t("people.whenYouHadIt")}</span> <span className="fo-people-before">{p.before || t("people.empty")}</span></div> : null}
                      <div><span className="fo-tag">{p.now == null ? t("people.deleted") : p.before == null ? t("people.newToYou") : t("people.now")}</span> {p.now ?? ""}</div>
                    </li>
                  ))}
                  {i.passages.length > 60 ? <li className="fo-muted">{t("people.andMorePassages", { iPassagesLength: i.passages.length - 60 })}</li> : null}
                </ul>
              )}
            </section>
          </div>
        ) : null}
      </Dialog>
    </>
  );
}

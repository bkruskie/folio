// Keys and membership in the Group dialog (ADR-0060): make a new key (the old one signs the change),
// say that you continue a member whose key was lost (another member confirms it after comparing
// fingerprints in person), see every member's key changes, and — for the owner — record that a
// member left. Plain buttons and native form controls, labelled for screen readers.
import { useState } from "react";
import { KeyRound, UserMinus } from "lucide-react";
import type { KeyChangeView } from "../../contracts/KeyChangeView";
import type { LocalPerson } from "../../contracts/LocalPerson";
import type { MemberView } from "../../contracts/MemberView";
import type { PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import { announce } from "../../components/guide.tsx";
import { t, useT } from "../../i18n/index.ts";

function when(tx: number | null | undefined): string {
  return tx == null ? "—" : new Date(tx).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
}

/** One key change in words. */
export function keyChangeWords(k: KeyChangeView): string {
  if (k.kind === "rotated") return `${k.name} made a new key on ${when(k.at)}, signed with the old one: ${k.old_fingerprint} → ${k.new_fingerprint}.`;
  const state = k.confirmed_by ? `Confirmed in person by ${k.confirmed_by} on ${when(k.confirmed_at)}.` : "Not confirmed yet: until another member compares the new key with them in person, the work recorded with it is shown apart.";
  return `${k.name}'s key was replaced on ${when(k.at)} without the old one (lost with a computer). New key ${k.new_fingerprint}. ${state}`;
}

/** Your key: make a new one, or continue a member whose key was lost. */
export function KeySection({ api, me, members, start, onChanged, onNotice, onProblem }: {
  api: PeopleApi; me: LocalPerson | null; members: MemberView[]; start?: boolean;
  onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [asking, setAsking] = useState(!!start);
  const [busy, setBusy] = useState(false);
  const [lost, setLost] = useState("");
  const others = members.filter((m) => !m.is_you && !m.departed && !m.key_changes.some((k) => k.kind === "replaced" && k.new_person_id != null));
  const make = async () => {
    setBusy(true);
    try {
      const p = await api.newKey();
      const tx = `Your new key is ${p.fingerprint}. The old one signed the change; the others' Folio follows it when your work arrives.`;
      onNotice(tx); announce(tx); setAsking(false); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const replace = async () => {
    if (!lost) return;
    setBusy(true);
    try {
      await api.replaceLostKey(lost);
      const name = members.find((m) => m.person_id === lost)?.display_name || "that member";
      const tx = `Recorded that you continue ${name} with this computer's key ${me?.fingerprint ?? ""}. Ask another member to compare it with you in person and confirm it.`;
      onNotice(tx); announce(tx); setLost(""); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  return (
    <div className="fo-people-keys">
      {!asking ? (
        <button type="button" className="fo-secondary" onClick={() => setAsking(true)} disabled={!api.canUseFiles}
          title={api.canUseFiles ? undefined : t("people.keysAreMadeInThe")}>
          <KeyRound size={14} aria-hidden="true" />{" "}{t("people.makeANewKey")}
        </button>
      ) : (
        <div className="fo-people-confirm" role="group" aria-labelledby="fo-key-new-q">
          <p id="fo-key-new-q">{t("people.makeANewKeyFolio")}</p>
          <div className="fo-pkg-actions">
            <button type="button" className="fo-primary" onClick={() => void make()} disabled={busy}>{t("people.makeTheNewKey")}</button>
            <button type="button" className="fo-link" onClick={() => setAsking(false)}>{t("people.cancel")}</button>
          </div>
        </div>
      )}
      {others.length ? (
        <form className="fo-people-row" onSubmit={(e) => { e.preventDefault(); void replace(); }} aria-labelledby="fo-key-lost">
          <p id="fo-key-lost" className="fo-muted fo-people-wide">{t("people.lostTheComputerYouUsed")}</p>
          <label htmlFor="fo-key-lost-who" className="fo-muted">{t("people.iAm")}</label>
          <select id="fo-key-lost-who" value={lost} onChange={(e) => setLost(e.target.value)}>
            <option value="">{t("people.chooseAMember")}</option>
            {others.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || t("people.unnamedMember")} {" "}{t("people.oldKey", { fingerprint: m.fingerprint })}</option>)}
          </select>
          <button type="submit" className="fo-secondary" disabled={!lost || busy}>{t("people.recordThatMyOldKey")}</button>
        </form>
      ) : null}
    </div>
  );
}

/** A member's key changes, departure, and the actions on them. */
export function MemberExtras({ api, projectId, member, me, isOwner, onChanged, onNotice, onProblem }: {
  api: PeopleApi; projectId: string; member: MemberView; me: LocalPerson | null; isOwner: boolean;
  onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [leaving, setLeaving] = useState(false);
  const [how, setHow] = useState<"left" | "removed">("left");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const confirm = async (k: KeyChangeView) => {
    setBusy(true);
    try {
      await api.confirmKey(projectId, k.id);
      const tx = `Confirmed ${k.name}'s new key ${k.new_fingerprint}. Their work with it now counts under their name.`;
      onNotice(tx); announce(tx); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const depart = async () => {
    setBusy(true);
    try {
      await api.depart(projectId, member.person_id, how, note.trim());
      const tx = `Recorded that ${member.display_name || "the member"} ${how === "left" ? "left" : "was removed"}. Their earlier work stays under their name.`;
      onNotice(tx); announce(tx); setLeaving(false); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const name = member.display_name || "this member";
  const canLeave = isOwner && !member.is_you && member.role !== "owner" && !member.departed;
  return (
    <>
      {member.key_changes.map((k) => {
        // Confirming is for someone else: not the person with the new key, not the member.
        const mine = me && (k.new_person_id === me.id || k.person_id === me.id);
        const open = k.kind === "replaced" && !k.confirmed_by && k.person_id === member.person_id;
        return (
          <div key={k.id} className={open ? "fo-people-keychange fo-warn" : "fo-people-keychange fo-muted"}>
            <span>{keyChangeWords(k)}</span>
            {open && !mine ? (
              <button type="button" className="fo-secondary" disabled={busy} onClick={() => void confirm(k)}>
                {t("people.confirmIComparedWithIn", { new_fingerprint: k.new_fingerprint, name: k.name })}</button>
            ) : null}
          </div>
        );
      })}
      {member.departed ? (
        <div className="fo-muted">
          <span className="fo-tag">{member.departed.how === "left" ? t("people.left") : t("people.removed")}</span> {" "}{t("people.recordedByOn", { by_name: member.departed.by_name, whenMemberDeparted: when(member.departed.at) })}{member.departed.note ? `: “${member.departed.note}”` : ""}{t("people.theirEarlierWorkStaysTheirs")}
        </div>
      ) : null}
      {canLeave && !leaving ? (
        <button type="button" className="fo-link" onClick={() => setLeaving(true)}>
          <UserMinus size={14} aria-hidden="true" /> {" "}{t("people.recordThatLeft", { name })}</button>
      ) : null}
      {canLeave && leaving ? (
        <form className="fo-pkg-form" aria-label={t("people.recordThatLeftTheProject", { name })} onSubmit={(e) => { e.preventDefault(); void depart(); }}>
          <fieldset className="fo-people-choice">
            <legend className="fo-muted">{t("people.whatHappened")}</legend>
            <label className="fo-check"><input type="radio" name={`fo-leave-${member.person_id}`} checked={how === "left"} onChange={() => setHow("left")} /> <span>{t("people.leftTheGroup", { name })}</span></label>
            <label className="fo-check"><input type="radio" name={`fo-leave-${member.person_id}`} checked={how === "removed"} onChange={() => setHow("removed")} /> <span>{t("people.wasRemovedFromTheGroup", { name })}</span></label>
          </fieldset>
          <label htmlFor={`fo-leave-note-${member.person_id}`} className="fo-muted">{t("people.noteKeptInTheRecord")}</label>
          <textarea id={`fo-leave-note-${member.person_id}`} rows={2} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />
          <p className="fo-muted">{t("people.theirRecordedWorkStaysUnder")}</p>
          <div className="fo-pkg-actions">
            <button type="submit" className="fo-primary" disabled={busy}>{t("people.recordIt")}</button>
            <button type="button" className="fo-link" onClick={() => setLeaving(false)}>{t("people.cancel")}</button>
          </div>
        </form>
      ) : null}
    </>
  );
}

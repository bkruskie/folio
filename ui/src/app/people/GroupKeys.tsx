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

function when(t: number | null | undefined): string {
  return t == null ? "—" : new Date(t).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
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
  onChanged: () => void; onNotice: (t: string) => void; onProblem: (t: string) => void;
}) {
  const [asking, setAsking] = useState(!!start);
  const [busy, setBusy] = useState(false);
  const [lost, setLost] = useState("");
  const others = members.filter((m) => !m.is_you && !m.departed && !m.key_changes.some((k) => k.kind === "replaced" && k.new_person_id != null));
  const make = async () => {
    setBusy(true);
    try {
      const p = await api.newKey();
      const t = `Your new key is ${p.fingerprint}. The old one signed the change; the others' Folio follows it when your work arrives.`;
      onNotice(t); announce(t); setAsking(false); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const replace = async () => {
    if (!lost) return;
    setBusy(true);
    try {
      await api.replaceLostKey(lost);
      const name = members.find((m) => m.person_id === lost)?.display_name || "that member";
      const t = `Recorded that you continue ${name} with this computer's key ${me?.fingerprint ?? ""}. Ask another member to compare it with you in person and confirm it.`;
      onNotice(t); announce(t); setLost(""); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  return (
    <div className="fo-people-keys">
      {!asking ? (
        <button type="button" className="fo-secondary" onClick={() => setAsking(true)} disabled={!api.canUseFiles}
          title={api.canUseFiles ? undefined : "Keys are made in the Folio desktop app."}>
          <KeyRound size={14} aria-hidden="true" /> Make a new key…
        </button>
      ) : (
        <div className="fo-people-confirm" role="group" aria-labelledby="fo-key-new-q">
          <p id="fo-key-new-q">Make a new key? Folio keeps the old one on this computer only to sign the change in each project (the next time you open it), so the others can follow it. Do this if you think someone else could have used this computer's key.</p>
          <div className="fo-pkg-actions">
            <button type="button" className="fo-primary" onClick={() => void make()} disabled={busy}>Make the new key</button>
            <button type="button" className="fo-link" onClick={() => setAsking(false)}>Cancel</button>
          </div>
        </div>
      )}
      {others.length ? (
        <form className="fo-people-row" onSubmit={(e) => { e.preventDefault(); void replace(); }} aria-labelledby="fo-key-lost">
          <p id="fo-key-lost" className="fo-muted fo-people-wide">Lost the computer you used before? Say which member you are: your work from now on is recorded with this computer's key, and shown apart until another member compares the new key with you in person.</p>
          <label htmlFor="fo-key-lost-who" className="fo-muted">I am</label>
          <select id="fo-key-lost-who" value={lost} onChange={(e) => setLost(e.target.value)}>
            <option value="">Choose a member…</option>
            {others.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || "Unnamed member"} (old key {m.fingerprint})</option>)}
          </select>
          <button type="submit" className="fo-secondary" disabled={!lost || busy}>Record that my old key is lost</button>
        </form>
      ) : null}
    </div>
  );
}

/** A member's key changes, departure, and the actions on them. */
export function MemberExtras({ api, projectId, member, me, isOwner, onChanged, onNotice, onProblem }: {
  api: PeopleApi; projectId: string; member: MemberView; me: LocalPerson | null; isOwner: boolean;
  onChanged: () => void; onNotice: (t: string) => void; onProblem: (t: string) => void;
}) {
  const [leaving, setLeaving] = useState(false);
  const [how, setHow] = useState<"left" | "removed">("left");
  const [note, setNote] = useState("");
  const [busy, setBusy] = useState(false);
  const confirm = async (k: KeyChangeView) => {
    setBusy(true);
    try {
      await api.confirmKey(projectId, k.id);
      const t = `Confirmed ${k.name}'s new key ${k.new_fingerprint}. Their work with it now counts under their name.`;
      onNotice(t); announce(t); onChanged();
    } catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const depart = async () => {
    setBusy(true);
    try {
      await api.depart(projectId, member.person_id, how, note.trim());
      const t = `Recorded that ${member.display_name || "the member"} ${how === "left" ? "left" : "was removed"}. Their earlier work stays under their name.`;
      onNotice(t); announce(t); setLeaving(false); onChanged();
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
                Confirm: I compared {k.new_fingerprint} with {k.name} in person
              </button>
            ) : null}
          </div>
        );
      })}
      {member.departed ? (
        <div className="fo-muted">
          <span className="fo-tag">{member.departed.how === "left" ? "Left" : "Removed"}</span> Recorded by {member.departed.by_name} on {when(member.departed.at)}{member.departed.note ? `: “${member.departed.note}”` : ""}. Their earlier work stays theirs; hand-offs they make now are refused.
        </div>
      ) : null}
      {canLeave && !leaving ? (
        <button type="button" className="fo-link" onClick={() => setLeaving(true)}>
          <UserMinus size={14} aria-hidden="true" /> Record that {name} left…
        </button>
      ) : null}
      {canLeave && leaving ? (
        <form className="fo-pkg-form" aria-label={`Record that ${name} left the project`} onSubmit={(e) => { e.preventDefault(); void depart(); }}>
          <fieldset className="fo-people-choice">
            <legend className="fo-muted">What happened</legend>
            <label className="fo-check"><input type="radio" name={`fo-leave-${member.person_id}`} checked={how === "left"} onChange={() => setHow("left")} /> <span>{name} left the group</span></label>
            <label className="fo-check"><input type="radio" name={`fo-leave-${member.person_id}`} checked={how === "removed"} onChange={() => setHow("removed")} /> <span>{name} was removed from the group</span></label>
          </fieldset>
          <label htmlFor={`fo-leave-note-${member.person_id}`} className="fo-muted">Note (kept in the record)</label>
          <textarea id={`fo-leave-note-${member.person_id}`} rows={2} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} />
          <p className="fo-muted">Their recorded work stays under their name. Folio refuses work they pass on after this.</p>
          <div className="fo-pkg-actions">
            <button type="submit" className="fo-primary" disabled={busy}>Record it</button>
            <button type="button" className="fo-link" onClick={() => setLeaving(false)}>Cancel</button>
          </div>
        </form>
      ) : null}
    </>
  );
}

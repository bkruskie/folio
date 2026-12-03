// Group work (ADR-0059): who is in the project, your name and key on this computer, passing the
// project to a group member, and what each person did — counted from the record, never guessed.
// One accessible dialog (focus trapped, Escape closes); files are chosen in the system's dialogs.
import { useCallback, useEffect, useState } from "react";
import { KeyRound, Send, Users } from "lucide-react";
import type { ContributionArea } from "../../contracts/ContributionArea";
import type { LocalPerson } from "../../contracts/LocalPerson";
import type { MemberView } from "../../contracts/MemberView";
import type { PersonContribution } from "../../contracts/PersonContribution";
import type { HandoffView } from "../../contracts/HandoffView";
import type { HoldingState, PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import { Button, Dialog } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import { KeySection, MemberExtras } from "./GroupKeys.tsx";
import { formatDate, t, useT } from "../../i18n/index.ts";
import "./people.css";

export const AREA_WORD: Record<ContributionArea, string> = {
  get paper() { return t("people.paper"); }, get sources() { return t("people.sourcesAndFiles"); }, get evidence() { return t("people.evidence"); }, get claims() { return t("people.claims"); }, get comments() { return t("people.comments"); },
  get ai() { return t("people.aiSessionsAndDecisions"); }, get code_runs() { return t("people.codeRuns"); }, get learning() { return t("people.learningRecord"); }, get reading() { return t("people.reading"); }, get work() { return t("people.workSessions"); },
  get group() { return t("people.membersAndHandOffs"); }, get other() { return t("people.other"); },
};

export function when(tx: number | null | undefined): string {
  return tx == null ? "—" : formatDate(new Date(tx), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function handoffWords(h: HandoffView): string {
  const from = h.from_name || "A member";
  const to = h.received.length ? h.received.map((r) => r.name || t("people.aMemberLower")).join(", ") : h.to_name || t("people.aGroupMember");
  return t("people.passedItTo", { from, to, when: when(h.at) }) + (h.received.length ? "" : t("people.notReceivedYet"));
}

/** Contributions per person, as counts of recorded actions. */
export function ContributionTable({ people, caption }: { people: PersonContribution[]; caption: string }) {
  const t = useT();
  if (!people.length) return <p className="fo-muted">{t("people.nothingRecorded")}</p>;
  return (
    <table className="fo-people-table">
      <caption className="fo-muted">{caption}</caption>
      <thead><tr><th scope="col">{t("people.person")}</th><th scope="col">{t("people.passages")}</th><th scope="col">{t("people.aiSessions")}</th><th scope="col">{t("people.recordedActionsByArea")}</th></tr></thead>
      <tbody>
        {people.map((p) => (
          <tr key={JSON.stringify(p.contributor)}>
            <th scope="row">{p.name}{p.fingerprint ? <span className="fo-muted fo-people-key"> {t("people.keyFingerprint", { fingerprint: p.fingerprint })}</span> : null}</th>
            <td>{p.passages.length}</td>
            <td>{p.ai_sessions}</td>
            <td>{p.areas.map((a) => `${AREA_WORD[a.area]}: ${a.events}`).join("; ")}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export function GroupDialog({ api, projectId, isOpen, onClose, onNotice, onProblem, startPassing, startOnKey }: {
  api: PeopleApi; projectId: string; isOpen: boolean; onClose: () => void;
  onNotice: (tx: string) => void; onProblem: (tx: string) => void;
  /** Open straight on the "pass it on" form (from the command palette). */
  startPassing?: boolean;
  /** Open with "Make a new key" asked (from the command palette, ADR-0060). */
  startOnKey?: boolean;
}) {
  const t = useT();
  const [me, setMe] = useState<LocalPerson | null>(null);
  const [members, setMembers] = useState<MemberView[] | null>(null);
  const [people, setPeople] = useState<PersonContribution[]>([]);
  const [state, setState] = useState<HoldingState | null>(null);
  const [name, setName] = useState("");
  const [passing, setPassing] = useState(false);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    try {
      const [m, ms, c, s] = await Promise.all([api.me(), api.members(), api.contributions(), api.state()]);
      setMe(m); setName(m.display_name); setMembers(ms); setPeople(c); setState(s);
    } catch (e) { onProblem(failureText(e)); }
  }, [api, onProblem]);
  useEffect(() => { if (isOpen) { void load(); setPassing(!!startPassing); } }, [isOpen, load, startPassing]);
  useEffect(() => { if (!isOpen) return; const stop = api.watch(() => void load()); return () => stop(); }, [api, isOpen, load]);
  useEffect(() => {
    const stop = api.onPassed((r) => {
      setBusy(false);
      if (r.ok) {
        const tx = t("people.passedOnAs", { file: r.passed.file_name });
        onNotice(tx); announce(tx); setPassing(false); onClose();
      } else onProblem(r.summary);
    });
    return () => stop();
  }, [api, onClose, onNotice, onProblem]);

  const saveName = async () => {
    if (!me || !name.trim() || name.trim() === me.display_name) return;
    try { const m = await api.rename(me, name.trim()); setMe(m); announce(t("people.yourNameIsNow", { display_name: m.display_name })); void load(); } catch (e) { onProblem(failureText(e)); }
  };
  const passedOn = state?.state === "passed";
  const noName = !me?.display_name.trim();

  return (
    <Dialog title={t("people.groupMembersAndHandOffs")} isOpen={isOpen} onClose={onClose}
      actions={<>
        <Button onPress={onClose}>{t("people.close")}</Button>
        {!passing ? <Button variant="primary" onPress={() => setPassing(true)}
          disabledReason={!api.canUseFiles ? t("people.passingAProjectOnNeeds") : passedOn ? t("people.youPassedThisProjectOn") : noName ? t("people.writeYourNameFirstSo") : undefined}>
          <Send size={14} aria-hidden="true" />{" "}{t("people.passToAGroupMember")}</Button> : null}
      </>}>
      <div className="fo-people">
        {passedOn ? (
          <p className="fo-people-note" role="status">{t("people.youPassedThisProjectTo")}{" "}{state?.other_name || t("people.aGroupMember")} {" "}{t("people.onThisCopyIsRead", { whenStateAt: when(state?.at) })}</p>
        ) : null}
        <section aria-labelledby="fo-people-you">
          <h3 id="fo-people-you" className="fo-label"><KeyRound size={14} aria-hidden="true" />{" "}{t("people.youOnThisComputer")}</h3>
          <form className="fo-people-row" onSubmit={(e) => { e.preventDefault(); void saveName(); }}>
            <label htmlFor="fo-people-name" className="fo-muted">{t("people.yourNameInGroupProjects")}</label>
            <input id="fo-people-name" value={name} maxLength={60} onChange={(e) => setName(e.target.value)} placeholder={t("people.firstAndLastName")} />
            <button type="submit" className="fo-secondary" disabled={!name.trim() || name.trim() === me?.display_name}>{t("people.saveName")}</button>
          </form>
          {me ? <p className="fo-muted">{t("people.yourKey")}{" "}<span className="fo-people-fp">{me.fingerprint}</span>{t("people.itWasMadeOnThis")}</p> : null}
          {!passedOn ? <KeySection api={api} me={me} members={members ?? []} start={!!startOnKey} onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
        </section>

        {passing ? (
          <PassForm key={(members ?? []).map((m) => m.person_id).join()} members={members ?? []} busy={busy} onCancel={() => setPassing(false)}
            onSubmit={(to, toName, note, pw) => {
              setBusy(true);
              api.pass(projectId, to, toName, note, pw).catch((e) => { setBusy(false); onProblem(failureText(e)); });
            }} />
        ) : null}
        {busy ? <p className="fo-muted" role="status">{t("people.signingAndSavingTheProject")}</p> : null}

        <section aria-labelledby="fo-people-members">
          <h3 id="fo-people-members" className="fo-label"><Users size={14} aria-hidden="true" />{" "}{t("people.members")}</h3>
          {members == null ? <p className="fo-muted">{t("people.readingTheRecord")}</p> : members.length === 0 ? <p className="fo-muted">{t("people.noMembersRecordedYetYou")}</p> : (
            <ul className="fo-people-list">
              {members.map((m) => (
                <li key={m.person_id}>
                  <strong>{m.display_name || t("people.unnamedMember")}</strong>
                  {m.is_you ? <span className="fo-tag">{t("people.you")}</span> : null}
                  {m.role === "owner" ? <span className="fo-tag">{t("people.owner")}</span> : null}
                  <span className="fo-muted"> {t("people.key")} <span className="fo-people-fp">{m.fingerprint}</span></span>
                  <div className="fo-muted">{m.last_handoff ? t("people.lastHandOff", { handoffWordsMLast: handoffWords(m.last_handoff) }) : t("people.joinedNoHandOffYet", { whenMJoined: when(m.joined_at) })}</div>
                  {!passedOn ? <MemberExtras api={api} projectId={projectId} member={m} me={me} isOwner={(members ?? []).some((x) => x.is_you && x.role === "owner")}
                    onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section aria-labelledby="fo-people-who">
          <h3 id="fo-people-who" className="fo-label">{t("people.whoDidWhat")}</h3>
          <ContributionTable people={people} caption={t("people.countedFromTheRecordEach")} />
        </section>
      </div>
    </Dialog>
  );
}

function PassForm({ members, busy, onSubmit, onCancel }: {
  members: MemberView[]; busy: boolean;
  onSubmit: (toPerson: string | null, toName: string, note: string, password: string | null) => void; onCancel: () => void;
}) {
  const t = useT();
  const others = members.filter((m) => !m.is_you);
  const [to, setTo] = useState<string>(others[0]?.person_id ?? "new");
  const [newName, setNewName] = useState("");
  const [note, setNote] = useState("");
  const [seal, setSeal] = useState(false);
  const [pw, setPw] = useState("");
  const [again, setAgain] = useState("");
  const isNew = to === "new";
  const ready = !busy && (!isNew || newName.trim().length > 0) && (!seal || (pw.length >= 8 && pw === again));
  return (
    <form className="fo-pkg-form fo-people-pass" aria-label={t("people.passThisProjectToA")}
      onSubmit={(e) => {
        e.preventDefault(); if (!ready) return;
        const p = seal ? pw : null; setPw(""); setAgain("");
        onSubmit(isNew ? null : to, isNew ? newName.trim() : others.find((m) => m.person_id === to)?.display_name ?? "", note.trim(), p);
      }}>
      <p className="fo-muted">{t("people.folioSignsTheHandOff")}</p>
      <label htmlFor="fo-pass-to" className="fo-muted">{t("people.for")}</label>
      <select id="fo-pass-to" value={to} onChange={(e) => setTo(e.target.value)}>
        {others.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || t("people.unnamedMember")} {" "}{t("people.key", { fingerprint: m.fingerprint })}</option>)}
        <option value="new">{t("people.someoneNotYetInThe")}</option>
      </select>
      {isNew ? (<>
        <label htmlFor="fo-pass-name" className="fo-muted">{t("people.theirName")}</label>
        <input id="fo-pass-name" value={newName} maxLength={60} onChange={(e) => setNewName(e.target.value)} />
      </>) : null}
      <label htmlFor="fo-pass-note" className="fo-muted">{t("people.noteForThemKeptIn")}</label>
      <textarea id="fo-pass-note" rows={3} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("people.whatYouDidWhatIs")} />
      <label className="fo-check">
        <input type="checkbox" checked={seal} onChange={(e) => { setSeal(e.target.checked); setPw(""); setAgain(""); }} />
        <span>{t("people.protectTheFileWithA")}</span>
      </label>
      {seal ? (<>
        <label className="fo-muted" htmlFor="fo-pass-pw">{t("people.passwordAtLeast8Characters")}</label>
        <input id="fo-pass-pw" type="password" autoComplete="new-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
        <label className="fo-muted" htmlFor="fo-pass-pw2">{t("people.typeItAgain")}</label>
        <input id="fo-pass-pw2" type="password" autoComplete="new-password" value={again} maxLength={1024} onChange={(e) => setAgain(e.target.value)}
          aria-invalid={(again.length > 0 && pw !== again) || undefined} />
      </>) : null}
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!ready}>{t("people.signAndChooseWhereTo")}</button>
        <button type="button" className="fo-link" onClick={onCancel}>{t("people.cancel")}</button>
      </div>
    </form>
  );
}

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
import "./people.css";

export const AREA_WORD: Record<ContributionArea, string> = {
  paper: "Paper", sources: "Sources and files", evidence: "Evidence", claims: "Claims", comments: "Comments",
  ai: "AI sessions and decisions", code_runs: "Code runs", learning: "Learning record", reading: "Reading", work: "Work sessions",
  group: "Members and hand-offs", other: "Other",
};

export function when(t: number | null | undefined): string {
  return t == null ? "—" : new Date(t).toLocaleString(undefined, { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

export function handoffWords(h: HandoffView): string {
  const from = h.from_name || "A member";
  const to = h.received.length ? h.received.map((r) => r.name || "a member").join(", ") : h.to_name || "a group member";
  return `${from} passed it to ${to}, ${when(h.at)}${h.received.length ? "" : " (not received yet)"}`;
}

/** Contributions per person, as counts of recorded actions. */
export function ContributionTable({ people, caption }: { people: PersonContribution[]; caption: string }) {
  if (!people.length) return <p className="fo-muted">Nothing recorded.</p>;
  return (
    <table className="fo-people-table">
      <caption className="fo-muted">{caption}</caption>
      <thead><tr><th scope="col">Person</th><th scope="col">Passages</th><th scope="col">AI sessions</th><th scope="col">Recorded actions by area</th></tr></thead>
      <tbody>
        {people.map((p) => (
          <tr key={JSON.stringify(p.contributor)}>
            <th scope="row">{p.name}{p.fingerprint ? <span className="fo-muted fo-people-key"> key {p.fingerprint}</span> : null}</th>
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
  onNotice: (t: string) => void; onProblem: (t: string) => void;
  /** Open straight on the "pass it on" form (from the command palette). */
  startPassing?: boolean;
  /** Open with "Make a new key" asked (from the command palette, ADR-0060). */
  startOnKey?: boolean;
}) {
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
        const t = `Passed on as ${r.passed.file_name}, signed with your key. Your copy is read-only until it comes back.`;
        onNotice(t); announce(t); setPassing(false); onClose();
      } else onProblem(r.summary);
    });
    return () => stop();
  }, [api, onClose, onNotice, onProblem]);

  const saveName = async () => {
    if (!me || !name.trim() || name.trim() === me.display_name) return;
    try { const m = await api.rename(me, name.trim()); setMe(m); announce(`Your name is now ${m.display_name}.`); void load(); } catch (e) { onProblem(failureText(e)); }
  };
  const passedOn = state?.state === "passed";
  const noName = !me?.display_name.trim();

  return (
    <Dialog title="Group: members and hand-offs" isOpen={isOpen} onClose={onClose}
      actions={<>
        <Button onPress={onClose}>Close</Button>
        {!passing ? <Button variant="primary" onPress={() => setPassing(true)}
          disabledReason={!api.canUseFiles ? "Passing a project on needs the Folio desktop app." : passedOn ? "You passed this project on: it comes back when they pass it to you." : noName ? "Write your name first, so the others know who passed it on." : undefined}>
          <Send size={14} aria-hidden="true" /> Pass to a group member…</Button> : null}
      </>}>
      <div className="fo-people">
        {passedOn ? (
          <p className="fo-people-note" role="status">You passed this project to {state?.other_name || "a group member"} on {when(state?.at)}. This copy is read-only until they pass it back, so nobody's work is lost.</p>
        ) : null}
        <section aria-labelledby="fo-people-you">
          <h3 id="fo-people-you" className="fo-label"><KeyRound size={14} aria-hidden="true" /> You on this computer</h3>
          <form className="fo-people-row" onSubmit={(e) => { e.preventDefault(); void saveName(); }}>
            <label htmlFor="fo-people-name" className="fo-muted">Your name in group projects</label>
            <input id="fo-people-name" value={name} maxLength={60} onChange={(e) => setName(e.target.value)} placeholder="First and last name" />
            <button type="submit" className="fo-secondary" disabled={!name.trim() || name.trim() === me?.display_name}>Save name</button>
          </form>
          {me ? <p className="fo-muted">Your key: <span className="fo-people-fp">{me.fingerprint}</span>. It was made on this computer and never leaves it; others compare this short form with what their Folio shows when your work arrives.</p> : null}
          {!passedOn ? <KeySection api={api} me={me} members={members ?? []} start={!!startOnKey} onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
        </section>

        {passing ? (
          <PassForm key={(members ?? []).map((m) => m.person_id).join()} members={members ?? []} busy={busy} onCancel={() => setPassing(false)}
            onSubmit={(to, toName, note, pw) => {
              setBusy(true);
              api.pass(projectId, to, toName, note, pw).catch((e) => { setBusy(false); onProblem(failureText(e)); });
            }} />
        ) : null}
        {busy ? <p className="fo-muted" role="status">Signing and saving the project…</p> : null}

        <section aria-labelledby="fo-people-members">
          <h3 id="fo-people-members" className="fo-label"><Users size={14} aria-hidden="true" /> Members</h3>
          {members == null ? <p className="fo-muted">Reading the record…</p> : members.length === 0 ? <p className="fo-muted">No members recorded yet. You join when you work in the project.</p> : (
            <ul className="fo-people-list">
              {members.map((m) => (
                <li key={m.person_id}>
                  <strong>{m.display_name || "Unnamed member"}</strong>
                  {m.is_you ? <span className="fo-tag">You</span> : null}
                  {m.role === "owner" ? <span className="fo-tag">Owner</span> : null}
                  <span className="fo-muted"> key <span className="fo-people-fp">{m.fingerprint}</span></span>
                  <div className="fo-muted">{m.last_handoff ? `Last hand-off: ${handoffWords(m.last_handoff)}` : `Joined ${when(m.joined_at)}; no hand-off yet.`}</div>
                  {!passedOn ? <MemberExtras api={api} projectId={projectId} member={m} me={me} isOwner={(members ?? []).some((x) => x.is_you && x.role === "owner")}
                    onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section aria-labelledby="fo-people-who">
          <h3 id="fo-people-who" className="fo-label">Who did what</h3>
          <ContributionTable people={people} caption="Counted from the record: each action belongs to the person whose Folio recorded it (an assistant's to whoever started that session). Counts of actions, not shares of the work." />
        </section>
      </div>
    </Dialog>
  );
}

function PassForm({ members, busy, onSubmit, onCancel }: {
  members: MemberView[]; busy: boolean;
  onSubmit: (toPerson: string | null, toName: string, note: string, password: string | null) => void; onCancel: () => void;
}) {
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
    <form className="fo-pkg-form fo-people-pass" aria-label="Pass this project to a group member"
      onSubmit={(e) => {
        e.preventDefault(); if (!ready) return;
        const p = seal ? pw : null; setPw(""); setAgain("");
        onSubmit(isNew ? null : to, isNew ? newName.trim() : others.find((m) => m.person_id === to)?.display_name ?? "", note.trim(), p);
      }}>
      <p className="fo-muted">Folio signs the hand-off with your key and saves the whole project as one file for you to give them (a USB stick, a shared drive, email — your choice). Your copy becomes read-only until they pass it back; if two people change copies at once, Folio refuses to mix them and offers a separate copy.</p>
      <label htmlFor="fo-pass-to" className="fo-muted">For</label>
      <select id="fo-pass-to" value={to} onChange={(e) => setTo(e.target.value)}>
        {others.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || "Unnamed member"} (key {m.fingerprint})</option>)}
        <option value="new">Someone not yet in the project…</option>
      </select>
      {isNew ? (<>
        <label htmlFor="fo-pass-name" className="fo-muted">Their name</label>
        <input id="fo-pass-name" value={newName} maxLength={60} onChange={(e) => setNewName(e.target.value)} />
      </>) : null}
      <label htmlFor="fo-pass-note" className="fo-muted">Note for them (kept in the record)</label>
      <textarea id="fo-pass-note" rows={3} maxLength={2000} value={note} onChange={(e) => setNote(e.target.value)} placeholder="What you did, what is left, what to look at first" />
      <label className="fo-check">
        <input type="checkbox" checked={seal} onChange={(e) => { setSeal(e.target.checked); setPw(""); setAgain(""); }} />
        <span>Protect the file with a password</span>
      </label>
      {seal ? (<>
        <label className="fo-muted" htmlFor="fo-pass-pw">Password (at least 8 characters; tell them in person)</label>
        <input id="fo-pass-pw" type="password" autoComplete="new-password" value={pw} maxLength={1024} onChange={(e) => setPw(e.target.value)} />
        <label className="fo-muted" htmlFor="fo-pass-pw2">Type it again</label>
        <input id="fo-pass-pw2" type="password" autoComplete="new-password" value={again} maxLength={1024} onChange={(e) => setAgain(e.target.value)}
          aria-invalid={(again.length > 0 && pw !== again) || undefined} />
      </>) : null}
      <div className="fo-pkg-actions">
        <button type="submit" className="fo-primary" disabled={!ready}>Sign and choose where to save…</button>
        <button type="button" className="fo-link" onClick={onCancel}>Cancel</button>
      </div>
    </form>
  );
}

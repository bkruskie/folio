// The Group dialog behind Review › Group ↘ (ADR-0069): every member's key history (made,
// replaced, rotated, signed by which key, confirmed by whom), the refused hand-offs and imports
// kept on this computer with a next step for each, and instructors (your key card; the owner adds
// an instructor from theirs). A lost key: paste the confirmation an instructor or member signed,
// or — with no one to confirm — continue under a new key, recorded as a visible break.
import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, CircleCheck, Copy, FileWarning, GraduationCap, History, KeyRound, ShieldAlert, Signature } from "lucide-react";
import type { GroupProblem } from "../../contracts/GroupProblem";
import type { KeyBreakView } from "../../contracts/KeyBreakView";
import type { KeyEvent } from "../../contracts/KeyEvent";
import type { MemberKeyHistory } from "../../contracts/MemberKeyHistory";
import type { MemberView } from "../../contracts/MemberView";
import type { NextStep } from "../../contracts/NextStep";
import type { GroupworkApi } from "../../data/groupwork.ts";
import type { PeopleApi } from "../../data/people.ts";
import { failureText } from "../../data/transport.ts";
import { Button, Dialog } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { formatDate, t, useT } from "../../i18n/index.ts";
import "./groupwork.css";

export type GroupTab = "keys" | "problems" | "instructor";

function when(ms: number | null | undefined): string {
  return ms == null ? "—" : formatDate(new Date(ms), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/** One step of a key history in words. */
export function keyEventWords(e: KeyEvent): string {
  switch (e.kind) {
    case "joined": return t("gw.ev.joined", { fp: e.fingerprint });
    case "instructor_added": return t("gw.ev.instructorAdded", { fp: e.fingerprint, by: e.recorded_by });
    case "rotated": return t("gw.ev.rotated", { old: e.previous_fingerprint ?? "—", fp: e.fingerprint });
    case "replaced": return t("gw.ev.replaced", { old: e.previous_fingerprint ?? "—", fp: e.fingerprint, by: e.recorded_by });
    case "confirmed": return t("gw.ev.confirmed", { fp: e.fingerprint, by: e.confirmed_by ?? e.recorded_by });
    case "break": return t("gw.ev.break", { old: e.previous_fingerprint ?? "—", fp: e.fingerprint });
  }
}

/** Who signed a step, in words. */
export function signedWords(e: KeyEvent): string {
  switch (e.signature) {
    case "old_and_new": return t("gw.sig.oldAndNew", { old: e.signed_by[0] ?? "—", fp: e.signed_by[1] ?? "—" });
    case "new_only": return t("gw.sig.newOnly", { fp: e.signed_by[0] ?? "—" });
    case "confirmer": return t("gw.sig.confirmer", { fp: e.signed_by[0] ?? "—" });
    case "invalid": return t("gw.sig.invalid");
    default: return t("gw.sig.record");
  }
}

const ROLE_WORD = { get owner() { return t("people.owner"); }, get member() { return t("gw.role.member"); }, get instructor() { return t("gw.role.instructor"); } };

export function GroupDetails({ api, people, projectId, review, initial, onClose, onNotice, onProblem, run }: {
  api: GroupworkApi; people: PeopleApi; projectId: string; review: boolean; initial?: GroupTab | undefined;
  onClose: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
  /** Run a window command by id (the next step of a problem: receive a file again, open Group…). */
  run: (commandId: string) => void;
}) {
  const t = useT();
  const [tab, setTab] = useState<GroupTab>(initial ?? "keys");
  const [hist, setHist] = useState<MemberKeyHistory[] | null>(null);
  const [breaks, setBreaks] = useState<KeyBreakView[]>([]);
  const [members, setMembers] = useState<MemberView[]>([]);
  const [problems, setProblems] = useState<GroupProblem[] | null>(null);
  const [allProblems, setAllProblems] = useState(false);
  const load = useCallback(async () => {
    try {
      const [h, b, m, p] = await Promise.all([api.keyHistory(), api.keyBreaks(), people.members(), api.problems(allProblems)]);
      setHist(h); setBreaks(b); setMembers(m); setProblems(p);
    } catch (e) { onProblem(failureText(e)); }
  }, [api, people, allProblems, onProblem]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const stop = people.watch(() => void load()); return () => stop(); }, [people, load]);
  const open = problems?.filter((p) => p.resolved_at == null).length ?? 0;
  const tabs: [GroupTab, string][] = [["keys", t("gw.tab.keys")], ["problems", open ? t("gw.tab.problemsN", { count: open }) : t("gw.tab.problems")], ["instructor", t("gw.tab.instructor")]];
  const onTabKey = (e: React.KeyboardEvent) => {
    const i = tabs.findIndex(([id]) => id === tab);
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = tabs[(i + step + tabs.length) % tabs.length]![0];
    setTab(next);
    document.getElementById(`fo-gw-tab-${next}`)?.focus();
  };
  return (
    <Dialog title={t("gw.title")} isOpen onClose={onClose} actions={<Button onPress={onClose}>{t("people.close")}</Button>}>
      <div className="fo-gw">
        <div role="tablist" aria-label={t("gw.title")} className="fo-tabs" onKeyDown={onTabKey}>
          {tabs.map(([id, label]) => (
            <button key={id} id={`fo-gw-tab-${id}`} role="tab" type="button" className="fo-tab" aria-selected={tab === id} aria-controls="fo-gw-panel"
              tabIndex={tab === id ? 0 : -1} onClick={() => setTab(id)}>{label}</button>
          ))}
        </div>
        <div id="fo-gw-panel" role="tabpanel" aria-labelledby={`fo-gw-tab-${tab}`} className="fo-gw-panel">
          {tab === "keys" ? <KeyHistoryTab api={api} people={people} history={hist} breaks={breaks} members={members} projectId={projectId} review={review}
            onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
          {tab === "problems" ? <ProblemsTab api={api} problems={problems} all={allProblems} onAll={setAllProblems} members={hist ?? []}
            onChanged={() => void load()} onProblem={onProblem} run={run} goKeys={() => setTab("keys")} /> : null}
          {tab === "instructor" ? <InstructorTab api={api} members={members} review={review} onChanged={() => void load()} onNotice={onNotice} onProblem={onProblem} /> : null}
        </div>
      </div>
    </Dialog>
  );
}

// ---------------------------------------------------------------------------------------------
// Key history

function KeyHistoryTab({ api, people, history, breaks, members, projectId, review, onChanged, onNotice, onProblem }: {
  api: GroupworkApi; people: PeopleApi; history: MemberKeyHistory[] | null; breaks: KeyBreakView[]; members: MemberView[]; projectId: string; review: boolean;
  onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  if (!history) return <p className="fo-muted" role="status">{t("people.readingTheRecord")}</p>;
  if (!history.length) return <p className="fo-gw-empty"><KeyRound size={16} aria-hidden="true" />{t("gw.keys.none")}</p>;
  const me = members.find((m) => m.is_you);
  // A replaced key waiting for a confirmation, recorded by this computer's person.
  const mine = members.flatMap((m) => m.key_changes).find((k) => k.kind === "replaced" && !k.confirmed_by && me && k.new_person_id === me.person_id);
  return (
    <div className="fo-gw-keys">
      <p className="fo-gw-lead">
        {t("gw.keys.lead")}{" "}
        <InfoTip title={t("gw.tab.keys")} text={t("gw.keys.tip")} anchor="group-key-history" />
      </p>
      {breaks.map((b) => (
        <p key={b.id} className="fo-gw-break" role="note"><ShieldAlert size={16} aria-hidden="true" /><span>{b.words}</span></p>
      ))}
      {mine && !review ? <LostKeyPanel api={api} projectId={projectId} member={mine.person_id} name={mine.name} fingerprint={mine.new_fingerprint}
        onChanged={onChanged} onNotice={onNotice} onProblem={onProblem} /> : null}
      {history.map((h) => (
        <section key={h.person_id} className="fo-gw-member" aria-labelledby={`fo-gw-m-${h.person_id}`}>
          <h3 id={`fo-gw-m-${h.person_id}`}>
            {h.name}
            <span className="fo-tag">{ROLE_WORD[h.role]}</span>
            {members.find((m) => m.person_id === h.person_id)?.is_you ? <span className="fo-tag">{t("people.you")}</span> : null}
            <span className="fo-muted">{t("gw.keys.now")} <span className="fo-people-fp">{h.current_fingerprint}</span></span>
          </h3>
          {!h.verified ? <p className="fo-gw-warn" role="note"><AlertTriangle size={14} aria-hidden="true" />{t("gw.keys.notVerified")}</p> : null}
          <ol className="fo-gw-steps">
            {h.events.map((e, i) => (
              <li key={`${e.kind}-${e.id ?? i}`} data-kind={e.kind}>
                <div className="fo-gw-step-head">
                  {e.kind === "break" ? <ShieldAlert size={14} aria-hidden="true" /> : e.kind === "confirmed" ? <CircleCheck size={14} aria-hidden="true" /> : <KeyRound size={14} aria-hidden="true" />}
                  <strong>{keyEventWords(e)}</strong>
                  <span className="fo-muted">{when(e.at)}</span>
                </div>
                <div className="fo-muted">{signedWords(e)}{e.kind !== "confirmed" ? ` ${t("gw.keys.recordedBy", { by: e.recorded_by })}` : ""}</div>
                {e.kind === "replaced" ? (
                  <div className={e.confirmed_by ? "fo-muted" : "fo-gw-warn"}>
                    {e.confirmed_by ? t("gw.keys.confirmedBy", { by: e.confirmed_by, when: when(e.confirmed_at) }) : t("gw.keys.unconfirmed")}
                  </div>
                ) : null}
                {e.kind === "break" && e.note ? <div className="fo-gw-warn">{t("gw.keys.reason", { reason: e.note })}</div> : null}
                {e.kind === "replaced" && !e.confirmed_by && e.id ? (
                  <ConfirmActions api={api} people={people} replacementId={e.id} memberId={h.person_id} name={h.name} fingerprint={e.fingerprint} me={me ?? null}
                    members={members} projectId={projectId} review={review} onChanged={onChanged} onNotice={onNotice} onProblem={onProblem} />
                ) : null}
              </li>
            ))}
          </ol>
        </section>
      ))}
    </div>
  );
}

/** For someone else's replaced key: confirm here (a member holding the project) or sign a
 *  confirmation to give the student (an instructor, or anyone reviewing a copy). */
function ConfirmActions({ api, people, replacementId, memberId, name, fingerprint, me, members, projectId, review, onChanged, onNotice, onProblem }: {
  api: GroupworkApi; people: PeopleApi; replacementId: string; memberId: string; name: string; fingerprint: string; me: MemberView | null; members: MemberView[];
  projectId: string; review: boolean; onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [code, setCode] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const change = members.flatMap((m) => m.key_changes).find((k) => k.id === replacementId);
  // Nobody confirms their own new key, or a key replacing their own.
  // Offered once, under the member whose key it replaces.
  if (!me || !change || change.person_id !== memberId || change.new_person_id === me.person_id || change.person_id === me.person_id) return null;
  const sign = async () => {
    setBusy(true);
    try { const c = await api.confirmCode(replacementId); setCode(c); announce(t("gw.confirm.signed", { name })); }
    catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const copy = async () => {
    if (!code) return;
    try { await navigator.clipboard.writeText(code); onNotice(t("gw.confirm.copied")); announce(t("gw.confirm.copied")); } catch { onProblem(t("gw.copyFailed")); }
  };
  return (
    <div className="fo-gw-confirm">
      <p className="fo-muted">{t("gw.confirm.compare", { name, fp: fingerprint })}</p>
      <div className="fo-gw-actions">
        {!review && me.role !== "instructor" ? (
          <button type="button" className="fo-secondary" disabled={busy} onClick={() => {
            setBusy(true);
            people.confirmKey(projectId, replacementId).then(() => { const tx = t("people.confirmedNewKey", { name, fingerprint }); onNotice(tx); announce(tx); onChanged(); },
              (e) => onProblem(failureText(e))).finally(() => setBusy(false));
          }}><CircleCheck size={14} aria-hidden="true" />{t("gw.confirm.here")}</button>
        ) : null}
        <button type="button" className="fo-secondary" disabled={busy || !api.canSign} title={api.canSign ? undefined : t("gw.desktopOnly")} onClick={() => void sign()}>
          <Signature size={14} aria-hidden="true" />{t("gw.confirm.sign")}</button>
      </div>
      {code ? (
        <div className="fo-gw-code">
          <label htmlFor={`fo-gw-code-${replacementId}`} className="fo-muted">{t("gw.confirm.codeLabel", { name })}</label>
          <textarea id={`fo-gw-code-${replacementId}`} readOnly rows={3} value={code} onFocus={(e) => e.currentTarget.select()} />
          <button type="button" className="fo-secondary" onClick={() => void copy()}><Copy size={14} aria-hidden="true" />{t("gw.copy")}</button>
        </div>
      ) : null}
    </div>
  );
}

/** Your replaced key, waiting: paste a signed confirmation, or continue under a new key. */
function LostKeyPanel({ api, projectId, member, name, fingerprint, onChanged, onNotice, onProblem }: {
  api: GroupworkApi; projectId: string; member: string; name: string; fingerprint: string;
  onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [code, setCode] = useState("");
  const [opts, setOpts] = useState<{ students: string[]; instructors: string[] } | null>(null);
  const [breaking, setBreaking] = useState(false);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.lostKeyOptions(member).then(setOpts, () => setOpts(null)); }, [api, member]);
  const record = async () => {
    setBusy(true);
    try { await api.confirmSigned(projectId, code.trim()); const tx = t("gw.lost.recorded", { name }); onNotice(tx); announce(tx); setCode(""); onChanged(); }
    catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const doBreak = async () => {
    setBusy(true);
    try { await api.keyBreak(member, reason.trim()); const tx = t("gw.lost.breakDone", { name }); onNotice(tx); announce(tx); setBreaking(false); onChanged(); }
    catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const nobody = opts != null && !opts.students.length && !opts.instructors.length;
  const who = opts ? [...opts.instructors.map((n) => t("gw.lost.instructorName", { name: n })), ...opts.students].join(", ") : "";
  return (
    <section className="fo-gw-lost" aria-labelledby="fo-gw-lost-h">
      <h3 id="fo-gw-lost-h"><KeyRound size={14} aria-hidden="true" />{t("gw.lost.title", { name })}</h3>
      <p className="fo-muted">{t("gw.lost.waiting", { fp: fingerprint })}{who ? ` ${t("gw.lost.who", { who })}` : ""}</p>
      <form className="fo-gw-paste" onSubmit={(e) => { e.preventDefault(); if (code.trim()) void record(); }}>
        <label htmlFor="fo-gw-paste" className="fo-muted">{t("gw.lost.pasteLabel")}</label>
        <textarea id="fo-gw-paste" rows={3} value={code} spellCheck={false} onChange={(e) => setCode(e.target.value)} />
        <button type="submit" className="fo-primary" disabled={!code.trim() || busy}><CircleCheck size={14} aria-hidden="true" />{t("gw.lost.record")}</button>
      </form>
      {nobody && !breaking ? (
        <div className="fo-gw-actions">
          <button type="button" className="fo-secondary" disabled={!api.canSign} onClick={() => setBreaking(true)}>
            <ShieldAlert size={14} aria-hidden="true" />{t("gw.lost.continue")}</button>
          <InfoTip title={t("gw.lost.continue")} text={t("gw.lost.continueTip")} anchor="key-breaks" />
        </div>
      ) : null}
      {nobody && breaking ? (
        <form className="fo-people-confirm" aria-labelledby="fo-gw-break-q" onSubmit={(e) => { e.preventDefault(); if (reason.trim()) void doBreak(); }}>
          <p id="fo-gw-break-q">{t("gw.lost.breakAsk", { name })}</p>
          <label htmlFor="fo-gw-break-reason" className="fo-muted">{t("gw.lost.reason")}</label>
          <textarea id="fo-gw-break-reason" rows={2} maxLength={2000} value={reason} onChange={(e) => setReason(e.target.value)} />
          <div className="fo-pkg-actions">
            <button type="submit" className="fo-primary" disabled={!reason.trim() || busy}>{t("gw.lost.breakDo")}</button>
            <button type="button" className="fo-quiet" onClick={() => setBreaking(false)}>{t("people.cancel")}</button>
          </div>
        </form>
      ) : null}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Problems and fixes

const KIND_WORD = {
  get receive() { return t("gw.kind.receive"); }, get pass() { return t("gw.kind.pass"); }, get import() { return t("gw.kind.import"); },
  get combine() { return t("gw.kind.combine"); }, get key() { return t("gw.kind.key"); },
};

/** The next step's button: label and the command it runs (none: no button). */
export function nextStepAction(step: NextStep, kind: GroupProblem["kind"]): { label: string; command: string | "keys" | "compare" } | null {
  switch (step) {
    case "compare_fingerprints": return { label: t("gw.next.compare"), command: "compare" };
    case "open_separate": return { label: t("gw.next.separate"), command: "receive" };
    case "combine": return { label: t("gw.next.combine"), command: "receive" };
    case "ask_confirm": case "ask_instructor": return { label: t("gw.next.paste"), command: "keys" };
    case "write_name": return { label: t("gw.next.name"), command: "group" };
    case "try_again": return kind === "receive" ? { label: t("gw.next.again"), command: "receive" } : null;
    default: return null;
  }
}

function ProblemsTab({ api, problems, all, onAll, members, onChanged, onProblem, run, goKeys }: {
  api: GroupworkApi; problems: GroupProblem[] | null; all: boolean; onAll: (all: boolean) => void; members: MemberKeyHistory[];
  onChanged: () => void; onProblem: (tx: string) => void; run: (id: string) => void; goKeys: () => void;
}) {
  const t = useT();
  const [comparing, setComparing] = useState<string | null>(null);
  if (!problems) return <p className="fo-muted" role="status">{t("people.readingTheRecord")}</p>;
  return (
    <div className="fo-gw-problems">
      <p className="fo-gw-lead">{t("gw.problems.lead")}{" "}<InfoTip title={t("gw.tab.problems")} text={t("gw.problems.tip")} anchor="problems-and-fixes" /></p>
      <label className="fo-check"><input type="checkbox" checked={all} onChange={(e) => onAll(e.target.checked)} /><span>{t("gw.problems.all")}</span></label>
      {!problems.length ? <p className="fo-gw-empty"><CircleCheck size={16} aria-hidden="true" />{t("gw.problems.none")}</p> : (
        <ul className="fo-gw-list">
          {problems.map((p) => {
            const next = nextStepAction(p.next_step, p.kind);
            const done = p.resolved_at != null;
            return (
              <li key={p.id} data-resolved={done ? "" : undefined}>
                <div className="fo-gw-step-head">
                  <FileWarning size={14} aria-hidden="true" />
                  <strong>{KIND_WORD[p.kind]}</strong>
                  <span className="fo-muted">{when(p.at)}</span>
                  {done ? <span className="fo-tag" data-tone={p.fixed_by ? "ok" : undefined}>{p.fixed_by ? t("gw.problems.fixed") : t("gw.problems.dealt")}</span> : null}
                </div>
                {done && p.fixed_by ? <p className="fo-gw-fixed" role="note"><CircleCheck size={14} aria-hidden="true" />{t("gw.problems.fixedBy", { fix: p.fixed_by })}</p> : null}
                <div className="fo-muted">{[p.project_name, p.file_name, p.other_name ? t("gw.problems.with", { name: p.other_name }) : ""].filter(Boolean).join(" · ")}</div>
                <p className="fo-gw-reason">{p.reason}</p>
                {comparing === p.id ? (
                  <table className="fo-people-table">
                    <caption className="fo-muted">{t("gw.problems.compareCaption")}</caption>
                    <thead><tr><th scope="col">{t("people.person")}</th><th scope="col">{t("gw.fingerprint")}</th></tr></thead>
                    <tbody>
                      {(p.fingerprints.length ? p.fingerprints : members.map((m) => [m.name, m.current_fingerprint] as [string, string])).map(([who, fp]) => (
                        <tr key={`${who}${fp}`}><th scope="row">{who}</th><td className="fo-people-fp">{fp}</td></tr>
                      ))}
                    </tbody>
                  </table>
                ) : null}
                <div className="fo-gw-actions">
                  {next && !done ? (
                    <button type="button" className="fo-secondary" onClick={() => {
                      if (next.command === "compare") setComparing(comparing === p.id ? null : p.id);
                      else if (next.command === "keys") goKeys();
                      else run(next.command);
                    }} aria-expanded={next.command === "compare" ? comparing === p.id : undefined}>
                      <History size={14} aria-hidden="true" />{next.label}</button>
                  ) : null}
                  {!done ? (
                    <button type="button" className="fo-quiet" onClick={() => { api.resolveProblem(p.id).then(() => { announce(t("gw.problems.markedDone")); onChanged(); }, (e) => onProblem(failureText(e))); }}>
                      <CircleCheck size={14} aria-hidden="true" />{t("gw.problems.markDone")}</button>
                  ) : null}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------------------------
// Instructor

async function fingerprintOf(hexKey: string): Promise<string | null> {
  if (!/^[0-9a-f]{64}$/.test(hexKey) || !globalThis.crypto?.subtle) return null;
  const bytes = new Uint8Array(hexKey.match(/../g)!.map((h) => parseInt(h, 16)));
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)).slice(0, 8);
  const h = [...d].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `${h.slice(0, 4)}-${h.slice(4, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}`;
}

/** A key card's parts, for showing before it is added (the core checks it again). */
export function readCard(card: string): { person: string; key: string; name: string } | null {
  const m = /^folio-key\/1:(psn_[0-9a-f]+):([0-9a-f]{64}):(.+)$/.exec(card.trim());
  return m ? { person: m[1]!, key: m[2]!, name: m[3]!.trim() } : null;
}

function InstructorTab({ api, members, review, onChanged, onNotice, onProblem }: {
  api: GroupworkApi; members: MemberView[]; review: boolean; onChanged: () => void; onNotice: (tx: string) => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [card, setCard] = useState<string | null>(null);
  const [paste, setPaste] = useState("");
  const [fp, setFp] = useState<string | null>(null);
  const [compared, setCompared] = useState(false);
  const [busy, setBusy] = useState(false);
  useEffect(() => { api.keyCard().then(setCard, () => setCard(null)); }, [api]);
  const parsed = readCard(paste);
  useEffect(() => { setCompared(false); if (parsed) void fingerprintOf(parsed.key).then(setFp); else setFp(null); }, [paste]); // eslint-disable-line react-hooks/exhaustive-deps
  const teachers = members.filter((m) => m.role === "instructor");
  const isOwner = members.some((m) => m.is_you && m.role === "owner");
  const add = async () => {
    setBusy(true);
    try { await api.addInstructor(paste.trim()); const tx = t("gw.inst.added", { name: parsed?.name ?? "" }); onNotice(tx); announce(tx); setPaste(""); onChanged(); }
    catch (e) { onProblem(failureText(e)); } finally { setBusy(false); }
  };
  const copy = async () => {
    if (!card) return;
    try { await navigator.clipboard.writeText(card); onNotice(t("gw.inst.cardCopied")); announce(t("gw.inst.cardCopied")); } catch { onProblem(t("gw.copyFailed")); }
  };
  return (
    <div className="fo-gw-inst">
      <p className="fo-gw-lead">{t("gw.inst.lead")}{" "}<InfoTip title={t("gw.tab.instructor")} text={t("gw.inst.tip")} anchor="instructor-role" /></p>
      <section aria-labelledby="fo-gw-inst-list">
        <h3 id="fo-gw-inst-list"><GraduationCap size={14} aria-hidden="true" />{t("gw.inst.listTitle")}</h3>
        {teachers.length ? (
          <ul className="fo-people-list">
            {teachers.map((m) => <li key={m.person_id}><strong>{m.display_name}</strong>{m.is_you ? <span className="fo-tag">{t("people.you")}</span> : null} <span className="fo-muted">{t("people.key")} <span className="fo-people-fp">{m.fingerprint}</span> · {t("gw.inst.since", { when: when(m.joined_at) })}</span></li>)}
          </ul>
        ) : <p className="fo-gw-empty"><GraduationCap size={16} aria-hidden="true" />{t("gw.inst.none")}</p>}
      </section>
      <section aria-labelledby="fo-gw-card">
        <h3 id="fo-gw-card"><KeyRound size={14} aria-hidden="true" />{t("gw.inst.cardTitle")}</h3>
        <p className="fo-muted">{t("gw.inst.cardLead")}</p>
        {card ? <>
          <label htmlFor="fo-gw-mycard" className="fo-muted">{t("gw.inst.cardLabel")}</label>
          <textarea id="fo-gw-mycard" readOnly rows={2} value={card} onFocus={(e) => e.currentTarget.select()} />
          <div className="fo-gw-actions"><button type="button" className="fo-secondary" onClick={() => void copy()}><Copy size={14} aria-hidden="true" />{t("gw.inst.copyCard")}</button></div>
        </> : null}
      </section>
      {isOwner && !review ? (
        <section aria-labelledby="fo-gw-add">
          <h3 id="fo-gw-add"><GraduationCap size={14} aria-hidden="true" />{t("gw.inst.addTitle")}</h3>
          <form className="fo-gw-paste" onSubmit={(e) => { e.preventDefault(); if (parsed && compared) void add(); }}>
            <label htmlFor="fo-gw-card-in" className="fo-muted">{t("gw.inst.pasteLabel")}</label>
            <textarea id="fo-gw-card-in" rows={2} spellCheck={false} value={paste} onChange={(e) => setPaste(e.target.value)} />
            {paste.trim() && !parsed ? <p className="fo-gw-warn" role="alert">{t("gw.inst.notCard")}</p> : null}
            {parsed ? <>
              <p>{t("gw.inst.preview", { name: parsed.name, fp: fp ?? "…" })}</p>
              <label className="fo-check"><input type="checkbox" checked={compared} onChange={(e) => setCompared(e.target.checked)} /><span>{t("gw.inst.compared", { name: parsed.name, fp: fp ?? "…" })}</span></label>
            </> : null}
            <div className="fo-gw-actions">
              <button type="submit" className="fo-primary" disabled={!parsed || !compared || busy || !api.canSign} title={api.canSign ? undefined : t("gw.desktopOnly")}>
                <GraduationCap size={14} aria-hidden="true" />{t("gw.inst.add")}</button>
            </div>
          </form>
        </section>
      ) : null}
    </div>
  );
}

// Claims: what kind of statement each one is (the student's call), what bears on it, whether it
// is contested, and what it still needs. Standing is the core's, computed by stated rules.
//
// Links are stored on the claim they bear on (ADR-0027): a link on claim X pointing at Y with
// "supports", "challenges" or "qualifies" reads "Y supports/challenges/qualifies X"; with
// "rests on" it reads "X rests on Y" (X follows from Y). Every link is said in those words, with
// both ends named, so its direction is never left to a picture. The assistant's proposed links
// count for nothing until the student accepts them; rejecting one needs a reason.
import { useState } from "react";
import { MessageSquareQuote } from "lucide-react";
import { Badge, PanelHeader } from "../components/guide.tsx";
import { Why } from "./Guide.tsx";
import type { ClaimKind } from "../contracts/ClaimKind";
import type { ClaimLinkView } from "../contracts/ClaimLinkView";
import type { ClaimRelation } from "../contracts/ClaimRelation";
import type { ClaimView } from "../contracts/ClaimView";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { LinkTarget } from "../contracts/LinkTarget";
import { CLAIM_KINDS, claimLabel, placeOf, type ResearchApi } from "../data/research.ts";
import { MoreMenu } from "./MoreMenu.tsx";
import "./claims.css";

const clip = (s: string, n = 70) => (s.length > n ? s.slice(0, n - 1).trimEnd() + "…" : s);

/** How each relation is offered when linking, said from the claim being linked. */
export const RELATIONS: { relation: ClaimRelation; label: string }[] = [
  { relation: "supports", label: "supports this claim" },
  { relation: "challenges", label: "challenges this claim" },
  { relation: "qualifies", label: "qualifies this claim (limits it or adds a condition)" },
  { relation: "rests_on", label: "is what this claim rests on (it follows from it)" },
];

/** The words for one end of a link: a claim's text or a passage's words and place. */
export function nameOf(t: LinkTarget, claims: ClaimView[], evidence: EvidenceView[]): string {
  if (t.type === "claim") {
    const c = claims.find((x) => x.id === t.id);
    return c ? `“${clip(c.text)}”` : "a claim no longer listed";
  }
  const e = evidence.find((x) => x.id === t.id);
  if (!e) return "evidence no longer listed";
  if (e.kind === "observation") return `your observation “${clip(e.text, 60)}”`;
  return `“${clip(e.text, 60)}” (${placeOf(e)})`;
}

/** A link on claim `on` in plain words, direction stated: "B challenges A", "A rests on B". */
export function linkSentence(on: ClaimView, relation: ClaimRelation, target: LinkTarget, claims: ClaimView[], evidence: EvidenceView[]): string {
  const x = `“${clip(on.text)}”`;
  const y = nameOf(target, claims, evidence);
  switch (relation) {
    case "supports": return `${y} supports ${x}`;
    case "challenges": return `${y} challenges ${x}`;
    case "qualifies": return `${y} qualifies ${x}`;
    case "rests_on": return `${x} rests on ${y}`;
  }
}

type Api = Pick<ResearchApi, "linkClaim" | "decideLink" | "setClaimKind" | "withdrawClaim"> & Partial<Pick<ResearchApi, "withdrawLink">>;

export function ClaimsPanel({ claims, evidence, onCreate, api, projectId, onProblem, onChanged }: {
  claims: ClaimView[]; evidence: EvidenceView[];
  onCreate: (text: string, kind: ClaimKind, evidence: string[]) => Promise<boolean>;
  /** Linking, deciding, kinds and withdrawing; without it the panel only lists and adds. */
  api?: Api | null | undefined;
  projectId?: string | null | undefined;
  onProblem?: (e: unknown) => void;
  onChanged?: () => void;
}) {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<ClaimKind>("paraphrase");
  const [picked, setPicked] = useState<string[]>([]);
  const usable = evidence.filter((e) => e.state === "accepted");
  const words = (id: string) => evidence.find((e) => e.id === id)?.text ?? "";
  const submit = async () => {
    if (await onCreate(text.trim(), kind, picked)) { setText(""); setPicked([]); }
  };
  const live = claims.filter((c) => !c.withdrawn);
  const withdrawn = claims.filter((c) => c.withdrawn);
  const act = api && projectId ? async (f: (a: Api, p: string) => Promise<unknown>) => {
    try { await f(api, projectId); onChanged?.(); return true; } catch (e) { onProblem?.(e); return false; }
  } : null;
  return (
    <section className="fo-claims" aria-label="Claims">
      <PanelHeader icon={MessageSquareQuote} title="Claims" level={3} help={<Why concept="claims" />} />
      {live.length === 0 ? <p className="fo-muted fo-claims-empty">No claims yet. A claim is a statement your paper makes; write one below, say what kind it is and what evidence it rests on.</p> : null}
      <ul className="fo-evidence">
        {live.map((c) => (
          <ClaimItem key={c.id} c={c} claims={claims} evidence={evidence} act={act} />
        ))}
      </ul>
      {withdrawn.length ? (
        <details className="fo-claims-withdrawn">
          <summary>{withdrawn.length === 1 ? "1 withdrawn claim" : `${withdrawn.length} withdrawn claims`} (kept in the record)</summary>
          <ul>{withdrawn.map((c) => <li key={c.id} className="fo-muted">{c.text}</li>)}</ul>
        </details>
      ) : null}
      <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void submit(); }}>
        <label htmlFor="fo-claim-text" className="fo-label">New claim</label>
        <textarea id="fo-claim-text" value={text} onChange={(e) => setText(e.target.value)} rows={3} maxLength={4000} placeholder="What does your paper assert?" />
        <label htmlFor="fo-claim-kind" className="fo-muted">What kind of statement is it?</label>
        <select id="fo-claim-kind" value={kind} onChange={(e) => setKind(e.target.value as ClaimKind)}>
          {CLAIM_KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label} — {k.hint}</option>)}
        </select>
        {usable.length ? (
          <fieldset className="fo-rests">
            <legend className="fo-muted">It rests on</legend>
            {usable.map((e) => (
              <label key={e.id}>
                <input type="checkbox" checked={picked.includes(e.id)}
                  onChange={(ev) => setPicked((p) => ev.target.checked ? [...p, e.id] : p.filter((x) => x !== e.id))} />
                <span>{words(e.id).length > 70 ? words(e.id).slice(0, 70) + "…" : words(e.id)}</span>
              </label>
            ))}
          </fieldset>
        ) : null}
        <button type="submit" className="fo-primary" disabled={!text.trim()}>Add claim</button>
      </form>
    </section>
  );
}

type Act = ((f: (a: Api, p: string) => Promise<unknown>) => Promise<boolean>) | null;

function ClaimItem({ c, claims, evidence, act }: { c: ClaimView; claims: ClaimView[]; evidence: EvidenceView[]; act: Act }) {
  const [linking, setLinking] = useState(false);
  const [kindOpen, setKindOpen] = useState(false);
  const [newKind, setNewKind] = useState<ClaimKind>(c.kind);
  const [confirmWithdraw, setConfirmWithdraw] = useState(false);
  const shownLinks = c.links.filter((l) => l.state !== "rejected");
  const rejected = c.links.filter((l) => l.state === "rejected");
  return (
    <li id={`fo-claim-${c.id}`} tabIndex={-1} className="fo-ev">
      <div className="fo-ev-words">{c.text}</div>
      <div className="fo-ev-meta">
        <Badge kind={c.kind_basis === "suggested" ? "info" : "declared"}>{claimLabel(c.kind)}</Badge>
        {c.kind_basis === "suggested" ? <Badge kind="suggested">Kind suggested, not confirmed</Badge> : null}
        {c.suggested_kind ? <Badge kind="ai">Assistant suggests: {claimLabel(c.suggested_kind)}</Badge> : null}
        {c.kind === "quotation" && c.standing.found_word_for_word > 0 ? <Badge kind="found">Found word for word</Badge> : null}
        {c.standing.contested ? <Badge kind="contested">Contested</Badge> : null}
        {c.standing.tentative ? <Badge kind="warn">Tentative</Badge> : null}
      </div>
      <div className="fo-muted">
        {c.standing.evidence === 0 ? "Rests on no evidence" : `Rests on ${c.standing.evidence} evidence from ${c.standing.sources} ${c.standing.sources === 1 ? "source" : "sources"}`}
      </div>
      {c.standing.gaps.length ? (
        <ul className="fo-gaps">{c.standing.gaps.map((g) => <li key={g}>{g}</li>)}</ul>
      ) : null}
      {shownLinks.length ? (
        <ul className="fo-claim-links" aria-label="Links">
          {shownLinks.map((l) => <LinkItem key={l.id} c={c} l={l} claims={claims} evidence={evidence} act={act} />)}
        </ul>
      ) : null}
      {c.withdrawn_links?.length ? (
        <details className="fo-claim-small">
          <summary>{c.withdrawn_links.length === 1 ? "1 link withdrawn" : `${c.withdrawn_links.length} links withdrawn`} (kept in the record)</summary>
          <ul className="fo-history" aria-label="Withdrawn links">
            {c.withdrawn_links.map((w) => (
              <li key={w.link.id}>
                <del>{linkSentence(c, w.link.relation, w.link.target, claims, evidence)}</del> · withdrawn {new Date(Number(w.withdrawn_at)).toLocaleDateString()}: {w.withdraw_reason}
                {w.replaced_by ? " · replaced by the link above" : ""}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {rejected.length ? <div className="fo-muted fo-claim-small">{rejected.length === 1 ? "1 suggested link rejected" : `${rejected.length} suggested links rejected`} (kept in the record)</div> : null}
      {act ? (
        <div className="fo-claim-actions">
          {(c.kind_basis === "suggested" || c.suggested_kind) ? (
            <button type="button" className="fo-secondary"
              onClick={() => void act((a, p) => a.setClaimKind(p, c, c.suggested_kind ?? c.kind))}>
              Accept the suggested kind: {claimLabel(c.suggested_kind ?? c.kind)}
            </button>
          ) : null}
          <button type="button" className="fo-link" aria-expanded={linking} onClick={() => setLinking((v) => !v)}>Link…</button>
          <button type="button" className="fo-link" aria-expanded={kindOpen} onClick={() => { setNewKind(c.kind); setKindOpen((v) => !v); }}>Change kind</button>
          <button type="button" className="fo-link" onClick={() => setConfirmWithdraw(true)}>Withdraw</button>
        </div>
      ) : null}
      {act && kindOpen ? (
        <form className="fo-claim-inline" onSubmit={(e) => { e.preventDefault(); void act((a, p) => a.setClaimKind(p, c, newKind)).then((ok) => { if (ok) setKindOpen(false); }); }}>
          <label className="fo-field"><span>What kind of statement is it?</span>
            <select value={newKind} onChange={(e) => setNewKind(e.target.value as ClaimKind)}>
              {CLAIM_KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label} — {k.hint}</option>)}
            </select>
          </label>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-link" onClick={() => setKindOpen(false)}>Cancel</button>
            <button type="submit" className="fo-primary" disabled={newKind === c.kind && c.kind_basis === "declared"}>Set kind</button>
          </div>
        </form>
      ) : null}
      {act && linking ? <LinkForm c={c} claims={claims} evidence={evidence} act={act} onDone={() => setLinking(false)} /> : null}
      {act && confirmWithdraw ? (
        <div className="fo-claim-inline" role="group" aria-label="Withdraw this claim">
          <p>Withdraw this claim? It stays in the record, marked withdrawn, with its links. It can no longer be changed or cited.</p>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-link" onClick={() => setConfirmWithdraw(false)}>Keep it</button>
            <button type="button" className="fo-primary" onClick={() => void act((a, p) => a.withdrawClaim(p, c)).then(() => setConfirmWithdraw(false))}>Withdraw claim</button>
          </div>
        </div>
      ) : null}
    </li>
  );
}

function LinkItem({ c, l, claims, evidence, act }: { c: ClaimView; l: ClaimLinkView; claims: ClaimView[]; evidence: EvidenceView[]; act: Act }) {
  const [rejecting, setRejecting] = useState(false);
  const [why, setWhy] = useState("");
  /** The rare change: withdraw this link (`same`) or change how it bears (another relation). */
  const [changing, setChanging] = useState<null | "withdraw" | "relation">(null);
  const [newRelation, setNewRelation] = useState<ClaimRelation>(l.relation === "supports" ? "qualifies" : "supports");
  const [reason, setReason] = useState("");
  const sentence = linkSentence(c, l.relation, l.target, claims, evidence);
  const proposed = l.state === "proposed";
  return (
    <li className="fo-claim-link" data-basis={l.basis}>
      <span>{sentence}</span>
      <span className="fo-claim-small">
        {proposed ? <span className="fo-tag" data-tone="warn">Suggested by the assistant · counts for nothing until you accept it</span>
          : l.suggested_by ? <span className="fo-tag">Suggested by the assistant, accepted by you</span>
          : <span className="fo-tag">Yours</span>}
        {l.reason ? <span className="fo-muted"> {proposed ? "Why: " : ""}{l.reason}</span> : null}
        {!proposed && l.state === "accepted" && act && !c.withdrawn ? (
          <MoreMenu label="More for this link" items={[
            { label: "Withdraw this link…", onSelect: () => setChanging("withdraw") },
            { label: "Change how it bears…", onSelect: () => setChanging("relation") },
          ]} />
        ) : null}
      </span>
      {changing && act ? (
        <form className="fo-claim-inline" aria-label={changing === "withdraw" ? "Withdraw this link" : "Change how it bears"} onSubmit={(e) => {
          e.preventDefault();
          if (!reason.trim()) return;
          void act((a, p) => a.withdrawLink ? a.withdrawLink(p, l.id, reason.trim(), changing === "relation" ? newRelation : undefined) : Promise.reject(new Error("unavailable")))
            .then((ok) => { if (ok) { setChanging(null); setReason(""); } });
        }}>
          {changing === "relation" ? (
            <label className="fo-field"><span>How it bears on this claim now</span>
              <select value={newRelation} onChange={(e) => setNewRelation(e.target.value as ClaimRelation)}>
                {RELATIONS.filter((r) => r.relation !== l.relation).map((r) => <option key={r.relation} value={r.relation}>It {r.label}</option>)}
              </select>
            </label>
          ) : null}
          {changing === "relation" ? <p className="fo-claim-reads">Reads: {linkSentence(c, newRelation, l.target, claims, evidence)}</p> : null}
          <label className="fo-field"><span>Why (kept in the record)</span>
            <input value={reason} maxLength={1000} onChange={(e) => setReason(e.target.value)} autoFocus /></label>
          <p className="fo-muted">The link stays in the claim's history, marked withdrawn{changing === "relation" ? ", and a new link is made in its place" : ""}.</p>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-link" onClick={() => setChanging(null)}>Cancel</button>
            <button type="submit" className="fo-primary" disabled={!reason.trim()}>{changing === "withdraw" ? "Withdraw link" : "Change link"}</button>
          </div>
        </form>
      ) : null}
      {proposed && act ? (
        rejecting ? (
          <form className="fo-claim-inline" onSubmit={(e) => { e.preventDefault(); if (why.trim()) void act((a, p) => a.decideLink(p, l.id, false, why.trim())); }}>
            <label className="fo-field"><span>Why reject it?</span>
              <input value={why} maxLength={1000} onChange={(e) => setWhy(e.target.value)} autoFocus /></label>
            <div className="fo-dialog-actions">
              <button type="button" className="fo-link" onClick={() => setRejecting(false)}>Cancel</button>
              <button type="submit" className="fo-primary" disabled={!why.trim()}>Reject link</button>
            </div>
          </form>
        ) : (
          <span className="fo-claim-decide">
            <button type="button" className="fo-secondary" aria-label={`Accept: ${sentence}`} onClick={() => void act((a, p) => a.decideLink(p, l.id, true))}>Accept</button>
            <button type="button" className="fo-link" aria-label={`Reject: ${sentence}`} onClick={() => setRejecting(true)}>Reject</button>
          </span>
        )
      ) : null}
    </li>
  );
}

function LinkForm({ c, claims, evidence, act, onDone }: { c: ClaimView; claims: ClaimView[]; evidence: EvidenceView[]; act: NonNullable<Act>; onDone: () => void }) {
  const [relation, setRelation] = useState<ClaimRelation>("supports");
  const [to, setTo] = useState("");
  const [reason, setReason] = useState("");
  const others = claims.filter((x) => !x.withdrawn && x.id !== c.id);
  const usable = evidence.filter((e) => e.state === "accepted");
  const target: LinkTarget | null = !to ? null : to.startsWith("claim:") ? { type: "claim", id: to.slice(6) } : { type: "evidence", id: to.slice(9) };
  const id = `fo-link-${c.id}`;
  return (
    <form className="fo-claim-inline" aria-label="Link this claim" onSubmit={(e) => {
      e.preventDefault();
      if (target) void act((a, p) => a.linkClaim(p, c, relation, target, reason.trim() || undefined)).then((ok) => { if (ok) onDone(); });
    }}>
      <label className="fo-field"><span>What bears on it</span>
        <select id={`${id}-to`} value={to} onChange={(e) => setTo(e.target.value)}>
          <option value="">Choose a claim or evidence…</option>
          {others.length ? <optgroup label="Claims">{others.map((x) => <option key={x.id} value={`claim:${x.id}`}>{clip(x.text, 90)}</option>)}</optgroup> : null}
          {usable.length ? <optgroup label="Evidence">{usable.map((e) => <option key={e.id} value={`evidence:${e.id}`}>{clip(e.text, 80)}{e.kind === "observation" ? "" : ` (${placeOf(e)})`}</option>)}</optgroup> : null}
        </select>
      </label>
      <label className="fo-field"><span>How it bears on this claim</span>
        <select id={`${id}-rel`} value={relation} onChange={(e) => setRelation(e.target.value as ClaimRelation)}>
          {RELATIONS.map((r) => <option key={r.relation} value={r.relation}>It {r.label}</option>)}
        </select>
      </label>
      <label className="fo-field"><span>Why (optional)</span>
        <input value={reason} maxLength={1000} onChange={(e) => setReason(e.target.value)} /></label>
      <p className="fo-claim-reads" aria-live="polite">{target ? <>Reads: {linkSentence(c, relation, target, claims, evidence)}</> : "Choose what bears on this claim."}</p>
      <div className="fo-dialog-actions">
        <button type="button" className="fo-link" onClick={onDone}>Cancel</button>
        <button type="submit" className="fo-primary" disabled={!target}>Add link</button>
      </div>
    </form>
  );
}

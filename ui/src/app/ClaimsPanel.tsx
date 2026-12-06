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
import { InfoTip } from "./chrome/InfoTip.tsx";
import { concept as conceptText } from "./concepts.ts";
import type { ClaimKind } from "../contracts/ClaimKind";
import type { ClaimLinkView } from "../contracts/ClaimLinkView";
import type { ClaimRelation } from "../contracts/ClaimRelation";
import type { ClaimView } from "../contracts/ClaimView";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { LinkTarget } from "../contracts/LinkTarget";
import { CLAIM_KINDS, claimLabel, placeOf, type ResearchApi } from "../data/research.ts";
import { MoreMenu } from "./MoreMenu.tsx";
import { t, useT } from "../i18n/index.ts";
import "./claims.css";

const clip = (s: string, n = 70) => (s.length > n ? s.slice(0, n - 1).trimEnd() + "…" : s);

/** How each relation is offered when linking, said from the claim being linked. */
export const RELATIONS: { relation: ClaimRelation; label: string }[] = [
  { relation: "supports", get label() { return t("claims.supportsThisClaim"); } },
  { relation: "challenges", get label() { return t("claims.challengesThisClaim"); } },
  { relation: "qualifies", get label() { return t("claims.qualifiesThisClaimLimitsIt"); } },
  { relation: "rests_on", get label() { return t("claims.isWhatThisClaimRests"); } },
];

/** The words for one end of a link: a claim's text or a passage's words and place. */
/** What a kind of statement is, shown under the kind field (the options hold the name alone). */
const kindHint = (k: ClaimKind): string => CLAIM_KINDS.find((x) => x.kind === k)?.hint ?? "";

export function nameOf(tx: LinkTarget, claims: ClaimView[], evidence: EvidenceView[]): string {
  if (tx.type === "claim") {
    const c = claims.find((x) => x.id === tx.id);
    return c ? `“${clip(c.text)}”` : t("claims.aClaimNoLongerListed");
  }
  const e = evidence.find((x) => x.id === tx.id);
  if (!e) return t("claims.evidenceNoLongerListed");
  if (e.kind === "observation") return t("claims.yourObservationQuoted", { text: clip(e.text, 60) });
  return `“${clip(e.text, 60)}” (${placeOf(e)})`;
}

/** A link on claim `on` in plain words, direction stated: "B challenges A", "A rests on B". */
export function linkSentence(on: ClaimView, relation: ClaimRelation, target: LinkTarget, claims: ClaimView[], evidence: EvidenceView[]): string {
  const x = `“${clip(on.text)}”`;
  const y = nameOf(target, claims, evidence);
  switch (relation) {
    case "supports": return t("claims.linkSupports", { x, y });
    case "challenges": return t("claims.linkChallenges", { x, y });
    case "qualifies": return t("claims.linkQualifies", { x, y });
    case "rests_on": return t("claims.linkRestsOn", { x, y });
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
  const t = useT();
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
    <section className="fo-claims" aria-label={t("claims.claims")}>
      <PanelHeader icon={MessageSquareQuote} title={t("claims.claims")} level={3} help={<InfoTip title={t("claims.claims")} text={conceptText("claims").body[0] ?? ""} anchor="claims" />} />
      {live.length === 0 ? <p className="fo-muted fo-claims-empty">{t("claims.noClaimsYetAClaim")}</p> : null}
      <ul className="fo-evidence">
        {live.map((c) => (
          <ClaimItem key={c.id} c={c} claims={claims} evidence={evidence} act={act} />
        ))}
      </ul>
      {withdrawn.length ? (
        <details className="fo-claims-withdrawn">
          <summary>{withdrawn.length === 1 ? t("claims.1WithdrawnClaim") : t("claims.withdrawnClaims", { withdrawnCount: withdrawn.length })}{" "}{t("claims.keptInTheRecord")}</summary>
          <ul>{withdrawn.map((c) => <li key={c.id} className="fo-muted">{c.text}</li>)}</ul>
        </details>
      ) : null}
      <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void submit(); }}>
        <label htmlFor="fo-claim-text" className="fo-label">{t("claims.newClaim")}</label>
        <textarea id="fo-claim-text" value={text} onChange={(e) => setText(e.target.value)} rows={3} maxLength={4000} placeholder={t("claims.whatDoesYourPaperAssert")} />
        <label htmlFor="fo-claim-kind" className="fo-muted">{t("claims.whatKindOfStatementIs")}</label>
        <select id="fo-claim-kind" value={kind} onChange={(e) => setKind(e.target.value as ClaimKind)} aria-describedby="fo-claim-kind-note">
          {CLAIM_KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label}</option>)}
        </select>
        <p id="fo-claim-kind-note" className="fo-field-note">{kindHint(kind)}</p>
        {usable.length ? (
          <fieldset className="fo-rests">
            <legend className="fo-muted">{t("claims.itRestsOn")}</legend>
            {usable.map((e) => (
              <label key={e.id}>
                <input type="checkbox" checked={picked.includes(e.id)}
                  onChange={(ev) => setPicked((p) => ev.target.checked ? [...p, e.id] : p.filter((x) => x !== e.id))} />
                <span>{words(e.id).length > 70 ? words(e.id).slice(0, 70) + "…" : words(e.id)}</span>
              </label>
            ))}
          </fieldset>
        ) : null}
        <button type="submit" className="fo-primary" disabled={!text.trim()}>{t("claims.addClaim")}</button>
      </form>
    </section>
  );
}

type Act = ((f: (a: Api, p: string) => Promise<unknown>) => Promise<boolean>) | null;

function ClaimItem({ c, claims, evidence, act }: { c: ClaimView; claims: ClaimView[]; evidence: EvidenceView[]; act: Act }) {
  const t = useT();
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
        {c.kind_basis === "suggested" ? <Badge kind="suggested">{t("claims.kindSuggestedNotConfirmed")}</Badge> : null}
        {c.suggested_kind ? <Badge kind="ai">{t("claims.assistantSuggests", { claimLabelCSuggested: claimLabel(c.suggested_kind) })}</Badge> : null}
        {c.kind === "quotation" && c.standing.found_word_for_word > 0 ? <Badge kind="found">{t("claims.foundWordForWord")}</Badge> : null}
        {c.standing.contested ? <Badge kind="contested">{t("claims.contested")}</Badge> : null}
        {c.standing.tentative ? <Badge kind="warn">{t("claims.tentative")}</Badge> : null}
      </div>
      <div className="fo-muted">
        {c.standing.evidence === 0 ? t("claims.restsOnNoEvidence") : t("claims.restsOnEvidenceFrom", { evidence: c.standing.evidence, sources: c.standing.sources })}
      </div>
      {c.standing.gaps.length ? (
        <ul className="fo-gaps">{c.standing.gaps.map((g) => <li key={g}>{g}</li>)}</ul>
      ) : null}
      {shownLinks.length ? (
        <ul className="fo-claim-links" aria-label={t("claims.links")}>
          {shownLinks.map((l) => <LinkItem key={l.id} c={c} l={l} claims={claims} evidence={evidence} act={act} />)}
        </ul>
      ) : null}
      {c.withdrawn_links?.length ? (
        <details className="fo-claim-small">
          <summary>{c.withdrawn_links.length === 1 ? t("claims.1LinkWithdrawn") : t("claims.linksWithdrawn", { withdrawn_linksCount: c.withdrawn_links.length })}{" "}{t("claims.keptInTheRecord")}</summary>
          <ul className="fo-history" aria-label={t("claims.withdrawnLinks")}>
            {c.withdrawn_links.map((w) => (
              <li key={w.link.id}>
                <del>{linkSentence(c, w.link.relation, w.link.target, claims, evidence)}</del>{" "}{t("claims.withdrawn")}{" "}{new Date(Number(w.withdrawn_at)).toLocaleDateString()}: {w.withdraw_reason}
                {w.replaced_by ? t("claims.replacedByTheLinkAbove") : ""}
              </li>
            ))}
          </ul>
        </details>
      ) : null}
      {rejected.length ? <div className="fo-muted fo-claim-small">{rejected.length === 1 ? t("claims.1SuggestedLinkRejected") : t("claims.suggestedLinksRejected", { rejectedCount: rejected.length })}{" "}{t("claims.keptInTheRecord")}</div> : null}
      {act ? (
        <div className="fo-claim-actions">
          {(c.kind_basis === "suggested" || c.suggested_kind) ? (
            <button type="button" className="fo-secondary"
              onClick={() => void act((a, p) => a.setClaimKind(p, c, c.suggested_kind ?? c.kind))}>
              {t("claims.acceptTheSuggestedKind", { claimLabelCSuggested: claimLabel(c.suggested_kind ?? c.kind) })}
            </button>
          ) : null}
          <button type="button" className="fo-quiet" aria-expanded={linking} onClick={() => setLinking((v) => !v)}>{t("claims.link")}</button>
          <button type="button" className="fo-quiet" aria-expanded={kindOpen} onClick={() => { setNewKind(c.kind); setKindOpen((v) => !v); }}>{t("claims.changeKind")}</button>
          <button type="button" className="fo-quiet" onClick={() => setConfirmWithdraw(true)}>{t("claims.withdraw")}</button>
        </div>
      ) : null}
      {act && kindOpen ? (
        <form className="fo-claim-inline" onSubmit={(e) => { e.preventDefault(); void act((a, p) => a.setClaimKind(p, c, newKind)).then((ok) => { if (ok) setKindOpen(false); }); }}>
          <label className="fo-field"><span>{t("claims.whatKindOfStatementIs")}</span>
            <select value={newKind} onChange={(e) => setNewKind(e.target.value as ClaimKind)} aria-describedby={`fo-claim-kind-note-${c.id}`}>
              {CLAIM_KINDS.map((k) => <option key={k.kind} value={k.kind}>{k.label}</option>)}
            </select>
          </label>
          <p id={`fo-claim-kind-note-${c.id}`} className="fo-field-note">{kindHint(newKind)}</p>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-quiet" onClick={() => setKindOpen(false)}>{t("claims.cancel")}</button>
            <button type="submit" className="fo-primary" disabled={newKind === c.kind && c.kind_basis === "declared"}>{t("claims.setKind")}</button>
          </div>
        </form>
      ) : null}
      {act && linking ? <LinkForm c={c} claims={claims} evidence={evidence} act={act} onDone={() => setLinking(false)} /> : null}
      {act && confirmWithdraw ? (
        <div className="fo-claim-inline" role="group" aria-label={t("claims.withdrawThisClaim")}>
          <p>{t("claims.withdrawThisClaimItStays")}</p>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-quiet" onClick={() => setConfirmWithdraw(false)}>{t("claims.keepIt")}</button>
            <button type="button" className="fo-primary" onClick={() => void act((a, p) => a.withdrawClaim(p, c)).then(() => setConfirmWithdraw(false))}>{t("claims.withdrawClaim")}</button>
          </div>
        </div>
      ) : null}
    </li>
  );
}

function LinkItem({ c, l, claims, evidence, act }: { c: ClaimView; l: ClaimLinkView; claims: ClaimView[]; evidence: EvidenceView[]; act: Act }) {
  const t = useT();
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
        {proposed ? <span className="fo-tag" data-tone="warn">{t("claims.suggestedByTheAssistantCounts")}</span>
          : l.suggested_by ? <span className="fo-tag">{t("claims.suggestedByTheAssistantAccepted")}</span>
          : <span className="fo-tag">{t("claims.yours")}</span>}
        {l.reason ? <span className="fo-muted"> {proposed ? t("claims.why") : ""}{l.reason}</span> : null}
        {!proposed && l.state === "accepted" && act && !c.withdrawn ? (
          <MoreMenu label={t("claims.moreForThisLink")} items={[
            { label: t("claims.withdrawThisLink"), onSelect: () => setChanging("withdraw") },
            { label: t("claims.changeHowItBears"), onSelect: () => setChanging("relation") },
          ]} />
        ) : null}
      </span>
      {changing && act ? (
        <form className="fo-claim-inline" aria-label={changing === "withdraw" ? t("claims.withdrawThisLink2") : t("claims.changeHowItBears2")} onSubmit={(e) => {
          e.preventDefault();
          if (!reason.trim()) return;
          void act((a, p) => a.withdrawLink ? a.withdrawLink(p, l.id, reason.trim(), changing === "relation" ? newRelation : undefined) : Promise.reject(new Error("unavailable")))
            .then((ok) => { if (ok) { setChanging(null); setReason(""); } });
        }}>
          {changing === "relation" ? (
            <label className="fo-field"><span>{t("claims.howItBearsOnThis")}</span>
              <select value={newRelation} onChange={(e) => setNewRelation(e.target.value as ClaimRelation)}>
                {RELATIONS.filter((r) => r.relation !== l.relation).map((r) => <option key={r.relation} value={r.relation}>{t("claims.it", { label: r.label })}</option>)}
              </select>
            </label>
          ) : null}
          {changing === "relation" ? <p className="fo-claim-reads">{t("claims.reads")}{" "}{linkSentence(c, newRelation, l.target, claims, evidence)}</p> : null}
          <label className="fo-field"><span>{t("claims.whyKeptInTheRecord")}</span>
            <input value={reason} maxLength={1000} onChange={(e) => setReason(e.target.value)} autoFocus /></label>
          <p className="fo-muted">{changing === "relation" ? t("claims.theLinkStaysReplaced") : t("claims.theLinkStaysInThe")}</p>
          <div className="fo-dialog-actions">
            <button type="button" className="fo-quiet" onClick={() => setChanging(null)}>{t("claims.cancel")}</button>
            <button type="submit" className="fo-primary" disabled={!reason.trim()}>{changing === "withdraw" ? t("claims.withdrawLink") : t("claims.changeLink")}</button>
          </div>
        </form>
      ) : null}
      {proposed && act ? (
        rejecting ? (
          <form className="fo-claim-inline" onSubmit={(e) => { e.preventDefault(); if (why.trim()) void act((a, p) => a.decideLink(p, l.id, false, why.trim())); }}>
            <label className="fo-field"><span>{t("claims.whyRejectIt")}</span>
              <input value={why} maxLength={1000} onChange={(e) => setWhy(e.target.value)} autoFocus /></label>
            <div className="fo-dialog-actions">
              <button type="button" className="fo-quiet" onClick={() => setRejecting(false)}>{t("claims.cancel")}</button>
              <button type="submit" className="fo-primary" disabled={!why.trim()}>{t("claims.rejectLink")}</button>
            </div>
          </form>
        ) : (
          <span className="fo-claim-decide">
            <button type="button" className="fo-secondary" aria-label={t("claims.accept", { sentence })} onClick={() => void act((a, p) => a.decideLink(p, l.id, true))}>{t("claims.accept2")}</button>
            <button type="button" className="fo-quiet" aria-label={t("claims.reject", { sentence })} onClick={() => setRejecting(true)}>{t("claims.reject2")}</button>
          </span>
        )
      ) : null}
    </li>
  );
}

function LinkForm({ c, claims, evidence, act, onDone }: { c: ClaimView; claims: ClaimView[]; evidence: EvidenceView[]; act: NonNullable<Act>; onDone: () => void }) {
  const t = useT();
  const [relation, setRelation] = useState<ClaimRelation>("supports");
  const [to, setTo] = useState("");
  const [reason, setReason] = useState("");
  const others = claims.filter((x) => !x.withdrawn && x.id !== c.id);
  const usable = evidence.filter((e) => e.state === "accepted");
  const target: LinkTarget | null = !to ? null : to.startsWith("claim:") ? { type: "claim", id: to.slice(6) } : { type: "evidence", id: to.slice(9) };
  const id = `fo-link-${c.id}`;
  return (
    <form className="fo-claim-inline" aria-label={t("claims.linkThisClaim")} onSubmit={(e) => {
      e.preventDefault();
      if (target) void act((a, p) => a.linkClaim(p, c, relation, target, reason.trim() || undefined)).then((ok) => { if (ok) onDone(); });
    }}>
      <label className="fo-field"><span>{t("claims.whatBearsOnIt")}</span>
        <select id={`${id}-to`} value={to} onChange={(e) => setTo(e.target.value)}>
          <option value="">{t("claims.chooseAClaimOrEvidence")}</option>
          {others.length ? <optgroup label={t("claims.claims")}>{others.map((x) => <option key={x.id} value={`claim:${x.id}`}>{clip(x.text, 90)}</option>)}</optgroup> : null}
          {usable.length ? <optgroup label={t("claims.evidence")}>{usable.map((e) => <option key={e.id} value={`evidence:${e.id}`}>{clip(e.text, 80)}{e.kind === "observation" ? "" : ` (${placeOf(e)})`}</option>)}</optgroup> : null}
        </select>
      </label>
      <label className="fo-field"><span>{t("claims.howItBearsOnThis2")}</span>
        <select id={`${id}-rel`} value={relation} onChange={(e) => setRelation(e.target.value as ClaimRelation)}>
          {RELATIONS.map((r) => <option key={r.relation} value={r.relation}>{t("claims.it", { label: r.label })}</option>)}
        </select>
      </label>
      <label className="fo-field"><span>{t("claims.whyOptional")}</span>
        <input value={reason} maxLength={1000} onChange={(e) => setReason(e.target.value)} /></label>
      <p className="fo-claim-reads" aria-live="polite">{target ? <>{t("claims.reads")}{" "}{linkSentence(c, relation, target, claims, evidence)}</> : t("claims.chooseWhatBearsOnThis")}</p>
      <div className="fo-dialog-actions">
        <button type="button" className="fo-quiet" onClick={onDone}>{t("claims.cancel")}</button>
        <button type="submit" className="fo-primary" disabled={!target}>{t("claims.addLink")}</button>
      </div>
    </form>
  );
}

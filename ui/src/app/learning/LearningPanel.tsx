// Learning, in Project insights: concepts in the student's own words (where each was marked, its
// Reference entry, every earlier definition, and what it links to), questions and uncertainties,
// the learning record, and connections — the ones Folio found (with why) and the assistant's
// suggestions (which count for nothing until accepted). Nothing here is graded.
import { useCallback, useEffect, useMemo, useState } from "react";
import { BookA, Bot, Check, ExternalLink, Lightbulb, Link2, MessageCircleQuestion, Network, NotebookPen, PenLine, Plus, Save, TextSelect, Unlink, X } from "lucide-react";
import { EmptyState, IconButton, PanelHeader, announce } from "../../components/guide.tsx";
import type { ClaimView } from "../../contracts/ClaimView";
import type { ConceptRelation } from "../../contracts/ConceptRelation";
import type { ConceptView } from "../../contracts/ConceptView";
import type { ConnectionKind } from "../../contracts/ConnectionKind";
import type { EvidenceView } from "../../contracts/EvidenceView";
import type { InquiryKind } from "../../contracts/InquiryKind";
import type { KnowledgeConnection } from "../../contracts/KnowledgeConnection";
import type { KnowledgeConnections } from "../../contracts/KnowledgeConnections";
import type { LearningKind } from "../../contracts/LearningKind";
import type { LearningLinkView } from "../../contracts/LearningLinkView";
import type { LearningView } from "../../contracts/LearningView";
import type { QuestionView } from "../../contracts/QuestionView";
import type { SourceView } from "../../contracts/SourceView";
import type { LearningApi } from "../../data/learning.ts";
import type { ProvenanceApi } from "../../data/provenance.ts";
import { requestLookup } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { ReasonDialog } from "../ReasonDialog.tsx";
import { askRequests, conceptRequests } from "./bus.ts";
import { markSelectionAsConcept } from "./ConceptDialog.tsx";
import { originLine } from "./conceptStore.ts";
import { CONCEPT_RELATIONS, RELATION_WORD } from "./relations.ts";
import "./learning.css";
import { formatDate, t, useT } from "../../i18n/index.ts";
import { words } from "../../i18n/words.ts";

/** What the panel needs to name and offer link targets (the research client has these). */
export interface LinkSources {
  claims(): Promise<ClaimView[]>;
  evidence(): Promise<EvidenceView[]>;
  sources(): Promise<SourceView[]>;
}

export interface LearningPanelProps {
  learning: LearningApi;
  provenance: ProvenanceApi;
  projectId: string;
  research?: LinkSources | null | undefined;
  /** Bring this concept or question into view. */
  focusId?: string | null | undefined;
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined;
  onOpenClaim?: ((claimId: string) => void) | undefined;
}

const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

export const ENTRY_WORD = words<LearningKind>({
  position: "lpanel.entry.position", reflection: "lpanel.entry.reflection", misconception: "lpanel.entry.misconception", self_check: "lpanel.entry.selfCheck",
});
export const CONNECTION_WORD = words<ConnectionKind>({
  recurring_term: "lpanel.conn.recurring", co_citation: "lpanel.conn.cocitation", shared_concept: "lpanel.conn.shared", disagreement: "lpanel.conn.disagreement", suggested: "lpanel.conn.suggested",
});
const BASIS_WORD = words({ observed: "lpanel.basis.observed", declared: "lpanel.basis.declared", suggested: "lpanel.basis.suggested" });
const BASIS_TONE = { observed: "info", declared: "ok", suggested: "warn" } as const;
const ROLE_WORD = words({ defines: "lpanel.role.defines", about: "lpanel.role.about", related: "lpanel.role.related" });

interface Names { name: (kind: LearningLinkView["target_kind"], id: string) => string; assetName: (assetId: string) => string }

export function LearningPanel({ learning, provenance, projectId, research, focusId, onOpenPassage, onOpenClaim }: LearningPanelProps) {
  useT();
  const [view, setView] = useState<LearningView | null>(null);
  const [conns, setConns] = useState<KnowledgeConnections | null>(null);
  const [claims, setClaims] = useState<ClaimView[]>([]);
  const [evidence, setEvidence] = useState<EvidenceView[]>([]);
  const [sources, setSources] = useState<SourceView[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [unlinking, setUnlinking] = useState<LearningLinkView | null>(null);
  const fail = useCallback((e: unknown) => setProblem(failureText(e)), []);

  const load = useCallback(async () => {
    try {
      const [v, c] = await Promise.all([learning.view(), learning.connections()]);
      setView(v); setConns(c);
      if (research) {
        const [cl, ev, so] = await Promise.all([research.claims(), research.evidence(), research.sources()]);
        setClaims(cl); setEvidence(ev.filter((e) => e.state === "accepted")); setSources(so);
      }
    } catch (e) { fail(e); }
  }, [learning, research, fail]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const stop = learning.watch(() => void load()); return () => stop(); }, [learning, load]);
  useEffect(() => {
    if (!focusId || !view) return;
    const el = document.getElementById(`fo-learn-${focusId}`);
    el?.scrollIntoView?.({ block: "center" });
    el?.focus();
  }, [focusId, view]);

  const act = async (f: () => Promise<unknown>, said?: string) => {
    setProblem(null);
    try { await f(); if (said) announce(said); await load(); return true; } catch (e) { fail(e); return false; }
  };

  const names: Names = useMemo(() => ({
    name: (kind, id) => {
      switch (kind) {
        case "evidence": { const e = evidence.find((x) => x.id === id); return e ? `“${e.text}”` : "a passage"; }
        case "claim": return claims.find((c) => c.id === id)?.text ?? "a claim";
        case "source": return sources.find((s) => s.id === id)?.fields.title ?? "a source";
        case "concept": return view?.concepts.find((c) => c.id === id)?.term ?? "a concept";
        case "question": return view?.questions.find((q) => q.id === id)?.text ?? "a question";
      }
    },
    assetName: (a) => sources.find((s) => s.asset_id === a)?.fields.title ?? "a source file",
  }), [evidence, claims, sources, view]);

  if (!view) return <p className="fo-muted">{t("lpanel.reading")}</p>;
  const waiting = view.suggestions.filter((s) => s.decided == null);
  const waitingLinks = view.connections.filter((s) => s.decided == null);
  return (
    <div className="fo-ins-cols fo-learn">
      <ReasonDialog title={t("lpanel.removeTitle")} label={t("lpanel.removeWhy")} required confirm={t("lpanel.removeConfirm")}
        description={t("lpanel.removeAbout")}
        isOpen={!!unlinking} onCancel={() => setUnlinking(null)}
        onConfirm={(r) => { const l = unlinking; setUnlinking(null); if (l) void act(() => learning.unlink(projectId, l.id, r), t("lpanel.removed")); }} />
      <div>
        {problem ? <div className="fo-banner" role="alert">{problem} <button type="button" className="fo-iconbtn" aria-label={t("lpanel.dismiss")} data-tip={t("lpanel.dismiss")} onClick={() => setProblem(null)}><X size={14} aria-hidden="true" focusable="false" /></button></div> : null}
        {waiting.map((s) => (
          <div key={s.id} className="fo-suggest" role="note">
            <strong>{t("lpanel.noticed")}</strong> {s.note}
            <div className="fo-muted">{t("lpanel.onlySuggestion")}</div>
            <div className="fo-row-actions">
              <button type="button" className="fo-secondary" onClick={() => void act(() => provenance.decide(projectId, s.id, true))}><Check size={14} aria-hidden="true" focusable="false" />{t("lpanel.yesChanged")}</button>
              <button type="button" className="fo-quiet" onClick={() => void act(() => provenance.decide(projectId, s.id, false))}><X size={14} aria-hidden="true" focusable="false" />{t("lpanel.noChange")}</button>
            </div>
          </div>
        ))}
        {waitingLinks.map((s) => (
          <div key={s.id} className="fo-suggest" role="note" aria-label={t("lpanel.suggestedConn")}>
            <strong>{t("lpanel.suggestsConn")}</strong> {s.text}
            <div className="fo-muted">{t("lpanel.fromPassages", { sources: s.asset_ids.map(names.assetName).join(t("lpanel.and")) })}</div>
            <div className="fo-row-actions">
              <button type="button" className="fo-secondary" onClick={() => void act(() => learning.decideConnection(projectId, s.id, true), t("lpanel.connAccepted"))}><Check size={14} aria-hidden="true" focusable="false" />{t("lpanel.acceptConn")}</button>
              <button type="button" className="fo-quiet" onClick={() => void act(() => learning.decideConnection(projectId, s.id, false), t("lpanel.connRejected"))}><X size={14} aria-hidden="true" focusable="false" />{t("lpanel.rejectIt")}</button>
            </div>
          </div>
        ))}
        <Connections c={conns} concepts={view.concepts} onOpenPassage={onOpenPassage}
          onDecide={(id, accept) => void act(() => learning.decideConnection(projectId, id, accept))} />
        <Entries view={view} onSave={(kind, text, before) => act(() => provenance.record(projectId, kind, text, before), t("lpanel.entrySaved"))} />
      </div>
      <div className="fo-ins-side">
        <PanelHeader icon={Lightbulb} title={t("lpanel.concepts")} level={3} help={<InfoTip title={t("lpanel.concepts")} text={t("lpanel.conceptsAbout")} anchor="learning" />}>
          <IconButton icon={TextSelect} label={t("lpanel.markSelected")} onClick={markSelectionAsConcept} />
        </PanelHeader>
        {view.concepts.length === 0 ? (
          <EmptyState icon={Lightbulb} title={t("lpanel.noConcepts")}
            action={{ label: t("lpanel.addConcept"), onClick: () => conceptRequests.request({ term: "" }), icon: Lightbulb }} />
        ) : (
          <ul className="fo-learn-list">
            {view.concepts.map((c) => (
              <ConceptCard key={c.id} c={c} names={names} claims={claims} evidence={evidence} sources={sources} concepts={view.concepts}
                onOpenPassage={onOpenPassage} onOpenClaim={onOpenClaim} onUnlink={setUnlinking}
                onRevise={(def, corrects, why) => act(() => learning.updateConcept(projectId, c.id, c.revision, { term: c.term, definition: def, sourceIds: c.source_ids, reference: c.reference }, corrects ? (why ? { why } : {}) : undefined), corrects ? t("lpanel.revisedCorrects") : t("lpanel.revised"))}
                onLink={(kind, id, role, relation) => act(() => learning.link(projectId, c.id, kind, id, role, undefined, relation), t("lpanel.linked"))}
                onDecide={learning.decideLink ? (l, accept) => void act(() => learning.decideLink!(projectId, l.id, accept), accept ? t("lpanel.linkAccepted") : t("lpanel.linkRejected")) : undefined} />
            ))}
          </ul>
        )}
        {view.concepts.length ? <button type="button" className="fo-quiet" aria-label={t("lpanel.addByTypingLong")} onClick={() => conceptRequests.request({ term: "" })}><Plus size={14} aria-hidden="true" focusable="false" />{t("lpanel.addByTyping")}</button> : null}
        <Inquiries view={view} names={names} claims={claims} sources={sources} onUnlink={setUnlinking} onOpenClaim={onOpenClaim}
          onAdd={(text, kind) => act(() => learning.addInquiry(projectId, text, kind), kind === "question" ? t("lpanel.questionAdded") : t("lpanel.uncertaintyAdded"))}
          onStatus={(q, status) => act(() => provenance.setQuestion(projectId, q.id, q.revision, status))}
          onLink={(q, kind, id) => act(() => learning.link(projectId, q.id, kind, id, "about"), t("lpanel.linked"))} />
      </div>
    </div>
  );
}

function LinkList({ links, names, onUnlink, onOpenClaim, onDecide }: {
  links: LearningLinkView[]; names: Names; onUnlink: (l: LearningLinkView) => void; onOpenClaim?: ((id: string) => void) | undefined;
  /** Accept or reject a link the assistant suggested (ADR-0062). */
  onDecide?: ((l: LearningLinkView, accept: boolean) => void) | undefined;
}) {
  const live = links.filter((l) => l.removed_at == null && l.state !== "rejected");
  const removed = links.filter((l) => l.removed_at != null).length;
  if (!live.length && !removed) return null;
  return (
    <ul className="fo-learn-links" aria-label={t("lpanel.links")}>
      {live.map((l) => (
        <li key={l.id} data-state={l.state}>
          <span className="fo-muted">{l.role === "defines" ? t("lpanel.definedBy") : l.relation ? RELATION_WORD[l.relation] : ROLE_WORD[l.role]}</span>{" "}
          {l.target_kind === "claim" && onOpenClaim
            ? <button type="button" className="fo-item-btn" onClick={() => onOpenClaim(l.target_id)}>{names.name(l.target_kind, l.target_id)}</button>
            : <span>{names.name(l.target_kind, l.target_id)}</span>}
          {l.state === "proposed" ? <>
            {" "}<span className="fo-tag" data-tone="warn">{t("lpanel.suggestedLink")}</span>
            {onDecide ? <>
              <button type="button" className="fo-quiet" onClick={() => onDecide(l, true)}><Check size={13} aria-hidden="true" focusable="false" />{t("lpanel.accept")}</button>
              <button type="button" className="fo-quiet" onClick={() => onDecide(l, false)}><X size={13} aria-hidden="true" focusable="false" />{t("lpanel.reject")}</button>
            </> : null}
          </> : <>
            {l.suggested_by ? <span className="fo-muted"> {t("lpanel.youAccepted")}</span> : null}
            <button className="fo-iconbtn" aria-label={t("lpanel.removeLink", { name: names.name(l.target_kind, l.target_id) })} data-tip={t("lpanel.removeConfirm")} onClick={() => onUnlink(l)}><Unlink size={13} aria-hidden="true" /></button>
          </>}
        </li>
      ))}
      {removed ? <li className="fo-muted">{t("lpanel.removedLinks", { count: removed })}</li> : null}
    </ul>
  );
}

function ConceptCard({ c, names, claims, evidence, sources, concepts, onOpenPassage, onOpenClaim, onUnlink, onRevise, onLink, onDecide }: {
  c: ConceptView; names: Names; claims: ClaimView[]; evidence: EvidenceView[]; sources: SourceView[]; concepts: ConceptView[];
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined; onOpenClaim?: ((id: string) => void) | undefined;
  onUnlink: (l: LearningLinkView) => void;
  onRevise: (definition: string, corrects: boolean, why: string) => Promise<boolean>;
  onLink: (kind: LearningLinkView["target_kind"], id: string, role: LearningLinkView["role"], relation?: ConceptRelation) => Promise<boolean>;
  onDecide?: ((l: LearningLinkView, accept: boolean) => void) | undefined;
}) {
  const [revising, setRevising] = useState(false);
  const [def, setDef] = useState(c.definition);
  const [corrects, setCorrects] = useState(false);
  const [why, setWhy] = useState("");
  const [target, setTarget] = useState("");
  const [relation, setRelation] = useState<ConceptRelation>("related_to");
  const o = c.origin;
  const ref = c.reference;
  const refWord = ref ? (ref.type === "article" ? ref.path : ref.word) : null;
  return (
    <li className="fo-learn-card" id={`fo-learn-${c.id}`} tabIndex={-1} aria-labelledby={`fo-learn-t-${c.id}`}>
      <h4 id={`fo-learn-t-${c.id}`}>{c.term}</h4>
      {c.definition.trim() ? <p className="fo-learn-def">{c.definition}</p>
        : <p className="fo-learn-def fo-muted">{t("lpanel.notDefined")}</p>}
      <div className="fo-ev-meta">
        {c.definition.trim() ? <span className="fo-tag" data-tone="info">{t("lpanel.ownWords")}</span> : <span className="fo-tag" data-tone="warn">{t("lpanel.toDefine")}</span>}
        {c.earlier.length ? <span className="fo-tag">{t("lpanel.revisedTimes", { count: c.earlier.length })}</span> : null}
        {o?.type === "source" ? <span className="fo-muted">{o.page != null ? t("lpanel.markedInPage", { name: names.assetName(o.asset_id), page: o.page }) : t("lpanel.markedIn", { name: names.assetName(o.asset_id) })}
          {onOpenPassage ? <> <button type="button" className="fo-quiet" onClick={() => onOpenPassage(o.asset_id, o.char_start)}><ExternalLink size={13} aria-hidden="true" focusable="false" />{t("lpanel.open")}</button></> : null}</span> : null}
        {o?.type === "paper" ? <span className="fo-muted">{t("lpanel.markedPaper")}</span> : null}
        {o && o.type !== "source" && o.type !== "paper" && c.origin_words ? <span className="fo-muted">{originLine(c)}</span> : null}
        {refWord ? <span className="fo-muted"><BookA size={13} aria-hidden="true" /> {t("lpanel.reference", { word: refWord })} <button type="button" className="fo-quiet" onClick={() => requestLookup({ term: refWord, from: "search" })}>{t("lpanel.lookUp")}</button></span> : null}
      </div>
      {c.earlier.length ? (
        <details className="fo-learn-history">
          <summary>{t("lpanel.earlier")}</summary>
          <ol>{c.earlier.map((d, i) => <li key={i}>{d}</li>)}</ol>
        </details>
      ) : null}
      <LinkList links={c.links} names={names} onUnlink={onUnlink} onOpenClaim={onOpenClaim} onDecide={onDecide} />
      <div className="fo-row-actions">
        <button type="button" className="fo-secondary" aria-expanded={revising} onClick={() => { setRevising(!revising); setDef(c.definition); }}><PenLine size={13} aria-hidden="true" focusable="false" />{c.definition.trim() ? t("lpanel.revise") : t("lpanel.write")}</button>
        <button type="button" className="fo-quiet" onClick={() => askRequests.request({ mode: "learning", question: t("lpanel.askUnderstanding", { term: c.term, definition: c.definition }) })}>
          <Bot size={13} aria-hidden="true" /> {t("lpanel.discuss")}</button>
      </div>
      {revising ? (
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onRevise(def.trim(), corrects, why.trim()).then((ok) => { if (ok) { setRevising(false); setCorrects(false); setWhy(""); } }); }}>
          <label className="fo-field"><span>{t("lpanel.newDef")}</span>
            <textarea value={def} rows={3} onChange={(e) => setDef(e.target.value)} /></label>
          {c.definition.trim() ? <label className="fo-field fo-field-inline"><span><input type="checkbox" checked={corrects} onChange={(e) => setCorrects(e.target.checked)} /> {t("lpanel.misunderstanding")}</span></label> : null}
          {corrects ? <label className="fo-field"><span>{t("lpanel.changedMind")}</span><input value={why} maxLength={2000} onChange={(e) => setWhy(e.target.value)} /></label> : null}
          <button type="submit" className="fo-primary" disabled={!def.trim() || def.trim() === c.definition}><Save size={14} aria-hidden="true" focusable="false" />{t("lpanel.saveDef")}</button>
        </form>
      ) : null}
      <form className="fo-learn-linkform" onSubmit={(e) => {
        e.preventDefault();
        const [kind, role, id] = target.split("|");
        if (kind && role && id) void onLink(kind as LearningLinkView["target_kind"], id, role as LearningLinkView["role"], kind === "concept" ? relation : undefined).then((ok) => ok && setTarget(""));
      }}>
        <label className="fo-sr-only" htmlFor={`fo-learn-link-${c.id}`}>{t("lpanel.linkTo", { term: c.term })}</label>
        <select id={`fo-learn-link-${c.id}`} value={target} onChange={(e) => setTarget(e.target.value)}>
          <option value="">{t("lpanel.linkToMenu")}</option>
          {evidence.some((e) => e.asset_id) ? <optgroup label={t("lpanel.groupPassage")}>
            {evidence.filter((e) => e.asset_id).map((e) => <option key={e.id} value={`evidence|defines|${e.id}`}>{clip(e.text)}</option>)}
          </optgroup> : null}
          {claims.length ? <optgroup label={t("lpanel.groupClaim")}>{claims.filter((x) => !x.withdrawn).map((x) => <option key={x.id} value={`claim|related|${x.id}`}>{clip(x.text)}</option>)}</optgroup> : null}
          {sources.length ? <optgroup label={t("lpanel.groupSource")}>{sources.map((s) => <option key={s.id} value={`source|related|${s.id}`}>{clip(s.fields.title ?? t("lpanel.untitled"))}</option>)}</optgroup> : null}
          {concepts.length > 1 ? <optgroup label={t("lpanel.groupConcept")}>{concepts.filter((x) => x.id !== c.id).map((x) => <option key={x.id} value={`concept|related|${x.id}`}>{x.term}</option>)}</optgroup> : null}
        </select>
        {target.startsWith("concept|") ? <>
          <label className="fo-sr-only" htmlFor={`fo-learn-rel-${c.id}`}>{t("lpanel.relates", { term: c.term })}</label>
          <select id={`fo-learn-rel-${c.id}`} value={relation} onChange={(e) => setRelation(e.target.value as ConceptRelation)}>
            {CONCEPT_RELATIONS.map((r) => <option key={r} value={r}>{c.term} {RELATION_WORD[r]}…</option>)}
          </select>
        </> : null}
        <button type="submit" className="fo-secondary" disabled={!target}><Link2 size={13} aria-hidden="true" />{t("lpanel.link")}</button>
      </form>
    </li>
  );
}

const clip = (s: string, n = 90) => (s.length > n ? `${s.slice(0, n)}…` : s);

function Inquiries({ view, names, claims, sources, onAdd, onStatus, onLink, onUnlink, onOpenClaim }: {
  view: LearningView; names: Names; claims: ClaimView[]; sources: SourceView[];
  onAdd: (text: string, kind: InquiryKind) => Promise<boolean>;
  onStatus: (q: QuestionView, s: "answered" | "dropped") => Promise<boolean>;
  onLink: (q: QuestionView, kind: LearningLinkView["target_kind"], id: string) => Promise<boolean>;
  onUnlink: (l: LearningLinkView) => void; onOpenClaim?: ((id: string) => void) | undefined;
}) {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<InquiryKind>("question");
  return (
    <section aria-labelledby="fo-learn-q-title">
      <PanelHeader icon={MessageCircleQuestion} title={t("lpanel.questions")} level={3} id="fo-learn-q-title"
        help={<InfoTip title={t("lpanel.questions")} text={t("lpanel.questionsAbout")} anchor="learning" />} />
      {view.questions.length === 0 ? <p className="fo-muted">{t("lpanel.noQuestions")}</p> : null}
      <ul className="fo-learn-list">
        {view.questions.map((q) => (
          <li key={q.id} className="fo-learn-card" id={`fo-learn-${q.id}`} tabIndex={-1}>
            <div className="fo-ev-meta">
              <span className="fo-tag" data-tone={q.status === "open" ? "warn" : undefined}>{q.kind === "uncertainty" ? t("lpanel.uncertainty") : t("lpanel.question")}</span>
              <span className="fo-muted">{q.status === "open" ? t("lpanel.statusOpen") : q.status === "answered" ? t("lpanel.statusAnswered") : t("lpanel.statusDropped")}</span>
            </div>
            <p>{q.text}</p>
            <LinkList links={q.links} names={names} onUnlink={onUnlink} onOpenClaim={onOpenClaim} />
            <QuestionLink q={q} claims={claims} sources={sources} concepts={view.concepts} onLink={onLink} />
            {q.status === "open" ? (
              <div className="fo-row-actions">
                <button type="button" className="fo-secondary" onClick={() => void onStatus(q, "answered")}><Check size={13} aria-hidden="true" focusable="false" />{q.kind === "uncertainty" ? t("lpanel.resolved") : t("lpanel.answered")}</button>
                <button type="button" className="fo-quiet" onClick={() => void onStatus(q, "dropped")}><X size={13} aria-hidden="true" focusable="false" />{t("lpanel.drop")}</button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onAdd(text.trim(), kind).then((ok) => ok && setText("")); }}>
        <fieldset className="fo-learn-kind">
          <legend className="fo-sr-only">{t("lpanel.kind")}</legend>
          <label><input type="radio" name="fo-inquiry-kind" checked={kind === "question"} onChange={() => setKind("question")} /> {t("lpanel.aQuestion")}</label>
          <label><input type="radio" name="fo-inquiry-kind" checked={kind === "uncertainty"} onChange={() => setKind("uncertainty")} /> {t("lpanel.unsure")}</label>
        </fieldset>
        <input aria-label={kind === "question" ? t("lpanel.newQuestion") : t("lpanel.newUncertainty")} value={text} onChange={(e) => setText(e.target.value)}
          placeholder={kind === "question" ? t("lpanel.questionPlaceholder") : t("lpanel.uncertaintyPlaceholder")} />
        <button type="submit" className="fo-primary" disabled={!text.trim()}><Plus size={14} aria-hidden="true" focusable="false" />{kind === "question" ? t("lpanel.addQuestion") : t("lpanel.addUncertainty")}</button>
      </form>
    </section>
  );
}

function QuestionLink({ q, claims, sources, concepts, onLink }: {
  q: QuestionView; claims: ClaimView[]; sources: SourceView[]; concepts: ConceptView[];
  onLink: (q: QuestionView, kind: LearningLinkView["target_kind"], id: string) => Promise<boolean>;
}) {
  const [target, setTarget] = useState("");
  if (!claims.length && !sources.length && !concepts.length) return null;
  return (
    <form className="fo-learn-linkform" onSubmit={(e) => { e.preventDefault(); const [k, id] = target.split("|"); if (k && id) void onLink(q, k as LearningLinkView["target_kind"], id).then((ok) => ok && setTarget("")); }}>
      <label className="fo-sr-only" htmlFor={`fo-learn-qlink-${q.id}`}>{t("lpanel.about")}</label>
      <select id={`fo-learn-qlink-${q.id}`} value={target} onChange={(e) => setTarget(e.target.value)}>
        <option value="">{t("lpanel.aboutMenu")}</option>
        {concepts.length ? <optgroup label={t("lpanel.groupConceptOne")}>{concepts.map((c) => <option key={c.id} value={`concept|${c.id}`}>{c.term}</option>)}</optgroup> : null}
        {claims.length ? <optgroup label={t("lpanel.groupClaim")}>{claims.filter((c) => !c.withdrawn).map((c) => <option key={c.id} value={`claim|${c.id}`}>{clip(c.text)}</option>)}</optgroup> : null}
        {sources.length ? <optgroup label={t("lpanel.groupSource")}>{sources.map((s) => <option key={s.id} value={`source|${s.id}`}>{clip(s.fields.title ?? t("lpanel.untitled"))}</option>)}</optgroup> : null}
      </select>
      <button type="submit" className="fo-secondary" disabled={!target}><Link2 size={13} aria-hidden="true" />{t("lpanel.link")}</button>
    </form>
  );
}

function Connections({ c, concepts, onOpenPassage, onDecide }: {
  c: KnowledgeConnections | null; concepts: ConceptView[];
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined;
  onDecide: (id: string, accept: boolean) => void;
}) {
  const [kind, setKind] = useState<ConnectionKind | "all">("all");
  if (!c) return null;
  const shown = c.items.filter((i) => kind === "all" || i.kind === kind);
  const kinds = [...new Set(c.items.map((i) => i.kind))];
  return (
    <section aria-labelledby="fo-learn-conn-title">
      <PanelHeader icon={Network} title={t("lpanel.connections")} level={3} id="fo-learn-conn-title" help={<InfoTip title={t("lpanel.connections")} text={t("lpanel.connectionsAbout")} anchor="learning" />}>
        {kinds.length > 1 ? <>
          <label className="fo-sr-only" htmlFor="fo-learn-conn-kind">{t("lpanel.show")}</label>
          <select id="fo-learn-conn-kind" value={kind} onChange={(e) => setKind(e.target.value as ConnectionKind | "all")}>
            <option value="all">{t("lpanel.all", { count: c.items.length })}</option>
            {kinds.map((k) => <option key={k} value={k}>{t("lpanel.kindCount", { kind: CONNECTION_WORD[k], count: c.items.filter((i) => i.kind === k).length })}</option>)}
          </select>
        </> : null}
      </PanelHeader>
      {c.notes.map((n) => <p key={n} className="fo-muted">{n}</p>)}
      <ul className="fo-learn-list">
        {shown.map((i, k) => <ConnectionItem key={`${i.kind}-${k}`} i={i} concepts={concepts} onOpenPassage={onOpenPassage} onDecide={onDecide} />)}
      </ul>
    </section>
  );
}

function ConnectionItem({ i, concepts, onOpenPassage, onDecide }: {
  i: KnowledgeConnection; concepts: ConceptView[];
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined;
  onDecide: (id: string, accept: boolean) => void;
}) {
  const label = BASIS_WORD[i.basis], tone = BASIS_TONE[i.basis];
  const concept = i.concept_id ? concepts.find((c) => c.id === i.concept_id) : null;
  const ask = i.kind === "disagreement"
    ? t("lpanel.askDisagreement", { why: i.why })
    : t("lpanel.askConnection", { title: i.title, why: i.why });
  return (
    <li className="fo-learn-card" data-basis={i.basis}>
      <div className="fo-ev-meta">
        <span className="fo-tag">{CONNECTION_WORD[i.kind]}</span>
        <span className="fo-tag" data-tone={tone}>{label}</span>
        {concept ? <span className="fo-muted">{t("lpanel.concept", { term: concept.term })}</span> : null}
      </div>
      <p className="fo-learn-conn-title">{i.title}</p>
      <p className="fo-muted">{i.why}</p>
      {i.sources.length ? (
        <ul className="fo-learn-ends" aria-label={t("lpanel.sources")}>
          {i.sources.map((s) => (
            <li key={s.id}>
              {s.asset_id && onOpenPassage
                ? <button type="button" className="fo-item-btn" onClick={() => onOpenPassage(s.asset_id!, s.char_start)}>{s.label}{i.kind === "recurring_term" ? ` (${s.count}×)` : ""}</button>
                : <span>{s.label}</span>}
            </li>
          ))}
        </ul>
      ) : null}
      <div className="fo-row-actions">
        {i.kind === "recurring_term" && i.term && !i.is_concept ? (
          <button type="button" className="fo-quiet" onClick={() => {
            const first = i.sources.find((s) => s.asset_id && s.char_start != null);
            conceptRequests.request({ term: i.term!, where: "a source",
              origin: first ? { type: "source", asset_id: first.asset_id!, char_start: first.char_start!, char_end: first.char_start! + Array.from(i.term!).length, page: null } : null });
          }}><Lightbulb size={13} aria-hidden="true" /> {t("lpanel.markTerm", { term: i.term })}</button>
        ) : null}
        {i.basis === "suggested" && i.suggestion_id ? <>
          <button type="button" className="fo-secondary" onClick={() => onDecide(i.suggestion_id!, true)}><Check size={13} aria-hidden="true" focusable="false" />{t("lpanel.accept")}</button>
          <button type="button" className="fo-quiet" onClick={() => onDecide(i.suggestion_id!, false)}><X size={13} aria-hidden="true" focusable="false" />{t("lpanel.reject")}</button>
        </> : null}
        <button type="button" className="fo-quiet" onClick={() => askRequests.request({ mode: "reasoning", question: ask })}><Bot size={13} aria-hidden="true" /> {t("lpanel.discuss")}</button>
      </div>
    </li>
  );
}

function Entries({ view, onSave }: { view: LearningView; onSave: (kind: LearningKind, text: string, before?: string) => Promise<boolean> }) {
  const [kind, setKind] = useState<LearningKind>("position");
  const [text, setText] = useState("");
  const [before, setBefore] = useState("");
  return (
    <section aria-labelledby="fo-learn-rec-title">
      <PanelHeader icon={NotebookPen} title={t("lpanel.record")} level={3} id="fo-learn-rec-title"
        help={<InfoTip title={t("lpanel.record")} text={t("lpanel.entriesAbout")} anchor="learning" />} />
      {view.entries.length === 0 ? <p className="fo-muted">{t("lpanel.noEntries")}</p> : null}
      <ul className="fo-evidence">
        {[...view.entries].reverse().map((e) => (
          <li key={e.id} className="fo-ev">
            <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">{ENTRY_WORD[e.kind]}</span><span className="fo-muted">{when(e.created_at)}</span>
              {e.concept_id ? <span className="fo-muted">· {view.concepts.find((c) => c.id === e.concept_id)?.term ?? t("lpanel.aConcept")}</span> : null}</div>
            {e.kind === "misconception" && e.before ? <div className="fo-muted">{t("lpanel.before", { text: e.before })}</div> : null}
            <div className="fo-ev-words">{e.text}</div>
          </li>
        ))}
      </ul>
      <form className="fo-claim-form" onSubmit={(ev) => {
        ev.preventDefault();
        void onSave(kind, text.trim(), before.trim() || undefined).then((ok) => { if (ok) { setText(""); setBefore(""); } });
      }}>
        <label htmlFor="fo-learn-kind" className="fo-label">{t("lpanel.writeEntry")}</label>
        <select id="fo-learn-kind" value={kind} onChange={(e) => setKind(e.target.value as LearningKind)}>
          {(Object.keys(ENTRY_WORD) as LearningKind[]).map((k) => <option key={k} value={k}>{ENTRY_WORD[k]}</option>)}
        </select>
        {kind === "misconception" ? (
          <textarea aria-label={t("lpanel.usedToThink")} value={before} onChange={(e) => setBefore(e.target.value)} rows={2} placeholder={t("lpanel.usedToThinkPlaceholder")} />
        ) : null}
        <textarea aria-label={t("lpanel.entry")} value={text} onChange={(e) => setText(e.target.value)} rows={3}
          placeholder={kind === "misconception" ? t("lpanel.thinkNow") : t("lpanel.ownWordsPlaceholder")} />
        <button type="submit" className="fo-primary" disabled={!text.trim() || (kind === "misconception" && !before.trim())}><Save size={14} aria-hidden="true" focusable="false" />{t("lpanel.saveEntry")}</button>
      </form>
    </section>
  );
}

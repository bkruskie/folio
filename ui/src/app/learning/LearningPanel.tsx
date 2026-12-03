// Learning, in Project insights: concepts in the student's own words (where each was marked, its
// Reference entry, every earlier definition, and what it links to), questions and uncertainties,
// the learning record, and connections — the ones Folio found (with why) and the assistant's
// suggestions (which count for nothing until accepted). Nothing here is graded.
import { useCallback, useEffect, useMemo, useState } from "react";
import { BookA, Bot, Lightbulb, Link2, MessageCircleQuestion, Network, NotebookPen, TextSelect, Unlink } from "lucide-react";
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
import { Why } from "../Guide.tsx";
import { ReasonDialog } from "../ReasonDialog.tsx";
import { askRequests, conceptRequests } from "./bus.ts";
import { markSelectionAsConcept } from "./ConceptDialog.tsx";
import { originLine } from "./conceptStore.ts";
import { CONCEPT_RELATIONS, RELATION_WORD } from "./relations.ts";
import "./learning.css";
import { formatDate } from "../../i18n/index.ts";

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

export const ENTRY_WORD: Record<LearningKind, string> = {
  position: "Where I stand now", reflection: "Reflection", misconception: "What I used to think", self_check: "Explain it in my own words",
};
export const CONNECTION_WORD: Record<ConnectionKind, string> = {
  recurring_term: "Recurring words", co_citation: "Used together", shared_concept: "Shared concept", disagreement: "Disagreement", suggested: "Assistant's suggestion",
};
const BASIS_TAG = { observed: ["Found by Folio", "info"], declared: ["You accepted it", "ok"], suggested: ["Suggested — not accepted", "warn"] } as const;
const ROLE_WORD = { defines: "defined by", about: "about", related: "related to" } as const;

interface Names { name: (kind: LearningLinkView["target_kind"], id: string) => string; assetName: (assetId: string) => string }

export function LearningPanel({ learning, provenance, projectId, research, focusId, onOpenPassage, onOpenClaim }: LearningPanelProps) {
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

  if (!view) return <p className="fo-muted">Reading the record…</p>;
  const waiting = view.suggestions.filter((s) => s.decided == null);
  const waitingLinks = view.connections.filter((s) => s.decided == null);
  return (
    <div className="fo-ins-cols fo-learn">
      <ReasonDialog title="Remove this link?" label="Why remove it?" required confirm="Remove link"
        description="The link stays in the record with your reason."
        isOpen={!!unlinking} onCancel={() => setUnlinking(null)}
        onConfirm={(r) => { const l = unlinking; setUnlinking(null); if (l) void act(() => learning.unlink(projectId, l.id, r), "Link removed; kept in the record with your reason."); }} />
      <div>
        {problem ? <div className="fo-banner" role="alert">{problem} <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></div> : null}
        {waiting.map((s) => (
          <div key={s.id} className="fo-suggest" role="note">
            <strong>The assistant noticed:</strong> {s.note}
            <div className="fo-muted">Only a suggestion. You decide whether it is right.</div>
            <button className="fo-link" onClick={() => void act(() => provenance.decide(projectId, s.id, true))}>Yes, my position changed</button>{" "}
            <button className="fo-link" onClick={() => void act(() => provenance.decide(projectId, s.id, false))}>No, it did not</button>
          </div>
        ))}
        {waitingLinks.map((s) => (
          <div key={s.id} className="fo-suggest" role="note" aria-label="Suggested connection">
            <strong>The assistant suggests a connection:</strong> {s.text}
            <div className="fo-muted">From passages of {s.asset_ids.map(names.assetName).join(" and ")}. Only a suggestion: it counts for nothing until you accept it.</div>
            <button className="fo-link" onClick={() => void act(() => learning.decideConnection(projectId, s.id, true), "Connection accepted.")}>Accept the connection</button>{" "}
            <button className="fo-link" onClick={() => void act(() => learning.decideConnection(projectId, s.id, false), "Connection rejected.")}>Reject it</button>
          </div>
        ))}
        <Connections c={conns} concepts={view.concepts} onOpenPassage={onOpenPassage}
          onDecide={(id, accept) => void act(() => learning.decideConnection(projectId, id, accept))} />
        <Entries view={view} onSave={(kind, text, before) => act(() => provenance.record(projectId, kind, text, before), "Entry saved.")} />
      </div>
      <div className="fo-ins-side">
        <PanelHeader icon={Lightbulb} title="Concepts" level={3} help={<Why concept="knowledge" />}>
          <IconButton icon={TextSelect} label="Mark the selected term as a concept" onClick={markSelectionAsConcept} />
        </PanelHeader>
        {view.concepts.length === 0 ? (
          <EmptyState icon={Lightbulb} title="No concepts yet"
            action={{ label: "Add a concept", onClick: () => conceptRequests.request({ term: "" }), icon: Lightbulb }}>
            <p>Select a term in a source or your paper and choose <strong>Mark as a concept</strong> (also in the command palette), then say what it means in your own words.</p>
          </EmptyState>
        ) : (
          <ul className="fo-learn-list">
            {view.concepts.map((c) => (
              <ConceptCard key={c.id} c={c} names={names} claims={claims} evidence={evidence} sources={sources} concepts={view.concepts}
                onOpenPassage={onOpenPassage} onOpenClaim={onOpenClaim} onUnlink={setUnlinking}
                onRevise={(def, corrects, why) => act(() => learning.updateConcept(projectId, c.id, c.revision, { term: c.term, definition: def, sourceIds: c.source_ids, reference: c.reference }, corrects ? (why ? { why } : {}) : undefined), corrects ? "Definition revised; the earlier one is kept as what you used to think." : "Definition revised; the earlier one is kept.")}
                onLink={(kind, id, role, relation) => act(() => learning.link(projectId, c.id, kind, id, role, undefined, relation), "Linked.")}
                onDecide={learning.decideLink ? (l, accept) => void act(() => learning.decideLink!(projectId, l.id, accept), accept ? "Link accepted." : "Link rejected; kept in the record.") : undefined} />
            ))}
          </ul>
        )}
        {view.concepts.length ? <button className="fo-link" onClick={() => conceptRequests.request({ term: "" })}>Add a concept by typing it</button> : null}
        <Inquiries view={view} names={names} claims={claims} sources={sources} onUnlink={setUnlinking} onOpenClaim={onOpenClaim}
          onAdd={(text, kind) => act(() => learning.addInquiry(projectId, text, kind), kind === "question" ? "Question added." : "Uncertainty added.")}
          onStatus={(q, status) => act(() => provenance.setQuestion(projectId, q.id, q.revision, status))}
          onLink={(q, kind, id) => act(() => learning.link(projectId, q.id, kind, id, "about"), "Linked.")} />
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
    <ul className="fo-learn-links" aria-label="Links">
      {live.map((l) => (
        <li key={l.id} data-state={l.state}>
          <span className="fo-muted">{l.role === "defines" ? "Defined in the source by" : l.relation ? RELATION_WORD[l.relation] : ROLE_WORD[l.role]}</span>{" "}
          {l.target_kind === "claim" && onOpenClaim
            ? <button className="fo-link" onClick={() => onOpenClaim(l.target_id)}>{names.name(l.target_kind, l.target_id)}</button>
            : <span>{names.name(l.target_kind, l.target_id)}</span>}
          {l.state === "proposed" ? <>
            {" "}<span className="fo-tag" data-tone="warn">Suggested by the assistant, not accepted</span>
            {onDecide ? <>
              <button className="fo-link" onClick={() => onDecide(l, true)}>Accept</button>
              <button className="fo-link" onClick={() => onDecide(l, false)}>Reject</button>
            </> : null}
          </> : <>
            {l.suggested_by ? <span className="fo-muted"> · the assistant suggested it; you accepted it</span> : null}
            <button className="fo-iconbtn" aria-label={`Remove the link to ${names.name(l.target_kind, l.target_id)}`} onClick={() => onUnlink(l)}><Unlink size={13} aria-hidden="true" /></button>
          </>}
        </li>
      ))}
      {removed ? <li className="fo-muted">{removed} removed or relabelled link{removed === 1 ? "" : "s"} kept in the record with the reasons.</li> : null}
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
        : <p className="fo-learn-def fo-muted">Not defined in your own words yet.</p>}
      <div className="fo-ev-meta">
        {c.definition.trim() ? <span className="fo-tag" data-tone="info">Your own words</span> : <span className="fo-tag" data-tone="warn">To define</span>}
        {c.earlier.length ? <span className="fo-tag">Revised {c.earlier.length} time{c.earlier.length === 1 ? "" : "s"}</span> : null}
        {o?.type === "source" ? <span className="fo-muted">Marked in {names.assetName(o.asset_id)}{o.page != null ? `, page ${o.page}` : ""}
          {onOpenPassage ? <> · <button className="fo-link" onClick={() => onOpenPassage(o.asset_id, o.char_start)}>Open</button></> : null}</span> : null}
        {o?.type === "paper" ? <span className="fo-muted">Marked in your paper</span> : null}
        {o && o.type !== "source" && o.type !== "paper" && c.origin_words ? <span className="fo-muted">{originLine(c)}</span> : null}
        {refWord ? <span className="fo-muted"><BookA size={13} aria-hidden="true" /> Reference: {refWord} · <button className="fo-link" onClick={() => requestLookup({ term: refWord, from: "search" })}>Look up</button></span> : null}
      </div>
      {c.earlier.length ? (
        <details className="fo-learn-history">
          <summary>Earlier definitions</summary>
          <ol>{c.earlier.map((d, i) => <li key={i}>{d}</li>)}</ol>
        </details>
      ) : null}
      <LinkList links={c.links} names={names} onUnlink={onUnlink} onOpenClaim={onOpenClaim} onDecide={onDecide} />
      <div className="fo-row-actions">
        <button className="fo-link" aria-expanded={revising} onClick={() => { setRevising(!revising); setDef(c.definition); }}>{c.definition.trim() ? "Revise definition" : "Write your definition"}</button>
        <button className="fo-link" onClick={() => askRequests.request({ mode: "learning", question: `Help me check my understanding of “${c.term}”. My definition: ${c.definition}` })}>
          <Bot size={13} aria-hidden="true" /> Discuss with the assistant</button>
      </div>
      {revising ? (
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onRevise(def.trim(), corrects, why.trim()).then((ok) => { if (ok) { setRevising(false); setCorrects(false); setWhy(""); } }); }}>
          <label className="fo-field"><span>New definition, in your own words</span>
            <textarea value={def} rows={3} onChange={(e) => setDef(e.target.value)} /></label>
          {c.definition.trim() ? <label className="fo-field fo-field-inline"><span><input type="checkbox" checked={corrects} onChange={(e) => setCorrects(e.target.checked)} /> My earlier definition was a misunderstanding</span></label> : null}
          {corrects ? <label className="fo-field"><span>What changed your mind? (optional)</span><input value={why} maxLength={2000} onChange={(e) => setWhy(e.target.value)} /></label> : null}
          <button type="submit" className="fo-primary" disabled={!def.trim() || def.trim() === c.definition}>Save new definition</button>
        </form>
      ) : null}
      <form className="fo-learn-linkform" onSubmit={(e) => {
        e.preventDefault();
        const [kind, role, id] = target.split("|");
        if (kind && role && id) void onLink(kind as LearningLinkView["target_kind"], id, role as LearningLinkView["role"], kind === "concept" ? relation : undefined).then((ok) => ok && setTarget(""));
      }}>
        <label className="fo-sr-only" htmlFor={`fo-learn-link-${c.id}`}>Link “{c.term}” to</label>
        <select id={`fo-learn-link-${c.id}`} value={target} onChange={(e) => setTarget(e.target.value)}>
          <option value="">Link to…</option>
          {evidence.some((e) => e.asset_id) ? <optgroup label="A source passage that defines it">
            {evidence.filter((e) => e.asset_id).map((e) => <option key={e.id} value={`evidence|defines|${e.id}`}>{clip(e.text)}</option>)}
          </optgroup> : null}
          {claims.length ? <optgroup label="A claim">{claims.filter((x) => !x.withdrawn).map((x) => <option key={x.id} value={`claim|related|${x.id}`}>{clip(x.text)}</option>)}</optgroup> : null}
          {sources.length ? <optgroup label="A source">{sources.map((s) => <option key={s.id} value={`source|related|${s.id}`}>{clip(s.fields.title ?? "Untitled source")}</option>)}</optgroup> : null}
          {concepts.length > 1 ? <optgroup label="Another concept">{concepts.filter((x) => x.id !== c.id).map((x) => <option key={x.id} value={`concept|related|${x.id}`}>{x.term}</option>)}</optgroup> : null}
        </select>
        {target.startsWith("concept|") ? <>
          <label className="fo-sr-only" htmlFor={`fo-learn-rel-${c.id}`}>How “{c.term}” relates to it</label>
          <select id={`fo-learn-rel-${c.id}`} value={relation} onChange={(e) => setRelation(e.target.value as ConceptRelation)}>
            {CONCEPT_RELATIONS.map((r) => <option key={r} value={r}>{c.term} {RELATION_WORD[r]}…</option>)}
          </select>
        </> : null}
        <button type="submit" className="fo-secondary" disabled={!target}><Link2 size={13} aria-hidden="true" />Link</button>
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
      <PanelHeader icon={MessageCircleQuestion} title="Questions and uncertainties" level={3} id="fo-learn-q-title" />
      {view.questions.length === 0 ? <p className="fo-muted">Nothing yet. Write what you want to find out, or what you are still unsure about: open questions are part of learning, not a weakness.</p> : null}
      <ul className="fo-learn-list">
        {view.questions.map((q) => (
          <li key={q.id} className="fo-learn-card" id={`fo-learn-${q.id}`} tabIndex={-1}>
            <div className="fo-ev-meta">
              <span className="fo-tag" data-tone={q.status === "open" ? "warn" : undefined}>{q.kind === "uncertainty" ? "Uncertainty" : "Question"}</span>
              <span className="fo-muted">{q.status === "open" ? "Open" : q.status === "answered" ? "Answered" : "Dropped"}</span>
            </div>
            <p>{q.text}</p>
            <LinkList links={q.links} names={names} onUnlink={onUnlink} onOpenClaim={onOpenClaim} />
            <QuestionLink q={q} claims={claims} sources={sources} concepts={view.concepts} onLink={onLink} />
            {q.status === "open" ? (
              <div className="fo-row-actions">
                <button className="fo-link" onClick={() => void onStatus(q, "answered")}>{q.kind === "uncertainty" ? "Resolved" : "Answered"}</button>
                <button className="fo-link" onClick={() => void onStatus(q, "dropped")}>Drop</button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onAdd(text.trim(), kind).then((ok) => ok && setText("")); }}>
        <fieldset className="fo-learn-kind">
          <legend className="fo-sr-only">Kind</legend>
          <label><input type="radio" name="fo-inquiry-kind" checked={kind === "question"} onChange={() => setKind("question")} /> A question to answer</label>
          <label><input type="radio" name="fo-inquiry-kind" checked={kind === "uncertainty"} onChange={() => setKind("uncertainty")} /> Something I am unsure about</label>
        </fieldset>
        <input aria-label={kind === "question" ? "New question" : "New uncertainty"} value={text} onChange={(e) => setText(e.target.value)}
          placeholder={kind === "question" ? "A question you want to answer" : "What you are still unsure about"} />
        <button type="submit" className="fo-primary" disabled={!text.trim()}>{kind === "question" ? "Add question" : "Add uncertainty"}</button>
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
      <label className="fo-sr-only" htmlFor={`fo-learn-qlink-${q.id}`}>What this is about</label>
      <select id={`fo-learn-qlink-${q.id}`} value={target} onChange={(e) => setTarget(e.target.value)}>
        <option value="">About…</option>
        {concepts.length ? <optgroup label="A concept">{concepts.map((c) => <option key={c.id} value={`concept|${c.id}`}>{c.term}</option>)}</optgroup> : null}
        {claims.length ? <optgroup label="A claim">{claims.filter((c) => !c.withdrawn).map((c) => <option key={c.id} value={`claim|${c.id}`}>{clip(c.text)}</option>)}</optgroup> : null}
        {sources.length ? <optgroup label="A source">{sources.map((s) => <option key={s.id} value={`source|${s.id}`}>{clip(s.fields.title ?? "Untitled source")}</option>)}</optgroup> : null}
      </select>
      <button type="submit" className="fo-secondary" disabled={!target}><Link2 size={13} aria-hidden="true" />Link</button>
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
      <PanelHeader icon={Network} title="Connections" level={3} id="fo-learn-conn-title" help={<Why concept="connections" />}>
        {kinds.length > 1 ? <>
          <label className="fo-sr-only" htmlFor="fo-learn-conn-kind">Show</label>
          <select id="fo-learn-conn-kind" value={kind} onChange={(e) => setKind(e.target.value as ConnectionKind | "all")}>
            <option value="all">All ({c.items.length})</option>
            {kinds.map((k) => <option key={k} value={k}>{CONNECTION_WORD[k]} ({c.items.filter((i) => i.kind === k).length})</option>)}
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
  const [label, tone] = BASIS_TAG[i.basis];
  const concept = i.concept_id ? concepts.find((c) => c.id === i.concept_id) : null;
  const ask = i.kind === "disagreement"
    ? `Help me think through this disagreement. ${i.why}`
    : `Help me think about this connection: ${i.title}. ${i.why}`;
  return (
    <li className="fo-learn-card" data-basis={i.basis}>
      <div className="fo-ev-meta">
        <span className="fo-tag">{CONNECTION_WORD[i.kind]}</span>
        <span className="fo-tag" data-tone={tone}>{label}</span>
        {concept ? <span className="fo-muted">Concept: {concept.term}</span> : null}
      </div>
      <p className="fo-learn-conn-title">{i.title}</p>
      <p className="fo-muted">{i.why}</p>
      {i.sources.length ? (
        <ul className="fo-learn-ends" aria-label="Sources">
          {i.sources.map((s) => (
            <li key={s.id}>
              {s.asset_id && onOpenPassage
                ? <button className="fo-link" onClick={() => onOpenPassage(s.asset_id!, s.char_start)}>{s.label}{i.kind === "recurring_term" ? ` (${s.count}×)` : ""}</button>
                : <span>{s.label}</span>}
            </li>
          ))}
        </ul>
      ) : null}
      <div className="fo-row-actions">
        {i.kind === "recurring_term" && i.term && !i.is_concept ? (
          <button className="fo-link" onClick={() => {
            const first = i.sources.find((s) => s.asset_id && s.char_start != null);
            conceptRequests.request({ term: i.term!, where: "a source",
              origin: first ? { type: "source", asset_id: first.asset_id!, char_start: first.char_start!, char_end: first.char_start! + Array.from(i.term!).length, page: null } : null });
          }}><Lightbulb size={13} aria-hidden="true" /> Mark “{i.term}” as a concept</button>
        ) : null}
        {i.basis === "suggested" && i.suggestion_id ? <>
          <button className="fo-link" onClick={() => onDecide(i.suggestion_id!, true)}>Accept</button>
          <button className="fo-link" onClick={() => onDecide(i.suggestion_id!, false)}>Reject</button>
        </> : null}
        <button className="fo-link" onClick={() => askRequests.request({ mode: "reasoning", question: ask })}><Bot size={13} aria-hidden="true" /> Discuss with the assistant</button>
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
      <PanelHeader icon={NotebookPen} title="Your record of learning" level={3} id="fo-learn-rec-title" />
      {view.entries.length === 0 ? <p className="fo-muted">Nothing written yet. These entries are yours; Folio never grades them.</p> : null}
      <ul className="fo-evidence">
        {[...view.entries].reverse().map((e) => (
          <li key={e.id} className="fo-ev">
            <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">{ENTRY_WORD[e.kind]}</span><span className="fo-muted">{when(e.created_at)}</span>
              {e.concept_id ? <span className="fo-muted">· {view.concepts.find((c) => c.id === e.concept_id)?.term ?? "a concept"}</span> : null}</div>
            {e.kind === "misconception" && e.before ? <div className="fo-muted">Before: {e.before}</div> : null}
            <div className="fo-ev-words">{e.text}</div>
          </li>
        ))}
      </ul>
      <form className="fo-claim-form" onSubmit={(ev) => {
        ev.preventDefault();
        void onSave(kind, text.trim(), before.trim() || undefined).then((ok) => { if (ok) { setText(""); setBefore(""); } });
      }}>
        <label htmlFor="fo-learn-kind" className="fo-label">Write an entry</label>
        <select id="fo-learn-kind" value={kind} onChange={(e) => setKind(e.target.value as LearningKind)}>
          {(Object.keys(ENTRY_WORD) as LearningKind[]).map((k) => <option key={k} value={k}>{ENTRY_WORD[k]}</option>)}
        </select>
        {kind === "misconception" ? (
          <textarea aria-label="What you used to think" value={before} onChange={(e) => setBefore(e.target.value)} rows={2} placeholder="What I used to think" />
        ) : null}
        <textarea aria-label="Entry" value={text} onChange={(e) => setText(e.target.value)} rows={3}
          placeholder={kind === "misconception" ? "What I think now, and why" : "In your own words"} />
        <button type="submit" className="fo-primary" disabled={!text.trim() || (kind === "misconception" && !before.trim())}>Save entry</button>
      </form>
    </section>
  );
}

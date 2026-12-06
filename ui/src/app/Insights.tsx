// Project Insights: how the work was done, from the record. Activity timeline, research and
// evidence, learning, work sessions, and the statement of AI use. Every figure comes from the
// core; what the record does not know is shown as not recorded, never estimated.
import { CircleDot, Play } from "lucide-react";
import { onInsightsTab, takeInsightsTab } from "./chrome/insightsBus.ts";
import { useCallback, useEffect, useRef, useState } from "react";
import type { WritingApi } from "../data/writing.ts";
import { WritingSummaryView } from "./writing/WritingSummary.tsx";
import type { ActivityKind } from "../contracts/ActivityKind";
import type { LearningKind } from "../contracts/LearningKind";
import type { LearningView } from "../contracts/LearningView";
import type { MilestoneKind } from "../contracts/MilestoneKind";
import type { MilestoneView } from "../contracts/MilestoneView";
import type { RenderedReport } from "../contracts/RenderedReport";
import type { SourceUse } from "../contracts/SourceUse";
import type { Strand } from "../contracts/Strand";
import type { Timeline } from "../contracts/Timeline";
import type { TimelineEntry } from "../contracts/TimelineEntry";
import type { MemberView } from "../contracts/MemberView";
import { nameOf, peopleApi } from "../data/people.ts";
import type { Trace } from "../contracts/Trace";
import type { WorkSummary } from "../contracts/WorkSummary";
import {
  ACTIVITY_WORD, MARKABLE, MILESTONE_WORD, duration, kindAt, shouldBeat, type ProvenanceApi,
} from "../data/provenance.ts";
import { failureText } from "../data/transport.ts";
import "./insights.css";
import { ReasonDialog } from "./ReasonDialog.tsx";
import type { LearningApi } from "../data/learning.ts";
import { LearningPanel, type LinkSources } from "./learning/LearningPanel.tsx";
import { LearningReviewPanel } from "./learning/LearningReview.tsx";
import { learningRequests } from "./learning/bus.ts";
import { formatDate, t, useT } from "../i18n/index.ts";
import { words } from "../i18n/words.ts";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { ChartColumn, ArrowLeft, Archive, ArchiveRestore, Check, Download, Flag, Plus, Route, Save, X } from "lucide-react";

type Tab = "timeline" | "research" | "learning" | "review" | "work" | "ai" | "writing";
const TAB_WORD = words<Tab>({ timeline: "insights.tab.timeline", research: "insights.tab.research", learning: "insights.tab.learning", work: "insights.tab.work",
  ai: "insights.tab.ai", review: "insights.tab.review", writing: "insights.tab.writing" });
const TABS: { id: Tab; label: string }[] = (["timeline", "research", "learning", "work", "ai"] as Tab[]).map((id) => ({ id, get label() { return TAB_WORD[id]; } }));

const STRAND_WORD = words<Strand>({
  research: "insights.strand.research", writing: "insights.strand.writing", ai: "insights.strand.ai", claims: "insights.strand.claims",
  learning: "insights.strand.learning", work: "insights.strand.work", project: "insights.strand.project",
});

const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

/** A readable line for one recorded event. Unknown event types are shown by their name. */
export function eventWords(type: string, payload: unknown): string {
  const p = (payload ?? {}) as Record<string, unknown>;
  const reason = p.reason ? String(p.reason) : null;
  const page = p.page ? String(p.page) : null;
  const term = p.term ? String(p.term) : null;
  const map: Record<string, () => string> = {
    "work.session_started": () => t("insights.ev.started"),
    "work.session_ended": () => t("insights.ev.ended", { time: duration(Number(p.active_ms ?? 0)) }),
    "recording.paused": () => (reason ? t("insights.ev.pausedWhy", { reason }) : t("insights.ev.paused")),
    "recording.resumed": () => t("insights.ev.resumed", { time: duration(Number(p.paused_ms ?? 0)) }),
    "milestone.marked": () => t("insights.ev.marked", { milestone: MILESTONE_WORD[p.kind as MilestoneKind] ?? String(p.kind) }),
    "research.source_opened": () => t("insights.ev.opened"),
    "research.page_viewed": () => t("insights.ev.viewed", { page: String(p.page ?? "") }),
    "research.passage_highlighted": () => t("insights.ev.highlighted"),
    "research.source_set_aside": () => (reason ? t("insights.ev.asideWhy", { reason }) : t("insights.ev.aside")),
    "research.source_restored": () => t("insights.ev.restored"),
    "research.sources_compared": () => t("insights.ev.compared"),
    "research.highlight_added": () => (page ? t("insights.ev.highlightedPage", { page }) : t("insights.ev.highlighted")),
    "research.highlight_recoloured": () => t("insights.ev.recoloured"),
    "research.highlight_removed": () => t("insights.ev.hlRemoved"),
    "research.highlight_made_evidence": () => t("insights.ev.hlEvidence"),
    "research.note_added": () => (page ? t("insights.ev.notePage", { page }) : t("insights.ev.note")),
    "research.note_removed": () => t("insights.ev.noteRemoved"),
    "evidence.captured": () => t("insights.ev.captured"),
    "evidence.observed": () => t("insights.ev.observed"),
    "evidence.proposed": () => t("insights.ev.proposed"),
    "evidence.decided": () => t("insights.ev.decided"),
    "claim.created": () => t("insights.ev.claim"),
    "learning.position_recorded": () => t("insights.ev.position"),
    "learning.reflection_recorded": () => t("insights.ev.reflection"),
    "learning.misconception_recorded": () => t("insights.ev.misconception"),
    "learning.self_check_recorded": () => t("insights.ev.selfCheck"),
    "learning.concept_added": () => (term ? t("insights.ev.conceptTerm", { term }) : t("insights.ev.concept")),
    "learning.concept_updated": () => (term ? t("insights.ev.revisedTerm", { term }) : t("insights.ev.revised")),
    "learning.question_added": () => t("insights.ev.question"),
    "learning.position_change_suggested": () => t("insights.ev.changeSuggested"),
    "learning.position_change_decided": () => (p.accepted ? t("insights.ev.changeYes") : t("insights.ev.changeNo")),
    "learning.uncertainty_added": () => t("insights.ev.uncertainty"),
    "learning.link_added": () => t("insights.ev.linked"),
    "learning.link_removed": () => (reason ? t("insights.ev.unlinkedWhy", { reason }) : t("insights.ev.unlinked")),
    "learning.connection_suggested": () => t("insights.ev.connSuggested"),
    "learning.connection_decided": () => (p.accepted ? t("insights.ev.connYes") : t("insights.ev.connNo")),
    "learning.review_sharing_set": () => (p.include ? t("insights.ev.shareYes") : t("insights.ev.shareNo")),
    "document.created": () => t("insights.ev.docCreated"),
    "document.saved": () => t("insights.ev.docSaved"),
    "document.renamed": () => t("insights.ev.docRenamed"),
    "document.exported": () => t("insights.ev.docExported"),
    "document.formatted": () => t("insights.ev.docFormatted"),
    "document.layout_changed": () => t("insights.ev.docLayout"),
    "document.settings_changed": () => t("insights.ev.docSettings"),
    "document.restored": () => t("insights.ev.docRestored"),
    "document.passage_restored": () => t("insights.ev.docPassage"),
    "document.picture_inserted": () => t("insights.ev.docPicture"),
    "document.draft_recovered": () => t("insights.ev.docRecovered"),
    "document.combined": () => t("insights.ev.docCombined"),
    "document.archived": () => t("insights.ev.docArchived"),
    "document.unarchived": () => t("insights.ev.docUnarchived"),
    "segment.created": () => t("insights.ev.segCreated"),
    "segment.edited": () => t("insights.ev.segEdited"),
    "asset.imported": () => t("insights.ev.assetImported"),
    "source.created": () => t("insights.ev.srcCreated"),
    "source.updated": () => t("insights.ev.srcUpdated"),
    "source.verified": () => t("insights.ev.srcVerified"),
    "source.detected": () => t("insights.ev.srcDetected"),
    "source.details_detected": () => t("insights.ev.srcDetected"),
    "source.merged": () => t("insights.ev.srcMerged"),
    "source.marked": () => t("insights.ev.srcMarked"),
    "claim.withdrawn": () => t("insights.ev.claimWithdrawn"),
    "claim.linked": () => t("insights.ev.claimLinked"),
    "claim.link_proposed": () => t("insights.ev.claimLinkProposed"),
    "claim.link_accepted": () => t("insights.ev.claimLinkAccepted"),
    "claim.link_rejected": () => t("insights.ev.claimLinkRejected"),
    "claim.link_withdrawn": () => t("insights.ev.claimLinkWithdrawn"),
    "claim.kind_set": () => t("insights.ev.claimKind"),
    "evidence.accepted": () => t("insights.ev.evAccepted"),
    "evidence.rejected": () => t("insights.ev.evRejected"),
    "evidence.ocr_confirmed": () => t("insights.ev.evOcr"),
    "research.note_edited": () => t("insights.ev.noteEdited"),
    "research.highlight_meanings_set": () => t("insights.ev.hlMeanings"),
    "ai.session.started": () => t("insights.ev.aiStarted"),
    "ai.session.ended": () => t("insights.ev.aiEnded"),
    "ai.exchange.recorded": () => t("insights.ev.aiExchange"),
    "ai.suggestion.generated": () => t("insights.ev.aiGenerated"),
    "ai.suggestion.viewed": () => t("insights.ev.aiViewed"),
    "ai.suggestion.accepted": () => t("insights.ev.aiAccepted"),
    "ai.suggestion.partially_accepted": () => t("insights.ev.aiPartly"),
    "ai.suggestion.modified": () => t("insights.ev.aiModified"),
    "ai.suggestion.rejected": () => t("insights.ev.aiRejected"),
    "ai.suggestion.incorporated": () => t("insights.ev.aiIncorporated"),
    "citation.relevance_suggested": () => t("insights.ev.citeSuggested"),
    "citation.relevance_decided": () => t("insights.ev.citeDecided"),
    "citation.typed_linked": () => t("insights.ev.citeTyped"),
    "writing.check.recorded": () => t("insights.ev.writingCheck"),
    "writing.issue.ignored": () => t("insights.ev.writingIgnored"),
    "writing.word.added": () => t("insights.ev.wordAdded"),
    "writing.word.removed": () => t("insights.ev.wordRemoved"),
    "comment.added": () => t("insights.ev.commentAdded"),
    "comment.replied": () => t("insights.ev.commentReplied"),
    "comment.resolved": () => t("insights.ev.commentResolved"),
    "comment.reopened": () => t("insights.ev.commentReopened"),
    "comment.withdrawn": () => t("insights.ev.commentWithdrawn"),
    "code.run.recorded": () => t("insights.ev.codeRun"),
    "figure.captured": () => t("insights.ev.figCaptured"),
    "figure.described": () => t("insights.ev.figDescribed"),
    "project.created": () => t("insights.ev.projCreated"),
    "project.opened": () => t("insights.ev.projOpened"),
    "project.exported": () => t("insights.ev.projExported"),
    "project.backed_up": () => t("insights.ev.projBackup"),
    "handoff.passed": () => t("insights.ev.handoffPassed"),
    "handoff.received": () => t("insights.ev.handoffReceived"),
    "member.joined": () => t("insights.ev.memberJoined"),
    "feedback.imported": () => t("insights.ev.feedbackImported"),
    "settings.appearance.changed": () => t("insights.ev.appearance"),
  };
  // Never the bare event name alone: an event without words of its own is still said to be recorded.
  return map[type]?.() ?? t("insights.ev.other", { type });
}

export interface InsightsLearningProps {
  /** Concepts, connections and the learning review (absent where the core lacks them). */
  learning?: LearningApi | null | undefined;
  research?: LinkSources | null | undefined;
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined;
  onOpenClaim?: ((claimId: string) => void) | undefined;
  /** Open the paper at a passage (the learning review's "where used"). */
  onOpenSection?: ((segmentId: string) => void) | undefined;
}

export function Insights({ api, projectId, onClose, writing, learning, research, onOpenPassage, onOpenClaim, onOpenSection }: { api: ProvenanceApi; projectId: string; onClose: () => void; writing?: WritingApi | null | undefined } & InsightsLearningProps) {
  useT();
  const [tab, setTab] = useState<Tab>(() => {
    const r = learning ? learningRequests.take() : null;
    return r ? r.tab : "timeline";
  });
  const [focusId, setFocusId] = useState<string | null>(null);
  // Review › Integrity opens a report tab (ADR-0062).
  useEffect(() => { const asked = takeInsightsTab(); if (asked) setTab(asked as Tab); return onInsightsTab((x) => { takeInsightsTab(); setTab(x as Tab); }); }, []);
  useEffect(() => learning ? learningRequests.on((r) => { learningRequests.take(); setTab(r.tab); setFocusId(r.focusId ?? null); }) : undefined, [learning]);
  const [timeline, setTimeline] = useState<Timeline | null>(null);
  const [work, setWork] = useState<WorkSummary | null>(null);
  const [milestones, setMilestones] = useState<MilestoneView[]>([]);
  const [uses, setUses] = useState<SourceUse[]>([]);
  const [learningView, setLearning] = useState<LearningView | null>(null);
  const [statement, setStatement] = useState<RenderedReport | null>(null);
  const [trace, setTrace] = useState<Trace | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const fail = useCallback((e: unknown) => setProblem(failureText(e)), []);

  const load = useCallback(async () => {
    try {
      const [t, w, m, u, l, s] = await Promise.all([
        api.timeline(0, 500), api.work(), api.milestones(), api.sources(), api.learning(), api.aiStatement(),
      ]);
      setTimeline(t); setWork(w); setMilestones(m); setUses(u); setLearning(l); setStatement(s);
    } catch (e) { fail(e); }
  }, [api, fail]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const stop = api.watch(() => void load()); return () => stop(); }, [api, load]);

  const act = async (f: () => Promise<unknown>) => { try { await f(); await load(); return true; } catch (e) { fail(e); return false; } };

  return (
    <section className="fo-insights" aria-label={t("insights.title")}>
      <div className="fo-ins-head">
        <ChartColumn size={18} aria-hidden="true" focusable="false" />
        <h2>{t("insights.title")}</h2>
        <InfoTip title={t("insights.title")} text={t("insights.about")} anchor="insights" />
        <span className="fo-grow" />
        <button type="button" className="fo-secondary" onClick={onClose}><ArrowLeft size={14} aria-hidden="true" focusable="false" />{t("insights.back")}</button>
      </div>
      <div role="tablist" aria-label={t("insights.tabs")} className="fo-tabs">
        {[...TABS.flatMap((x) => (x.id === "learning" && learning ? [x, { id: "review" as Tab, label: TAB_WORD.review }] : [x])), ...(writing ? [{ id: "writing" as Tab, label: TAB_WORD.writing }] : [])].map((x) => (
          <button key={x.id} role="tab" aria-selected={tab === x.id} className="fo-tab" onClick={() => setTab(x.id)}>{x.label}</button>
        ))}
      </div>
      {problem ? <div className="fo-banner" role="alert">{problem} <button type="button" className="fo-iconbtn" aria-label={t("insights.dismiss")} data-tip={t("insights.dismiss")} onClick={() => setProblem(null)}><X size={14} aria-hidden="true" focusable="false" /></button></div> : null}
      <div className="fo-ins-body" role="tabpanel">
        {tab === "timeline" ? <TimelineTab timeline={timeline} milestones={milestones}
          onMark={(k, n) => act(() => api.mark(projectId, k, n))} onTrace={(id) => void api.trace(id).then(setTrace, fail)} /> : null}
        {tab === "research" ? <ResearchTab uses={uses} onTrace={(id) => void api.trace(id).then(setTrace, fail)}
          onAside={(a, reason) => act(() => api.research(projectId, reason ? { type: "source_set_aside", asset_id: a, reason } : { type: "source_restored", asset_id: a }))} /> : null}
        {tab === "learning" && learning ? <LearningPanel learning={learning} provenance={api} projectId={projectId} research={research} focusId={focusId}
          onOpenPassage={onOpenPassage} onOpenClaim={onOpenClaim} /> : null}
        {tab === "learning" && !learning ? <LearningTab view={learningView} api={api} projectId={projectId} act={act} /> : null}
        {tab === "review" && learning ? <LearningReviewPanel learning={learning} provenance={api} projectId={projectId}
          onOpenLearning={(id) => { setFocusId(id); setTab("learning"); }} onOpenClaim={onOpenClaim} onOpenPassage={onOpenPassage} onOpenSection={onOpenSection} /> : null}
        {tab === "work" ? <WorkTab work={work} /> : null}
        {tab === "ai" ? <ReportTab report={statement} api={api} fail={fail} /> : null}
        {tab === "writing" && writing ? <WritingSummaryView api={writing} onProblem={fail} /> : null}
        {trace ? <TracePanel trace={trace} onClose={() => setTrace(null)} /> : null}
      </div>
    </section>
  );
}

function TimelineTab({ timeline, milestones, onMark, onTrace }: {
  timeline: Timeline | null; milestones: MilestoneView[];
  onMark: (k: MilestoneKind, note?: string) => Promise<boolean>; onTrace: (id: string) => void;
}) {
  const [strand, setStrand] = useState<Strand | "all">("all");
  const [kind, setKind] = useState<MilestoneKind>("research_started");
  const [note, setNote] = useState("");
  // In a group project: whose actions to show (ADR-0059). An event with no person is the owner's.
  const [members, setMembers] = useState<MemberView[]>([]);
  const [who, setWho] = useState("");
  useEffect(() => { peopleApi()?.members().then(setMembers, () => setMembers([])); }, [timeline]);
  if (!timeline) return <p className="fo-muted">{t("insights.reading")}</p>;
  const owner = members.find((m) => m.role === "owner")?.person_id;
  const personOf = (a: TimelineEntry["entry"]["actor"]): string | null => a.type === "user" ? (a.person ?? owner ?? "owner") : null;
  const shown = [...timeline.entries].reverse()
    .filter((e) => strand === "all" || e.strand === strand)
    .filter((e) => !who || personOf(e.entry.actor) === who);
  return (
    <div className="fo-ins-cols">
      <div>
        <label className="fo-muted" htmlFor="fo-strand">{t("insights.show")}</label>{" "}
        <select id="fo-strand" value={strand} onChange={(e) => setStrand(e.target.value as Strand | "all")}>
          <option value="all">{t("insights.everything")}</option>
          {(Object.keys(STRAND_WORD) as Strand[]).map((s) => <option key={s} value={s}>{STRAND_WORD[s]}</option>)}
        </select>
        {members.length > 1 ? (<>
          {" "}<label className="fo-muted" htmlFor="fo-who">{t("insights.by")}</label>{" "}
          <select id="fo-who" value={who} onChange={(e) => setWho(e.target.value)}>
            <option value="">{t("insights.everyone")}</option>
            {members.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || t("insights.unnamed", { fingerprint: m.fingerprint })}</option>)}
          </select>
        </>) : null}
        {shown.length === 0 ? <p className="fo-muted">{t("insights.nothing")}</p> : null}
        <ol className="fo-tl">
          {shown.map((e) => (
            <li key={e.entry.seq} data-strand={e.strand}>
              <span className="fo-tl-time">{when(e.entry.at)}</span>
              <span className="fo-tag">{STRAND_WORD[e.strand]}</span>
              <span>{eventWords(e.entry.event_type, e.entry.payload)}</span>
              {e.entry.actor.type === "assistant" ? <span className="fo-tag" data-tone="warn">{t("insights.assistant")}</span> : null}
              {members.length > 1 && personOf(e.entry.actor) ? <span className="fo-muted">{nameOf(members, personOf(e.entry.actor))}</span> : null}
              {e.entry.record_id && /^(evd|clm|ast|src|seg)_/.test(e.entry.record_id)
                ? <button type="button" className="fo-quiet" data-tip={t("insights.traceLong")} onClick={() => onTrace(e.entry.record_id!)}><Route size={13} aria-hidden="true" focusable="false" />{t("insights.trace")}</button> : null}
            </li>
          ))}
        </ol>
        {timeline.truncated ? <p className="fo-muted">{t("insights.first500")}</p> : null}
      </div>
      <div className="fo-ins-side">
        <div className="fo-label">{t("insights.milestones")}</div>
        {milestones.length === 0 ? <p className="fo-muted">{t("insights.none")}</p> : null}
        <ul className="fo-ms">
          {milestones.map((m, i) => (
            <li key={i}>
              <strong>{MILESTONE_WORD[m.kind]}</strong>
              <span className="fo-muted">{when(m.at)} · {m.basis === "observed" ? t("insights.found") : t("insights.markedByYou")}</span>
              {m.note ? <span>{m.note}</span> : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onMark(kind, note.trim() || undefined).then((ok) => ok && setNote("")); }}>
          <label htmlFor="fo-ms-kind" className="fo-muted">{t("insights.markWhere")}</label>
          <select id="fo-ms-kind" value={kind} onChange={(e) => setKind(e.target.value as MilestoneKind)}>
            {MARKABLE.map((k) => <option key={k} value={k}>{MILESTONE_WORD[k]}</option>)}
          </select>
          <input aria-label={t("insights.noteOptional")} value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("insights.noteOptional")} maxLength={500} />
          <button type="submit" className="fo-primary"><Flag size={14} aria-hidden="true" focusable="false" />{t("insights.mark")}</button>
        </form>
      </div>
    </div>
  );
}

function ResearchTab({ uses, onTrace, onAside }: {
  uses: SourceUse[]; onTrace: (id: string) => void; onAside: (asset: string, reason: string | null) => Promise<boolean>;
}) {
  const [asking, setAsking] = useState<SourceUse | null>(null);
  if (uses.length === 0) return <p className="fo-muted">{t("insights.noSources")}</p>;
  return (
    <>
    <ReasonDialog title={t("insights.asideTitle", { name: asking?.name ?? "" })} label={t("insights.asideWhy")} required
      description={t("insights.asideAbout")}
      confirm={t("insights.setAside")} isOpen={!!asking} onCancel={() => setAsking(null)}
      onConfirm={(r) => { const u = asking; setAsking(null); if (u) void onAside(u.asset_id, r); }} />
    <table className="fo-table">
      <caption className="fo-muted">{t("insights.usage")}</caption>
      <thead><tr><th>{t("insights.colFile")}</th><th>{t("insights.colOpened")}</th><th>{t("insights.colPages")}</th><th>{t("insights.colHighlights")}</th><th>{t("insights.colEvidence")}</th><th>{t("insights.colClaims")}</th><th>{t("insights.colStatus")}</th><th><span className="fo-sr-only">{t("insights.colActions")}</span></th></tr></thead>
      <tbody>
        {uses.map((u) => (
          <tr key={u.asset_id}>
            <td>{u.name}</td><td>{u.opened}</td><td>{u.pages_viewed}</td><td>{u.highlights}</td><td>{u.evidence}</td><td>{u.claims}</td>
            <td>{u.set_aside ? <span className="fo-tag" data-tone="warn">{t("insights.asideTag", { why: u.set_aside })}</span> : t("insights.inUse")}</td>
            <td className="fo-row-actions">
              <button type="button" className="fo-quiet" data-tip={t("insights.traceLong")} onClick={() => onTrace(u.asset_id)}><Route size={13} aria-hidden="true" focusable="false" />{t("insights.trace")}</button>
              {u.set_aside
                ? <button type="button" className="fo-quiet" onClick={() => void onAside(u.asset_id, null)}><ArchiveRestore size={13} aria-hidden="true" focusable="false" />{t("insights.bringBack")}</button>
                : <button type="button" className="fo-quiet" aria-label={t("insights.setAsideLong", { name: u.name })} onClick={() => setAsking(u)}><Archive size={13} aria-hidden="true" focusable="false" />{t("insights.setAside")}</button>}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
    </>
  );
}

const LEARNING_WORD = words<LearningKind>({
  position: "lpanel.entry.position", reflection: "lpanel.entry.reflection", misconception: "lpanel.entry.misconception", self_check: "lpanel.entry.selfCheck",
});

function LearningTab({ view, api, projectId, act }: {
  view: LearningView | null; api: ProvenanceApi; projectId: string; act: (f: () => Promise<unknown>) => Promise<boolean>;
}) {
  const [kind, setKind] = useState<LearningKind>("position");
  const [text, setText] = useState("");
  const [before, setBefore] = useState("");
  const [term, setTerm] = useState("");
  const [definition, setDefinition] = useState("");
  const [question, setQuestion] = useState("");
  if (!view) return <p className="fo-muted">{t("insights.reading")}</p>;
  const waiting = view.suggestions.filter((s) => s.decided == null);
  return (
    <div className="fo-ins-cols">
      <div>
        {waiting.map((s) => (
          <div key={s.id} className="fo-suggest" role="note">
            <strong>{t("lpanel.noticed")}</strong> {s.note}
            <div className="fo-muted">{t("lpanel.onlySuggestion")}</div>
            <div className="fo-row-actions">
              <button type="button" className="fo-secondary" onClick={() => void act(() => api.decide(projectId, s.id, true))}><Check size={14} aria-hidden="true" focusable="false" />{t("lpanel.yesChanged")}</button>
              <button type="button" className="fo-quiet" onClick={() => void act(() => api.decide(projectId, s.id, false))}><X size={14} aria-hidden="true" focusable="false" />{t("lpanel.noChange")}</button>
            </div>
          </div>
        ))}
        <div className="fo-label">{t("lpanel.record")} <InfoTip title={t("lpanel.record")} text={t("lpanel.entriesAbout")} anchor="learning" /></div>
        {view.entries.length === 0 ? <p className="fo-muted">{t("lpanel.noEntries")}</p> : null}
        <ul className="fo-evidence">
          {[...view.entries].reverse().map((e) => (
            <li key={e.id} className="fo-ev">
              <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">{LEARNING_WORD[e.kind]}</span><span className="fo-muted">{when(e.created_at)}</span></div>
              {e.kind === "misconception" && e.before ? <div className="fo-muted">{t("lpanel.before", { text: e.before })}</div> : null}
              <div className="fo-ev-words">{e.text}</div>
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(ev) => {
          ev.preventDefault();
          void act(() => api.record(projectId, kind, text.trim(), before.trim() || undefined)).then((ok) => { if (ok) { setText(""); setBefore(""); } });
        }}>
          <label htmlFor="fo-learn-kind" className="fo-label">{t("lpanel.writeEntry")}</label>
          <select id="fo-learn-kind" value={kind} onChange={(e) => setKind(e.target.value as LearningKind)}>
            {(Object.keys(LEARNING_WORD) as LearningKind[]).map((k) => <option key={k} value={k}>{LEARNING_WORD[k]}</option>)}
          </select>
          {kind === "misconception" ? (
            <textarea aria-label={t("lpanel.usedToThink")} value={before} onChange={(e) => setBefore(e.target.value)} rows={2} placeholder={t("lpanel.usedToThinkPlaceholder")} />
          ) : null}
          <textarea aria-label={t("lpanel.entry")} value={text} onChange={(e) => setText(e.target.value)} rows={3}
            placeholder={kind === "misconception" ? t("lpanel.thinkNow") : t("lpanel.ownWordsPlaceholder")} />
          <button type="submit" className="fo-primary" disabled={!text.trim() || (kind === "misconception" && !before.trim())}><Save size={14} aria-hidden="true" focusable="false" />{t("lpanel.saveEntry")}</button>
        </form>
      </div>
      <div className="fo-ins-side">
        <div className="fo-label">{t("insights.concepts")}</div>
        <ul className="fo-ms">
          {view.concepts.map((c) => (
            <li key={c.id}>
              <strong>{c.term}</strong><span>{c.definition}</span>
              {c.earlier.length ? <span className="fo-muted">{t("insights.revisedEarlier", { count: c.earlier.length, earlier: c.earlier[c.earlier.length - 1] ?? "" })}</span> : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void act(() => api.addConcept(projectId, term.trim(), definition.trim())).then((ok) => { if (ok) { setTerm(""); setDefinition(""); } }); }}>
          <input aria-label={t("insights.term")} value={term} onChange={(e) => setTerm(e.target.value)} placeholder={t("insights.term")} maxLength={200} />
          <textarea aria-label={t("insights.definition")} value={definition} onChange={(e) => setDefinition(e.target.value)} rows={2} placeholder={t("insights.definition")} />
          <button type="submit" className="fo-primary" disabled={!term.trim() || !definition.trim()}><Plus size={14} aria-hidden="true" focusable="false" />{t("insights.addConcept")}</button>
        </form>
        <div className="fo-label">{t("insights.openQuestions")}</div>
        <ul className="fo-ms">
          {view.questions.map((q) => (
            <li key={q.id}>
              <span>{q.text}</span>
              <span className="fo-muted">{q.status === "open" ? t("lpanel.statusOpen") : q.status === "answered" ? t("lpanel.statusAnswered") : t("lpanel.statusDropped")}</span>
              {q.status === "open" ? (
                <span className="fo-row-actions">
                  <button type="button" className="fo-secondary" onClick={() => void act(() => api.setQuestion(projectId, q.id, q.revision, "answered"))}><Check size={13} aria-hidden="true" focusable="false" />{t("lpanel.answered")}</button>
                  <button type="button" className="fo-quiet" onClick={() => void act(() => api.setQuestion(projectId, q.id, q.revision, "dropped"))}><X size={13} aria-hidden="true" focusable="false" />{t("lpanel.drop")}</button>
                </span>
              ) : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void act(() => api.addQuestion(projectId, question.trim())).then((ok) => ok && setQuestion("")); }}>
          <input aria-label={t("lpanel.newQuestion")} value={question} onChange={(e) => setQuestion(e.target.value)} placeholder={t("lpanel.questionPlaceholder")} />
          <button type="submit" className="fo-primary" disabled={!question.trim()}><Plus size={14} aria-hidden="true" focusable="false" />{t("lpanel.addQuestion")}</button>
        </form>
      </div>
    </div>
  );
}

function WorkTab({ work }: { work: WorkSummary | null }) {
  if (!work) return <p className="fo-muted">{t("insights.reading")}</p>;
  if (work.sessions.length === 0) return <p className="fo-muted">{t("insights.noActivity")}</p>;
  const longest = Math.max(...work.sessions.map((s) => s.elapsed_ms), 1);
  const sessions = [...work.sessions].sort((a, b) => a.started_at - b.started_at);
  return (
    <div>
      <p>
        <strong>{duration(work.active_ms)}</strong> {t("insights.workSummary", { count: work.sessions.length })}{" "}
        {t("insights.gaps", { time: duration(work.idle_threshold_ms) })}{" "}
        {work.pauses.length ? t("insights.paused", { count: work.pauses.length, time: duration(work.paused_ms) }) : t("insights.neverPaused")}
      </p>
      <div className="fo-label">{t("insights.byKind")}</div>
      <ul className="fo-bars" aria-label={t("insights.byKindLabel")}>
        {work.by_kind.map((k) => (
          <li key={k.kind}>
            <span className="fo-bar-label">{ACTIVITY_WORD[k.kind as ActivityKind]}</span>
            <span className="fo-bar"><span className="fo-bar-fill" style={{ width: `${(100 * k.active_ms) / Math.max(work.active_ms, 1)}%` }} /></span>
            <span className="fo-muted">{duration(k.active_ms)}</span>
          </li>
        ))}
      </ul>
      <div className="fo-label">{t("insights.sessions")}</div>
      <ol className="fo-sessions">
        {sessions.map((s, i) => {
          const gap = i > 0 ? s.started_at - sessions[i - 1]!.last_at : null;
          return (
            <li key={s.id}>
              {gap != null ? <div className="fo-gap">{t("insights.idle", { time: duration(gap) })}</div> : null}
              <div className="fo-session">
                <span className="fo-tl-time">{when(s.started_at)}</span>
                <span className="fo-bar"><span className="fo-bar-fill" style={{ width: `${(100 * s.active_ms) / longest}%` }} /></span>
                <span>{t("insights.active", { time: duration(s.active_ms) })}{s.ended_at == null ? t("insights.now") : ""}</span>
              </div>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

function ReportTab({ report, api, fail }: { report: RenderedReport | null; api: ProvenanceApi; fail: (e: unknown) => void }) {
  const frame = useRef<HTMLIFrameElement>(null);
  const download = async (which: "ai" | "full", fmt: "md" | "html") => {
    try {
      const r = which === "ai" ? (report ?? await api.aiStatement()) : await api.report();
      const blob = new Blob([fmt === "md" ? r.markdown : r.html], { type: fmt === "md" ? "text/markdown" : "text/html" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = `${which === "ai" ? "ai-use-statement" : "provenance-report"}.${fmt}`;
      a.click();
      URL.revokeObjectURL(a.href);
    } catch (e) { fail(e); }
  };
  if (!report) return <p className="fo-muted">{t("insights.writingStatement")}</p>;
  return (
    <div>
      <div className="fo-ev-meta">
        <span className="fo-tag" data-tone={report.record_intact ? "ok" : "danger"}>{report.record_intact ? t("insights.intact") : t("insights.altered")}</span>
        <span className="fo-muted">{t("insights.fingerprint", { fp: report.fingerprint.slice(0, 16) })}</span>
        <span className="fo-grow" />
        <span className="fo-muted">{t("insights.saveStatement")}</span>
        <button type="button" className="fo-secondary" aria-label={t("insights.saveMdLong")} onClick={() => void download("ai", "md")}><Download size={14} aria-hidden="true" focusable="false" />{t("insights.saveMd")}</button>
        <button type="button" className="fo-secondary" aria-label={t("insights.saveHtmlLong")} onClick={() => void download("ai", "html")}><Download size={14} aria-hidden="true" focusable="false" />{t("insights.saveHtml")}</button>
        <button type="button" className="fo-secondary" aria-label={t("insights.saveFullLong")} onClick={() => void download("full", "html")}><Download size={14} aria-hidden="true" focusable="false" />{t("insights.saveFull")}</button>
      </div>
      <iframe ref={frame} className="fo-report" title={report.title} sandbox="" srcDoc={report.html} />
    </div>
  );
}

function TracePanel({ trace, onClose }: { trace: Trace; onClose: () => void }) {
  const label = (id: string) => trace.nodes.find((n) => n.id === id)?.label ?? id;
  return (
    <div className="fo-trace" role="dialog" aria-label={t("insights.traceTitle")}>
      <div className="fo-ins-head"><Route size={16} aria-hidden="true" focusable="false" /><strong>{t("insights.traceTitle")}</strong><span className="fo-grow" />
        <button type="button" className="fo-iconbtn" aria-label={t("insights.closeTrace")} data-tip={t("insights.close")} onClick={onClose}><X size={14} aria-hidden="true" focusable="false" /></button></div>
      <ul className="fo-ms">
        {trace.edges.map((e, i) => (
          <li key={i}>
            <span>{label(e.from)} → <em>{e.relation.replace(/_/g, " ")}</em> → {label(e.to)}</span>
            <span className="fo-muted">{e.basis === "observed" ? t("insights.checked") : e.basis === "declared" ? t("insights.said") : t("insights.suggested")}</span>
          </li>
        ))}
        {trace.edges.length === 0 ? trace.nodes.map((n) => <li key={n.id}><span>{n.kind}: {n.label}</span></li>) : null}
      </ul>
      {trace.not_available.map((n) => <p key={n} className="fo-muted">{n}</p>)}
      <div className="fo-label">{t("insights.events")}</div>
      <ol className="fo-tl">
        {trace.events.map((e) => <li key={e.seq}><span className="fo-tl-time">{when(e.at)}</span><span>{eventWords(e.event_type, e.payload)}</span></li>)}
      </ol>
    </div>
  );
}

/** Pause / resume recording, in the status bar. A pause is always disclosed in the reports. */
export function RecordingControl({ api, projectId }: { api: ProvenanceApi; projectId: string }) {
  const [paused, setPaused] = useState<boolean | null>(null);
  const refresh = useCallback(() => { void api.work().then((w) => setPaused(w.recording_paused), () => setPaused(null)); }, [api]);
  useEffect(() => { refresh(); const stop = api.watch(refresh); return () => stop(); }, [api, refresh]);
  const [asking, setAsking] = useState(false);
  const t = useT();
  if (paused == null) return null;
  const dialog = <ReasonDialog title={t("shell.pauseRecordingQ")} label={t("shell.reasonOptional")} required={false}
    description={t("shell.pauseShownInReports")} confirm={t("shell.pause")} isOpen={asking}
    onCancel={() => setAsking(false)} onConfirm={(r) => { setAsking(false); void api.pause(projectId, r || undefined).then(refresh); }} />;
  return paused ? (
    <span className="fo-paused" role="status">
      {t("shell.recordingPaused")}
      <button type="button" className="fo-paused-resume" onClick={() => void api.resume(projectId).then(refresh)}><Play size={12} aria-hidden="true" />{t("shell.resume")}</button>
    </span>
  ) : (
    <>
      <button type="button" className="fo-iconbtn fo-recording" aria-label={t("shell.recordingPause")}
        data-tip={t("ribbon.status.recordingTip")} onClick={() => setAsking(true)}>
        <CircleDot size={14} aria-hidden="true" focusable="false" />
      </button>
      {dialog}
    </>
  );
}

/** Report activity kinds (never content) while the student works in this window. */
export function useHeartbeat(api: ProvenanceApi | null | undefined, projectId: string | null) {
  const last = useRef<{ at: number; kind: ActivityKind } | null>(null);
  useEffect(() => {
    if (!api || !projectId) return;
    last.current = null;
    const on = (e: Event) => {
      if (document.visibilityState !== "visible") return;
      const kind = kindAt(e.target instanceof Element ? e.target : null);
      const now = Date.now();
      if (!shouldBeat(last.current, kind, now)) return;
      last.current = { at: now, kind };
      void api.heartbeat(projectId, kind).catch(() => {});
    };
    const events = ["keydown", "pointerdown", "wheel", "scroll"] as const;
    for (const t of events) document.addEventListener(t, on, { passive: true, capture: true });
    return () => { for (const t of events) document.removeEventListener(t, on, { capture: true }); };
  }, [api, projectId]);
}

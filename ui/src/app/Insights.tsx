// Project Insights: how the work was done, from the record. Activity timeline, research and
// evidence, learning, work sessions, and the statement of AI use. Every figure comes from the
// core; what the record does not know is shown as not recorded, never estimated.
import { CircleDot } from "lucide-react";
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
import { formatDate } from "../i18n/index.ts";
import { useT } from "../i18n/index.ts";

type Tab = "timeline" | "research" | "learning" | "review" | "work" | "ai" | "writing";
const TABS: { id: Tab; label: string }[] = [
  { id: "timeline", label: "Activity timeline" },
  { id: "research", label: "Research & evidence" },
  { id: "learning", label: "Learning" },
  { id: "work", label: "Work sessions" },
  { id: "ai", label: "AI statement" },
];

const STRAND_WORD: Record<Strand, string> = {
  research: "Research", writing: "Writing", ai: "Assistant", claims: "Claims", learning: "Learning", work: "Work", project: "Project",
};

const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

/** A readable line for one recorded event. Unknown event types are shown by their name. */
export function eventWords(t: string, payload: unknown): string {
  const p = (payload ?? {}) as Record<string, unknown>;
  const map: Record<string, string> = {
    "work.session_started": "Started working",
    "work.session_ended": `Stopped working (${duration(Number(p.active_ms ?? 0))} active)`,
    "recording.paused": `Recording paused${p.reason ? ` — ${String(p.reason)}` : ""}`,
    "recording.resumed": `Recording resumed after ${duration(Number(p.paused_ms ?? 0))}`,
    "milestone.marked": `Marked: ${MILESTONE_WORD[p.kind as MilestoneKind] ?? String(p.kind)}`,
    "research.source_opened": "Opened a source",
    "research.page_viewed": `Viewed page ${String(p.page ?? "")}`,
    "research.passage_highlighted": "Highlighted a passage",
    "research.source_set_aside": `Set a source aside${p.reason ? ` — ${String(p.reason)}` : ""}`,
    "research.source_restored": "Put a source back in use",
    "research.sources_compared": "Compared sources side by side",
    "research.highlight_added": `Highlighted a passage${p.page ? ` on page ${String(p.page)}` : ""}`,
    "research.highlight_recoloured": "Changed a highlight's colour",
    "research.highlight_removed": "Removed a highlight (kept in the record)",
    "research.highlight_made_evidence": "Saved a highlight as evidence",
    "research.note_added": `Wrote a note on a source${p.page ? `, page ${String(p.page)}` : ""}`,
    "research.note_removed": "Removed a note (kept in the record)",
    "evidence.captured": "Saved evidence from a source",
    "evidence.observed": "Wrote an observation",
    "evidence.proposed": "Assistant proposed evidence",
    "evidence.decided": "Decided on proposed evidence",
    "claim.created": "Wrote a claim",
    "learning.position_recorded": "Recorded a position",
    "learning.reflection_recorded": "Wrote a reflection",
    "learning.misconception_recorded": "Corrected an understanding",
    "learning.self_check_recorded": "Wrote a self-check",
    "learning.concept_added": `Defined a concept${p.term ? `: ${String(p.term)}` : ""}`,
    "learning.concept_updated": `Revised a definition${p.term ? `: ${String(p.term)}` : ""}`,
    "learning.question_added": "Asked a question",
    "learning.position_change_suggested": "Assistant suggested your position may have changed",
    "learning.position_change_decided": p.accepted ? "Agreed your position changed" : "Said your position did not change",
    "learning.uncertainty_added": "Noted something you are unsure about",
    "learning.link_added": "Linked a concept or question",
    "learning.link_removed": `Removed a link${p.reason ? ` — ${String(p.reason)}` : ""} (kept in the record)`,
    "learning.connection_suggested": "Assistant suggested a connection",
    "learning.connection_decided": p.accepted ? "Accepted a suggested connection" : "Rejected a suggested connection",
    "learning.review_sharing_set": p.include ? "Chose to include the learning review in reports" : "Chose to leave the learning review out of reports",
  };
  return map[t] ?? t;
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
  const [tab, setTab] = useState<Tab>(() => {
    const r = learning ? learningRequests.take() : null;
    return r ? r.tab : "timeline";
  });
  const [focusId, setFocusId] = useState<string | null>(null);
  // Review › Integrity opens a report tab (ADR-0062).
  useEffect(() => { const t = takeInsightsTab(); if (t) setTab(t as Tab); return onInsightsTab((x) => { takeInsightsTab(); setTab(x as Tab); }); }, []);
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
    <section className="fo-insights" aria-label="Project insights">
      <div className="fo-ins-head">
        <h2>Project insights</h2>
        <span className="fo-muted">From this project's record only. Time is a record of activity, not a measure of effort.</span>
        <span className="fo-grow" />
        <button className="fo-link" onClick={onClose}>Back to sources</button>
      </div>
      <div role="tablist" aria-label="Insights" className="fo-tabs">
        {[...TABS.flatMap((t) => (t.id === "learning" && learning ? [t, { id: "review" as Tab, label: "Learning review" }] : [t])), ...(writing ? [{ id: "writing" as Tab, label: "Writing" }] : [])].map((t) => (
          <button key={t.id} role="tab" aria-selected={tab === t.id} className="fo-tab" onClick={() => setTab(t.id)}>{t.label}</button>
        ))}
      </div>
      {problem ? <div className="fo-banner" role="alert">{problem} <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></div> : null}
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
  if (!timeline) return <p className="fo-muted">Reading the record…</p>;
  const owner = members.find((m) => m.role === "owner")?.person_id;
  const personOf = (a: TimelineEntry["entry"]["actor"]): string | null => a.type === "user" ? (a.person ?? owner ?? "owner") : null;
  const shown = [...timeline.entries].reverse()
    .filter((e) => strand === "all" || e.strand === strand)
    .filter((e) => !who || personOf(e.entry.actor) === who);
  return (
    <div className="fo-ins-cols">
      <div>
        <label className="fo-muted" htmlFor="fo-strand">Show</label>{" "}
        <select id="fo-strand" value={strand} onChange={(e) => setStrand(e.target.value as Strand | "all")}>
          <option value="all">Everything</option>
          {(Object.keys(STRAND_WORD) as Strand[]).map((s) => <option key={s} value={s}>{STRAND_WORD[s]}</option>)}
        </select>
        {members.length > 1 ? (<>
          {" "}<label className="fo-muted" htmlFor="fo-who">by</label>{" "}
          <select id="fo-who" value={who} onChange={(e) => setWho(e.target.value)}>
            <option value="">Everyone</option>
            {members.map((m) => <option key={m.person_id} value={m.person_id}>{m.display_name || `Unnamed member (${m.fingerprint})`}</option>)}
          </select>
        </>) : null}
        {shown.length === 0 ? <p className="fo-muted">Nothing recorded here yet.</p> : null}
        <ol className="fo-tl">
          {shown.map((e) => (
            <li key={e.entry.seq} data-strand={e.strand}>
              <span className="fo-tl-time">{when(e.entry.at)}</span>
              <span className="fo-tag">{STRAND_WORD[e.strand]}</span>
              <span>{eventWords(e.entry.event_type, e.entry.payload)}</span>
              {e.entry.actor.type === "assistant" ? <span className="fo-tag" data-tone="warn">Assistant</span> : null}
              {members.length > 1 && personOf(e.entry.actor) ? <span className="fo-muted">{nameOf(members, personOf(e.entry.actor))}</span> : null}
              {e.entry.record_id && /^(evd|clm|ast|src|seg)_/.test(e.entry.record_id)
                ? <button className="fo-link" onClick={() => onTrace(e.entry.record_id!)}>Trace</button> : null}
            </li>
          ))}
        </ol>
        {timeline.truncated ? <p className="fo-muted">Showing the first 500 events.</p> : null}
      </div>
      <div className="fo-ins-side">
        <div className="fo-label">Milestones</div>
        {milestones.length === 0 ? <p className="fo-muted">None yet.</p> : null}
        <ul className="fo-ms">
          {milestones.map((m, i) => (
            <li key={i}>
              <strong>{MILESTONE_WORD[m.kind]}</strong>
              <span className="fo-muted">{when(m.at)} · {m.basis === "observed" ? "found in the record" : "marked by you"}</span>
              {m.note ? <span>{m.note}</span> : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void onMark(kind, note.trim() || undefined).then((ok) => ok && setNote("")); }}>
          <label htmlFor="fo-ms-kind" className="fo-muted">Mark where you are</label>
          <select id="fo-ms-kind" value={kind} onChange={(e) => setKind(e.target.value as MilestoneKind)}>
            {MARKABLE.map((k) => <option key={k} value={k}>{MILESTONE_WORD[k]}</option>)}
          </select>
          <input aria-label="Note (optional)" value={note} onChange={(e) => setNote(e.target.value)} placeholder="Note (optional)" maxLength={500} />
          <button type="submit" className="fo-primary">Mark milestone</button>
        </form>
      </div>
    </div>
  );
}

function ResearchTab({ uses, onTrace, onAside }: {
  uses: SourceUse[]; onTrace: (id: string) => void; onAside: (asset: string, reason: string | null) => Promise<boolean>;
}) {
  const [asking, setAsking] = useState<SourceUse | null>(null);
  if (uses.length === 0) return <p className="fo-muted">No sources imported yet.</p>;
  return (
    <>
    <ReasonDialog title={`Set “${asking?.name ?? ""}” aside?`} label="Why set this source aside?" required
      description="For example: irrelevant, unreliable, a duplicate. The reason is kept in the record; you can bring it back at any time."
      confirm="Set aside" isOpen={!!asking} onCancel={() => setAsking(null)}
      onConfirm={(r) => { const u = asking; setAsking(null); if (u) void onAside(u.asset_id, r); }} />
    <table className="fo-table">
      <caption className="fo-muted">How each source was used, counted from the record.</caption>
      <thead><tr><th>File</th><th>Opened</th><th>Pages viewed</th><th>Highlights</th><th>Evidence</th><th>Claims resting on it</th><th>Status</th><th><span className="fo-sr-only">Actions</span></th></tr></thead>
      <tbody>
        {uses.map((u) => (
          <tr key={u.asset_id}>
            <td>{u.name}</td><td>{u.opened}</td><td>{u.pages_viewed}</td><td>{u.highlights}</td><td>{u.evidence}</td><td>{u.claims}</td>
            <td>{u.set_aside ? <span className="fo-tag" data-tone="warn">Set aside: {u.set_aside}</span> : "In use"}</td>
            <td className="fo-row-actions">
              <button className="fo-link" onClick={() => onTrace(u.asset_id)}>Trace</button>
              {u.set_aside
                ? <button className="fo-link" onClick={() => void onAside(u.asset_id, null)}>Bring back</button>
                : <button className="fo-link" aria-label={`Set ${u.name} aside`} onClick={() => setAsking(u)}>Set aside</button>}
            </td>
          </tr>
        ))}
      </tbody>
    </table>
    </>
  );
}

const LEARNING_WORD: Record<LearningKind, string> = {
  position: "Where I stand now", reflection: "Reflection", misconception: "What I used to think", self_check: "Explain it in my own words",
};

function LearningTab({ view, api, projectId, act }: {
  view: LearningView | null; api: ProvenanceApi; projectId: string; act: (f: () => Promise<unknown>) => Promise<boolean>;
}) {
  const [kind, setKind] = useState<LearningKind>("position");
  const [text, setText] = useState("");
  const [before, setBefore] = useState("");
  const [term, setTerm] = useState("");
  const [definition, setDefinition] = useState("");
  const [question, setQuestion] = useState("");
  if (!view) return <p className="fo-muted">Reading the record…</p>;
  const waiting = view.suggestions.filter((s) => s.decided == null);
  return (
    <div className="fo-ins-cols">
      <div>
        {waiting.map((s) => (
          <div key={s.id} className="fo-suggest" role="note">
            <strong>The assistant noticed:</strong> {s.note}
            <div className="fo-muted">Only a suggestion. You decide whether it is right.</div>
            <button className="fo-link" onClick={() => void act(() => api.decide(projectId, s.id, true))}>Yes, my position changed</button>{" "}
            <button className="fo-link" onClick={() => void act(() => api.decide(projectId, s.id, false))}>No, it did not</button>
          </div>
        ))}
        <div className="fo-label">Your record of learning</div>
        {view.entries.length === 0 ? <p className="fo-muted">Nothing written yet. These entries are yours; Folio never grades them.</p> : null}
        <ul className="fo-evidence">
          {[...view.entries].reverse().map((e) => (
            <li key={e.id} className="fo-ev">
              <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">{LEARNING_WORD[e.kind]}</span><span className="fo-muted">{when(e.created_at)}</span></div>
              {e.kind === "misconception" && e.before ? <div className="fo-muted">Before: {e.before}</div> : null}
              <div className="fo-ev-words">{e.text}</div>
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(ev) => {
          ev.preventDefault();
          void act(() => api.record(projectId, kind, text.trim(), before.trim() || undefined)).then((ok) => { if (ok) { setText(""); setBefore(""); } });
        }}>
          <label htmlFor="fo-learn-kind" className="fo-label">Write an entry</label>
          <select id="fo-learn-kind" value={kind} onChange={(e) => setKind(e.target.value as LearningKind)}>
            {(Object.keys(LEARNING_WORD) as LearningKind[]).map((k) => <option key={k} value={k}>{LEARNING_WORD[k]}</option>)}
          </select>
          {kind === "misconception" ? (
            <textarea aria-label="What you used to think" value={before} onChange={(e) => setBefore(e.target.value)} rows={2} placeholder="What I used to think" />
          ) : null}
          <textarea aria-label="Entry" value={text} onChange={(e) => setText(e.target.value)} rows={3}
            placeholder={kind === "misconception" ? "What I think now, and why" : "In your own words"} />
          <button type="submit" className="fo-primary" disabled={!text.trim() || (kind === "misconception" && !before.trim())}>Save entry</button>
        </form>
      </div>
      <div className="fo-ins-side">
        <div className="fo-label">Concepts</div>
        <ul className="fo-ms">
          {view.concepts.map((c) => (
            <li key={c.id}>
              <strong>{c.term}</strong><span>{c.definition}</span>
              {c.earlier.length ? <span className="fo-muted">Revised {c.earlier.length} time{c.earlier.length === 1 ? "" : "s"}; earlier: “{c.earlier[c.earlier.length - 1]}”</span> : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void act(() => api.addConcept(projectId, term.trim(), definition.trim())).then((ok) => { if (ok) { setTerm(""); setDefinition(""); } }); }}>
          <input aria-label="Term" value={term} onChange={(e) => setTerm(e.target.value)} placeholder="Term" maxLength={200} />
          <textarea aria-label="Definition in your own words" value={definition} onChange={(e) => setDefinition(e.target.value)} rows={2} placeholder="Definition in your own words" />
          <button type="submit" className="fo-primary" disabled={!term.trim() || !definition.trim()}>Add concept</button>
        </form>
        <div className="fo-label">Open questions</div>
        <ul className="fo-ms">
          {view.questions.map((q) => (
            <li key={q.id}>
              <span>{q.text}</span>
              <span className="fo-muted">{q.status === "open" ? "Open" : q.status === "answered" ? "Answered" : "Dropped"}</span>
              {q.status === "open" ? (
                <span>
                  <button className="fo-link" onClick={() => void act(() => api.setQuestion(projectId, q.id, q.revision, "answered"))}>Answered</button>{" "}
                  <button className="fo-link" onClick={() => void act(() => api.setQuestion(projectId, q.id, q.revision, "dropped"))}>Drop</button>
                </span>
              ) : null}
            </li>
          ))}
        </ul>
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void act(() => api.addQuestion(projectId, question.trim())).then((ok) => ok && setQuestion("")); }}>
          <input aria-label="New question" value={question} onChange={(e) => setQuestion(e.target.value)} placeholder="A question you want to answer" />
          <button type="submit" className="fo-primary" disabled={!question.trim()}>Add question</button>
        </form>
      </div>
    </div>
  );
}

function WorkTab({ work }: { work: WorkSummary | null }) {
  if (!work) return <p className="fo-muted">Reading the record…</p>;
  if (work.sessions.length === 0) return <p className="fo-muted">No activity recorded yet.</p>;
  const longest = Math.max(...work.sessions.map((s) => s.elapsed_ms), 1);
  const sessions = [...work.sessions].sort((a, b) => a.started_at - b.started_at);
  return (
    <div>
      <p>
        <strong>{duration(work.active_ms)}</strong> of recorded activity over {work.sessions.length} session{work.sessions.length === 1 ? "" : "s"}.
        Gaps longer than {duration(work.idle_threshold_ms)} are not counted.
        {work.pauses.length ? ` Recording was paused ${work.pauses.length} time${work.pauses.length === 1 ? "" : "s"} (${duration(work.paused_ms)}).` : " Recording was never paused."}
      </p>
      <div className="fo-label">By kind of activity</div>
      <ul className="fo-bars" aria-label="Active time by kind">
        {work.by_kind.map((k) => (
          <li key={k.kind}>
            <span className="fo-bar-label">{ACTIVITY_WORD[k.kind as ActivityKind]}</span>
            <span className="fo-bar"><span className="fo-bar-fill" style={{ width: `${(100 * k.active_ms) / Math.max(work.active_ms, 1)}%` }} /></span>
            <span className="fo-muted">{duration(k.active_ms)}</span>
          </li>
        ))}
      </ul>
      <div className="fo-label">Sessions — active time, and gaps between sessions (not counted)</div>
      <ol className="fo-sessions">
        {sessions.map((s, i) => {
          const gap = i > 0 ? s.started_at - sessions[i - 1]!.last_at : null;
          return (
            <li key={s.id}>
              {gap != null ? <div className="fo-gap">Idle {duration(gap)} — not counted</div> : null}
              <div className="fo-session">
                <span className="fo-tl-time">{when(s.started_at)}</span>
                <span className="fo-bar"><span className="fo-bar-fill" style={{ width: `${(100 * s.active_ms) / longest}%` }} /></span>
                <span>{duration(s.active_ms)} active{s.ended_at == null ? " · now" : ""}</span>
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
  if (!report) return <p className="fo-muted">Writing the statement from the record…</p>;
  return (
    <div>
      <div className="fo-ev-meta">
        <span className="fo-tag" data-tone={report.record_intact ? "ok" : "danger"}>{report.record_intact ? "Record intact" : "Record altered"}</span>
        <span className="fo-muted">Fingerprint {report.fingerprint.slice(0, 16)}… · written by Folio from recorded events, no AI</span>
        <span className="fo-grow" />
        <button className="fo-link" onClick={() => void download("ai", "md")}>Save statement (Markdown)</button>
        <button className="fo-link" onClick={() => void download("ai", "html")}>Save statement (HTML)</button>
        <button className="fo-link" onClick={() => void download("full", "html")}>Save full provenance report</button>
      </div>
      <iframe ref={frame} className="fo-report" title={report.title} sandbox="" srcDoc={report.html} />
    </div>
  );
}

function TracePanel({ trace, onClose }: { trace: Trace; onClose: () => void }) {
  const label = (id: string) => trace.nodes.find((n) => n.id === id)?.label ?? id;
  return (
    <div className="fo-trace" role="dialog" aria-label="Trace">
      <div className="fo-ins-head"><strong>Trace</strong><span className="fo-grow" /><button className="fo-link" onClick={onClose}>Close</button></div>
      <ul className="fo-ms">
        {trace.edges.map((e, i) => (
          <li key={i}>
            <span>{label(e.from)} → <em>{e.relation.replace(/_/g, " ")}</em> → {label(e.to)}</span>
            <span className="fo-muted">{e.basis === "observed" ? "checked by Folio" : e.basis === "declared" ? "said by you" : "suggested"}</span>
          </li>
        ))}
        {trace.edges.length === 0 ? trace.nodes.map((n) => <li key={n.id}><span>{n.kind}: {n.label}</span></li>) : null}
      </ul>
      {trace.not_available.map((n) => <p key={n} className="fo-muted">{n}</p>)}
      <div className="fo-label">Events</div>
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
      <button className="fo-link fo-link--light" onClick={() => void api.resume(projectId).then(refresh)}>{t("shell.resume")}</button>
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

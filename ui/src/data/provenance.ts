// Provenance client: the process record (work sessions, pauses, milestones, research use, the
// timeline, traces, learning) and the reports Folio writes from it. The core owns all of it;
// this only asks. Heartbeats carry a kind of activity and nothing else — never what was typed.
import type { ActivityKind } from "../contracts/ActivityKind";
import type { LearningKind } from "../contracts/LearningKind";
import type { LearningView } from "../contracts/LearningView";
import type { MilestoneKind } from "../contracts/MilestoneKind";
import type { MilestoneView } from "../contracts/MilestoneView";
import type { QuestionStatus } from "../contracts/QuestionStatus";
import type { RenderedReport } from "../contracts/RenderedReport";
import type { ResearchActivity } from "../contracts/ResearchActivity";
import type { SourceUse } from "../contracts/SourceUse";
import type { Timeline } from "../contracts/Timeline";
import type { Trace } from "../contracts/Trace";
import type { WorkSummary } from "../contracts/WorkSummary";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";
import { reportLang } from "../i18n/index.ts";

export interface ProvenanceApi {
  work(): Promise<WorkSummary>;
  milestones(): Promise<MilestoneView[]>;
  sources(): Promise<SourceUse[]>;
  timeline(after?: number, limit?: number): Promise<Timeline>;
  trace(id: string): Promise<Trace>;
  learning(): Promise<LearningView>;
  aiStatement(): Promise<RenderedReport>;
  report(): Promise<RenderedReport>;
  heartbeat(projectId: string, kind: ActivityKind): Promise<unknown>;
  pause(projectId: string, reason?: string): Promise<unknown>;
  resume(projectId: string): Promise<unknown>;
  mark(projectId: string, kind: MilestoneKind, note?: string): Promise<unknown>;
  research(projectId: string, a: ResearchActivity): Promise<unknown>;
  record(projectId: string, kind: LearningKind, text: string, before?: string): Promise<unknown>;
  addConcept(projectId: string, term: string, definition: string): Promise<unknown>;
  addQuestion(projectId: string, text: string): Promise<unknown>;
  setQuestion(projectId: string, id: string, revision: number, status: QuestionStatus): Promise<unknown>;
  decide(projectId: string, suggestionId: string, accept: boolean, note?: string): Promise<unknown>;
  /** Called when anything in the record may have changed. */
  watch(onChanged: () => void): Subscription;
}

export function provenanceFrom(t: CoreTransport): ProvenanceApi {
  const run = (type: string, projectId: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target));
  return {
    work: () => t.query("provenance.work"),
    milestones: () => t.query("provenance.milestones"),
    sources: () => t.query("provenance.sources"),
    timeline: (after = 0, limit = 500) => t.query("provenance.timeline", { after, limit }),
    trace: (id) => t.query("provenance.trace", { id }),
    learning: () => t.query("learning.view"),
    // Folio's own words in the interface language; the student's never change (ADR-0062).
    aiStatement: () => t.query("provenance.ai_statement", { lang: reportLang() }),
    report: () => t.query("provenance.report", { lang: reportLang() }),
    heartbeat: (p, kind) => run("activity.heartbeat", p, { kind }),
    pause: (p, reason) => run("recording.pause", p, reason ? { reason } : {}),
    resume: (p) => run("recording.resume", p, {}),
    mark: (p, kind, note) => run("milestone.mark", p, note ? { kind, note } : { kind }),
    research: (p, a) => run("research.activity", p, a),
    record: (p, kind, text, before) => run("learning.record", p, before ? { kind, text, before } : { kind, text }),
    addConcept: (p, term, definition) => run("learning.concept.add", p, { term, definition, source_ids: [] }),
    addQuestion: (p, text) => run("learning.question.add", p, { text }),
    setQuestion: (p, id, revision, status) =>
      run("learning.question.set_status", p, { status }, { record_id: id, expected_revision: revision }),
    decide: (p, id, accept, note) =>
      run("learning.position_change.decide", p, note ? { accept, note } : { accept }, { record_id: id, expected_revision: null }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({ onEvent: () => onChanged(), onGap: () => onChanged() });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

/** How often a heartbeat may be sent while the student is active (well under the idle threshold,
 *  so active time is counted to within this much). */
export const HEARTBEAT_EVERY_MS = 20_000;

/** Decide whether to send a heartbeat now: at most one per interval, and only for a kind of
 *  activity. Pure, so it can be tested without timers. */
export function shouldBeat(last: { at: number; kind: ActivityKind } | null, kind: ActivityKind, now: number): boolean {
  if (!last) return true;
  if (last.kind !== kind) return now - last.at >= 2_000;
  return now - last.at >= HEARTBEAT_EVERY_MS;
}

/** Which kind of activity an interaction is, from where in the window it happened. */
export function kindAt(el: Element | null): ActivityKind {
  if (!el) return "other";
  if (el.closest(".fo-editor")) return "writing";
  if (el.closest(".fo-reader")) return "reading";
  if (el.closest(".fo-claims")) return "citations";
  if (el.closest(".fo-right")) return "research";
  if (el.closest(".fo-assistant")) return "ai";
  return "other";
}

/** "1 h 12 min", "4 min", "under 1 min" — the same words the reports use. */
export function duration(ms: number): string {
  const min = Math.floor(ms / 60_000);
  if (min < 1) return "under 1 min";
  const h = Math.floor(min / 60), m = min % 60;
  if (h === 0) return `${m} min`;
  return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

export const ACTIVITY_WORD: Record<ActivityKind, string> = {
  writing: "Writing", reading: "Reading sources", research: "Research", ai: "Assistant", citations: "Claims and citations", other: "Other",
};

export const MILESTONE_WORD: Record<MilestoneKind, string> = {
  research_started: "Research started", research_complete: "Research complete", outline_established: "Outline established",
  first_draft: "First draft", evidence_review: "Evidence reviewed", major_revision: "Major revision", final_review: "Final review",
  submission_copy: "Submission copy", first_source_imported: "First source imported", first_evidence_saved: "First evidence saved",
  first_claim: "First claim", first_writing: "First writing", first_ai_session: "First assistant session", first_export: "First export",
};

export const MARKABLE: MilestoneKind[] = [
  "research_started", "research_complete", "outline_established", "first_draft",
  "evidence_review", "major_revision", "final_review", "submission_copy",
];

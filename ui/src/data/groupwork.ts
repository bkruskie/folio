// The Group dialog and replay (ADR-0069): key history, problems and fixes, instructors, key
// breaks and signed confirmations, and the paper's history to play back. The core reads every
// answer from the record (or, for problems, this computer's app database); signing happens on
// the host only (`groupAct`), never in the window.
import type { GroupProblem } from "../contracts/GroupProblem";
import type { KeyBreakView } from "../contracts/KeyBreakView";
import type { MemberKeyHistory } from "../contracts/MemberKeyHistory";
import type { PassageStory } from "../contracts/PassageStory";
import type { ReplayTimeline } from "../contracts/ReplayTimeline";
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport } from "./transport.ts";

export interface GroupworkApi {
  /** Whether this window can ask the host to sign (desktop only). */
  canSign: boolean;
  keyCard(): Promise<string>;
  keyHistory(): Promise<MemberKeyHistory[]>;
  keyBreaks(): Promise<KeyBreakView[]>;
  /** Refused attempts on this computer: the open project's (and those not tied to a project), or all. */
  problems(all?: boolean): Promise<GroupProblem[]>;
  resolveProblem(id: string): Promise<void>;
  /** Who could confirm a lost key instead of a break. */
  lostKeyOptions(member: string): Promise<{ students: string[]; instructors: string[] }>;
  addInstructor(card: string): Promise<void>;
  keyBreak(member: string, reason: string): Promise<void>;
  /** A confirmation of a replaced key signed with this computer's key, as text to give the student. */
  confirmCode(replacementId: string): Promise<string>;
  /** Record a confirmation someone signed (checked against their key in the record). */
  confirmSigned(projectId: string, code: string): Promise<void>;
  timeline(documentId: string): Promise<ReplayTimeline>;
  story(documentId: string, segmentId: string): Promise<PassageStory>;
}

const desktopOnly = () => Promise.reject({ code: "validation.payload", summary: "This needs the Folio desktop app.", retryable: false, correlation_id: "", field_errors: [] });

export function groupworkFrom(t: CoreTransport): GroupworkApi {
  const act = (action: "add_instructor" | "key_break" | "confirm_code", args: Record<string, unknown>) =>
    t.groupAct ? t.groupAct(action, args) : desktopOnly();
  return {
    canSign: !!t.groupAct,
    keyCard: async () => (await t.query("people.key_card")).card,
    keyHistory: () => t.query("group.key_history"),
    keyBreaks: () => t.query("group.key_breaks"),
    problems: (all) => t.query("group.problems", all ? { all: true } : {}),
    resolveProblem: async (id) => { await t.execute(makeCommand("group.problem.resolve", null, { problem_id: id })); },
    lostKeyOptions: (member) => t.query("group.lost_key_options", { member }),
    addInstructor: async (card) => { await act("add_instructor", { card }); },
    keyBreak: async (member, reason) => { await act("key_break", { member, reason }); },
    confirmCode: async (replacement_id) => String((await act("confirm_code", { replacement_id }))["code"] ?? ""),
    confirmSigned: async (projectId, code) => { await t.execute(makeCommand("member.key_confirm_signed", projectId, { code })); },
    timeline: (document_id) => t.query("replay.timeline", { document_id }),
    story: (document_id, segment_id) => t.query("passage.story", { document_id, segment_id }),
  };
}

let current: GroupworkApi | null = null;
/** The group client for parts of the window that are not handed it (passage history in the paper). */
export function setGroupwork(api: GroupworkApi | null) { current = api; }
export function groupworkApi(): GroupworkApi | null { return current; }

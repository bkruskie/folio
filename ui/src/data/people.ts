// People and hand-offs between group members (ADR-0059). The core keeps this computer's person
// and key, signs hand-offs and checks received ones; files are chosen in the system's dialogs and
// the window sees names and tokens only.
import type { HandoffView } from "../contracts/HandoffView";
import type { LearningReview } from "../contracts/LearningReview";
import type { LocalPerson } from "../contracts/LocalPerson";
import type { MemberView } from "../contracts/MemberView";
import type { PersonContribution } from "../contracts/PersonContribution";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import {
  subscription, type CoreTransport, type HandoffInspected, type HandoffPassedEvent, type HandoffReceived, type Queries, type Subscription,
} from "./transport.ts";

export type HoldingState = Queries["handoff.state"];

export interface PeopleApi {
  /** Whether this window can reach the system's file dialogs (desktop only). */
  canUseFiles: boolean;
  me(): Promise<LocalPerson>;
  rename(me: LocalPerson, name: string): Promise<LocalPerson>;
  members(): Promise<MemberView[]>;
  contributions(): Promise<PersonContribution[]>;
  handoffs(): Promise<HandoffView[]>;
  state(): Promise<HoldingState>;
  /** One person's learning review (`null`: everyone's). */
  review(person: string | null): Promise<LearningReview>;
  pass(projectId: string, toPerson: string | null, toName: string, note: string, password: string | null): Promise<void>;
  receive(): Promise<void>;
  unlock(token: string, password: string): Promise<void>;
  decide(token: string, separate: boolean): Promise<void>;
  cancel(): Promise<void>;
  onPassed(cb: (r: HandoffPassedEvent) => void): Subscription;
  onInspected(cb: (r: HandoffInspected) => void): Subscription;
  onReceived(cb: (r: HandoffReceived) => void): Subscription;
  /** Called when members or hand-offs may have changed. */
  watch(onChanged: () => void): Subscription;
}

const none = () => subscription(() => {});
const desktopOnly = () => Promise.reject({ code: "validation.payload", summary: "This needs the Folio desktop app.", retryable: false, correlation_id: "", field_errors: [] });

export function peopleFrom(t: CoreTransport): PeopleApi {
  return {
    canUseFiles: !!(t.handoffPassDialog && t.handoffReceiveDialog),
    me: () => t.query("people.me"),
    rename: async (me, name) => t.execute(makeCommand("person.rename", null, { display_name: name }, { record_id: me.id, expected_revision: me.revision })) as Promise<LocalPerson>,
    members: () => t.query("people.members"),
    contributions: () => t.query("people.contributions"),
    handoffs: () => t.query("handoff.list"),
    state: () => t.query("handoff.state"),
    review: (person) => t.query("learning.review.person", { person }),
    pass: (id, to, name, note, pw) => t.handoffPassDialog ? t.handoffPassDialog(id, to, name, note, pw) : desktopOnly(),
    receive: () => t.handoffReceiveDialog ? t.handoffReceiveDialog() : desktopOnly(),
    unlock: (token, pw) => t.handoffReceiveUnlock ? t.handoffReceiveUnlock(token, pw) : desktopOnly(),
    decide: (token, separate) => t.handoffDecide ? t.handoffDecide(token, separate) : desktopOnly(),
    cancel: () => t.handoffCancel ? t.handoffCancel() : Promise.resolve(),
    onPassed: (cb) => t.onHandoffPassed?.(cb) ?? none(),
    onInspected: (cb) => t.onHandoffInspected?.(cb) ?? none(),
    onReceived: (cb) => t.onHandoffReceived?.(cb) ?? none(),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { const e = d.event.event_type; if (e.startsWith("member.") || e.startsWith("handoff.") || e.startsWith("person.")) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

// The people client for parts of the window that are not handed it (timelines, the review).
let current: PeopleApi | null = null;
export function setPeople(api: PeopleApi | null) { current = api; }
export function peopleApi(): PeopleApi | null { return current; }

/** A person's name for a contributor key (a person id, `owner` or `folio`). */
export function nameOf(members: MemberView[], key: string | null | undefined): string | null {
  if (!key) return null;
  if (key === "owner") return members.find((m) => m.role === "owner")?.display_name || "The project's owner";
  if (key === "folio") return "Folio";
  const m = members.find((x) => x.person_id === key);
  return m ? (m.display_name || `Unnamed member (${m.fingerprint})`) : null;
}

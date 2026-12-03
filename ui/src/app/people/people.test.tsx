// Group work against a fake core (ADR-0059): the members panel shows names, short key
// fingerprints and the last hand-off; passing sends the member, the note and (once) a password,
// never a path; a received file shows the sender, the key to compare, who changed which passage,
// and refuses to continue when both copies changed, offering a separate copy instead.
import { describe, expect, test } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { GroupDialog } from "./GroupDialog.tsx";
import { ReceiveHandoff } from "./ReceiveHandoff.tsx";
import { groupCommands } from "./wiring.tsx";
import { peopleFrom } from "../../data/people.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { HandoffInspection } from "../../contracts/HandoffInspection";
import type { MemberView } from "../../contracts/MemberView";
import type { CoreTransport, HandoffInspected, HandoffPassedEvent, HandoffReceived } from "../../data/transport.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const ANA = "psn_01a232ba910774afa1d223b5757c9001";
const BEN = "psn_01a232ba910774afa1d223b5757c9002";
const HOF = "hof_01a232ba910774afa1d223b5757c9003";

const members: MemberView[] = [
  { person_id: ANA, display_name: "Ana Lima", public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", role: "owner", joined_at: 1_700_000_000_000, is_you: true, last_handoff: null },
  { person_id: BEN, display_name: "Ben Okafor", public_key: "bb".repeat(32), fingerprint: "9f8e-7d6c-5b4a-3928", role: "member", joined_at: 1_700_000_100_000, is_you: false,
    last_handoff: { id: HOF, from_person: ANA, from_name: "Ana Lima", to_person: BEN, to_name: "Ben Okafor", note: "Methods next", at: 1_700_000_200_000, events_before: 40, received: [{ person_id: BEN, name: "Ben Okafor", at: 1_700_000_300_000 }] } },
];

function fake() {
  const sent: CommandEnvelope[] = [];
  const calls: { name: string; args: unknown[] }[] = [];
  let passed: ((r: HandoffPassedEvent) => void) | null = null;
  let inspected: ((r: HandoffInspected) => void) | null = null;
  let received: ((r: HandoffReceived) => void) | null = null;
  const sub = () => Object.assign(() => {}, { ready: Promise.resolve() });
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); return { id: ANA, display_name: (cmd.payload as { display_name: string }).display_name, public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", created_at: 0, revision: 2 }; },
    query: (async (name: string) => {
      if (name === "people.me") return { id: ANA, display_name: "Ana Lima", public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", created_at: 0, revision: 1 };
      if (name === "people.members") return members;
      if (name === "people.contributions") return [
        { contributor: { type: "person", person_id: ANA }, name: "Ana Lima", fingerprint: "1a2b-3c4d-5e6f-7a8b", areas: [{ area: "paper", events: 12 }], passages: ["seg_1", "seg_2"], ai_sessions: 1, code_runs: 0, first_at: 1, last_at: 2, events: 14 },
        { contributor: { type: "person", person_id: BEN }, name: "Ben Okafor", fingerprint: "9f8e-7d6c-5b4a-3928", areas: [{ area: "paper", events: 5 }, { area: "evidence", events: 2 }], passages: ["seg_3"], ai_sessions: 0, code_runs: 0, first_at: 3, last_at: 4, events: 7 },
      ];
      if (name === "handoff.state") return { project_id: PID, state: "holding", other_name: null, at: null };
      throw new Error(name);
    }) as CoreTransport["query"],
    handoffPassDialog: async (...args) => { calls.push({ name: "pass", args }); },
    handoffReceiveDialog: async () => { calls.push({ name: "receive", args: [] }); },
    handoffReceiveUnlock: async (...args) => { calls.push({ name: "unlock", args }); },
    handoffDecide: async (...args) => { calls.push({ name: "decide", args }); },
    handoffCancel: async () => { calls.push({ name: "cancel", args: [] }); },
    onHandoffPassed: (cb) => { passed = cb; return sub(); },
    onHandoffInspected: (cb) => { inspected = cb; return sub(); },
    onHandoffReceived: (cb) => { received = cb; return sub(); },
  };
  return {
    api: peopleFrom(t), sent, calls,
    passed: (r: HandoffPassedEvent) => act(() => passed?.(r)),
    inspected: (r: HandoffInspected) => act(() => inspected?.(r)),
    received: (r: HandoffReceived) => act(() => received?.(r)),
  };
}

function inspection(over: Partial<HandoffInspection> = {}): HandoffInspection {
  return {
    token: "tok", file_name: "round2.folio", project_id: PID, project_name: "Group report",
    handoff: { id: HOF, from_person: BEN, from_name: "Ben Okafor", to_person: ANA, to_name: "Ana Lima", note: "I tightened your intro.", at: 1_700_000_400_000, events_before: 80, received: [] },
    sender_fingerprint: "9f8e-7d6c-5b4a-3928", first_contact: true, signature_verified: true, continuity: "continues",
    explanation: "This continues your copy exactly: the first 60 events are the ones you had, and 21 are new.",
    events_new: 21, since_event: 60, you_last_had_it: 1_700_000_200_000, held_by: [],
    by_person: [{ contributor: { type: "person", person_id: BEN }, name: "Ben Okafor", fingerprint: "9f8e-7d6c-5b4a-3928", areas: [{ area: "paper", events: 6 }], passages: ["seg_1"], ai_sessions: 0, code_runs: 0, first_at: 1, last_at: 2, events: 6 }],
    passages: [{ segment_id: "seg_1", document_id: "doc_1", document_title: "Essay", changes: [{ change: "edited", contributor: { type: "person", person_id: BEN }, name: "Ben Okafor", at: 1 }], before: "Ana opens the introduction.", now: "Ana opens the introduction, tightened." }],
    can_continue: true, ...over,
  };
}

async function noAxeProblems() {
  const r = await axe.run(document.body, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
  expect(r.violations.map((v) => v.id)).toEqual([]);
}

describe("group work", () => {
  test("members show names, fingerprints and the last hand-off; contributions are counts", async () => {
    const f = fake();
    render(<GroupDialog api={f.api} projectId={PID} isOpen onClose={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    const list = await screen.findByRole("list");
    expect(within(list).getByText("Ana Lima")).toBeTruthy();
    expect(within(list).getByText("1a2b-3c4d-5e6f-7a8b")).toBeTruthy();
    expect(within(list).getByText(/Last hand-off: Ana Lima passed it to Ben Okafor/)).toBeTruthy();
    const table = screen.getByRole("table");
    expect(within(table).getByText("Paper: 5; Evidence: 2")).toBeTruthy();
    expect(table.textContent).not.toContain("%");
    await noAxeProblems();
  });

  test("passing on sends the member, the note and a password once, then says the copy is read-only", async () => {
    const f = fake();
    const notices: string[] = [];
    render(<GroupDialog api={f.api} projectId={PID} isOpen startPassing onClose={() => {}} onNotice={(t) => notices.push(t)} onProblem={() => {}} />);
    await screen.findByRole("option", { name: /Ben Okafor/ });
    const form = screen.getByRole("form", { name: "Pass this project to a group member" });
    await userEvent.type(within(form).getByLabelText("Note for them (kept in the record)"), "Methods are yours");
    await userEvent.click(within(form).getByLabelText("Protect the file with a password"));
    await userEvent.type(within(form).getByLabelText(/Password \(at least 8/), "river-study-2026");
    await userEvent.type(within(form).getByLabelText("Type it again"), "river-study-2026");
    await userEvent.click(within(form).getByRole("button", { name: "Sign and choose where to save…" }));
    expect(f.calls).toEqual([{ name: "pass", args: [PID, BEN, "Ben Okafor", "Methods are yours", "river-study-2026"] }]);
    f.passed({ ok: true, passed: { handoff: members[1]!.last_handoff!, file_name: "round1.folio", package: { format: "folio.package/1", project_id: PID, name: "Group report", exported_at: 0, encrypted: true, entries: 3, bytes: 1, events: 41, fingerprint: "ab", record_intact: true } } });
    expect(notices[0]).toMatch(/round1\.folio, signed with your key\. Your copy is read-only/);
  });

  test("a name is saved through the core at the revision seen", async () => {
    const f = fake();
    render(<GroupDialog api={f.api} projectId={PID} isOpen onClose={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    const field = await screen.findByLabelText("Your name in group projects");
    await waitFor(() => expect((field as HTMLInputElement).value).toBe("Ana Lima"));
    await userEvent.clear(field);
    await userEvent.type(field, "Ana B. Lima");
    await userEvent.click(screen.getByRole("button", { name: "Save name" }));
    expect(f.sent[0]?.command_type).toBe("person.rename");
    expect(f.sent[0]?.payload).toEqual({ display_name: "Ana B. Lima" });
    expect(f.sent[0]?.target).toEqual({ record_id: ANA, expected_revision: 1 });
  });

  test("a received file shows the sender, the key to compare and each changed passage, then continues", async () => {
    const f = fake();
    const notices: string[] = [];
    render(<ReceiveHandoff api={f.api} onChanged={() => {}} onNotice={(t) => notices.push(t)} onProblem={() => {}} />);
    f.inspected({ ok: true, inspection: inspection() });
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/Signed by the sender's key/)).toBeTruthy();
    expect(within(dialog).getByText("9f8e-7d6c-5b4a-3928")).toBeTruthy();
    expect(within(dialog).getByText(/the first time this computer sees it/)).toBeTruthy();
    expect(within(dialog).getByText("“I tightened your intro.”")).toBeTruthy();
    expect(within(dialog).getByText(/Ben Okafor changed it/)).toBeTruthy();
    expect(within(dialog).getByText("Ana opens the introduction.")).toBeTruthy();
    await noAxeProblems();
    await userEvent.click(within(dialog).getByRole("button", { name: "Continue from it" }));
    expect(f.calls).toEqual([{ name: "decide", args: ["tok", false] }]);
    f.received({ ok: true, separate: false, result: { project: { project: { id: PID } as never } } });
    expect(notices[0]).toMatch(/You hold the project now/);
  });

  test("copies changed on both sides cannot be continued; a separate copy is offered", async () => {
    const f = fake();
    render(<ReceiveHandoff api={f.api} onChanged={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    f.inspected({ ok: true, inspection: inspection({ continuity: "concurrent", can_continue: false, explanation: "Your copy and this file were both changed after they parted." }) });
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Both copies changed")).toBeTruthy();
    expect(within(dialog).getByRole("alert").textContent).toMatch(/both changed/);
    expect(within(dialog).queryByRole("button", { name: "Continue from it" })).toBeNull();
    await userEvent.click(within(dialog).getByRole("button", { name: "Open as a separate copy" }));
    expect(f.calls).toEqual([{ name: "decide", args: ["tok", true] }]);
  });

  test("a sealed file asks for its password by token", async () => {
    const f = fake();
    render(<ReceiveHandoff api={f.api} onChanged={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    f.inspected({ ok: false, summary: "sealed", password: "needed", token: "t1", file_name: "r.folio" });
    const dialog = await screen.findByRole("dialog");
    await userEvent.type(within(dialog).getByLabelText("Password"), "river-study-2026");
    await userEvent.click(within(dialog).getByRole("button", { name: "Open" }));
    expect(f.calls).toEqual([{ name: "unlock", args: ["t1", "river-study-2026"] }]);
  });

  test("palette entries say why they are unavailable", () => {
    const none = groupCommands({ people: null, needProject: "Open a project first.", openGroup: () => {}, onProblem: () => {} });
    expect(none.map((c) => c.unavailable)).toEqual(["Open a project first.", "Open a project first.", "Not available here."]);
    const f = fake();
    const some = groupCommands({ people: f.api, needProject: undefined, openGroup: () => {}, onProblem: () => {} });
    expect(some.every((c) => !c.unavailable)).toBe(true);
  });
});

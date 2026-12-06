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
import { MergeView } from "./MergeView.tsx";
import { groupCommands } from "./wiring.tsx";
import { peopleFrom } from "../../data/people.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { HandoffInspection } from "../../contracts/HandoffInspection";
import type { MemberView } from "../../contracts/MemberView";
import type { MergePlan } from "../../contracts/MergePlan";
import type { CoreTransport, HandoffInspected, HandoffPassedEvent, HandoffReceived } from "../../data/transport.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const ANA = "psn_01a232ba910774afa1d223b5757c9001";
const BEN = "psn_01a232ba910774afa1d223b5757c9002";
const HOF = "hof_01a232ba910774afa1d223b5757c9003";

const members: MemberView[] = [
  { person_id: ANA, display_name: "Ana Lima", public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", role: "owner", joined_at: 1_700_000_000_000, is_you: true, last_handoff: null, key_changes: [], departed: null },
  { person_id: BEN, display_name: "Ben Okafor", public_key: "bb".repeat(32), fingerprint: "9f8e-7d6c-5b4a-3928", role: "member", joined_at: 1_700_000_100_000, is_you: false,
    last_handoff: { id: HOF, from_person: ANA, from_name: "Ana Lima", to_person: BEN, to_name: "Ben Okafor", note: "Methods next", at: 1_700_000_200_000, events_before: 40, received: [{ person_id: BEN, name: "Ben Okafor", at: 1_700_000_300_000 }] }, key_changes: [], departed: null },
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
    personNewKey: async () => { calls.push({ name: "newKey", args: [] }); return { id: ANA, display_name: "Ana Lima", public_key: "cc".repeat(32), fingerprint: "7777-8888-9999-aaaa", created_at: 0, revision: 3 }; },
    memberReplaceKey: async (...args) => { calls.push({ name: "replaceKey", args }); return { replacement_id: "kch_1", confirmed: false }; },
    handoffMergePlan: async (...args) => { calls.push({ name: "mergePlan", args }); return plan; },
    handoffMerge: async (...args) => { calls.push({ name: "merge", args }); return { project_id: PID, merge: { merge_id: "mrg_1", papers: 1, decisions: 2 } }; },
  };
  return {
    api: peopleFrom(t), sent, calls,
    passed: (r: HandoffPassedEvent) => act(() => passed?.(r)),
    inspected: (r: HandoffInspected) => act(() => inspected?.(r)),
    received: (r: HandoffReceived) => act(() => received?.(r)),
  };
}

const plan: MergePlan = {
  token: "tok", project_name: "Group report", from_name: "Ben Okafor", base_events: 60, ours_new: 12, theirs_new: 9,
  documents: [{ document_id: "doc_1", title: "Essay", new_from_theirs: false, passages: [
    { key: "p:doc_1:seg_x", segment_id: "seg_x", outcome: "theirs", base: "X.", ours: "X.", theirs: "X at dawn.", ours_by: [], theirs_by: ["Ben Okafor"], editable: false },
    { key: "p:doc_1:seg_z", segment_id: "seg_z", outcome: "conflict", base: "Z pending.", ours: "Z: phosphate rose (Cam).", theirs: "Z: nitrate fell (Ben).", ours_by: ["Cam Reyes"], theirs_by: ["Ben Okafor"], editable: true },
  ] }],
  items: [{ kind: "Learning record", kind_key: "learning_entries", added: 2, taken: 0, kept: 0, authors: ["Ben Okafor"] }],
  item_conflicts: [{ key: "i:paper_comments:cmt_1", kind: "Comments", kind_key: "paper_comments", label: "“Check this number”", ours: "status: resolved", theirs: "status: open", removed_in: null }],
  decisions_needed: 2, explanation: "Both records are kept whole.",
  carried: [
    { kind: "key_break", id: "kbr_1", name: "Ana Lima", fingerprint: "1234-5678-9abc-def0", at: 1_700_000_300_000, reason: "Laptop stolen", comments: 0, already_here: false },
    { kind: "feedback", id: "fbk_1", name: "Dr Rosa Reyes", fingerprint: "aaaa-bbbb-cccc-dddd", at: 1_700_000_350_000, reason: "", comments: 3, already_here: true },
  ],
  kept: [],
};

// Files, AI sessions, concepts and highlights changed in both copies (ADR-0079).
const kindsPlan: MergePlan = {
  ...plan, documents: [], decisions_needed: 2, carried: [],
  items: [
    { kind: "Files", kind_key: "files", added: 1, taken: 0, kept: 0, authors: ["Ben Okafor"] },
    { kind: "AI sessions", kind_key: "ai_sessions", added: 2, taken: 0, kept: 0, authors: ["Ben Okafor"] },
    { kind: "Highlights", kind_key: "highlights", added: 0, taken: 0, kept: 1, authors: [] },
  ],
  item_conflicts: [
    { key: "i:concepts:cpt_1", kind: "Concepts", kind_key: "concepts", label: "“eutrophication”", ours: "definition: Too many nutrients.", theirs: "definition: Algae bloom from runoff.", removed_in: null },
    { key: "i:learning_links:lnk_2", kind: "Connections", kind_key: "learning_links", label: "cpt_1 → cpt_2", ours: "Removed in your copy (removed reason: No longer think so.)", theirs: "relation: causes", removed_in: "ours" },
  ],
  kept: [{ kind: "Highlights", kind_key: "highlights", label: "“Alpha”", why: "Removed in your copy and changed in Ben Okafor's. A removal is final, so it stays removed." }],
};

function inspection(over: Partial<HandoffInspection> = {}): HandoffInspection {
  return {
    token: "tok", file_name: "round2.folio", project_id: PID, project_name: "Group report",
    handoff: { id: HOF, from_person: BEN, from_name: "Ben Okafor", to_person: ANA, to_name: "Ana Lima", note: "I tightened your intro.", at: 1_700_000_400_000, events_before: 80, received: [] },
    sender_fingerprint: "9f8e-7d6c-5b4a-3928", first_contact: true, signature_verified: true, continuity: "continues",
    explanation: "This continues your copy exactly: the first 60 events are the ones you had, and 21 are new.",
    events_new: 21, since_event: 60, you_last_had_it: 1_700_000_200_000, held_by: [],
    by_person: [{ contributor: { type: "person", person_id: BEN }, name: "Ben Okafor", fingerprint: "9f8e-7d6c-5b4a-3928", areas: [{ area: "paper", events: 6 }], passages: ["seg_1"], ai_sessions: 0, code_runs: 0, first_at: 1, last_at: 2, events: 6 }],
    passages: [{ segment_id: "seg_1", document_id: "doc_1", document_title: "Essay", changes: [{ change: "edited", contributor: { type: "person", person_id: BEN }, name: "Ben Okafor", at: 1 }], before: "Ana opens the introduction.", now: "Ana opens the introduction, tightened." }],
    can_continue: true, key_changes: [], can_merge: false, merge_refusal: null, ...over,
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
    const named = { name: "Pass this project to a group member" };
    await waitFor(() => within(screen.getByRole("form", named)).getByRole("option", { name: /Ben Okafor/ }));
    const form = screen.getByRole("form", named);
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
    // The file it came in, named (it read "Passed on as , signed with your key…": the sender's words).
    expect(within(dialog).getByText(/^Passed on .* as round2\.folio\.$/)).toBeTruthy();
    expect(within(dialog).queryByText(/signed with your key/)).toBeNull();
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
    expect(none.map((c) => c.unavailable)).toEqual(["Open a project first.", "Open a project first.", "Not available here.",
      "Open a project first.", "Open a project first.", "Open a project first.", "Not available here."]);
    expect(none.map((c) => c.label)).toContain("Combine a copy that changed at the same time as yours…");
    const f = fake();
    const some = groupCommands({ people: f.api, needProject: undefined, openGroup: () => {}, onProblem: () => {} });
    expect(some.every((c) => !c.unavailable)).toBe(true);
  });

  test("a new key is asked for, made by the core, and announced", async () => {
    const f = fake();
    const notices: string[] = [];
    render(<GroupDialog api={f.api} projectId={PID} isOpen startOnKey onClose={() => {}} onNotice={(t) => notices.push(t)} onProblem={() => {}} />);
    const ask = await screen.findByRole("group", { name: /Make a new key\?/ });
    await userEvent.click(within(ask).getByRole("button", { name: "Make the new key" }));
    await waitFor(() => expect(notices[0]).toMatch(/Your new key is 7777-8888-9999-aaaa/));
    expect(f.calls).toEqual([{ name: "newKey", args: [] }]);
  });

  test("a lost key: choose who you were; a replaced key is confirmed by someone else in person", async () => {
    const f = fake();
    members[1] = { ...members[1]!, key_changes: [{ id: "kch_1", kind: "replaced", person_id: BEN, name: "Ben Okafor", new_person_id: "psn_01a232ba910774afa1d223b5757c9004",
      old_fingerprint: "9f8e-7d6c-5b4a-3928", new_fingerprint: "1111-2222-3333-4444", at: 1_700_000_500_000, signed_by_old_key: false, confirmed_by: null, confirmed_at: null }] };
    try {
      render(<GroupDialog api={f.api} projectId={PID} isOpen onClose={() => {}} onNotice={() => {}} onProblem={() => {}} />);
      const confirm = await screen.findByRole("button", { name: "Confirm: I compared 1111-2222-3333-4444 with Ben Okafor in person" });
      expect(screen.getByText(/Not confirmed yet/)).toBeTruthy();
      await noAxeProblems();
      await userEvent.click(confirm);
      expect(f.sent.at(-1)?.command_type).toBe("member.key_confirm");
      expect(f.sent.at(-1)?.payload).toEqual({ replacement_id: "kch_1" });
    } finally {
      members[1] = { ...members[1]!, key_changes: [] };
    }
  });

  test("the owner records that a member left, with a note", async () => {
    const f = fake();
    render(<GroupDialog api={f.api} projectId={PID} isOpen onClose={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    await userEvent.click(await screen.findByRole("button", { name: /Record that Ben Okafor left/ }));
    const form = screen.getByRole("form", { name: "Record that Ben Okafor left the project" });
    await userEvent.click(within(form).getByLabelText("Ben Okafor was removed from the group"));
    await userEvent.type(within(form).getByLabelText("Note (kept in the record)"), "Stopped coming to meetings.");
    await noAxeProblems();
    await userEvent.click(within(form).getByRole("button", { name: "Record it" }));
    expect(f.sent.at(-1)?.command_type).toBe("member.depart");
    expect(f.sent.at(-1)?.payload).toEqual({ person_id: BEN, how: "removed", note: "Stopped coming to meetings." });
  });

  test("two changed copies: nothing is combined until each passage and item changed in both has a choice", async () => {
    const f = fake();
    const notices: string[] = [];
    render(<ReceiveHandoff api={f.api} onChanged={() => {}} onNotice={(t) => notices.push(t)} onProblem={() => {}} />);
    f.inspected({ ok: true, inspection: inspection({ continuity: "concurrent", can_continue: false, can_merge: true,
      explanation: "Your copy and this file were both changed after they parted. You can combine them." }) });
    const dialog = await screen.findByRole("dialog");
    await userEvent.click(within(dialog).getByRole("button", { name: "Combine the copies…" }));
    const merge = await screen.findByRole("dialog", { name: "Combine Ben Okafor's copy with yours" });
    expect(within(merge).getByRole("status").textContent).toMatch(/0 of 2 decisions made/);
    // Key breaks and instructor feedback are carried as they are, and shown (ADR-0073).
    const carried = within(merge).getByRole("region", { name: /Kept as they are/ });
    expect(within(carried).getByText(/Key break: in Ben Okafor's copy, Ana Lima continued under a new key \(1234-5678-9abc-def0\)/)).toBeTruthy();
    expect(within(carried).getByText(/Laptop stolen/)).toBeTruthy();
    expect(within(carried).getByText(/Instructor feedback from Dr Rosa Reyes .* 3 comments in the margin/)).toBeTruthy();
    expect(within(carried).getByText(/You opened the same file too/)).toBeTruthy();
    const go = within(merge).getByRole("button", { name: "Combine the copies" });
    expect(go.getAttribute("aria-disabled") === "true" || (go as HTMLButtonElement).disabled).toBe(true);
    const passage = within(merge).getByRole("group", { name: "Passage 1: changed in both copies" });
    expect(within(passage).getByText("Z: nitrate fell (Ben).")).toBeTruthy();
    expect(within(passage).getByText(/Cam Reyes/)).toBeTruthy();
    await userEvent.click(within(passage).getByLabelText("Write your own words"));
    const words = within(passage).getByLabelText(/Your words for passage 1/);
    await userEvent.clear(words);
    await userEvent.type(words, "Z: nitrate fell and phosphate rose.");
    const item = within(merge).getByRole("group", { name: /Comments: “Check this number”/ });
    await userEvent.click(within(item).getByLabelText(/Take Ben Okafor's: status: open/));
    expect(within(merge).getByRole("status").textContent).toMatch(/2 of 2 decisions made/);
    await noAxeProblems();
    await userEvent.click(within(merge).getByRole("button", { name: "Combine the copies" }));
    await waitFor(() => expect(f.calls.find((c) => c.name === "merge")).toBeTruthy());
    expect(f.calls.find((c) => c.name === "merge")?.args).toEqual(["tok", [
      { key: "p:doc_1:seg_z", choice: "edited", text: "Z: nitrate fell and phosphate rose." },
      { key: "i:paper_comments:cmt_1", choice: "theirs", text: null },
    ]]);
    await waitFor(() => expect(notices[0]).toMatch(/Combined Ben Okafor's copy with yours/));
  });

  test("other kinds: counts per kind with who made them, both versions to choose, and what stays as it is", async () => {
    const f = fake();
    render(<MergeView plan={kindsPlan} isOpen busy={false} onCombine={(d) => f.calls.push({ name: "merge", args: [d] })} onCancel={() => {}} />);
    const merge = await screen.findByRole("dialog", { name: "Combine Ben Okafor's copy with yours" });
    const table = within(merge).getByRole("table");
    expect(within(table).getByRole("columnheader", { name: "Kept as they are" })).toBeTruthy();
    const files = within(table).getByRole("row", { name: /Files/ });
    expect(files.textContent).toContain("Ben Okafor");
    expect(within(table).getByRole("row", { name: /AI sessions/ }).textContent).toContain("2");
    const concept = within(merge).getByRole("group", { name: /Concepts: “eutrophication”/ });
    expect(within(concept).getByLabelText(/Keep yours: definition: Too many nutrients\./)).toBeTruthy();
    // Removed here, changed there: keeping it removed or taking their version.
    const link = within(merge).getByRole("group", { name: /Connections: cpt_1 → cpt_2/ });
    await userEvent.click(within(link).getByLabelText("Keep it removed, as in your copy"));
    await userEvent.click(within(concept).getByLabelText(/Take Ben Okafor's: definition: Algae/));
    const kept = within(merge).getByRole("region", { name: /Stays as it is in your copy/ });
    expect(within(kept).getByText(/A removal is final/)).toBeTruthy();
    await noAxeProblems();
    await userEvent.click(within(merge).getByRole("button", { name: "Combine the copies" }));
    expect(f.calls.find((c) => c.name === "merge")?.args).toEqual([[
      { key: "i:concepts:cpt_1", choice: "theirs", text: null },
      { key: "i:learning_links:lnk_2", choice: "ours", text: null },
    ]]);
  });

  test("key changes in a received file are shown, an unconfirmed replacement as a warning", async () => {
    const f = fake();
    render(<ReceiveHandoff api={f.api} onChanged={() => {}} onNotice={() => {}} onProblem={() => {}} />);
    f.inspected({ ok: true, inspection: inspection({ key_changes: [
      { id: "kch_r", kind: "rotated", person_id: BEN, name: "Ben Okafor", new_person_id: null, old_fingerprint: "9f8e-7d6c-5b4a-3928", new_fingerprint: "5555-6666-7777-8888", at: 1, signed_by_old_key: true, confirmed_by: null, confirmed_at: null },
    ] }) });
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/made a new key .* signed with the old one: 9f8e-7d6c-5b4a-3928 → 5555-6666-7777-8888/)).toBeTruthy();
  });
});

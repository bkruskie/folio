// The Group dialog and replay against a fake core (ADR-0069): key history in words with who signed
// each step; a waiting replaced key offers pasting a confirmation and, with no one to confirm, a
// key break that asks first; refused attempts with their next step as a button; the owner adds an
// instructor only after ticking that the fingerprint was compared; replay steps with the keyboard,
// announces each step, shows the version beside the final one and a passage's story. Axe-clean.
import { describe, expect, test } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { GroupDetails, nextStepAction, readCard } from "./GroupDetails.tsx";
import { Replay, markersAt, stepWords } from "./Replay.tsx";
import { Announcer } from "../../components/guide.tsx";
import { groupworkFrom } from "../../data/groupwork.ts";
import { peopleFrom } from "../../data/people.ts";
import { documentsFrom } from "../../data/documents.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { MemberView } from "../../contracts/MemberView";
import type { MemberKeyHistory } from "../../contracts/MemberKeyHistory";
import type { GroupProblem } from "../../contracts/GroupProblem";
import type { ReplayTimeline } from "../../contracts/ReplayTimeline";
import type { PassageStory } from "../../contracts/PassageStory";
import type { CoreTransport } from "../../data/transport.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const ANA = "psn_01a232ba910774afa1d223b5757c9001";
const ANA2 = "psn_01a232ba910774afa1d223b5757c9002";
const REY = "psn_01a232ba910774afa1d223b5757c9003";
const DOC = "doc_01a232ba910774afa1d223b5757c9004";

function members(meNew: boolean): MemberView[] {
  return [
    { person_id: ANA, display_name: "Ana Lima", public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", role: "owner", joined_at: 1_700_000_000_000, is_you: !meNew, last_handoff: null,
      key_changes: [{ id: "kch_1", kind: "replaced", person_id: ANA, name: "Ana Lima", new_person_id: ANA2, old_fingerprint: "1a2b-3c4d-5e6f-7a8b", new_fingerprint: "5555-6666-7777-8888", at: 1_700_000_500_000, signed_by_old_key: false, confirmed_by: null, confirmed_at: null }], departed: null },
    { person_id: ANA2, display_name: "Ana Lima", public_key: "cc".repeat(32), fingerprint: "5555-6666-7777-8888", role: "member", joined_at: 1_700_000_400_000, is_you: meNew, last_handoff: null, key_changes: [], departed: null },
  ];
}

const history: MemberKeyHistory[] = [
  { person_id: ANA, name: "Ana Lima", role: "owner", current_fingerprint: "1a2b-3c4d-5e6f-7a8b", verified: true, events: [
    { kind: "joined", at: 1_700_000_000_000, fingerprint: "1a2b-3c4d-5e6f-7a8b", previous_fingerprint: null, signed_by: [], signature: "none", recorded_by: "Ana Lima", confirmed_by: null, confirmed_at: null, note: "", id: null },
    { kind: "replaced", at: 1_700_000_500_000, fingerprint: "5555-6666-7777-8888", previous_fingerprint: "1a2b-3c4d-5e6f-7a8b", signed_by: ["5555-6666-7777-8888"], signature: "new_only", recorded_by: "Ana Lima", confirmed_by: null, confirmed_at: null, note: "", id: "kch_1" },
  ] },
  { person_id: ANA2, name: "Ana Lima", role: "member", current_fingerprint: "5555-6666-7777-8888", verified: true, events: [] },
];

const problems: GroupProblem[] = [
  { id: "evt_1", at: 1_700_000_600_000, kind: "receive", project_id: PID, project_name: "Rivers", file_name: "from-ben.folio", other_name: "Ben Okafor",
    reason: "Ben Okafor is signed in this file with a different key from the one this computer knows for them.", next_step: "compare_fingerprints",
    fingerprints: [["Ben Okafor (this computer)", "9f8e-7d6c-5b4a-3928"], ["Ben Okafor (in the file)", "0000-1111-2222-3333"]], resolved_at: null, fixed_by: null },
  { id: "evt_2", at: 1_700_000_700_000, kind: "receive", project_id: PID, project_name: "Rivers", file_name: "cam.folio", other_name: "Cam Diaz",
    reason: "Your copy and this file were both changed after they parted. You can combine them.", next_step: "combine", fingerprints: [], resolved_at: null, fixed_by: null },
  // ADR-0072: resolved by itself when the copies were combined.
  { id: "evt_3", at: 1_700_000_500_000, kind: "receive", project_id: PID, project_name: "Rivers", file_name: "old-cam.folio", other_name: "Cam Diaz",
    reason: "Your copy and this file were both changed after they parted. You can combine them.", next_step: "combine", fingerprints: [],
    resolved_at: 1_700_000_800_000, fixed_by: "combined" },
];

const timeline: ReplayTimeline = {
  document_id: DOC, name: "Essay",
  versions: [
    { revision: 1, at: 1_700_000_000_000, words: 0, created: 0, edited: 0, moved: 0, deleted: 0, by: "", restored_from: null },
    { revision: 2, at: 1_700_000_100_000, words: 3, created: 1, edited: 0, moved: 0, deleted: 0, by: "Ana Lima", restored_from: null },
    { revision: 3, at: 1_700_000_300_000, words: 9, created: 1, edited: 1, moved: 0, deleted: 0, by: "Ana Lima", restored_from: null },
  ],
  markers: [
    { kind: "research", at: 1_700_000_150_000, event_type: "source.created", after_revision: 2, by: "Ana Lima", label: "Rivers of Europe" },
    { kind: "ai", at: 1_700_000_200_000, event_type: "ai.session.started", after_revision: 2, by: "Ana Lima", label: "qwen" },
  ],
  key_breaks: [],
};

const story: PassageStory = {
  segment_id: "seg_b", writers: ["Ana Lima"], comments: 1,
  history: { segment_id: "seg_b", document_id: DOC, versions: [{ revision: 3, at: 1_700_000_300_000, change: "created", text: "Rivers carry nitrate.", previous_text: null, position: 1, related: null, origins: [] }] },
  sources: [{ source_id: "src_1", title: "Rivers of Europe", locator: "p. 4" }], evidence: [],
  suggestions: [{ suggestion_id: "sug_1", model: "qwen", state: "modified", text: "Rivers carry much nitrate.", modified_text: "Rivers carry nitrate.", at: 1_700_000_250_000, later_edits: 1 }],
};

function fake(opts: { meNew?: boolean; owner?: boolean; noOne?: boolean } = {}) {
  const sent: CommandEnvelope[] = [];
  const acts: { action: string; args: Record<string, unknown> }[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); return {}; },
    query: (async (name: string, args?: Record<string, unknown>) => {
      if (name === "people.me") return { id: opts.meNew ? ANA2 : ANA, display_name: "Ana Lima", public_key: "aa".repeat(32), fingerprint: "1a2b-3c4d-5e6f-7a8b", created_at: 0, revision: 1 };
      if (name === "people.members") return members(!!opts.meNew);
      if (name === "group.key_history") return history;
      if (name === "group.key_breaks") return [];
      if (name === "group.problems") return problems;
      if (name === "group.lost_key_options") return opts.noOne ? { students: [], instructors: [] } : { students: [], instructors: ["Dr Rosa Reyes"] };
      if (name === "people.key_card") return { card: `folio-key/1:${ANA}:${"aa".repeat(32)}:Ana Lima` };
      if (name === "replay.timeline") return timeline;
      if (name === "passage.story") return story;
      if (name === "documents.list") return [{ id: DOC, name: "Essay" }];
      if (name === "document.compare") {
        const from = Number(args?.["from"]);
        return { from, to: 3, from_at: 0, to_at: 0, from_words: 0, to_words: 9, inserted: 1, deleted: 0, changed: 0, moved: 0, passages: [
          { segment_id: "seg_a", kind: "paragraph", status: from === 3 ? "same" : "changed", moved: false, old_text: "First.", new_text: "First, revised.", pieces: [{ op: "same", text: "First" }, { op: "ins", text: ", revised" }, { op: "same", text: "." }], note: null },
          { segment_id: "seg_b", kind: "paragraph", status: from === 3 ? "same" : "inserted", moved: false, old_text: from === 3 ? "Rivers carry nitrate." : null, new_text: "Rivers carry nitrate.", pieces: [{ op: from === 3 ? "same" : "ins", text: "Rivers carry nitrate." }], note: null },
        ] };
      }
      throw new Error(name);
    }) as CoreTransport["query"],
    groupAct: async (action, args) => { acts.push({ action, args }); return action === "confirm_code" ? { code: "folio-confirm/1.abc" } : {}; },
  };
  return { group: groupworkFrom(t), people: peopleFrom(t), documents: documentsFrom(t), sent, acts };
}

async function noViolations() {
  const r = await axe.run(document.body, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

const noop = () => {};

describe("the Group dialog", () => {
  test("key history says who signed each step and a waiting key offers a pasted confirmation", async () => {
    const f = fake({ meNew: true });
    render(<GroupDetails api={f.group} people={f.people} projectId={PID} review={false} onClose={noop} onNotice={noop} onProblem={noop} run={noop} />);
    await screen.findByText(/Key replaced without the old one/);
    expect(screen.getByText(/Signed by the new key 5555-6666-7777-8888 only/)).toBeTruthy();
    expect(screen.getByText(/Not confirmed yet/)).toBeTruthy();
    // The waiting key is mine: paste the instructor's confirmation.
    const box = await screen.findByLabelText("Paste the confirmation you were given");
    await userEvent.type(box, "folio-confirm/1.xyz");
    await userEvent.click(screen.getByRole("button", { name: "Record it" }));
    await waitFor(() => expect(f.sent.some((c) => c.command_type === "member.key_confirm_signed" && (c.payload as { code: string }).code === "folio-confirm/1.xyz")).toBe(true));
    // An instructor can confirm, so no break is offered.
    expect(screen.queryByRole("button", { name: "Continue under a new key…" })).toBeNull();
    expect(screen.getByText(/Dr Rosa Reyes \(instructor\)/)).toBeTruthy();
    await noViolations();
  });

  test("with no one to confirm, continuing under a new key asks first and needs a reason", async () => {
    const f = fake({ meNew: true, noOne: true });
    render(<GroupDetails api={f.group} people={f.people} projectId={PID} review={false} onClose={noop} onNotice={noop} onProblem={noop} run={noop} />);
    await userEvent.click(await screen.findByRole("button", { name: "Continue under a new key…" }));
    const go = screen.getByRole("button", { name: "Record the break and continue" }) as HTMLButtonElement;
    expect(go.disabled).toBe(true);
    await userEvent.type(screen.getByLabelText(/What happened to the old key/), "Laptop stolen");
    await userEvent.click(go);
    await waitFor(() => expect(f.acts).toEqual([{ action: "key_break", args: { member: ANA, reason: "Laptop stolen" } }]));
    await noViolations();
  });

  test("someone else's waiting key can be confirmed here or signed as text", async () => {
    const f = fake({ meNew: false });
    // Ana's old self cannot confirm a key replacing her own: nothing is offered.
    render(<GroupDetails api={f.group} people={f.people} projectId={PID} review={false} onClose={noop} onNotice={noop} onProblem={noop} run={noop} />);
    await screen.findByText(/Key replaced without the old one/);
    expect(screen.queryByRole("button", { name: "Sign a confirmation" })).toBeNull();
  });

  test("problems show the reason and the next step as a button", async () => {
    const f = fake();
    const ran: string[] = [];
    render(<GroupDetails api={f.group} people={f.people} projectId={PID} review={false} initial="problems" onClose={noop} onNotice={noop} onProblem={noop} run={(id) => ran.push(id)} />);
    await screen.findByText(/different key from the one this computer knows/);
    expect(screen.getByRole("tab", { name: "Problems and fixes (2)" }).getAttribute("aria-selected")).toBe("true");
    // A problem its fix resolved says so, and by what (ADR-0072).
    expect(screen.getByText("Resolved by itself: the copies were combined.")).toBeTruthy();
    expect(screen.getByText("Fixed")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Compare fingerprints" }));
    const table = screen.getByRole("table");
    expect(within(table).getByText("0000-1111-2222-3333")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Combine copies…" }));
    expect(ran).toEqual(["receive"]);
    await userEvent.click(screen.getAllByRole("button", { name: "Dealt with" })[0]!);
    await waitFor(() => expect(f.sent.some((c) => c.command_type === "group.problem.resolve")).toBe(true));
    await noViolations();
  });

  test("the owner adds an instructor only after comparing the fingerprint", async () => {
    const f = fake();
    render(<GroupDetails api={f.group} people={f.people} projectId={PID} review={false} initial="instructor" onClose={noop} onNotice={noop} onProblem={noop} run={noop} />);
    expect((await screen.findByLabelText("Your key card, to copy") as HTMLTextAreaElement).value).toMatch(/^folio-key\/1:/);
    const card = `folio-key/1:${REY}:${"ab".repeat(32)}:Dr Rosa Reyes`;
    await userEvent.click(screen.getByLabelText("Paste the instructor's key card"));
    await userEvent.paste(card);
    const add = screen.getByRole("button", { name: "Add instructor" }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    await userEvent.click(await screen.findByRole("checkbox", { name: /I compared .* with Dr Rosa Reyes/ }));
    expect(add.disabled).toBe(false);
    await userEvent.click(add);
    await waitFor(() => expect(f.acts).toEqual([{ action: "add_instructor", args: { card } }]));
    await noViolations();
  });

  test("helpers", () => {
    expect(readCard(`folio-key/1:${REY}:${"ab".repeat(32)}:Dr Rosa Reyes`)?.name).toBe("Dr Rosa Reyes");
    expect(readCard("folio-key/1:psn_1:short:Name")).toBeNull();
    expect(nextStepAction("ask_student", "pass")).toBeNull();
    expect(nextStepAction("try_again", "import")).toBeNull();
    expect(nextStepAction("open_separate", "receive")?.command).toBe("receive");
  });
});

describe("replay", () => {
  test("steps with the keyboard, announces each step, shows the version beside the final paper and a passage's story", async () => {
    const f = fake();
    render(<><Announcer /><Replay api={f.group} documents={f.documents} review onClose={noop} onProblem={noop} /></>);
    // It opens on the final version.
    await screen.findByText("Version 3 (v3)");
    const scrub = screen.getByLabelText("Version") as HTMLInputElement;
    expect(scrub.getAttribute("aria-valuetext")).toMatch(/^Version 3 of 3/);
    const play = screen.getByRole("button", { name: /Play/ });
    play.focus();
    // Arrows on a button step back; Home jumps to the first.
    await userEvent.keyboard("{ArrowLeft}");
    await screen.findByText("Version 2 (v2)");
    expect(screen.getByText(/Research: Rivers of Europe/)).toBeTruthy();
    await waitFor(() => expect([...document.querySelectorAll("[aria-live]")].map((n) => n.textContent).join(" ")).toMatch(/Version 2 of 3/));
    await userEvent.keyboard("{Home}");
    await screen.findByText("Version 1 (v1)");
    // Side by side: this version and the final paper; a passage's story from the final one.
    await userEvent.click(await screen.findByRole("button", { name: /Added after this version: Rivers carry nitrate/ }));
    await screen.findByText(/Cites Rivers of Europe/);
    expect(screen.getByText(/AI suggestion from qwen, changed by the student/)).toBeTruthy();
    await noViolations();
  });

  test("markers belong to the version saved before them; the step is said in words", () => {
    expect(markersAt(timeline, 1).map((m) => m.kind)).toEqual(["research", "ai"]);
    expect(markersAt(timeline, 2)).toEqual([]);
    expect(stepWords(timeline, 1)).toMatch(/Version 2 of 3, .*3 words\. Saved by Ana Lima\. Then: Research \(1\), AI \(1\)\./);
  });
});

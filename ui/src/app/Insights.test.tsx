// Project Insights against a fake core: it shows only what the record says, discloses pauses,
// never counts idle gaps, and the recording control shows a visible paused state.
import { describe, expect, test } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { Insights, RecordingControl, eventWords } from "./Insights.tsx";
import { provenanceFrom, shouldBeat, kindAt, duration } from "../data/provenance.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { WorkSummary } from "../contracts/WorkSummary";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const MIN = 60_000;
const T0 = Date.UTC(2026, 11, 1, 9, 0);

function fakeCore(paused = false) {
  const sent: CommandEnvelope[] = [];
  let isPaused = paused;
  const work = (): WorkSummary => ({
    idle_threshold_ms: 2 * MIN, recording_paused: isPaused,
    sessions: [
      { id: "wss_1", started_at: T0, last_at: T0 + 25 * MIN, ended_at: T0 + 25 * MIN, active_ms: 25 * MIN, elapsed_ms: 25 * MIN, by_kind: [] },
      { id: "wss_2", started_at: T0 + 65 * MIN, last_at: T0 + 75 * MIN, ended_at: null, active_ms: 10 * MIN, elapsed_ms: 10 * MIN, by_kind: [] },
    ],
    active_ms: 35 * MIN, by_kind: [{ kind: "reading", active_ms: 20 * MIN }, { kind: "writing", active_ms: 15 * MIN }],
    first_activity_at: T0, last_activity_at: T0 + 75 * MIN,
    pauses: [{ started_at: T0 + 30 * MIN, ended_at: T0 + 40 * MIN, reason: "Lunch" }], paused_ms: 10 * MIN,
  });
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      if (cmd.command_type === "recording.resume") isPaused = false;
      if (cmd.command_type === "recording.pause") isPaused = true;
      return {};
    },
    query: (async (name: string) => {
      switch (name) {
        case "provenance.work": return work();
        case "provenance.timeline": return {
          truncated: false,
          entries: [
            { strand: "work", entry: { seq: 1, at: T0, actor: { type: "user" }, command_type: "activity.heartbeat", event_type: "work.session_started", record_id: "wss_1", revision: null, payload: { kind: "reading" } } },
            { strand: "work", entry: { seq: 2, at: T0 + 30 * MIN, actor: { type: "user" }, command_type: "recording.pause", event_type: "recording.paused", record_id: null, revision: null, payload: { reason: "Lunch" } } },
            { strand: "research", entry: { seq: 3, at: T0 + 66 * MIN, actor: { type: "user" }, command_type: "evidence.capture", event_type: "evidence.captured", record_id: "evd_1", revision: null, payload: {} } },
          ],
        };
        case "provenance.milestones": return [{ kind: "first_source_imported", basis: "observed", at: T0, note: null }];
        case "provenance.sources": return [{ asset_id: "ast_1", name: "lindqvist.pdf", opened: 3, pages_viewed: 7, highlights: 2, evidence: 1, claims: 1, set_aside: null }];
        case "learning.view": return { entries: [], concepts: [], questions: [], suggestions: [{ id: "rfl_1", note: "You now stress designers.", session_id: "x", decided: null, student_note: null, created_at: T0 }] };
        case "provenance.ai_statement": return { title: "Statement of AI use — Paper", markdown: "", html: "<p>No AI sessions recorded.</p>", fingerprint: "a".repeat(64), record_intact: true };
        case "provenance.trace": return { root: "evd_1", nodes: [{ kind: "evidence", id: "evd_1", label: "quote: The engineer" }, { kind: "file", id: "ast_1", label: "lindqvist.pdf" }], edges: [{ from: "evd_1", to: "ast_1", relation: "from_file", basis: "observed" }], events: [], not_available: ["The editor's history is not in this project yet."] };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { api: provenanceFrom(t), sent };
}

describe("Project insights", () => {
  test("shows the record in words, and traces evidence to its file", async () => {
    const { api } = fakeCore();
    render(<Insights api={api} projectId={PID} onClose={() => {}} />);
    expect(await screen.findByText("Started working")).toBeTruthy();
    expect(screen.getByText("Recording paused — Lunch")).toBeTruthy();
    expect(screen.getByText("found in the record", { exact: false })).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Trace" }));
    expect(await screen.findByText("checked by Folio")).toBeTruthy();
    expect(screen.getByText("The editor's history is not in this project yet.")).toBeTruthy();
    const r = await axe.run(document.body, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("work sessions show idle gaps as not counted, and disclose pauses", async () => {
    const { api } = fakeCore();
    render(<Insights api={api} projectId={PID} onClose={() => {}} />);
    await screen.findByText("Started working");
    await userEvent.click(screen.getByRole("tab", { name: "Work sessions" }));
    expect(screen.getByText("35 min")).toBeTruthy();
    expect(screen.getByText("Idle 40 min — not counted")).toBeTruthy();
    expect(screen.getByText(/paused 1 time \(10 min\)/)).toBeTruthy();
  });

  test("the assistant's suggestion is only a suggestion; the student decides", async () => {
    const { api, sent } = fakeCore();
    render(<Insights api={api} projectId={PID} onClose={() => {}} />);
    await screen.findByText("Started working");
    await userEvent.click(screen.getByRole("tab", { name: "Learning" }));
    expect(screen.getByText("Only a suggestion. You decide whether it is right.")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "No, it did not" }));
    const d = sent.find((c) => c.command_type === "learning.position_change.decide")!;
    expect(d.payload).toEqual({ accept: false });
    expect(d.target?.record_id).toBe("rfl_1");
  });

  test("the AI statement is shown as written by Folio, sandboxed", async () => {
    const { api } = fakeCore();
    render(<Insights api={api} projectId={PID} onClose={() => {}} />);
    await screen.findByText("Started working");
    await userEvent.click(screen.getByRole("tab", { name: "AI statement" }));
    const frame = screen.getByTitle("Statement of AI use — Paper") as HTMLIFrameElement;
    expect(frame.getAttribute("sandbox")).toBe("");
    expect(frame.getAttribute("srcdoc")).toContain("No AI sessions recorded");
    expect(screen.getByText("Record intact")).toBeTruthy();
  });
});

describe("Recording control", () => {
  test("a pause is visible and can be resumed", async () => {
    const { api, sent } = fakeCore(true);
    render(<RecordingControl api={api} projectId={PID} />);
    expect(await screen.findByText("Recording paused — shown in your reports")).toBeTruthy();
    await userEvent.click(screen.getByRole("button", { name: "Resume" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Recording · Pause" })).toBeTruthy());
    expect(sent.map((c) => c.command_type)).toEqual(["recording.resume"]);
  });
});

describe("heartbeats", () => {
  test("carry only a kind, at most one per interval", () => {
    expect(shouldBeat(null, "reading", 0)).toBe(true);
    expect(shouldBeat({ at: 0, kind: "reading" }, "reading", 5_000)).toBe(false);
    expect(shouldBeat({ at: 0, kind: "reading" }, "reading", 20_000)).toBe(true);
    expect(shouldBeat({ at: 0, kind: "reading" }, "writing", 3_000)).toBe(true);
    const box = document.createElement("div");
    box.className = "fo-reader";
    box.appendChild(document.createElement("p"));
    expect(kindAt(box.firstElementChild)).toBe("reading");
    expect(kindAt(null)).toBe("other");
  });
  test("durations and event words read plainly", () => {
    expect(duration(30_000)).toBe("under 1 min");
    expect(duration(72 * MIN)).toBe("1 h 12 min");
    expect(eventWords("recording.resumed", { paused_ms: 10 * MIN })).toBe("Recording resumed after 10 min");
    // An event without words of its own is said to be recorded, never shown as a bare name.
    expect(eventWords("something.new", {})).toBe("Recorded: something.new");
    // The events a paper's timeline is full of have words (they were shown as "segment.edited").
    expect(eventWords("segment.edited", {})).toBe("Edited the paper");
    expect(eventWords("ai.suggestion.viewed", {})).toBe("Looked at an assistant suggestion");
    expect(eventWords("citation.relevance_decided", {})).toBe("Decided whether a citation supports its claim");
  });
});

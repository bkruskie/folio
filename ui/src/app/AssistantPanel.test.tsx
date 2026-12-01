// The assistant panel against a fake core: it shows only the core's checked record of each
// answer (labels, passages, Folio's checks), says "Not found in your sources" plainly, reports
// tokens only when reported, and every suggestion step is a command the student sends.
import { describe, expect, test } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { AssistantPanel } from "./AssistantPanel.tsx";
import { setPaperTarget } from "./paper/paperTarget.ts";
import { assistantFrom } from "../data/assistant.ts";
import type { AiSessionView } from "../contracts/AiSessionView";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { SuggestionView } from "../contracts/SuggestionView";
import type { ModelRoles } from "../contracts/ModelRoles";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const SID = "ais_01a232ba910774afa1d223b5757c9fff";
const GID = "sug_01a232ba910774afa1d223b5757c9fff";
const PASSAGE = "The engineer who sets the threshold has made the decision.";
const SUGGESTED = "Responsibility is fixed — when thresholds are set.";

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  const sessions: AiSessionView[] = [];
  const suggestions: SuggestionView[] = [];
  let roles: { roles: ModelRoles; revision: number } = { roles: { writing: null, reasoning: null, vision: null, embeddings: null }, revision: 0 };
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      const p = cmd.payload as Record<string, unknown>;
      if (cmd.command_type === "assistant.start") {
        const s: AiSessionView = {
          id: SID, mode: p.mode as AiSessionView["mode"], started_at: 0, ended_at: null, deleted_at: null, exchanges: 0,
          model: { backend: "ollama", model: "qwen2.5:7b", version: null, temperature: 0.2, max_tokens: 900, context_window: null },
          prompt_tokens: null, completion_tokens: null, inference_ms: 0, messages: [], revision: 1,
        };
        sessions.push(s);
        return s;
      }
      if (cmd.command_type === "assistant.ask") {
        const s = sessions[0]!;
        const writing = s.mode === "writing";
        const answer = writing
          ? { statements: [], not_found: true, unreadable: false, suggestion: SUGGESTED }
          : {
              statements: [
                { text: "The engineer decides.", label: "documented" as const, passages: [1], quote: PASSAGE, quote_found: true, supported: true, problems: [] },
                { text: "Engineers are always to blame.", label: "interpretation" as const, passages: [1], quote: "always to blame", quote_found: false, supported: false, problems: ["The quoted words are not in the passages it cites."] },
                { text: "Courts agree.", label: "documented" as const, passages: [], quote: null, quote_found: null, supported: false, problems: ["It cites passage 9, which was not supplied."] },
              ],
              not_found: false, unreadable: false, suggestion: null,
            };
        s.messages.push(
          { id: "msg_01a232ba910774afa1d223b5757c9f01", seq: s.messages.length + 1, role: "student", content: p.question as string, context: [], answer: null, usage: null, error: null, created_at: 0 },
          {
            id: "msg_01a232ba910774afa1d223b5757c9f02", seq: s.messages.length + 2, role: "assistant", content: "{…}", answer, error: null, created_at: 0,
            usage: { prompt_tokens: 412, completion_tokens: null, elapsed_ms: 900 },
            context: [{ n: 1, asset_id: AID, asset_name: "lindqvist.pdf", seq: 2, text: PASSAGE, digest: "d".repeat(64), locator: { line_start: 3, line_end: 3, char_start: 0, char_end: 10, page: 3 } }],
          },
        );
        if (writing) suggestions.push({ id: GID, session_id: SID, text: SUGGESTED, state: "generated", accepted_span: null, modified_text: null, segment_id: null, reason: null, revision: 1, created_at: 0 });
        return { message_id: "msg_x", answer, suggestion_id: writing ? GID : null };
      }
      if (cmd.command_type.startsWith("ai.suggestion.")) {
        const g = suggestions[0]!;
        g.state = cmd.command_type.slice("ai.suggestion.".length) as SuggestionView["state"];
        g.accepted_span = (p.span as [number, number] | null) ?? g.accepted_span;
        g.revision += 1;
        return structuredClone(g);
      }
      if (cmd.command_type === "settings.model_roles.set") {
        roles = { roles: p as unknown as ModelRoles, revision: roles.revision + 1 };
        return roles;
      }
      return {};
    },
    query: (async (name: string, args?: { backend: string }) => {
      switch (name) {
        case "ai.sessions": return structuredClone(sessions);
        case "ai.suggestions": return structuredClone(suggestions);
        case "models.roles": return roles;
        case "runtime.connections": return args?.backend === "ollama"
          ? { reachable: true, port: 11434, models: ["qwen2.5:7b", "llava:7b"] }
          : { reachable: false, port: 1234, models: [], reason: "connection refused" };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { t, sent };
}

const assets = [{ id: AID, name: "lindqvist.pdf", media_type: "application/pdf", size: 1, sha256: "a".repeat(64), retention: "kept" as const, extraction: "extracted" as const, extraction_error: null, segments: 3, revision: 1, created_at: 0 }];

describe("Assistant panel", () => {
  test("answers show labels, Folio's checks and passage references; tokens only as reported", async () => {
    const { t, sent } = fakeCore();
    const opened: string[] = [];
    const user = userEvent.setup();
    const { container } = render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={assets} onOpenSource={(id) => opened.push(id)} />);
    expect(screen.getByTestId("assist-footer")).toHaveTextContent("No session yet");

    await user.type(screen.getByLabelText("Ask about your sources"), "Who decides?");
    await user.selectOptions(screen.getByLabelText("Search"), AID);
    await user.click(screen.getByRole("button", { name: "Ask" }));

    expect(sent.map((c) => c.command_type)).toEqual(["assistant.start", "assistant.ask"]);
    expect(sent[0]!.payload).toEqual({ mode: "research" });
    expect(sent[1]!.payload).toEqual({ session_id: SID, question: "Who decides?", scope: [AID] });

    expect(await screen.findByText("The engineer decides.")).toBeInTheDocument();
    expect(screen.getAllByText("Documented")).toHaveLength(2);
    expect(screen.getByText("Interpretation")).toBeInTheDocument();
    expect(screen.getByText("Quote found word for word")).toBeInTheDocument();
    expect(screen.getByText("Quote not in the cited passage")).toBeInTheDocument();
    expect(screen.getAllByText("Not supported by your sources")).toHaveLength(2);
    expect(screen.getByText("It cites passage 9, which was not supplied.")).toBeInTheDocument();

    await user.click(screen.getAllByRole("button", { name: "Passage 1" })[0]!);
    const fig = screen.getByRole("figure", { name: "Passage 1" });
    expect(within(fig).getByText(PASSAGE)).toBeInTheDocument();
    expect(fig).toHaveTextContent("lindqvist.pdf, page 3");
    await user.click(within(fig).getByRole("button", { name: "Open source" }));
    expect(opened).toEqual([AID]);

    const foot = screen.getByTestId("assist-footer");
    expect(foot).toHaveTextContent("qwen2.5:7b · Ollama");
    expect(foot).toHaveTextContent("Tokens in: 412 · out: not reported");

    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("nothing behind an answer says so; a suggestion changes nothing until the student steps it", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={assets} />);
    await user.click(screen.getByRole("tab", { name: "Writing" }));
    await user.type(screen.getByLabelText("Ask about your sources"), "Suggest a topic sentence");
    await user.click(screen.getByRole("button", { name: "Ask" }));

    expect(await screen.findByText("Not found in your sources.")).toBeInTheDocument();
    const box = await screen.findByLabelText("Suggested wording");
    await waitFor(() => expect(sent.some((c) => c.command_type === "ai.suggestion.viewed")).toBe(true));

    await user.click(screen.getByRole("button", { name: "Accept part" }));
    // Keep "fixed — when": the dash is one character to the core, whatever JavaScript counts.
    const from = SUGGESTED.indexOf("fixed");
    const to = SUGGESTED.indexOf(" thresholds");
    (box as HTMLTextAreaElement).setSelectionRange(from, to);
    await user.click(screen.getByRole("button", { name: "Keep the selected part" }));
    const part = sent.find((c) => c.command_type === "ai.suggestion.partially_accepted")!;
    expect(part.payload).toEqual({ span: [from, to], text: null, segment_id: null, reason: null });
    expect(part.target).toEqual({ record_id: GID, expected_revision: 2 });
    expect(await screen.findByText("You kept: “fixed — when”")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Reject" })).not.toBeInTheDocument();
  });

  test("an accepted suggestion goes into the open paper only when the student clicks", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={assets} />);
    await user.click(screen.getByRole("tab", { name: "Writing" }));
    await user.type(screen.getByLabelText("Ask about your sources"), "Suggest a topic sentence");
    await user.click(screen.getByRole("button", { name: "Ask" }));
    await screen.findByLabelText("Suggested wording");
    // Not accepted yet: nothing to insert.
    expect(screen.queryByRole("button", { name: "Insert into paper" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Accept" }));
    const insert = await screen.findByRole("button", { name: "Insert into paper" });
    // No paper open: the button says why it cannot.
    expect(insert).toBeDisabled();
    expect(screen.getByText("Open your paper in the Paper tab to insert these words.")).toBeInTheDocument();

    const calls: [string, string][] = [];
    act(() => setPaperTarget({ name: "Paper", insert: (text, id) => { calls.push([text, id]); return ["seg_01a232ba910774afa1d223b5757c9fff"]; } }));
    expect(calls).toEqual([]);
    await waitFor(() => expect(screen.getByRole("button", { name: "Insert into paper" })).toBeEnabled());
    await user.click(screen.getByRole("button", { name: "Insert into paper" }));
    expect(calls).toEqual([[SUGGESTED, GID]]);
    expect(screen.getByRole("status")).toHaveTextContent("Inserted into “Paper”");
    // The panel sends no "incorporated" step itself: the core records it from the paper's save.
    expect(sent.some((c) => c.command_type === "ai.suggestion.incorporated")).toBe(false);
    act(() => setPaperTarget(null));
  });

  test("models: connection tests and role assignment are the student's", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={assets} />);
    await user.click(screen.getByRole("button", { name: "Models" }));
    const tests = await screen.findAllByRole("button", { name: "Test connection" });
    await user.click(tests[0]!);
    expect(await screen.findByText("2 models on port 11434")).toBeInTheDocument();
    await user.click(tests[1]!);
    expect(await screen.findByText("Not reachable on port 1234")).toBeInTheDocument();

    await user.selectOptions(screen.getByLabelText("Writing and research: runtime"), "ollama");
    expect(screen.getByRole("button", { name: "Save roles" })).toBeDisabled();
    await user.type(screen.getByLabelText("Model name"), "qwen2.5:7b");
    await user.selectOptions(screen.getByLabelText("Reasoning: runtime"), "built_in");
    await user.click(screen.getByRole("button", { name: "Save roles" }));
    const set = sent.find((c) => c.command_type === "settings.model_roles.set")!;
    expect(set.project_id).toBeNull();
    expect(set.target).toEqual({ record_id: "model_roles", expected_revision: 0 });
    expect(set.payload).toEqual({
      writing: { backend: "ollama", model: "qwen2.5:7b", port: null },
      reasoning: { backend: "built_in", model: "", port: null },
      vision: null, embeddings: null,
    });
    expect(await screen.findByRole("status")).toHaveTextContent("Saved");
  });
});

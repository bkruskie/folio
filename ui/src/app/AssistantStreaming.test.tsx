// Streaming, Stop, Learning, Review and the role test, against a fake core: an answer shows as
// arriving and unchecked while it streams; Stop sends `assistant.stop` and the stopped exchange
// shows as partial and unchecked; how passages were found is said under each answer; Learning
// shows questions and no suggestions; Review shows labelled findings; a role test shows figures
// only as reported.
import { describe, expect, test } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { AssistantPanel } from "./AssistantPanel.tsx";
import { arrivingText, assistantFrom, retrievalText, whyText } from "../data/assistant.ts";
import type { AiMessageView } from "../contracts/AiMessageView";
import type { AiSessionView } from "../contracts/AiSessionView";
import type { AssistDelta } from "../contracts/AssistDelta";
import type { CheckedAnswer } from "../contracts/CheckedAnswer";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { ModelTestReport } from "../contracts/ModelTestReport";
import { subscription, type CoreTransport } from "../data/transport.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const SID = "ais_01a232ba910774afa1d223b5757c9fff";
const WORDS_ONLY = { method: "words" as const, embedding_model: null, note: "No embedding model is assigned in Models, so passages were chosen by word matching only.", unembedded: 0 };
const PASSAGE = { n: 1, asset_id: AID, asset_name: "permits.pdf", seq: 1, text: "Coring permits come from the river authority.", digest: "d".repeat(64),
  locator: { line_start: 1, line_end: 1, char_start: 0, char_end: 10, page: 2 },
  why: { source: "meaning" as const, words_rank: null, meaning_rank: 1, similarity_milli: 912 } };

type Script = { pieces: string[]; waitForStop?: boolean; answer: CheckedAnswer | null; outcome: "complete" | "cancelled"; paper?: AiMessageView["paper"] };

function fakeCore(script: Script, report?: ModelTestReport) {
  const sent: CommandEnvelope[] = [];
  const sessions: AiSessionView[] = [];
  const listeners = new Set<(d: AssistDelta) => void>();
  let stopped: (() => void) | null = null;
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
      if (cmd.command_type === "assistant.stop") { const s = stopped; stopped = null; s?.(); return { stopped: Boolean(s) }; }
      if (cmd.command_type === "assistant.review_comments") return { proposed: [{}], refused: [] };
      return {};
    },
    assistantAsk: async (cmd) => {
      sent.push(cmd);
      const p = cmd.payload as { session_id: string; question: string };
      let raw = "";
      for (const piece of script.pieces) {
        raw += piece;
        for (const l of listeners) l({ session_id: p.session_id, text: piece });
        await new Promise((r) => setTimeout(r, 5));
      }
      if (script.waitForStop) await new Promise<void>((r) => { stopped = r; });
      const s = sessions[0]!;
      s.messages.push(
        { id: "msg_01a232ba910774afa1d223b5757c9f01", seq: 1, role: "student", content: p.question, context: [], answer: null, usage: null, error: null, created_at: 0 },
        { id: "msg_01a232ba910774afa1d223b5757c9f02", seq: 2, role: "assistant", content: raw, context: [PASSAGE], answer: script.answer,
          usage: { prompt_tokens: null, completion_tokens: null, elapsed_ms: 40 }, error: null, created_at: 0,
          outcome: script.outcome, retrieval: WORDS_ONLY, ...(script.paper ? { paper: script.paper } : {}) },
      );
      return { message_id: "msg_x", answer: script.answer, suggestion_id: null, outcome: script.outcome };
    },
    onAssistantDelta: (cb) => { listeners.add(cb); return subscription(() => listeners.delete(cb)); },
    testModelRole: async () => report!,
    query: (async (name: string) => {
      switch (name) {
        case "ai.sessions": return structuredClone(sessions);
        case "ai.suggestions": return [];
        case "models.roles": return { roles: { writing: null, reasoning: null, vision: null, embeddings: null }, revision: 3 };
        case "models.list": return [];
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { t, sent };
}

describe("Assistant streaming and modes", () => {
  test("an answer streams in unchecked, Stop stops it, and the record shows it partial and unchecked", async () => {
    const { t, sent } = fakeCore({ pieces: ['{"statements":[{"text":"The engin', 'eer decides'], waitForStop: true, answer: null, outcome: "cancelled" });
    const user = userEvent.setup();
    const { container } = render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={[]} />);
    await user.type(screen.getByLabelText("Ask about your sources"), "Who decides?");
    await user.click(screen.getByRole("button", { name: "Ask" }));
    expect(await screen.findByText("Arriving · not checked yet")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByTestId("arriving")).toHaveTextContent("The engineer decides"));
    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);

    await user.click(screen.getAllByRole("button", { name: "Stop" })[0]!);
    expect(sent.find((c) => c.command_type === "assistant.stop")!.payload).toEqual({ session_id: SID });
    expect(await screen.findByText("Stopped. What arrived is partial and was not checked by Folio.")).toBeInTheDocument();
    expect(screen.queryByText("Arriving · not checked yet")).not.toBeInTheDocument();
    expect(screen.getByTestId("retrieval")).toHaveTextContent("No embedding model is assigned");
    expect(sent.find((c) => c.command_type === "assistant.ask")!.payload).toEqual({ session_id: SID, question: "Who decides?", scope: [] });
  });

  test("Learning shows questions for the student and offers nothing to accept", async () => {
    const answer: CheckedAnswer = {
      statements: [{ text: "Permits come from the river authority.", label: "documented", passages: [1], quote: null, quote_found: null, supported: true, problems: [] }],
      not_found: false, unreadable: false, suggestion: null,
      questions: [{ text: "Who issues permits where you work?", kind: "apply" }],
    };
    const { t } = fakeCore({ pieces: ["{}"], answer, outcome: "complete" });
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={[]} />);
    await user.click(screen.getByRole("tab", { name: "Learning" }));
    expect(screen.getByText(/it never writes for you/)).toBeInTheDocument();
    await user.type(screen.getByLabelText("Ask about your sources"), "What is a permit?");
    await user.click(screen.getByRole("button", { name: "Ask" }));
    const qs = await screen.findByRole("region", { name: "Questions for you" });
    expect(within(qs).getByText("Who issues permits where you work?")).toBeInTheDocument();
    expect(within(qs).getByText("Apply it")).toBeInTheDocument();
    expect(screen.queryByLabelText("Suggested wording")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Passage 1" }));
    expect(screen.getByRole("figure", { name: "Passage 1" })).toHaveTextContent("Chosen by meaning: meaning #1 (similarity 0.91)");
  });

  test("Review sends the assignment instructions and shows labelled findings, never a rewrite", async () => {
    const answer: CheckedAnswer = {
      statements: [], not_found: false, unreadable: false, suggestion: null,
      findings: [
        { kind: "evidence", severity: "concern", paragraph: 2, segment_id: "seg_x", text: "This claim cites nothing.", passages: [1], quote: "permits are easy", quote_found: true, problems: [] },
        { kind: "requirement", severity: "problem", paragraph: null, segment_id: null, text: "Only one source is used; the assignment asks for two.", passages: [], quote: null, quote_found: null, problems: [] },
      ],
    };
    const paper = { document_id: "doc_x", document_name: "Essay", revision: 4, paragraphs: [], omitted: 0, instructions: "Use two sources." };
    const { t, sent } = fakeCore({ pieces: ["{}"], answer, outcome: "complete", paper });
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={[]} />);
    await user.click(screen.getByRole("tab", { name: "Review" }));
    await user.type(screen.getByLabelText(/Other instructions for this question only/), "Use two sources.");
    await user.click(screen.getByRole("button", { name: "Review my paper" }));
    const ask = sent.find((c) => c.command_type === "assistant.ask")!;
    expect(ask.payload).toMatchObject({ session_id: SID, instructions: "Use two sources." });
    const f = await screen.findByRole("region", { name: "Review findings" });
    expect(f).toHaveTextContent("Reviewed “Essay” as saved (version 4");
    expect(f).toHaveTextContent("your paper was not changed");
    expect(within(f).getByText("Concern")).toBeInTheDocument();
    expect(within(f).getByText("Evidence")).toBeInTheDocument();
    expect(within(f).getByText("Paragraph 2")).toBeInTheDocument();
    expect(within(f).getByText("Problem")).toBeInTheDocument();
    expect(within(f).getByText("Whole paper")).toBeInTheDocument();
    expect(screen.queryByLabelText("Suggested wording")).not.toBeInTheDocument();
    // The paragraph finding can become a comment the assistant proposes, when the student asks.
    expect(within(f).getAllByRole("button", { name: "Suggest as a comment" })).toHaveLength(1);
    await user.click(within(f).getByRole("button", { name: "Suggest as a comment" }));
    expect(await within(f).findByText(/1 comment suggested on your paper/)).toBeInTheDocument();
    const rc = sent.find((c) => c.command_type === "assistant.review_comments")!;
    expect(rc.payload).toEqual({ session_id: SID, message_id: "msg_01a232ba910774afa1d223b5757c9f02", findings: [0] });
  });

  test("testing a role shows the time measured and only the figures the runtime reported", async () => {
    const report: ModelTestReport = { role: "writing", ok: true, backend: "lm_studio", model: "qwen", latency_ms: 812, context: null,
      context_note: "not reported", prompt_tokens: null, completion_tokens: 3, dimensions: null, reply: "ready", problem: null };
    const { t } = fakeCore({ pieces: [], answer: null, outcome: "complete" }, report);
    const user = userEvent.setup();
    render(<AssistantPanel api={assistantFrom(t)} projectId={PID} assets={[]} />);
    await user.click(screen.getByRole("button", { name: "Models" }));
    const buttons = await screen.findAllByRole("button", { name: "Test the selected model" });
    expect(buttons).toHaveLength(4);
    expect(screen.getByText("Not assigned: the assistant chooses passages by word matching only.")).toBeInTheDocument();
    await user.click(buttons[0]!);
    const r = await screen.findByRole("status", { name: "Test result: writing" });
    expect(r).toHaveTextContent("Answered");
    expect(r).toHaveTextContent("812 ms (measured by Folio)");
    expect(r).toHaveTextContent(/Context\s*not reported/);
    expect(r).toHaveTextContent("in: not reported · out: 3");
    expect(r).toHaveTextContent("“ready”");
  });

  test("helpers say how passages were found and read an answer that is still arriving", () => {
    expect(arrivingText('{"statements":[{"text":"A \\"quoted\\" word","label":"documented","passages":[1],"quote":"exact wor')).toBe("A \"quoted\" word\n“exact wor”");
    expect(arrivingText("not json yet")).toBe("");
    expect(retrievalText(WORDS_ONLY)).toBe(WORDS_ONLY.note);
    expect(retrievalText({ method: "hybrid", embedding_model: "nomic (Ollama)", note: null, unembedded: 0 })).toBe("Passages chosen by words and meaning (nomic (Ollama)).");
    expect(whyText({ source: "both", words_rank: 2, meaning_rank: 1, similarity_milli: 500 })).toBe("Chosen by words and meaning: word match #2, meaning #1 (similarity 0.50)");
  });
});

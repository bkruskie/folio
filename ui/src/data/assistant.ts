// Assistant client: sessions, questions, suggestions and model roles. The core records every
// exchange and checks every answer against the passages it really supplied; this only asks it.
// Nothing the assistant says is shown as fact: each statement keeps its label and its check.
import type { AiSessionView } from "../contracts/AiSessionView";
import type { AssistMode } from "../contracts/AssistMode";
import type { BackendKind } from "../contracts/BackendKind";
import type { CheckedAnswer } from "../contracts/CheckedAnswer";
import type { ModelRoles } from "../contracts/ModelRoles";
import type { ModelRolesView } from "../contracts/ModelRolesView";
import type { StatementLabel } from "../contracts/StatementLabel";
import type { SuggestionState } from "../contracts/SuggestionState";
import type { SuggestionView } from "../contracts/SuggestionView";
import type { Usage } from "../contracts/Usage";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface AskResult { message_id: string; answer: CheckedAnswer; suggestion_id: string | null }
export interface Connection { reachable: boolean; port: number; models: string[]; reason?: string }
export type StepExtra = { span?: [number, number]; text?: string; segment_id?: string; reason?: string };

export interface AssistantApi {
  sessions(): Promise<AiSessionView[]>;
  suggestions(): Promise<SuggestionView[]>;
  /** Folio fills in the model it will really use. */
  start(projectId: string, mode: AssistMode): Promise<AiSessionView>;
  ask(projectId: string, sessionId: string, question: string, scope: string[]): Promise<AskResult>;
  end(projectId: string, s: AiSessionView): Promise<AiSessionView>;
  /** Removes the session's contents; the fact that it happened stays in the record. */
  remove(projectId: string, s: AiSessionView): Promise<unknown>;
  step(projectId: string, s: SuggestionView, to: Exclude<SuggestionState, "generated">, extra?: StepExtra): Promise<SuggestionView>;
  roles(): Promise<ModelRolesView>;
  setRoles(roles: ModelRoles, revision: number): Promise<ModelRolesView>;
  /** Which models a runtime on this computer offers. Other addresses are refused by the core. */
  test(backend: Exclude<BackendKind, "built_in">, address?: string): Promise<Connection>;
  watch(onChanged: () => void): Subscription;
}

export function assistantFrom(t: CoreTransport): AssistantApi {
  const run = <T,>(type: string, projectId: string | null, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  return {
    sessions: () => t.query("ai.sessions"),
    suggestions: () => t.query("ai.suggestions"),
    start: (p, mode) => run("assistant.start", p, { mode }),
    ask: (p, session_id, question, scope) => run("assistant.ask", p, { session_id, question, scope }),
    end: (p, s) => run("ai.session.end", p, {}, { record_id: s.id, expected_revision: s.revision }),
    remove: (p, s) => run("ai.session.delete", p, {}, { record_id: s.id, expected_revision: s.revision }),
    step: (p, s, to, extra = {}) =>
      run(`ai.suggestion.${to}`, p, {
        span: extra.span ?? null, text: extra.text ?? null, segment_id: extra.segment_id ?? null, reason: extra.reason ?? null,
      }, { record_id: s.id, expected_revision: s.revision }),
    roles: () => t.query("models.roles"),
    setRoles: (roles, revision) => run("settings.model_roles.set", null, roles, { record_id: "model_roles", expected_revision: revision }),
    test: (backend, address) => t.query("runtime.connections", address ? { backend, address } : { backend }),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^(ai\.|settings\.model_roles)/.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

export const MODES: { mode: AssistMode; label: string; hint: string }[] = [
  { mode: "research", label: "Research", hint: "What your sources say, and where they disagree" },
  { mode: "reasoning", label: "Reasoning", hint: "Assumptions, evidence, what follows" },
  { mode: "writing", label: "Writing", hint: "Feedback on clarity and argument" },
  { mode: "citation", label: "Citation", hint: "Which passages support a statement" },
  { mode: "learning", label: "Learning", hint: "Explain, then check your understanding" },
  { mode: "review", label: "Review", hint: "Consistency and evidence quality" },
];

/** Each label in words, and the tone of its tag. Only "documented" reads as sourced. */
export const LABELS: Record<StatementLabel, { word: string; tone: "ok" | "info" | "warn" }> = {
  documented: { word: "Documented", tone: "ok" },
  interpretation: { word: "Interpretation", tone: "info" },
  synthesis: { word: "Synthesis", tone: "info" },
  inference: { word: "Inference", tone: "info" },
  hypothesis: { word: "Hypothesis", tone: "warn" },
  unverified: { word: "Unverified", tone: "warn" },
};

/** Tokens as the runtime reported them; never estimated. */
export function usageText(u: Pick<Usage, "prompt_tokens" | "completion_tokens">): string {
  const n = (v: number | null) => (v == null ? "not reported" : v.toLocaleString("en"));
  return `Tokens in: ${n(u.prompt_tokens)} · out: ${n(u.completion_tokens)}`;
}

export const BACKEND_WORD: Record<BackendKind, string> = { built_in: "Folio (built-in)", ollama: "Ollama", lm_studio: "LM Studio" };

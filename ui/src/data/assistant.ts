// Assistant client: sessions, questions, suggestions and model roles. The core records every
// exchange and checks every answer against the passages it really supplied; this only asks it.
// Nothing the assistant says is shown as fact: each statement keeps its label and its check.
import type { AiSessionView } from "../contracts/AiSessionView";
import type { AssistMode } from "../contracts/AssistMode";
import type { BackendKind } from "../contracts/BackendKind";
import type { CheckedAnswer } from "../contracts/CheckedAnswer";
import type { ExchangeOutcome } from "../contracts/ExchangeOutcome";
import type { ModelListing } from "../contracts/ModelListing";
import type { ModelTestReport } from "../contracts/ModelTestReport";
import type { ModelRoles } from "../contracts/ModelRoles";
import type { ModelRolesView } from "../contracts/ModelRolesView";
import type { StatementLabel } from "../contracts/StatementLabel";
import type { SuggestionState } from "../contracts/SuggestionState";
import type { SuggestionView } from "../contracts/SuggestionView";
import type { Usage } from "../contracts/Usage";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";
import { formatNumber, t } from "../i18n/index.ts";

export interface AskResult { message_id: string; answer: CheckedAnswer | null; suggestion_id: string | null; outcome?: ExchangeOutcome }
export type Role = "writing" | "reasoning" | "vision" | "embeddings";
/** Review only: which paper, and the assignment instructions to review it against. */
export interface ReviewInput { document_id?: string | null; instructions?: string }
export interface ReviewCommentsResult { proposed: unknown[]; refused: { finding: number; reason: string }[] }
export interface Connection { reachable: boolean; port: number; models: string[]; reason?: string }
export type StepExtra = { span?: [number, number]; text?: string; segment_id?: string; reason?: string };

export interface AssistantApi {
  sessions(): Promise<AiSessionView[]>;
  suggestions(): Promise<SuggestionView[]>;
  /** Folio fills in the model it will really use. */
  start(projectId: string, mode: AssistMode): Promise<AiSessionView>;
  /** Streams the answer to `onText` as it arrives when the desktop can; the result is the
   *  recorded exchange either way. */
  ask(projectId: string, sessionId: string, question: string, scope: string[], review?: ReviewInput, onText?: (text: string) => void): Promise<AskResult>;
  /** Turn Review findings (by index in the recorded answer) into comments the assistant
   *  proposes on the paper; Folio reads each finding from the record. They stay suggestions
   *  until the student keeps them in the paper's Comments panel. */
  reviewComments(projectId: string, sessionId: string, messageId: string, findings: number[]): Promise<ReviewCommentsResult>;
  /** Suggest statements of a recorded answer (by index) as connections between sources; they
   *  stay suggestions until the student accepts them in Learning. */
  proposeConnections?(projectId: string, sessionId: string, messageId: string, statements: number[]): Promise<{ proposed: unknown[]; refused: { statement: number; reason: string }[] }>;
  /** Statements naming two or more of the student's concepts become suggested links between them (ADR-0062). */
  proposeConceptLinks?(projectId: string, sessionId: string, messageId: string, statements: number[]): Promise<{ proposed: { suggested: unknown[] }[]; refused: { statement: number; reason: string }[] }>;
  /** Stop the answer being written in this session; what arrived is kept, marked partial. */
  stop(projectId: string, sessionId: string): Promise<{ stopped: boolean }>;
  /** Whether answers stream into the panel here (desktop) or arrive whole. */
  streams: boolean;
  end(projectId: string, s: AiSessionView): Promise<AiSessionView>;
  /** Removes the session's contents; the fact that it happened stays in the record. */
  remove(projectId: string, s: AiSessionView): Promise<unknown>;
  step(projectId: string, s: SuggestionView, to: Exclude<SuggestionState, "generated">, extra?: StepExtra): Promise<SuggestionView>;
  roles(): Promise<ModelRolesView>;
  setRoles(roles: ModelRoles, revision: number): Promise<ModelRolesView>;
  /** Which models a runtime on this computer offers. Other addresses are refused by the core. */
  test(backend: Exclude<BackendKind, "built_in">, address?: string): Promise<Connection>;
  /** Test the model assigned to a role with a tiny request. */
  testRole(role: Role): Promise<ModelTestReport>;
  /** Models registered in Folio (for choosing the built-in embedding model). */
  models(): Promise<ModelListing[]>;
  /** Is a registered model ready, and for what: its header, runtime and projector, in words. */
  doctor(modelId: string): Promise<import("./transport.ts").DoctorReport>;
  /** Choose a GGUF model file in the native picker; the core copies and registers it (desktop only). */
  addModel?(): Promise<void>;
  /** A chosen model file the core refused (not a model, damaged…). */
  onModelRefused?(cb: (e: import("../contracts/ErrorEnvelope").ErrorEnvelope) => void): Subscription;
  /** Assistant, role and model-library changes (`ai.*`, `settings.model_roles`, `model.*`). */
  watch(onChanged: () => void): Subscription;
}

export function assistantFrom(tr: CoreTransport): AssistantApi {
  const run = <T,>(type: string, projectId: string | null, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    tr.execute(makeCommand(type, projectId, payload, target)) as Promise<T>;
  return {
    sessions: () => tr.query("ai.sessions"),
    suggestions: () => tr.query("ai.suggestions"),
    start: (p, mode) => run("assistant.start", p, { mode }),
    ask: async (p, session_id, question, scope, review, onText) => {
      const payload = review ? { session_id, question, scope, ...review } : { session_id, question, scope };
      const cmd = makeCommand("assistant.ask", p, payload, null);
      if (!tr.assistantAsk) return tr.execute(cmd) as Promise<AskResult>;
      const sub = onText && tr.onAssistantDelta
        ? tr.onAssistantDelta((d) => { if (d.session_id === session_id) onText(d.text); })
        : null;
      try {
        if (sub) await sub.ready;
        return (await tr.assistantAsk(cmd)) as AskResult;
      } finally { sub?.(); }
    },
    stop: (p, session_id) => run("assistant.stop", p, { session_id }),
    reviewComments: (p, session_id, message_id, findings) =>
      run("assistant.review_comments", p, { session_id, message_id, findings }),
    proposeConnections: (p, session_id, message_id, statements) =>
      run("assistant.propose_connections", p, { session_id, message_id, statements }),
    proposeConceptLinks: (p, session_id, message_id, statements) =>
      run("assistant.propose_concept_links", p, { session_id, message_id, statements }),
    streams: Boolean(tr.assistantAsk && tr.onAssistantDelta),
    end: (p, s) => run("ai.session.end", p, {}, { record_id: s.id, expected_revision: s.revision }),
    remove: (p, s) => run("ai.session.delete", p, {}, { record_id: s.id, expected_revision: s.revision }),
    step: (p, s, to, extra = {}) =>
      run(`ai.suggestion.${to}`, p, {
        span: extra.span ?? null, text: extra.text ?? null, segment_id: extra.segment_id ?? null, reason: extra.reason ?? null,
      }, { record_id: s.id, expected_revision: s.revision }),
    roles: () => tr.query("models.roles"),
    setRoles: (roles, revision) => run("settings.model_roles.set", null, roles, { record_id: "model_roles", expected_revision: revision }),
    test: (backend, address) => tr.query("runtime.connections", address ? { backend, address } : { backend }),
    testRole: (role) => (tr.testModelRole ? tr.testModelRole(role) : tr.query("models.test", { role })),
    models: () => tr.query("models.list"),
    doctor: (model_id) => tr.query("models.doctor", { model_id }),
    ...(tr.addModelDialog ? { addModel: () => tr.addModelDialog!() } : {}),
    ...(tr.onModelRefused ? { onModelRefused: (cb: Parameters<NonNullable<CoreTransport["onModelRefused"]>>[0]) => tr.onModelRefused!(cb) } : {}),
    watch: (onChanged) => {
      if (!tr.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (/^(ai\.|settings\.model_roles|model\.)/.test(d.event.event_type)) onChanged(); },
        onGap: () => onChanged(),
      });
      return tr.subscribe((d) => client.receive(d));
    },
  };
}

export const MODES: { mode: AssistMode; label: string; hint: string }[] = [
  { mode: "research", get label() { return t("data.research"); }, get hint() { return t("data.whatYourSourcesSayAnd"); } },
  { mode: "reasoning", get label() { return t("data.reasoning"); }, get hint() { return t("data.assumptionsEvidenceWhatFollows"); } },
  { mode: "writing", get label() { return t("data.writing"); }, get hint() { return t("data.feedbackOnClarityAndArgument"); } },
  { mode: "citation", get label() { return t("data.citation"); }, get hint() { return t("data.whichPassagesSupportAStatement"); } },
  { mode: "learning", get label() { return t("data.learning"); }, get hint() { return t("data.explainsAndAsksYouQuestions"); } },
  { mode: "review", get label() { return t("data.review"); }, get hint() { return t("data.reviewsYourPaperAgainstThe"); } },
];

/** Each label in words, and the tone of its tag. Only "documented" reads as sourced. */
export const LABELS: Record<StatementLabel, { word: string; tone: "ok" | "info" | "warn" }> = {
  documented: { get word() { return t("data.documented"); }, tone: "ok" },
  interpretation: { get word() { return t("data.interpretation"); }, tone: "info" },
  synthesis: { get word() { return t("data.synthesis"); }, tone: "info" },
  inference: { get word() { return t("data.inference"); }, tone: "info" },
  hypothesis: { get word() { return t("data.hypothesis"); }, tone: "warn" },
  unverified: { get word() { return t("data.unverified"); }, tone: "warn" },
};

/** Tokens as the runtime reported them; never estimated. */
export function usageText(u: Pick<Usage, "prompt_tokens" | "completion_tokens">): string {
  const n = (v: number | null) => (v == null ? t("data.notReported") : formatNumber(v));
  return t("data.tokensInOut", { in: n(u.prompt_tokens), out: n(u.completion_tokens) });
}

export const BACKEND_WORD: Record<BackendKind, string> = { get built_in() { return t("data.folioBuiltIn"); }, ollama: "Ollama", lm_studio: "LM Studio" };

/** Labelled Review findings, in words, and the tone of their tag. */
export const FINDING_KIND: Record<import("../contracts/ReviewKind").ReviewKind, string> = {
  get requirement() { return t("data.assignment"); }, get argument() { return t("data.argument"); }, get evidence() { return t("data.evidence"); }, get citation() { return t("data.citation"); }, get organisation() { return t("data.organisation"); }, get clarity() { return t("data.clarity"); },
};
export const SEVERITY: Record<import("../contracts/ReviewSeverity").ReviewSeverity, { word: string; tone: "ok" | "warn" | "danger" }> = {
  problem: { get word() { return t("data.problem"); }, tone: "danger" }, concern: { get word() { return t("data.concern"); }, tone: "warn" }, strength: { get word() { return t("data.strength"); }, tone: "ok" },
};
export const QUESTION_KIND: Record<import("../contracts/QuestionKind").QuestionKind, string> = {
  get check() { return t("data.checkYourUnderstanding"); }, get reflect() { return t("data.reflect"); }, get apply() { return t("data.applyIt"); },
};

/** How a passage was chosen, in words. */
export function whyText(w: import("../contracts/PassageWhy").PassageWhy): string {
  const parts: string[] = [];
  if (w.words_rank != null) parts.push(t("data.wordMatchRank", { rank: w.words_rank }));
  if (w.meaning_rank != null) parts.push(w.similarity_milli != null ? t("data.meaningRankSimilarity", { rank: w.meaning_rank, similarity: formatNumber(w.similarity_milli / 1000, { minimumFractionDigits: 2, maximumFractionDigits: 2 }) }) : t("data.meaningRank", { rank: w.meaning_rank }));
  return t("data.chosenBy", { by: w.source, parts: parts.join(", ") });
}

/** How the passages of an answer were found, for its footer. */
export function retrievalText(r: import("../contracts/RetrievalNote").RetrievalNote): string {
  if (r.method === "words") return r.note ?? t("data.passagesChosenByWordMatching");
  const head = t("data.passagesChosenByWordsAndMeaning", { model: r.embedding_model ?? t("data.embeddingModel") });
  return r.note ? `${head} ${r.note}` : head;
}

/** Readable text in an answer that is still arriving as JSON: the words of each "text" or
 *  "quote" so far (the last one may be cut mid-word). Nothing here is checked yet. */
export function arrivingText(raw: string): string {
  const out: string[] = [];
  const re = /"(text|quote)"\s*:\s*"((?:[^"\\]|\\.)*)/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(raw))) {
    const body = m[2]!.replace(/\\$/, "");
    let s: string;
    try { s = JSON.parse(`"${body}"`) as string; } catch { s = body; }
    if (s.trim()) out.push(m[1] === "quote" ? `“${s}”` : s);
  }
  return out.join("\n");
}

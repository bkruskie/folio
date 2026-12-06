// Compute client: run a saved code block (Python, R, Julia, JavaScript) or check a Lean block
// with the interpreter on this computer, in Folio's sandbox, and read the recorded runs. The core
// records every run (exact code and its hash, interpreter version, time, limits, isolation,
// outputs); this only asks it. Interpreters are found, never downloaded.
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport } from "./transport.ts";

export interface Interpreter { language: string; program: string; version: string }
export interface InterpreterList { interpreters: Interpreter[]; isolation_supported: boolean; platform: string }
export interface ComputeSettings { time_limit_s: number; memory_mb: number; lake_project: string | null; revision: number; strict_isolation: boolean }
/** Two quantities added or set equal whose units have different dimensions (a suggestion). */
export interface UnitIssue { a: string; a_dim: string; b: string; b_dim: string }

export interface LeanMessage { severity: "error" | "warning" | "info"; line: number | null; column: number | null; text: string; goals: string | null }

export interface OutputView { idx: number; kind: "text" | "image" | "table"; name: string; media_type: string; sha256: string; size: number; text: string | null }

export interface RunView {
  id: string;
  kind: "run" | "proof";
  document_id: string;
  segment_id: string;
  document_revision: number;
  language: string;
  code: string;
  code_sha256: string;
  code_origins: { type: string; suggestion_id?: string }[];
  interpreter: string;
  interpreter_version: string;
  started_at: number;
  finished_at: number;
  ended: string;
  exit_code: number | null;
  isolation: "network_namespace" | "syscall_filter" | "sandbox_profile" | "app_container" | "none";
  limits: Record<string, unknown>;
  stdout: string;
  stderr: string;
  truncated: boolean;
  outputs_sha256: string;
  previous_run_id: string | null;
  outputs_changed: boolean | null;
  code_changed: boolean | null;
  result: "complete" | "sorry" | "errors" | "failed" | null;
  messages: LeanMessage[] | null;
  lake_project: string | null;
  outputs: OutputView[];
  /** Only on the answer to a run: how it ended, in words. */
  ended_in_words?: string;
}

export interface ComputeApi {
  interpreters(refresh?: boolean): Promise<InterpreterList>;
  settings(): Promise<ComputeSettings>;
  setLimits(projectId: string, time_limit_s: number, memory_mb: number, expected_revision: number): Promise<ComputeSettings>;
  /** Choose (or forget) the Lake project in the native folder dialog; desktop only. */
  chooseLake: ((clear: boolean) => Promise<void>) | null;
  run(projectId: string, documentId: string, segmentId: string): Promise<RunView>;
  stop(projectId: string, segmentId: string): Promise<void>;
  runs(documentId: string, segmentId?: string): Promise<RunView[]>;
  runById(runId: string): Promise<RunView | null>;
  output(runId: string, idx: number): Promise<{ media_type: string; data_url: string; text: string | null }>;
  checkMath(latex: string): Promise<{ ok: boolean; problem: string | null; units?: UnitIssue[] }>;
}

export function computeFrom(t: CoreTransport): ComputeApi {
  return {
    interpreters: (refresh = false) => t.query("compute.interpreters", { refresh }),
    settings: () => t.query("compute.settings"),
    setLimits: (project, time_limit_s, memory_mb, expected_revision) =>
      t.execute(makeCommand("compute.limits.set", project, { time_limit_s, memory_mb, expected_revision })) as Promise<ComputeSettings>,
    chooseLake: t.chooseLakeProject ? (clear) => t.chooseLakeProject!(clear) : null,
    run: (project, document_id, segment_id) => {
      const cmd = makeCommand("code.run", project, { document_id, segment_id });
      return (t.codeRun ? t.codeRun(cmd) : t.execute(cmd)) as Promise<RunView>;
    },
    stop: async (project, segment_id) => { await t.execute(makeCommand("code.stop", project, { segment_id })); },
    runs: (document_id, segment_id) => t.query("code.runs", segment_id ? { document_id, segment_id } : { document_id }),
    runById: (run_id) => t.query("code.run", { run_id }),
    output: (run_id, idx) => t.query("code.output", { run_id, idx }),
    checkMath: (latex) => t.query("math.check", { latex }),
  };
}

let current: ComputeApi | null = null;
/** The shell sets this once it knows the transport (main.tsx). */
export function setComputeApi(api: ComputeApi | null) { current = api; }
export function computeApi(): ComputeApi | null { return current; }

/** Where the block's code came from, in words, from the origins the editor declared. */
export function originWords(o: RunView["code_origins"]): string {
  if (!o.length) return "origin not reported";
  const w = o.map((x) => x.type === "typed" ? "typed" : x.type === "ai_inserted" ? "from an AI suggestion" : x.type === "pasted_external" ? "pasted from outside Folio" : x.type === "pasted_internal" ? "pasted from inside Folio" : x.type);
  return [...new Set(w)].join(", ");
}

export function resultWords(r: RunView): string {
  if (r.kind === "proof") {
    return r.result === "complete" ? "Proof complete" : r.result === "sorry" ? "Checked: sorry used" : r.result === "errors" ? "Lean reported errors" : "The check did not finish";
  }
  return r.ended_in_words ?? (r.ended === "exited:0" ? "Finished" : r.ended === "timed_out" ? "Stopped: time limit" : r.ended === "cancelled" ? "Stopped by you" : r.ended === "output_limit" ? "Stopped: too much output" : `Ended (${r.ended})`);
}

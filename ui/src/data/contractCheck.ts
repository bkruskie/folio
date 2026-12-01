// Compile-time guard: this file uses the generated contract types the way the UI client will.
// If a field is renamed or removed in the Rust `csm` crate, regenerating contracts breaks this build.
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { EventEnvelope } from "../contracts/EventEnvelope";
import type { ErrorEnvelope } from "../contracts/ErrorEnvelope";
import type { Actor } from "../contracts/Actor";
import type { Target } from "../contracts/Target";
import { newId, uuidv7 } from "./ids.ts";

export function describeActor(a: Actor): string {
  switch (a.type) {
    case "user": return "You";
    case "system": return "Folio";
    case "assistant": return "Assistant";
  }
}

export function makeCommand(
  commandType: string,
  projectId: string | null,
  payload: unknown,
  target: Target | null = null,
): CommandEnvelope {
  return {
    contract_version: "1.0",
    command_id: newId("cmd"),
    command_type: commandType,
    project_id: projectId,
    target,
    idempotency_key: null,
    correlation_id: uuidv7(),
    payload,
  };
}

export const isScopeError = (e: ErrorEnvelope): boolean => e.code === "AUTH_SCOPE_MISMATCH";
export const eventKey = (e: EventEnvelope): string => e.event_id;

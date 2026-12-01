// Connection to the trusted core. Inside the Tauri desktop shell the core is reachable over IPC;
// in a plain browser (development preview, tests) it is not, and the UI must say so rather than
// invent data (Stage 2: "Do not fabricate backend responses").
export type CoreStatus =
  | { kind: "connected" }
  | { kind: "unavailable"; reason: string };

export function detectCore(): CoreStatus {
  const w = globalThis as unknown as { __TAURI_INTERNALS__?: unknown };
  if (w.__TAURI_INTERNALS__) return { kind: "connected" };
  return { kind: "unavailable", reason: "Browser preview: the Folio core is not running here." };
}

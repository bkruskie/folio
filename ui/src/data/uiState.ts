// Restart restore (T2.6): window layout and per-project view state.
//
// This is presentation state that belongs to this window, not canonical records, so it lives in
// the web view's own storage rather than going through the core (and the audit log). Everything
// read back is validated; anything missing or malformed falls back to defaults. Storage may be
// unavailable (private mode, tests): every access is guarded and the app works without it.

const LAYOUT_KEY = "bp.layout.v1";
const PROJECT_PREFIX = "bp.project.v1.";

export interface Layout {
  env: string;
  sidebarW: number;
  detailsW: number;
  detailsOpen: boolean;
  consoleOpen: boolean;
  /** Height of the open console's body, in pixels. */
  consoleH?: number;
  /** The project to reopen at start-up, if it still exists and is active. */
  lastProjectId: string | null;
}

/** Per-project view state that must not leak into another project. */
export interface ProjectViewState {
  /** Unsent assistant draft for this project. */
  draft: string;
  /** Activity filter on the project overview. */
  activityFilter: string;
}

const emptyProjectState: ProjectViewState = { draft: "", activityFilter: "" };

function read(key: string): unknown {
  try {
    const raw = globalThis.localStorage?.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

function write(key: string, value: unknown): void {
  try {
    globalThis.localStorage?.setItem(key, JSON.stringify(value));
  } catch {
    /* storage full or unavailable: restore is a convenience, never required */
  }
}

const num = (v: unknown, lo: number, hi: number) =>
  typeof v === "number" && Number.isFinite(v) ? Math.min(hi, Math.max(lo, Math.round(v))) : undefined;
const bool = (v: unknown) => (typeof v === "boolean" ? v : undefined);
const str = (v: unknown, max: number) => (typeof v === "string" && v.length <= max ? v : undefined);

export function loadLayout(validEnvs: readonly string[]): Partial<Layout> {
  const v = read(LAYOUT_KEY);
  if (!v || typeof v !== "object") return {};
  const o = v as Record<string, unknown>;
  const out: Partial<Layout> = {};
  const env = str(o.env, 32);
  if (env && validEnvs.includes(env)) out.env = env;
  const sw = num(o.sidebarW, 200, 420);
  if (sw !== undefined) out.sidebarW = sw;
  const dw = num(o.detailsW, 240, 480);
  if (dw !== undefined) out.detailsW = dw;
  const d = bool(o.detailsOpen);
  if (d !== undefined) out.detailsOpen = d;
  const c = bool(o.consoleOpen);
  if (c !== undefined) out.consoleOpen = c;
  const ch = num(o.consoleH, 160, 900);
  if (ch !== undefined) out.consoleH = ch;
  const p = str(o.lastProjectId, 64);
  if (p && /^prj_[0-9a-f]{32}$/.test(p)) out.lastProjectId = p;
  else if (o.lastProjectId === null) out.lastProjectId = null;
  return out;
}

export function saveLayout(l: Layout): void {
  write(LAYOUT_KEY, l);
}

export function loadProjectState(projectId: string): ProjectViewState {
  const v = read(PROJECT_PREFIX + projectId);
  if (!v || typeof v !== "object") return { ...emptyProjectState };
  const o = v as Record<string, unknown>;
  return {
    draft: str(o.draft, 20_000) ?? "",
    activityFilter: str(o.activityFilter, 200) ?? "",
  };
}

export function saveProjectState(projectId: string, s: ProjectViewState): void {
  write(PROJECT_PREFIX + projectId, s);
}

/** Called when a project is deleted, so nothing of it lingers in this window. */
export function forgetProject(projectId: string): void {
  try {
    globalThis.localStorage?.removeItem(PROJECT_PREFIX + projectId);
  } catch {
    /* ignore */
  }
}

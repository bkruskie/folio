// Insight (ADR-0071): statistics per person, the overview an instructor sees first, and the
// class review of a folder of `.folio` submissions. The figures are the core's, counted from the
// record; this file only carries them. Folders are chosen in the system's dialogs; the window
// gets file names, never paths.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export type Origin = "typed" | "pasted" | "imported" | "quoted" | "ai_accepted" | "ai_revised" | "folio_tool"
  | "copied_within" | "restored" | "mixed" | "unclassified";
export const ORIGINS: Origin[] = ["typed", "pasted", "imported", "quoted", "ai_accepted", "ai_revised", "folio_tool", "copied_within", "restored", "mixed", "unclassified"];
export type ActivityKind = "writing" | "reading" | "research" | "ai" | "comments" | "code";
export const ACTIVITY_KINDS: ActivityKind[] = ["writing", "reading", "research", "ai", "comments", "code"];

export interface OriginEntry {
  document_id: string; segment_id: string; revision: number; at: number | null; person: string;
  origin: Origin; chars: number; sample: string;
}
export interface OriginSlice { origin: Origin; chars: number; entries: OriginEntry[]; more: number }
export interface ActivityDay { day: number; kind: ActivityKind; events: number }
export interface PasteEvent {
  at: number; kind: "pasted" | "quoted" | "copied_within" | "combined" | "file_imported";
  document_id: string | null; segment_id: string | null; revision: number | null; record_id: string | null;
  label: string | null; inserted: number;
}
export interface ColourCount { colour: string; count: number }
export interface ReadingMoment {
  at: number; action: "opened" | "page_viewed" | "highlighted" | "noted" | "evidence_taken";
  asset_id: string | null; source_id: string | null; record_id: string | null; label: string;
  page: number | null; colour: string | null; evidence_kind: string | null;
}
export interface ReadingStats {
  sources_opened: number; times_opened: number; pages_viewed: number; highlights: ColourCount[];
  highlights_removed: number; notes: number; evidence: ColourCount[]; moments: ReadingMoment[]; more: number;
}
export interface PersonStats {
  key: string; name: string; fingerprint: string | null; origins: OriginSlice[]; chars: number;
  activity: ActivityDay[]; pastes: PasteEvent[]; pastes_more: number; reading: ReadingStats;
}
export interface AiPassage {
  document_id: string; segment_id: string; revision: number; at: number; person: string;
  suggestion_id: string | null; inserted: number; kept: number; outcome: "kept" | "changed" | "removed";
}
export interface Statistics {
  people: PersonStats[]; group: boolean; total_chars: number; ai_passages: AiPassage[];
  notes: { code: string; n: number }[]; events: number;
}
export interface RecordEntry {
  n: number; at: number; event_type: string; record_id: string | null; document_id: string | null;
  segment_id: string | null; asset_id: string | null;
}

export interface Finding {
  kind: string; problem: boolean; message: string; record_id: string | null; document_id: string | null;
  segment_id: string | null; start: number | null; end: number | null;
}
export interface CheckSummary {
  check: "citations" | "writing" | "originality" | "accessibility"; ran: boolean; open: number;
  findings: Finding[]; more: number; figures: [string, number][];
}
/** A member who continued under a new key no one could confirm (ADR-0069, `group.key_breaks`). */
export interface KeyBreak { id: string; person_id: string; name: string; new_person_id: string; old_fingerprint: string; new_fingerprint: string; reason: string; at: number; events_before: number; words: string }
export interface Checkpoint { at: number; fingerprint: string; events: number; note: string | null; still_in_record: boolean }
export interface Overview {
  papers: { id: string; name: string; title: string; author: string; style: string; words: number; revision: number }[];
  record: {
    events: number; fingerprint: string; intact: boolean; broken_at: number | null; data_agrees: boolean;
    data_problems: string[]; data_problem_count: number; papers_not_covered: number; checkpoints: Checkpoint[];
    combinations_checked: number; combination_problem: string | null; key_breaks: KeyBreak[];
  };
  checks: CheckSummary[];
  ai: {
    sessions: number; exchanges: number; models: { model: string; version: string; backend: string; sessions: number }[];
    inference_ms: number | null; tokens_in: number | null; tokens_out: number | null; suggestions_made: number;
    accepted: number; partly_accepted: number; modified: number; rejected: number; undecided: number;
    deleted_sessions: number; help: [string, number][]; passages: AiPassage[];
  };
  handoffs: {
    group: boolean; members: { name: string; fingerprint: string; role: string; departed: boolean }[];
    handoffs: { at: number; from: string; to: string; note: string; events_before: number; signature_ok: boolean; received: [string, number][] }[];
    key_changes: { at: number; name: string; kind: string; signed_by_old_key: boolean; confirmed_by: string | null }[];
    combinations: [number, string][]; unresolved: string[]; key_breaks: KeyBreak[];
  };
}

export type ClassStatus = "intact" | "not_covered" | "disagrees" | "altered" | "sealed" | "newer" | "unreadable";
export interface ClassRow {
  index: number; file_name: string; status: ClassStatus; status_detail: string | null; project_name: string;
  people: string[]; group: boolean; paper_title: string; author: string; papers: number; words: number; style: string;
  events: number; fingerprint: string; exported_at: number; checkpoints: number; checkpoints_continued: number;
  citations_open: number | null; writing_open: number | null; originality_open: number | null; accessibility_open: number | null;
  ai_sessions: number; ai_passages: number; exports: number; submitted: string[];
}
export interface ClassList {
  folder: string; running: boolean; done: number; total: number; rows: ClassRow[];
  submitted_folder: string | null; submitted_files: number;
}
export interface ClassProgress { running: boolean; done: number; total: number; folder?: string; summary?: string; cancelled?: boolean }
export interface ClassAnchor { index: number; found_at: number | null; events: number; well_formed: boolean }
export type SubmittedMatched = { ok: true; files: number; matched: number } | { ok: false; summary: string };

export interface InsightApi {
  statistics(): Promise<Statistics>;
  overview(): Promise<Overview>;
  entries(person: string, kind: ActivityKind, day: number | null): Promise<{ entries: RecordEntry[]; more: number }>;
  classList(): Promise<ClassList>;
  classAnchor(index: number, fingerprint: string): Promise<ClassAnchor>;
  /** Desktop only: the system's folder dialogs and the class review's progress. */
  reviewSeveral?: () => Promise<void>;
  cancel?: () => Promise<void>;
  closeClass?: () => Promise<void>;
  matchSubmitted?: () => Promise<void>;
  openRow?: (index: number) => Promise<void>;
  onProgress?: (cb: (p: ClassProgress) => void) => Subscription;
  onSubmitted?: (cb: (r: SubmittedMatched) => void) => Subscription;
}

function listenTo<T>(event: string, cb: (p: T) => void): Subscription {
  let stop: (() => void) | null = null;
  let cancelled = false;
  const ready = listen<T>(event, (e) => cb(e.payload)).then((unlisten) => {
    if (cancelled) unlisten();
    else stop = unlisten;
  });
  return subscription(() => { cancelled = true; stop?.(); }, ready);
}

/** The queries go through the transport; the dialogs, on the desktop, through Tauri. */
export function insightFrom(t: CoreTransport, desktop: boolean): InsightApi {
  const api: InsightApi = {
    statistics: () => t.query("insight.statistics") as Promise<Statistics>,
    overview: () => t.query("insight.overview") as Promise<Overview>,
    entries: (person, kind, day) => t.query("insight.entries", { person, kind, day }) as Promise<{ entries: RecordEntry[]; more: number }>,
    classList: () => t.query("class.list") as Promise<ClassList>,
    classAnchor: (index, fingerprint) => t.query("class.anchor", { index, fingerprint }) as Promise<ClassAnchor>,
  };
  if (!desktop) return api;
  return {
    ...api,
    reviewSeveral: () => invoke<void>("class_review_dialog"),
    cancel: () => invoke<void>("class_review_cancel"),
    closeClass: () => invoke<void>("class_review_close"),
    matchSubmitted: () => invoke<void>("class_submitted_dialog"),
    openRow: (index) => invoke<void>("class_review_open", { index }),
    onProgress: (cb) => listenTo<ClassProgress>("class://progress", cb),
    onSubmitted: (cb) => listenTo<SubmittedMatched>("class://submitted", cb),
  };
}

/** Rows read from a CSV of checkpoints: `name or file, fingerprint` per line (a header line, quotes
 *  and semicolons are accepted). Lines without a 64-character fingerprint are skipped and counted. */
export function parseCheckpointCsv(text: string): { rows: { key: string; fingerprint: string }[]; skipped: number } {
  const rows: { key: string; fingerprint: string }[] = [];
  let skipped = 0;
  let first = true;
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    const header = first;
    first = false;
    const cells = line.split(/[,;\t]/).map((c) => c.trim().replace(/^"(.*)"$/, "$1").trim());
    const fp = cells.map((c) => c.replace(/\s+/g, "").toLowerCase()).find((c) => /^[0-9a-f]{64}$/.test(c));
    const key = cells.find((c) => !/^[0-9a-f\s]{64,}$/i.test(c) && c !== "") ?? "";
    if (!fp || !key) { if (!header) skipped += 1; continue; }
    rows.push({ key, fingerprint: fp });
  }
  // A header line has no fingerprint: skipped, but not worth reporting.
  return { rows, skipped };
}

/** Which row a CSV key names: the file name (with or without `.folio`), a member's name, the
 *  paper's author or the project's name, case and spacing ignored. */
export function rowFor(rows: ClassRow[], key: string): ClassRow | undefined {
  const k = key.trim().toLowerCase().replace(/\s+/g, " ");
  const n = (s: string) => s.trim().toLowerCase().replace(/\s+/g, " ");
  return rows.find((r) => n(r.file_name) === k || n(r.file_name.replace(/\.folio$/i, "")) === k)
    ?? rows.find((r) => r.people.some((p) => n(p) === k) || (r.author && n(r.author) === k) || n(r.project_name) === k);
}

let current: InsightApi | null = null;
/** Set once at start-up (main.tsx), or by a test. */
export function setInsight(api: InsightApi | null): void { current = api; }
export function insightApi(): InsightApi | null { return current; }

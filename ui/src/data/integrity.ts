// Checkpoints for instructors and checking a submitted file (security audit 2026-12, O3/O4).
// A checkpoint is the record's fingerprint now, recorded as `record.checkpointed`; the
// instructor keeps it and later checks, in review mode, that the project still continues from
// it. A submitted file is hashed in the desktop shell (the window never sees its path) and
// compared with the exports the record holds.
import { makeCommand } from "./contractCheck.ts";
import type { CoreTransport, Subscription } from "./transport.ts";

export interface CheckpointMade { fingerprint: string; events: number; note: string | null }
export interface Checkpoint { at: number; fingerprint: string; events: number; note: string | null; still_in_record: boolean }
export interface ExportMatch {
  at: number; document_id: string; paper: string | null; format: string; file_name: string;
  revision: number | null; words: number | null; before_any_break: boolean;
}
export interface SubmittedCheck { file_name: string; bytes: number; sha256: string; matches: ExportMatch[]; exports_recorded: number }
export type SubmittedResult = { ok: true; check: SubmittedCheck } | { ok: false; summary: string };

export interface IntegrityApi {
  /** Record a checkpoint now (not in review mode). */
  checkpoint(projectId: string, note?: string): Promise<CheckpointMade>;
  /** Checkpoints the record holds, oldest first. */
  checkpoints(): Promise<Checkpoint[]>;
  /** Open the system's open dialog and compare the chosen file with recorded exports (desktop). */
  checkSubmittedFile?: () => Promise<void>;
  onSubmittedChecked?: (cb: (r: SubmittedResult) => void) => Subscription;
}

export function integrityFrom(t: CoreTransport): IntegrityApi {
  return {
    checkpoint: (projectId, note) =>
      t.execute(makeCommand("record.checkpoint", projectId, note ? { note } : {})) as Promise<CheckpointMade>,
    checkpoints: () => t.query("record.checkpoints"),
    ...(t.checkSubmittedFileDialog ? { checkSubmittedFile: t.checkSubmittedFileDialog.bind(t) } : {}),
    ...(t.onSubmittedChecked ? { onSubmittedChecked: t.onSubmittedChecked.bind(t) } : {}),
  };
}

/** A fingerprint in groups of four, easier to read aloud and to compare by eye. */
export function grouped(fp: string): string {
  return fp.replace(/(.{4})(?=.)/g, "$1 ");
}

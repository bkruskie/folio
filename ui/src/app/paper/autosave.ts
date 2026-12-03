// Autosave that tells the truth: "Saved" only after the core has accepted the save, "Saving…"
// while one is in flight, "Not saved" whenever there are changes the core has not accepted
// (waiting for a pause, refused, or failed). A change made during a save is saved after it.

import { registerSaver } from "../closeGuard.ts";
import { t, useT } from "../../i18n/index.ts";

export type SaveState =
  | { kind: "saved" }
  | { kind: "pending" }
  | { kind: "saving" }
  | { kind: "failed"; reason: string; conflict: boolean };

export function saveLabel(s: SaveState): string {
  switch (s.kind) {
    case "saved": return t("data.saved");
    case "saving": return t("data.saving");
    case "pending": return t("data.notSavedYet");
    case "failed": return s.conflict ? t("data.notSavedThisPaperChanged") : `Not saved: ${s.reason}`;
  }
}

export class Autosaver {
  private timer: ReturnType<typeof setTimeout> | null = null;
  private inFlight: Promise<void> | null = null;
  private dirty = false;
  private state: SaveState = { kind: "saved" };

  private readonly save: () => Promise<void>;
  private readonly onState: (s: SaveState) => void;
  private readonly delayMs: number;

  private readonly handle: { unsaved: () => boolean; flush: () => Promise<void> };
  private unregister: () => void;

  constructor(save: () => Promise<void>, onState: (s: SaveState) => void, delayMs = 1200) {
    this.save = save;
    this.onState = onState;
    this.delayMs = delayMs;
    // Closing or hiding the window saves what is waiting (closeGuard.ts).
    this.handle = { unsaved: () => this.dirty || this.inFlight !== null, flush: () => this.flush() };
    this.unregister = registerSaver(this.handle);
  }

  get current(): SaveState { return this.state; }

  /** The paper changed: save after a pause in typing. */
  changed() {
    this.dirty = true;
    this.unregister = registerSaver(this.handle);
    // A paper that changed elsewhere is not retried: the student decides what to keep.
    if (this.state.kind === "failed" && this.state.conflict) return;
    if (this.state.kind !== "saving") this.set({ kind: "pending" });
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => { this.timer = null; void this.flush(); }, this.delayMs);
  }

  /** Save now (e.g. before switching papers). Resolves when nothing unsaved is left or a save failed. */
  async flush(): Promise<void> {
    if (this.timer) { clearTimeout(this.timer); this.timer = null; }
    if (this.inFlight) { await this.inFlight; if (this.state.kind === "failed") return; }
    if (!this.dirty) return;
    this.dirty = false;
    this.set({ kind: "saving" });
    this.inFlight = this.save().then(
      () => { this.set(this.dirty ? { kind: "pending" } : { kind: "saved" }); },
      (e: unknown) => {
        this.dirty = true;
        const env = e as { code?: string; summary?: string } | null;
        this.set({ kind: "failed", reason: env?.summary ?? t("data.folioCouldNotSave"), conflict: env?.code === "CONFLICT_STALE_REVISION" });
      },
    ).finally(() => { this.inFlight = null; });
    await this.inFlight;
  }

  dispose() { if (this.timer) clearTimeout(this.timer); this.unregister(); }

  private set(s: SaveState) { this.state = s; this.onState(s); }
}

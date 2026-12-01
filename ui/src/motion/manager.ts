// Central motion manager (T1.10). The only code in Folio that starts animations.
//
// Rules enforced here (Stage 2 Motion tab):
//   * no looping animation, ever (iterations is always 1);
//   * one focal motion at a time: a new focal motion jumps the previous one to its end state;
//   * at most 8 supporting motions at once; beyond that, changes apply instantly;
//   * hidden documents animate nothing;
//   * Full / Reduced / Off preference, following the OS setting by default;
//   * adaptive step-down: if frame times degrade (p95 > 16.7 ms for 2 s), Full behaves as Reduced
//     until frames recover, and listeners are told so the status bar can say why.
import { motionCatalog, type MotionId } from "./catalog.ts";
import { easings, motionDurations } from "../tokens/tokens.ts";

export type MotionPreference = "system" | "full" | "reduced" | "off";
export type EffectiveMotion = "full" | "reduced" | "off";

export interface AnimatableTarget {
  animate(keyframes: Keyframe[], options: KeyframeAnimationOptions): Animation;
}

interface Env {
  prefersReducedMotion(): boolean;
  documentHidden(): boolean;
}

const browserEnv: Env = {
  prefersReducedMotion: () =>
    typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches,
  documentHidden: () => typeof document !== "undefined" && document.visibilityState === "hidden",
};

export const MAX_SUPPORTING = 8;
const FRAME_BUDGET_MS = 16.7;
const STEP_DOWN_WINDOW_MS = 2000;

export class MotionManager {
  private preference: MotionPreference = "system";
  private steppedDown = false;
  private focal: Animation | null = null;
  private supporting = new Set<Animation>();
  private frames: Array<{ t: number; ms: number }> = [];
  private degradedSince: number | null = null;
  private recoveredSince: number | null = null;
  private listeners = new Set<(steppedDown: boolean) => void>();
  private coalesceTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private readonly env: Env;

  constructor(env: Env = browserEnv) {
    this.env = env;
  }

  setPreference(p: MotionPreference): void {
    this.preference = p;
  }

  effective(): EffectiveMotion {
    const base: EffectiveMotion =
      this.preference === "off"
        ? "off"
        : this.preference === "reduced" || (this.preference === "system" && this.env.prefersReducedMotion())
          ? "reduced"
          : "full";
    return base === "full" && this.steppedDown ? "reduced" : base;
  }

  /**
   * Play a catalogued motion on `target`. Returns the Animation, or null when the change is
   * applied instantly (Off, hidden document, over the concurrency cap, or no reduced variant).
   * The caller must already have applied the final state: animations only illustrate a change
   * that has happened, they never carry it.
   */
  play(target: AnimatableTarget, id: MotionId): Animation | null {
    const spec = motionCatalog[id];
    const mode = this.effective();
    if (mode === "off" || this.env.documentHidden()) return null;
    // No animation support (old WebView, test DOM): the change has already been applied; skip.
    if (typeof target.animate !== "function") return null;

    let keyframes: Keyframe[];
    let duration: number;
    if (mode === "reduced") {
      if (!spec.reduced) return null;
      keyframes = [...spec.reduced];
      duration = 100;
    } else {
      keyframes = [...spec.keyframes];
      const [enter, exit] = motionDurations[spec.duration];
      duration = "exit" in spec && spec.exit ? exit : enter;
    }
    if (duration === 0) return null;

    if (spec.tier === "focal") {
      this.focal?.finish();
    } else if (this.supporting.size >= MAX_SUPPORTING) {
      return null;
    }
    const anim = target.animate(keyframes, {
      duration,
      easing: easings[spec.easing],
      iterations: 1,
      fill: "none",
    });
    if (spec.tier === "focal") {
      this.focal = anim;
      anim.finished.then(() => { if (this.focal === anim) this.focal = null; }, () => { if (this.focal === anim) this.focal = null; });
    } else {
      this.supporting.add(anim);
      const done = () => this.supporting.delete(anim);
      anim.finished.then(done, done);
    }
    return anim;
  }

  /** Coalesce bursts of events (e.g. three steps finishing at once) into one call per window. */
  coalesce(key: string, fn: () => void, windowMs = 100): void {
    const prev = this.coalesceTimers.get(key);
    if (prev) clearTimeout(prev);
    this.coalesceTimers.set(key, setTimeout(() => { this.coalesceTimers.delete(key); fn(); }, windowMs));
  }

  /** Feed a frame duration sample (from requestAnimationFrame timing). */
  recordFrame(now: number, frameMs: number): void {
    this.frames.push({ t: now, ms: frameMs });
    while (this.frames.length && this.frames[0]!.t < now - STEP_DOWN_WINDOW_MS) this.frames.shift();
    const sorted = this.frames.map((f) => f.ms).sort((a, b) => a - b);
    const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? 0;
    const degraded = p95 > FRAME_BUDGET_MS;
    if (degraded) {
      this.recoveredSince = null;
      this.degradedSince ??= now;
      if (!this.steppedDown && now - this.degradedSince >= STEP_DOWN_WINDOW_MS) this.setSteppedDown(true);
    } else {
      this.degradedSince = null;
      this.recoveredSince ??= now;
      if (this.steppedDown && now - this.recoveredSince >= STEP_DOWN_WINDOW_MS) this.setSteppedDown(false);
    }
  }

  onStepDownChange(fn: (steppedDown: boolean) => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  get isSteppedDown(): boolean {
    return this.steppedDown;
  }

  get activeCount(): { focal: number; supporting: number } {
    return { focal: this.focal ? 1 : 0, supporting: this.supporting.size };
  }

  private setSteppedDown(v: boolean): void {
    this.steppedDown = v;
    for (const l of this.listeners) l(v);
  }
}

/** The app-wide instance. */
export const motion = new MotionManager();

import { describe, expect, test, vi } from "vitest";
import { ALLOWED_PROPERTIES, motionCatalog, type MotionId } from "./catalog.ts";
import { MAX_SUPPORTING, MotionManager, type AnimatableTarget } from "./manager.ts";

type Call = { keyframes: Keyframe[]; options: KeyframeAnimationOptions; anim: FakeAnimation };

class FakeAnimation {
  finishedFlag = false;
  private resolve!: () => void;
  finished = new Promise<void>((r) => { this.resolve = r; });
  finish() { this.finishedFlag = true; this.resolve(); }
}

function target() {
  const calls: Call[] = [];
  return {
    calls,
    animate(keyframes: Keyframe[], options: KeyframeAnimationOptions) {
      const anim = new FakeAnimation();
      calls.push({ keyframes, options, anim });
      return anim as unknown as Animation;
    },
  };
}

function manager(opts: { reduced?: boolean; hidden?: boolean } = {}) {
  return new MotionManager({ prefersReducedMotion: () => !!opts.reduced, documentHidden: () => !!opts.hidden });
}

describe("catalog", () => {
  test("every motion uses only composited properties and is never infinite", () => {
    for (const [id, spec] of Object.entries(motionCatalog)) {
      for (const kf of [...spec.keyframes, ...(spec.reduced ?? [])]) {
        for (const prop of Object.keys(kf)) expect(ALLOWED_PROPERTIES.has(prop), `${id}: ${prop}`).toBe(true);
      }
    }
  });
});

describe("MotionManager", () => {
  test("full mode plays with token duration, easing and exactly one iteration", () => {
    const m = manager();
    const t = target();
    m.play(t, "overlay.enter");
    expect(t.calls[0]!.options).toMatchObject({ duration: 320, iterations: 1 });
    expect(String(t.calls[0]!.options.easing)).toContain("cubic-bezier");
  });

  test("exit motions use the shorter exit duration", () => {
    const t = target();
    manager().play(t, "card.resolve");
    expect(t.calls[0]!.options.duration).toBe(150);
  });

  test("off mode and hidden documents animate nothing", () => {
    const off = manager();
    off.setPreference("off");
    const t = target();
    expect(off.play(t, "overlay.enter")).toBeNull();
    expect(manager({ hidden: true }).play(t, "overlay.enter")).toBeNull();
    expect(t.calls).toHaveLength(0);
  });

  test("reduced mode (OS setting) uses opacity-only crossfades of 100 ms or instant change", () => {
    const m = manager({ reduced: true });
    const t = target();
    m.play(t, "overlay.enter");
    expect(t.calls[0]!.options.duration).toBe(100);
    expect(t.calls[0]!.keyframes.every((k) => Object.keys(k).every((p) => p === "opacity"))).toBe(true);
    expect(m.play(t, "node.appear")).toBeNull(); // no reduced variant: instant
    m.setPreference("full");
    expect(m.effective()).toBe("full"); // explicit preference overrides the OS
  });

  test("a new focal motion jumps the previous focal motion to its end", () => {
    const m = manager();
    const t = target();
    m.play(t, "overlay.enter");
    m.play(t, "env.switch");
    expect(t.calls[0]!.anim.finishedFlag).toBe(true);
    expect(t.calls[1]!.anim.finishedFlag).toBe(false);
  });

  test("supporting motions are capped; extra changes apply instantly", () => {
    const m = manager();
    const t = target();
    const results = Array.from({ length: MAX_SUPPORTING + 3 }, () => m.play(t, "list.insert"));
    expect(results.filter(Boolean)).toHaveLength(MAX_SUPPORTING);
    expect(t.calls).toHaveLength(MAX_SUPPORTING);
  });

  test("adaptive step-down after 2 s of slow frames, recovery after 2 s of good frames", () => {
    const m = manager();
    const changes: boolean[] = [];
    m.onStepDownChange((v) => changes.push(v));
    for (let t = 0; t <= 2100; t += 50) m.recordFrame(t, 30);
    expect(m.isSteppedDown).toBe(true);
    expect(m.effective()).toBe("reduced");
    for (let t = 2150; t <= 6500; t += 16) m.recordFrame(t, 8);
    expect(m.isSteppedDown).toBe(false);
    expect(changes).toEqual([true, false]);
  });

  test("coalesce runs one callback per burst", async () => {
    vi.useFakeTimers();
    const m = manager();
    const fn = vi.fn();
    m.coalesce("stage", fn);
    m.coalesce("stage", fn);
    m.coalesce("stage", fn);
    vi.advanceTimersByTime(120);
    expect(fn).toHaveBeenCalledTimes(1);
    vi.useRealTimers();
  });

  test("every catalogued id can be played", () => {
    const m = manager();
    for (const id of Object.keys(motionCatalog) as MotionId[]) {
      const t = target();
      m.play(t, id);
      for (const c of t.calls) expect(c.options.iterations).toBe(1);
      m.setPreference("full");
    }
  });
});

test("targets without animation support get an instant change instead of an error", () => {
  const m = new MotionManager({ prefersReducedMotion: () => false, documentHidden: () => false });
  expect(m.play({} as unknown as AnimatableTarget, "overlay.enter")).toBeNull();
});

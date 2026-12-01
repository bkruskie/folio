// Motion catalog (Stage 2 Motion tab). Every animation in Folio has an ID here; components
// never declare their own durations, easings or keyframes.
import type { Easing, MotionDuration } from "../tokens/tokens.ts";

export type Tier = "focal" | "supporting";

export interface MotionSpec {
  tier: Tier;
  duration: MotionDuration;
  easing: Easing;
  /** Full motion. Only transform, opacity and stroke-dashoffset are permitted. */
  keyframes: Keyframe[];
  /** Reduced motion: opacity-only crossfade (<= 100 ms), or null for an instant change. */
  reduced: Keyframe[] | null;
  /** Exits use the token's shorter exit duration. */
  exit?: boolean;
}

const fadeIn: Keyframe[] = [{ opacity: 0 }, { opacity: 1 }];

export const motionCatalog = {
  // Interface transitions
  "panel.slide": { tier: "supporting", duration: "standard", easing: "move", keyframes: [{ opacity: 0, transform: "translateX(-8px)" }, { opacity: 1, transform: "none" }], reduced: null },
  "env.switch": { tier: "focal", duration: "standard", easing: "enter", keyframes: [{ opacity: 0, transform: "translateY(8px)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "tab.switch": { tier: "supporting", duration: "quick", easing: "move", keyframes: [{ transform: "scaleX(0.6)" }, { transform: "scaleX(1)" }], reduced: null },
  "overlay.enter": { tier: "focal", duration: "deliberate", easing: "enter", keyframes: [{ opacity: 0, transform: "scale(0.98)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "menu.enter": { tier: "supporting", duration: "quick", easing: "enter", keyframes: [{ opacity: 0, transform: "translateY(-4px)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "drawer.enter": { tier: "focal", duration: "deliberate", easing: "enter", keyframes: [{ transform: "translateX(-100%)" }, { transform: "none" }], reduced: fadeIn },
  "drawer.enter.end": { tier: "focal", duration: "deliberate", easing: "enter", keyframes: [{ transform: "translateX(100%)" }, { transform: "none" }], reduced: fadeIn },
  "toast.enter": { tier: "supporting", duration: "standard", easing: "enter", keyframes: [{ opacity: 0, transform: "translateY(12px)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "list.insert": { tier: "supporting", duration: "standard", easing: "move", keyframes: [{ opacity: 0, transform: "translateY(-4px)" }, { opacity: 1, transform: "none" }], reduced: null },
  "state.change": { tier: "supporting", duration: "quick", easing: "move", keyframes: [{ opacity: 0.4 }, { opacity: 1 }], reduced: null },
  // Equipment (played by motion/watch.ts when the page really changes; never by a component).
  // Both are single short fades with no reduced variant: under Reduced or Off the change is instant.
  "lamp.change": { tier: "supporting", duration: "quick", easing: "move", keyframes: [{ opacity: 0.35 }, { opacity: 1 }], reduced: null },
  "content.appear": { tier: "supporting", duration: "quick", easing: "enter", keyframes: fadeIn, reduced: null },
  "focus.marks": { tier: "supporting", duration: "micro", easing: "enter", keyframes: [{ opacity: 0, transform: "scale(1.06)" }, { opacity: 1, transform: "none" }], reduced: null },
  "highlight.mark": { tier: "supporting", duration: "expressive", easing: "exit", keyframes: [{ opacity: 1 }, { opacity: 0.35 }], reduced: null, exit: true },
  // Operational (always bound to a core event)
  "stage.enter": { tier: "focal", duration: "standard", easing: "enter", keyframes: [{ opacity: 0, transform: "translateY(4px)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "stage.advance": { tier: "focal", duration: "deliberate", easing: "draft", keyframes: [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], reduced: null },
  "activity.tick": { tier: "supporting", duration: "micro", easing: "move", keyframes: [{ opacity: 0.5 }, { opacity: 1 }], reduced: null },
  "approval.attention": { tier: "focal", duration: "deliberate", easing: "enter", keyframes: [{ opacity: 0, transform: "scale(1.15)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "approval.resolve": { tier: "supporting", duration: "standard", easing: "exit", keyframes: [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(0.9)" }], reduced: null, exit: true },
  "task.settle": { tier: "supporting", duration: "standard", easing: "move", keyframes: [{ opacity: 0.6 }, { opacity: 1 }], reduced: null },
  // Model Center: played when the core accepted a load (a real event), never on its own.
  "cartridge.insert": { tier: "focal", duration: "deliberate", easing: "enter", keyframes: [{ opacity: 0, transform: "translateY(-28px)" }, { opacity: 1, transform: "none" }], reduced: fadeIn },
  "card.resolve": { tier: "supporting", duration: "standard", easing: "move", keyframes: [{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scaleY(0.96)" }], reduced: null, exit: true },
  // Graph views (kept for the argument and evidence maps)
  "node.appear": { tier: "supporting", duration: "deliberate", easing: "enter", keyframes: [{ opacity: 0, transform: "scale(0.6)" }, { opacity: 1, transform: "none" }], reduced: null },
  "edge.form": { tier: "supporting", duration: "deliberate", easing: "draft", keyframes: [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], reduced: null },
  "graph.expand": { tier: "focal", duration: "expressive", easing: "enter", keyframes: [{ opacity: 0, transform: "scale(0.85)" }, { opacity: 1, transform: "none" }], reduced: null },
  "trace.draw": { tier: "supporting", duration: "standard", easing: "draft", keyframes: [{ strokeDashoffset: 1 }, { strokeDashoffset: 0 }], reduced: null },
  "theme.crossfade": { tier: "focal", duration: "standard", easing: "move", keyframes: [{ opacity: 0.85 }, { opacity: 1 }], reduced: null },
} as const satisfies Record<string, MotionSpec>;

export type MotionId = keyof typeof motionCatalog;

/** Properties animations may touch (GPU-composited). Checked by tests. */
export const ALLOWED_PROPERTIES = new Set(["opacity", "transform", "strokeDashoffset", "offset", "easing", "composite"]);

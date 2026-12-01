import { useCallback, useRef } from "react";
import type { MotionId } from "./catalog.ts";
import { motion } from "./manager.ts";

/**
 * Attach a catalogued motion to an element. `play()` illustrates a change that has already been
 * applied; it is safe to call when motion is off (it does nothing).
 */
export function useMotion<T extends HTMLElement>(id: MotionId) {
  const ref = useRef<T | null>(null);
  const play = useCallback(() => {
    if (ref.current) motion.play(ref.current, id);
  }, [id]);
  return { ref, play };
}

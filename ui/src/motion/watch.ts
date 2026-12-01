// State-change motion for the equipment look, in one place.
//
// Two things on a Folio screen change because the app's real state changed, in every
// environment: a lamp switches state, and a well's "reading…" line is replaced by what was read.
// Rather than teach every component to animate that, this watcher sees the change in the page
// itself and illustrates it through the motion manager:
//
//   * a lamp whose `data-lamp` changed            -> "lamp.change" on its bulb (one short fade);
//   * a loading line (role="status") inside a well
//     removed, and content added in its place     -> "content.appear" on the new content.
//
// It never starts anything on its own: no change in the page, no motion. The manager's rules
// apply as everywhere (Off and hidden windows animate nothing, Reduced makes these instant, at
// most 8 supporting motions at once), and nothing here delays or blocks interaction, because the
// new state is already on screen when the fade starts.
import { motion, type MotionManager } from "./manager.ts";

/** At most this many new elements fade in for one replaced loading line. */
const MAX_APPEAR = 3;

const isElement = (n: Node): n is Element => n.nodeType === 1;
const holdsStatus = (n: Node): boolean => isElement(n) && (n.getAttribute("role") === "status" || n.querySelector('[role="status"]') !== null);

/** Decide what to play for one batch of page changes. Exported for tests. */
export function motionsFor(records: MutationRecord[]): Array<{ target: Element; id: "lamp.change" | "content.appear" }> {
  const out: Array<{ target: Element; id: "lamp.change" | "content.appear" }> = [];
  const finishedLoading = new Set<Node>();
  const added = new Map<Node, Element[]>();
  for (const r of records) {
    if (r.type === "attributes") {
      const el = r.target as Element;
      const now = el.getAttribute("data-lamp");
      // A lamp that first appears has no old value: that is not a change of state.
      if (r.oldValue !== null && now !== null && now !== r.oldValue) {
        out.push({ target: el.querySelector(".eq-lamp-bulb") ?? el, id: "lamp.change" });
      }
    } else if (r.type === "childList") {
      const parent = r.target;
      if (!isElement(parent) || parent.closest(".eq-well") === null) continue;
      for (const n of r.removedNodes) if (holdsStatus(n)) finishedLoading.add(parent);
      for (const n of r.addedNodes) {
        // Another loading line is not content.
        if (isElement(n) && n.getAttribute("role") !== "status") added.set(parent, [...(added.get(parent) ?? []), n]);
      }
    }
  }
  for (const parent of finishedLoading) {
    for (const el of (added.get(parent) ?? []).filter((e) => e.isConnected).slice(0, MAX_APPEAR)) out.push({ target: el, id: "content.appear" });
  }
  return out;
}

/** Watch `root` and illustrate lamp changes and loaded content. Returns the stop function. */
export function watchStateMotion(root: Node, manager: MotionManager = motion): () => void {
  if (typeof MutationObserver === "undefined") return () => {};
  const observer = new MutationObserver((records) => {
    for (const m of motionsFor(records)) manager.play(m.target as HTMLElement, m.id);
  });
  observer.observe(root, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-lamp"], attributeOldValue: true });
  return () => observer.disconnect();
}

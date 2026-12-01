// State-change motion: a lamp that really changed, and content that really replaced a loading
// line inside a well. Nothing else in the page starts a motion.
import { afterEach, describe, expect, test } from "vitest";
import { motionCatalog } from "./catalog.ts";
import { MotionManager } from "./manager.ts";
import { watchStateMotion } from "./watch.ts";

type Played = { id: string; el: Element };

function rig(html: string, opts: { reduced?: boolean; off?: boolean } = {}) {
  const root = document.createElement("div");
  root.innerHTML = html;
  document.body.append(root);
  const played: Played[] = [];
  const manager = new MotionManager({ prefersReducedMotion: () => !!opts.reduced, documentHidden: () => false });
  if (opts.off) manager.setPreference("off");
  // Record what the real manager decides to animate (it calls element.animate only when it will).
  const arm = (el: Element) => {
    (el as unknown as { animate: unknown }).animate = (keyframes: Keyframe[], options: KeyframeAnimationOptions) => {
      const shape = JSON.stringify(keyframes);
      const id = (["lamp.change", "content.appear"] as const).find((k) => JSON.stringify(motionCatalog[k].keyframes) === shape) ?? "?";
      // One short play, never a loop.
      expect(options).toMatchObject({ duration: 140, iterations: 1 });
      played.push({ id, el });
      return { finished: new Promise(() => {}), finish: () => {} } as unknown as Animation;
    };
  };
  const stop = watchStateMotion(root, manager);
  const flush = () => new Promise<void>((r) => setTimeout(r, 0));
  return { root, played, arm, stop, flush };
}
afterEach(() => { document.body.innerHTML = ""; });

const LAMP = '<span class="eq-lamp" data-lamp="off"><span class="eq-lamp-bulb"></span><span class="eq-lamp-text">Idle</span></span>';

describe("watchStateMotion", () => {
  test("a lamp whose state changes fades once, on its bulb; the same state again does nothing", async () => {
    const r = rig(LAMP);
    const lamp = r.root.querySelector(".eq-lamp")!;
    const bulb = lamp.querySelector(".eq-lamp-bulb")!;
    r.arm(bulb);
    lamp.setAttribute("data-lamp", "ok");
    await r.flush();
    expect(r.played).toEqual([{ id: "lamp.change", el: bulb }]);
    lamp.setAttribute("data-lamp", "ok"); // set again to the same state: not a change
    await r.flush();
    expect(r.played).toHaveLength(1);
  });

  test("a lamp that first appears does not fade: appearing is not a change of state", async () => {
    const r = rig("<div class='host'></div>");
    r.root.querySelector(".host")!.innerHTML = LAMP;
    const bulb = r.root.querySelector(".eq-lamp-bulb")!;
    r.arm(bulb);
    // An element that becomes a lamp (no state before) is the same: nothing changed state.
    const late = document.createElement("span");
    r.arm(late);
    r.root.append(late);
    late.setAttribute("data-lamp", "ok");
    await r.flush();
    expect(r.played).toEqual([]);
  });

  test("content that replaces a well's loading line fades in; the loading line itself and other wells do not", async () => {
    const r = rig('<section class="eq-well"><div class="body"><p role="status">Reading…</p></div></section><section class="eq-well other"><ul><li>a</li></ul></section>');
    const body = r.root.querySelector(".body")!;
    const list = document.createElement("ul");
    r.arm(list);
    const extra = document.createElement("li");
    r.arm(extra);
    body.querySelector("p")!.remove();
    body.append(list);
    // A list growing in another well is ordinary content, not "loaded".
    r.root.querySelector(".other ul")!.append(extra);
    await r.flush();
    expect(r.played).toEqual([{ id: "content.appear", el: list }]);
  });

  test("one loading line replaced by another is still loading: nothing fades", async () => {
    const r = rig('<section class="eq-well"><p role="status">Reading…</p></section>');
    const well = r.root.querySelector(".eq-well")!;
    const next = document.createElement("p");
    next.setAttribute("role", "status");
    r.arm(next);
    well.querySelector("p")!.remove();
    well.append(next);
    await r.flush();
    expect(r.played).toEqual([]);
  });

  test("outside a well, replacing a status line starts nothing", async () => {
    const r = rig('<div class="plain"><p role="status">Reading…</p></div>');
    const plain = r.root.querySelector(".plain")!;
    const div = document.createElement("div");
    r.arm(div);
    plain.querySelector("p")!.remove();
    plain.append(div);
    await r.flush();
    expect(r.played).toEqual([]);
  });

  test("at most three new elements fade for one loaded well", async () => {
    const r = rig('<section class="eq-well"><p role="status">Reading…</p></section>');
    const well = r.root.querySelector(".eq-well")!;
    well.querySelector("p")!.remove();
    for (let i = 0; i < 5; i++) { const d = document.createElement("div"); r.arm(d); well.append(d); }
    await r.flush();
    expect(r.played).toHaveLength(3);
  });

  test.each([["Reduced", { reduced: true }], ["Off", { off: true }]] as const)("under %s motion both changes are instant", async (_name, opts) => {
    const r = rig(`${LAMP}<section class="eq-well"><p role="status">Reading…</p></section>`, opts);
    const lamp = r.root.querySelector(".eq-lamp")!;
    r.arm(lamp.querySelector(".eq-lamp-bulb")!);
    lamp.setAttribute("data-lamp", "danger");
    const well = r.root.querySelector(".eq-well")!;
    const div = document.createElement("div");
    r.arm(div);
    well.querySelector("p")!.remove();
    well.append(div);
    await r.flush();
    expect(r.played).toEqual([]);
    // The change itself is already in the page: motion never carries state.
    expect(lamp.getAttribute("data-lamp")).toBe("danger");
    expect(div.isConnected).toBe(true);
  });

  test("after stop, nothing is watched", async () => {
    const r = rig(LAMP);
    const lamp = r.root.querySelector(".eq-lamp")!;
    r.arm(lamp.querySelector(".eq-lamp-bulb")!);
    r.stop();
    lamp.setAttribute("data-lamp", "warn");
    await r.flush();
    expect(r.played).toEqual([]);
  });

  test("the two motions are single short fades with no reduced variant", () => {
    for (const id of ["lamp.change", "content.appear"] as const) {
      const s = motionCatalog[id];
      expect(s.tier).toBe("supporting");
      expect(s.duration).toBe("quick");
      expect(s.reduced).toBeNull();
      expect(s.keyframes.every((k) => Object.keys(k).every((p) => p === "opacity"))).toBe(true);
    }
  });
});

import { test } from "node:test";
import assert from "node:assert/strict";
import {
  scrollPlan, coveredHeight, pageSlices, assignText, isVisible, slicePieces, canvasScale, PAGE_ASPECT, MAX_CANVAS_SIDE,
} from "../lib/stitch.js";

test("the scroll plan covers the page once, clamping the last shot", () => {
  assert.deepEqual(scrollPlan(2500, 1000), [
    { y: 0, cropTop: 0 },
    { y: 1000, cropTop: 0 },
    { y: 1500, cropTop: 500 },
  ]);
  assert.deepEqual(scrollPlan(600, 1000), [{ y: 0, cropTop: 0 }], "a short page is one shot");
  assert.equal(scrollPlan(100000, 1000, 5).length, 5, "a capped number of shots");
  assert.equal(coveredHeight(100000, 1000, 5), 5000);
  assert.deepEqual(scrollPlan(0, 1000), []);
});

test("every page row comes from exactly one screenshot", () => {
  const plan = scrollPlan(2500, 1000);
  for (const slice of pageSlices(800, 2500)) {
    const pieces = slicePieces(slice, plan, 1000);
    assert.equal(pieces.reduce((a, p) => a + p.h, 0), slice.height);
    let row = 0;
    for (const p of pieces) {
      assert.equal(p.destY, row);
      assert.ok(p.srcY >= plan[p.shot].cropTop && p.srcY + p.h <= 1000);
      row += p.h;
    }
  }
  // The overlapping last shot contributes only rows not already taken.
  const last = slicePieces({ top: 1900, height: 600 }, plan, 1000);
  assert.deepEqual(last, [{ shot: 1, srcY: 900, destY: 0, h: 100 }, { shot: 2, srcY: 500, destY: 100, h: 500 }]);
});

test("pages are shaped like printed paper and do not cut through a line of text", () => {
  const w = 800;
  const ideal = Math.round(w * PAGE_ASPECT);
  const plain = pageSlices(w, 2500);
  assert.equal(plain[0].height, ideal);
  assert.equal(plain.reduce((a, s) => a + s.height, 0), 2500);
  const line = { y: ideal - 10, h: 20 };
  const moved = pageSlices(w, 2500, [line]);
  assert.equal(moved[0].height, ideal - 10, "the break moves above the line");
  assert.equal(moved[1].top, ideal - 10);
});

test("hidden text is never captured", () => {
  const page = { width: 800, height: 2000 };
  const r = { x: 10, y: 10, w: 100, h: 16 };
  assert.equal(isVisible({}, r, page), true);
  assert.equal(isVisible({ display: "none" }, r, page), false);
  assert.equal(isVisible({ visibility: "hidden" }, r, page), false);
  assert.equal(isVisible({ opacity: 0 }, r, page), false);
  assert.equal(isVisible({ color: "rgba(0, 0, 0, 0)" }, r, page), false);
  assert.equal(isVisible({ color: "transparent" }, r, page), false);
  assert.equal(isVisible({ clip: "rect(0px, 0px, 0px, 0px)" }, r, page), false, "screen-reader-only text");
  assert.equal(isVisible({}, { x: -9999, y: 10, w: 100, h: 16 }, page), false, "moved off-screen");
  assert.equal(isVisible({}, { x: 10, y: 10, w: 0, h: 0 }, page), false, "zero size");
  assert.equal(isVisible({}, { x: 10, y: 5000, w: 100, h: 16 }, page), false, "below the photographed area");
  assert.equal(isVisible({ color: "rgb(20, 20, 20)", opacity: "1" }, r, page), true);
});

test("visible text lands on the page where it is drawn, in that page's coordinates", () => {
  const slices = [{ top: 0, height: 1000 }, { top: 1000, height: 500 }];
  const pages = assignText(
    [
      { t: "first", x: 10, y: 100, w: 50, h: 20 },
      { t: "second", x: 10, y: 1200, w: 50, h: 20 },
      { t: "straddles", x: 10, y: 995, w: 50, h: 20 },
      { t: "beyond", x: 10, y: 1600, w: 50, h: 20 },
    ],
    slices,
    800,
  );
  assert.deepEqual(pages[0].map((t) => t.t), ["first"]);
  assert.deepEqual(pages[1].map((t) => [t.t, t.y]), [["second", 200], ["straddles", 0]]);
});

test("very tall slices are scaled to fit the browser's canvas limit", () => {
  assert.equal(canvasScale(800, 1000, 2), 2);
  const k = canvasScale(800, 20000, 2);
  assert.ok(20000 * k <= MAX_CANVAS_SIDE + 1e-6);
});

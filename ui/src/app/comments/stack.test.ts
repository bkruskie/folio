import { describe, expect, it } from "vitest";
import { stack, stackHeight } from "./stack.ts";
import { authorSlot, fnv1a, initials } from "./colours.ts";

describe("margin balloons are stacked like Word's", () => {
  it("sit at their anchors when there is room", () => {
    expect(stack([{ id: "a", anchor: 10, height: 40 }, { id: "b", anchor: 100, height: 40 }]))
      .toEqual([{ id: "a", top: 10 }, { id: "b", top: 100 }]);
  });
  it("push later balloons down so none overlap", () => {
    const p = stack([{ id: "a", anchor: 10, height: 60 }, { id: "b", anchor: 20, height: 30 }, { id: "c", anchor: 25, height: 30 }], 8);
    expect(p).toEqual([{ id: "a", top: 10 }, { id: "b", top: 78 }, { id: "c", top: 116 }]);
    for (let i = 1; i < p.length; i++) expect(p[i]!.top).toBeGreaterThanOrEqual(p[i - 1]!.top + 30);
  });
  it("order by anchor, keeping the given order for equal anchors", () => {
    const p = stack([{ id: "late", anchor: 200, height: 20 }, { id: "x", anchor: 50, height: 20 }, { id: "y", anchor: 50, height: 20 }], 4);
    expect(p).toEqual([{ id: "late", top: 200 }, { id: "x", top: 50 }, { id: "y", top: 74 }]);
  });
  it("never place a balloon above the top", () => {
    expect(stack([{ id: "a", anchor: -30, height: 20 }], 8, null, 0)).toEqual([{ id: "a", top: 0 }]);
  });
  it("put the active balloon at its line and move the ones above it up", () => {
    const items = [{ id: "a", anchor: 100, height: 50 }, { id: "b", anchor: 110, height: 50 }, { id: "c", anchor: 120, height: 50 }];
    const p = stack(items, 10, "b");
    const top = Object.fromEntries(p.map((x) => [x.id, x.top]));
    expect(top.b).toBe(110);
    expect(top.a).toBe(50); // 110 - 10 - 50
    expect(top.c).toBe(170);
  });
  it("push the active one down when the ones above have no room", () => {
    const items = [{ id: "a", anchor: 0, height: 50 }, { id: "b", anchor: 20, height: 50 }];
    const top = Object.fromEntries(stack(items, 10, "b").map((x) => [x.id, x.top]));
    expect(top.a).toBe(0);
    expect(top.b).toBe(60);
  });
  it("measure the height the margin needs", () => {
    const p = stack([{ id: "a", anchor: 0, height: 50 }, { id: "b", anchor: 10, height: 30 }], 10);
    expect(stackHeight(p, new Map([["a", 50], ["b", 30]]))).toBe(90);
  });
});

describe("comment colours", () => {
  it("hash a person to the same slot as the core does", () => {
    // FNV-1a test vectors.
    expect(fnv1a("")).toBe(0x811c9dc5);
    expect(fnv1a("a")).toBe(0xe40c292c);
    // The same slots as `author_colour` in app/src/host.rs (its test checks these too).
    expect(authorSlot("owner")).toBe(5);
    expect(authorSlot("assistant")).toBe(8);
  });
  it("take initials from names", () => {
    expect(initials("Ana Lima")).toBe("AL");
    expect(initials("ben")).toBe("B");
    expect(initials("Ana María de la Luz")).toBe("AL");
    expect(initials("")).toBe("?");
  });
});

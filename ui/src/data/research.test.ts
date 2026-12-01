import { describe, expect, it } from "vitest";
import { placeOf } from "./research.ts";

describe("placeOf", () => {
  it("names a page or lines for words found in the source", () => {
    expect(placeOf({ kind: "quote", locator: { page: 2, line_start: 9, line_end: 9 } })).toBe("Page 2");
    expect(placeOf({ kind: "quote", locator: { page: null, line_start: 3, line_end: 5 } })).toBe("Lines 3–5");
  });
  it("does not call a figure 'not found': it is a region, not words", () => {
    expect(placeOf({ kind: "figure", locator: null })).toBe("Figure region");
    expect(placeOf({ kind: "quote", locator: null })).toBe("Not found in the source");
  });
});

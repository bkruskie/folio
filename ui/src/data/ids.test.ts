import { expect, test } from "vitest";
import { newId, uuidv7 } from "./ids.ts";
import { makeCommand } from "./contractCheck.ts";

test("uuidv7 has version 7, RFC variant, and the timestamp in the first 48 bits", () => {
  const u = uuidv7(0x0190_0000_0001);
  expect(u).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  expect(u.replace(/-/g, "").slice(0, 12)).toBe("019000000001");
});

test("IDs created later sort later (time-ordered)", () => {
  const a = newId("cmd", 1_700_000_000_000);
  const b = newId("cmd", 1_700_000_000_001);
  expect(a < b).toBe(true);
  expect(a).toMatch(/^cmd_[0-9a-f]{32}$/);
});

test("commands carry v7 IDs the core accepts", () => {
  const c = makeCommand("settings.appearance.set", null, {}, { record_id: "appearance", expected_revision: 0 });
  expect(c.command_id).toMatch(/^cmd_[0-9a-f]{12}7[0-9a-f]{3}[89ab][0-9a-f]{15}$/);
  expect(c.target).toEqual({ record_id: "appearance", expected_revision: 0 });
});

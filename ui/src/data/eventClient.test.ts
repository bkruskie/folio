import { test } from "node:test";
import assert from "node:assert/strict";
import { EventClient } from "./eventClient.ts";
import type { EventDelivery } from "../contracts/EventDelivery";

const ev = (stream: string, sequence: number): EventDelivery => ({
  stream,
  sequence,
  event: {
    event_id: `evt_${stream}_${sequence}`,
    event_type: "note.created",
    schema_version: 1,
    occurred_at: 0,
    project_id: null,
    record_id: null,
    revision: null,
    actor: { type: "user" },
    correlation_id: "c",
    causation_id: null,
    payload: {},
  },
});

function harness() {
  const seen: string[] = [];
  const gaps: Array<[string, number, number]> = [];
  const client = new EventClient({
    onEvent: (d) => seen.push(`${d.stream}:${d.sequence}`),
    onGap: (s, a, b) => gaps.push([s, a, b]),
  });
  return { client, seen, gaps };
}

test("forwards events in order and drops redelivered duplicates", () => {
  const { client, seen, gaps } = harness();
  [1, 2, 2, 3, 1, 3].forEach((n) => client.receive(ev("p1", n)));
  assert.deepEqual(seen, ["p1:1", "p1:2", "p1:3"]);
  assert.equal(client.duplicateCount, 3);
  assert.deepEqual(gaps, []);
});

test("reports a gap so the caller re-queries, then continues", () => {
  const { client, seen, gaps } = harness();
  client.receive(ev("p1", 1));
  client.receive(ev("p1", 4));
  client.receive(ev("p1", 5));
  assert.deepEqual(gaps, [["p1", 1, 4]]);
  assert.deepEqual(seen, ["p1:1", "p1:4", "p1:5"]);
});

test("streams are independent", () => {
  const { client, seen, gaps } = harness();
  client.receive(ev("app", 1));
  client.receive(ev("p1", 1));
  client.receive(ev("app", 2));
  assert.deepEqual(seen, ["app:1", "p1:1", "app:2"]);
  assert.deepEqual(gaps, []);
});

test("a seeded stream ignores events already reflected by the last query", () => {
  const { client, seen } = harness();
  client.resetStream("p1", 10);
  client.receive(ev("p1", 9));
  client.receive(ev("p1", 11));
  assert.deepEqual(seen, ["p1:11"]);
});

import { test } from "node:test";
import assert from "node:assert/strict";
import { expectedProof, newNonce, sameProof } from "../lib/proof.js";

test("the proof is the HMAC Folio computes (same vector as domain::capture)", async () => {
  const r = await expectedProof("a".repeat(64), "0123456789abcdef".repeat(2));
  assert.equal(r.tokenId, "ffe054fe7ae0cb6d");
  assert.equal(r.proof, "b689e6ddb9bdea91b480cc29eff61179932564b05bed3b3784ab97e4af81b975");
});

test("nonces are fresh 32-digit hex and proofs compare exactly", () => {
  const a = newNonce();
  assert.match(a, /^[0-9a-f]{32}$/);
  assert.notEqual(a, newNonce());
  assert.ok(sameProof("ab", "ab"));
  assert.ok(!sameProof("ab", "ac"));
  assert.ok(!sameProof("ab", "abc"));
  assert.ok(!sameProof(undefined, "ab"));
});

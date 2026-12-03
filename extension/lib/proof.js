// Folio proves it is the Folio this browser paired with before the extension sends its token or
// a capture (audit 2026-12, O7). Another program that took Folio Capture's port on this computer
// does not know the token, so it cannot answer, and the extension then sends it nothing.
//
// proof = HMAC-SHA256(key = SHA-256(token), "folio-capture-proof-v1:" + nonce), hex. The token's
// id (the first 16 hex digits of SHA-256(token)) says which pairing; it is not secret.

export const PROOF_LABEL = "folio-capture-proof-v1:";

const enc = new TextEncoder();
const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");

/** A fresh nonce: 16 random bytes, hex. */
export function newNonce() {
  const b = new Uint8Array(16);
  crypto.getRandomValues(b);
  return hex(b);
}

/** The token's id and the proof Folio must give for this nonce. */
export async function expectedProof(token, nonce) {
  const hash = await crypto.subtle.digest("SHA-256", enc.encode(token));
  const key = await crypto.subtle.importKey("raw", hash, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const proof = hex(await crypto.subtle.sign("HMAC", key, enc.encode(PROOF_LABEL + nonce)));
  return { tokenId: hex(hash).slice(0, 16), proof };
}

/** Compare without stopping at the first difference. */
export function sameProof(a, b) {
  if (typeof a !== "string" || typeof b !== "string" || a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return d === 0;
}

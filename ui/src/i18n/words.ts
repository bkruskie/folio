// A table of words read from the catalogue each time a word is used, so a table built once (at
// module load) still follows the interface language: `const KIND = words({ claim: "maps.kind.claim" })`.
import { t, type MessageId } from "./index.ts";

export function words<K extends string>(ids: Record<K, MessageId>): Record<K, string> {
  const out = {} as Record<K, string>;
  for (const k of Object.keys(ids) as K[]) Object.defineProperty(out, k, { enumerable: true, get: () => t(ids[k]) });
  return out;
}

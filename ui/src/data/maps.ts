// Research maps client: the evidence, argument and source maps and the contribution timeline.
// The core builds them from stored records by stated rules (domain::maps); this only asks.
import type { MapGraph } from "../contracts/MapGraph";
import type { MapTimeline } from "../contracts/MapTimeline";
import { EventClient } from "./eventClient.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";

export interface MapsApi {
  evidence(): Promise<MapGraph>;
  argument(): Promise<MapGraph>;
  sources(): Promise<MapGraph>;
  timeline(writingLimit?: number): Promise<MapTimeline>;
  /** Concepts, definitions, sources, claims and questions (absent where the core lacks it). */
  knowledge?: () => Promise<MapGraph>;
  /** Called when anything the maps draw may have changed. */
  watch(onChanged: () => void): Subscription;
}

export function mapsFrom(t: CoreTransport): MapsApi {
  return {
    evidence: () => t.query("maps.evidence"),
    argument: () => t.query("maps.argument"),
    sources: () => t.query("maps.sources"),
    knowledge: () => t.query("maps.knowledge"),
    timeline: (writingLimit) => t.query("maps.timeline", writingLimit ? { writing_limit: writingLimit } : {}),
    watch: (onChanged) => {
      if (!t.subscribe) return subscription(() => {});
      const client = new EventClient({ onEvent: () => onChanged(), onGap: () => onChanged() });
      return t.subscribe((d) => client.receive(d));
    },
  };
}

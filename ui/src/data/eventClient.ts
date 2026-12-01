// UI side of change propagation (ADR-0008, T1.7).
//
// The core delivers events at-least-once, tagged with a per-stream sequence number.
// This client:
//   * drops duplicates (sequence already seen),
//   * detects gaps (sequence jumped) and asks the caller to re-query canonical state,
//   * forwards each new event exactly once to listeners.
// Events are hints that something changed; queries remain the source of truth.
import type { EventDelivery } from "../contracts/EventDelivery";

export interface EventClientHooks {
  /** Called once per new event, in order. */
  onEvent(delivery: EventDelivery): void;
  /** Called when events were missed on a stream; the caller should refetch that stream's data. */
  onGap(stream: string, lastSeen: number, received: number): void;
}

export class EventClient {
  private readonly last = new Map<string, number>();
  private readonly hooks: EventClientHooks;
  private duplicates = 0;

  constructor(hooks: EventClientHooks) {
    this.hooks = hooks;
  }

  /** Seed a stream's position, e.g. after a full query that reflects state up to `sequence`. */
  resetStream(stream: string, sequence: number): void {
    this.last.set(stream, sequence);
  }

  receive(d: EventDelivery): void {
    const last = this.last.get(d.stream);
    if (last !== undefined && d.sequence <= last) {
      this.duplicates += 1;
      return;
    }
    if (last !== undefined && d.sequence > last + 1) {
      this.hooks.onGap(d.stream, last, d.sequence);
    }
    this.last.set(d.stream, d.sequence);
    this.hooks.onEvent(d);
  }

  get duplicateCount(): number {
    return this.duplicates;
  }
}

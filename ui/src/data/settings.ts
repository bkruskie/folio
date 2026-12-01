// Settings client (T1.12). The `settings` module in the core owns these values; the UI only asks.
// When no core is reachable (browser preview), the source is "unavailable" and nothing pretends
// to save.
import type { AppearanceSettings } from "../contracts/AppearanceSettings";
import type { SetAppearance } from "../contracts/SetAppearance";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";
import { makeCommand } from "./contractCheck.ts";
import { EventClient } from "./eventClient.ts";

export const SET_APPEARANCE = "settings.appearance.set";
export const APPEARANCE_CHANGED = "settings.appearance.changed";

export type SettingsSource =
  | {
      kind: "core";
      load(): Promise<AppearanceSettings>;
      save(next: SetAppearance, expectedRevision: number): Promise<AppearanceSettings>;
      /** Called when the saved settings may have changed elsewhere (another window, or missed events). */
      watch(onChanged: () => void): Subscription;
    }
  | { kind: "unavailable"; reason: string };

export function settingsFrom(transport: CoreTransport): SettingsSource {
  return {
    kind: "core",
    load: () => transport.query("settings.appearance"),
    save: async (next, expectedRevision) => {
      const cmd = makeCommand(SET_APPEARANCE, null, next, { record_id: "appearance", expected_revision: expectedRevision });
      return (await transport.execute(cmd)) as AppearanceSettings;
    },
    watch: (onChanged) => {
      if (!transport.subscribe) return subscription(() => {});
      const client = new EventClient({
        onEvent: (d) => { if (d.event.event_type === APPEARANCE_CHANGED) onChanged(); },
        onGap: () => onChanged(), // missed events: re-query, the core is the source of truth
      });
      return transport.subscribe((d) => client.receive(d));
    },
  };
}

// Re-exported for existing callers.
export { isErrorEnvelope, subscription, type CoreTransport, type Subscription } from "./transport.ts";

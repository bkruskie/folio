// Appearance: applies the saved theme (and motion level) to the window.
//
// The core's `settings` module owns the values (ThemePreference system | light | dark); this
// module only reads them, applies them, and asks the core to save a new choice. "system" leaves
// <html> without a data-theme attribute, so the OS preference decides through CSS
// (prefers-color-scheme) and follows it live. With no core (browser preview) nothing is saved and
// the window follows the OS.
import type { AppearanceSettings } from "../contracts/AppearanceSettings";
import type { MotionPreference } from "../contracts/MotionPreference";
import type { ThemePreference } from "../contracts/ThemePreference";
import type { SettingsSource, Subscription } from "../data/settings.ts";
import { failureText } from "../data/transport.ts";
import { motion } from "../motion/manager.ts";

export type { MotionPreference, ThemePreference };

export interface AppearanceState {
  /** The saved settings, once read from the core; null before that or with no core. */
  saved: AppearanceSettings | null;
  /** Whether a core is connected that can save a choice. */
  canSave: boolean;
  /** Why the last read or save failed, in words; null when it did not. */
  problem: string | null;
}

let state: AppearanceState = { saved: null, canSave: false, problem: null };
let source: Extract<SettingsSource, { kind: "core" }> | null = null;
let watching: Subscription | null = null;
const listeners = new Set<() => void>();

function set(next: Partial<AppearanceState>) {
  state = { ...state, ...next };
  for (const l of listeners) l();
}

export function subscribeAppearance(l: () => void): () => void {
  listeners.add(l);
  return () => listeners.delete(l);
}
export const appearanceSnapshot = (): AppearanceState => state;

/** Put a theme preference on the document. */
export function applyTheme(pref: ThemePreference, root: HTMLElement = document.documentElement): void {
  if (pref === "system") root.removeAttribute("data-theme");
  else root.setAttribute("data-theme", pref);
}

/** The theme actually showing: "system" resolves through the OS preference. */
export function resolvedTheme(pref: ThemePreference): "light" | "dark" {
  if (pref !== "system") return pref;
  const dark = typeof matchMedia === "function" && matchMedia("(prefers-color-scheme: dark)").matches;
  return dark ? "dark" : "light";
}

function adopt(saved: AppearanceSettings) {
  applyTheme(saved.theme);
  motion.setPreference(saved.motion);
  set({ saved, problem: null });
}

async function reload() {
  if (!source) return;
  try { adopt(await source.load()); } catch (e) { set({ problem: `Could not read the appearance settings: ${message(e)}` }); }
}

/** Read the saved appearance from the core, apply it, and follow later changes (other windows). */
export async function startAppearance(settings: SettingsSource | undefined): Promise<void> {
  stopAppearance();
  if (!settings || settings.kind !== "core") { set({ canSave: false }); return; }
  source = settings;
  set({ canSave: true });
  watching = settings.watch(() => void reload());
  await reload();
}

export function stopAppearance(): void {
  watching?.();
  watching = null;
  source = null;
  state = { saved: null, canSave: false, problem: null };
  for (const l of listeners) l();
}

/** Save a new theme through the core; the window changes once the core has saved it. */
export async function chooseTheme(theme: ThemePreference): Promise<void> {
  if (!source || !state.saved) return;
  const { motion: m, revision } = state.saved;
  try {
    adopt(await source.save({ theme, motion: m }, revision));
  } catch (e) {
    await reload();
    set({ problem: `The theme was not saved: ${message(e)}` });
  }
}

/** Save a new motion level through the core (Settings › Accessibility). */
export async function chooseMotion(level: MotionPreference): Promise<void> {
  if (!source || !state.saved) return;
  const { theme, revision } = state.saved;
  try {
    adopt(await source.save({ theme, motion: level }, revision));
  } catch (e) {
    await reload();
    set({ problem: `The motion setting was not saved: ${message(e)}` });
  }
}

const message = (e: unknown) => failureText(e);

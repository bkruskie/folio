// Every action of the window as a command: a name, a group, an optional shortcut, and why it is
// unavailable when it is. The command palette (Ctrl/⌘+K) lists them; the shortcut sheet lists their
// keys. Shortcuts are written once, as "Mod+Shift+K", and shown as Ctrl+Shift+K on Windows and
// Linux and ⌘⇧K on a Mac, so the same keys work on every platform.
import type { LucideIcon } from "lucide-react";
import { t, useT } from "../i18n/index.ts";

export interface Command {
  id: string;
  label: string;
  group: string;
  /** Other words people may type to find it. */
  keywords?: string;
  /** "Mod+K", "Mod+Shift+F", "F6"… Mod is Ctrl, or ⌘ on a Mac. */
  shortcut?: string;
  /** Whether the shortcut works anywhere in the window (otherwise it is listed only). */
  global?: boolean;
  icon?: LucideIcon;
  /** Why it cannot be run now, in words; absent when it can. */
  unavailable?: string | undefined;
  /** A toggle's state (the ribbon shows it pressed). */
  pressed?: boolean | undefined;
  /** It changes the paper or the project: hidden from the ribbon in review mode (ADR-0065). */
  edits?: boolean | undefined;
  run: () => void;
}

export const isMac = (): boolean =>
  typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform || navigator.userAgent);

const MAC: Record<string, string> = { Mod: "⌘", Shift: "⇧", Alt: "⌥", Enter: "↩" };

/** "Mod+Shift+K" → "Ctrl+Shift+K" or "⌘⇧K". Alternatives may be separated by " / ". */
export function keyLabel(s: string, mac = isMac()): string {
  return s.split(" / ").map((one) => {
    const parts = one.split("+").filter(Boolean);
    if (mac) return parts.map((p) => MAC[p] ?? p).join("");
    return parts.map((p) => (p === "Mod" ? "Ctrl" : p)).join("+");
  }).join(" / ");
}

/** Whether a key press is this shortcut ("Mod+Shift+K"; letters case-insensitive). */
export function matchesShortcut(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "metaKey" | "shiftKey" | "altKey">, s: string, mac = isMac()): boolean {
  return s.split(" / ").some((one) => {
    const parts = one.split("+");
    const key = parts[parts.length - 1]!.toLowerCase();
    const want = { mod: parts.includes("Mod"), shift: parts.includes("Shift"), alt: parts.includes("Alt") };
    const mod = mac ? e.metaKey : e.ctrlKey;
    const other = mac ? e.ctrlKey : e.metaKey;
    if (mod !== want.mod || other || e.altKey !== want.alt) return false;
    const pressed = e.key.toLowerCase();
    // Shift changes some keys ("/" → "?"): for punctuation, accept either when Shift is asked for.
    if (want.shift !== e.shiftKey) return false;
    return pressed === key || (key === "/" && pressed === "?") || (key === "=" && pressed === "+");
  });
}

/** Lower case without accents, so "revision" finds "Revisión" in any language (ADR-0063). */
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** Commands that match what was typed: every word must appear in the label, group or keywords.
 *  Matches at the start of the label come first; otherwise the order given is kept. */
export function filterCommands(list: Command[], query: string): Command[] {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return list;
  const scored = list.flatMap((c, i) => {
    const hay = fold(`${c.label} ${c.group} ${c.keywords ?? ""}`);
    if (!words.every((w) => hay.includes(w))) return [];
    const label = fold(c.label);
    const score = label.startsWith(words[0]!) ? 0 : label.includes(words[0]!) ? 1 : 2;
    return [{ c, i, score }];
  });
  return scored.sort((a, b) => a.score - b.score || a.i - b.i).map((x) => x.c);
}

/** Keys that work everywhere, beyond those of the commands (shown on the shortcut sheet). */
export const generalKeys = (): [string, string][] => [
  [t("data.moveToTheNextPart"), "F6"],
  [t("data.moveBackToThePrevious"), "Shift+F6"],
  [t("data.moveBetweenItemsInA"), "↑ / ↓"],
  [t("data.firstOrLastItemIn"), "Home / End"],
  [t("data.closeADialogMenuOr"), "Esc"],
  [t("data.resizeASidePanelOn"), "← / →"],
];

// Folio's interface language (ADR-0062). A typed message catalogue, offline: every message has an
// id and an English text (`en.ts`, the source); a language is a catalogue of the same ids
// (`es.ts`). A message missing from a catalogue falls back to English and is reported (a warning
// once per message in development, and `missingMessages()` for tests). Dates, numbers and lists go
// through `Intl`, which the window already has. The paper's language (spelling and grammar) is a
// separate setting of each paper; this is only the language Folio speaks to the student in.
//
// Components call `const t = useT();` so they draw again when the language changes. Code outside
// React (command lists, announcements) may call `t` directly: it reads the current language.
import { useSyncExternalStore } from "react";
import { en, type MessageId } from "./en.ts";
import { es } from "./es.ts";
import { format, numberFormat, type Params } from "./format.ts";
import { pseudo, pseudoMirrored } from "./pseudo.ts";

export type { MessageId } from "./en.ts";
export type Catalog = Record<MessageId, string>;

export interface LocaleDef {
  /** Folio's id for the language (BCP 47). */
  id: string;
  /** The language's name in itself, as the picker shows it. */
  name: string;
  /** The tag given to Intl and to `<html lang>`. */
  intl: string;
  dir: "ltr" | "rtl";
  messages: Partial<Catalog>;
  /** Applied to a message's own words, never to values (pseudo-locales). */
  literal?: (s: string) => string;
  /** Applied to the whole message after formatting (pseudo-locales mark where a message starts and ends). */
  wrap?: (s: string) => string;
  /** Only for testing: shown in the picker in development builds. */
  testing?: boolean;
  /** `<html lang>` when it differs from `intl` (pseudo-locales use the reserved en-XA / ar-XB). */
  htmlLang?: string;
}

export const LOCALES: LocaleDef[] = [
  { id: "en", name: "English", intl: "en", dir: "ltr", messages: en },
  { id: "es", name: "Español", intl: "es", dir: "ltr", messages: es },
  // Pseudo-locales (Microsoft's names): every message accented and a third longer, so a string
  // left in English and a box too small for a longer language both show. The mirrored one is
  // written right to left, to check the layout for Arabic, Hebrew, Persian or Urdu.
  { id: "qps-ploc", name: "Pseudo (accented, longer)", intl: "en", dir: "ltr", messages: en, literal: pseudo, wrap: (s) => `⟦${s}⟧`, testing: true, htmlLang: "en-XA" },
  { id: "qps-plocm", name: "Pseudo (right to left)", intl: "en", dir: "rtl", messages: en, literal: pseudoMirrored, wrap: (s) => `⟦${s}⟧`, testing: true, htmlLang: "ar-XB" },
];

const KEY = "folio.language.v1";
type Choice = { choice: string };

function saved(): string | null {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return null;
    const v = JSON.parse(raw) as Choice;
    return typeof v.choice === "string" && LOCALES.some((l) => l.id === v.choice) ? v.choice : null;
  } catch { return null; }
}

/** The best of Folio's languages for the system's preferred languages, else English. */
export function systemLocale(prefs: readonly string[] = typeof navigator !== "undefined" ? (navigator.languages?.length ? navigator.languages : [navigator.language]) : []): string {
  for (const p of prefs) {
    if (!p) continue;
    const lower = p.toLowerCase();
    const exact = LOCALES.find((l) => !l.testing && l.id.toLowerCase() === lower);
    if (exact) return exact.id;
    const base = LOCALES.find((l) => !l.testing && l.id === lower.split("-")[0]);
    if (base) return base.id;
  }
  return "en";
}

let current: LocaleDef = LOCALES.find((l) => l.id === (saved() ?? systemLocale())) ?? LOCALES[0]!;
const listeners = new Set<() => void>();
const missing = new Set<string>();

function applyToDocument() {
  if (typeof document === "undefined") return;
  document.documentElement.lang = current.htmlLang ?? current.intl;
  document.documentElement.dir = current.dir;
}
applyToDocument();

export function locale(): LocaleDef { return current; }
/** The saved choice: a language id, or "system" when none is saved. */
export function localeChoice(): string { return saved() ?? "system"; }

/** Choose the interface language ("system" follows the system's language). Saved on this computer. */
export function setLocale(choice: string) {
  try {
    if (choice === "system") localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, JSON.stringify({ choice } satisfies Choice));
  } catch { /* storage unavailable: the choice lasts until the window closes */ }
  const id = choice === "system" ? systemLocale() : choice;
  current = LOCALES.find((l) => l.id === id) ?? LOCALES[0]!;
  applyToDocument();
  listeners.forEach((f) => f());
}

export function subscribeLocale(f: () => void) { listeners.add(f); return () => { listeners.delete(f); }; }

/** The text of a message in the interface language, with its values put in. */
export function t(id: MessageId, params?: Params): string {
  let src = current.messages[id];
  if (src === undefined) {
    src = en[id];
    if (current.id !== "en") {
      const k = `${current.id}:${id}`;
      if (!missing.has(k)) {
        missing.add(k);
        if (import.meta.env?.DEV && import.meta.env.MODE !== "test") console.warn(`[folio i18n] "${id}" has no ${current.name} text; showing English.`);
      }
    }
    if (src === undefined) return id;
  }
  const out = format(src, params, current.literal ? { intl: current.intl, literal: current.literal } : { intl: current.intl });
  return current.wrap ? current.wrap(out) : out;
}

/** Messages shown in English because the language had no text for them (for tests and development). */
export function missingMessages(): string[] { return [...missing].sort(); }
export function clearMissingMessages() { missing.clear(); }

/** `t`, and the component draws again when the language changes. */
export function useT(): typeof t {
  useSyncExternalStore(subscribeLocale, () => current, () => current);
  return t;
}
/** The current language, and the component draws again when it changes. */
export function useLocale(): LocaleDef {
  return useSyncExternalStore(subscribeLocale, () => current, () => current);
}

/** The language for reports Folio writes (the core knows English and Spanish; others get English). */
export function reportLang(): string { return current.testing ? "en" : current.intl; }

// Dates, numbers and lists in the interface language.
export function formatNumber(n: number, opts?: Intl.NumberFormatOptions): string { return opts ? new Intl.NumberFormat(current.intl, opts).format(n) : numberFormat(current.intl).format(n); }
export function formatDate(ms: number | Date, opts: Intl.DateTimeFormatOptions = { dateStyle: "medium" }): string {
  return new Intl.DateTimeFormat(current.intl, opts).format(ms);
}
export function formatDateTime(ms: number | Date): string { return formatDate(ms, { dateStyle: "medium", timeStyle: "short" }); }
export function formatList(items: string[], type: "conjunction" | "disjunction" = "conjunction"): string {
  return new Intl.ListFormat(current.intl, { style: "long", type }).format(items);
}

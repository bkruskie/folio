// Colours with meaning for comments (ADR-0066): by author (a stable colour per person from an
// accessible palette, the same hash as the exports in `app/src/host.rs`) or by kind (praise,
// suggestion, question, must-fix). Colour is never alone: every balloon also shows initials or
// the kind's icon and its word.
import { CircleHelp, MessageSquare, OctagonAlert, Sparkles, ThumbsUp, type LucideIcon } from "lucide-react";
import type { CommentKind, CommentView } from "../../data/review.ts";
import { t } from "../../i18n/index.ts";
import type { ColourBy } from "./prefs.ts";

/** FNV-1a over UTF-8 bytes, as `author_colour` in the core. */
export function fnv1a(s: string): number {
  let h = 0x811c9dc5;
  for (const b of new TextEncoder().encode(s)) {
    h ^= b;
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h >>> 0;
}

/** 1–8: the palette slot of a person key (their person id, "owner" or "assistant"). */
export const authorSlot = (key: string): number => (fnv1a(key) % 8) + 1;

export const KINDS: CommentKind[] = ["praise", "suggestion", "question", "must_fix"];
const KIND_SLOT: Record<CommentKind, number> = { praise: 3, suggestion: 1, question: 4, must_fix: 5 };
export const KIND_ICON: Record<CommentKind, LucideIcon> = { praise: ThumbsUp, suggestion: Sparkles, question: CircleHelp, must_fix: OctagonAlert };
export const kindLabel = (k: CommentKind): string => t(`comments.kind.${k}`);
export const NO_KIND_ICON = MessageSquare;

/** The person key a comment is coloured by: as the core's export (owner when none is recorded). */
export function personKey(c: Pick<CommentView, "author" | "person_id">, owner: string | null): string {
  if (c.author === "assistant") return "assistant";
  return c.person_id ?? owner ?? "owner";
}

/** The CSS colour (a token) of a comment. */
export function commentColour(c: Pick<CommentView, "author" | "person_id" | "kind">, by: ColourBy, owner: string | null): string {
  if (by === "kind") return c.kind ? `var(--fo-cmt-${KIND_SLOT[c.kind]})` : "var(--fo-rule)";
  return `var(--fo-cmt-${authorSlot(personKey(c, owner))})`;
}

/** Up to two initials of a name ("Ana Lima" → "AL"); "?" when there is no name. */
export function initials(name: string | null | undefined): string {
  const parts = (name ?? "").trim().split(/\s+/).filter(Boolean);
  if (!parts.length) return "?";
  const first = Array.from(parts[0]!)[0] ?? "";
  const last = parts.length > 1 ? Array.from(parts[parts.length - 1]!)[0] ?? "" : "";
  return (first + last).toUpperCase();
}

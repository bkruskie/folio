// The open paper, as a place the Assistant panel can put an accepted suggestion. Nothing is ever
// inserted without the student's click: the panel calls `insert` only from its "Insert into
// paper" button. The inserted paragraphs are declared with origin `ai_inserted`, so the core
// records `ai.suggestion.incorporated` with their real segment ids when the save is accepted.
import { useSyncExternalStore } from "react";
import type { Editor } from "@tiptap/core";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import { newId } from "../../data/ids.ts";
import { ORIGIN_META } from "./extensions.ts";

export interface PaperTarget {
  /** The paper's name, for the button and the notice. */
  name: string;
  /** Insert the words as new paragraph(s) after the one holding the cursor. Returns the new
   *  paragraphs' segment ids (empty when there was nothing to insert). */
  insert(text: string, suggestionId: string): string[];
}

let current: PaperTarget | null = null;
const listeners = new Set<() => void>();

export function setPaperTarget(t: PaperTarget | null): void {
  current = t;
  listeners.forEach((l) => l());
}

export function paperTarget(): PaperTarget | null {
  return current;
}

function subscribe(l: () => void): () => void {
  listeners.add(l);
  return () => { listeners.delete(l); };
}

/** The paper open right now, or null (re-renders when it opens or closes). */
export function usePaperTarget(): PaperTarget | null {
  return useSyncExternalStore(subscribe, paperTarget, paperTarget);
}

/** Put a suggestion's words into the paper at the cursor, as new paragraphs (one per paragraph
 *  of the suggestion, a code block for each fenced block of code) right after the top-level block that holds the cursor. Each new paragraph
 *  gets its own segment id and the declared origin `ai_inserted{suggestion_id}`. */
export function insertSuggestion(editor: Editor, text: string, suggestionId: string): string[] {
  const parts = suggestionParts(text);
  if (!parts.length || editor.isDestroyed) return [];
  const { state } = editor;
  const $to = state.selection.$to;
  const at = $to.depth >= 1 ? $to.after(1) : state.doc.content.size;
  const ids = parts.map(() => newId("seg"));
  // Code the assistant suggested (a fenced block) becomes a code block, still AI-inserted: a run
  // of it records that its code came from this suggestion (ADR-0044).
  const nodes = parts.map((p, i) => p.code != null && state.schema.nodes.codeBlock
    ? state.schema.nodes.codeBlock.create({ segmentId: ids[i], language: p.language, lineNumbers: true }, p.code ? state.schema.text(p.code) : null)
    : state.schema.nodes.paragraph!.create({ segmentId: ids[i] }, state.schema.text(p.text)));
  const origin: ChangeOrigin = { type: "ai_inserted", suggestion_id: suggestionId };
  editor.chain().command(({ tr }) => {
    tr.setMeta(ORIGIN_META, origin);
    tr.insert(at, nodes);
    return true;
  }).run();
  return ids;
}

const FENCE_LANGS: Record<string, string> = {
  py: "python", python: "python", python3: "python", r: "r", julia: "julia", jl: "julia", js: "javascript",
  javascript: "javascript", node: "javascript", lean: "lean", lean4: "lean", ts: "typescript", typescript: "typescript",
  sh: "bash", bash: "bash", shell: "bash", sql: "sql", c: "c", cpp: "cpp", java: "java", rust: "rust", go: "go",
  matlab: "matlab", json: "json", haskell: "haskell", latex: "latex", tex: "latex", html: "html", css: "css",
};

/** A suggestion's paragraphs, with fenced code blocks (```lang … ```) kept whole as code. */
export function suggestionParts(text: string): { text: string; code: string | null; language: string }[] {
  const out: { text: string; code: string | null; language: string }[] = [];
  const fence = /```([A-Za-z0-9+#-]*)[^\n]*\n([\s\S]*?)```/g;
  let last = 0;
  const prose = (t: string) => {
    for (const p of t.split(/\n\s*\n|\r?\n/).map((x) => x.trim()).filter(Boolean)) out.push({ text: p, code: null, language: "plain" });
  };
  for (let m = fence.exec(text); m; m = fence.exec(text)) {
    prose(text.slice(last, m.index));
    const code = (m[2] ?? "").replace(/\n$/, "");
    out.push({ text: code, code, language: FENCE_LANGS[(m[1] ?? "").toLowerCase()] ?? "plain" });
    last = m.index + m[0].length;
  }
  prose(text.slice(last));
  return out;
}

/** The words of a suggestion the student kept: their own version, the part they kept, or all. */
export function keptWords(s: { text: string | null; accepted_span: [number, number] | null; modified_text: string | null }): string | null {
  if (s.modified_text) return s.modified_text;
  if (s.text == null) return null;
  if (s.accepted_span) return Array.from(s.text).slice(s.accepted_span[0], s.accepted_span[1]).join("");
  return s.text;
}

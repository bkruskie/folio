// What the paper editor takes from References and Layout (ADR-0072): its extensions (endnotes,
// index entries, hyphenation) and a hook that keeps the editor's note numbering and hyphenation
// in step with the paper's settings and language.
import { useEffect, useState, useSyncExternalStore } from "react";
import type { Editor } from "@tiptap/core";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { WritingApi } from "../../data/writing.ts";
import { NotesView, noteSetup, setNoteSetup } from "./notes.ts";
import { IndexEntry, IndexRefresh } from "./indexing.ts";
import { HyphenationAttrs, applyHyphenation, hyphenationOf, languageOf, paperLang } from "./hyphenation.ts";
import { CommentUndo } from "../comments/undo.ts";
import "./refs.css";

export const refsExtensions = () => [NotesView, IndexEntry, IndexRefresh, HyphenationAttrs, CommentUndo];

// The paper's dialect changes in Review › Language (the window tells us).
let dialect: { documentId: string; value: string } | null = null;
const listeners = new Set<() => void>();
export function paperDialectChanged(documentId: string, value: string): void {
  dialect = { documentId, value };
  for (const l of listeners) l();
}
const snap = () => dialect;
const sub = (l: () => void) => { listeners.add(l); return () => { listeners.delete(l); }; };

export function useRefsLayout(editor: Editor | null, settings: DocumentSettings, documentId: string, writing?: WritingApi | null): void {
  const told = useSyncExternalStore(sub, snap, snap);
  const [lang, setLang] = useState("en");
  useEffect(() => {
    let live = true;
    writing?.settings(documentId).then((s) => { if (live) setLang(paperLang(s.dialect)); }, () => {});
    return () => { live = false; };
  }, [writing, documentId]);
  useEffect(() => { if (told?.documentId === documentId) setLang(paperLang(told.value)); }, [told, documentId]);
  useEffect(() => {
    if (!editor || editor.isDestroyed) return;
    setNoteSetup(editor, noteSetup(settings));
    // A language the paper names (Hyphenation Options, ADR-0076) wins over the dialect.
    applyHyphenation(editor, hyphenationOf(settings), languageOf(settings) || lang);
  }, [editor, settings, lang]);
}

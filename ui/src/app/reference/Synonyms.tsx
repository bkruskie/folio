// Synonyms beside the paper (the thesaurus, ADR-0052): for the selected word, Folio's built-in
// thesaurus lists synonyms by meaning, already written in the word's form and capitalisation, and
// says when one may change what the sentence means (another meaning, another part of speech,
// informal, regional, rare). The student applies one with a click; the change is recorded in the
// passage history as a thesaurus change (not AI). Words inside a quotation are never replaced.
import { useCallback, useEffect, useState } from "react";
import type { Editor } from "@tiptap/react";
import type { EditorState } from "@tiptap/pm/state";
import { AlertTriangle, BookOpen, RefreshCw, Replace } from "lucide-react";
import type { ChangeOrigin } from "../../contracts/ChangeOrigin";
import type { ThesaurusResult } from "../../contracts/ThesaurusResult";
import { requestLookup, type ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { ORIGIN_META } from "../paper/extensions.ts";
import { blockText } from "../writing/writingText.ts";
import "./reference.css";

export interface SelectedWord {
  passage: string;
  /** UTF-16 offsets in the passage (as the core reads it). */
  start: number;
  end: number;
  word: string;
  blockQuote: boolean;
  /** Document positions of the selection. */
  from: number;
  to: number;
}

/** The selected words as a place in one passage, or why not. */
export function selectedWord(state: EditorState): SelectedWord | string {
  const { from, to, $from } = state.selection;
  if (from === to) return "Select a word in your paper to see synonyms.";
  for (let d = $from.depth; d > 0; d -= 1) {
    const n = $from.node(d);
    if (!n.isTextblock) continue;
    const blockStart = $from.start(d);
    if (to > blockStart + n.content.size) return "Select words within one paragraph.";
    let quoted = false;
    for (let k = d - 1; k > 0; k -= 1) if ($from.node(k).type.name === "blockquote") quoted = true;
    const passage = blockText(n);
    const start = from - blockStart;
    const end = to - blockStart;
    const word = passage.slice(start, end).trim();
    if (!word || word.length > 100) return "Select one word (or a short phrase).";
    // Trim surrounding spaces from the offsets too.
    const lead = passage.slice(start, end).length - passage.slice(start, end).trimStart().length;
    const trail = passage.slice(start, end).length - passage.slice(start, end).trimEnd().length;
    return { passage, start: start + lead, end: end - trail, word, blockQuote: quoted, from: from + lead, to: to - trail };
  }
  return "Select a word in your paper to see synonyms.";
}

/** The transaction that applies a synonym, only if the words are still where they were. */
export function applySynonym(state: EditorState, at: SelectedWord, replacement: string, sense: string) {
  const now = state.doc.textBetween(at.from, at.to, "\n", "￼");
  if (now !== at.word) return null;
  const origin: ChangeOrigin = { type: "thesaurus", word: at.word, replacement, sense };
  return state.tr.insertText(replacement, at.from, at.to).setMeta(ORIGIN_META, origin);
}

export function SynonymsPanel({ editor, api }: { editor: Editor; api: ReferenceApi }) {
  const [at, setAt] = useState<SelectedWord | null>(null);
  const [why, setWhy] = useState<string | null>(null);
  const [r, setR] = useState<ThesaurusResult | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const read = useCallback(async () => {
    setNotice(null);
    setProblem(null);
    const s = selectedWord(editor.state);
    if (typeof s === "string") { setAt(null); setR(null); setWhy(s); return; }
    setWhy(null);
    setAt(s);
    try {
      setR(await api.thesaurus({ passage: s.passage, start: s.start, end: s.end, block_quote: s.blockQuote }));
    } catch (e) { setProblem(failureText(e)); }
  }, [api, editor]);
  useEffect(() => { void read(); }, [read]);
  // A new selection in the paper is read after a short pause (a collapsed cursor is ignored).
  useEffect(() => {
    let t: ReturnType<typeof setTimeout> | undefined;
    const changed = () => {
      if (editor.state.selection.empty) return;
      clearTimeout(t);
      t = setTimeout(() => void read(), 250);
    };
    editor.on("selectionUpdate", changed);
    return () => { clearTimeout(t); editor.off("selectionUpdate", changed); };
  }, [editor, read]);

  const apply = (replacement: string, sense: string) => {
    if (!at || !r || r.quoted) return;
    const tr = applySynonym(editor.state, at, replacement, sense);
    if (!tr) { setNotice("The words changed since you chose them. Select the word again."); return; }
    editor.view.dispatch(tr);
    editor.commands.focus();
    setNotice(`Replaced “${at.word}” with “${replacement}”. Your passage history records it as a thesaurus change.`);
    setR(null);
    setAt(null);
  };

  return (
    <aside className="fo-syn" aria-label="Synonyms">
      <div className="fo-ref-row">
        <h3 className="fo-syn-title"><BookOpen size={15} aria-hidden="true" /> Synonyms</h3>
        <button type="button" className="fo-secondary" onClick={() => void read()} title="Read the selected word again"><RefreshCw size={14} aria-hidden="true" /> Selected word</button>
      </div>
      <div aria-live="polite">
        {notice ? <p className="fo-ref-notice" role="status">{notice}</p> : null}
        {why ? <p className="fo-muted">{why}</p> : null}
      </div>
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
      {r && at ? <>
        <p><strong>{r.word}</strong>{r.lemma && r.lemma !== r.word.toLowerCase() ? <> · {r.form_here ?? "form"} of <em>{r.lemma}</em></> : null}
          {r.class_here ? <span className="fo-muted"> · used here as a {r.class_here}</span> : null}</p>
        {r.refusal ? <p className={r.quoted ? "fo-ref-caution" : "fo-muted"} role={r.quoted ? "alert" : undefined}>
          {r.quoted ? <AlertTriangle size={14} aria-hidden="true" /> : null}<span>{r.refusal}</span></p> : null}
        <button type="button" className="fo-link" onClick={() => requestLookup({ term: r.lemma ?? r.word, from: "paper" })}>Look it up in the Reference panel</button>
        {r.groups.map((g) => (
          <section key={g.sense_id} className="fo-syn-group" data-fits={g.fits} aria-label={`${g.class}: ${g.definition}`}>
            <p className="fo-ref-def">{g.definition} <span className="fo-ref-tag">{g.class}</span></p>
            {g.example ? <q className="fo-ref-ex">{g.example}</q> : null}
            {g.cautions.map((c) => <p key={c} className="fo-ref-attr"><AlertTriangle size={12} aria-hidden="true" /> {c}</p>)}
            <div className="fo-syn-options">
              {g.options.map((o, i) => {
                const id = `fo-syn-${g.sense_id.replace(":", "-")}-${i}`;
                const off = r.quoted || !g.fits;
                return (
                  <div key={o.word} className="fo-syn-option">
                    <button type="button" className="fo-secondary" disabled={off} aria-describedby={o.cautions.length ? id : undefined}
                      title={off ? (r.quoted ? "Quoted words are never replaced" : "Another part of speech than in your sentence") : `Replace with ${o.replacement}`}
                      onClick={() => apply(o.replacement, g.sense_id)}>
                      <Replace size={13} aria-hidden="true" /> {o.replacement}
                    </button>
                    {o.cautions.length ? <small id={id}>{o.cautions.join(" ")}</small> : null}
                  </div>
                );
              })}
            </div>
          </section>
        ))}
        <p className="fo-ref-attr">{r.work.attribution}</p>
      </> : null}
    </aside>
  );
}

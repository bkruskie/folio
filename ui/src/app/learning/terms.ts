// Where a concept's term occurs in a text: whole words, ignoring case, as the core counts them
// (`domain::knowledge::occurrences`: letters and digits, an apostrophe inside a word; a phrase
// matches word for word across spaces and punctuation). Used to draw the paper's concept layer
// and to say which concepts a statement of the assistant names. Reading only: nothing changes.

export interface Word { word: string; from: number; to: number }

/** The words of a text with their character offsets (UTF-16, as the DOM and ProseMirror count). */
export function words(text: string): Word[] {
  const out: Word[] = [];
  const re = /[\p{L}\p{N}]+(?:'[\p{L}\p{N}]+)*/gu;
  for (let m = re.exec(text); m; m = re.exec(text)) out.push({ word: m[0].toLocaleLowerCase(), from: m.index, to: m.index + m[0].length });
  return out;
}

/** Every place `term` occurs in `text` as whole words, ignoring case. */
export function termRanges(text: string, term: string): { from: number; to: number }[] {
  const want = words(term).map((w) => w.word);
  if (!want.length) return [];
  const ws = words(text);
  const out: { from: number; to: number }[] = [];
  for (let i = 0; i + want.length <= ws.length; i += 1) {
    if (want.every((w, k) => ws[i + k]!.word === w)) {
      out.push({ from: ws[i]!.from, to: ws[i + want.length - 1]!.to });
      i += want.length - 1;
    }
  }
  return out;
}

export interface Term { id: string; term: string }
export interface TermHit { id: string; from: number; to: number }

/** The concepts' terms in a text, longest term first where two overlap ("kill chain" before "chain"). */
export function conceptHits(text: string, terms: Term[]): TermHit[] {
  const sorted = [...terms].sort((a, b) => words(b.term).length - words(a.term).length || b.term.length - a.term.length);
  const hits: TermHit[] = [];
  for (const t of sorted) {
    for (const r of termRanges(text, t.term)) {
      if (!hits.some((h) => r.from < h.to && h.from < r.to)) hits.push({ id: t.id, ...r });
    }
  }
  return hits.sort((a, b) => a.from - b.from);
}

/** Which of the concepts a text names (each once, in the order given). */
export function namedConcepts(text: string, terms: Term[]): string[] {
  return terms.filter((t) => termRanges(text, t.term).length > 0).map((t) => t.id);
}

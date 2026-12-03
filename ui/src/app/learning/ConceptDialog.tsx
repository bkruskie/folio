// "Mark as a concept": the student selected a term in a source or the paper (or looked it up in
// the Reference panel) and writes what it means in their own words. Folio keeps where the term
// was marked (checked by the core) and, if the student wants, the dictionary entry it links to.
import { useEffect, useState } from "react";
import { Lightbulb } from "lucide-react";
import { Button, Dialog, TextField } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import type { CiteEntry } from "../../contracts/CiteEntry";
import type { ConceptOrigin } from "../../contracts/ConceptOrigin";
import type { LearningApi } from "../../data/learning.ts";
import { currentPaper } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { conceptRequests, lastPicked, notePick, type ConceptRequest } from "./bus.ts";

/** Keep track of what the student selects (so a command chosen later still knows it). */
export function useSelectionMemory(): void {
  useEffect(() => {
    const on = () => notePick(document, currentPaper());
    document.addEventListener("selectionchange", on);
    document.addEventListener("mouseup", on);
    document.addEventListener("keyup", on);
    return () => {
      document.removeEventListener("selectionchange", on);
      document.removeEventListener("mouseup", on);
      document.removeEventListener("keyup", on);
    };
  }, []);
}

/** Ask to mark the last selected term (from the command palette or a button). */
export function markSelectionAsConcept(): void {
  const p = lastPicked();
  conceptRequests.request(p ? { term: p.term, origin: p.origin, where: p.where } : { term: "" });
}

export function ConceptDialog({ api, projectId, onSaved }: { api: LearningApi; projectId: string; onSaved?: (id: string) => void }) {
  const [req, setReq] = useState<ConceptRequest | null>(null);
  const [term, setTerm] = useState("");
  const [definition, setDefinition] = useState("");
  const [linkDictionary, setLinkDictionary] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [tried, setTried] = useState(false);
  useSelectionMemory();
  useEffect(() => {
    const open = (r: ConceptRequest) => {
      conceptRequests.take();
      setReq(r); setTerm(r.term); setDefinition(""); setProblem(null); setTried(false);
      setLinkDictionary(!!r.reference);
    };
    const first = conceptRequests.take();
    if (first) open(first);
    return conceptRequests.on(open);
  }, []);
  const close = () => setReq(null);
  const save = async () => {
    if (!term.trim() || !definition.trim()) { setTried(true); return; }
    const reference: CiteEntry | null = linkDictionary ? (req?.reference ?? { type: "dictionary", word: term.trim() }) : null;
    const origin: ConceptOrigin | null = req?.origin ?? null;
    try {
      const r = await api.addConcept(projectId, { term: term.trim(), definition: definition.trim(), origin, reference });
      announce(`Concept “${term.trim()}” saved in your own words.`);
      close();
      onSaved?.(r.id);
    } catch (e) { setProblem(failureText(e)); }
  };
  const where = req?.origin
    ? req.origin.type === "source" ? "Marked in a source: Folio keeps the place you selected." : "Marked in your paper: Folio keeps the passage."
    : req?.where ? `Selected in ${req.where}. Only the words are kept (select within one passage to keep the place).` : null;
  return (
    <Dialog title="Mark as a concept" isOpen={!!req} onClose={close}
      actions={<><Button onPress={close}>Cancel</Button><Button variant="primary" onPress={() => void save()}>Save concept</Button></>}>
      <div className="fo-learn-dialog">
        <p className="fo-muted"><Lightbulb size={14} aria-hidden="true" /> A concept is a term you want to understand. Write what it means in your own words; you can revise it later and Folio keeps every earlier definition.</p>
        <TextField label="Term" value={term} onChange={setTerm} maxLength={200} autoFocus={!req?.term}
          error={tried && !term.trim() ? "Write the term." : null} />
        <div className="fo-field">
          <label htmlFor="fo-concept-def">Your definition, in your own words</label>
          <textarea id="fo-concept-def" value={definition} rows={4} maxLength={8000} autoFocus={!!req?.term} onChange={(e) => setDefinition(e.target.value)}
            aria-invalid={tried && !definition.trim() ? true : undefined} aria-describedby="fo-concept-def-hint" />
          <span id="fo-concept-def-hint" className="fo-muted">{tried && !definition.trim() ? "Write a definition: even a first guess is useful." : "Not a quotation: a source's definition can be linked as evidence afterwards."}</span>
        </div>
        {where ? <p className="fo-muted">{where}</p> : null}
        <label className="fo-field fo-field-inline">
          <span><input type="checkbox" checked={linkDictionary} onChange={(e) => setLinkDictionary(e.target.checked)} /> Link the Reference entry for “{(req?.reference && "word" in req.reference ? req.reference.word : term.trim()) || "this term"}”</span>
        </label>
        {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
      </div>
    </Dialog>
  );
}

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
import { t, useT } from "../../i18n/index.ts";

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
  const t = useT();
  const [req, setReq] = useState<ConceptRequest | null>(null);
  const [term, setTerm] = useState("");
  const [definition, setDefinition] = useState("");
  const [linkDictionary, setLinkDictionary] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [tried, setTried] = useState(false);
  /** Where the student met the term (ADR-0062): the selection, a lecture, their own idea, or not said. */
  const [met, setMet] = useState<"picked" | "lecture" | "own" | "none">("none");
  const [metNote, setMetNote] = useState("");
  useSelectionMemory();
  useEffect(() => {
    const open = (r: ConceptRequest) => {
      conceptRequests.take();
      setReq(r); setTerm(r.term); setDefinition(""); setProblem(null); setTried(false);
      setMet(r.origin ? "picked" : "none"); setMetNote("");
      setLinkDictionary(!!r.reference);
    };
    const first = conceptRequests.take();
    if (first) open(first);
    return conceptRequests.on(open);
  }, []);
  const close = () => setReq(null);
  const save = async () => {
    if (!term.trim() || (met === "lecture" && !metNote.trim())) { setTried(true); return; }
    const reference: CiteEntry | null = linkDictionary ? (req?.reference ?? { type: "dictionary", word: term.trim() }) : null;
    const origin: ConceptOrigin | null = met === "picked" ? req?.origin ?? null
      : met === "lecture" ? { type: "lecture", note: metNote.trim() }
      : met === "own" ? { type: "own_idea", note: metNote.trim() || null }
      : null;
    try {
      const r = await api.addConcept(projectId, { term: term.trim(), definition: definition.trim(), origin, reference });
      announce(definition.trim() ? t("learning.conceptSavedInYourOwn", { termTrim: term.trim() }) : t("learning.conceptSavedDefineLater", { termTrim: term.trim() }));
      close();
      onSaved?.(r.id);
    } catch (e) { setProblem(failureText(e)); }
  };
  const where = req?.origin
    ? req.origin.type === "source" ? t("learning.markedInASourceFolio") : req.origin.type === "paper" ? t("learning.markedInYourPaperFolio")
      : req.origin.type === "assistant" ? t("learning.markedInAnswer") : t("learning.whereYouSelected")
    : null;
  return (
    <Dialog title={t("learning.markAsAConcept")} isOpen={!!req} onClose={close}
      actions={<><Button onPress={close}>{t("learning.cancel")}</Button><Button variant="primary" onPress={() => void save()}>{t("learning.saveConcept")}</Button></>}>
      <div className="fo-learn-dialog">
        <p className="fo-muted"><Lightbulb size={14} aria-hidden="true" />{" "}{t("learning.aConceptIsATerm")}</p>
        <TextField label={t("learning.term")} value={term} onChange={setTerm} maxLength={200} autoFocus={!req?.term}
          error={tried && !term.trim() ? t("learning.writeTheTerm") : null} />
        <div className="fo-field">
          <label htmlFor="fo-concept-def">{t("learning.yourDefinitionInYourOwn")}</label>
          <textarea id="fo-concept-def" value={definition} rows={4} maxLength={8000} autoFocus={!!req?.term} onChange={(e) => setDefinition(e.target.value)}
            aria-describedby="fo-concept-def-hint" />
          <span id="fo-concept-def-hint" className="fo-muted">{t("learning.notAQuotationASource")}</span>
        </div>
        <fieldset className="fo-learn-met">
          <legend>{t("learning.whereDidYouFirstMeet")}</legend>
          {req?.origin ? <label><input type="radio" name="fo-concept-met" checked={met === "picked"} onChange={() => setMet("picked")} /> {where}</label>
            : req?.where ? <p className="fo-muted">{t("learning.selectedInSelectWithinOne", { where: req.where })}</p> : null}
          <label><input type="radio" name="fo-concept-met" checked={met === "lecture"} onChange={() => setMet("lecture")} />{" "}{t("learning.inALectureOrClass")}</label>
          <label><input type="radio" name="fo-concept-met" checked={met === "own"} onChange={() => setMet("own")} />{" "}{t("learning.itIsMyOwnIdea")}</label>
          <label><input type="radio" name="fo-concept-met" checked={met === "none"} onChange={() => setMet("none")} />{" "}{t("learning.iWouldRatherNotSay")}</label>
          {met === "lecture" || met === "own" ? (
            <TextField label={met === "lecture" ? t("learning.whichLectureOrClass") : t("learning.aNoteOptional")} value={metNote} onChange={setMetNote} maxLength={500}
              error={tried && met === "lecture" && !metNote.trim() ? t("learning.sayWhichLectureOrClass") : null} />
          ) : null}
          <p className="fo-muted">{met === "lecture" || met === "own" ? t("learning.keptAsYouSayIt") : met === "picked" ? t("learning.keptAsObservedFolioChecks") : t("learning.nothingIsRecordedAboutWhere")}</p>
        </fieldset>
        <label className="fo-field fo-field-inline">
          <span><input type="checkbox" checked={linkDictionary} onChange={(e) => setLinkDictionary(e.target.checked)} />{" "}{t("learning.linkTheReferenceEntryFor", { term: (req?.reference && "word" in req.reference ? req.reference.word : term.trim()) || t("learning.thisTerm") })}</span>
        </label>
        {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
      </div>
    </Dialog>
  );
}

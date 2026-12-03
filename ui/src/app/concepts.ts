// Folio's ideas in plain language, for the "Why?" buttons beside panel headers and in the tour.
// Each entry says what the thing is, why Folio keeps it that way, and what to do next. Written
// for a student meeting Folio for the first time; no jargon that is not explained.
import { CLAIM_KINDS } from "../data/research.ts";
import { JUDGEMENT } from "../data/originality.ts";

export type ConceptId =
  | "sources" | "evidence" | "claims" | "basis" | "record" | "originality" | "citationCheck"
  | "assistant" | "paper" | "maps" | "insights" | "glass" | "nextSteps"
  | "knowledge" | "connections" | "learningReview";

export interface Concept {
  title: string;
  /** Short paragraphs. */
  body: string[];
  /** Optional list (kinds, steps, categories). */
  list?: { term: string; text: string }[];
}

export const CONCEPTS: Record<ConceptId, Concept> = {
  sources: {
    title: "Sources",
    body: [
      "A source is a whole file you brought into this project: a PDF, a Word file, a web page you saved, a picture, your notes. Folio keeps the original exactly as it was and reads its text on this computer.",
      "You never cite a whole file at once. You read it, then save the exact parts you need as evidence.",
    ],
  },
  evidence: {
    title: "Evidence, not just sources",
    body: [
      "Evidence is one exact piece of a source: a quotation, a statistic, a figure, a paraphrase, or an observation of your own. Folio saves it with its place (page and characters), so anyone can go back to it.",
      "A source is the book; evidence is the sentence on page 12 you rely on. A quotation is checked word for word against the source; if it is not there, Folio says so.",
      "To save evidence, open a source in the Source tab and select a passage.",
    ],
  },
  claims: {
    title: "Claims and their kinds",
    body: [
      "A claim is a statement your paper makes. You say what kind of statement it is and what evidence it rests on; Folio shows how well it stands (how much evidence, from how many sources, any challenge not yet answered).",
      "The kind matters because each kind needs different support:",
    ],
    list: CLAIM_KINDS.map((k) => ({ term: k.label, text: k.hint })),
  },
  basis: {
    title: "Observed, declared, suggested",
    body: [
      "Folio labels where every piece of information came from, so nothing suggested is ever shown as fact.",
    ],
    list: [
      { term: "Observed", text: "Folio saw it happen or read it in a file (for example, a title found in a PDF's properties, or words read by OCR)." },
      { term: "Declared", text: "You said so (you typed it, chose it, or confirmed it)." },
      { term: "Suggested", text: "The assistant or a model proposed it. It counts for nothing until you accept it." },
    ],
  },
  record: {
    title: "The record",
    body: [
      "Every change in a project (an import, a saved quote, a sentence written, an AI suggestion accepted) is written to the project's record, in order, on this computer.",
      "Each entry is chained to the one before it with a fingerprint, so if anything in the record were changed afterwards, Folio would show where. “Record intact” means the chain checks out.",
      "The record is how Folio can later show how your paper was made: it is transparency for you and your instructor, not surveillance. It never leaves your computer unless you export it.",
    ],
  },
  originality: {
    title: "What each kind of match means",
    body: [
      "Folio compares your paper with the sources in this project only, on this computer, and with what the record shows about how each passage got into the paper. There is no single score and no style-based “AI detection”.",
      "Each match is put in one category, so you know what to do about it:",
    ],
    list: Object.values(JUDGEMENT).map((j) => ({ term: j.label, text: j.short })),
  },
  citationCheck: {
    title: "How each citation is checked",
    body: [
      "A citation is not “verified” just because a reference exists. Folio checks each one in six steps and shows which are done:",
    ],
    list: [
      { term: "1. Source identified", text: "The citation points to a source in the project." },
      { term: "2. Details verified", text: "Author, title, date and so on are filled in and confirmed by you." },
      { term: "3. Evidence extracted", text: "The exact passage is saved with its place." },
      { term: "4. Linked to a claim", text: "The evidence supports a statement in your paper." },
      { term: "5. Relevance reviewed", text: "You decided that it really supports the claim. Only you can do this step." },
      { term: "6. Formatting validated", text: "The citation and reference follow the chosen style (APA, MLA, Chicago, IEEE)." },
    ],
  },
  assistant: {
    title: "The assistant",
    body: [
      "The assistant runs on a model on this computer; nothing is sent anywhere. It answers from your sources and Folio checks its quotes word for word.",
      "It only proposes. Nothing it says changes your paper, your evidence or your claims until you accept it, and every session is recorded so your AI use can be stated honestly.",
      "You never have to use it.",
    ],
  },
  paper: {
    title: "The paper",
    body: [
      "Your paper is saved automatically on this computer as you write. Each paragraph keeps its own history, so you can see how a passage changed and restore an earlier wording.",
      "Insert citations from your evidence (Insert › Citation), so every citation points to the exact passage it rests on.",
    ],
  },
  maps: {
    title: "Reading the pictures",
    body: [
      "Maps draw the same records as pictures: which claims rest on which evidence and sources, how claims challenge each other, which sections cite which sources, and when the work was done. Choose anything on a map to go to it.",
    ],
  },
  insights: {
    title: "Where these numbers come from",
    body: [
      "Insights are written from the record: how each source was used, how your time was spent, the milestones found in the record, and the statement of AI use you can hand in with your paper.",
    ],
  },
  knowledge: {
    title: "Concepts in your own words",
    body: [
      "A concept is a term you want to understand. Mark it where you met it (select it in a source or your paper, then Mark as a concept) and write what it means in your own words.",
      "You can revise a definition at any time; Folio keeps every earlier one, because how your understanding changed is part of the record. If the earlier one was a misunderstanding, say so and it is kept as a corrected misconception.",
      "Link a concept to a passage that defines it in a source, to the claims it matters for, and to your questions. The knowledge map draws all of it. Nothing here is graded.",
    ],
  },
  connections: {
    title: "Where these connections come from",
    body: [
      "Each connection says how Folio knows it:",
    ],
    list: [
      { term: "Recurring words", text: "Words and phrases Folio counted in your sources' text on this computer (TF-IDF: frequent in some sources, not common to all of them)." },
      { term: "Used together", text: "Sources that support the same claims, or that you cite together in the paper." },
      { term: "Shared concept", text: "Sources you linked to the same concept." },
      { term: "Disagreement", text: "Sources on two sides of a challenge in your claims." },
      { term: "Assistant's suggestion", text: "The assistant proposed it from passages of your sources. It counts for nothing until you accept it." },
    ],
  },
  learningReview: {
    title: "What the learning review is (and is not)",
    body: [
      "The review answers questions like “What have I learned so far?” from your own records: your concepts and definitions, questions, claims and their standing, the sources you opened.",
      "Folio cannot tell whether you understand something, and it never scores or grades learning. Each answer says the rule it used, so you can judge it yourself.",
      "It stays private unless you tick “Include this review in my reports”; that choice is kept in the record.",
    ],
  },
  glass: {
    title: "Glass Screen",
    body: [
      "Glass Screen looks at pictures, charts and scanned pages. It keeps three things apart: what is visibly there (the picture and the words OCR read), what a model suggests it means, and what you describe and confirm.",
    ],
  },
  nextSteps: {
    title: "Next steps",
    body: [
      "A research paper usually goes: find sources, save the evidence you need, state your claims, write the draft, check the citations, check originality, export. Each step here is ticked from what is actually in your project, never guessed.",
      "You can do them in any order; the list only shows what is done and what is next.",
    ],
  },
};

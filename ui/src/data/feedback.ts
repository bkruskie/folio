// The instructor feedback layer (ADR-0070). In review mode the instructor's comments, highlights,
// rubric and questions go to the instructor's own store (never the student's project); a signed
// `.folio-feedback` file carries them to the student, whose Folio checks it and records the import.
// Files are chosen in the system's dialogs; the window sees names, tokens and fingerprints only.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { makeCommand } from "./contractCheck.ts";
import { subscription, type CoreTransport, type Subscription } from "./transport.ts";
import type { CommentKind } from "./review.ts";

export type FieldKind = "text" | "number" | "checkbox";
export interface Level { id: string; label: string; points: number; description?: string }
export interface PassageLink { segment_id: string; quote: string }
export interface Criterion { id: string; name: string; description?: string; levels: Level[]; chosen?: string | null; comment?: string; passages?: PassageLink[] }
export interface RubricField { id: string; label: string; kind: FieldKind; value: string | number | boolean | null; counts?: boolean }
export interface Rubric { title: string; criteria: Criterion[]; fields: RubricField[] }
export interface Total { chosen: number; possible: number; adjustments: number; total: number; assessed: number; criteria: number }
export interface Meaning { id: string; label: string; tone: CommentKind }

export interface FeedbackItem {
  id: string; kind: "comment" | "highlight" | "question";
  document_id: string | null; segment_id: string | null; start: number | null; end: number | null;
  quote: string; text: string; comment_kind: CommentKind | null; meaning: string | null; question_key: string | null;
  revision: number; created_at: number; updated_at: number;
}
export interface Submission {
  id: string; project_id: string; fingerprint: string; events: number; title: string; created_at: number; updated_at: number;
  comments: FeedbackItem[]; highlights: FeedbackItem[]; questions: FeedbackItem[]; discarded: string[];
  rubric: Rubric | null; rubric_revision: number; total: Total | null; files: { sha256: string; sealed: boolean; at: number }[];
}
export interface FeedbackCurrent {
  submission: Submission | null; project_id: string; fingerprint: string; events: number;
  instructor: { person_id: string; name: string; fingerprint: string } | null;
}
export interface Template { id: string; name: string; rubric: Rubric; revision: number; created_at: number; updated_at: number }
export interface Suggestion {
  key: string; kind: "late_conclusion" | "ai_little_change" | "cited_not_opened" | "evidence_withdrawn";
  params: Record<string, string>; text: string; basis: string; document_id: string | null; segment_id: string | null;
}
export interface Placed { item: string; kind: "comment" | "highlight"; how: "exact" | "moved" | "elsewhere" | "unplaced"; comment_id: string | null; quote: string; text: string }
export interface ImportView {
  id: string; instructor_person: string; instructor_name: string; instructor_fingerprint: string;
  submission_fingerprint: string; submission_events: number; found_at: number | null; events_at_import: number;
  record: "same" | "continued" | "not_found"; title: string; made_at: number; imported_at: number;
  placement: Placed[]; rubric: Rubric | null; total: Total | null; questions: { id: string; text: string }[];
  changed_since: { document_id: string; segment_id: string; changes: number; last_at: number; text: string }[];
}

export interface FeedbackQueries {
  "feedback.current": FeedbackCurrent;
  "feedback.meanings": { meanings: Meaning[]; revision: number };
  "feedback.templates": Template[];
  "feedback.rubric_draft": { rubric: Rubric; from_instructions: boolean };
  "feedback.questions": Suggestion[];
  "feedback.imports": ImportView[];
}
export interface FeedbackQueryArgs {
  "feedback.rubric_draft": { instructions?: string };
}

export type Saved = { ok: true; kind: "file" | "pdf"; file_name: string; sha256?: string; sealed?: boolean; instructor_fingerprint?: string; bytes?: number } | { ok: false; summary: string };
export type Imported = { ok: true; file_name: string; import: ImportView } | { ok: false; summary: string; password?: "needed" | "wrong" | null; token?: string; file_name?: string };

export interface FeedbackApi {
  canUseFiles: boolean;
  current(): Promise<FeedbackCurrent>;
  /** Open (or make) the feedback for the submission under review. */
  open(): Promise<Submission>;
  addComment(sub: string, documentId: string, segmentId: string, start: number, end: number, text: string, kind: CommentKind | null): Promise<FeedbackItem>;
  addHighlight(sub: string, documentId: string, segmentId: string, start: number, end: number, meaning: string): Promise<FeedbackItem>;
  editItem(item: FeedbackItem, change: { text?: string; kind?: CommentKind | ""; meaning?: string }): Promise<FeedbackItem>;
  removeItem(item: FeedbackItem): Promise<Submission>;
  meanings(): Promise<{ meanings: Meaning[]; revision: number }>;
  setMeanings(list: Meaning[], revision: number): Promise<{ meanings: Meaning[]; revision: number }>;
  setRubric(sub: Submission, rubric: Rubric | null): Promise<Submission>;
  draftRubric(instructions?: string): Promise<{ rubric: Rubric; from_instructions: boolean }>;
  templates(): Promise<Template[]>;
  saveTemplate(name: string, rubric: Rubric, id?: string): Promise<Template>;
  removeTemplate(id: string): Promise<unknown>;
  suggestions(): Promise<Suggestion[]>;
  keepQuestion(sub: string, text: string, key: string | null): Promise<Submission>;
  discardQuestion(sub: string, key: string): Promise<Submission>;
  exportFile(password: string | null, fileName?: string): Promise<void>;
  exportPdf(documentId: string, lang: string): Promise<void>;
  onSaved(cb: (r: Saved) => void): Subscription;
  // The student's side.
  imports(): Promise<ImportView[]>;
  openFile(): Promise<void>;
  unlock(token: string, password: string): Promise<void>;
  cancel(): Promise<void>;
  onImported(cb: (r: Imported) => void): Subscription;
  /** Feedback changed here (the margin reloads). */
  onChanged(cb: () => void): () => void;
  changed(): void;
}

const changeListeners = new Set<() => void>();
const desktopOnly = () => Promise.reject({ code: "validation.payload", summary: "This needs the Folio desktop app.", retryable: false, correlation_id: "", field_errors: [] });

function listenTo<T>(event: string, cb: (payload: T) => void): Subscription {
  let stop: (() => void) | null = null;
  let cancelled = false;
  const ready = listen<T>(event, (e) => cb(e.payload)).then((unlisten) => { if (cancelled) unlisten(); else stop = unlisten; });
  return subscription(() => { cancelled = true; stop?.(); }, ready);
}

/** `files`: whether the system's dialogs are reachable (the desktop window). */
export function feedbackFrom(t: CoreTransport, files: boolean): FeedbackApi {
  const run = <T,>(type: string, payload: unknown, target: { record_id: string; expected_revision: number | null } | null = null) =>
    t.execute(makeCommand(type, null, payload, target)) as Promise<T>;
  const changed = () => { for (const l of changeListeners) l(); };
  const after = <T,>(p: Promise<T>) => p.then((v) => { changed(); return v; });
  return {
    canUseFiles: files,
    current: () => t.query("feedback.current"),
    open: () => after(run<Submission>("feedback.open", {})),
    addComment: (sub, document_id, segment_id, start, end, text, kind) =>
      after(run("feedback.comment.add", { submission_id: sub, document_id, segment_id, start, end, quote: "", text, ...(kind ? { kind } : {}) })),
    addHighlight: (sub, document_id, segment_id, start, end, meaning) =>
      after(run("feedback.highlight.add", { submission_id: sub, document_id, segment_id, start, end, quote: "", meaning })),
    editItem: (item, change) => after(run("feedback.item.edit", change, { record_id: item.id, expected_revision: item.revision })),
    removeItem: (item) => after(run("feedback.item.remove", {}, { record_id: item.id, expected_revision: item.revision })),
    meanings: () => t.query("feedback.meanings"),
    setMeanings: (meanings, revision) => after(run("feedback.meanings.set", { meanings, expected_revision: revision })),
    setRubric: (sub, rubric) => run("feedback.rubric.set", { submission_id: sub.id, rubric, expected_revision: sub.rubric_revision }),
    draftRubric: (instructions) => t.query("feedback.rubric_draft", instructions == null ? {} : { instructions }),
    templates: () => t.query("feedback.templates"),
    saveTemplate: (name, rubric, id) => run("feedback.template.save", { name, rubric, ...(id ? { template_id: id } : {}) }),
    removeTemplate: (id) => run("feedback.template.remove", {}, { record_id: id, expected_revision: null }),
    suggestions: () => t.query("feedback.questions"),
    keepQuestion: (sub, text, key) => run("feedback.question.keep", { submission_id: sub, text, ...(key ? { key } : {}) }),
    discardQuestion: (sub, key) => run("feedback.question.discard", { submission_id: sub, key }),
    exportFile: (password, fileName) => files ? invoke<void>("feedback_export_dialog", { password, ...(fileName ? { fileName } : {}) }) : desktopOnly(),
    exportPdf: (documentId, lang) => files ? invoke<void>("feedback_pdf_dialog", { documentId, lang }) : desktopOnly(),
    onSaved: (cb) => files ? listenTo("feedback://saved", cb) : subscription(() => {}),
    imports: () => t.query("feedback.imports"),
    openFile: () => files ? invoke<void>("feedback_open_dialog") : desktopOnly(),
    unlock: (token, password) => files ? invoke<void>("feedback_open_unlock", { token, password }) : desktopOnly(),
    cancel: () => files ? invoke<void>("feedback_open_cancel") : Promise.resolve(),
    onImported: (cb) => files ? listenTo("feedback://imported", cb) : subscription(() => {}),
    onChanged: (cb) => { changeListeners.add(cb); return () => { changeListeners.delete(cb); }; },
    changed,
  };
}

let api: FeedbackApi | null = null;
export const setFeedback = (a: FeedbackApi | null) => { api = a; };
export const feedbackApi = (): FeedbackApi | null => api;

// Instructor feedback (ADR-0069) against a fake API: the Feedback panel's tabs (comments with
// highlight meanings, the rubric drafted from the instructions and saved with the instructor's
// choices, suggested questions kept or discarded, sending), the student's received feedback with a
// sealed file and what couldn't be placed, the instructor's own items in the margin; axe finds
// nothing.
import { afterEach, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import axe from "axe-core";
import type { FeedbackApi, FeedbackCurrent, ImportView, Imported, Rubric, Submission, Suggestion } from "../../data/feedback.ts";
import { FeedbackPanel } from "./FeedbackPanel.tsx";
import { FeedbackReceived } from "./FeedbackReceived.tsx";
import { annotatingApi, asComment } from "./paperFeedback.ts";
import { clearFeedback, reloadFeedback } from "./session.ts";
import type { DocumentsApi } from "../../data/documents.ts";

const SEG = "seg_01a232ba910774afa1d223b5757c9fff";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";
const ME = { person_id: "psn_01a232ba910774afa1d223b5757c9001", name: "Dr Rivera", fingerprint: "ab12-cd34-ef56-7890" };

async function noAxe(root: HTMLElement) {
  const r = await axe.run(root, { runOnly: { type: "tag", values: ["wcag2a", "wcag2aa"] }, rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

function fake() {
  const sub: Submission = {
    id: "fbs_1", project_id: "prj_1", fingerprint: "a".repeat(64), events: 12, title: "Energy essay", created_at: 1, updated_at: 1,
    comments: [{ id: "fbi_1", kind: "comment", document_id: DOC, segment_id: SEG, start: 0, end: 9, quote: "Renewable", text: "Add a statistic.", comment_kind: "suggestion", meaning: null, question_key: null, revision: 1, created_at: 1, updated_at: 1 }],
    highlights: [{ id: "fbi_2", kind: "highlight", document_id: DOC, segment_id: SEG, start: 10, end: 16, quote: "energy", text: "", comment_kind: null, meaning: "needs_source", question_key: null, revision: 1, created_at: 1, updated_at: 1 }],
    questions: [], discarded: [], rubric: null, rubric_revision: 0, total: null, files: [],
  };
  const cur: FeedbackCurrent = { submission: sub, project_id: "prj_1", fingerprint: sub.fingerprint, events: 12, instructor: ME };
  const meanings = [
    { id: "strong", label: "Strong", tone: "praise" as const }, { id: "unclear", label: "Unclear", tone: "question" as const },
    { id: "needs_source", label: "Needs a source", tone: "must_fix" as const }, { id: "check_this", label: "Check this", tone: "suggestion" as const },
  ];
  const suggestions: Suggestion[] = [
    { key: "late_conclusion:doc", kind: "late_conclusion", params: { at: "0", chars: "320" }, text: "", basis: "", document_id: DOC, segment_id: SEG },
    { key: "cited_not_opened:src", kind: "cited_not_opened", params: { source: "IEA Report" }, text: "", basis: "", document_id: null, segment_id: null },
  ];
  const draft: Rubric = { title: "", criteria: [{ id: "c1", name: "Clear thesis", levels: [{ id: "excellent", label: "Excellent", points: 4 }, { id: "good", label: "Good", points: 3 }], chosen: null, comment: "", passages: [] }], fields: [{ id: "f_overall", label: "Overall comment", kind: "text", value: null, counts: false }] };
  let imported: ((r: Imported) => void) | null = null;
  const api: FeedbackApi = {
    canUseFiles: true,
    current: vi.fn(async () => cur),
    open: vi.fn(async () => sub),
    addComment: vi.fn(), addHighlight: vi.fn(),
    editItem: vi.fn(), removeItem: vi.fn(async () => sub),
    meanings: vi.fn(async () => ({ meanings, revision: 0 })), setMeanings: vi.fn(async (m) => ({ meanings: m, revision: 1 })),
    setRubric: vi.fn(async (_s, r) => { sub.rubric = r; sub.rubric_revision += 1; return sub; }),
    draftRubric: vi.fn(async () => ({ rubric: draft, from_instructions: true })),
    templates: vi.fn(async () => []), saveTemplate: vi.fn(), removeTemplate: vi.fn(),
    suggestions: vi.fn(async () => suggestions),
    keepQuestion: vi.fn(async (_s, text, key) => { sub.questions.push({ id: `q${sub.questions.length}`, kind: "question", document_id: null, segment_id: null, start: null, end: null, quote: "", text, comment_kind: null, meaning: null, question_key: key, revision: 1, created_at: 1, updated_at: 1 }); return sub; }),
    discardQuestion: vi.fn(async (_s, key) => { sub.discarded.push(key); return sub; }),
    exportFile: vi.fn(async () => {}), exportPdf: vi.fn(async () => {}),
    onSaved: () => Object.assign(() => {}, { ready: Promise.resolve() }),
    imports: vi.fn(async () => [] as ImportView[]), openFile: vi.fn(async () => {}), unlock: vi.fn(async () => {}), cancel: vi.fn(async () => {}),
    onImported: (cb) => { imported = cb; return Object.assign(() => { imported = null; }, { ready: Promise.resolve() }); },
    onChanged: () => () => {}, changed: () => {},
  };
  return { api, sub, fire: (r: Imported) => imported?.(r) };
}

afterEach(() => clearFeedback());

describe("the instructor's Feedback panel", () => {
  test("lists comments and highlights, drafts and saves a rubric, keeps and discards suggestions, and sends", async () => {
    const { api, sub } = fake();
    const { container } = render(<FeedbackPanel api={api} onProblem={(e) => { throw e; }} onNotice={() => {}} />);
    await screen.findByText(/Giving feedback as Dr Rivera/);
    expect(await screen.findByText("Add a statistic.")).toBeTruthy();
    expect(screen.getAllByText("Needs a source").length).toBeGreaterThan(0);
    await noAxe(container);

    fireEvent.click(screen.getByRole("tab", { name: /Rubric/ }));
    fireEvent.click(await screen.findByRole("button", { name: /From the instructions/ }));
    const level = await screen.findByRole("radio", { name: /Good/ });
    fireEvent.click(level);
    expect(screen.getByRole("status").textContent).toMatch(/Levels chosen: 3 of 4/);
    await noAxe(container);
    fireEvent.click(screen.getByRole("button", { name: /Save rubric/ }));
    await waitFor(() => expect(api.setRubric).toHaveBeenCalled());
    expect(sub.rubric?.criteria[0]?.chosen).toBe("good");

    fireEvent.click(screen.getByRole("tab", { name: /Questions/ }));
    const items = await screen.findAllByText("Suggestion");
    expect(items.length).toBe(2);
    expect(screen.getByText(/You cite “IEA Report”/)).toBeTruthy();
    await noAxe(container);
    const first = screen.getByText(/Your conclusion changed/).closest("li")!;
    fireEvent.click(within(first).getByRole("button", { name: "Keep" }));
    await waitFor(() => expect(api.keepQuestion).toHaveBeenCalledWith("fbs_1", expect.stringMatching(/conclusion/), "late_conclusion:doc"));
    const second = screen.getByText(/You cite/).closest("li")!;
    fireEvent.click(within(second).getByRole("button", { name: "Discard" }));
    await waitFor(() => expect(api.discardQuestion).toHaveBeenCalledWith("fbs_1", "cited_not_opened:src"));

    fireEvent.click(screen.getByRole("tab", { name: /Send/ }));
    fireEvent.click(await screen.findByRole("checkbox", { name: /Seal with a password/ }));
    const save = screen.getByRole("button", { name: /Save feedback file/ }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Password"), { target: { value: "correct horse" } });
    fireEvent.click(save);
    expect(api.exportFile).toHaveBeenCalledWith("correct horse");
    await noAxe(container);
  });

  test("the instructor's own items are margin comments; a new comment goes to the feedback store", async () => {
    const { api } = fake();
    await act(async () => { await reloadFeedback(api); });
    const base = { comments: vi.fn(async () => []), addComment: vi.fn() } as unknown as DocumentsApi;
    const wrapped = annotatingApi(base, api);
    const list = await wrapped.comments(DOC);
    expect(list.map((c) => [c.source, c.mine, c.author_name, c.kind])).toEqual([
      ["instructor_feedback", true, "Dr Rivera", "suggestion"], ["instructor_feedback", true, "Dr Rivera", "must_fix"],
    ]);
    expect(list[1]!.text).toBe("Needs a source");
    (api.addComment as ReturnType<typeof vi.fn>).mockResolvedValue({ id: "fbi_9", kind: "comment", document_id: DOC, segment_id: SEG, start: 0, end: 3, quote: "Ren", text: "x", comment_kind: null, meaning: null, question_key: null, revision: 1, created_at: 1, updated_at: 1 });
    await wrapped.addComment("prj_1", { id: DOC } as never, SEG, 0, 3, "x");
    expect(api.addComment).toHaveBeenCalledWith("fbs_1", DOC, SEG, 0, 3, "x", null);
    expect(base.addComment).not.toHaveBeenCalled();
    await expect(wrapped.reply("prj_1", list[0]!, "no")).rejects.toBeTruthy();
  });
});

describe("the student's received feedback", () => {
  test("asks for a sealed file's password, then shows the rubric, questions and what couldn't be placed", async () => {
    const { api, fire } = fake();
    const view: ImportView = {
      id: "fbm_1", instructor_person: ME.person_id, instructor_name: "Dr Rivera", instructor_fingerprint: ME.fingerprint,
      submission_fingerprint: "a".repeat(64), submission_events: 12, found_at: 12, events_at_import: 15, record: "continued", title: "Energy essay",
      made_at: 1, imported_at: 2,
      placement: [{ item: "fbi_1", kind: "comment", how: "moved", comment_id: "cmt_1", quote: "Renewable", text: "Add a statistic." },
        { item: "fbi_2", kind: "highlight", how: "unplaced", comment_id: null, quote: "gone words", text: "Needs a source" }],
      rubric: { title: "", criteria: [{ id: "c1", name: "Clear thesis", levels: [{ id: "good", label: "Good", points: 3 }], chosen: "good", comment: "Sharp.", passages: [] }], fields: [{ id: "late", label: "Late penalty", kind: "number", value: -1, counts: true }] },
      total: { chosen: 3, possible: 3, adjustments: -1, total: 2, assessed: 1, criteria: 1 },
      questions: [{ id: "q1", text: "Which source supports the cost claim?" }], changed_since: [],
    };
    const changed = vi.fn();
    const { container } = render(<FeedbackReceived api={api} onChanged={changed} onProblem={(e) => { throw e; }} />);
    expect(await screen.findByText("No feedback yet.")).toBeTruthy();
    await noAxe(container);
    act(() => fire({ ok: false, summary: "sealed", password: "needed", token: "t1", file_name: "f.folio-feedback" }));
    fireEvent.change(await screen.findByLabelText("Password"), { target: { value: "correct horse" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(api.unlock).toHaveBeenCalledWith("t1", "correct horse");
    (api.imports as ReturnType<typeof vi.fn>).mockResolvedValue([view]);
    act(() => fire({ ok: true, file_name: "f.folio-feedback", import: view }));
    expect(await screen.findByText("From Dr Rivera")).toBeTruthy();
    expect(screen.getByText(/changed since your instructor reviewed it \(3 events since\)/)).toBeTruthy();
    expect(screen.getByText("gone words", { exact: false })).toBeTruthy();
    expect(screen.getByText("Which source supports the cost claim?")).toBeTruthy();
    expect(screen.getByText(/Total: 2/)).toBeTruthy();
    expect(changed).toHaveBeenCalled();
    await noAxe(container);
  });
});

// Editor wave 4 against fake cores: figures are numbered by their place and captioned in the
// paper's style by the core (renumbered when moved, redrawn when the style changes); a change
// can be undone passage by passage from the comparison; the project's assignment details are
// edited in one dialog; Review findings become comments only when the student asks.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { drawCaption, type ImageAttrs, type ImageStorage } from "./review.ts";
import { ComparePanel, restoreAction } from "./ComparePanel.tsx";
import { ProjectDetailsDialog, cleanDetails } from "../ProjectDetails.tsx";
import { Findings, reviewedAgainst } from "../AssistantParts.tsx";
import type { DocumentsApi } from "../../data/documents.ts";
import type { Comparison, FigureCaption } from "../../data/review.ts";
import type { AssignmentDetails } from "../../contracts/AssignmentDetails";
import type { PaperContext } from "../../contracts/PaperContext";
import type { ReviewFinding } from "../../contracts/ReviewFinding";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });


const A = "seg_01a232ba910774afa1d223b5757c9fff";
const fig = (seg: string, title: string): JSONContent => ({
  type: "image", attrs: { segmentId: seg, assetId: "ast_01a232ba910774afa1d223b5757c9fff", alt: "A chart", evidenceId: null,
    sourceId: "src_01a232ba910774afa1d223b5757c9fff", figure: true, figureTitle: title, figurePage: null },
});
const F1 = "seg_01a232ba910774afa1d223b5757c9f01";
const F2 = "seg_01a232ba910774afa1d223b5757c9f02";

/** A fake core caption: the label by number in the style, the credit as the style writes it. */
function fakeCaption(style: { current: string }) {
  return vi.fn(async (a: ImageAttrs, n: number): Promise<FigureCaption> => ({
    label: style.current === "apa7" ? `Figure ${n}` : `Fig. ${n}.`, title: a.figureTitle ?? "",
    credit_runs: [{ text: style.current === "apa7" ? "Note. From Machines." : "Source: Abbott, Bea.", italic: false }],
    credit: "", missing: [], note: null, above: style.current === "apa7", by_reference: false,
  }));
}

describe("figures in the paper", () => {
  test("are numbered by their place, renumber when moved and redraw when the style changes", async () => {
    const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content: [
      { type: "paragraph", attrs: { segmentId: A }, content: [{ type: "text", text: "Intro." }] }, fig(F1, "First"), fig(F2, "Second"),
    ] } });
    editors.push(e);
    const style = { current: "apa7" };
    const image = (e.storage as unknown as { image: ImageStorage }).image;
    image.caption = fakeCaption(style);
    for (const v of image.views) v();
    const captions = () => [...e.view.dom.querySelectorAll(".fo-figure")].map((d) => d.textContent ?? "");
    await waitFor(() => expect(captions()[1]).toContain("Figure 2"));
    expect(captions()[0]).toContain("Figure 1");
    expect(captions()[0]).toContain("First");
    // Nothing about the label is in the paper's content.
    expect(JSON.stringify(e.getJSON())).not.toContain("Figure 1");
    // Move the second figure above the first: it becomes Figure 1.
    const second = e.state.doc.child(2);
    const at = e.state.doc.child(0).nodeSize;
    e.view.dispatch(e.state.tr.delete(at + e.state.doc.child(1).nodeSize, e.state.doc.content.size).insert(at, second));
    await waitFor(() => expect(captions()[0]).toContain("Figure 1"));
    expect(captions()[0]).toContain("Second");
    expect(captions()[1]).toContain("Figure 2");
    // The style changes: every figure is redrawn in it.
    style.current = "mla9";
    for (const v of image.views) v();
    await waitFor(() => expect(captions()[0]).toContain("Fig. 1. Second. Source: Abbott, Bea."));
  });

  test("captions are drawn from the core's words: APA above and below, others below; no credit prints nothing", () => {
    const above = document.createElement("div");
    const below = document.createElement("div");
    const base: FigureCaption = { label: "Figure 2", title: "Blame by year", credit_runs: [{ text: "Note", italic: true }, { text: ". From X.", italic: false }],
      credit: "Note. From X.", missing: [], note: null, above: true, by_reference: false };
    drawCaption(base, above, below);
    expect(above.textContent).toBe("Figure 2Blame by year");
    expect(below.querySelector("em")?.textContent).toBe("Note");
    drawCaption({ ...base, label: "Fig. 2.", above: false, by_reference: true }, above, below);
    expect(above.textContent).toBe("");
    // The reference number is the paper's citation label (here the fallback).
    expect(below.textContent).toBe("Fig. 2. Blame by year. Reproduced from [#].");
    // No credit: only what prints. Why there is none is a screen-only notice (never in the caption).
    drawCaption({ ...base, above: false, label: "Fig. 1.", credit_runs: null, note: "This picture has no source record." }, above, below);
    expect(below.textContent).toBe("Fig. 1. Blame by year.");
    expect(below.textContent).not.toContain("no source record");
  });
});

describe("undoing a change passage by passage", () => {
  const c: Comparison = {
    from: 2, to: 3, from_at: 1, to_at: 2, from_words: 6, to_words: 7, inserted: 1, deleted: 0, changed: 1, moved: 0,
    passages: [
      { segment_id: A, kind: "paragraph", status: "changed", moved: false, old_text: "Speed removes the human.", new_text: "Speed removes every human.", note: null,
        pieces: [{ op: "same", text: "Speed removes " }, { op: "del", text: "the" }, { op: "ins", text: "every" }, { op: "same", text: " human." }] },
      { segment_id: F1, kind: "paragraph", status: "inserted", moved: false, old_text: null, new_text: "New.", note: null, pieces: [{ op: "ins", text: "New." }] },
    ],
  };
  const versions = async () => [
    { revision: 3, at: 2, words: 7, snapshot: false, created: 1, edited: 1, moved: 0, deleted: 0, restored_from: null },
    { revision: 2, at: 1, words: 6, snapshot: false, created: 2, edited: 0, moved: 0, deleted: 0, restored_from: null }];

  test("against the current version each change can be undone; the core does it as a new version", async () => {
    const onRestore = vi.fn(async () => {});
    const api = { versions, compare: async () => c } as unknown as DocumentsApi;
    const { container } = render(<ComparePanel api={api} documentId="doc_1" revision={3} onRestorePassage={onRestore} />);
    fireEvent.click(await screen.findByRole("button", { name: "Restore the older text (from version 2)" }));
    await waitFor(() => expect(onRestore).toHaveBeenCalledWith(2, A));
    expect(screen.getByRole("button", { name: "Take this passage out (from version 2)" })).toBeTruthy();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("between two older versions nothing is offered to undo", async () => {
    const api = { versions, compare: async () => c } as unknown as DocumentsApi;
    render(<ComparePanel api={api} documentId="doc_1" revision={4} onRestorePassage={vi.fn()} />);
    await screen.findByText(/1 edited/);
    expect(screen.queryByRole("button", { name: /Restore the older text/ })).toBeNull();
    expect(restoreAction({ ...c.passages[0]!, status: "same" })).toBeNull();
    expect(restoreAction({ ...c.passages[0]!, status: "deleted" })).toBe("Put this passage back");
  });
});

describe("project details", () => {
  const empty: AssignmentDetails = { instructions: "", research_question: "", discipline: "", citation_style: null, formatting: "" };

  test("trimmed, empty kept empty, saved at the revision the student saw", async () => {
    expect(cleanDetails({ ...empty, discipline: "  Ethics ", citation_style: "apa7" })).toEqual({ ...empty, discipline: "Ethics", citation_style: "apa7" });
    const setAssignment = vi.fn(async () => ({ details: empty, revision: 4, updated_at: 1 }));
    const onClose = vi.fn();
    const api = { assignment: async () => ({ details: { ...empty, instructions: "Write 1,500 words." }, revision: 3, updated_at: 1 }), setAssignment };
    const { container } = render(<ProjectDetailsDialog api={api} projectId="prj_1" onClose={onClose} />);
    const box = await screen.findByLabelText("Assignment instructions");
    expect((box as HTMLTextAreaElement).value).toBe("Write 1,500 words.");
    fireEvent.change(screen.getByLabelText("Research question"), { target: { value: " Who is to blame? " } });
    fireEvent.change(screen.getByLabelText("Required citation style"), { target: { value: "mla9" } });
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(setAssignment).toHaveBeenCalledWith("prj_1",
      { instructions: "Write 1,500 words.", research_question: "Who is to blame?", discipline: "", citation_style: "mla9", formatting: "" }, 3);
  });
});

describe("review findings as comments", () => {
  const finding = (over: Partial<ReviewFinding>): ReviewFinding => ({
    kind: "evidence", severity: "concern", paragraph: 2, segment_id: A, text: "Cites nothing.", passages: [], quote: null, quote_found: null, problems: [], ...over,
  });
  const paper: PaperContext = { document_id: "doc_1", document_name: "Essay", revision: 2, paragraphs: [], omitted: 0,
    instructions: "Write 1,500 words.", instructions_from: "project" };

  test("only paragraph findings can be suggested as comments, and only when the student asks", async () => {
    const onComment = vi.fn(async (ix: number[]) => `${ix.length} suggested`);
    const findings = [finding({}), finding({ paragraph: null, segment_id: null, text: "Too short." }), finding({ text: "Unclear." })];
    render(<Findings findings={findings} paper={paper} onShowPassage={() => {}} shown={null} onComment={onComment} />);
    expect(screen.getByText(/against your project's assignment details/)).toBeTruthy();
    expect(onComment).not.toHaveBeenCalled();
    expect(screen.getAllByRole("button", { name: "Suggest as a comment" })).toHaveLength(2);
    fireEvent.click(screen.getByRole("button", { name: "Suggest all 2 paragraph findings as comments" }));
    await screen.findByText("2 suggested");
    expect(onComment).toHaveBeenCalledWith([0, 2]);
  });

  test("says where the instructions came from", () => {
    expect(reviewedAgainst({ ...paper, instructions_from: "question" })).toContain("typed for this question");
    expect(reviewedAgainst({ ...paper, instructions: null })).toContain("no assignment instructions");
  });
});



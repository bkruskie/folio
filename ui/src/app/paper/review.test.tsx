// Reviewing the paper against fake cores: comment ranges are the core's plain-text offsets (so
// the core reads back exactly the selected words), figures go in with the student's alt text and
// an honest origin, comments show where their words went (or that they are gone) and the
// assistant's only as suggestions, versions compare with words marked, and the title page keeps
// empty fields empty.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "./Paper.tsx";
import { pendingOrigins } from "./extensions.ts";
import { figureNumberAt, rangeOf, selectedRange, plainText } from "./review.ts";
import { insertPlacement } from "./FigurePicker.tsx";
import { CommentsPanel, commentMarks } from "./CommentsPanel.tsx";
import { ComparePanel } from "./ComparePanel.tsx";
import { TitlePageDialog, cleanSettings } from "./TitlePageDialog.tsx";
import type { DocumentsApi } from "../../data/documents.ts";
import type { CommentView, Comparison, Placement } from "../../data/review.ts";
import type { DocumentSettings } from "../../contracts/DocumentSettings";

beforeAll(() => {
  const rect = () => ({ x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) }) as DOMRect;
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = rect;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });
async function make(content: JSONContent): Promise<Editor> {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content });
  editors.push(e);
  await new Promise((r) => setTimeout(r, 0));
  return e;
}

const A = "seg_01a232ba910774afa1d223b5757c9fff";
const B = "seg_01a232ba910774afa1d223b5757c9ffe";
const cite = { type: "citation", attrs: { citationId: "cit_01a232ba910774afa1d223b5757c9fff", claimId: null, evidenceIds: [], sourceIds: ["src_01a232ba910774afa1d223b5757c9fff"], locator: null } };

describe("comment ranges", () => {
  test("a selection maps to the core's plain text (citations, emoji, line breaks) and back", async () => {
    const e = await make({ type: "doc", content: [
      { type: "paragraph", attrs: { segmentId: A }, content: [
        { type: "text", text: "Łódź 🙂 data " }, cite, { type: "text", text: " shows " }, { type: "hardBreak" }, { type: "text", text: "the risk." }] },
      { type: "paragraph", attrs: { segmentId: B }, content: [{ type: "text", text: "Next." }] },
    ] });
    const block = e.state.doc.child(0);
    // What the core reads for this passage (documents::plain_text).
    expect(plainText(block)).toBe("Łódź 🙂 data [citation] shows \nthe risk.");
    // Select "the risk" (after the line break).
    let from = 0;
    e.state.doc.descendants((n, pos) => { if (n.isText && n.text === "the risk.") from = pos; return true; });
    const sel = selectedRange(e.state.doc, from, from + 8);
    expect(sel).toEqual({ segmentId: A, start: 30, end: 38, quote: "the risk" });
    // Characters, not UTF-16 units: the emoji counts once, as in Rust.
    const emoji = selectedRange(e.state.doc, 1 + "Łódź ".length, 1 + "Łódź 🙂 data".length);
    expect(emoji).toMatchObject({ start: 5, end: 11, quote: "🙂 data" });
    // A range spanning the citation reads it as the core does.
    const all = selectedRange(e.state.doc, 1, block.nodeSize - 1);
    expect(all).toMatchObject({ start: 0, quote: "Łódź 🙂 data [citation] shows \nthe risk." });
    // And back to editor positions.
    expect(rangeOf(e.state.doc, A, 30, 38)).toEqual({ from, to: from + 8 });
    expect(rangeOf(e.state.doc, "seg_missing", 0, 1)).toBeNull();
    // Across passages, or nothing selected: refused with a reason.
    expect(selectedRange(e.state.doc, 3, block.nodeSize + 3)).toBe("Select words within one passage.");
    expect(selectedRange(e.state.doc, 3, 3)).toBe("Select the words you want to comment on.");
  });

  test("only comments still on words are highlighted; resolved and dismissed are not", () => {
    const base = { anchor: { state: "exact", segment_id: A, start: 0, end: 4, note: null } } as unknown as CommentView;
    const marks = commentMarks([
      { ...base, id: "cmt_1", status: "open" },
      { ...base, id: "cmt_2", status: "suggested" },
      { ...base, id: "cmt_3", status: "resolved" },
      { ...base, id: "cmt_4", status: "dismissed" },
      { ...base, id: "cmt_5", status: "open", anchor: { state: "detached", segment_id: null, start: null, end: null, note: "gone" } },
    ], "cmt_2");
    expect(marks.map((m) => [m.id, m.active, m.suggested])).toEqual([["cmt_1", false, false], ["cmt_2", true, true]]);
  });
});

describe("figures", () => {
  const placement = (evidence: string | null): Placement => ({
    asset_id: "ast_01a232ba910774afa1d223b5757c9fff", evidence_id: evidence, source_id: "src_01a232ba910774afa1d223b5757c9fff",
    alt: "", missing: [], note: null, credit: "Note. From Machines and blame, by B. Abbott, 2019, Harbor Press.",
    nodes: [
      { type: "caption", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9001" }, content: [{ type: "text", text: "Figure 1", marks: [{ type: "bold" }] }] },
      { type: "image", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9002", assetId: "ast_01a232ba910774afa1d223b5757c9fff", alt: "", evidenceId: evidence, sourceId: "src_01a232ba910774afa1d223b5757c9fff" } },
      { type: "caption", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9003" }, content: [
        { type: "text", text: "Note", marks: [{ type: "italic" }] }, { type: "text", text: ". From Machines and blame." }] },
    ],
  });

  test("a figure goes in after the cursor's passage with the student's alt text, kept in the contract", async () => {
    const e = await make({ type: "doc", content: [
      { type: "paragraph", attrs: { segmentId: A }, content: [{ type: "text", text: "Blame moves." }] },
      { type: "paragraph", attrs: { segmentId: B }, content: [{ type: "text", text: "Later." }] },
    ] });
    e.commands.setTextSelection(3);
    expect(figureNumberAt(e.state.doc, e.state.doc.child(0).nodeSize)).toBe(1);
    insertPlacement(e, placement("evd_01a232ba910774afa1d223b5757c9fff"), "Bar chart of blame by year");
    const json = e.getJSON();
    expect(json.content!.map((n) => n.type)).toEqual(["paragraph", "caption", "image", "caption", "paragraph"]);
    const img = json.content![2]!;
    expect(img.attrs).toMatchObject({ alt: "Bar chart of blame by year", evidenceId: "evd_01a232ba910774afa1d223b5757c9fff", sourceId: "src_01a232ba910774afa1d223b5757c9fff" });
    expect(img.attrs!.segmentId).toMatch(/^seg_/);
    expect(json.content![3]!.content![0]).toEqual({ type: "text", text: "Note", marks: [{ type: "italic" }] });
    // The captions' words came from saved evidence, and the next figure is number 2.
    const origins = pendingOrigins(e);
    expect(origins.some((o) => o.origin.type === "pasted_internal" && o.origin.ref_id === "evd_01a232ba910774afa1d223b5757c9fff")).toBe(true);
    expect(origins.some((o) => o.origin.type === "typed")).toBe(false);
    expect(figureNumberAt(e.state.doc, e.state.doc.content.size)).toBe(2);
  });

  test("a whole picture's origin is left unreported, never called typed", async () => {
    const e = await make({ type: "doc", content: [{ type: "paragraph", attrs: { segmentId: A }, content: [{ type: "text", text: "Text." }] }] });
    e.commands.setTextSelection(2);
    insertPlacement(e, placement(null), "");
    expect(e.getJSON().content!.map((n) => n.type)).toEqual(["paragraph", "caption", "image", "caption"]);
    expect(pendingOrigins(e)).toEqual([]);
  });
});

function fakeApi(over: Partial<DocumentsApi>): DocumentsApi {
  return over as DocumentsApi;
}

const comment = (over: Partial<CommentView>): CommentView => ({
  id: "cmt_1", document_id: "doc_1", segment_id: A, start: 0, end: 5, quote: "Blame", anchored_revision: 2,
  text: "Whose blame?", author: "student", ai_session_id: null, status: "open", revision: 1, created_at: 1, updated_at: 1,
  replies: [], anchor: { state: "exact", segment_id: A, start: 0, end: 5, note: null }, ...over,
});

describe("comments panel", () => {
  test("suggestions are kept or dismissed, moved and gone words are said, resolving goes through the core", async () => {
    const e = await make({ type: "doc", content: [{ type: "paragraph", attrs: { segmentId: A }, content: [{ type: "text", text: "Blame moves to design." }] }] });
    const list = [
      comment({ id: "cmt_s", author: "assistant", ai_session_id: "ais_1", status: "suggested", text: "Overgeneralisation?" }),
      comment({ id: "cmt_o", anchor: { state: "shifted", segment_id: A, start: 0, end: 5, note: "The passage was edited around the commented words." } }),
      comment({ id: "cmt_d", quote: "Critics", anchor: { state: "detached", segment_id: null, start: null, end: null, note: "The passage this comment was on was deleted." } }),
    ];
    const setCommentState = vi.fn(async (_p: string, c: CommentView, action: string) =>
      ({ ...c, status: action === "keep" ? "open" : action === "resolve" ? "resolved" : "dismissed", revision: c.revision + 1 }) as CommentView);
    const api = fakeApi({ comments: async () => list, setCommentState, reply: vi.fn() });
    const { container } = render(<CommentsPanel api={api} projectId="prj_1" documentId="doc_1" editor={e} refresh={0} onProblem={(x) => { throw x; }} />);
    await screen.findByText("Suggested by the assistant");
    expect(screen.getByText("Not yours until you keep them.")).toBeTruthy();
    expect(screen.getByText("Its words are gone")).toBeTruthy();
    expect(screen.getByText("The passage this comment was on was deleted.")).toBeTruthy();
    expect(screen.getByText("Moved within its passage")).toBeTruthy();
    expect((screen.getByRole("button", { name: /words that are gone/ }) as HTMLButtonElement).disabled).toBe(true);
    // Highlights are drawn in the paper for the comments still on words.
    await waitFor(() => expect(e.view.dom.querySelectorAll(".fo-comment-mark").length).toBeGreaterThan(0));
    fireEvent.click(screen.getByRole("button", { name: "Keep" }));
    await waitFor(() => expect(setCommentState).toHaveBeenCalledWith("prj_1", list[0], "keep"));
    fireEvent.click(screen.getAllByRole("button", { name: "Resolve" })[0]!);
    await waitFor(() => expect(setCommentState.mock.calls.some((c) => c[2] === "resolve" && c[1].status === "open")).toBe(true));
    expect(screen.queryByRole("button", { name: /delete/i })).toBeNull();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("compare", () => {
  test("two versions show words taken out and put in, inline and side by side", async () => {
    const c: Comparison = {
      from: 2, to: 3, from_at: 1, to_at: 2, from_words: 6, to_words: 7, inserted: 1, deleted: 1, changed: 1, moved: 0,
      passages: [
        { segment_id: A, kind: "paragraph", status: "changed", moved: false, old_text: "Speed removes the human.", new_text: "Speed removes every human.", note: null,
          pieces: [{ op: "same", text: "Speed removes " }, { op: "del", text: "the" }, { op: "ins", text: "every" }, { op: "same", text: " human." }] },
        { segment_id: B, kind: "paragraph", status: "deleted", moved: false, old_text: "Critics object.", new_text: null, note: null, pieces: [{ op: "del", text: "Critics object." }] },
      ],
    };
    const compare = vi.fn(async () => c);
    const api = fakeApi({
      versions: async () => [{ revision: 3, at: 2, words: 7, snapshot: false, created: 1, edited: 1, moved: 0, deleted: 1, restored_from: null },
        { revision: 2, at: 1, words: 6, snapshot: false, created: 2, edited: 0, moved: 0, deleted: 0, restored_from: null }],
      compare,
    });
    const { container } = render(<ComparePanel api={api} documentId="doc_1" revision={3} />);
    await screen.findByText(/1 edited · 1 added · 1 removed/);
    expect(compare).toHaveBeenCalledWith("doc_1", 2, 3);
    expect(container.querySelector("del.fo-del")?.textContent).toBe("the");
    expect(container.querySelector("ins.fo-ins")?.textContent).toBe("every");
    fireEvent.click(screen.getByRole("button", { name: "Side by side" }));
    const old = container.querySelector('[aria-label="Version 2"]')!;
    const now = container.querySelector('[aria-label="Version 3"]')!;
    expect(old.textContent).toBe("Speed removes the human.");
    expect(now.textContent).toBe("Speed removes every human.");
    expect(screen.getByText("(removed)")).toBeTruthy();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("title page", () => {
  const settings: DocumentSettings = { style: "apa7", title: "Who Decides?", author: "", course: "", instructor: "", date: "", running_head: null };

  test("empty fields stay empty and a blank running head is none", () => {
    expect(cleanSettings({ ...settings, author: "  Mara Jensen ", running_head: "   " }))
      .toEqual({ ...settings, author: "Mara Jensen", running_head: null });
  });

  test("the dialog saves the settings through the core's command and nothing is filled in", async () => {
    const onSave = vi.fn(async () => {});
    const onClose = vi.fn();
    render(<TitlePageDialog settings={settings} onSave={onSave} onClose={onClose} />);
    fireEvent.change(screen.getByLabelText("Citation style"), { target: { value: "mla9" } });
    fireEvent.change(screen.getByLabelText("Course"), { target: { value: "POLS 210" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onSave).toHaveBeenCalledWith({ ...settings, style: "mla9", course: "POLS 210" });
  });
});

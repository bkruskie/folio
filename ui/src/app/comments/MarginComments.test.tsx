// Comments in the margin (ADR-0066) against a fake core: balloons beside their words, numbered,
// stacked without overlapping, coloured by author or kind with initials or the kind's word (never
// colour alone), each highlight telling a screen reader "comment N by X"; replies, resolve, edit
// and withdraw go through the core; Previous/Next walk them; axe finds nothing.
import { afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Editor } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "../paper/Paper.tsx";
import { MarginComments, shownComments } from "./MarginComments.tsx";
import { commentsController, resetCommentPrefs, setActiveComment, setCommentPrefs } from "./prefs.ts";
import { canUndoDelete } from "./undo.ts";
import type { DocumentsApi } from "../../data/documents.ts";
import type { CommentView } from "../../data/review.ts";

const A = "seg_01a232ba910774afa1d223b5757c9fff";
const B = "seg_01a232ba910774afa1d223b5757c9ffe";
const BEN = "per_01a232ba910774afa1d223b5757c9001";
const ANA = "per_01a232ba910774afa1d223b5757c9002";

// Layout in jsdom: every commented span sits at a top given by its comment's place in the text.
beforeAll(() => {
  const rect = (top = 0, left = 0, w = 0, h = 0) => ({ x: left, y: top, top, left, right: left + w, bottom: top + h, width: w, height: h, toJSON: () => ({}) }) as DOMRect;
  Range.prototype.getBoundingClientRect = () => rect();
  Range.prototype.getClientRects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Element.prototype.getClientRects = function (this: Element) {
    const id = [...(this.classList ?? [])].find((c) => c.startsWith("fo-c-cmt_"))?.slice(5);
    if (!id) return Object.assign([], { item: () => null }) as unknown as DOMRectList;
    const top = id === "cmt_1" ? 100 : id === "cmt_2" ? 110 : 400;
    return Object.assign([rect(top, 120, 80, 18)], { item: () => null }) as unknown as DOMRectList;
  };
  Element.prototype.getBoundingClientRect = function (this: Element) {
    if ((this as HTMLElement).classList?.contains("fo-sheet")) return rect(0, 100, 600, 1000);
    return rect(0, 0, 1200, 900);
  };
  document.elementFromPoint = () => null;
  globalThis.requestAnimationFrame = (f: FrameRequestCallback) => { f(0); return 0; };
  globalThis.cancelAnimationFrame = () => {};
});

let editors: Editor[] = [];
beforeEach(() => { resetCommentPrefs(); setActiveComment(null); });
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; document.body.replaceChildren(); });

const comment = (over: Partial<CommentView>): CommentView => ({
  id: "cmt_1", document_id: "doc_1", segment_id: A, start: 0, end: 9, quote: "Renewable", anchored_revision: 2,
  text: "Add a hook.", author: "student", ai_session_id: null, status: "open", revision: 1, created_at: 1, updated_at: 1,
  replies: [], anchor: { state: "exact", segment_id: A, start: 0, end: 9, note: null },
  person_id: BEN, author_name: "Ben Okafor", mine: false, kind: "suggestion", source: "member", mentions: [], withdrawn_at: null, original_text: "Add a hook.", edits: [], ...over,
});

function setup(list: CommentView[], over: Partial<DocumentsApi> = {}) {
  const host = document.createElement("div");
  host.className = "fo-paper-scroll";
  const sheet = document.createElement("div");
  sheet.className = "fo-sheet";
  host.appendChild(sheet);
  document.body.appendChild(host);
  const editor = new Editor({
    element: sheet, extensions: paperExtensions(),
    content: { type: "doc", content: [
      { type: "paragraph", attrs: { segmentId: A }, content: [{ type: "text", text: "Renewable energy matters to everyone." }] },
      { type: "paragraph", attrs: { segmentId: B }, content: [{ type: "text", text: "There are also challenges." }] },
    ] },
  });
  editors.push(editor);
  const api = {
    comments: vi.fn(async () => list),
    members: async () => [{ person_id: ANA, display_name: "Ana Lima", role: "owner" }, { person_id: BEN, display_name: "Ben Okafor", role: "member" }],
    me: async () => ANA,
    setCommentState: vi.fn(async (_p: string, c: CommentView, a: string) => ({ ...c, status: a === "resolve" ? "resolved" : "open", revision: c.revision + 1 }) as CommentView),
    reply: vi.fn(async (_p: string, c: CommentView, text: string) => ({ ...c, replies: [...c.replies, { seq: 1, text, at: 2, person_id: ANA, author_name: "Ana Lima", mentions: [] }], revision: c.revision + 1 }) as CommentView),
    editComment: vi.fn(async (_p: string, c: CommentView, text: string) => ({ ...c, text, edits: [{ seq: 1, text, at: 3 }], revision: c.revision + 1 }) as CommentView),
    withdrawComment: vi.fn(async (_p: string, c: CommentView) => ({ ...c, withdrawn_at: 9, revision: c.revision + 1 }) as CommentView),
    ...over,
  } as unknown as DocumentsApi;
  const slot = document.createElement("div");
  host.appendChild(slot);
  const r = render(<MarginComments api={api} projectId="prj_1" documentId="doc_1" editor={editor} refresh={0} panelOpen={false}
    commenting={null} onAdd={() => {}} onCancelNew={() => {}} onProblem={(e) => { throw e; }} />, { container: slot });
  return { ...r, api, editor, host };
}

describe("comments in the margin", () => {
  test("balloons are numbered, named, beside their words, stacked, and the highlights speak", async () => {
    const list = [
      comment({}),
      comment({ id: "cmt_2", start: 10, end: 16, quote: "energy", anchor: { state: "exact", segment_id: A, start: 10, end: 16, note: null },
        person_id: ANA, author_name: "Ana Lima", mine: true, kind: "praise", source: "student", text: "Good word." }),
      comment({ id: "cmt_3", segment_id: B, quote: "challenges", anchor: { state: "exact", segment_id: B, start: 15, end: 25, note: null }, kind: null, text: "Which ones?" }),
      comment({ id: "cmt_4", status: "resolved", text: "Old." }),
      comment({ id: "cmt_5", withdrawn_at: 5, text: "Taken back." }),
    ];
    const { container, editor, host } = setup(list);
    const margin = await screen.findByRole("region", { name: "Comments" });
    const items = within(margin).getAllByRole("listitem");
    expect(items).toHaveLength(3); // resolved and withdrawn ones are not in the margin
    expect(within(margin).getByRole("list", { name: "3 comments in the margin" })).toBeTruthy();
    expect(within(margin).getByRole("button", { name: "Comment 1 by Ben Okafor" })).toBeTruthy();
    expect(within(margin).getByRole("button", { name: "Comment 2 by Ana Lima" })).toBeTruthy();
    // The kind is said in words (and an icon), and initials stand for the writer: never colour alone.
    expect(within(items[0]!).getByText("Suggestion")).toBeTruthy();
    expect(within(items[0]!).getByText("BO")).toBeTruthy();
    expect(within(items[1]!).getByText("Praise")).toBeTruthy();
    expect(host.dataset.margin).toBe("right");
    // The margin is beside the page (right of the sheet) and balloons do not overlap.
    expect(parseFloat(margin.style.left)).toBeGreaterThan(700);
    const tops = items.map((li) => parseFloat(li.style.top));
    expect(tops[0]).toBeLessThan(tops[1]!);
    expect(tops[2]).toBeGreaterThan(tops[1]!);
    // Each highlight carries its colour and says "comment N by X" at its end.
    await waitFor(() => expect(editor.view.dom.querySelectorAll(".fo-comment-mark").length).toBe(3));
    expect(editor.view.dom.textContent).toContain("[comment 1 by Ben Okafor]");
    expect((editor.view.dom.querySelector("[data-comment='cmt_1']") as HTMLElement).style.getPropertyValue("--fo-c")).toMatch(/var\(--fo-cmt-\d\)/);
    // The edit and withdraw buttons are only on my own comment.
    expect(within(items[0]!).queryByRole("button", { name: "Edit your comment" })).toBeNull();
    expect(within(items[1]!).getByRole("button", { name: "Edit your comment" })).toBeTruthy();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target).join(" ")}`)).toEqual([]);
  });

  test("colour by kind shows the kind's icon instead of initials", async () => {
    setCommentPrefs({ colourBy: "kind" });
    setup([comment({})]);
    const margin = await screen.findByRole("region", { name: "Comments" });
    expect(within(margin).queryByText("BO")).toBeNull();
    expect(within(margin).getByText("Suggestion")).toBeTruthy();
  });

  test("reply, resolve, edit and withdraw go through the core", async () => {
    const mine = comment({ id: "cmt_2", person_id: ANA, author_name: "Ana Lima", mine: true, source: "student", text: "Good word." });
    const { api } = setup([comment({}), mine]);
    const margin = await screen.findByRole("region", { name: "Comments" });
    const [ben, ana] = within(margin).getAllByRole("listitem");
    fireEvent.click(within(ben!).getByRole("button", { name: "Reply" }));
    fireEvent.change(within(ben!).getByRole("textbox", { name: "Reply" }), { target: { value: "Added one." } });
    fireEvent.click(within(ben!).getAllByRole("button", { name: "Reply" }).find((b) => (b as HTMLButtonElement).type === "submit")!);
    await waitFor(() => expect(api.reply).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_1" }), "Added one.", []));
    await within(margin).findByText("Added one.");
    fireEvent.click(within(ben!).getByRole("button", { name: "Resolve" }));
    await waitFor(() => expect(api.setCommentState).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_1" }), "resolve"));
    fireEvent.click(within(ana!).getByRole("button", { name: "Edit your comment" }));
    const box = within(ana!).getByRole("textbox", { name: "Your comment" });
    fireEvent.change(box, { target: { value: "A strong word." } });
    fireEvent.click(within(ana!).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(api.editComment).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_2" }), "A strong word."));
    await within(margin).findByText("edited", { exact: false });
    fireEvent.click(within(ana!).getByRole("button", { name: "Withdraw" }));
    fireEvent.click(within(ana!).getAllByRole("button", { name: "Withdraw" }).at(-1)!);
    await waitFor(() => expect(api.withdrawComment).toHaveBeenCalled());
  });

  test("your own reply is edited with the earlier words kept; an instructor's comment is never editable here (ADR-0073)", async () => {
    const fb = comment({
      id: "cmt_3", person_id: "per_rosa", author_name: "Dr Rosa Reyes", mine: false, source: "instructor_feedback", text: "Cite the IEA.",
      original_text: "Cite this.", edits: [{ seq: 1, text: "Cite the IEA.", at: 5 }],
      replies: [{ seq: 1, text: "Done.", at: 6, person_id: ANA, author_name: "Ana Lima", mentions: [], mine: true, original_text: "Done.", edits: [] }],
    });
    const editReply = vi.fn(async (_p: string, c: CommentView, seq: number, text: string) => ({
      ...c, revision: c.revision + 1,
      replies: c.replies.map((r) => r.seq === seq ? { ...r, text, edits: [{ seq: 1, text, at: 7 }] } : r),
    }) as CommentView);
    const { api } = setup([fb], { editReply } as Partial<DocumentsApi>);
    const margin = await screen.findByRole("region", { name: "Comments" });
    const [card] = within(margin).getAllByRole("listitem");
    // The instructor's words: edited by them, earlier words kept, no pencil for the student.
    expect(within(card!).queryByRole("button", { name: "Edit your comment" })).toBeNull();
    expect(within(card!).getByText(/Earlier words/)).toBeTruthy();
    expect(within(card!).getByText("Cite this.")).toBeTruthy();
    fireEvent.click(within(card!).getByRole("button", { name: "Edit your reply" }));
    fireEvent.change(within(card!).getByRole("textbox", { name: "Your reply" }), { target: { value: "Done: Smith (2021)." } });
    fireEvent.click(within(card!).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(editReply).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_3" }), 1, "Done: Smith (2021)."));
    await within(margin).findByText(/Done: Smith \(2021\)\./);
    void api;
  });

  test("@mentions offer the other group members", async () => {
    const { api } = setup([comment({})]);
    const margin = await screen.findByRole("region", { name: "Comments" });
    fireEvent.click(within(margin).getByRole("button", { name: "Reply" }));
    fireEvent.click(within(margin).getByRole("button", { name: "Mention a group member" }));
    const choices = within(margin).getByRole("list", { name: "Mention a group member" });
    expect(within(choices).queryByText("Ana Lima")).toBeNull(); // not myself
    fireEvent.click(within(choices).getByRole("button", { name: /Ben Okafor/ }));
    const box = within(margin).getByRole("textbox", { name: "Reply" }) as HTMLTextAreaElement;
    expect(box.value).toBe("@Ben Okafor ");
    fireEvent.change(box, { target: { value: "@Ben Okafor thanks" } });
    fireEvent.submit(box.closest("form")!);
    await waitFor(() => expect(api.reply).toHaveBeenCalledWith("prj_1", expect.anything(), "@Ben Okafor thanks", [BEN]));
  });

  test("Previous and Next walk the comments; Delete withdraws only your own", async () => {
    const mine = comment({ id: "cmt_2", person_id: ANA, author_name: "Ana Lima", mine: true, source: "student" });
    const { api } = setup([comment({}), mine]);
    await screen.findByRole("region", { name: "Comments" });
    await waitFor(() => expect(commentsController()?.count).toBe(2));
    act(() => commentsController()!.next());
    await waitFor(() => expect(commentsController()?.active).toBe("cmt_1"));
    expect(commentsController()!.activeIsMine).toBe(false);
    act(() => commentsController()!.next());
    await waitFor(() => expect(commentsController()?.active).toBe("cmt_2"));
    expect(commentsController()!.activeIsMine).toBe(true);
    act(() => commentsController()!.next());
    await waitFor(() => expect(commentsController()?.active).toBe("cmt_1"));
    act(() => commentsController()!.prev());
    await waitFor(() => expect(commentsController()?.active).toBe("cmt_2"));
    act(() => commentsController()!.withdrawActive());
    await waitFor(() => expect(api.withdrawComment).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_2" })));
  });

  test("Delete is undone by Undo right after (recorded as a restore), redone by Redo, and Undo is the paper's once it changes", async () => {
    const mine = comment({ id: "cmt_2", person_id: ANA, author_name: "Ana Lima", mine: true, source: "student" });
    const restoreComment = vi.fn(async (_p: string, c: CommentView) => ({ ...c, withdrawn_at: null, revision: c.revision + 1 }) as CommentView);
    const { api, editor } = setup([mine], { restoreComment } as Partial<DocumentsApi>);
    const margin = await screen.findByRole("region", { name: "Comments" });
    await waitFor(() => expect(commentsController()?.count).toBe(1));
    act(() => commentsController()!.next());
    await waitFor(() => expect(commentsController()?.activeIsMine).toBe(true));
    act(() => commentsController()!.withdrawActive());
    // The margin goes (no comments left in it).
    expect(margin).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole("region", { name: "Comments" })).toBeNull());
    expect(canUndoDelete()).toBe(true);
    // Ctrl+Z with the focus outside the paper (nothing focused after Delete) brings it back.
    fireEvent.keyDown(document.body, { key: "z", ctrlKey: true });
    await waitFor(() => expect(restoreComment).toHaveBeenCalledWith("prj_1", expect.objectContaining({ id: "cmt_2", withdrawn_at: 9 })));
    await waitFor(() => expect(screen.getByRole("region", { name: "Comments" }).querySelectorAll("li").length).toBe(1));
    expect(commentsController()?.active).toBe("cmt_2");
    // Redo deletes it again (with the revision the restore returned).
    fireEvent.keyDown(document.body, { key: "y", ctrlKey: true });
    await waitFor(() => expect(api.withdrawComment).toHaveBeenCalledTimes(2));
    expect((api.withdrawComment as ReturnType<typeof vi.fn>).mock.calls[1]![1]).toMatchObject({ revision: 3 });
    await waitFor(() => expect(canUndoDelete()).toBe(true));
    // Once the paper changes, Ctrl+Z is the paper's own undo again.
    editor.commands.insertContentAt(1, "Hi ");
    expect(canUndoDelete()).toBe(false);
    fireEvent.keyDown(document.body, { key: "z", ctrlKey: true });
    expect(restoreComment).toHaveBeenCalledTimes(1);
  });

  test("hidden comments leave highlights only (or none), and no margin", async () => {
    setCommentPrefs({ mode: "hidden" });
    const { editor, host } = setup([comment({})]);
    await waitFor(() => expect(editor.view.dom.querySelectorAll(".fo-comment-mark").length).toBe(1));
    expect(screen.queryByRole("region", { name: "Comments" })).toBeNull();
    expect(host.dataset.margin).toBeUndefined();
    act(() => setCommentPrefs({ highlights: false }));
    await waitFor(() => expect(editor.view.dom.querySelectorAll(".fo-comment-mark").length).toBe(0));
  });

  test("the shown list leaves out dismissed, withdrawn, detached and (unless asked) resolved comments", () => {
    const l = [comment({ id: "a" }), comment({ id: "b", status: "dismissed" }), comment({ id: "c", withdrawn_at: 1 }),
      comment({ id: "d", anchor: { state: "detached", segment_id: null, start: null, end: null, note: "gone" } }), comment({ id: "e", status: "resolved" })];
    expect(shownComments(l, false).map((c) => c.id)).toEqual(["a"]);
    expect(shownComments(l, true).map((c) => c.id)).toEqual(["a", "e"]);
  });

  test("Esc in a balloon returns focus to its words in the paper at once", async () => {
    const { editor } = setup([comment({})]);
    const margin = await screen.findByRole("region", { name: "Comments" });
    const go = within(margin).getByRole("button", { name: "Comment 1 by Ben Okafor" });
    go.focus();
    expect(document.activeElement).toBe(go);
    // No frame passes before the check (TipTap's focus command waits for one).
    const raf = globalThis.requestAnimationFrame;
    globalThis.requestAnimationFrame = () => 0;
    try {
      fireEvent.keyDown(go, { key: "Escape" });
      expect(editor.view.dom.contains(document.activeElement)).toBe(true);
    } finally { globalThis.requestAnimationFrame = raf; }
    expect(editor.state.doc.textBetween(editor.state.selection.from, editor.state.selection.to)).toBe("Renewable");
  });
});

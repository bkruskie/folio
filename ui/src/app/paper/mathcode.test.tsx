// Equations, code blocks and computed outputs in the editor (ADR-0049): the body the core
// receives, equation and listing numbers, references, highlighting, the equation editor and a
// run's panel (fake core).
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import { paperExtensions } from "./Paper.tsx";
import { insertBlockAtCaret, mathStorage, numberDocument, renderTex, tokenRanges } from "./mathcode.ts";
import { EquationEditor, RunPanel } from "./MathCodeViews.tsx";
import { setComputeApi, type ComputeApi, type RunView } from "../../data/compute.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; setComputeApi(null); });

const seg = (n: number) => `seg_01a232ba910774afa1d223b5757c${String(n).padStart(4, "0")}`;
const eq = (n: number, latex: string, label: string | null, numbered = true): JSONContent =>
  ({ type: "mathBlock", attrs: { segmentId: seg(n), latex, label, numbered } });

function editor(content: JSONContent[]) {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}

describe("equations and code in the paper", () => {
  test("the body keeps LaTeX, labels, language and segment ids as the core's contract says", () => {
    const e = editor([
      { type: "paragraph", attrs: { segmentId: seg(1) }, content: [
        { type: "text", text: "By " }, { type: "eqref", attrs: { label: "eq:a" } }, { type: "text", text: ", " },
        { type: "math", attrs: { latex: "x^2" } }] },
      eq(2, "E = mc^2", "eq:a"),
      { type: "codeBlock", attrs: { segmentId: seg(3), language: "python", caption: "Mean", lineNumbers: true }, content: [{ type: "text", text: "print(1)\n" }] },
      { type: "computedOutput", attrs: { segmentId: seg(4), runId: "crn_01a232ba910774afa1d223b5757c9fff", output: 0 } },
    ]);
    const j = e.getJSON();
    const c = j.content!;
    expect(c[0]!.content![1]).toEqual({ type: "eqref", attrs: { label: "eq:a" } });
    expect(c[0]!.content![3]).toEqual({ type: "math", attrs: { latex: "x^2" } });
    expect(c[1]).toEqual({ type: "mathBlock", attrs: { segmentId: seg(2), latex: "E = mc^2", label: "eq:a", numbered: true } });
    expect(c[2]).toEqual({ type: "codeBlock", attrs: { segmentId: seg(3), language: "python", caption: "Mean", lineNumbers: true }, content: [{ type: "text", text: "print(1)\n" }] });
    expect(c[3]!.attrs).toEqual({ segmentId: seg(4), runId: "crn_01a232ba910774afa1d223b5757c9fff", output: 0 });
    // A new code block or equation gets a segment id of its own.
    e.chain().insertContent({ type: "codeBlock", attrs: { language: "r" } }).run();
    const ids = e.getJSON().content!.map((n) => n.attrs?.segmentId).filter(Boolean);
    expect(new Set(ids).size).toBe(ids.length);
    expect(ids.length).toBe(5);
  });

  test("display equations and listings are numbered in order, as the exports number them", () => {
    const e = editor([
      eq(1, "a", "eq:first"),
      eq(2, "b", null, false),
      { type: "codeBlock", attrs: { segmentId: seg(3), language: "python", caption: "First" }, content: [{ type: "text", text: "x" }] },
      eq(4, "c \\tag{A}", "eq:tagged"),
      eq(5, "d \\label{eq:inline}", null),
      { type: "codeBlock", attrs: { segmentId: seg(6), language: "python", caption: null }, content: [{ type: "text", text: "y" }] },
      { type: "codeBlock", attrs: { segmentId: seg(7), language: "lean", caption: "Second" }, content: [{ type: "text", text: "z" }] },
    ]);
    const n = numberDocument(e.state.doc);
    expect(n.bySegment.get(seg(1))).toBe("(1)");
    expect(n.bySegment.has(seg(2))).toBe(false);
    expect(n.byLabel.get("eq:tagged")).toBe("(A)");
    expect(n.byLabel.get("eq:inline")).toBe("(2)");
    expect([...n.listings.entries()]).toEqual([[seg(3), 1], [seg(7), 2]]);
    // The storage follows the document.
    expect(mathStorage(e).numbering.byLabel.get("eq:first")).toBe("(1)");
    e.commands.insertContentAt(0, eq(9, "z", "eq:zero"));
    expect(mathStorage(e).numbering.byLabel.get("eq:first")).toBe("(2)");
  });

  test("a reference to an unknown label reads (??), never a guessed number", () => {
    const e = editor([{ type: "paragraph", attrs: { segmentId: seg(1) }, content: [{ type: "eqref", attrs: { label: "eq:none" } }] }]);
    expect(e.view.dom.querySelector(".fo-eqref")?.textContent).toBe("(??)");
  });

  test("code is coloured by language and LaTeX errors are shown, not thrown", () => {
    const t = "def f(x):\n    return 2  # two\n";
    const r = tokenRanges(t, "python");
    const cls = (w: string) => r.find(([a, b]) => t.slice(a, b) === w)?.[2];
    expect(cls("def")).toBe("keyword");
    expect(cls("return")).toBe("keyword");
    expect(cls("2")).toBe("number");
    expect(cls("# two")).toBe("comment");
    expect(tokenRanges("theorem t : 1 = 1 := rfl -- ok", "lean").some(([, , c]) => c === "comment")).toBe(true);
    expect(renderTex("\\frac{1}{2}", true).error).toBeNull();
    expect(renderTex("\\frac{1}", true).error).toBeTruthy();
  });
});

describe("the equation editor", () => {
  test("previews as you type, inserts symbols, checks the export and saves the label", async () => {
    const checkMath = vi.fn(async (latex: string) => (latex.includes("\\foo") ? { ok: false, problem: "\\foo is not supported in exports." } : { ok: true, problem: null }));
    setComputeApi({ checkMath } as unknown as ComputeApi);
    const onSave = vi.fn();
    render(<EquationEditor initial={{ latex: "", display: true, label: "", numbered: true }} existing={false} onSave={onSave} onClose={() => {}} />);
    const src = screen.getByLabelText("LaTeX");
    fireEvent.change(src, { target: { value: "E = mc^2 " } });
    fireEvent.click(screen.getByRole("button", { name: "Insert \\alpha" }));
    expect((src as HTMLTextAreaElement).value).toContain("\\alpha");
    expect(screen.getByLabelText("Preview").querySelector(".katex")).toBeTruthy();
    await waitFor(() => expect(screen.getByText("Word, PDF and web exports: ready.")).toBeTruthy());
    fireEvent.change(src, { target: { value: "\\foo x" } });
    await waitFor(() => expect(screen.getByText(/print this as LaTeX source/)).toBeTruthy());
    fireEvent.change(screen.getByLabelText("Label for references (optional)"), { target: { value: "bad label" } });
    expect((screen.getByRole("button", { name: "Insert" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Label for references (optional)"), { target: { value: "eq:e" } });
    fireEvent.change(src, { target: { value: "E = mc^2" } });
    fireEvent.click(screen.getByRole("button", { name: "Insert" }));
    expect(onSave).toHaveBeenCalledWith({ latex: "E = mc^2", display: true, label: "eq:e", numbered: true });
  });
});

const run = (over: Partial<RunView>): RunView => ({
  id: "crn_01a232ba910774afa1d223b5757c9fff", kind: "run", document_id: "doc_x", segment_id: seg(3), document_revision: 2,
  language: "python", code: "print(1)\n", code_sha256: "ab".repeat(32), code_origins: [{ type: "ai_inserted", suggestion_id: "sug_1" }],
  interpreter: "/usr/bin/python3", interpreter_version: "Python 3.13.1", started_at: 1_700_000_000_000, finished_at: 1_700_000_000_400,
  ended: "exited:0", exit_code: 0, isolation: "network_namespace", limits: {}, stdout: "1\n", stderr: "", truncated: false,
  outputs_sha256: "cd".repeat(32), previous_run_id: null, outputs_changed: true, code_changed: false, result: null, messages: null,
  lake_project: null, outputs: [{ idx: 0, kind: "text", name: "printed output", media_type: "text/plain", sha256: "", size: 2, text: "1\n" }],
  ...over,
});

describe("a run's record in the paper", () => {
  test("shows the interpreter, the isolation, whether results changed, the code's origin and its outputs", () => {
    const onInsert = vi.fn();
    render(<RunPanel run={run({})} stale={true} onInsert={onInsert} />);
    expect(screen.getByText(/Python 3.13.1/)).toBeTruthy();
    expect(screen.getByText("No network")).toBeTruthy();
    expect(screen.getByText("Results changed since the run before")).toBeTruthy();
    expect(screen.getByText("The code has changed since this run.")).toBeTruthy();
    expect(screen.getByText(/from an AI suggestion/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Insert in paper" }));
    expect(onInsert).toHaveBeenCalledWith(expect.objectContaining({ idx: 0, kind: "text" }));
  });

  test("a Lean check shows its result and the goals left", () => {
    render(<RunPanel stale={false} onInsert={() => {}} run={run({
      kind: "proof", language: "lean", result: "errors", outputs: [], isolation: "none",
      messages: [{ severity: "error", line: 3, column: 2, text: "unsolved goals\nn : ℕ\n⊢ n + 0 = n", goals: "n : ℕ\n⊢ n + 0 = n" }],
    })} />);
    expect(screen.getByText("Lean reported errors")).toBeTruthy();
    expect(screen.getByLabelText("Goals").textContent).toBe("n : ℕ\n⊢ n + 0 = n");
    expect(screen.getByText("Not isolated from the network")).toBeTruthy();
    expect(screen.getByText(/Line 3:3/)).toBeTruthy();
  });
});

describe("code the assistant suggested", () => {
  test("goes into the paper as a code block declared AI-inserted", async () => {
    const { insertSuggestion, suggestionParts } = await import("./paperTarget.ts");
    const { pendingOrigins } = await import("./extensions.ts");
    expect(suggestionParts("Try this:\n```py\nprint(2)\n```\nThen compare.").map((p) => [p.language, p.code])).toEqual([
      ["plain", null], ["python", "print(2)"], ["plain", null],
    ]);
    const e = editor([{ type: "paragraph", attrs: { segmentId: seg(1) }, content: [{ type: "text", text: "Start." }] }]);
    const ids = insertSuggestion(e, "Try this:\n```python\nimport math\nprint(math.pi)\n```", "sug_01a232ba910774afa1d223b5757c9fff");
    const block = e.getJSON().content!.find((n) => n.type === "codeBlock")!;
    expect(block.attrs?.language).toBe("python");
    expect((block.content![0] as { text?: string }).text).toBe("import math\nprint(math.pi)");
    expect(pendingOrigins(e).filter((o) => o.segment_id === ids[1]).map((o) => o.origin))
      .toEqual([{ type: "ai_inserted", suggestion_id: "sug_01a232ba910774afa1d223b5757c9fff" }]);
  });
});

describe("a display equation inserted at the caret", () => {
  const para = (n: number, text: string): JSONContent => ({ type: "paragraph", attrs: { segmentId: seg(n) }, content: text ? [{ type: "text", text }] : [] });
  const shape = (e: Editor) => (e.getJSON().content ?? []).map((n) => n.type === "mathBlock" ? `$$${n.attrs?.latex}$$` : (n.content ?? []).map((c) => (c as { text?: string }).text ?? "").join(""));
  test("at the end of a paragraph: the next key typed goes into a new paragraph under it, never over the equation", () => {
    const e = editor([para(1, "after t years they are"), { type: "image", attrs: { segmentId: seg(2), assetId: "ast_01a232ba910774afa1d223b5757c0001", alt: "chart" } }]);
    e.commands.setTextSelection(1 + "after t years they are".length);
    insertBlockAtCaret(e, "mathBlock", { latex: "d(t) = d_0 r^t", label: "eq:decay", numbered: true });
    e.commands.insertContent("With");
    expect(shape(e).slice(0, 3)).toEqual(["after t years they are", "$$d(t) = d_0 r^t$$", "With"]);
    expect(e.getJSON().content?.[0]?.attrs?.segmentId).toBe(seg(1));
  });
  test("in the middle: the paragraph is split around it, the first half keeps its passage id", () => {
    const e = editor([para(1, "before after")]);
    e.commands.setTextSelection(1 + "before ".length);
    insertBlockAtCaret(e, "mathBlock", { latex: "x", label: null, numbered: true });
    e.commands.insertContent("X");
    expect(shape(e)).toEqual(["before ", "$$x$$", "Xafter"]);
    const ids = (e.getJSON().content ?? []).map((n) => n.attrs?.segmentId);
    expect(ids[0]).toBe(seg(1));
    expect(new Set(ids).size).toBe(3);
  });
  test("at the start of a paragraph: the equation goes above it and the caret stays in it", () => {
    const e = editor([para(1, "text")]);
    e.commands.setTextSelection(1);
    insertBlockAtCaret(e, "mathBlock", { latex: "y", label: null, numbered: false });
    e.commands.insertContent("Z");
    expect(shape(e)).toEqual(["$$y$$", "Ztext"]);
  });
});

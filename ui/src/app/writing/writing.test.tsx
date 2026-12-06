// The writing check in the editor against a fake core: passages are read exactly as the core
// reads them, underlines are drawn by kind only on unchanged text, a fix is applied only by a
// click and is declared as a writing-check change (not AI), and the panels pass axe.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Editor, type JSONContent } from "@tiptap/core";
import axe from "axe-core";
import { paperExtensions } from "../paper/Paper.tsx";
import { pendingOrigins } from "../paper/extensions.ts";
import type { WritingApi } from "../../data/writing.ts";
import type { WritingIssue } from "../../contracts/WritingIssue";
import type { WritingReport } from "../../contracts/WritingReport";
import type { WritingSummary } from "../../contracts/WritingSummary";
import { applyAll, applySuggestion, fixGroups, paperSegments, shownText, writingKey } from "./writingText.ts";
import { ApplyAllDialog } from "./ApplyAllDialog.tsx";
import { WritingPanel, useWritingCheck } from "./WritingPanel.tsx";
import { WritingSummaryView } from "./WritingSummary.tsx";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });

const S1 = "seg_01a232ba910774afa1d223b5757c9f01";
const S2 = "seg_01a232ba910774afa1d223b5757c9f02";
const S3 = "seg_01a232ba910774afa1d223b5757c9f03";
const S4 = "seg_01a232ba910774afa1d223b5757c9f04";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";
const cite = { type: "citation", attrs: { citationId: "cit_01a232ba910774afa1d223b5757c9f10", claimId: null, evidenceIds: [], sourceIds: [], locator: null } };

function makeEditor(content: JSONContent[]) {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content } });
  editors.push(e);
  return e;
}

const body = (): JSONContent[] => [
  { type: "heading", attrs: { level: 1, segmentId: S1 }, content: [{ type: "text", text: "Method and results" }] },
  { type: "paragraph", attrs: { segmentId: S2 }, content: [{ type: "text", text: "The resluts rose " }, cite, { type: "text", text: " by 12%." }] },
  { type: "blockquote", attrs: { segmentId: S3 }, content: [{ type: "paragraph", attrs: { segmentId: S4 }, content: [{ type: "text", text: "Its a quote." }] }] },
];

const issue = (over: Partial<WritingIssue> = {}): WritingIssue => ({
  key: "k1", segment_id: S2, start: 4, end: 11, rule: "spelling", category: "spelling", severity: "error", confidence: "high",
  message: "\"resluts\" is not in Folio's dictionary.", flagged: "resluts", suggestions: ["results"], ...over,
});

const report = (issues: WritingIssue[], deep: boolean): WritingReport => ({
  issues, paragraphs: [{ segment_id: S2, sentences: 1, words: 5, average_sentence_words: 5, longest_sentence_words: 5, grade_level: null }],
  rules: [{ id: "spelling", category: "spelling", severity: "error", title: "Spelling", explanation: "Folio does not know this word.",
    why: "Misspellings distract a reader from your argument.", default_on: true, engine: "folio" }],
  style: "apa7", dialect: "us", deep, checked: 3, reused: 0, elapsed_ms: 4, hidden: 0, engine: "Folio writing rules",
});

function fakeApi(issues: WritingIssue[]): WritingApi & { check: ReturnType<typeof vi.fn> } {
  return {
    check: vi.fn(async (req) => report(issues, req.deep)),
    settings: vi.fn(async () => ({ document_id: DOC, dialect: "auto" as const, rules_off: [], rules_on: [], words: ["ngata"], source_words: 12 })),
    rules: vi.fn(async () => report([], false).rules),
    summary: vi.fn(),
    setRule: vi.fn(async () => ({})),
    setDialect: vi.fn(async () => ({})),
    ignore: vi.fn(async () => ({})),
    addWord: vi.fn(async () => ({})),
    removeWord: vi.fn(async () => ({})),
    record: vi.fn(async () => ({})),
  } as WritingApi & { check: ReturnType<typeof vi.fn> };
}

describe("reading the paper", () => {
  test("passages carry their kind, and citations and notes are one character", () => {
    const e = makeEditor(body());
    const segs = paperSegments(e.state.doc);
    expect(segs.map((s) => [s.kind, s.text])).toEqual([
      ["heading", "Method and results"],
      ["paragraph", "The resluts rose  by 12%."],
      ["blockquote", "Its a quote."],
    ]);
    expect(segs[0]!.level).toBe(1);
  });

  test("code blocks are not prose: they are never sent to the checker", () => {
    const e = makeEditor([...body(),
      { type: "codeBlock", attrs: { segmentId: "seg_01a232ba910774afa1d223b5757c9f05", language: "python", caption: null, lineNumbers: true },
        content: [{ type: "text", text: "import matplotlib.pyplot as plt" }] }]);
    const segs = paperSegments(e.state.doc);
    expect(segs.map((s) => s.text)).not.toContain("import matplotlib.pyplot as plt");
    expect(segs).toHaveLength(3);
  });
});

describe("underlines and fixes", () => {
  test("draw by kind on unchanged text only, and a fix is declared as a writing check", () => {
    const e = makeEditor(body());
    const texts = new Map(paperSegments(e.state.doc).map((s) => [s.segment_id, s.text]));
    const i = issue();
    e.view.dispatch(e.state.tr.setMeta(writingKey, { issues: [i], texts, active: null, hidden: false }));
    const mark = e.view.dom.querySelector(".fo-wc-spelling");
    expect(mark?.textContent).toBe("resluts");
    // Nothing changed in the paper by drawing.
    expect(pendingOrigins(e)).toEqual([]);
    const tr = applySuggestion(e.state, { texts }, i, "results");
    expect(tr).not.toBeNull();
    e.view.dispatch(tr!);
    expect(paperSegments(e.state.doc)[1]!.text).toBe("The results rose  by 12%.");
    expect(pendingOrigins(e)).toContainEqual({ segment_id: S2, origin: { type: "writing_check", rule: "spelling" } });
    // The passage changed: the old underline is not drawn and the fix cannot be applied again.
    expect(e.view.dom.querySelector(".fo-wc-spelling")).toBeNull();
    expect(applySuggestion(e.state, { texts }, i, "results")).toBeNull();
  });

  test("text next to an invisible index entry or note shows no box, and the fix still lands on the right words", () => {
    const xe = { type: "indexEntry", attrs: { term: "asphalt", sub: null } };
    const fn = { type: "footnote", attrs: { id: "fn_01a232ba910774afa1d223b5757c9f20", text: "Measured at 3 pm." } };
    const e = makeEditor([{ type: "paragraph", attrs: { segmentId: S2 }, content: [
      { type: "text", text: "The effect is a lot larger on dark asphalt" }, xe, { type: "text", text: " than on concrete." }, fn] }]);
    const text = paperSegments(e.state.doc)[0]!.text;
    expect(text).toBe("The effect is a lot larger on dark asphalt\uFFFC than on concrete.\uE001");
    // The core's preview of the fix carries the atoms' stand-ins: shown without them.
    const preview = "The effect is considerably larger on dark asphalt\uFFFC than on concrete.\uE001";
    expect(shownText(preview)).toBe("The effect is considerably larger on dark asphalt than on concrete.");
    expect(shownText("A word \uFFFC here")).toBe("A word here");
    expect(shownText("Cited \uE000.")).toBe("Cited.");
    // A fix right after the entry ("than" → "compared with") and one before it both apply to their own words.
    const texts = new Map([[S2, text]]);
    const after = issue({ key: "a", start: text.indexOf("than"), end: text.indexOf("than") + 4, flagged: "than", suggestions: ["compared with"], rule: "r1" });
    const before = issue({ key: "b", start: text.indexOf("a lot"), end: text.indexOf("a lot") + 5, flagged: "a lot", suggestions: ["considerably"], rule: "r2" });
    const { tr, applied } = applyAll(e.state, { texts }, [after, before]);
    expect(applied).toBe(2);
    e.view.dispatch(tr!);
    expect(paperSegments(e.state.doc)[0]!.text).toBe("The effect is considerably larger on dark asphalt\uFFFC compared with on concrete.\uE001");
    // The entry is still right after "asphalt".
    let entryAfter = "";
    e.state.doc.descendants((n, pos) => { if (n.type.name === "indexEntry") entryAfter = e.state.doc.textBetween(pos - 7, pos); });
    expect(entryAfter).toBe("asphalt");
  });

  test("the Fix all dialog and the finding card show the sentence without stand-in boxes", () => {
    const i1 = issue({ key: "x1", flagged: "a lot", suggestions: ["considerably"], previews: ["It is considerably larger\uFFFC."] });
    const i2 = issue({ key: "x2", flagged: "a lot", suggestions: ["considerably"], previews: ["Again considerably \uFFFC more."] });
    render(<ApplyAllDialog issues={[i1, i2]} onApply={() => {}} onCancel={() => {}} />);
    expect(screen.getByText("It is considerably larger.")).toBeTruthy();
    expect(screen.getByText("Again considerably more.")).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/[\uFFFC\uE000\uE001]/);
  });

  test("a low-confidence finding is drawn thinner and marked as worth a look", () => {
    const e = makeEditor(body());
    const texts = new Map(paperSegments(e.state.doc).map((s) => [s.segment_id, s.text]));
    e.view.dispatch(e.state.tr.setMeta(writingKey, { issues: [issue({ confidence: "low" })], texts, active: null, hidden: false }));
    const mark = e.view.dom.querySelector(".fo-wc-spelling");
    expect(mark?.classList.contains("fo-wc-maybe")).toBe(true);
    expect(mark?.getAttribute("data-wc-confidence")).toBe("low");
  });

  test("hidden underlines draw nothing", () => {
    const e = makeEditor(body());
    const texts = new Map(paperSegments(e.state.doc).map((s) => [s.segment_id, s.text]));
    e.view.dispatch(e.state.tr.setMeta(writingKey, { issues: [issue()], texts, active: null, hidden: true }));
    expect(e.view.dom.querySelector(".fo-wc")).toBeNull();
  });
});

function Harness({ editor, api }: { editor: Editor; api: WritingApi }) {
  const check = useWritingCheck(editor, api, "prj_01a232ba910774afa1d223b5757c9fff", DOC);
  return <WritingPanel editor={editor} api={api} check={check} projectId="prj_01a232ba910774afa1d223b5757c9fff" documentId={DOC} segment={S2} onProblem={(e) => { throw e; }} />;
}

describe("the writing panel", () => {
  test("explains, applies only on a click, ignores once, and passes axe", async () => {
    const e = makeEditor(body());
    const api = fakeApi([issue()]);
    const { container } = render(<Harness editor={e} api={api} />);
    await waitFor(() => expect(api.check).toHaveBeenCalledWith(expect.objectContaining({ deep: true })));
    await screen.findByText(/Grammar checked in depth/);
    expect(api.check.mock.calls[0]![0].segments).toHaveLength(3);
    expect(api.record).toHaveBeenCalled();
    // Nothing is applied before the student asks.
    expect(paperSegments(e.state.doc)[1]!.text).toContain("resluts");
    fireEvent.click(screen.getByRole("button", { name: /not in Folio's dictionary/ }));
    expect(screen.getByText(/Misspellings distract/)).toBeTruthy();
    // The paragraph's statistics moved to Word count (ADR-0062); the card shows the words and the fix.
    expect(screen.queryByText(/This paragraph/)).toBeNull();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    act(() => { fireEvent.click(screen.getByRole("button", { name: "Use “results”" })); });
    expect(paperSegments(e.state.doc)[1]!.text).toContain("results");
    expect(pendingOrigins(e)).toContainEqual({ segment_id: S2, origin: { type: "writing_check", rule: "spelling" } });
    fireEvent.click(screen.getByRole("button", { name: /not in Folio's dictionary/ }));
    fireEvent.click(screen.getByRole("button", { name: "Ignore once" }));
    // Folded, the card offers Apply and Ignore at once.
    await waitFor(() => expect(api.ignore).toHaveBeenCalledWith(expect.any(String), DOC, expect.objectContaining({ rule: "spelling", flagged: "resluts" })));
  });

  test("findings Folio is sure of come first; the others say they are only worth a look", async () => {
    const e = makeEditor(body());
    const api = fakeApi([
      issue({ key: "k2", start: 0, end: 3, flagged: "The", confidence: "low", message: "Maybe a name." }),
      issue(),
    ]);
    render(<Harness editor={e} api={api} />);
    await screen.findByText(/1 only worth a look/);
    const items = screen.getAllByRole("listitem").filter((li) => li.classList.contains("fo-wc-item"));
    expect(items[0]!.textContent).toContain("resluts");
    expect(items[1]!.textContent).toMatch(/worth a look/);
    fireEvent.click(screen.getByRole("button", { name: /Maybe a name/ }));
    expect(screen.getByText(/Folio is not sure here/)).toBeTruthy();
  });

  test("fixes are listed best first, each with the whole sentence it makes", async () => {
    const e = makeEditor(body());
    const api = fakeApi([issue({
      key: "k3", rule: "spelling", suggestions: ["results", "result"],
      previews: ["The results rose  by 12%.", "The result rose  by 12%."],
    })]);
    const { container } = render(<Harness editor={e} api={api} />);
    await screen.findByText(/Grammar checked in depth/);
    fireEvent.click(screen.getByRole("button", { name: /not in Folio's dictionary/ }));
    const fixes = screen.getByRole("list", { name: "Fixes, best first" });
    const buttons = Array.from(fixes.querySelectorAll("button"));
    expect(buttons.map((b) => b.textContent)).toEqual(["Use “results”", "Use “result”"]);
    expect(buttons[0]!.className).toContain("fo-primary");
    expect(fixes.textContent).toContain("The result rose");
    // The preview describes its button, so a screen reader hears the sentence it would make.
    const described = document.getElementById(buttons[1]!.getAttribute("aria-describedby")!);
    expect(described?.textContent).toBe("The result rose  by 12%.");
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("settings list the rules and the project's dictionary", async () => {
    const e = makeEditor(body());
    const api = fakeApi([]);
    const { container } = render(<Harness editor={e} api={api} />);
    await screen.findByText(/Nothing found/);
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    await screen.findByText("ngata");
    expect(screen.getByLabelText(/English/)).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: /Spelling/ }));
    await waitFor(() => expect(api.setRule).toHaveBeenCalledWith(expect.any(String), DOC, "spelling", false));
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("the writing summary", () => {
  test("shows found, gone and applied by kind, never a grade, and passes axe", async () => {
    const s: WritingSummary = {
      points: [
        { document_id: DOC, document_name: "Essay", revision: 2, at: 1, words: 400, open: [{ category: "spelling", count: 3 }], new_found: [{ category: "spelling", count: 3 }], no_longer_flagged: [] },
        { document_id: DOC, document_name: "Essay", revision: 5, at: 2, words: 420, open: [{ category: "spelling", count: 1 }], new_found: [], no_longer_flagged: [{ category: "spelling", count: 2 }] },
      ],
      applied: [{ category: "spelling", count: 1 }], applied_rules: [{ rule: "spelling", count: 1 }], ignored: 1, words_added: 2, rules_off: [],
    };
    const api = { ...fakeApi([]), summary: vi.fn(async () => s) };
    const { container } = render(<WritingSummaryView api={api} onProblem={(e) => { throw e; }} />);
    const row = await screen.findByRole("row", { name: /Spelling/ });
    expect(row.textContent).toContain("3");
    expect(row.textContent).toContain("2");
    expect(container.textContent).toMatch(/not a grade/);
    expect(container.textContent).not.toMatch(/%|score:/i);
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("bringing an issue into view", () => {
  test("clicking an issue scrolls to its own underline, also at the very start of a passage or of a quotation, never to the whole paper", async () => {
    const e = makeEditor(body());
    // Issues at the first character of a heading and of a paragraph inside a quotation: the
    // positions where the editor's own DOM lookup gives the passage's parent (the old bug).
    const atStart = issue({ key: "k-start", segment_id: S1, start: 0, end: 6, flagged: "Method", rule: "spelling", message: "Starts here." });
    const inQuote = issue({ key: "k-quote", segment_id: S4, start: 0, end: 3, flagged: "Its", message: "its/it's" });
    const info = issue({ key: "k-info", segment_id: S2, start: 0, end: 3, flagged: "The", severity: "info", message: "A long paragraph." });
    const api = fakeApi([atStart, inQuote, info]);
    render(<Harness editor={e} api={api} />);
    await screen.findByText("Starts here.");
    const scrolled: Element[] = [];
    if (!Element.prototype.scrollIntoView) Element.prototype.scrollIntoView = () => {};
    const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) { scrolled.push(this); });
    try {
      fireEvent.click(screen.getByText("Starts here.").closest("button")!);
      expect(scrolled.at(-1)?.getAttribute("data-wc")).toBe("k-start");
      expect(scrolled.at(-1)?.textContent).toBe("Method");
      fireEvent.click(screen.getByText("its/it's").closest("button")!);
      expect(scrolled.at(-1)?.getAttribute("data-wc")).toBe("k-quote");
      // Information has no underline: its passage is brought into view, not the editor.
      fireEvent.click(screen.getByText("A long paragraph.").closest("button")!);
      const last = scrolled.at(-1)!;
      expect(last).not.toBe(e.view.dom);
      expect(last.tagName).toBe("P");
      expect(last.textContent).toContain("The resluts rose");
      expect(scrolled.every((el) => el !== e.view.dom && !el.contains(e.view.dom))).toBe(true);
    } finally { spy.mockRestore(); }
  });
});

describe("apply all (ADR-0073)", () => {
  const twice = (): JSONContent[] => [
    { type: "paragraph", attrs: { segmentId: S1 }, content: [{ type: "text", text: "Its late and its cold." }] },
    { type: "paragraph", attrs: { segmentId: S2 }, content: [{ type: "text", text: "Its over." }] },
  ];
  const its = (key: string, seg: string, start: number): WritingIssue => issue({
    key, segment_id: seg, start, end: start + 3, rule: "its_it_s", category: "grammar", flagged: "Its", suggestions: ["It's"],
    message: "“Its” here means “it is”.", previews: ["It's … (whole sentence)"],
  });

  test("the same fix in many places is one undo step, each recorded on its own as a checker fix", () => {
    const e = makeEditor(twice());
    const texts = new Map(paperSegments(e.state.doc).map((s) => [s.segment_id, s.text]));
    const all = [its("a", S1, 0), its("b", S1, 13), its("c", S2, 0)];
    // "its cold" is lower case: another finding, not the same words.
    all[1] = { ...all[1]!, flagged: "its", suggestions: ["it's"] };
    expect([...fixGroups(all).values()].map((g) => g.length)).toEqual([2]);
    const chosen = [all[0]!, all[2]!];
    const out = applyAll(e.state, { texts }, chosen);
    expect(out.applied).toBe(2);
    e.view.dispatch(out.tr!);
    expect(paperSegments(e.state.doc).map((s) => s.text)).toEqual(["It's late and its cold.", "It's over."]);
    const origins = pendingOrigins(e);
    expect(origins).toContainEqual({ segment_id: S1, origin: { type: "writing_check", rule: "its_it_s", flagged: "Its", fix: "It's", at: 0 } });
    expect(origins).toContainEqual({ segment_id: S2, origin: { type: "writing_check", rule: "its_it_s", flagged: "Its", fix: "It's", at: 0 } });
    expect(origins.some((o) => o.origin.type === "typed")).toBe(false);
    // One undo puts both back.
    e.commands.undo();
    expect(paperSegments(e.state.doc).map((s) => s.text)).toEqual(["Its late and its cold.", "Its over."]);
  });

  test("a changed passage is skipped, never guessed", () => {
    const e = makeEditor(twice());
    const texts = new Map(paperSegments(e.state.doc).map((s) => [s.segment_id, s.text]));
    texts.set(S2, "Something else.");
    const out = applyAll(e.state, { texts }, [its("a", S1, 0), its("c", S2, 0)]);
    expect([out.applied, out.skipped]).toEqual([1, 1]);
  });

  test("the panel previews every change and lets the student untick any", async () => {
    const e = makeEditor(twice());
    const api = fakeApi([its("a", S1, 0), its("c", S2, 0)]);
    render(<Harness editor={e} api={api} />);
    await screen.findByText(/Grammar checked in depth/);
    fireEvent.click(screen.getAllByRole("button", { name: "Fix all 2" })[0]!);
    const dialog = await screen.findByRole("dialog", { name: /Apply the same fix 2 times/ });
    const boxes = within(dialog).getAllByRole("checkbox");
    expect(boxes).toHaveLength(2);
    expect(paperSegments(e.state.doc)[0]!.text).toBe("Its late and its cold.");
    fireEvent.click(boxes[1]!);
    const r = await axe.run(dialog, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    act(() => { fireEvent.click(within(dialog).getByRole("button", { name: "Apply 1 change" })); });
    expect(paperSegments(e.state.doc).map((s) => s.text)).toEqual(["It's late and its cold.", "Its over."]);
  });
});

// Hardening (ADR-0054) against fake cores: an OCR quotation's exact line is shown from OCR's word
// positions (and the whole picture on request), and a Glass Screen region names the words of the
// text it covers. The screens pass axe.
import { beforeAll, describe, expect, test, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { OcrCompare } from "./OcrCompare.tsx";
import { RegionWordsLine } from "./OcrWords.tsx";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { VisionApi } from "../data/vision.ts";

beforeAll(() => {
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

async function noAxeViolations(el: HTMLElement) {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
  expect(r.violations.map((v) => v.id)).toEqual([]);
}

const E = { id: "evd_1", text: "the old harbour wall", ocr: "unconfirmed", asset_id: "ast_1",
  locator: { page: 2, line_start: 3, line_end: 3, char_start: 40, char_end: 60 }, revision: 1 } as unknown as EvidenceView;

describe("OCR word positions", () => {
  test("the compare view shows the exact line OCR read the words from, and the whole picture on request", async () => {
    const crop = vi.fn(async () => ({ data_url: "data:image/png;base64,TElORQ==", region: [0.1, 0.4, 0.5, 0.05] as [number, number, number, number], page: 2 }));
    render(<OcrCompare e={E} picture={async () => "data:image/png;base64,UEFHRQ=="} crop={crop} onAnswer={async () => {}} onClose={() => {}} />);
    const dlg = await screen.findByRole("dialog", { name: "Compare with the picture" });
    const line = await within(dlg).findByRole("img", { name: /The line on page 2 the words were read from/ });
    expect(line).toHaveAttribute("src", "data:image/png;base64,TElORQ==");
    expect(within(dlg).getByText(/Exactly where OCR found these words/)).toBeInTheDocument();
    await userEvent.click(within(dlg).getByRole("button", { name: "Show the whole picture" }));
    expect(within(dlg).getByRole("img", { name: /picture the words were read from, page 2/ })).toHaveAttribute("src", "data:image/png;base64,UEFHRQ==");
    expect(crop).toHaveBeenCalledTimes(1);
    await noAxeViolations(dlg);
  });

  test("a file read before Folio kept word positions says so and shows the picture", async () => {
    const crop = async () => ({ data_url: null, reason: "Folio did not keep where OCR found each word in this file." });
    render(<OcrCompare e={E} picture={async () => "data:image/png;base64,UEFHRQ=="} crop={crop} onAnswer={async () => {}} onClose={() => {}} />);
    const dlg = await screen.findByRole("dialog", { name: "Compare with the picture" });
    expect(await within(dlg).findByText(/did not keep where OCR found each word/)).toBeInTheDocument();
    expect(within(dlg).getByRole("img", { name: /picture the words were read from/ })).toBeInTheDocument();
  });

  test("a Glass Screen region names the words of the source text it covers", async () => {
    const regionWords = vi.fn(async () => ({ kept: true, words: 4, char_start: 40, char_end: 60, text: "the old harbour wall" }));
    const api = { regionWords } as unknown as VisionApi;
    const { container } = render(<RegionWordsLine api={api} assetId="ast_1" area={{ page: 2, x: 0.1, y: 0.4, w: 0.5, h: 0.05 }} />);
    expect(await screen.findByText(/this region holds 4 words \(characters 40–60\)/)).toBeInTheDocument();
    expect(regionWords).toHaveBeenCalledWith("ast_1", 2, [0.1, 0.4, 0.5, 0.05]);
    await noAxeViolations(container);
  });
});

import { Editor } from "@tiptap/core";
import { paperExtensions } from "./paper/Paper.tsx";
import { pagePosition, pagesKey, sectionColumns, useLivePages } from "./paper/pagination.ts";
import { renderHook, waitFor } from "@testing-library/react";

const SA = "seg_01a232ba910774afa1d223b5757c9f01";
const SB = "seg_01a232ba910774afa1d223b5757c9f02";
const SC = "seg_01a232ba910774afa1d223b5757c9f03";
const para = (seg: string, text: string) => ({ type: "paragraph", attrs: { segmentId: seg }, content: [{ type: "text", text }] });
function paperEditor() {
  return new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content: [
    para(SA, "First passage of the paper."),
    { type: "sectionBreak", attrs: { kind: "continuous", setup: { columns: 2 } } },
    para(SB, "alpha beta gamma delta epsilon zeta eta theta"),
    { type: "sectionBreak", attrs: { kind: "continuous", setup: { columns: 1 } } },
    para(SC, "Back to one column."),
  ] } });
}

describe("live pagination", () => {
  test("a page start inside a passage falls at the nearest word, and boundaries and columns are drawn", async () => {
    const e = paperEditor();
    const start = { number: "2", segment_id: SB, at: 0.3, after: false, columns: 2 };
    const at = pagePosition(e.state.doc, start)!;
    const $p = e.state.doc.resolve(at);
    const before = $p.parent.textContent.slice(0, $p.parentOffset);
    expect(before.endsWith(" ")).toBe(true);
    expect(before.length).toBeGreaterThan(0);
    expect(pagePosition(e.state.doc, { ...start, segment_id: "seg_missing" })).toBeNull();
    expect(sectionColumns(e.state.doc, 1)).toEqual([1, 1, 2, 2, 1]);
    e.view.dispatch(e.state.tr.setMeta(pagesKey, { starts: [{ ...start, segment_id: SA, at: 0 }, start, { number: "3", segment_id: SC, at: 0, after: false, columns: 1 }], on: true, columns: 1 }));
    const lines = Array.from(e.view.dom.querySelectorAll(".fo-pageline")).map((x) => x.textContent);
    expect(lines).toEqual(["Page 2", "Page 3"]);
    // One-column blocks span the columns; the two-column passage flows in them.
    const spans = Array.from(e.view.dom.querySelectorAll(".fo-colspan")).map((x) => x.textContent ?? "");
    expect(spans.some((t) => t.includes("First passage"))).toBe(true);
    expect(spans.some((t) => t.includes("alpha beta"))).toBe(false);
    // The paper's text is unchanged by the boundaries.
    expect(e.getText()).not.toContain("Page 2");
    e.destroy();
  });

  test("the pages are asked for with the editor's current paper and counted", async () => {
    const e = paperEditor();
    const fetch = vi.fn(async () => ({ elapsed_ms: 5, pages: [{ number: "1", segment_id: SA, at: 0, after: false, columns: 1 }, { number: "2", segment_id: SC, at: 0, after: false, columns: 1 }] }));
    const { result } = renderHook(() => useLivePages(e as never, fetch, "doc_1", true, 1));
    await waitFor(() => expect(result.current).toEqual({ count: 2, fresh: true }));
    expect(fetch).toHaveBeenCalledWith("doc_1", expect.objectContaining({ type: "doc" }));
    expect(e.view.dom.querySelector(".fo-pageline")?.textContent).toBe("Page 2");
    e.destroy();
  });
});

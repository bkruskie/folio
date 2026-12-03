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

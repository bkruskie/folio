// Older figures are offered for conversion when the paper opens; nothing changes until the
// student confirms, and the preview shows the caption as written and the title kept.
import { afterEach, describe, expect, test, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import { OldFiguresBanner } from "./OldFigures.tsx";
import type { DocumentsApi } from "../../data/documents.ts";
import type { OldFigure } from "../../data/review.ts";

afterEach(cleanup);

const fig = (id: string, over: Partial<OldFigure> = {}): OldFigure => ({
  segment_id: id, caption_segments: [`${id}c`], caption_text: "Figure 1\nBlame by year\nNote. From Machines and blame (p. 45).",
  title: "Blame by year", page: "45", label_found: true, credit_found: true, refused: null, ...over,
});

function api(figures: OldFigure[]) {
  return { oldFigures: vi.fn(async () => ({ revision: 3, figures })) } as unknown as DocumentsApi & { oldFigures: ReturnType<typeof vi.fn> };
}

describe("older figures", () => {
  test("are listed with what converting keeps and converted only on the student's click", async () => {
    const a = api([fig("seg_a"), fig("seg_b", { caption_text: "Figure 2. Mine.", title: "Mine", page: null, credit_found: false }),
      fig("seg_c", { refused: "Its caption has more than 500 characters of your own words." })]);
    const onConvert = vi.fn(async () => {});
    const { container } = render(<OldFiguresBanner api={a} documentId="doc_1" revision={3} onConvert={onConvert} />);
    await screen.findByText(/This paper has 3 figures placed before Folio numbered/);
    expect(onConvert).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Show what changes" }));
    expect(screen.getAllByText("Title kept")).toHaveLength(2);
    expect(screen.getByText("Blame by year")).toBeTruthy();
    expect(screen.getByText("Mine")).toBeTruthy();
    expect(screen.getByText(/more than 500 characters/)).toBeTruthy();
    const r = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
    fireEvent.click(screen.getByRole("button", { name: "Convert 2 figures" }));
    await waitFor(() => expect(onConvert).toHaveBeenCalledWith(["seg_a", "seg_b"]));
  });

  test("a paper without older figures shows nothing; Not now hides the offer", async () => {
    const none = api([]);
    const { container, unmount } = render(<OldFiguresBanner api={none} documentId="doc_2" revision={1} onConvert={vi.fn()} />);
    await waitFor(() => expect(none.oldFigures).toHaveBeenCalled());
    expect(container.textContent).toBe("");
    unmount();
    const one = api([fig("seg_a")]);
    render(<OldFiguresBanner api={one} documentId="doc_3" revision={1} onConvert={vi.fn()} />);
    fireEvent.click(await screen.findByRole("button", { name: "Not now" }));
    expect(screen.queryByText(/placed before Folio/)).toBeNull();
  });

  test("a refusal from the core is shown and nothing is claimed", async () => {
    const onConvert = vi.fn(async () => { throw { summary: "This document changed since you opened it." }; });
    render(<OldFiguresBanner api={api([fig("seg_a")])} documentId="doc_4" revision={1} onConvert={onConvert} />);
    fireEvent.click(await screen.findByRole("button", { name: "Convert 1 figure" }));
    expect((await screen.findByRole("alert")).textContent).toContain("changed since you opened it");
  });
});

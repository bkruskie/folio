// The Source Manager and the style-change preview (ADR-0067): a real grid (one Tab stop, arrow
// keys, sortable headers), duplicates offered and merged only when the student says so, several
// sources checked at once with nothing ticked for them, exports, the reading summary in counts and
// dates, and a style change previewed before it is applied and switched back. Every screen is
// checked with axe by the shared test setup.
import { describe, expect, test, vi } from "vitest";
import { render, screen, within, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { subscription } from "../../data/transport.ts";
import type { ResearchApi } from "../../data/research.ts";
import type { SourceManagerView } from "../../contracts/SourceManagerView";
import type { SourceView } from "../../contracts/SourceView";
import type { StylePreview } from "../../contracts/StylePreview";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import { SourceManager } from "./SourceManager.tsx";
import { StyleChangeDialog } from "./StyleChangeDialog.tsx";
import { pageRanges } from "./ReadingSummary.tsx";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const S1 = "src_01a232ba910774afa1d223b5757c9fa1";
const S2 = "src_01a232ba910774afa1d223b5757c9fa2";
const A1 = "ast_01a232ba910774afa1d223b5757c9fa1";

const src = (id: string, title: string, family: string, year: string, extra: Partial<SourceView> = {}): SourceView => ({
  id, kind: "journal_article", asset_id: id === S1 ? A1 : null, revision: 3, created_at: 0, updated_at: 0,
  fields: { title, authors: [{ family, given: "M." }], issued: year, container_title: null, publisher: null, volume: null, issue: null, pages: null, doi: "10.1/x", isbn: null, url: null, retrieved: null },
  field_states: [{ field: "title", origin: "file", verified: false }, { field: "doi", origin: "file", verified: true }],
  missing: [], unverified: ["title"], ...extra,
});
const steps = (n: number) => [1, 2, 3, 4, 5, 6].map((step) => ({ step, name: "", status: step <= n ? "done" as const : "waiting" as const, yours: step === 5, detail: "" }));

function view(): SourceManagerView {
  return {
    style: "apa7",
    sources: [
      { source: src(S1, "Thresholds and responsibility", "Lindqvist", "2024"), year: "2024", steps: steps(4), evidence: 2, last_read: Date.UTC(2026, 10, 30), file_name: "lindqvist.pdf",
        used: [{ document_id: "doc_1", document_name: "Essay", segment_id: "seg_1", kind: "citation", citation_id: "cit_1", snippet: "As argued in the literature" }] },
      { source: src(S2, "Thresholds and Responsibility: A Review", "Lindqvist", "2024", { marks: ["contested"] }), year: "2024", steps: steps(1), evidence: 0, last_read: null, file_name: null, used: [] },
    ],
    duplicates: [{ a: S1, b: S2, reasons: ["same_doi"], shared_words: 2, title_words: 3 }],
    merged: [],
  };
}

function api(over: Partial<SourceMgrApi> = {}): SourceMgrApi {
  return {
    manager: vi.fn(async () => view()),
    exportText: vi.fn(async () => ({ text: "@article{x}", extension: "bib", lost: [] })),
    exportDialog: vi.fn(async () => {}),
    onExported: () => subscription(() => {}),
    merge: vi.fn(async () => ({ merged_id: S2, into_id: S1, title: null, at: 0, reason: null, moved: { evidence: 0, citations: 0, figures: 0, concepts: 0, papers: 0, fields: [] } })),
    meanings: vi.fn(async () => (["gold", "sage", "sky", "rose", "lilac"] as const).map((c, i) => ({ colour: c, name: c === "sky" ? "Ask in class" : "", default_key: ["key_point", "agree", "question", "disagree", "definition"][i]! }))),
    setMeanings: vi.fn(async () => []),
    reading: vi.fn(async (id: string) => ({ source_id: id, has_file: true, opened: 2, pages_viewed: [1, 2, 3, 7], pages_total: 12,
      highlights: [{ colour: "sky" as const, count: 3 }, { colour: "lilac" as const, count: 1 }], notes: 1, evidence: [{ kind: "quote" as const, count: 2 }], claims: 1,
      used: [], first_at: Date.UTC(2026, 10, 1), last_at: Date.UTC(2026, 10, 30), paused_ever: false })),
    timeline: vi.fn(async () => ({ moments: [], truncated: false, paused_ever: false })),
    stylePreview: vi.fn(),
    styleChanges: vi.fn(async () => []),
    changeStyle: vi.fn(async () => ({})),
    linkTyped: vi.fn(async () => ({ revision: 9, citation_id: "cit_9" })),
    watch: () => subscription(() => {}),
    ...over,
  };
}

describe("Source Manager", () => {
  test("is a grid with one Tab stop, arrow keys and sortable columns", async () => {
    const user = userEvent.setup();
    render(<SourceManager api={api()} research={null} projectId={PID} onClose={() => {}} />);
    const grid = await screen.findByRole("grid", { name: "Sources" });
    expect(within(grid).getAllByRole("row")).toHaveLength(3);
    const tabbable = grid.querySelectorAll("[tabindex='0']");
    expect(tabbable).toHaveLength(1);
    // Sorted by title, ascending; the header says so.
    expect(within(grid).getByRole("columnheader", { name: /Title/ })).toHaveAttribute("aria-sort", "ascending");
    (tabbable[0] as HTMLElement).focus();
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement?.textContent).toContain("Thresholds and responsibility");
    await user.keyboard("{ArrowRight}{ArrowRight}");
    expect(document.activeElement?.textContent).toBe("2024");
    // The chosen source's reading summary: counts and dates, never time spent.
    expect(await screen.findByText("1–3, 7 (of 12)")).toBeInTheDocument();
    expect(screen.getByText(/Ask in class: 3/)).toBeInTheDocument();
    expect(screen.getByText(/Definition: 1/)).toBeInTheDocument();
    expect(screen.getByText(/time with a source open is not counted as reading/)).toBeInTheDocument();
    // Sorting by year from the header.
    await user.click(within(grid).getByRole("button", { name: /Year/ }));
    expect(within(grid).getByRole("columnheader", { name: /Year/ })).toHaveAttribute("aria-sort", "ascending");
  });

  test("offers duplicates and merges only when the student confirms", async () => {
    const user = userEvent.setup();
    const a = api();
    render(<SourceManager api={a} research={null} projectId={PID} onClose={() => {}} />);
    await user.click(await screen.findByRole("button", { name: /Review:/ }));
    const dlg = screen.getByRole("dialog", { name: "Merge two sources" });
    expect(within(dlg).getByText(/Offered because: the same DOI/)).toBeInTheDocument();
    expect(a.merge).not.toHaveBeenCalled();
    await user.type(within(dlg).getByRole("textbox", { name: /Why/ }), "Imported twice");
    await user.click(within(dlg).getByRole("button", { name: "Merge" }));
    await waitFor(() => expect(a.merge).toHaveBeenCalledOnce());
    const [, keep, gone, take, reason] = (a.merge as ReturnType<typeof vi.fn>).mock.calls[0]!;
    expect([keep.id, gone.id, take, reason]).toEqual([S1, S2, [], "Imported twice"]);
  });

  test("checks several sources with nothing ticked for the student, and exports", async () => {
    const user = userEvent.setup();
    const verify = vi.fn(async (_p: string, s: SourceView) => s);
    const research = { verifySource: verify } as unknown as ResearchApi;
    const a = api();
    render(<SourceManager api={a} research={research} projectId={PID} onClose={() => {}} />);
    const grid = await screen.findByRole("grid");
    await user.click(within(grid).getByRole("checkbox", { name: "Select every source shown" }));
    await user.click(screen.getByRole("button", { name: "Check 2 selected" }));
    const dlg = screen.getByRole("dialog", { name: "Check several sources" });
    const boxes = within(dlg).getAllByRole("checkbox");
    expect(boxes.every((b) => !(b as HTMLInputElement).checked)).toBe(true);
    await user.click(boxes[0]!);
    await user.click(within(dlg).getByRole("button", { name: "Mark 1 checked" }));
    await waitFor(() => expect(verify).toHaveBeenCalledWith(PID, expect.objectContaining({ id: expect.any(String) }), ["title"], true));
    await user.click(screen.getByRole("button", { name: /Export/ }));
    await user.click(screen.getByRole("menuitem", { name: /BibTeX/ }));
    await waitFor(() => expect(a.exportDialog).toHaveBeenCalledWith("bibtex", undefined, undefined));
  });
});

describe("Change citation style", () => {
  const preview: StylePreview = {
    document_id: "doc_1", revision: 7, from: "apa7", to: "mla9", changed: 3,
    citations: [
      { citation_id: "cit_1", segment_id: "seg_1", before: "(Lindqvist, 2024, p. 3)", after: "(Lindqvist 3)", changed: true, snippet: "As argued" },
      { citation_id: "cit_2", segment_id: "seg_2", before: "[1]", after: "[1]", changed: false, snippet: "Later" },
    ],
    references: [{ source_id: S1, before: [{ text: "Lindqvist, M. (2024). ", italic: false }, { text: "Thresholds", italic: true }], after: [{ text: "Lindqvist, Maja. ", italic: false }, { text: "Thresholds", italic: true }], changed: true }],
    needs: [{ kind: "field", source_id: S2, title: "Machines", what: "publisher", segment_id: null }, { kind: "page", source_id: S1, title: "Thresholds", what: "page number", segment_id: "seg_3" }],
    typed: [{ segment_id: "seg_4", text: "(Okafor, 2021, p. 9)", occurrence: 0, narrative: false, names: "Okafor", year: "2021", page: "9", candidates: [S2], snippet: "The record agrees" }],
    layout: [{ key: "reference_heading", before: "References", after: "Works Cited" }, { key: "title_page", before: "apa_title_page", after: "mla_heading" }],
    notes_on_export: false,
  };
  const paper = (rewrite: PaperChrome["rewrite"]) => ({ documentId: "doc_1", readOnly: false, settings: { style: "apa7" }, rewrite } as unknown as PaperChrome);

  test("shows before and after, what is missing, typed citations and layout; applies and switches back", async () => {
    const user = userEvent.setup();
    const rewrite = vi.fn(async (run: (r: number) => Promise<unknown>) => { await run(7); });
    const a = api({ stylePreview: vi.fn(async () => preview) });
    const goTo = vi.fn();
    const close = vi.fn();
    render(<StyleChangeDialog api={a} projectId={PID} paper={paper(rewrite)} initial="mla9" sources={[src(S1, "Thresholds", "Lindqvist", "2024"), src(S2, "Machines", "Okafor", "2021")]}
      onClose={close} onGoTo={goTo} />);
    const dlg = await screen.findByRole("dialog", { name: "Change citation style" });
    expect(await within(dlg).findByText("3 places change")).toBeInTheDocument();
    expect(within(dlg).queryByText("Later")).toBeNull();
    await user.click(within(dlg).getByRole("button", { name: /\(Lindqvist, 2024, p. 3\) becomes \(Lindqvist 3\)/ }));
    expect(goTo).toHaveBeenCalledWith("seg_1");
    expect(within(dlg).getByText("Machines: publisher")).toBeInTheDocument();
    expect(within(dlg).getByText(/A quotation from Thresholds has no page number/)).toBeInTheDocument();
    expect(within(dlg).getByText(/Reference heading: “References” → “Works Cited”/)).toBeInTheDocument();
    expect(within(dlg).getByText(/First page: APA title page → MLA heading block/)).toBeInTheDocument();
    // A typed citation is linked only when the student presses Link.
    expect(a.linkTyped).not.toHaveBeenCalled();
    await user.click(within(dlg).getByRole("button", { name: "Link" }));
    await waitFor(() => expect(a.linkTyped).toHaveBeenCalledWith(PID, "doc_1", 7, { segment_id: "seg_4", text: "(Okafor, 2021, p. 9)", occurrence: 0, source_id: S2, locator: "9" }));
    await user.click(within(dlg).getByRole("button", { name: "Apply MLA 9" }));
    await waitFor(() => expect(a.changeStyle).toHaveBeenCalledWith(PID, "doc_1", 7, "mla9", 3));
    const done = await screen.findByRole("dialog", { name: "The paper now uses MLA 9." });
    await user.click(within(done).getByRole("button", { name: "Switch back to APA 7" }));
    await waitFor(() => expect(a.changeStyle).toHaveBeenLastCalledWith(PID, "doc_1", 7, "apa7", 0));
    expect(close).toHaveBeenCalled();
  });
});

test("page ranges read as a reader writes them", () => {
  expect(pageRanges([1, 2, 3, 5, 7, 8])).toBe("1–3, 5, 7–8");
  expect(pageRanges([])).toBe("");
});

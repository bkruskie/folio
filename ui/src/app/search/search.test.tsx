// Search everything (ADR-0063) against a fake core: results grouped with snippets highlighted,
// AI labelled, the count announced, arrow keys from the box through the results, filters sent as
// asked, a result opening its place; the library search includes only chosen projects. Axe-clean.
import { describe, expect, test, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import axe from "axe-core";
import type { FindQuery } from "../../contracts/FindQuery";
import type { FindResults } from "../../contracts/FindResults";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import { snippetParts, type SearchApi } from "../../data/search.ts";
import { Announcer } from "../../components/guide.tsx";
import { SearchPanel } from "./SearchPanel.tsx";
import { LibrarySearch } from "./LibrarySearch.tsx";

const RESULTS: FindResults = {
  query: "erosion", total: 3, elapsed_ms: 4,
  groups: [
    { kind: "paper", label: "Your paper", total: 1, hits: [{ kind: "paper", title: "Essay", snippet: "coastal erosion is", place: { document_id: "doc_1", segment_id: "seg_1" }, at: 1, person: null, ai: false }] },
    { kind: "source_text", label: "Source text", total: 1, hits: [{ kind: "source_text", title: "coast.pdf", snippet: "drive erosion", place: { asset_id: "ast_1", page: 3, char_start: 10, char_end: 40 }, at: 1, person: null, ai: false }] },
    { kind: "ai", label: "AI", total: 1, hits: [{ kind: "ai", title: "AI answer", snippet: "walls increase erosion", place: { session_id: "ais_1" }, at: 1, person: "assistant", ai: true }] },
  ],
};

function api(over: Partial<SearchApi> = {}): SearchApi & { everything: ReturnType<typeof vi.fn> } {
  return {
    everything: vi.fn(async (_q: FindQuery) => RESULTS),
    people: async () => [{ id: "psn_1", name: "Sam" }],
    library: async () => ({ query: "x", projects: [], not_shared: 0, elapsed_ms: 1 }),
    shared: async () => [],
    share: vi.fn(async () => ({})),
    ...over,
  } as SearchApi & { everything: ReturnType<typeof vi.fn> };
}

describe("search everything", () => {
  test("snippets split into plain and matched runs", () => {
    expect(snippetParts("a b c")).toEqual([{ text: "a ", match: false }, { text: "b", match: true }, { text: " c", match: false }]);
  });

  test("groups, highlights, AI label, announcement, keyboard and opening a result", async () => {
    const a = api();
    const opened = vi.fn();
    render(<><Announcer /><SearchPanel api={a} open onClose={() => {}} onOpen={opened} assets={[]} /></>);
    fireEvent.change(screen.getByRole("searchbox", { name: "Search everything in this project" }), { target: { value: "erosion" } });
    await screen.findByRole("heading", { name: /Source text/ });
    expect(screen.getByRole("heading", { name: /Your paper/ })).toBeTruthy();
    expect(screen.getByRole("heading", { name: /AI conversations/ })).toBeTruthy();
    expect(document.querySelectorAll("mark.fo-find-mark").length).toBe(3);
    expect(screen.getByText("AI")).toBeTruthy();
    await waitFor(() => expect(screen.getByTestId("announcer").textContent).toContain("3 results in 3 groups"));
    // Arrow keys: from the box into the results.
    const box = screen.getByRole("searchbox", { name: "Search everything in this project" });
    box.focus();
    fireEvent.keyDown(box, { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toContain("Essay");
    fireEvent.keyDown(document.activeElement!, { key: "ArrowDown" });
    expect(document.activeElement?.textContent).toContain("coast.pdf");
    fireEvent.click(document.activeElement!);
    await waitFor(() => expect(opened).toHaveBeenCalled());
    expect(opened.mock.calls[0]![0].place.page).toBe(3);
    const r = await axe.run(document.body, { rules: { region: { enabled: false } } });
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("filters are sent as chosen", async () => {
    const a = api();
    render(<SearchPanel api={a} open onClose={() => {}} onOpen={() => {}} assets={[{ id: "ast_9", name: "coast.pdf" } as never]} />);
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "\"sea walls\"" } });
    fireEvent.change(screen.getByLabelText("Kind"), { target: { value: "note" } });
    fireEvent.change(screen.getByLabelText("Source"), { target: { value: "ast_9" } });
    fireEvent.change(screen.getByLabelText("Written by"), { target: { value: "assistant" } });
    fireEvent.click(screen.getByLabelText("Include earlier versions of the paper"));
    await waitFor(() => {
      const q = a.everything.mock.calls.at(-1)![0] as FindQuery;
      expect(q).toMatchObject({ text: "\"sea walls\"", kinds: ["note"], source: "ast_9", person: "assistant", versions: true });
    });
  });
});

describe("library search", () => {
  test("only included projects are searched; including one is a recorded choice", async () => {
    const share = vi.fn(async () => ({}));
    const a = api({
      share,
      library: async () => ({ query: "tide", not_shared: 1, elapsed_ms: 2, projects: [{ project_id: "prj_1", project_name: "Coasts", name_matched: false, total: 2, problem: null,
        hits: [{ kind: "paper", title: "Essay", snippet: "the tide", place: {}, at: null, person: null, ai: false }] }] }),
    });
    const projects = [{ id: "prj_1", name: "Coasts", status: "active" }, { id: "prj_2", name: "Trade", status: "active" }] as ProjectSummary[];
    const open = vi.fn();
    render(<LibrarySearch api={a} projects={projects} onOpenProject={open} />);
    expect(screen.getByText(/No project is included yet/)).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Coasts"));
    await waitFor(() => expect(share).toHaveBeenCalledWith("prj_1", true));
    fireEvent.change(screen.getByRole("searchbox", { name: "Search the included projects" }), { target: { value: "tide" } });
    const hit = await screen.findByRole("button", { name: /Coasts/ });
    expect(screen.getByText(/1 project is not included/)).toBeTruthy();
    fireEvent.click(hit);
    expect(open).toHaveBeenCalledWith("prj_1");
  });
});

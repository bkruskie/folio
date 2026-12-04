// Statistics, the overview and the class review (ADR-0071): charts with table alternatives and
// keyboard drill-downs, no percentages or scores, honest "unclassified", the class list sorts,
// filters and checks fingerprints from a CSV, and every screen passes axe.
import { describe, expect, test, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { Statistics } from "./Statistics.tsx";
import { Overview } from "./Overview.tsx";
import { ClassReview } from "./ClassReview.tsx";
import { parseCheckpointCsv, rowFor, type ClassList, type ClassRow, type InsightApi, type Overview as OverviewData, type PersonStats, type Statistics as Stats } from "../../data/insight.ts";

const origins = (v: Partial<Record<string, number>>) => (["typed", "pasted", "imported", "quoted", "ai_accepted", "ai_revised", "folio_tool", "copied_within", "restored", "mixed", "unclassified"] as const)
  .map((o) => ({ origin: o, chars: v[o] ?? 0, more: 0, entries: v[o] ? [{ document_id: "doc_1", segment_id: `seg_${o}`, revision: 2, at: 1_764_000_000_000, person: "psn_a", origin: o, chars: v[o]!, sample: `words ${o}` }] : [] }));
const person = (key: string, name: string, o: Partial<Record<string, number>>): PersonStats => ({
  key, name, fingerprint: null, origins: origins(o), chars: Object.values(o).reduce((a, b) => a! + b!, 0)!,
  activity: [{ day: 1_764_028_800_000, kind: "writing", events: 4 }, { day: 1_764_115_200_000, kind: "reading", events: 2 }],
  pastes: [{ at: 1_764_030_000_000, kind: "pasted", document_id: "doc_1", segment_id: "seg_p", revision: 3, record_id: null, label: "https://example.org", inserted: 40 }],
  pastes_more: 0,
  reading: { sources_opened: 2, times_opened: 3, pages_viewed: 5, highlights: [{ colour: "gold", count: 2 }], highlights_removed: 0, notes: 1, evidence: [{ colour: "quote", count: 1 }],
    moments: [{ at: 1_764_031_000_000, action: "opened", asset_id: "ast_1", source_id: null, record_id: "ast_1", label: "Smith 2020", page: null, colour: null, evidence_kind: null }], more: 0 },
});
const stats: Stats = {
  people: [person("psn_a", "Ana", { typed: 120, ai_accepted: 30, unclassified: 5 }), person("psn_b", "Ben", { typed: 60, pasted: 40 })],
  group: true, total_chars: 255, ai_passages: [], notes: [{ code: "unexplained", n: 5 }], events: 42,
};
const overview: OverviewData = {
  papers: [{ id: "doc_1", name: "Essay", title: "Bridges", author: "Ana", style: "apa7", words: 400, revision: 9 }],
  record: { events: 42, fingerprint: "a".repeat(64), intact: true, broken_at: null, data_agrees: true, data_problems: [], data_problem_count: 0, papers_not_covered: 0,
    checkpoints: [{ at: 1_764_000_000_000, fingerprint: "b".repeat(64), events: 20, note: null, still_in_record: true }], combinations_checked: 0, combination_problem: null, key_breaks: [] },
  checks: [
    { check: "citations", ran: true, open: 1, more: 0, figures: [["units", 3], ["fully_checked", 2], ["waiting", 0]], findings: [{ kind: "missing_page", problem: true, message: "A quotation has no page.", record_id: "clm_1", document_id: null, segment_id: null, start: null, end: null }] },
    { check: "writing", ran: true, open: 0, more: 0, figures: [], findings: [] },
    { check: "originality", ran: false, open: 0, more: 0, figures: [], findings: [] },
    { check: "accessibility", ran: true, open: 1, more: 0, figures: [], findings: [{ kind: "picture_without_alt", problem: false, message: "", record_id: null, document_id: "doc_1", segment_id: "seg_img", start: null, end: null }] },
  ],
  ai: { sessions: 1, exchanges: 2, models: [{ model: "qwen", version: "2.5", backend: "llama.cpp", sessions: 1 }], inference_ms: 90_000, tokens_in: null, tokens_out: null,
    suggestions_made: 1, accepted: 1, partly_accepted: 0, modified: 0, rejected: 0, undecided: 0, deleted_sessions: 0, help: [],
    passages: [{ document_id: "doc_1", segment_id: "seg_ai", revision: 4, at: 1_764_000_000_000, person: "psn_a", suggestion_id: "sg", inserted: 30, kept: 30, outcome: "kept" }] },
  handoffs: { group: false, members: [], handoffs: [], key_changes: [], combinations: [], unresolved: [], key_breaks: [] },
};
const row = (i: number, over: Partial<ClassRow>): ClassRow => ({
  index: i, file_name: `s${i}.folio`, status: "intact", status_detail: null, project_name: "P", people: [], group: false, paper_title: `Paper ${i}`, author: `Student ${i}`,
  papers: 1, words: 100 * (i + 1), style: "apa7", events: 30, fingerprint: "c".repeat(64), exported_at: 0, checkpoints: 1, checkpoints_continued: 1,
  citations_open: i, writing_open: 0, originality_open: null, accessibility_open: 0, ai_sessions: i, ai_passages: 0, exports: 1, submitted: [], ...over,
});
const classList: ClassList = { folder: "week 3", running: false, done: 3, total: 3, submitted_folder: null, submitted_files: 0,
  rows: [row(0, { author: "Zoe" }), row(1, { status: "altered", status_detail: "This package was altered after it was made." }), row(2, { author: "Amir" })] };

function api(over: Partial<InsightApi> = {}): InsightApi {
  return {
    statistics: async () => stats, overview: async () => overview,
    entries: async () => ({ entries: [{ n: 7, at: 1_764_029_000_000, event_type: "segment.edited", record_id: "seg_x", document_id: "doc_1", segment_id: "seg_x", asset_id: null }], more: 0 }),
    classList: async () => classList,
    classAnchor: async (index, fp) => ({ index, found_at: fp.startsWith("c") ? 12 : null, events: 30, well_formed: fp.length === 64 }),
    openRow: async () => {}, reviewSeveral: async () => {},
    ...over,
  };
}

describe("statistics", () => {
  test("charts per person with a table alternative, a drill-down to the passages, and no percentages", async () => {
    const user = userEvent.setup();
    const passage = vi.fn();
    const { container } = render(<Statistics api={api()} go={{ passage }} />);
    await screen.findByText("Final text by origin");
    // The screen-reader summary names every origin's count.
    expect(container.textContent).toMatch(/255 characters of final text/);
    expect(container.textContent).toMatch(/Unclassified: 5/);
    expect(container.textContent).toMatch(/not explained by the passage history/);
    expect(container.textContent).not.toMatch(/%/);
    // A segment is a button; choosing it lists its passages with a way to go there.
    await user.click(screen.getAllByRole("button", { name: /AI suggestion, accepted as given: 30 characters/ })[0]!);
    const drill = screen.getByRole("region", { name: /AI suggestion, accepted as given: the passages/ });
    await user.click(within(drill).getByRole("button", { name: /Go to/ }));
    expect(passage).toHaveBeenCalledWith("doc_1", "seg_ai_accepted");
    // The table shows the same figures.
    const origin = screen.getByRole("figure", { name: "Final text by origin" });
    await user.click(within(origin).getByRole("button", { name: "Table" }));
    const table = within(origin).getByRole("table");
    expect(within(table).getByRole("rowheader", { name: "Ana" })).toBeTruthy();
    expect(table.textContent).toMatch(/120 characters/);
    // Activity: a column, by keyboard, opens the recorded events.
    const col = screen.getAllByRole("button", { name: /Writing: 8 recorded actions/ })[0]!;
    col.focus();
    await user.keyboard("{Enter}");
    expect((await screen.findAllByText("segment.edited")).length).toBeGreaterThan(0);
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("overview", () => {
  test("record, checks, AI use and hand-offs, each open issue going to its spot", async () => {
    const user = userEvent.setup();
    const passage = vi.fn();
    const record = vi.fn();
    const { container } = render(<Overview api={api()} go={{ passage, record }} review onClose={() => {}} onBackToClass={() => {}} />);
    await screen.findByText(/Every one of its 42 events checks out/);
    expect(screen.getByText(/has not run the originality check/)).toBeTruthy();
    expect(screen.getByRole("button", { name: "Class list" })).toBeTruthy();
    await user.click(screen.getAllByRole("button", { name: "Show 1 issue", expanded: false })[0]!);
    await user.click(within(screen.getByText("A quotation has no page.").closest("li")!).getByRole("button", { name: /Go to/ }));
    expect(record).toHaveBeenCalledWith("clm_1");
    expect(screen.getByText(/One person worked on this project/)).toBeTruthy();
    expect(screen.getByText("Kept as given")).toBeTruthy();
    await screen.findByText("Final text by origin");
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("key breaks", () => {
  test("a key no one confirmed is said in plain words in the record and the hand-offs", async () => {
    const kb = { id: "kbr_1", person_id: "psn_b", name: "Ben", new_person_id: "psn_c", old_fingerprint: "AAAA-BBBB", new_fingerprint: "CCCC-DDDD", reason: "laptop stolen", at: 1_764_000_000_000, events_before: 11, words: "" };
    const data = { ...overview, record: { ...overview.record, key_breaks: [kb] }, handoffs: { ...overview.handoffs, group: true, key_breaks: [kb], unresolved: ["key_break:Ben"] } };
    const { container } = render(<Overview api={api({ overview: async () => data })} go={{}} review onClose={() => {}} />);
    expect((await screen.findAllByText(/Ben continued under a new key \(CCCC-DDDD\).*from event 12.*laptop stolen/)).length).toBe(2);
    expect(screen.getByText(/Ben continued under a key no one has confirmed/)).toBeTruthy();
    await screen.findByText("Final text by origin");
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });
});

describe("class review", () => {
  test("sorts, filters, opens a row and checks fingerprints from a CSV", async () => {
    const user = userEvent.setup();
    const openRow = vi.fn(async () => {});
    const { container } = render(<ClassReview api={api({ openRow })} onClose={() => {}} />);
    await screen.findByText("Zoe");
    const names = () => screen.getAllByRole("rowheader").map((h) => h.querySelector("strong")?.textContent);
    expect(names()).toEqual(["Amir", "Student 1", "Zoe"]);
    await user.click(screen.getByRole("button", { name: /^Words/ }));
    await user.click(screen.getByRole("button", { name: /^Words/ }));
    expect(names()).toEqual(["Amir", "Student 1", "Zoe"]);
    expect(screen.getByText("This package was altered after it was made.")).toBeTruthy();
    // An altered file cannot be opened; the others can.
    expect(screen.queryByRole("button", { name: /Open Student 1.s project/ })).toBeNull();
    await user.click(screen.getByRole("button", { name: /Open Zoe's project/ }));
    expect(openRow).toHaveBeenCalledWith(0);
    await user.type(screen.getByRole("searchbox"), "amir");
    expect(names()).toEqual(["Amir"]);
    await user.clear(screen.getByRole("searchbox"));
    // Fingerprints from a file: by student name or file name.
    const input = container.querySelector<HTMLInputElement>("input[type=file]")!;
    const csv = new File([`student,fingerprint\nZoe,${"c".repeat(64)}\ns2.folio,${"d".repeat(64)}\nNobody,${"e".repeat(64)}\n`], "cp.csv", { type: "text/csv" });
    await user.upload(input, csv);
    expect(await screen.findByText(/Continues \(event 12 of 30\)/)).toBeTruthy();
    expect(screen.getByText("Not in this record")).toBeTruthy();
    expect(screen.getByText(/2 fingerprints checked; 1 name not in the list: Nobody/)).toBeTruthy();
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("CSV lines and row matching", () => {
    const { rows, skipped } = parseCheckpointCsv(`name;fp\n"Ana Lee";${"A".repeat(64)}\nno fingerprint here\n`);
    expect(rows).toEqual([{ key: "Ana Lee", fingerprint: "a".repeat(64) }]);
    expect(skipped).toBe(1);
    expect(rowFor(classList.rows, "s2")?.index).toBe(2);
    expect(rowFor(classList.rows, " zoe ")?.index).toBe(0);
  });
});

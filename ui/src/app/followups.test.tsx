// The use-case follow-ups (ADR-0053) against fake cores: the draft journal sends only what
// changed and offers words back, files are cited from what Folio found in them, the sources list
// filters and sorts, review mode says what it is, OCR words are compared with the picture,
// cautions on sources show in the references, the "set aside" reason is asked in a dialog, and
// arrow keys move between paper tabs.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Editor } from "@tiptap/core";
import { paperExtensions, paperTabKeys } from "./paper/Paper.tsx";
import { DraftJournal, journalWrite } from "./paper/journal.ts";
import { DraftRecovery, draftHeadline } from "./paper/DraftRecovery.tsx";
import { fieldsFromDetection } from "./paper/citeFile.ts";
import { FILTER_FROM, NO_QUERY, SourceFilter, filterSources, type SourceFacts } from "./SourceFilter.tsx";
import { ReviewBanner } from "./ReviewBanner.tsx";
import { OcrBadge, OcrCompare } from "./OcrCompare.tsx";
import { ReasonDialog } from "./ReasonDialog.tsx";
import { ReferenceList } from "./CitationCheck.tsx";
import { SourceMarks } from "./SourceMarks.tsx";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { DraftJournalWrite } from "../contracts/DraftJournalWrite";
import type { EvidenceView } from "../contracts/EvidenceView";
import type { FileDetection } from "../contracts/FileDetection";
import type { SourceView } from "../contracts/SourceView";

beforeAll(() => {
  const rect = () => ({ x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) }) as DOMRect;
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = rect;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});
let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; vi.useRealTimers(); });

const p = (seg: string, text: string) => ({ type: "paragraph", attrs: { segmentId: seg }, content: [{ type: "text", text }] });
const SEG_A = "seg_01a232ba910774afa1d223b5757c9f01";
const SEG_B = "seg_01a232ba910774afa1d223b5757c9f02";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";

describe("the draft journal", () => {
  test("only the blocks that changed are sent, with the order only when it changed", async () => {
    const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content: [p(SEG_A, "First."), p(SEG_B, "Second.")] } });
    editors.push(e);
    await new Promise((r) => setTimeout(r, 0));
    const sent: DraftJournalWrite[] = [];
    const j = new DraftJournal(DOC, 4, e.state.doc, new Set([SEG_A, SEG_B]), async (w) => { sent.push(w); }, async () => {},
      () => ({ doc: e.state.doc, origins: [] }));
    j.enabled = true;
    // Nothing changed: nothing but an empty write.
    expect(journalWrite(DOC, (j as unknown as { base: never }).base, e.state.doc, 1, []).blocks).toEqual([]);
    e.commands.setTextSelection(e.state.doc.content.size - 1);
    e.commands.insertContent(" More words.");
    await j.write();
    expect(sent).toHaveLength(1);
    expect(sent[0]!.base_revision).toBe(4);
    expect(sent[0]!.order).toBeNull();
    expect(sent[0]!.blocks).toHaveLength(1);
    expect(JSON.stringify(sent[0]!.blocks[0])).toContain("Second. More words.");
    expect(j.sent).toBe(sent[0]!.seq);
  });

  test("a change is journaled within a quarter second while typing goes on", async () => {
    vi.useFakeTimers();
    const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), content: { type: "doc", content: [p(SEG_A, "First.")] } });
    editors.push(e);
    await vi.advanceTimersByTimeAsync(1);
    const send = vi.fn(async () => {});
    const j = new DraftJournal(DOC, 1, e.state.doc, new Set([SEG_A]), send, async () => {}, () => ({ doc: e.state.doc, origins: [] }));
    j.changed();
    await vi.advanceTimersByTimeAsync(300);
    expect(send).not.toHaveBeenCalled(); // not before the student has answered any offer
    j.enabled = true;
    j.changed(); j.changed();
    await vi.advanceTimersByTimeAsync(249);
    expect(send).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2);
    expect(send).toHaveBeenCalledTimes(1);
  });

  test("words kept from before Folio closed are offered, never applied without the student", async () => {
    const offer = { document_id: DOC, base_revision: 3, journaled_at: Date.now(), words_added: 9, words_removed: 0, passages: 1, preview: "These words were typed in the second before it." };
    expect(draftHeadline(offer)).toMatch(/^Recover 9 words typed before Folio closed/);
    expect(draftHeadline({ ...offer, words_added: 0, passages: 2 })).toMatch(/^Recover changes to 2 passages/);
    const recover = vi.fn();
    const discard = vi.fn();
    render(<DraftRecovery offer={offer} onRecover={recover} onDiscard={discard} />);
    expect(screen.getByText(/typed in the second before it/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Recover" }));
    expect(recover).toHaveBeenCalled();
    await userEvent.click(screen.getByRole("button", { name: "Discard them" }));
    expect(discard).toHaveBeenCalled();
  });
});

describe("cite a file before its source details are saved", () => {
  const det = (values: FileDetection["values"], conflicts: FileDetection["conflicts"] = []): FileDetection => ({
    asset_id: "ast_x", values, conflicts, references: [], notes: [], detected_at: 1, looking: false,
  });
  const v = (field: string, value: string, confidence: "high" | "medium" | "low" = "high", authors: { family: string; given: string | null }[] = []) =>
    ({ field, value, raw: null, authors, found_in: "the PDF's properties", page: null, confidence, usable: true });
  test("the most reliable value of each field, nothing disputed, nothing invented", () => {
    const f = fieldsFromDetection(det([
      v("title", "A guess", "low"), v("title", "Sleep and memory"), v("authors", "Okonkwo, A.", "high", [{ family: "Okonkwo", given: "A." }]),
      v("container_title", "Journal of Sleep"), v("volume", "12"), v("issued", "2023"), v("issued", "2022", "medium"),
    ], [{ field: "issued", values: ["2023", "2022"] }]), "application/pdf");
    expect(f).not.toBeNull();
    expect(f!.fields.title).toBe("Sleep and memory");
    expect(f!.fields.issued).toBeNull();
    expect(f!.kind).toBe("journal_article");
    expect(f!.fromFile.sort()).toEqual(["authors", "container_title", "title", "volume"]);
    expect(fieldsFromDetection(det([v("doi", "10.1234/x")]), "application/pdf")).toBeNull();
  });
});

describe("finding a source among many", () => {
  const asset = (i: number, name: string, extraction: AssetSummary["extraction"] = "extracted"): AssetSummary => ({
    id: `ast_${i}`, name, media_type: "text/markdown", size: 1, sha256: "", retention: "keep" as AssetSummary["retention"], extraction,
    extraction_error: null, segments: 1, revision: 1, created_at: i,
  });
  const src = (i: number, kind: SourceView["kind"], title: string, verified: boolean): SourceView => ({
    id: `src_${i}`, kind, fields: { title, authors: [{ family: `Author${i}`, given: null }], issued: null, container_title: null, publisher: null, volume: null, issue: null, pages: null, doi: null, isbn: null, url: null, retrieved: null },
    field_states: [{ field: "title", origin: "typed", verified }], asset_id: `ast_${i}`, missing: [], unverified: [], revision: 1, created_at: i, updated_at: i,
  });
  const assets = [asset(1, "note-zeta.md"), asset(2, "note-alpha.md"), asset(3, "broken.pdf", "failed"), asset(4, "photo.png")];
  const facts: SourceFacts = {
    sources: [src(1, "book", "Coral reefs", true), src(2, "journal_article", "Sleep", false)],
    evidence: [{ id: "evd_1", asset_id: "ast_2", state: "accepted" } as unknown as EvidenceView],
    lastRead: new Map([["ast_4", 50], ["ast_1", 10]]),
    cited: new Map([["src_1", 3], ["src_2", 1]]),
  };
  const names = (q: Partial<typeof NO_QUERY>) => filterSources(assets, facts, { ...NO_QUERY, ...q }).map((a) => a.name);
  test("search, filters and sorts read the records", () => {
    expect(names({})).toEqual(["note-zeta.md", "note-alpha.md", "broken.pdf", "photo.png"]);
    expect(names({ text: "coral" })).toEqual(["note-zeta.md"]);
    expect(names({ text: "author2" })).toEqual(["note-alpha.md"]);
    expect(names({ kind: "book" })).toEqual(["note-zeta.md"]);
    expect(names({ kind: "none" })).toEqual(["broken.pdf", "photo.png"]);
    expect(names({ state: "failed" })).toEqual(["broken.pdf"]);
    expect(names({ evidence: "with" })).toEqual(["note-alpha.md"]);
    expect(names({ verified: "yes" })).toEqual(["note-zeta.md"]);
    expect(names({ sort: "name" })).toEqual(["broken.pdf", "note-alpha.md", "note-zeta.md", "photo.png"]);
    expect(names({ sort: "read" }).slice(0, 2)).toEqual(["photo.png", "note-zeta.md"]);
    expect(names({ sort: "cited" }).slice(0, 2)).toEqual(["note-zeta.md", "note-alpha.md"]);
    expect(FILTER_FROM).toBeGreaterThan(1);
  });
  test("the tools are labelled and keyboard reachable, and say how many match", async () => {
    const on = vi.fn();
    render(<SourceFilter q={{ ...NO_QUERY, text: "co" }} onChange={on} shown={1} total={4} citedKnown />);
    expect(screen.getByRole("search", { name: "Find a source" })).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("1 of 4 files");
    await userEvent.selectOptions(screen.getByLabelText("Sort"), "name");
    expect(on).toHaveBeenLastCalledWith(expect.objectContaining({ sort: "name" }));
    await userEvent.click(screen.getByRole("button", { name: "Clear filters" }));
    expect(on).toHaveBeenLastCalledWith(expect.objectContaining({ text: "" }));
  });
});

describe("review mode, OCR words, cautions and dialogs", () => {
  test("review mode says it is read-only and shows the record's check", async () => {
    const research = { verifyRecord: async () => ({ events: 42, fingerprint: "abcdef0123456789abcdef", broken_at: null }) };
    render(<ReviewBanner research={research as never} onOpenNormally={() => {}} onClose={() => {}} />);
    expect(screen.getByRole("region", { name: "Review mode" })).toHaveTextContent(/read-only/);
    expect(await screen.findByText(/intact \(42 events\)/)).toBeInTheDocument();
  });

  test("review mode compares the data with the record and checks an earlier fingerprint", async () => {
    const fp = "ab".repeat(32);
    const anchorRecord = vi.fn(async () => ({ found_at: 40, events: 42, broken_at: null }));
    const research = {
      verifyRecord: async () => ({ events: 42, fingerprint: "abcdef0123456789abcdef", broken_at: null }),
      checkRecord: async () => ({ events: 42, fingerprint: fp, broken_at: null, agrees: false, summary: "",
        data: { compared: 9, problem_count: 1, papers_not_covered: 0, problems: [{ area: "ai_sessions", record_id: "ais_1", detail: "AI session ais_1 is in the record but its row was removed from the project." }] } }),
      anchorRecord,
    };
    render(<ReviewBanner research={research as never} onOpenNormally={() => {}} onClose={() => {}} />);
    expect(await screen.findByText(/does not agree with the record in 1 place\(s\): AI session ais_1/)).toBeInTheDocument();
    const field = screen.getByLabelText(/Earlier fingerprint/);
    const compare = screen.getByRole("button", { name: "Compare" });
    expect(compare).toBeDisabled();
    await userEvent.type(field, fp.toUpperCase());
    await userEvent.click(compare);
    expect(anchorRecord).toHaveBeenCalledWith(fp);
    expect(await screen.findByText(/Found at event 40 of 42/)).toBeInTheDocument();
  });

  test("words read by OCR are not 'word for word' until compared with the picture", async () => {
    const e = { id: "evd_1", text: "the old harbour wall", ocr: "unconfirmed", locator: { page: 1, line_start: 0, line_end: 0, char_start: 0, char_end: 5 }, revision: 1 } as unknown as EvidenceView;
    const { unmount } = render(<OcrBadge e={e} />);
    expect(screen.getByText("Found in OCR text")).toBeInTheDocument();
    unmount();
    const answer = vi.fn(async () => {});
    render(<OcrCompare e={e} picture={async () => "data:image/png;base64,iVBORw0KGgo="} onAnswer={answer} onClose={() => {}} />);
    const dlg = await screen.findByRole("dialog", { name: "Compare with the picture" });
    expect(within(dlg).getByRole("img")).toHaveAccessibleName(/picture the words were read from, page 1/);
    expect(within(dlg).getByText(/the old harbour wall/)).toBeInTheDocument();
    await userEvent.click(within(dlg).getByRole("button", { name: "The words match the picture" }));
    expect(answer).toHaveBeenCalledWith(true);
  });

  test("a user-generated source says so in the references and can be marked", async () => {
    render(<ReferenceList refs={[{ source_id: "src_1", number: null, runs: [{ text: "@reefwatch. (2024).", italic: false }], text: "", in_text: "", missing: [], listed: true, marks: ["user_generated"] }]} />);
    expect(screen.getByText("User-generated")).toBeInTheDocument();
    expect(screen.getByText(/not as an authority/)).toBeInTheDocument();
    const save = vi.fn(async () => {});
    const s = { id: "src_1", kind: "book", marks: [], mark_note: null } as unknown as SourceView;
    render(<SourceMarks source={s} onSave={save} />);
    await userEvent.click(screen.getByRole("checkbox", { name: /Contested/ }));
    await userEvent.click(screen.getByRole("button", { name: "Save cautions" }));
    expect(save).toHaveBeenCalledWith(["contested"], null);
  });

  test("setting a source aside asks for the reason in a dialog, not a browser prompt", async () => {
    const ok = vi.fn();
    render(<ReasonDialog title="Set it aside?" label="Why set this source aside?" required confirm="Set aside" isOpen onCancel={() => {}} onConfirm={ok} />);
    const dlg = screen.getByRole("dialog", { name: "Set it aside?" });
    await userEvent.click(within(dlg).getByRole("button", { name: "Set aside" }));
    expect(ok).not.toHaveBeenCalled();
    expect(within(dlg).getByText(/Give a reason/)).toBeInTheDocument();
    await userEvent.type(within(dlg).getByRole("textbox", { name: "Why set this source aside?" }), "duplicate{Enter}");
    expect(ok).toHaveBeenCalledWith("duplicate");
  });

  test("arrow keys move between the paper tabs", async () => {
    const clicked: string[] = [];
    render(<div role="tablist" aria-label="Papers" onKeyDown={paperTabKeys}>
      {["One", "Two", "Three"].map((n, i) => <button key={n} role="tab" aria-selected={i === 0} tabIndex={i === 0 ? 0 : -1} onClick={() => clicked.push(n)}>{n}</button>)}
    </div>);
    screen.getByRole("tab", { name: "One" }).focus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Two" })).toHaveFocus();
    await userEvent.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Three" })).toHaveFocus();
    await userEvent.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "One" })).toHaveFocus();
    expect(clicked).toEqual(["Two", "Three", "One"]);
    await waitFor(() => expect(clicked.length).toBe(3));
  });
});

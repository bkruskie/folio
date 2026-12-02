// The originality check against a fake core: counts by recorded category (no single score), each
// match with both texts and the differing words named, its place, judgement and fix; the
// highlight view of the paper; "Check now" and "Compare by meaning" sent as commands; meaning
// without an embedding model says so.
import { describe, expect, test } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { Originality, paperBlocks } from "./Originality.tsx";
import { originalityFrom, placeWords } from "../data/originality.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { OriginalityReport } from "../contracts/OriginalityReport";
import type { CoreTransport } from "../data/transport.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";
const SEG = "seg_01a232ba910774afa1d223b5757c9fff";

const place = {
  kind: "source", asset_id: "ast_1", source_ids: ["src_1"], document_id: null, segment_id: null, name: "hartmann.pdf",
  page_start: 3, page_end: 4, line_start: 12, line_end: 14, char_start: 900, char_end: 1010,
};

function report(stale = false): OriginalityReport {
  return {
    document_id: DOC, document_name: "Wetlands paper", revision: 4, stale, computed_at: 1_796_150_400_000, duration_ms: 42,
    paper_words: 40, matched_words: 9,
    categories: [
      { judgement: "not_cited", words: 9, matches: 1, share_percent: 22.5 },
      { judgement: "ai_or_paste", words: 0, matches: 0, share_percent: 0 },
      { judgement: "cited_not_quoted", words: 0, matches: 0, share_percent: 0 },
      { judgement: "quoted_not_cited", words: 0, matches: 0, share_percent: 0 },
      { judgement: "quoted_cited", words: 0, matches: 0, share_percent: 0 },
      { judgement: "own_writing", words: 0, matches: 0, share_percent: 0 },
      { judgement: "common_phrase", words: 0, matches: 0, share_percent: 0 },
    ],
    sources: [{ place_kind: "source", asset_id: "ast_1", document_id: null, source_ids: ["src_1"], name: "hartmann.pdf", words: 9, matches: 1, to_review: 1 }],
    matches: [{
      id: "om_1", segment_id: SEG, paper_start: 0, paper_end: 58, kind: "edited", words: 9,
      paper: [{ text: "Sea-level rise threatens to drown these", mark: "same" }, { text: " ", mark: "plain" }, { text: "coastal", mark: "different" }, { text: " ecosystems", mark: "same" }],
      source: [{ text: "Sea-level rise threatens to drown these ecosystems", mark: "same" }],
      place, similarity: { content_words: 6, shared: 5, in_order: 5, description: "5 of the sentence's 6 content words are also in the source passage; 5 of those keep the source's order." },
      quoted: false, cited: false, cited_elsewhere: true,
      arrived: [{ kind: "ai_suggestion", reference: "sug_1", words_in_it: true }],
      judgement: "not_cited", explanation: "These 9 words match hartmann.pdf closely. Nothing cites it here.", fix: "Paraphrase further, or quote the words you need exactly.",
    }],
    flags: [{ kind: "cited_page_mismatch", message: "These words are on pages 3–4 of hartmann.pdf, but the citation gives “9”.", fix: "Check the page.", segment_id: SEG, record_id: "src_1", paper: [], source: [] }],
    corpus: { files: 2, files_without_text: [], other_papers: 1 },
    passages_reused: 3, passages_checked: 1,
    measure: ["Exact: at least 5 words in a row."], caveats: ["They are not a measure of honesty."], paraphrase_note: ["Read the passage until you can explain it."],
  };
}

function fakeCore(opts: { stale?: boolean; none?: boolean } = {}) {
  const sent: CommandEnvelope[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      if (cmd.command_type === "originality.meaning") {
        return { document_id: DOC, model: null, note: "No embedding model is assigned in Models, so meaning-level matching was not run.", threshold: 0.85, matches: [] };
      }
      return { queued: true };
    },
    query: (async (name: string) => {
      switch (name) {
        case "documents.list": return [{ id: DOC, name: "Wetlands paper", status: "active" }];
        case "originality.report": return opts.none ? null : report(opts.stale);
        case "originality.export": return { title: "t", markdown: "# x", html: "<p>x</p>", fingerprint: "f", record_intact: true };
        default: throw new Error(name);
      }
    }) as CoreTransport["query"],
  };
  return { t, sent };
}

const body = {
  type: "doc", content: [
    { type: "paragraph", attrs: { segmentId: SEG }, content: [
      { type: "text", text: "Sea-level rise threatens to drown these coastal ecosystems" },
      { type: "citation", attrs: { citationId: "cit_1" } },
      { type: "text", text: " today." },
    ] },
  ],
};

describe("Originality check", () => {
  test("counts by category, a match side by side with its place, judgement and fix", async () => {
    const { t } = fakeCore();
    const { container } = render(<Originality api={originalityFrom(t)} projectId={PID} onClose={() => {}} />);
    await screen.findByText(/9 of the paper's 40 words are in a match/);
    const table = screen.getAllByRole("table")[0]!;
    const row = within(table).getByRole("row", { name: /Not cited/ });
    expect(within(row).getByText("22.5 %")).toBeTruthy();
    expect(screen.queryByText(/score/i)).toBeNull();
    // The differing word is named for screen readers, not shown by colour alone.
    expect(screen.getByText("(not in the other text)", { exact: false })).toBeTruthy();
    expect(screen.getByText(/hartmann.pdf, pages 3–4, lines 12–14/)).toBeTruthy();
    expect(screen.getByText(/5 of the sentence's 6 content words/)).toBeTruthy();
    expect(screen.getByText(/an AI suggestion you accepted \(these words were in it\)/)).toBeTruthy();
    expect(screen.getByText(/Paraphrase further/)).toBeTruthy();
    const r = await axe.run(container);
    expect(r.violations.map((v) => v.id)).toEqual([]);
  });

  test("the paper with its matched words highlighted, and the other views", async () => {
    const user = userEvent.setup();
    const { t } = fakeCore();
    render(<Originality api={originalityFrom(t)} projectId={PID} onClose={() => {}} paperBody={async () => body} />);
    await screen.findByText(/9 of the paper's 40 words/);
    await user.click(screen.getByRole("tab", { name: "In the paper" }));
    const marks = await screen.findAllByTitle("Not cited");
    expect(marks.some((m) => m.textContent?.startsWith("Sea-level rise threatens to drown these coastal ecosystems"))).toBe(true);
    await user.click(screen.getByRole("tab", { name: /Also to check/ }));
    expect(screen.getByText(/the citation gives “9”/)).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: /By source/ }));
    expect(screen.getAllByText("hartmann.pdf").length).toBeGreaterThan(0);
  });

  test("check now and compare by meaning are commands; no model is said plainly", async () => {
    const user = userEvent.setup();
    const { t, sent } = fakeCore();
    render(<Originality api={originalityFrom(t)} projectId={PID} onClose={() => {}} />);
    await screen.findByText(/9 of the paper's 40 words/);
    await user.click(screen.getByRole("button", { name: "Check now" }));
    expect(sent[0]!.command_type).toBe("originality.check");
    expect(sent[0]!.payload).toEqual({ document_id: DOC });
    await user.click(screen.getByRole("tab", { name: "Similar in meaning" }));
    await user.click(screen.getByRole("button", { name: "Compare by meaning" }));
    await waitFor(() => expect(screen.getByText(/No embedding model is assigned/)).toBeTruthy());
    expect(sent[1]!.command_type).toBe("originality.meaning");
  });

  test("not checked yet, and a stale check, say so", async () => {
    const { t } = fakeCore({ none: true });
    const { unmount } = render(<Originality api={originalityFrom(t)} projectId={PID} onClose={() => {}} />);
    await screen.findByText(/Not checked yet/);
    unmount();
    const s = fakeCore({ stale: true });
    render(<Originality api={originalityFrom(s.t)} projectId={PID} onClose={() => {}} />);
    await screen.findByText(/has been saved since this check/);
  });

  test("the paper's text blocks are read as the core reads them", () => {
    expect(paperBlocks(body)).toEqual([{ segmentId: SEG, text: "Sea-level rise threatens to drown these coastal ecosystems today." }]);
    expect(placeWords({ name: "a.txt", page_start: null, page_end: null, line_start: 2, line_end: 2 })).toBe("a.txt, line 2");
  });
});

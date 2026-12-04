// The source viewer against a fake core: highlights are sent by exact character positions (also
// when the selection starts after an earlier highlight), are not evidence until the student
// saves one (one step, same place), notes go on a highlight or a page, removing only hides, the
// source can be set aside and put back, two sources open side by side and evidence is saved from
// either, OCR pages are labelled, and a page counts as viewed after two seconds in view.
import { afterEach, describe, expect, test, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { SourceViewer } from "./SourceViewer.tsx";
import { eventWords } from "./Insights.tsx";
import { PageDwell, annotationsFrom, piecesOf } from "../data/annotations.ts";
import { sourcesFrom } from "../data/sources.ts";
import { researchFrom } from "../data/research.ts";
import { provenanceFrom } from "../data/provenance.ts";
import { visionFrom } from "../data/vision.ts";
import type { CommandEnvelope } from "../contracts/CommandEnvelope";
import type { CoreTransport } from "../data/transport.ts";
import type { HighlightView } from "../contracts/HighlightView";
import type { SourceNoteView } from "../contracts/SourceNoteView";
import type { AssetText } from "../contracts/AssetText";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const A1 = "ast_01a232ba910774afa1d223b5757c9fa1";
const A2 = "ast_01a232ba910774afa1d223b5757c9fa2";
const LINE1 = "Debates over autonomous systems inherited a vocabulary.";
const LINE2 = "The engineer who sets the threshold has made the decision ✓.";
const TEXT = `${LINE1}\n${LINE2}`;
const OTHER = "Incidents fell 37% between 2019 and 2021.";

const asset = (id: string, name: string) => ({
  id, name, media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted",
  extraction_error: null, segments: 2, revision: 1, created_at: 0,
}) as AssetText["asset"];

const TEXTS: Record<string, AssetText> = {
  [A1]: {
    asset: asset(A1, "lindqvist.pdf"), text: TEXT,
    segments: [
      { seq: 0, text: LINE1, locator: { line_start: 1, line_end: 1, char_start: 0, char_end: LINE1.length, page: 1 } },
      { seq: 1, text: LINE2, locator: { line_start: 2, line_end: 2, char_start: LINE1.length + 1, char_end: Array.from(TEXT).length, page: 2 } },
    ],
  },
  [A2]: {
    asset: asset(A2, "report.pdf"), text: OTHER,
    segments: [{ seq: 0, text: OTHER, locator: { line_start: 1, line_end: 1, char_start: 0, char_end: OTHER.length, page: 1 } }],
  },
};

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  const highlights: HighlightView[] = [];
  const notes: SourceNoteView[] = [];
  const aside: Record<string, string | null> = {};
  let n = 0;
  const id = (p: string) => `${p}_01a232ba910774afa1d223b5757c${String(1000 + ++n)}`;
  const evidence = (assetId: string, s: number, e: number, kind: string) => ({
    id: id("evd"), kind, text: Array.from(TEXTS[assetId]!.text).slice(s, e).join(""), asset_id: assetId, source_id: null,
    locator: { line_start: 1, line_end: 1, char_start: s, char_end: e, page: assetId === A1 && s > LINE1.length ? 2 : 1 },
    quote_check: "found", note: null, author: { type: "student" }, state: "accepted", reason: null, revision: 1, created_at: 0,
  });
  const t: CoreTransport = {
    execute: async (cmd) => {
      sent.push(cmd);
      const p = cmd.payload as Record<string, unknown>;
      const target = cmd.target?.record_id;
      switch (cmd.command_type) {
        case "highlight.add": {
          const s = p.char_start as number, e = p.char_end as number, a = p.asset_id as string;
          const h: HighlightView = {
            id: id("hlt"), asset_id: a, page: a === A1 && s > LINE1.length ? 2 : 1, line_start: 1, line_end: 1,
            char_start: s, char_end: e, text: Array.from(TEXTS[a]!.text).slice(s, e).join(""), colour: p.colour as HighlightView["colour"],
            evidence_id: null, removed: false, revision: 1, created_at: n,
          };
          highlights.push(h);
          return h;
        }
        case "highlight.make_evidence": {
          const h = highlights.find((x) => x.id === target)!;
          const ev = evidence(h.asset_id, h.char_start, h.char_end, p.kind as string);
          h.evidence_id = ev.id; h.revision += 1;
          return { highlight: h, evidence: ev };
        }
        case "highlight.remove": {
          const h = highlights.find((x) => x.id === target)!;
          h.removed = true; h.revision += 1;
          return h;
        }
        case "source_note.add": {
          const h = highlights.find((x) => x.id === p.highlight_id);
          const note: SourceNoteView = {
            id: id("nte"), asset_id: p.asset_id as string, highlight_id: (p.highlight_id as string) ?? null,
            page: h ? h.page : (p.page as number) ?? null, text: p.text as string, removed: false, revision: 1, created_at: n, earlier: [],
          };
          notes.push(note);
          return note;
        }
        case "source_note.edit": {
          const note = notes.find((x) => x.id === target)!;
          note.earlier = [...note.earlier, { text: note.text, replaced_at: n }];
          note.text = p.text as string; note.revision += 1;
          return note;
        }
        case "evidence.capture": return evidence(p.asset_id as string, p.char_start as number, p.char_end as number, p.kind as string);
        case "research.activity":
          if (p.type === "source_set_aside") aside[p.asset_id as string] = p.reason as string;
          if (p.type === "source_restored") aside[p.asset_id as string] = null;
          return p;
        default: return {};
      }
    },
    query: (async (name: string, args?: { asset_id?: string }) => {
      switch (name) {
        case "annotations.list": return {
          asset_id: args!.asset_id, highlights: highlights.filter((h) => h.asset_id === args!.asset_id),
          notes: notes.filter((x) => x.asset_id === args!.asset_id),
        };
        case "asset.text": return TEXTS[args!.asset_id!];
        case "provenance.sources": return [A1, A2].map((a) => ({ asset_id: a, name: a, opened: 1, pages_viewed: 0, highlights: 0, evidence: 0, claims: 0, set_aside: aside[a] ?? null }));
        case "asset.visual": return { asset_id: args!.asset_id, text_origin: "text_layer", image: null, figures: [], pages: 2, ocr_pages: args!.asset_id === A1 ? [2] : [] };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { t, sent, highlights, notes };
}

function viewer(t: CoreTransport, extra: { onNotice?: (s: string) => void } = {}) {
  return render(
    <SourceViewer projectId={PID} reading={TEXTS[A1]!} assets={[TEXTS[A1]!.asset, TEXTS[A2]!.asset]}
      sources={sourcesFrom(t)} research={researchFrom(t)} provenance={provenanceFrom(t)} annotations={annotationsFrom(t)}
      vision={visionFrom(t)} onNotice={extra.onNotice ?? (() => {})} onProblem={(e) => { throw e; }} onSaved={() => {}} />,
  );
}

/** Select characters `from..to` of the passage element (through any highlight marks). */
function select(p: Element, from: number, to: number) {
  const walker = document.createTreeWalker(p, NodeFilter.SHOW_TEXT);
  const at = (target: number): [Node, number] => {
    let seen = 0;
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const len = node.textContent!.length;
      if (target <= seen + len) return [node, target - seen];
      seen += len;
    }
    throw new Error("outside");
  };
  const [sn, so] = at(from);
  walker.currentNode = p;
  const [en, eo] = at(to);
  const r = document.createRange();
  r.setStart(sn, so);
  r.setEnd(en, eo);
  window.getSelection()!.removeAllRanges();
  window.getSelection()!.addRange(r);
  p.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
}

const passage = (container: HTMLElement, startsAt: number) => container.querySelector(`[data-start="${startsAt}"]`)!;

afterEach(() => { vi.useRealTimers(); });

describe("highlight pieces and page dwell", () => {
  const h = (id: string, s: number, e: number, at: number, removed = false) =>
    ({ id, char_start: s, char_end: e, created_at: at, removed, colour: "gold" }) as HighlightView;

  test("a passage is split by the highlights over it, by characters, latest on top", () => {
    const text = "ab✓cdefgh";
    const pieces = piecesOf(text, 100, [h("x", 101, 105, 1), h("y", 103, 107, 2), h("z", 100, 109, 3, true)]);
    expect(pieces.map((p) => [p.text, p.highlight?.id ?? null])).toEqual([
      ["a", null], ["b✓", "x"], ["cdef", "y"], ["gh", null],
    ]);
    expect(piecesOf("plain", 0, [])).toEqual([{ text: "plain", highlight: null }]);
  });

  test("a page counts after two seconds in view, once, and leaving resets the clock", () => {
    const d = new PageDwell(2000);
    d.seen(1, true, 0);
    d.seen(2, true, 0);
    d.seen(2, false, 1500);
    expect(d.due(1999)).toEqual([]);
    expect(d.due(2000)).toEqual([1]);
    d.seen(2, true, 3000);
    expect(d.due(4000)).toEqual([]);
    expect(d.due(5000)).toEqual([2]);
    d.seen(1, false, 6000);
    d.seen(1, true, 6000);
    expect(d.due(9000)).toEqual([]); // recorded once per opening
  });
});

describe("the process record in Project insights", () => {
  test("source-inspection events read as kinds of activity, never the source's words", () => {
    expect(eventWords("research.highlight_added", { asset_id: A1, page: 2, char_start: 3, char_end: 9, colour: "gold" })).toBe("Highlighted a passage on page 2");
    expect(eventWords("research.page_viewed", { page: 4 })).toBe("Viewed page 4");
    expect(eventWords("research.highlight_made_evidence", {})).toBe("Saved a highlight as evidence");
    expect(eventWords("research.note_added", { page: 1, text: "mine" })).toBe("Wrote a note on a source, page 1");
    expect(eventWords("research.source_set_aside", { reason: "Not reliable" })).toBe("Set a source aside — Not reliable");
    expect(eventWords("research.source_restored", {})).toBe("Put a source back in use");
    expect(eventWords("research.sources_compared", {})).toBe("Compared sources side by side");
  });
});

describe("Source viewer", () => {
  test("highlight by exact place, not evidence until saved in one step, with notes; removing hides", async () => {
    const { t, sent, notes } = fakeCore();
    const notices: string[] = [];
    const user = userEvent.setup();
    const { container } = viewer(t, { onNotice: (s) => notices.push(s) });
    expect(await screen.findByText(/Page 2 was read by OCR/)).toBeInTheDocument();
    expect(within(screen.getByRole("region", { name: "Page 2" })).getByText("· read by OCR")).toBeInTheDocument();

    const base = LINE1.length + 1;
    const at = LINE2.indexOf("threshold");
    select(passage(container, base), at, at + "threshold".length);
    const bar = await screen.findByRole("toolbar", { name: "Save the selected passage" });
    await user.click(within(bar).getByRole("button", { name: "Highlight: Key point" }));
    const add = sent.find((c) => c.command_type === "highlight.add")!;
    expect(add.payload).toEqual({ asset_id: A1, char_start: base + at, char_end: base + at + 9, colour: "gold" });
    expect(sent.some((c) => c.command_type === "evidence.capture")).toBe(false);
    const mark = await waitFor(() => {
      const m = container.querySelector("mark.fo-mark");
      expect(m).not.toBeNull();
      return m!;
    });
    expect(mark).toHaveTextContent("threshold");
    expect(mark).toHaveAttribute("data-colour", "gold");

    // A second selection after the mark still maps to exact characters (✓ is one character).
    const tick = Array.from(LINE2).indexOf("✓");
    select(passage(container, base), LINE2.indexOf("decision"), LINE2.indexOf("✓") + 1);
    await screen.findByRole("toolbar", { name: "Save the selected passage" });
    await user.click(within(screen.getByRole("toolbar", { name: "Save the selected passage" })).getByRole("button", { name: "Highlight: Question" }));
    const second = sent.filter((c) => c.command_type === "highlight.add")[1]!;
    expect(second.payload).toMatchObject({ char_start: base + LINE2.indexOf("decision"), char_end: base + tick + 1 });

    // The chosen highlight: one step to evidence, at the same place.
    await user.click(container.querySelector("mark[data-colour='gold']")!);
    const chosen = await screen.findByRole("toolbar", { name: "Chosen highlight" });
    expect(within(chosen).getByText("Not evidence. Save as")).toBeInTheDocument();
    await user.click(within(chosen).getByRole("button", { name: "Quote" }));
    const made = sent.find((c) => c.command_type === "highlight.make_evidence")!;
    expect(made.payload).toEqual({ kind: "quote" });
    expect(made.target?.record_id).toMatch(/^hlt_/);
    expect(notices).toContain("Saved as quote: Page 2.");
    expect(await within(chosen).findByText("Saved as evidence")).toBeInTheDocument();

    // A note on the highlight, and one on a page.
    await user.type(within(chosen).getByLabelText("Note on this highlight"), "Compare with Arkin.");
    await user.click(within(chosen).getByRole("button", { name: "Add note" }));
    expect(notes[0]).toMatchObject({ text: "Compare with Arkin.", page: 2 });
    await user.click(screen.getByText(/Highlights and notes/));
    await user.selectOptions(screen.getByLabelText("Note on"), "Page 1");
    await user.type(screen.getByLabelText("Note text"), "Sets up the argument.");
    await user.click(within(container.querySelector("details.fo-marks") as HTMLElement).getByRole("button", { name: "Add note" }));
    const pageNote = sent.filter((c) => c.command_type === "source_note.add")[1]!;
    expect(pageNote.payload).toEqual({ asset_id: A1, page: 1, text: "Sets up the argument." });
    expect(await screen.findByText("Page 1: Sets up the argument.")).toBeInTheDocument();

    // Rewording a note is rare and tucked away; the earlier wording is kept and can be shown.
    const pageNoteItem = screen.getByText("Page 1: Sets up the argument.").closest("li") as HTMLElement;
    await user.click(within(pageNoteItem).getByRole("button", { name: "More for this note" }));
    await user.click(within(pageNoteItem).getByRole("button", { name: "Change the wording…" }));
    const wording = within(pageNoteItem).getByLabelText("New wording");
    await user.clear(wording);
    await user.type(wording, "Sets up the main argument.");
    await user.click(within(pageNoteItem).getByRole("button", { name: "Save wording" }));
    const edit = sent.find((c) => c.command_type === "source_note.edit")!;
    expect(edit.payload).toEqual({ text: "Sets up the main argument." });
    expect(edit.target).toMatchObject({ expected_revision: 1 });
    const changed = (await screen.findByText(/Sets up the main argument\./)).closest("li") as HTMLElement;
    expect(within(changed).getByText("(changed)")).toBeInTheDocument();
    await user.click(within(changed).getByRole("button", { name: "More for this note" }));
    await user.click(within(changed).getByRole("button", { name: "Show earlier wordings (1)" }));
    expect(within(changed).getByRole("list", { name: "Earlier wordings" })).toHaveTextContent("Sets up the argument.");

    // Remove: hidden, the core keeps it.
    await user.click(within(screen.getByRole("toolbar", { name: "Chosen highlight" })).getByRole("button", { name: "Remove highlight" }));
    expect(sent.some((c) => c.command_type === "highlight.remove")).toBe(true);
    await waitFor(() => expect(container.querySelector("mark[data-colour='gold']")).toBeNull());
    expect(await screen.findByText(/removed \(hidden here, kept in the record\)/)).toBeInTheDocument();

    const results = await axe.run(container, { rules: { "color-contrast": { enabled: false } } });
    expect(results.violations.filter((v) => v.impact === "serious" || v.impact === "critical")).toEqual([]);
  });

  test("set aside with a reason and put back in use; both are recorded", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    viewer(t);
    await user.click(await screen.findByRole("button", { name: "Set aside…" }));
    await user.selectOptions(screen.getByLabelText("Why set it aside?"), "Not reliable");
    await user.click(screen.getByRole("button", { name: "Set aside" }));
    expect(await screen.findByText("Set aside: Not reliable")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Back in use" }));
    await screen.findByRole("button", { name: "Set aside…" });
    const kinds = sent.filter((c) => c.command_type === "research.activity").map((c) => c.payload);
    expect(kinds).toContainEqual({ type: "source_set_aside", asset_id: A1, reason: "Not reliable" });
    expect(kinds).toContainEqual({ type: "source_restored", asset_id: A1 });
  });

  test("two sources side by side; evidence is saved from either, at its own place", async () => {
    const { t, sent } = fakeCore();
    const user = userEvent.setup();
    const { container } = viewer(t);
    await user.selectOptions(await screen.findByLabelText("Compare with another source"), A2);
    const group = await screen.findByRole("group", { name: "Sources side by side" });
    const right = within(group).getByRole("region", { name: "Source: report.pdf" });
    expect(within(group).getByRole("region", { name: "Source: lindqvist.pdf" })).toBeInTheDocument();
    const acts = sent.filter((c) => c.command_type === "research.activity").map((c) => c.payload);
    expect(acts).toContainEqual({ type: "source_opened", asset_id: A2 });
    expect(acts).toContainEqual({ type: "sources_compared", asset_ids: [A1, A2], note: null });

    select(right.querySelector("[data-start='0']")!, 15, 18);
    const bar = await within(right).findByRole("toolbar", { name: "Save the selected passage" });
    await user.click(within(bar).getByRole("button", { name: "Statistic" }));
    expect(sent.find((c) => c.command_type === "evidence.capture")!.payload).toEqual({ asset_id: A2, char_start: 15, char_end: 18, kind: "statistic" });

    const base = LINE1.length + 1;
    select(passage(container, base), 4, 12);
    const left = within(group).getByRole("region", { name: "Source: lindqvist.pdf" });
    await user.click(within(await within(left).findByRole("toolbar", { name: "Save the selected passage" })).getByRole("button", { name: "Quote" }));
    expect(sent.filter((c) => c.command_type === "evidence.capture")[1]!.payload).toEqual({ asset_id: A1, char_start: base + 4, char_end: base + 12, kind: "quote" });

    await user.click(within(right).getByRole("button", { name: "Close comparison" }));
    expect(screen.queryByRole("group", { name: "Sources side by side" })).toBeNull();
  });

  test("a page in view for two seconds is recorded as viewed, once", async () => {
    const observers: { cb: IntersectionObserverCallback; els: Element[] }[] = [];
    class IO {
      cb: IntersectionObserverCallback; els: Element[] = [];
      constructor(cb: IntersectionObserverCallback) { this.cb = cb; observers.push(this); }
      observe(el: Element) { this.els.push(el); }
      disconnect() {}
      unobserve() {}
      takeRecords() { return []; }
    }
    vi.stubGlobal("IntersectionObserver", IO);
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] });
    const { t, sent } = fakeCore();
    viewer(t);
    await screen.findByRole("region", { name: "Page 2" });
    const io = observers[observers.length - 1]!;
    const page2 = io.els.find((e) => (e as HTMLElement).dataset.page === "2")!;
    act(() => io.cb([{ target: page2, isIntersecting: true } as unknown as IntersectionObserverEntry], io as unknown as IntersectionObserver));
    act(() => { vi.advanceTimersByTime(1500); });
    expect(sent.some((c) => (c.payload as { type?: string }).type === "page_viewed")).toBe(false);
    act(() => { vi.advanceTimersByTime(1000); });
    act(() => { vi.advanceTimersByTime(5000); });
    const viewed = sent.filter((c) => (c.payload as { type?: string }).type === "page_viewed").map((c) => c.payload);
    expect(viewed).toEqual([{ type: "page_viewed", asset_id: A1, page: 2 }]);
    vi.unstubAllGlobals();
  });
});

// The paper's editor against its contract: segment ids stay unique through splits and pastes,
// paste origins are noted as observed (never guessed), and autosave never says "Saved" before
// the core has accepted the words.
import { afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { Editor, type JSONContent } from "@tiptap/core";
import { paperExtensions, citationLabel, claimCitationAttrs, originWords } from "./Paper.tsx";
import { ORIGIN_META, ensureSegmentIds, forgetOrigins, pasteOrigin, pendingOrigins, refreshCitations, type CitationStorage } from "./extensions.ts";
import { refreshImages, type ImageStorage } from "./review.ts";
import { Autosaver, saveLabel, type SaveState } from "./autosave.ts";
import { insertSuggestion, keptWords } from "./paperTarget.ts";

beforeAll(() => {
  // jsdom has no layout; ProseMirror asks for rectangles when it scrolls to the selection.
  const rect = () => ({ x: 0, y: 0, top: 0, left: 0, right: 0, bottom: 0, width: 0, height: 0, toJSON: () => ({}) }) as DOMRect;
  const rects = () => Object.assign([], { item: () => null }) as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = rect;
  Range.prototype.getClientRects = rects;
  Element.prototype.getClientRects = rects;
  document.elementFromPoint = () => null;
});

const SEG = /^seg_[0-9a-f]{32}$/;
let editors: Editor[] = [];
afterEach(() => { editors.forEach((e) => e.destroy()); editors = []; });

/** An editor as the paper makes it; ids are given once it has been created (next tick). */
async function make(content?: JSONContent): Promise<Editor> {
  const e = new Editor({ element: document.createElement("div"), extensions: paperExtensions(), ...(content ? { content } : {}) });
  editors.push(e);
  await new Promise((r) => setTimeout(r, 0));
  return e;
}
const para = (id: string | null, text: string): JSONContent => ({ type: "paragraph", attrs: { segmentId: id }, content: [{ type: "text", text }] });

/** Every id-bearing node's id, in document order. */
function ids(e: Editor): string[] {
  const out: string[] = [];
  e.state.doc.descendants((n) => {
    const id = (n.attrs.segmentId ?? n.attrs.citationId ?? (n.type.name === "footnote" ? n.attrs.id : undefined)) as string | undefined;
    if (id !== undefined) out.push(id);
    return true;
  });
  return out;
}
const unique = (xs: string[]) => new Set(xs).size === xs.length;
function textblockIds(e: Editor): string[] {
  const out: string[] = [];
  e.state.doc.descendants((n) => { if (n.isTextblock) out.push(n.attrs.segmentId as string); return true; });
  return out;
}
function paste(e: Editor, html: string, at: number) {
  e.commands.setTextSelection(at);
  const event = { clipboardData: { getData: (t: string) => (t === "text/html" ? html : "") }, preventDefault() {} };
  e.view.pasteHTML(html, event as unknown as ClipboardEvent);
}

describe("segment ids", () => {
  test("every block gets an id, existing ids are kept and duplicates are renumbered", async () => {
    const a = "seg_01a232ba910774afa1d223b5757c9fff";
    const e = await make({ type: "doc", content: [para(a, "One."), para(null, "Two."), para(a, "Three.")] });
    const got = textblockIds(e);
    expect(got[0]).toBe(a);
    expect(got.every((x) => SEG.test(x))).toBe(true);
    expect(unique(got)).toBe(true);
    expect(ensureSegmentIds(e.state)).toBeNull();
  });

  test("a split keeps the id on the first half and gives the second a new one", async () => {
    const a = "seg_01a232ba910774afa1d223b5757c9fff";
    const e = await make({ type: "doc", content: [para(a, "Speed removes the human. Design fixes responsibility.")] });
    e.commands.setTextSelection(26);
    e.commands.splitBlock();
    const [first, second] = textblockIds(e);
    expect(first).toBe(a);
    expect(second).toMatch(SEG);
    expect(second).not.toBe(a);
    expect(e.state.doc.child(1).textContent).toBe("Design fixes responsibility.");
    // Splitting a list item and a table cell paragraph keeps everything unique too.
    e.commands.setTextSelection(3);
    e.commands.toggleBulletList();
    e.commands.splitListItem("listItem");
    e.commands.insertTable({ rows: 2, cols: 2, withHeaderRow: true });
    expect(unique(ids(e))).toBe(true);
  });

  test("a paste is a new passage: copied ids, citations and footnotes are renumbered", async () => {
    const e = await make({ type: "doc", content: [para(null, "Opening sentence.")] });
    const [orig] = textblockIds(e);
    const html = `<p data-segment-id="${orig}">Copied <span data-citation="cit_01a232ba910774afa1d223b5757c9fff" data-claim="clm_01a232ba910774afa1d223b5757c9fff">x</span>
      and <sup data-footnote="fn1" title="note"></sup></p><p data-segment-id="${orig}">twice</p>`;
    paste(e, html, e.state.doc.content.size - 1);
    paste(e, html, e.state.doc.content.size - 1);
    const all = ids(e);
    expect(unique(all)).toBe(true);
    expect(textblockIds(e)[0]).toBe(orig);
    expect(all.filter((x) => x.startsWith("cit_"))).toHaveLength(2);
    expect(all.filter((x) => x.startsWith("fn_") || x === "fn1")).toHaveLength(2);
  });
});

describe("origins", () => {
  test("a paste's origin is read from the clipboard, never guessed", () => {
    expect(pasteOrigin('<p data-segment-id="seg_01a232ba910774afa1d223b5757c9fff">x</p>'))
      .toEqual({ type: "pasted_internal", from: "document", ref_id: "seg_01a232ba910774afa1d223b5757c9fff" });
    expect(pasteOrigin('<div data-folio-source="evidence:evd_01a232ba910774afa1d223b5757c9fff">x</div>'))
      .toEqual({ type: "pasted_internal", from: "evidence", ref_id: "evd_01a232ba910774afa1d223b5757c9fff" });
    expect(pasteOrigin("Version:0.9\nSourceURL:https://example.org/a?b=1\n<p>x</p>"))
      .toEqual({ type: "pasted_external", url: "https://example.org/a?b=1" });
    expect(pasteOrigin("<p>x</p>")).toEqual({ type: "pasted_external", url: null });
    expect(pasteOrigin("SourceURL:file:///C:/secret.html")).toEqual({ type: "pasted_external", url: null });
  });

  test("typing, pasting and quoting evidence are noted against the passages they touched", async () => {
    const e = await make({ type: "doc", content: [para(null, "First."), para(null, "Second.")] });
    const [a, b] = textblockIds(e) as [string, string];
    e.commands.setTextSelection(3);
    e.commands.insertContent("typed ");
    paste(e, "SourceURL:https://example.org/x\n<p>web words</p>", e.state.doc.content.size - 1);
    const quote = { type: "pasted_internal" as const, from: "evidence" as const, ref_id: "evd_01a232ba910774afa1d223b5757c9fff" };
    e.chain().setTextSelection(e.state.doc.content.size - 1).command(({ tr }) => { tr.setMeta(ORIGIN_META, quote); return true; }).insertContent("“quoted”").run();
    const sent = pendingOrigins(e);
    expect(sent).toContainEqual({ segment_id: a, origin: { type: "typed" } });
    expect(sent).toContainEqual({ segment_id: b, origin: { type: "pasted_external", url: "https://example.org/x" } });
    expect(sent).toContainEqual({ segment_id: textblockIds(e).at(-1), origin: quote });
    expect(sent.some((r) => r.segment_id === a && r.origin.type !== "typed")).toBe(false);
    // Once the core accepted them they are not sent again; undo is left unreported.
    forgetOrigins(e, sent);
    e.commands.undo();
    expect(pendingOrigins(e)).toEqual([]);
  });

  test("an accepted suggestion goes in at the cursor as a new paragraph declared as inserted from it", async () => {
    const e = await make({ type: "doc", content: [para(null, "First."), para(null, "Second.")] });
    const [a, b] = textblockIds(e) as [string, string];
    e.commands.setTextSelection(3); // inside "First."
    const GID = "sug_01a232ba910774afa1d223b5757c9fff";
    const made = insertSuggestion(e, "Responsibility is fixed.\n\nIt can be audited.", GID);
    expect(made).toHaveLength(2);
    expect(made.every((id) => SEG.test(id))).toBe(true);
    expect(textblockIds(e)).toEqual([a, made[0], made[1], b]);
    expect(e.state.doc.child(1).textContent).toBe("Responsibility is fixed.");
    expect(e.state.doc.child(0).textContent).toBe("First."); // the paragraph with the cursor is untouched
    const sent = pendingOrigins(e);
    expect(sent).toEqual(made.map((segment_id) => ({ segment_id, origin: { type: "ai_inserted", suggestion_id: GID } })));
    expect(insertSuggestion(e, "  \n ", GID)).toEqual([]);
    // The words inserted are the ones the student kept.
    const s = { text: "Responsibility is fixed — when thresholds are set.", accepted_span: null, modified_text: null } as const;
    expect(keptWords(s)).toBe(s.text);
    expect(keptWords({ ...s, accepted_span: [18, 30] })).toBe("fixed — when");
    expect(keptWords({ ...s, modified_text: "My version." })).toBe("My version.");
    expect(keptWords({ ...s, text: null })).toBeNull();
  });

  test("words shown for origins and citations are plain and invent nothing", () => {
    expect(originWords({ type: "pasted_external", url: "https://example.org/a" })).toBe("Pasted from outside Folio (example.org)");
    expect(originWords({ type: "pasted_external", url: "https://example.org/a", source_id: "src_01a232ba910774afa1d223b5757c9fff" }))
      .toBe("Pasted from a page you captured (example.org)");
    expect(originWords({ type: "ai_inserted", suggestion_id: "sug_x" })).toBe("Inserted from an assistant suggestion you accepted");
    expect(originWords({ type: "restored", from_revision: 4 })).toBe("Restored from version 4");
    expect(citationLabel({ citationId: "cit_x", claimId: "clm_gone", evidenceIds: [], sourceIds: [], locator: null }, [], [])).toBe("missing claim");
  });
});

describe("citing a claim", () => {
  test("names the evidence it rests on and that evidence's sources, so exports reach a source", () => {
    const ev = (id: string, source: string | null, state = "accepted") => ({ id, source_id: source, state } as unknown as import("../../contracts/EvidenceView").EvidenceView);
    const link = (id: string, relation: string, target: string, state = "accepted", type = "evidence") =>
      ({ id, relation, target: { type, id: target }, state }) as unknown as import("../../contracts/ClaimLinkView").ClaimLinkView;
    const claim = { id: "clm_1", withdrawn: false, links: [
      link("l1", "rests_on", "evd_a"), link("l2", "supports", "evd_b"), link("l3", "challenges", "evd_c"),
      link("l4", "supports", "evd_d", "proposed"), link("l5", "supports", "clm_2", "accepted", "claim"), link("l6", "rests_on", "evd_a"),
    ] } as unknown as import("../../contracts/ClaimView").ClaimView;
    const evidence = [ev("evd_a", "src_1"), ev("evd_b", "src_2"), ev("evd_c", "src_3"), ev("evd_d", "src_4")];
    expect(claimCitationAttrs(claim, evidence)).toEqual({ claimId: "clm_1", evidenceIds: ["evd_a", "evd_b"], sourceIds: ["src_1", "src_2"], locator: null });
    // A claim resting on nothing cites no source (the citation check says so).
    expect(claimCitationAttrs({ ...claim, links: [] }, evidence)).toEqual({ claimId: "clm_1", evidenceIds: [], sourceIds: [], locator: null });
  });
});

describe("autosave", () => {
  afterEach(() => { vi.useRealTimers(); });

  function rig(save: () => Promise<void>) {
    const states: SaveState["kind"][] = [];
    const s = new Autosaver(save, (x) => states.push(x.kind), 1000);
    return { s, states };
  }

  test("saves after a pause, and says Saved only once the core accepted", async () => {
    vi.useFakeTimers();
    let done!: () => void;
    const save = vi.fn(() => new Promise<void>((r) => { done = r; }));
    const { s, states } = rig(save);
    s.changed();
    s.changed();
    expect(s.current.kind).toBe("pending");
    expect(saveLabel(s.current)).toBe("Not saved yet");
    await vi.advanceTimersByTimeAsync(999);
    expect(save).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(save).toHaveBeenCalledTimes(1);
    expect(s.current.kind).toBe("saving");
    s.changed(); // typed during the save
    done();
    await vi.advanceTimersByTimeAsync(0);
    expect(s.current.kind).toBe("pending");
    await vi.advanceTimersByTimeAsync(1000);
    done();
    await vi.advanceTimersByTimeAsync(0);
    expect(save).toHaveBeenCalledTimes(2);
    expect(s.current.kind).toBe("saved");
    expect(states).toEqual(["pending", "pending", "saving", "pending", "saving", "saved"]);
  });

  test("a refused save is Not saved; a paper changed elsewhere is not retried", async () => {
    vi.useFakeTimers();
    const save = vi.fn()
      .mockRejectedValueOnce({ code: "STORAGE_IO", summary: "Disk full." })
      .mockResolvedValueOnce(undefined)
      .mockRejectedValueOnce({ code: "CONFLICT_STALE_REVISION", summary: "Changed." });
    const { s } = rig(save);
    s.changed();
    await vi.advanceTimersByTimeAsync(1000);
    expect(saveLabel(s.current)).toBe("Not saved: Disk full.");
    await s.flush();
    expect(s.current.kind).toBe("saved");
    s.changed();
    await vi.advanceTimersByTimeAsync(1000);
    expect(saveLabel(s.current)).toBe("Not saved: this paper changed elsewhere");
    s.changed();
    await vi.advanceTimersByTimeAsync(5000);
    expect(save).toHaveBeenCalledTimes(3);
    expect(s.current.kind).toBe("failed");
  });
});

describe("citations", () => {
  test("a citation reads as the place its evidence points to", async () => {
    const e = await make({ type: "doc", content: [para(null, "x")] });
    (e.storage as unknown as { citation: { label: (a: unknown) => string } }).citation.label = () => "line 2";
    e.commands.insertContent({ type: "citation", attrs: { citationId: "cit_01a232ba910774afa1d223b5757c9fff", claimId: null, evidenceIds: ["evd_01a232ba910774afa1d223b5757c9fff"], sourceIds: [], locator: null } });
    expect(e.view.dom.querySelector(".fo-cite")?.textContent).toBe("line 2");
    const cite = e.getJSON().content?.[0]?.content?.find((n) => n.type === "citation");
    expect((cite as { attrs?: { evidenceIds?: string[] } } | undefined)?.attrs?.evidenceIds).toEqual(["evd_01a232ba910774afa1d223b5757c9fff"]);
  });
});

describe("a paper opened with citations and figures already in it", () => {
  test("its citations and pictures are drawn again once the paper knows the evidence and the core", async () => {
    const e = await make({ type: "doc", content: [
      { type: "paragraph", attrs: { segmentId: "seg_01a2339dc7d276f1a18ceb94f8806533" }, content: [
        { type: "text", text: "As she puts it " },
        { type: "citation", attrs: { citationId: "cit_01a2339dc7d276f1a18ceb94f8806534", claimId: null, evidenceIds: ["evd_1"], sourceIds: [], locator: null } },
      ] },
      { type: "image", attrs: { segmentId: "seg_01a2339dc7d276f1a18ceb94f8806535", assetId: "ast_1", alt: "A chart", evidenceId: null, sourceId: null } },
    ] });
    const cite = () => e.view.dom.querySelector(".fo-cite")!.textContent;
    const status = () => e.view.dom.querySelector("[data-role=picture-status]")?.textContent ?? null;
    // Drawn before the paper has set anything: the placeholders.
    expect(cite()).toBe("cite");
    expect(status()).toBe("Pictures are shown in the desktop app.");

    const s = e.storage as unknown as { citation: CitationStorage; image: ImageStorage };
    s.citation.label = () => "p. 2";
    refreshCitations(s.citation);
    expect(cite()).toBe("p. 2");

    const asked: string[] = [];
    s.image.resolve = async (a) => { asked.push(a.assetId); return "data:image/png;base64,iVBORw0KGgo="; };
    refreshImages(s.image);
    refreshImages(s.image); // drawn once, not asked again
    await new Promise((r) => setTimeout(r, 0));
    expect(asked).toEqual(["ast_1"]);
    expect(e.view.dom.querySelector<HTMLImageElement>(".fo-figure-img")!.src).toMatch(/^data:image\/png/);
    expect(status()).toBeNull();
  });
});

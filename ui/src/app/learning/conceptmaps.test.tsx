// ADR-0062 against a fake core: concepts shown where they were met (a mark in the source viewer,
// the paper's optional concept layer that never changes the paper), marking a term in one step,
// links drawn, relabelled and removed on the maps by mouse and by keyboard (and through the list
// for screen-reader users), the assistant's suggested links accepted or rejected, and the learning
// review's concepts used and unused and links drawn by the student. Every change is a command.
import { afterEach, describe, expect, test, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { Editor } from "@tiptap/core";
import StarterKit from "@tiptap/starter-kit";
import { conceptHits, namedConcepts, termRanges } from "./terms.ts";
import { ConceptTerms, conceptAt, conceptKey, conceptRanges } from "../paper/conceptTerms.ts";
import { ConceptTip } from "../paper/ConceptTools.tsx";
import { ConceptPin, conceptsMetIn } from "./ConceptPin.tsx";
import { markConcept, setConceptLayer, setConceptStore, setConcepts } from "./conceptStore.ts";
import { forgetPicked, lastPicked, learningRequests, notePick } from "./bus.ts";
import { LearningReviewPanel } from "./LearningReview.tsx";
import { Maps } from "../Maps.tsx";
import { learningFrom } from "../../data/learning.ts";
import { provenanceFrom } from "../../data/provenance.ts";
import { edgeActions, linkChoices, type MapEditApi } from "../maps/linkEdit.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { ConceptView } from "../../contracts/ConceptView";
import type { CoreTransport } from "../../data/transport.ts";
import type { LearningReview } from "../../contracts/LearningReview";
import type { MapEdge } from "../../contracts/MapEdge";
import type { MapGraph } from "../../contracts/MapGraph";
import type { MapNode } from "../../contracts/MapNode";
import type { MapsApi } from "../../data/maps.ts";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const T0 = Date.UTC(2026, 11, 3, 9, 0);

const ACC: ConceptView = {
  id: "cpt_1", term: "accountability", definition: "Having to answer for a decision.", source_ids: [], earlier: [],
  origin: { type: "source", asset_id: AID, char_start: 4, char_end: 18, page: 1 }, origin_basis: "observed",
  origin_words: "page 1 of article.txt", origin_excerpt: "accountability", reference: null, links: [], revision: 1, created_at: T0,
};
const KC: ConceptView = {
  id: "cpt_2", term: "kill chain", definition: "", source_ids: [], earlier: [],
  origin: { type: "lecture", note: "Week 3 lecture" }, origin_basis: "declared", origin_words: "a lecture: Week 3 lecture",
  reference: null, links: [], revision: 1, created_at: T0,
};

async function noViolations(el: Element) {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((x) => x.target.join(" ")).join(", ")}`)).toEqual([]);
}

afterEach(() => { setConceptStore(null, null); setConceptLayer(false); forgetPicked(); });

describe("Terms in text", () => {
  test("whole words, ignoring case, phrases across punctuation; the longest term wins", () => {
    expect(termRanges("Accountability; accountable. ACCOUNTABILITY!", "accountability")).toEqual([{ from: 0, to: 14 }, { from: 29, to: 43 }]);
    expect(termRanges("the kill-chain, and the kill chain", "kill chain")).toHaveLength(2);
    const hits = conceptHits("A kill chain has a chain.", [{ id: "a", term: "chain" }, { id: "b", term: "kill chain" }]);
    expect(hits).toEqual([{ id: "b", from: 2, to: 12 }, { id: "a", from: 19, to: 24 }]);
    expect(namedConcepts("Attribution slows accountability.", [{ id: "x", term: "accountability" }, { id: "y", term: "attribution" }, { id: "z", term: "deterrence" }])).toEqual(["x", "y"]);
  });
});

describe("The paper's concept layer", () => {
  test("underlines terms as decorations only: the paper's saved body is unchanged", () => {
    const editor = new Editor({ extensions: [StarterKit, ConceptTerms], content: "<p>Accountability needs a kill <em>chain</em> review.</p><p>Nothing here.</p>" });
    const before = JSON.stringify(editor.getJSON());
    editor.view.dispatch(editor.state.tr.setMeta(conceptKey, { on: true, terms: [{ id: "cpt_1", term: "accountability" }, { id: "cpt_2", term: "kill chain" }] }));
    const marks = [...editor.view.dom.querySelectorAll<HTMLElement>(".fo-concept-term")];
    expect(marks.map((m) => m.dataset.concept)).toEqual(["cpt_1", "cpt_2", "cpt_2"]);
    expect(JSON.stringify(editor.getJSON())).toBe(before);
    expect(editor.getHTML()).not.toContain("fo-concept-term");
    const r = conceptRanges(editor.state.doc, [{ id: "cpt_2", term: "kill chain" }]);
    expect(editor.state.doc.textBetween(r[0]!.from, r[0]!.to)).toBe("kill chain");
    expect(conceptAt(editor.state, r[0]!.from + 2)).toBe("cpt_2");
    // Off: nothing drawn, still nothing changed.
    editor.view.dispatch(editor.state.tr.setMeta(conceptKey, { on: false, terms: [] }));
    expect(editor.view.dom.querySelector(".fo-concept-term")).toBeNull();
    expect(JSON.stringify(editor.getJSON())).toBe(before);
    editor.destroy();
  });

  test("hover and the caret show the definition and where it was met; axe passes", async () => {
    const editor = new Editor({ extensions: [StarterKit, ConceptTerms], content: "<p>The kill chain and accountability.</p>",
      editorProps: { attributes: { "aria-label": "Essay, paper text" } } });
    const { t } = fakeCore();
    setConceptStore(learningFrom(t), PID);
    setConcepts([ACC, KC]);
    setConceptLayer(true);
    const { container } = render(<div>{null}<ConceptTip editor={editor as never} /></div>);
    container.appendChild(editor.view.dom);
    await waitFor(() => expect(editor.view.dom.querySelectorAll(".fo-concept-term")).toHaveLength(2));
    fireEvent.mouseOver(editor.view.dom.querySelector('[data-concept="cpt_2"]')!);
    const tip = await screen.findByRole("tooltip");
    expect(tip.textContent).toContain("Not defined in your own words yet.");
    expect(tip.textContent).toContain("Met in a lecture: Week 3 lecture (you said so).");
    // The caret inside a term: a polite status with the concept, for keyboard users.
    const at = conceptRanges(editor.state.doc, [{ id: "cpt_1", term: "accountability" }])[0]!;
    act(() => { editor.commands.setTextSelection(at.from + 3); });
    const status = await screen.findByRole("status");
    await waitFor(() => expect(status.textContent).toContain("Having to answer for a decision."));
    expect(status.textContent).toContain("Met in page 1 of article.txt (checked by Folio).");
    await noViolations(container);
    editor.destroy();
  });
});

describe("Where a concept was met, and marking in one step", () => {
  test("a mark at the passage in the source viewer opens the concept and holds no text", async () => {
    const met = conceptsMetIn([ACC, KC], AID);
    expect(met).toEqual([{ concept: ACC, at: 4 }]);
    const user = userEvent.setup();
    const { container } = render(<p data-start="0">The <ConceptPin c={ACC} />accountability gap.</p>);
    const pin = screen.getByRole("button", { name: "Concept “accountability”: you first met it here. Open the concept." });
    expect(container.querySelector("p")!.textContent).toBe("The accountability gap.");
    await user.click(pin);
    expect(learningRequests.take()).toEqual({ tab: "learning", focusId: "cpt_1" });
    await noViolations(container);
  });

  test("one step: the selected words and where they are become a concept with no definition yet", async () => {
    const { t, sent } = fakeCore();
    setConceptStore(learningFrom(t), PID);
    setConcepts([ACC]);
    expect(await markConcept("  attribution ", { type: "paper", document_id: "doc_1", segment_id: "seg_1" })).toBe("cpt_new");
    expect(sent[0]!.command_type).toBe("learning.concept.add");
    expect(sent[0]!.payload).toEqual({ term: "attribution", definition: "", source_ids: [], origin: { type: "paper", document_id: "doc_1", segment_id: "seg_1" } });
    // A term already marked is not marked twice.
    expect(await markConcept("Accountability", null)).toBe("cpt_1");
    expect(sent).toHaveLength(1);
  });

  test("a selection in an answer of the assistant keeps which answer it came from", () => {
    document.body.innerHTML = `<div class="fo-answer" data-ai-message="msg_1" data-ai-session="ais_1"><div>Attribution is slow.</div></div>`;
    const node = document.querySelector(".fo-answer div")!.firstChild!;
    const r = document.createRange();
    r.setStart(node, 0); r.setEnd(node, 11);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(r);
    notePick(document, null);
    expect(lastPicked()).toEqual({ term: "Attribution", where: "an answer of the assistant", origin: { type: "assistant", session_id: "ais_1", message_id: "msg_1" } });
    document.body.innerHTML = "";
  });
});

// ---------------------------------------------------------------------------------------------
// Maps

function nd(id: string, kind: MapNode["kind"], label: string, extra: Partial<MapNode> = {}): MapNode {
  return { id, kind, label, detail: null, claim_kind: null, basis: "declared", flags: [], gaps: [], asset_id: null, locator: null, document_id: null, segment_id: null, level: null, ...extra };
}
function ed(id: string, from: string, to: string, relation: MapEdge["relation"], extra: Partial<MapEdge> = {}): MapEdge {
  return { id, from, to, relation, basis: "declared", reason: null, count: 1, via: null, unanswered: false, ...extra };
}
const ARG: MapGraph = {
  nodes: [
    nd("clm_a", "claim", "Responsibility is fixed when the threshold is set.", { claim_kind: "argument" }),
    nd("clm_b", "claim", "Operators share the blame.", { claim_kind: "argument" }),
    nd("clm_c", "claim", "Slow attribution leaves nobody accountable.", { claim_kind: "argument" }),
  ],
  edges: [
    ed("rel_1", "clm_b", "clm_a", "challenges", { drawn_by: "student", link_kind: "claim" }),
    ed("rel_2", "clm_c", "clm_a", "supports", { basis: "suggested", drawn_by: "assistant", link_kind: "claim", reason: "Both about review." }),
  ],
  notes: [],
};
const KNOW: MapGraph = {
  nodes: [nd("cpt_1", "concept", "accountability"), nd("cpt_2", "concept", "attribution"), nd("cpt_3", "concept", "deterrence")],
  edges: [
    ed("rel_k", "cpt_2", "cpt_1", "related", { drawn_by: "student", link_kind: "learning", concept_relation: "causes" }),
    ed("rel_s", "cpt_3", "cpt_1", "related", { basis: "suggested", drawn_by: "assistant", link_kind: "learning", concept_relation: "related_to", reason: "Deterrence needs accountability." }),
  ],
  notes: [],
};

function mapsApi(): MapsApi {
  return {
    evidence: async () => ({ nodes: [], edges: [], notes: [] }), argument: async () => ARG, sources: async () => ({ nodes: [], edges: [], notes: [] }),
    knowledge: async () => KNOW, timeline: async () => ({ items: [], start: null, end: null, writing: [], active_ms: 0, notes: [] }) as never,
    watch: () => Object.assign(() => {}, { ready: Promise.resolve() }) as never,
  };
}
function editApi() {
  const calls: unknown[][] = [];
  const rec = (name: string) => async (...a: unknown[]) => { calls.push([name, ...a]); return {}; };
  const api: MapEditApi = {
    claimLink: rec("claimLink"), claimWithdraw: rec("claimWithdraw"), claimDecide: rec("claimDecide"),
    learningLink: rec("learningLink"), learningRelabel: rec("learningRelabel"), learningRemove: rec("learningRemove"), learningDecide: rec("learningDecide"),
  };
  return { api, calls };
}
const noop = () => {};

describe("Drawing links on the maps", () => {
  test("which links can be drawn, and what can be done to one", () => {
    const [a, b] = ARG.nodes;
    expect(linkChoices("argument", a!, b!).map((c) => c.key)).toEqual(["claim:supports", "claim:challenges", "claim:qualifies", "claim:rests_on"]);
    expect(linkChoices("argument", a!, a!)).toEqual([]);
    const [c1, c2] = KNOW.nodes;
    expect(linkChoices("knowledge", c1!, c2!)).toHaveLength(7);
    expect(linkChoices("knowledge", nd("evd_1", "evidence", "x"), c1!).map((c) => c.label)).toEqual(["“x” defines “accountability”"]);
    expect(linkChoices("knowledge", nd("ast_1", "file", "f"), c1!)).toEqual([]);
    expect(edgeActions(KNOW.edges[0]!)!.relabel.map((r) => r.key)).not.toContain("causes");
    expect(edgeActions(KNOW.edges[1]!)!.decide).not.toBeNull();
    expect(edgeActions(ed("x", "a", "b", "mentions"))).toBeNull();
  });

  test("by keyboard: L on a claim, arrows to another, Enter, choose how; the claim link is sent", async () => {
    const { api, calls } = editApi();
    const user = userEvent.setup();
    render(<Maps api={mapsApi()} projectId={PID} onClose={noop} onOpenClaim={noop} onOpenPassage={noop} onOpenSection={noop} initialTab="argument" edit={api} />);
    const first = await screen.findByRole("button", { name: /^Claim \(your argument\): Responsibility is fixed/ });
    first.focus();
    await user.keyboard("l");
    expect(screen.getByRole("status").textContent).toContain("Drawing a link from “Responsibility is fixed");
    // Move to another claim and choose it.
    await user.keyboard("{ArrowDown}");
    const target = document.activeElement as Element;
    expect(target.getAttribute("aria-label")).toMatch(/Can be linked: press Enter/);
    await user.keyboard("{Enter}");
    const dialog = await screen.findByRole("dialog", { name: "Draw a link" });
    // The claim chosen first bears on the one chosen second.
    await user.click(within(dialog).getByLabelText(/^“Responsibility is fixed when the threshold is set\.” challenges/));
    await user.type(within(dialog).getByLabelText("Why (optional)"), "They disagree");
    await user.click(within(dialog).getByRole("button", { name: "Save link" }));
    await waitFor(() => expect(calls).toHaveLength(1));
    const [name, claimId, relation, to, reason] = calls[0]!;
    expect([name, relation, reason]).toEqual(["claimLink", "challenges", "They disagree"]);
    expect(claimId).not.toBe("clm_a");
    expect(to).toEqual({ type: "claim", id: "clm_a" });
  });

  test("by mouse: Draw a link from here, click the other; Escape stops without a link", async () => {
    const { api, calls } = editApi();
    const user = userEvent.setup();
    render(<Maps api={mapsApi()} projectId={PID} onClose={noop} onOpenClaim={noop} onOpenPassage={noop} onOpenSection={noop} initialTab="knowledge" edit={api} />);
    await user.click(await screen.findByRole("button", { name: /^Concept: deterrence/ }));
    await user.click(screen.getByRole("button", { name: /Draw a link from here/ }));
    await user.click(screen.getByRole("button", { name: /^Concept: attribution.*Can be linked/ }));
    const dialog = await screen.findByRole("dialog", { name: "Draw a link" });
    await user.click(within(dialog).getByLabelText("“deterrence” depends on “attribution”"));
    await user.click(within(dialog).getByRole("button", { name: "Save link" }));
    await waitFor(() => expect(calls[0]).toEqual(["learningLink", "cpt_3", "concept", "cpt_2", "related", "depends_on", undefined]));
    // Escape while drawing: nothing is sent.
    const node = screen.getByRole("button", { name: /^Concept: deterrence/ });
    node.focus();
    await user.keyboard("l{Escape}");
    expect(calls).toHaveLength(1);
  });

  test("the list for screen readers: who drew each link, relabel, remove with a reason, accept a suggestion; axe passes", async () => {
    const { api, calls } = editApi();
    const user = userEvent.setup();
    const { container } = render(<Maps api={mapsApi()} projectId={PID} onClose={noop} onOpenClaim={noop} onOpenPassage={noop} onOpenSection={noop} initialTab="knowledge" edit={api} />);
    const panel = await screen.findByRole("region", { name: "Links you can change" });
    const items = within(panel).getAllByRole("listitem");
    expect(items[0]!.textContent).toContain("attribution causes accountability");
    expect(items[0]!.textContent).toContain("drawn by you");
    expect(items[1]!.textContent).toContain("suggested by the assistant — not accepted");
    // Relabel the student's link (no reason needed for concepts).
    await user.selectOptions(within(items[0]!).getByLabelText(/Change how it links/), "depends_on");
    await user.click(within(items[0]!).getByRole("button", { name: "Change" }));
    await waitFor(() => expect(calls[0]).toEqual(["learningRelabel", "rel_k", "depends_on", undefined]));
    // Remove asks why.
    await user.click(within(items[0]!).getByRole("button", { name: /Remove the link/ }));
    const ask = await screen.findByRole("dialog", { name: "Remove this link?" });
    await user.type(within(ask).getByLabelText("Why remove it?"), "Wrong pair");
    await user.click(within(ask).getByRole("button", { name: "Remove link" }));
    await waitFor(() => expect(calls[1]).toEqual(["learningRemove", "rel_k", "Wrong pair"]));
    // The assistant's suggestion: accept it (it then counts; who suggested it is kept by the core).
    await user.click(within(items[1]!).getByRole("button", { name: "Accept" }));
    await waitFor(() => expect(calls[2]).toEqual(["learningDecide", "rel_s", true, undefined]));
    // Add a link with the form.
    await user.selectOptions(within(panel).getByLabelText("From"), "cpt_1");
    await user.selectOptions(within(panel).getByLabelText("To"), "cpt_3");
    await user.selectOptions(within(panel).getByLabelText("How"), "concept:kind_of");
    await user.click(within(panel).getByRole("button", { name: "Add link" }));
    await waitFor(() => expect(calls[3]).toEqual(["learningLink", "cpt_1", "concept", "cpt_3", "related", "kind_of", undefined]));
    await noViolations(container);
  });

  test("a claim link the student withdraws or relabels needs a reason; rejecting the assistant's needs one too", async () => {
    const { api, calls } = editApi();
    const user = userEvent.setup();
    render(<Maps api={mapsApi()} projectId={PID} onClose={noop} onOpenClaim={noop} onOpenPassage={noop} onOpenSection={noop} initialTab="argument" edit={api} />);
    const panel = await screen.findByRole("region", { name: "Links you can change" });
    const [own, suggested] = within(panel).getAllByRole("listitem");
    await user.selectOptions(within(own!).getByLabelText(/Change how it links/), "qualifies");
    await user.click(within(own!).getByRole("button", { name: "Change" }));
    const ask = await screen.findByRole("dialog", { name: "Change how it links?" });
    await user.type(within(ask).getByLabelText("Why change it?"), "It only limits it");
    await user.click(within(ask).getByRole("button", { name: "Change link" }));
    await waitFor(() => expect(calls[0]).toEqual(["claimWithdraw", "rel_1", "It only limits it", "qualifies"]));
    await user.click(within(suggested!).getByRole("button", { name: "Reject" }));
    const why = await screen.findByRole("dialog", { name: "Reject the suggestion?" });
    await user.type(within(why).getByLabelText("Why reject it?"), "Not about review");
    await user.click(within(why).getByRole("button", { name: "Reject" }));
    await waitFor(() => expect(calls[1]).toEqual(["claimDecide", "rel_2", false, "Not about review"]));
  });

  test("without editing (review mode), the map has no drawing tools", async () => {
    render(<Maps api={mapsApi()} projectId={PID} onClose={noop} onOpenClaim={noop} onOpenPassage={noop} onOpenSection={noop} initialTab="argument" />);
    await screen.findByRole("button", { name: /^Claim \(your argument\): Responsibility is fixed/ });
    expect(screen.queryByRole("region", { name: "Links you can change" })).toBeNull();
  });
});

// ---------------------------------------------------------------------------------------------
// Learning review

const REVIEW: LearningReview = {
  shared_in_reports: false, reflections: [],
  sections: [
    { topic: "concepts_used", question: "Which concepts have I used in my paper, and where did I meet them?", summary: "1 of 2 concepts is in your paper.", rule: "Whole words.",
      items: [{ kind: "concept", id: "cpt_1", text: "accountability", detail: "Used 2 times in “Essay” · met in page 1 of article.txt (checked by Folio)", claim_kind: null, asset_id: null, document_id: "doc_1", segment_id: "seg_2" }] },
    { topic: "concepts_unused", question: "Which concepts have I met but not used yet?", summary: "1 concept is not in your paper yet.", rule: "Not found.",
      items: [{ kind: "concept", id: "cpt_2", text: "kill chain", detail: "Met in a lecture: Week 3 lecture (you said so)", claim_kind: null, asset_id: null }] },
    { topic: "own_links", question: "Which links have I drawn myself?", summary: "1 link you drew yourself; 0 the assistant suggested and you accepted.", rule: "In force.",
      items: [{ kind: "link", id: "rel_1", text: "“Operators share the blame.” challenges “Responsibility is fixed.”", detail: "Claim → claim", claim_kind: null, asset_id: null, opens: "clm_a" }] },
  ],
};

function fakeCore() {
  const sent: CommandEnvelope[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); return cmd.command_type === "learning.concept.add" ? { id: "cpt_new" } : {}; },
    query: (async (name: string) => {
      if (name === "learning.review") return REVIEW;
      if (name === "learning.view") return { entries: [], concepts: [ACC, KC], questions: [], suggestions: [], connections: [], review_shared: false };
      throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: name, correlation_id: "x" };
    }) as CoreTransport["query"],
  };
  return { t, sent };
}

describe("The learning review's new questions", () => {
  test("concepts used (with where in the paper), concepts not used, and links drawn: each opens its record; axe passes", async () => {
    const { t } = fakeCore();
    const user = userEvent.setup();
    const section = vi.fn(), claim = vi.fn(), learning = vi.fn();
    const { container } = render(<LearningReviewPanel learning={learningFrom(t)} provenance={provenanceFrom(t)} projectId={PID}
      onOpenSection={section} onOpenClaim={claim} onOpenLearning={learning} />);
    await screen.findByText("Which concepts have I used in my paper, and where did I meet them?");
    await user.click(screen.getByRole("button", { name: "Show “accountability” in your paper" }));
    expect(section).toHaveBeenCalledWith("seg_2");
    await user.click(screen.getByRole("button", { name: "kill chain" }));
    expect(learning).toHaveBeenCalledWith("cpt_2");
    await user.click(screen.getByRole("button", { name: /Operators share the blame/ }));
    expect(claim).toHaveBeenCalledWith("clm_a");
    await noViolations(container);
  });
});

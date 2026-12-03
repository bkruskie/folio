// Learning against a fake core: concepts in the student's own words (marked where they were met,
// revised with the earlier definition kept, a misconception corrected), links removed only with a
// reason, uncertainties, connections with why and their basis (suggestions accepted or rejected),
// the knowledge map, and the learning review — never a score, shared in reports only by choice.
import { afterEach, describe, expect, test, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { LearningPanel } from "./LearningPanel.tsx";
import { LearningReviewPanel } from "./LearningReview.tsx";
import { ConceptDialog, markSelectionAsConcept } from "./ConceptDialog.tsx";
import { askRequests, forgetPicked, lastPicked, notePick } from "./bus.ts";
import { learningCommands } from "./wiring.tsx";
import { Insights } from "../Insights.tsx";
import { Maps } from "../Maps.tsx";
import { learningFrom } from "../../data/learning.ts";
import { provenanceFrom } from "../../data/provenance.ts";
import { mapsFrom } from "../../data/maps.ts";
import type { CommandEnvelope } from "../../contracts/CommandEnvelope";
import type { CoreTransport } from "../../data/transport.ts";
import type { LearningView } from "../../contracts/LearningView";
import type { KnowledgeConnections } from "../../contracts/KnowledgeConnections";
import type { LearningReview } from "../../contracts/LearningReview";
import type { MapGraph } from "../../contracts/MapGraph";
import type { MapNode } from "../../contracts/MapNode";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const T0 = Date.UTC(2026, 11, 2, 9, 0);

const VIEW: LearningView = {
  entries: [{ id: "rfl_m", kind: "misconception", text: "Answering for a decision.", before: "Being blamed.", concept_id: "cpt_1", created_at: T0 }],
  concepts: [{
    id: "cpt_1", term: "accountability", definition: "Having to answer for a decision.", source_ids: [], earlier: ["Being blamed."],
    origin: { type: "source", asset_id: AID, char_start: 0, char_end: 14, page: 1 }, reference: { type: "dictionary", word: "accountability" },
    links: [
      { id: "rel_1", from_id: "cpt_1", target_kind: "evidence", target_id: "evd_1", role: "defines", note: null, created_at: T0, removed_at: null, removed_reason: null, state: "accepted" },
      { id: "rel_2", from_id: "cpt_1", target_kind: "claim", target_id: "clm_1", role: "related", note: null, created_at: T0, removed_at: T0, removed_reason: "Mistake", state: "accepted" },
    ],
    revision: 2, created_at: T0,
  }],
  questions: [{ id: "qst_1", text: "Are accountability and responsibility the same?", status: "open", note: null, kind: "uncertainty", links: [], revision: 1, created_at: T0 }],
  suggestions: [],
  connections: [{ id: "rfl_c", session_id: "ais_1", message_id: "msg_1", statement: 0, text: "Both tie accountability to configuration.", label: "synthesis",
    asset_ids: [AID], concept_id: null, decided: null, student_note: null, created_at: T0 }],
  review_shared: false,
};
const CONNECTIONS: KnowledgeConnections = {
  sources_read: 2,
  notes: [],
  items: [
    { kind: "recurring_term", basis: "observed", title: "“autonomous systems” recurs in 2 of 3 sources", why: "Folio counted it in the sources' text on this computer: Thresholds and blame (2×), survey.txt (1×). TF-IDF.",
      sources: [{ id: "src_1", label: "Thresholds and blame", asset_id: AID, count: 2, char_start: 40 }], claim_ids: [], concept_id: null, term: "autonomous systems", is_concept: false, suggestion_id: null },
    { kind: "disagreement", basis: "observed", title: "A disagreement about “Responsibility belongs…”", why: "In your claims, your claim “Operators share” challenges it.",
      sources: [], claim_ids: ["clm_1", "clm_2"], concept_id: null, term: null, is_concept: false, suggestion_id: null },
    { kind: "suggested", basis: "suggested", title: "Both tie accountability to configuration.", why: "The assistant suggested this. It counts for nothing until you accept it.",
      sources: [], claim_ids: [], concept_id: null, term: null, is_concept: false, suggestion_id: "rfl_c" },
  ],
};
const REVIEW: LearningReview = {
  shared_in_reports: false,
  reflections: [{ id: "rfl_r", kind: "reflection", text: "Thresholds are decisions.", before: null, concept_id: null, created_at: T0 }],
  sections: [
    { topic: "learned", question: "What have I learned so far?", summary: "You defined 1 concept in your own words (1 revised).", rule: "Read from your learning record.", items: [] },
    { topic: "assumptions", question: "What assumptions still need examination?", summary: "1 of 1 assumption has nothing linked yet.", rule: "Assumptions with no link.",
      items: [{ kind: "claim", id: "clm_9", text: "Engineers know where the threshold matters.", detail: "Not examined yet", claim_kind: "assumption", asset_id: null }] },
    { topic: "further_study", question: "What areas should I study further?", summary: "1 source not opened.", rule: "Thin places.",
      items: [{ kind: "source", id: "src_1", text: "Thresholds and blame", detail: "Not opened in Folio yet", claim_kind: null, asset_id: AID },
        { kind: "concept", id: "cpt_1", text: "accountability", detail: "Linked to no source yet", claim_kind: null, asset_id: null }] },
  ],
};
function nd(id: string, kind: MapNode["kind"], label: string, extra: Partial<MapNode> = {}): MapNode {
  return { id, kind, label, detail: null, claim_kind: null, basis: "declared", flags: [], gaps: [], asset_id: null, locator: null, document_id: null, segment_id: null, level: null, ...extra };
}
const KNOWLEDGE: MapGraph = {
  nodes: [
    nd("cpt_1", "concept", "accountability", { flags: ["revised"], detail: "Your concept" }),
    nd("cpt_1#definition", "definition", "Having to answer for a decision."),
    nd("src_1", "source", "Thresholds and blame", { asset_id: AID }),
    nd("clm_1", "claim", "Responsibility belongs with whoever sets the threshold.", { claim_kind: "argument" }),
    nd("qst_1", "question", "Are accountability and responsibility the same?", { flags: ["uncertainty"] }),
  ],
  edges: [
    { id: "d", from: "cpt_1#definition", to: "cpt_1", relation: "defines", basis: "declared", reason: null, count: 1, via: null, unanswered: false },
    { id: "m", from: "cpt_1", to: "src_1", relation: "mentions", basis: "observed", reason: "“accountability” occurs 2 times in this source", count: 2, via: null, unanswered: false },
    { id: "r", from: "cpt_1", to: "clm_1", relation: "related", basis: "declared", reason: null, count: 1, via: null, unanswered: false },
    { id: "a", from: "qst_1", to: "cpt_1", relation: "about", basis: "declared", reason: null, count: 1, via: null, unanswered: false },
    { id: "c", from: "cpt_1", to: "src_1", relation: "connected", basis: "suggested", reason: "Both tie…", count: 1, via: null, unanswered: false },
  ],
  notes: ["1 line is the assistant's suggestion, drawn dashed: it counts for nothing until you accept it."],
};

function fakeCore(view: LearningView = VIEW, review: LearningReview = REVIEW) {
  const sent: CommandEnvelope[] = [];
  const t: CoreTransport = {
    execute: async (cmd) => { sent.push(cmd); return cmd.command_type === "learning.concept.add" ? { id: "cpt_new" } : {}; },
    query: (async (name: string) => {
      switch (name) {
        case "learning.view": return view;
        case "learning.connections": return CONNECTIONS;
        case "learning.review": return review;
        case "maps.knowledge": return KNOWLEDGE;
        case "maps.evidence": return { nodes: [], edges: [], notes: [] };
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
  return { t, sent, learning: learningFrom(t), provenance: provenanceFrom(t) };
}
const research = {
  claims: async () => [{ id: "clm_1", text: "Responsibility belongs with whoever sets the threshold.", kind: "argument", kind_basis: "declared", suggested_kind: null, withdrawn: false, links: [], withdrawn_links: [],
    standing: { evidence: 0, found_word_for_word: 0, sources: 0, contested: false, unanswered_challenges: 0, tentative: false, gaps: [] }, revision: 1, created_at: T0 }],
  evidence: async () => [{ id: "evd_1", kind: "quote", text: "Accountability means that someone must answer.", asset_id: AID, source_id: null, state: "accepted", locator: null }],
  sources: async () => [{ id: "src_1", asset_id: AID, fields: { title: "Thresholds and blame" } }],
} as unknown as import("./LearningPanel.tsx").LinkSources;

const noAxe = async (el: Element) => {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((x) => x.target).join(" ")}`)).toEqual([]);
};

afterEach(() => { forgetPicked(); askRequests.take(); });

describe("Learning panel", () => {
  test("shows concepts with origin, reference, history and links, connections with why and basis; passes axe", async () => {
    const { learning, provenance } = fakeCore();
    const open = vi.fn();
    const { container } = render(<LearningPanel learning={learning} provenance={provenance} projectId={PID} research={research} onOpenPassage={open} />);
    const card = (await screen.findByRole("heading", { name: "accountability" })).closest("li")!;
    expect(within(card).getByText("Your own words")).toBeTruthy();
    expect(within(card).getByText("Revised 1 time")).toBeTruthy();
    expect(within(card).getByText(/Marked in Thresholds and blame, page 1/)).toBeTruthy();
    expect(within(card).getByText(/Reference: accountability/)).toBeTruthy();
    expect(within(card).getByText("Defined in the source by")).toBeTruthy();
    expect(within(card).getByText("1 removed or relabelled link kept in the record with the reasons.")).toBeTruthy();
    await userEvent.click(within(card).getByRole("button", { name: "Open" }));
    expect(open).toHaveBeenCalledWith(AID, 0);
    // Connections: each says how Folio knows it.
    const conn = screen.getByRole("region", { name: "Connections" });
    expect(within(conn).getAllByText("Found by Folio")).toHaveLength(2);
    expect(within(conn).getByText("Suggested — not accepted")).toBeTruthy();
    expect(within(conn).getByText(/TF-IDF/)).toBeTruthy();
    await userEvent.click(within(conn).getByRole("button", { name: "Thresholds and blame (2×)" }));
    expect(open).toHaveBeenLastCalledWith(AID, 40);
    expect(screen.getByRole("note", { name: "Suggested connection" })).toBeTruthy();
    await noAxe(container);
  });

  test("revising a definition can record a corrected misconception; links are removed only with a reason", async () => {
    const { learning, provenance, sent } = fakeCore();
    const user = userEvent.setup();
    render(<LearningPanel learning={learning} provenance={provenance} projectId={PID} research={research} />);
    const card = (await screen.findByRole("heading", { name: "accountability" })).closest("li")!;
    await user.click(within(card).getByRole("button", { name: "Revise definition" }));
    const box = within(card).getByLabelText("New definition, in your own words");
    await user.clear(box);
    await user.type(box, "Answering for a decision, blame or not.");
    await user.click(within(card).getByLabelText("My earlier definition was a misunderstanding"));
    await user.type(within(card).getByLabelText("What changed your mind? (optional)"), "Lindqvist.");
    await user.click(within(card).getByRole("button", { name: "Save new definition" }));
    const up = sent.find((c) => c.command_type === "learning.concept.update")!;
    expect(up.payload).toMatchObject({ definition: "Answering for a decision, blame or not.", corrects_misconception: true, why_changed: "Lindqvist.", reference: { type: "dictionary", word: "accountability" } });
    expect(up.target).toEqual({ record_id: "cpt_1", expected_revision: 2 });
    expect((up.payload as Record<string, unknown>).origin).toBeUndefined();

    // Link to a claim, then remove the definition link with a reason.
    await user.selectOptions(within(card).getByLabelText("Link “accountability” to"), "claim|related|clm_1");
    await user.click(within(card).getByRole("button", { name: "Link" }));
    expect(sent.find((c) => c.command_type === "learning.link.add")!.payload).toEqual({ from_id: "cpt_1", target_kind: "claim", target_id: "clm_1", role: "related" });
    await user.click(within(card).getByRole("button", { name: /Remove the link to “Accountability means/ }));
    await user.type(await screen.findByLabelText("Why remove it?"), "Not a definition");
    await user.click(screen.getByRole("button", { name: "Remove link" }));
    const rm = sent.find((c) => c.command_type === "learning.link.remove")!;
    expect(rm.payload).toEqual({ reason: "Not a definition" });
    expect(rm.target?.record_id).toBe("rel_1");
  });

  test("uncertainties are added as such; a suggested connection is accepted by the student", async () => {
    const { learning, provenance, sent } = fakeCore();
    const user = userEvent.setup();
    render(<LearningPanel learning={learning} provenance={provenance} projectId={PID} research={research} />);
    await screen.findByText("Uncertainty");
    await user.click(screen.getByLabelText("Something I am unsure about"));
    await user.type(screen.getByLabelText("New uncertainty"), "Does design fix blame?");
    await user.click(screen.getByRole("button", { name: "Add uncertainty" }));
    expect(sent.find((c) => c.command_type === "learning.question.add")!.payload).toEqual({ text: "Does design fix blame?", kind: "uncertainty" });
    await user.click(screen.getByRole("button", { name: "Accept the connection" }));
    const d = sent.find((c) => c.command_type === "learning.connection.decide")!;
    expect(d.payload).toEqual({ accept: true });
    expect(d.target?.record_id).toBe("rfl_c");
    // Discussing a connection opens the assistant with the question typed in, never sent.
    await user.click(within(screen.getByRole("region", { name: "Connections" })).getAllByRole("button", { name: /Discuss with the assistant/ })[1]!);
    expect(askRequests.take()).toEqual({ mode: "reasoning", question: expect.stringContaining("disagreement") });
    expect(sent.some((c) => c.command_type === "assistant.ask")).toBe(false);
  });

  test("a recurring term becomes a concept at its first place, in the student's words", async () => {
    const { learning, provenance, sent } = fakeCore();
    const user = userEvent.setup();
    const saved = vi.fn();
    render(<><LearningPanel learning={learning} provenance={provenance} projectId={PID} research={research} />
      <ConceptDialog api={learning} projectId={PID} onSaved={saved} /></>);
    await user.click(await screen.findByRole("button", { name: "Mark “autonomous systems” as a concept" }));
    const dialog = await screen.findByRole("dialog", { name: "Mark as a concept" });
    expect((within(dialog).getByLabelText("Term") as HTMLInputElement).value).toBe("autonomous systems");
    // Where it was met: the selection, checked by Folio (the other choices are declared).
    expect((within(dialog).getByLabelText(/In a source: Folio keeps the place/) as HTMLInputElement).checked).toBe(true);
    expect(within(dialog).getByText(/Kept as observed/)).toBeTruthy();
    await user.type(within(dialog).getByLabelText("Your definition, in your own words"), "Machines that act without a person deciding each step.");
    await user.click(within(dialog).getByRole("button", { name: "Save concept" }));
    const add = sent.find((c) => c.command_type === "learning.concept.add")!;
    expect(add.payload).toEqual({ term: "autonomous systems", definition: "Machines that act without a person deciding each step.", source_ids: [],
      origin: { type: "source", asset_id: AID, char_start: 40, char_end: 58, page: null } });
    await waitFor(() => expect(saved).toHaveBeenCalledWith("cpt_new"));
  });
});

describe("Marking a selection", () => {
  test("a selection in a source page keeps its exact characters; in the paper, its passage", () => {
    document.body.innerHTML = `<div class="fo-page" data-asset-id="${AID}"><p data-start="100">The <mark>kill</mark> chain is long.</p></div>
      <div class="fo-editor"><p data-segment-id="seg_1">Meaningful human control matters.</p></div>`;
    const p = document.querySelector("[data-start]")!;
    const r = document.createRange();
    r.setStart(p.childNodes[1]!.firstChild!, 0);
    r.setEnd(p.childNodes[2]!, 6);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(r);
    notePick(document, "doc_1");
    expect(lastPicked()).toEqual({ term: "kill chain", where: "a source", origin: { type: "source", asset_id: AID, char_start: 104, char_end: 114, page: null } });
    const q = document.querySelector("[data-segment-id]")!.firstChild!;
    const r2 = document.createRange();
    r2.setStart(q, 0); r2.setEnd(q, 24);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(r2);
    notePick(document, "doc_1");
    expect(lastPicked()?.origin).toEqual({ type: "paper", document_id: "doc_1", segment_id: "seg_1" });
    // Selecting elsewhere keeps the last pick.
    document.getSelection()!.removeAllRanges();
    notePick(document, "doc_1");
    expect(lastPicked()?.term).toBe("Meaningful human control");
    document.body.innerHTML = "";
  });

  test("the command palette entries are there and say why when they cannot run", async () => {
    const cmds = learningCommands({ learning: null, needProject: "Open a project first.", showInsights: () => {}, showMaps: () => {} });
    expect(cmds.map((c) => c.label)).toEqual(["Mark selection as a concept", "Mark selection as a concept now, define it later (Ctrl+Shift+K)",
      "Show or hide my concepts in the paper", "Learning: concepts, questions and connections", "Add a question or uncertainty", "Learning review", "Knowledge map"]);
    expect(cmds.every((c) => c.unavailable === "Open a project first." && c.icon)).toBe(true);
    const { learning } = fakeCore();
    const maps = vi.fn();
    const ok = learningCommands({ learning, needProject: undefined, showInsights: () => {}, showMaps: maps });
    ok.find((c) => c.id === "knowledge-map")!.run();
    expect(maps).toHaveBeenCalledWith("knowledge");
    // Marking with nothing selected opens the dialog empty.
    render(<ConceptDialog api={learning} projectId={PID} />);
    act(() => markSelectionAsConcept());
    expect(((await screen.findByLabelText("Term")) as HTMLInputElement).value).toBe("");
  });
});

describe("Learning review", () => {
  test("answers each question with counts and links, never a score; reflections and sharing are the student's", async () => {
    const { learning, provenance, sent } = fakeCore();
    const user = userEvent.setup();
    const openClaim = vi.fn(), openPassage = vi.fn(), openLearning = vi.fn();
    const { container } = render(<LearningReviewPanel learning={learning} provenance={provenance} projectId={PID}
      onOpenClaim={openClaim} onOpenPassage={openPassage} onOpenLearning={openLearning} />);
    const s = await screen.findByRole("region", { name: "What assumptions still need examination?" });
    expect(within(s).getByText("1 of 1 assumption has nothing linked yet.")).toBeTruthy();
    expect(within(s).getByText("How Folio answered: Assumptions with no link.")).toBeTruthy();
    await user.click(within(s).getByRole("button", { name: "Engineers know where the threshold matters." }));
    expect(openClaim).toHaveBeenCalledWith("clm_9");
    const f = screen.getByRole("region", { name: "What areas should I study further?" });
    await user.click(within(f).getByRole("button", { name: "Thresholds and blame" }));
    expect(openPassage).toHaveBeenCalledWith(AID, null);
    await user.click(within(f).getByRole("button", { name: "accountability" }));
    expect(openLearning).toHaveBeenCalledWith("cpt_1");
    expect(container.textContent).not.toMatch(/\d\s*%|score:|mastery level|grade:/i);
    expect(screen.getByText("Thresholds are decisions.")).toBeTruthy();

    await user.click(screen.getByLabelText("Include this review in my provenance and instructor reports"));
    expect(sent.find((c) => c.command_type === "learning.review.share")!.payload).toEqual({ include: true });
    await user.type(screen.getByLabelText("Write a reflection"), "I would read more on attribution.");
    await user.click(screen.getByRole("button", { name: "Save reflection" }));
    expect(sent.find((c) => c.command_type === "learning.record")!.payload).toEqual({ kind: "reflection", text: "I would read more on attribution." });
    await noAxe(container);
  });

  test("Insights shows Learning and the review as tabs when the core has them", async () => {
    const { learning, provenance } = fakeCore();
    const p = provenanceFrom({
      execute: async () => ({}),
      query: (async (name: string) => {
        switch (name) {
          case "provenance.work": return { idle_threshold_ms: 1, recording_paused: false, sessions: [], active_ms: 0, by_kind: [], first_activity_at: null, last_activity_at: null, pauses: [], paused_ms: 0 };
          case "provenance.timeline": return { truncated: false, entries: [] };
          case "provenance.milestones": case "provenance.sources": return [];
          case "learning.view": return VIEW;
          case "provenance.ai_statement": return { title: "S", markdown: "", html: "", fingerprint: "a".repeat(64), record_intact: true };
          default: return provenance;
        }
      }) as CoreTransport["query"],
    });
    const user = userEvent.setup();
    render(<Insights api={p} projectId={PID} onClose={() => {}} learning={learning} research={research} />);
    await user.click(await screen.findByRole("tab", { name: "Learning review" }));
    expect(await screen.findByRole("region", { name: "What have I learned so far?" })).toBeTruthy();
    await user.click(screen.getByRole("tab", { name: "Learning" }));
    expect(await screen.findByRole("heading", { name: "accountability" })).toBeTruthy();
  });
});

describe("Knowledge map", () => {
  test("draws concepts, definitions, sources, claims and questions; opens a concept; passes axe", async () => {
    const { t } = fakeCore();
    const openConcept = vi.fn(), openQuestion = vi.fn();
    const user = userEvent.setup();
    const { container } = render(<Maps api={mapsFrom(t)} projectId={PID} onClose={() => {}} onOpenClaim={() => {}} onOpenPassage={() => {}} onOpenSection={() => {}}
      onOpenConcept={openConcept} onOpenQuestion={openQuestion} initialTab="knowledge" />);
    const map = await screen.findByRole("group", { name: /Knowledge map: 1 concepts, 1 sources, 1 claims, 1 questions/ });
    const titles = [...container.querySelectorAll(".fo-map-coltitle")].map((x) => x.textContent);
    expect(titles).toEqual(["Concepts", "Definitions", "Sources", "Claims", "Questions"]);
    expect(within(map).getAllByRole("button")).toHaveLength(KNOWLEDGE.nodes.length);
    expect(screen.getByText(KNOWLEDGE.notes[0]!)).toBeTruthy();
    const dashed = [...container.querySelectorAll("path.fo-map-edge")].filter((p) => p.getAttribute("stroke-dasharray"));
    expect(dashed.map((p) => p.getAttribute("data-relation"))).toEqual(["connected"]);
    await user.click(within(map).getByRole("button", { name: /^Concept: accountability.*Definition revised/ }));
    expect(openConcept).toHaveBeenCalledWith("cpt_1");
    const details = screen.getByRole("region", { name: "Selected item" });
    expect(within(details).getAllByText("occurs in").length).toBeGreaterThan(0);
    await user.click(within(map).getByRole("button", { name: /^Definition: Having to answer/ }));
    expect(openConcept).toHaveBeenLastCalledWith("cpt_1");
    await user.click(within(map).getByRole("button", { name: /^Question: Are accountability.*Still uncertain/ }));
    expect(openQuestion).toHaveBeenCalledWith("qst_1");
    await noAxe(container);
  });

  test("the tab is offered only when the core has a knowledge map", async () => {
    const { t } = fakeCore();
    const api = mapsFrom(t);
    delete api.knowledge;
    render(<Maps api={api} projectId={PID} onClose={() => {}} onOpenClaim={() => {}} onOpenPassage={() => {}} onOpenSection={() => {}} initialTab="knowledge" />);
    expect(await screen.findByRole("tab", { name: "Evidence map" })).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByRole("tab", { name: "Knowledge map" })).toBeNull();
  });
});

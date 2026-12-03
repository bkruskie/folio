// Research maps against a fake core: nodes are the records the core returned, suggestions are
// drawn and named as suggestions, everything is reachable by keyboard and opens what it stands
// for, and the colours keep 4.5:1.
import { describe, expect, test, vi } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { Maps, LANE_COLOUR, ORIGIN_COLOUR, RELATION_COLOUR, type MapsProps } from "./Maps.tsx";
import { App } from "./App.tsx";
import { contrast, edgePath, layoutColumns, step, wrap } from "./mapLayout.ts";
import { mapsFrom } from "../data/maps.ts";
import { projectsFrom, type ProjectsApi } from "../data/projects.ts";
import { sourcesFrom } from "../data/sources.ts";
import { researchFrom } from "../data/research.ts";
import type { CoreTransport } from "../data/transport.ts";
import type { MapGraph } from "../contracts/MapGraph";
import type { MapNode } from "../contracts/MapNode";
import type { MapEdge } from "../contracts/MapEdge";
import type { MapTimeline } from "../contracts/MapTimeline";

const PID = "prj_01a232ba910774afa1d223b5757c9fff";
const AID = "ast_01a232ba910774afa1d223b5757c9fff";
const DOC = "doc_01a232ba910774afa1d223b5757c9fff";
const SEG = "seg_01a232ba910774afa1d223b5757c9fff";

function n(id: string, kind: MapNode["kind"], label: string, extra: Partial<MapNode> = {}): MapNode {
  return { id, kind, label, detail: null, claim_kind: null, basis: null, flags: [], gaps: [], asset_id: null, locator: null, document_id: null, segment_id: null, level: null, ...extra };
}
function e(from: string, to: string, relation: MapEdge["relation"], extra: Partial<MapEdge> = {}): MapEdge {
  return { id: `${from}>${to}`, from, to, relation, basis: "declared", reason: null, count: 1, via: null, unanswered: false, ...extra };
}

const EVIDENCE: MapGraph = {
  nodes: [
    n("clm_a", "claim", "Responsibility is fixed when the threshold is set.", { claim_kind: "paraphrase", basis: "declared", flags: ["contested", "unanswered_challenge", "gap"], gaps: ["Answer or acknowledge the challenge from “Thresholds cannot anticipate every adversary.”."], detail: "Rests on 1 evidence from 1 source" }),
    n("clm_b", "claim", "Thresholds cannot anticipate every adversary.", { claim_kind: "argument", basis: "declared", flags: ["counterargument"], detail: "Rests on no evidence" }),
    n("clm_c", "claim", "Slow attribution leaves nobody accountable.", { claim_kind: "argument", basis: "declared", detail: "Rests on no evidence" }),
    n("evd_q", "evidence", "“The engineer who sets the threshold has made the decision.”", { basis: "observed", flags: ["quote_found"], asset_id: AID, locator: { line_start: 2, line_end: 2, char_start: 57, char_end: 116, page: 2 }, detail: "Quote · page 2" }),
    n("evd_s", "evidence", "“Attribution of the incident took eleven days.”", { basis: "observed", asset_id: AID, detail: "Statistic · page 1" }),
    n("evd_o", "evidence", "Two engineers I asked disagreed.", { basis: "declared", flags: ["own_observation", "unused"], detail: "Your observation" }),
    n("src_1", "source", "Thresholds and blame", { detail: "Lindqvist, 2021", asset_id: AID }),
  ],
  edges: [
    e("clm_b", "clm_a", "challenges", { id: "rel_1", unanswered: true }),
    e("evd_q", "clm_a", "supports", { id: "rel_2" }),
    e("evd_s", "clm_c", "supports", { id: "rel_3", basis: "suggested", reason: "It reports eleven days." }),
    e("evd_q", "src_1", "taken_from", { basis: "observed" }),
    e("evd_s", "src_1", "taken_from", { basis: "observed" }),
  ],
  notes: ["1 link is the assistant's suggestion, drawn dashed: it counts for nothing until you accept it."],
};
const ARGUMENT: MapGraph = {
  nodes: [
    n("clm_b", "claim", "Thresholds cannot anticipate every adversary.", { claim_kind: "argument", basis: "declared" }),
    n("clm_h", "claim", "Faster attribution would restore accountability.", { claim_kind: "hypothesis", basis: "declared", flags: ["tentative"] }),
    n("clm_a", "claim", "Responsibility is fixed.", { claim_kind: "paraphrase", basis: "declared" }),
  ],
  edges: [e("clm_b", "clm_a", "challenges"), e("clm_a", "clm_h", "rests_on", { basis: "suggested" })],
  notes: [],
};
const SOURCES: MapGraph = {
  nodes: [
    n(DOC, "document", "Essay", { document_id: DOC, detail: "420 words" }),
    n(SEG, "section", "Introduction", { document_id: DOC, segment_id: SEG, level: 1, detail: "1 citation" }),
    n("src_1", "source", "Thresholds and blame", { asset_id: AID }),
    n("src_2", "source", "A book never cited", { flags: ["not_cited"] }),
  ],
  edges: [e(DOC, SEG, "contains", { basis: "observed" }), e(SEG, "src_1", "cites", { basis: "observed", via: "direct", count: 3 })],
  notes: [],
};
const T0 = Date.UTC(2026, 10, 2, 9, 0);
const TIMELINE: MapTimeline = {
  items: [
    { lane: "sources", at: T0, end_at: null, label: "lindqvist.pdf", change: null, origins: [], basis: "observed", record_id: AID, document_id: null, asset_id: AID },
    { lane: "work", at: T0, end_at: T0 + 25 * 60_000, label: "25 min of recorded activity", change: null, origins: [], basis: "observed", record_id: "wss_1", document_id: null, asset_id: null },
    { lane: "writing", at: T0 + 60_000, end_at: null, label: "A working title.", change: "created", origins: ["typed"], basis: "declared", record_id: SEG, document_id: DOC, asset_id: null },
    { lane: "writing", at: T0 + 120_000, end_at: null, label: "A better working title.", change: "edited", origins: [], basis: null, record_id: SEG, document_id: DOC, asset_id: null },
    { lane: "evidence", at: T0 + 180_000, end_at: null, label: "Quote · proposed by the assistant: inherited", change: null, origins: [], basis: "suggested", record_id: "evd_p", document_id: null, asset_id: AID },
  ],
  start: T0, end: T0 + 25 * 60_000,
  writing: [{ origin: "typed", changes: 1 }, { origin: "not_reported", changes: 1 }],
  active_ms: 25 * 60_000, truncated: false, notes: [],
};

function fakeTransport(): CoreTransport {
  return {
    execute: async () => ({}),
    query: (async (name: string) => {
      switch (name) {
        case "maps.evidence": return EVIDENCE;
        case "maps.argument": return ARGUMENT;
        case "maps.sources": return SOURCES;
        case "maps.timeline": return TIMELINE;
        default: throw { code: "VALIDATION_UNKNOWN_COMMAND", summary: `Unknown query ${name}.`, correlation_id: "x" };
      }
    }) as CoreTransport["query"],
  };
}

function setup() {
  const calls = { claim: vi.fn(), passage: vi.fn(), section: vi.fn(), assistant: vi.fn(), close: vi.fn() };
  const props: MapsProps = {
    api: mapsFrom(fakeTransport()), projectId: PID, onClose: calls.close,
    onOpenClaim: calls.claim, onOpenPassage: calls.passage, onOpenSection: calls.section, onOpenAssistant: calls.assistant,
  };
  const r = render(<Maps {...props} />);
  return { calls, ...r };
}

const noAxeViolations = async (el: Element) => {
  const r = await axe.run(el, { rules: { "color-contrast": { enabled: false } } });
  expect(r.violations.map((v) => `${v.id}: ${v.nodes.map((x) => x.target).join(" ")}`)).toEqual([]);
};

describe("Evidence map", () => {
  test("draws the core's records, names suggestions as suggestions, and passes axe", async () => {
    const { container } = setup();
    const map = await screen.findByRole("group", { name: /Evidence map: 3 claims, 3 evidence, 1 sources/ });
    const nodes = within(map).getAllByRole("button");
    expect(nodes).toHaveLength(EVIDENCE.nodes.length);
    expect(screen.getByRole("button", { name: /^Claim \(paraphrase\): Responsibility is fixed.*Contested, Unanswered challenge/ })).toBeTruthy();
    expect(screen.getByText(EVIDENCE.notes[0]!)).toBeTruthy();
    // Suggested edges are dashed; declared ones are not.
    const dashed = [...container.querySelectorAll("path.fo-map-edge")].filter((p) => p.getAttribute("stroke-dasharray"));
    expect(dashed.map((p) => p.getAttribute("data-basis"))).toEqual(["suggested"]);
    // One tab stop; the others are reached with the arrow keys.
    expect(nodes.filter((b) => b.getAttribute("tabindex") === "0")).toHaveLength(1);
    await noAxeViolations(container);
  });

  test("keyboard: arrows move, the details list connections in words, Enter opens the passage", async () => {
    const { calls } = setup();
    const user = userEvent.setup();
    await screen.findByRole("group", { name: /Evidence map/ });
    const first = screen.getByRole("button", { name: /^Claim \(paraphrase\)/ });
    expect(first.getAttribute("tabindex")).toBe("0");
    act(() => first.focus());
    expect(first).toHaveFocus();
    const details = screen.getByRole("region", { name: "Selected item" });
    expect(within(details).getByText("challenged by")).toBeTruthy();
    expect(within(details).getByText("Not answered yet")).toBeTruthy();
    expect(within(details).getByText(/Answer or acknowledge the challenge/)).toBeTruthy();
    await user.keyboard("{ArrowDown}{ArrowDown}");
    expect(screen.getByRole("button", { name: /^Claim \(your argument\): Slow attribution/ })).toHaveFocus();
    expect(within(details).getByText("Suggested by the assistant, not accepted")).toBeTruthy();
    expect(within(details).getByText("Reason given: It reports eleven days.")).toBeTruthy();
    await user.keyboard("{ArrowRight}");
    // Evidence is ordered beside the claims it bears on; the unused observation comes last.
    expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Evidence: Two engineers/);
    await user.keyboard("{ArrowUp}{ArrowUp}");
    expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Evidence: “The engineer/);
    await user.keyboard("{Enter}");
    expect(calls.passage).toHaveBeenCalledTimes(1);
    expect(calls.passage).toHaveBeenCalledWith(AID, 57);
    // Clicking a claim shows it; the observation has no file to open and says so.
    await user.click(first);
    expect(calls.claim).toHaveBeenCalledWith("clm_a");
    await user.click(screen.getByRole("button", { name: /^Evidence: Two engineers/ }));
    expect(screen.getByText("Your own observation: there is no file to open.")).toBeTruthy();
    expect(calls.passage).toHaveBeenCalledTimes(1);
  });
});

describe("Argument and source maps", () => {
  test("the argument map groups claims by kind and marks tentative ones", async () => {
    const { container } = setup();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "Argument map" }));
    const map = await screen.findByRole("group", { name: /Argument map: 3 claims, 2 links/ });
    const titles = [...container.querySelectorAll(".fo-map-coltitle")].map((t) => t.textContent);
    expect(titles).toEqual(["From sources and notes", "Tentative", "Your arguments"]);
    const h = within(map).getByRole("button", { name: /hypothesis or conjecture.*Tentative/ });
    expect(h.querySelector("rect")?.getAttribute("stroke-dasharray")).toBe("5 4");
    await noAxeViolations(container);
  });

  test("the source map opens a section in the paper and shows uncited sources", async () => {
    const { calls, container } = setup();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "Source map" }));
    await screen.findByRole("group", { name: /Source map: 1 sections, 2 sources/ });
    expect(screen.getByRole("button", { name: /^Source: A book never cited.*Not cited in the paper/ })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: /^Section: Introduction/ }));
    expect(calls.section).toHaveBeenCalledWith(DOC, SEG);
    const thick = [...container.querySelectorAll('path[data-relation="cites"]')][0]!;
    expect(Number(thick.getAttribute("stroke-width"))).toBeGreaterThan(1.5);
    expect(within(screen.getByRole("region", { name: "Selected item" })).getByText("· 3 citations")).toBeTruthy();
  });
});

describe("Contribution timeline", () => {
  test("shows writing by declared origin, never guesses one, and opens what an item stands for", async () => {
    const { calls, container } = setup();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("tab", { name: "Contribution timeline" }));
    await screen.findByRole("group", { name: /Contribution timeline: 5 recorded items/ });
    const legend = screen.getByRole("list", { name: "Writing by origin" });
    expect(within(legend).getByText("Typed")).toBeTruthy();
    expect(within(legend).getByText("Origin not reported")).toBeTruthy();
    expect(screen.getByText(/Recorded activity: 25 min/)).toBeTruthy();
    const edit = screen.getByRole("button", { name: /^Writing, .*edited: A better working title\. Origin not reported\.?$/ });
    const proposal = screen.getByRole("button", { name: /^Evidence, .*suggested, not accepted$/ });
    expect(proposal.querySelector("rect")?.getAttribute("stroke-dasharray")).toBe("3 2");
    await user.click(edit);
    expect(calls.section).toHaveBeenCalledWith(DOC, SEG);
    // Keyboard: up and down change lanes.
    act(() => edit.focus());
    await user.keyboard("{ArrowDown}");
    expect(document.activeElement?.getAttribute("aria-label")).toMatch(/^Sources imported/);
    await user.keyboard("{Enter}");
    expect(calls.passage).toHaveBeenCalledWith(AID, null);
    await noAxeViolations(container);
  });
});

describe("layout", () => {
  test("an edge that skips a column runs between rows, never behind a box in between", () => {
    // Four columns, one claim in each, all on the first row: the challenge from column 3 to
    // column 1 used to run straight through the box in column 2.
    const nodes = [n("q", "claim", "quote"), n("s", "claim", "synthesis"), n("h", "claim", "hypothesis"), n("o", "claim", "objection")];
    const cols: Record<string, number> = { q: 0, s: 1, h: 2, o: 3 };
    const l = layoutColumns(nodes, [e("o", "s", "challenges")], (x) => cols[x.id]!, () => false);
    const d = edgePath(l.boxes.get("o")!, l.boxes.get("s")!);
    const run = /C [^C]*? (\S+) (\S+) L (\S+) (\S+)/.exec(d)!;
    const lane = Number(run[2]);
    expect(Number(run[4])).toBe(lane); // horizontal
    const between = l.boxes.get("h")!;
    expect(lane < between.y || lane > between.y + between.h).toBe(true);
    // Neighbouring columns keep the plain curve.
    expect(edgePath(l.boxes.get("h")!, l.boxes.get("s")!)).not.toContain(" L ");
  });

  test("is deterministic and orders a column by what it connects to", () => {
    const nodes = [n("c1", "claim", "a"), n("c2", "claim", "b"), n("e1", "evidence", "x"), n("e2", "evidence", "y"), n("e3", "evidence", "lonely")];
    const edges = [e("e2", "c1", "supports"), e("e1", "c2", "supports")];
    const colOf = (x: MapNode) => (x.kind === "claim" ? 0 : 1);
    const a = layoutColumns(nodes, edges, colOf, (c) => c === 0);
    const b = layoutColumns(nodes, edges, colOf, (c) => c === 0);
    expect(a.columns).toEqual([["c1", "c2"], ["e2", "e1", "e3"]]);
    expect([...a.boxes.values()]).toEqual([...b.boxes.values()]);
    expect(edgePath(a.boxes.get("e2")!, a.boxes.get("c1")!)).toMatch(/^M /);
    expect(step(a.columns, "c1", "ArrowRight")).toBe("e2");
    expect(step(a.columns, "c2", "ArrowRight")).toBe("e3");
    expect(step(a.columns, "c1", "ArrowUp")).toBeNull();
    expect(step(a.columns, "e1", "ArrowLeft", "columns")).toBe("e2");
    expect(step(a.columns, "e1", "ArrowUp", "columns")).toBe("c2");
  });
  test("wraps words into lines and marks a cut", () => {
    expect(wrap("one two three", 20, 2)).toEqual(["one two three"]);
    expect(wrap("alpha beta gamma delta epsilon", 11, 2)).toEqual(["alpha beta", "gamma…"]);
  });
  test("every colour used for marks and text keeps 4.5:1 on white and on the cream panel", () => {
    const colours = [...Object.values(RELATION_COLOUR), ...Object.values(ORIGIN_COLOUR), ...Object.values(LANE_COLOUR), "#5f5850", "#2a2724"];
    for (const c of colours) {
      for (const bg of ["#ffffff", "#faf7f1", "#fffdf9", "#eef3f9", "#f1f6ee"]) {
        expect(contrast(c, bg), `${c} on ${bg}`).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});

describe("in the workspace", () => {
  test("Maps sits next to Project insights, and a source node opens the source", async () => {
    const project = { id: PID, name: "Essay", status: "active", revision: 1, created_at: 0, updated_at: 0, last_opened_at: null, folder_present: true };
    const asset = { id: AID, name: "lindqvist.pdf", media_type: "application/pdf", size: 10, sha256: "ab".repeat(32), retention: "kept", extraction: "extracted", extraction_error: null, segments: 1, revision: 1, created_at: 0 };
    const base = fakeTransport();
    const t: CoreTransport = {
      execute: async () => ({}),
      query: (async (name: string, args?: unknown) => {
        switch (name) {
          case "projects.list": return [project];
          case "project.current": return PID;
          case "assets.list": return [asset];
          case "evidence.list": case "claims.list": return [];
          case "record.verify": return { events: 1, fingerprint: "f".repeat(64), broken_at: null };
          case "asset.text": return { asset, text: "Words.", segments: [{ seq: 0, text: "Words.", locator: { line_start: 1, line_end: 1, char_start: 0, char_end: 6, page: 1 } }] };
          default: return (base.query as (n: string, a?: unknown) => Promise<unknown>)(name, args);
        }
      }) as CoreTransport["query"],
    };
    const projects = projectsFrom(t) as { kind: "core" } & ProjectsApi;
    const user = userEvent.setup();
    render(<App projects={projects} sources={sourcesFrom(t)} research={researchFrom(t)} maps={mapsFrom(t)} />);
    // Research › Maps ▾ (ADR-0062).
    await user.click(await screen.findByRole("tab", { name: "Research" }));
    await user.click(await screen.findByRole("button", { name: "Maps" }));
    await user.click(await screen.findByRole("menuitem", { name: "Source map" }));
    await screen.findByRole("heading", { name: "Research maps" });
    await user.click(await screen.findByRole("button", { name: /^Source: Thresholds and blame/ }));
    await waitFor(() => expect(screen.queryByRole("heading", { name: "Research maps" })).toBeNull());
    expect(await screen.findByRole("region", { name: "Page 1" })).toBeTruthy();
  });
});

// Research maps (Phase 5): the evidence map, argument map, source map, knowledge map and contribution timeline.
// Optional views beside the editor, never instead of it. Everything drawn is a stored record the
// core returned (domain::maps); a dashed line is the assistant's suggestion and is said to be one.
// Every node is reachable by keyboard (one tab stop, arrow keys inside) and opens what it stands for.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { Basis } from "../contracts/Basis";
import type { MapEdge } from "../contracts/MapEdge";
import type { MapFlag } from "../contracts/MapFlag";
import type { MapGraph } from "../contracts/MapGraph";
import type { MapLane } from "../contracts/MapLane";
import type { MapNode } from "../contracts/MapNode";
import type { MapRelation } from "../contracts/MapRelation";
import type { MapTimeline } from "../contracts/MapTimeline";
import type { MapTimelineItem } from "../contracts/MapTimelineItem";
import type { WritingOrigin } from "../contracts/WritingOrigin";
import type { ClaimKind } from "../contracts/ClaimKind";
import type { MapsApi } from "../data/maps.ts";
import { claimLabel } from "../data/research.ts";
import { duration } from "../data/provenance.ts";
import { failureText } from "../data/transport.ts";
import { NODE_H, NODE_W, PAD_TOP, edgePath, layoutColumns, step, timeScale, wrap, type Box, type Layout } from "./mapLayout.ts";
import "./maps.css";
import { formatDate } from "../i18n/index.ts";
import { announce } from "../components/guide.tsx";
import { AUTHOR_WORD, RELATION_BACK, RELATION_WORD } from "./learning/relations.ts";
import { EdgeControls, LinkChooser, MapLinksPanel } from "./maps/MapLinkEditor.tsx";
import { linkChoices, type MapEditApi } from "./maps/linkEdit.ts";

export type MapTab = "evidence" | "argument" | "sources" | "knowledge" | "timeline";

export interface MapsProps {
  api: MapsApi;
  projectId: string;
  onClose: () => void;
  /** Show a claim (in the claims panel). */
  onOpenClaim: (claimId: string) => void;
  /** Open a file, at a passage when `charStart` is known. */
  onOpenPassage: (assetId: string, charStart: number | null) => void;
  /** Open the paper, at a segment when known. */
  onOpenSection: (documentId: string, segmentId: string | null) => void;
  /** Show the assistant's sessions. */
  onOpenAssistant?: (() => void) | undefined;
  /** Show a concept (in Learning). */
  onOpenConcept?: ((conceptId: string) => void) | undefined;
  /** Show a question or uncertainty (in Learning). */
  onOpenQuestion?: ((questionId: string) => void) | undefined;
  /** The tab to open first. */
  initialTab?: MapTab | undefined;
  /** Draw, relabel and remove links on the evidence, argument and knowledge maps (ADR-0062). */
  edit?: MapEditApi | undefined;
}

// Colours: every one is used for text or a 3px+ mark on white or the cream panel, and passes
// 4.5:1 on both (checked in Maps.test.tsx). Lines never rely on colour alone: suggested lines are
// dashed, and every relation is named in words.
export const RELATION_COLOUR: Record<MapRelation, string> = {
  supports: "#24501f", challenges: "#7a2418", qualifies: "#7a4510", rests_on: "#24496f",
  taken_from: "#5f5850", cites: "#5f5850", contains: "#5f5850",
  defines: "#0f5a5a", related: "#5f5850", about: "#7a4510", mentions: "#3d4f1c", connected: "#6a2f7a",
};
export const ORIGIN_COLOUR: Record<WritingOrigin, string> = {
  typed: "#2e5a88", pasted_internal: "#24501f", pasted_external: "#7a4510",
  ai_suggestion: "#6a2f7a", writing_check: "#3d4f1c", thesaurus: "#4a3d1c", restored: "#0f5a5a", combined: "#3f3f74", not_reported: "#5f5850",
};
export const LANE_COLOUR: Record<Exclude<MapLane, "writing">, string> = {
  sources: "#24496f", evidence: "#24501f", ai: "#6a2f7a", milestones: "#7a4510", work: "#5f5850",
};

const ORIGIN_WORD: Record<WritingOrigin, string> = {
  typed: "Typed", pasted_internal: "Pasted from inside Folio", pasted_external: "Pasted from outside Folio",
  ai_suggestion: "From an accepted AI suggestion", writing_check: "A writing-check suggestion you applied (not AI)", thesaurus: "A synonym you chose in the thesaurus (not AI)", restored: "Restored from an earlier version", combined: "Taken in when two copies were combined", not_reported: "Origin not reported",
};
const LANE_WORD: Record<MapLane, string> = {
  writing: "Writing", sources: "Sources imported", evidence: "Evidence", ai: "AI sessions", milestones: "Milestones", work: "Work sessions",
};
const LANES: MapLane[] = ["writing", "sources", "evidence", "ai", "milestones", "work"];
const KIND_WORD: Record<MapNode["kind"], string> = {
  claim: "Claim", evidence: "Evidence", source: "Source", file: "File", document: "Paper", section: "Section",
  concept: "Concept", definition: "Definition", question: "Question",
};
const FLAG_WORD: Record<MapFlag, string> = {
  contested: "Contested", unanswered_challenge: "Unanswered challenge", tentative: "Tentative", gap: "Has gaps",
  kind_suggested: "Kind only suggested", counterargument: "Counterargument", proposed: "Proposed, not accepted",
  quote_found: "Found word for word", quote_not_found: "Not found in the source", own_observation: "Your observation",
  unused: "No claim uses it", not_cited: "Not cited in the paper", set_aside: "Set aside", withdrawn: "Withdrawn",
  user_generated: "User-generated source", source_contested: "Contested source",
  open_question: "Open question", uncertainty: "Still uncertain", settled: "Answered or dropped",
  revised: "Definition revised", no_source: "No source linked yet",
};
const BASIS_WORD: Record<Basis, string> = {
  observed: "checked by Folio", declared: "you said so", suggested: "suggested by the assistant — not accepted",
};
/** How an edge reads from each end. */
const REL_OUT: Record<MapRelation, string> = {
  supports: "supports", challenges: "challenges", qualifies: "qualifies", rests_on: "is a ground for",
  taken_from: "taken from", cites: "cites", contains: "contains",
  defines: "defines", related: "related to", about: "is about", mentions: "occurs in", connected: "connected to",
};
const REL_IN: Record<MapRelation, string> = {
  supports: "supported by", challenges: "challenged by", qualifies: "qualified by", rests_on: "rests on",
  taken_from: "source of", cites: "cited in", contains: "part of",
  defines: "defined by", related: "related to", about: "asked about by", mentions: "mentions", connected: "connected to",
};

/** Which column of the argument map a kind of claim sits in. */
const ARG_GROUP: Record<ClaimKind, number> = {
  quotation: 0, paraphrase: 0, summary: 0, statistic: 0, observation: 0,
  synthesis: 1, interpretation: 1, inference: 1,
  assumption: 2, hypothesis: 2,
  argument: 3,
};
const ARG_TITLES = ["From sources and notes", "Reasoning", "Tentative", "Your arguments"];

interface Shape { colOf: (n: MapNode) => number | null; fixed: (c: number) => boolean; titles: string[] }

function shapeFor(tab: Exclude<MapTab, "timeline">, g: MapGraph): Shape {
  if (tab === "knowledge") {
    // Concepts ↔ definitions ↔ sources ↔ claims ↔ questions; only the columns that have something.
    const col: Partial<Record<MapNode["kind"], number>> = { concept: 0, definition: 1, evidence: 1, source: 2, file: 2, claim: 3, question: 4 };
    const titles = ["Concepts", "Definitions", "Sources", "Claims", "Questions"];
    const used = [...new Set(g.nodes.map((n) => col[n.kind]).filter((c): c is number => c != null))].sort((a, b) => a - b);
    return { colOf: (n) => (col[n.kind] == null ? null : used.indexOf(col[n.kind]!)), fixed: (c) => used[c] === 0, titles: used.map((u) => titles[u]!) };
  }
  if (tab === "evidence") {
    return {
      colOf: (n) => (n.kind === "claim" ? 0 : n.kind === "evidence" ? 1 : n.kind === "source" || n.kind === "file" ? 2 : null),
      fixed: (c) => c === 0, titles: ["Claims", "Evidence", "Sources"],
    };
  }
  if (tab === "sources") {
    return {
      colOf: (n) => (n.kind === "document" ? 0 : n.kind === "section" ? 1 : n.kind === "source" || n.kind === "file" ? 2 : null),
      fixed: (c) => c < 2, titles: ["Papers", "Sections", "Sources"],
    };
  }
  // Argument map: only the groups that have claims get a column.
  const used = [...new Set(g.nodes.map((n) => (n.claim_kind ? ARG_GROUP[n.claim_kind] : 3)))].sort((a, b) => a - b);
  return {
    colOf: (n) => used.indexOf(n.claim_kind ? ARG_GROUP[n.claim_kind] : 3),
    fixed: () => false, titles: used.map((u) => ARG_TITLES[u] ?? ""),
  };
}

function nodeName(n: MapNode): string {
  const kind = n.kind === "claim" && n.claim_kind ? `${KIND_WORD.claim} (${claimLabel(n.claim_kind).toLowerCase()})` : KIND_WORD[n.kind];
  const parts = [`${kind}: ${n.label}`];
  if (n.detail) parts.push(n.detail);
  if (n.flags.length) parts.push(n.flags.map((f) => FLAG_WORD[f]).join(", "));
  if (n.basis === "suggested") parts.push(n.kind === "claim" ? "Kind suggested by the assistant" : "Suggested by the assistant, not accepted");
  return sentences(parts);
}

/** Join phrases into sentences without doubling the full stop a record's own words end with. */
function sentences(parts: string[]): string {
  return parts.map((p) => p.trim()).filter(Boolean).map((p, i, all) => (i < all.length - 1 && !/[.!?…”"]$/.test(p) ? `${p}.` : p)).join(" ");
}

function opener(n: MapNode, p: MapsProps): (() => void) | null {
  switch (n.kind) {
    case "claim": return () => p.onOpenClaim(n.id);
    case "evidence": case "source": case "file":
      return n.asset_id ? () => p.onOpenPassage(n.asset_id!, n.locator?.char_start ?? null) : null;
    case "document": return n.document_id ? () => p.onOpenSection(n.document_id!, null) : null;
    case "section": return n.document_id ? () => p.onOpenSection(n.document_id!, n.segment_id) : null;
    case "concept": case "definition": {
      const id = n.id.replace(/#definition$/, "");
      return p.onOpenConcept ? () => p.onOpenConcept!(id) : null;
    }
    case "question": return p.onOpenQuestion ? () => p.onOpenQuestion!(n.id) : null;
  }
}

function openWord(n: MapNode): string {
  switch (n.kind) {
    case "claim": return "Show this claim";
    case "evidence": return "Open the passage";
    case "source": case "file": return "Open the source";
    case "concept": case "definition": return "Show this concept";
    case "question": return "Show this question";
    default: return "Open in the paper";
  }
}

export function Maps(props: MapsProps) {
  const { api, onClose } = props;
  const [tab, setTab] = useState<MapTab>(props.initialTab && (props.initialTab !== "knowledge" || api.knowledge) ? props.initialTab : "evidence");
  const [graph, setGraph] = useState<MapGraph | null>(null);
  const [timeline, setTimeline] = useState<MapTimeline | null>(null);
  const [problem, setProblem] = useState<string | null>(null);

  const load = useCallback(async (which: MapTab) => {
    try {
      setProblem(null);
      if (which === "timeline") setTimeline(await api.timeline());
      else if (which === "knowledge") { if (api.knowledge) setGraph(await api.knowledge()); }
      else setGraph(await (which === "evidence" ? api.evidence() : which === "argument" ? api.argument() : api.sources()));
    } catch (e) { setProblem(failureText(e)); }
  }, [api]);

  useEffect(() => { setGraph(null); void load(tab); }, [tab, load]);
  useEffect(() => {
    const stop = api.watch(() => void load(tab));
    return () => stop();
  }, [api, tab, load]);

  const tabs: [MapTab, string][] = [["evidence", "Evidence map"], ["argument", "Argument map"], ["sources", "Source map"],
    ...(api.knowledge ? [["knowledge", "Knowledge map"] as [MapTab, string]] : []), ["timeline", "Contribution timeline"]];
  return (
    <section className="fo-insights fo-maps" aria-labelledby="fo-maps-title">
      <div className="fo-ins-head">
        <h2 id="fo-maps-title">Research maps</h2>
        <span className="fo-muted">Drawn from your records. Dashed lines and outlines are the assistant's suggestions; they count for nothing until you accept them.</span>
        <span className="fo-grow" />
        <button className="fo-link" onClick={onClose}>Back to the paper</button>
      </div>
      <div className="fo-tabs" role="tablist" aria-label="Maps">
        {tabs.map(([t, word]) => (
          <button key={t} id={`fo-map-tab-${t}`} role="tab" className="fo-tab" aria-selected={tab === t} aria-controls="fo-map-panel" onClick={() => setTab(t)}>{word}</button>
        ))}
      </div>
      <div id="fo-map-panel" role="tabpanel" aria-labelledby={`fo-map-tab-${tab}`} className="fo-ins-body">
        {problem ? <p role="alert" className="fo-map-problem">{problem}</p> : null}
        {tab === "timeline"
          ? (timeline ? <TimelineView t={timeline} p={props} /> : !problem ? <p className="fo-muted">Reading the record…</p> : null)
          : (graph ? <GraphView key={tab} tab={tab} g={graph} p={props} /> : !problem ? <p className="fo-muted">Reading the record…</p> : null)}
      </div>
    </section>
  );
}

// ---------------------------------------------------------------------------------------------
// Graphs

function GraphView({ tab, g, p }: { tab: Exclude<MapTab, "timeline">; g: MapGraph; p: MapsProps }) {
  const shape = useMemo(() => shapeFor(tab, g), [tab, g]);
  const layout: Layout = useMemo(() => layoutColumns(g.nodes, g.edges, shape.colOf, shape.fixed), [g, shape]);
  const byId = useMemo(() => new Map(g.nodes.map((n) => [n.id, n])), [g]);
  const first = layout.columns.find((c) => c.length)?.[0] ?? null;
  const [focus, setFocus] = useState<string | null>(null);
  const current = focus && layout.boxes.has(focus) ? focus : null;
  const tabStop = current ?? first;
  const refs = useRef(new Map<string, SVGGElement>());
  const move = (id: string | null) => {
    if (!id) return;
    setFocus(id);
    refs.current.get(id)?.focus();
  };
  // Drawing a link (ADR-0062): choose an item, press L (or the button), then choose what it
  // links to (arrow keys and Enter, or a click). Escape stops.
  const editTab = tab === "sources" ? null : tab;
  const edit = editTab && p.edit ? p.edit : null;
  const [drawFrom, setDrawFrom] = useState<string | null>(null);
  const [pending, setPending] = useState<{ from: MapNode; to: MapNode } | null>(null);
  const [editProblem, setEditProblem] = useState<string | null>(null);
  const startDrawing = (n: MapNode) => {
    if (!edit) return;
    setDrawFrom(n.id);
    announce(`Drawing a link from “${n.label}”. Move to what it links to and press Enter, or click it. Escape stops.`);
  };
  const finishDrawing = (n: MapNode) => {
    const from = drawFrom ? byId.get(drawFrom) : null;
    setDrawFrom(null);
    if (!from || from.id === n.id || !editTab) { announce("No link drawn."); return; }
    setPending({ from, to: n });
  };
  const onKey = (e: KeyboardEvent, n: MapNode) => {
    if (e.key === "Escape" && drawFrom) { e.preventDefault(); setDrawFrom(null); announce("No link drawn."); return; }
    if (edit && !drawFrom && (e.key === "l" || e.key === "L") && !e.ctrlKey && !e.metaKey && !e.altKey) { e.preventDefault(); startDrawing(n); return; }
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      if (drawFrom) { finishDrawing(n); return; }
      opener(n, p)?.();
      return;
    }
    const next = step(layout.columns, n.id, e.key, "rows");
    if (next) { e.preventDefault(); move(next); }
  };
  const lit = (e: MapEdge) => current != null && (e.from === current || e.to === current);
  const counts = (k: MapNode["kind"][]) => g.nodes.filter((n) => k.includes(n.kind)).length;
  const summary = tab === "evidence"
    ? `${counts(["claim"])} claims, ${counts(["evidence"])} evidence, ${counts(["source", "file"])} sources`
    : tab === "argument" ? `${counts(["claim"])} claims, ${g.edges.length} links between them`
    : tab === "knowledge" ? `${counts(["concept"])} concepts, ${counts(["source", "file"])} sources, ${counts(["claim"])} claims, ${counts(["question"])} questions`
    : `${counts(["section"])} sections, ${counts(["source", "file"])} sources`;
  const name = tab === "evidence" ? "Evidence map" : tab === "argument" ? "Argument map" : tab === "knowledge" ? "Knowledge map" : "Source map";
  const focused = current ? byId.get(current) ?? null : null;
  const drawing = drawFrom ? byId.get(drawFrom) ?? null : null;

  return (
    <div className="fo-map-wrap">
      {drawing ? (
        <p className="fo-map-drawing" role="status">Drawing a link from “{drawing.label}”: choose what it links to (Enter or click). <button className="fo-link" onClick={() => setDrawFrom(null)}>Stop</button></p>
      ) : null}
      {pending && edit && editTab ? <LinkChooser tab={editTab} from={pending.from} to={pending.to} api={edit} onClose={() => { setPending(null); move(pending.to.id); }} /> : null}
      {editProblem ? <p className="fo-map-problem" role="alert">{editProblem}</p> : null}
      {g.notes.length ? <ul className="fo-map-notes">{g.notes.map((n) => <li key={n}>{n}</li>)}</ul> : null}
      <Legend tab={tab} />
      {g.nodes.length ? (
        <div className="fo-map-cols">
          <div className="fo-map-scroll">
            <svg className="fo-map-svg" role="group" aria-label={`${name}: ${summary}. Use the arrow keys to move between items and Enter to open one.`}
              width={layout.width} height={layout.height} viewBox={`0 0 ${layout.width} ${layout.height}`}
              style={{ width: "100%", height: "auto", maxWidth: layout.width, minWidth: Math.min(layout.width, 640) }}>
              <defs>
                {Object.entries(RELATION_COLOUR).map(([r, c]) => (
                  <marker key={r} id={`fo-arrow-${r}`} viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
                    <path d="M 0 0 L 10 5 L 0 10 z" fill={c} />
                  </marker>
                ))}
              </defs>
              {layout.columns.map((ids, c) => ids.length ? (
                <text key={c} className="fo-map-coltitle" x={layout.boxes.get(ids[0]!)!.x} y={PAD_TOP - 14} aria-hidden="true">{shape.titles[c] ?? ""}</text>
              ) : null)}
              <g aria-hidden="true">
                {g.edges.map((e) => {
                  const a = layout.boxes.get(e.from), b = layout.boxes.get(e.to);
                  if (!a || !b) return null;
                  return (
                    <path key={e.id} d={edgePath(a, b)} className="fo-map-edge" data-basis={e.basis} data-relation={e.relation}
                      data-lit={lit(e) ? "true" : current ? "dim" : undefined}
                      stroke={RELATION_COLOUR[e.relation]} strokeWidth={Math.min(1.5 + (e.count - 1) * 0.75, 5)}
                      strokeDasharray={e.basis === "suggested" ? "6 5" : undefined} fill="none" markerEnd={`url(#fo-arrow-${e.relation})`}>
                      <title>{edgeWords(e, byId)}</title>
                    </path>
                  );
                })}
              </g>
              {g.nodes.map((n) => {
                const b = layout.boxes.get(n.id);
                if (!b) return null;
                return (
                  <NodeShape key={n.id} n={n} b={b} focused={current === n.id} tabbable={tabStop === n.id}
                    drawFrom={drawFrom === n.id} target={drawing != null && editTab != null && linkChoices(editTab, drawing, n).length > 0}
                    refFn={(el) => { if (el) refs.current.set(n.id, el); else refs.current.delete(n.id); }}
                    onFocus={() => setFocus(n.id)} onClick={() => { setFocus(n.id); if (drawFrom) finishDrawing(n); else opener(n, p)?.(); }} onKey={(e) => onKey(e, n)} />
                );
              })}
            </svg>
          </div>
          <Details n={focused} g={g} byId={byId} p={p} onFocus={move}
            edit={edit} onDraw={edit ? startDrawing : undefined} onProblem={setEditProblem} />
        </div>
      ) : null}
      {edit && editTab ? <MapLinksPanel tab={editTab} g={g} api={edit} words={(e) => edgeWords(e, byId, false)} /> : null}
    </div>
  );
}

function edgeWords(e: MapEdge, byId: Map<string, MapNode>, withWho = true): string {
  const a = byId.get(e.from), b = byId.get(e.to);
  const count = e.relation === "cites" && e.count > 1 ? ` (${e.count} citations)` : "";
  const via = e.via === "claim" ? ", through a cited claim" : e.via === "evidence" ? ", through cited evidence" : "";
  const verb = e.concept_relation ? RELATION_WORD[e.concept_relation] : REL_OUT[e.relation];
  const who = e.drawn_by ? AUTHOR_WORD[e.drawn_by] : BASIS_WORD[e.basis];
  return withWho ? `${a?.label ?? e.from} ${verb} ${b?.label ?? e.to}${count}${via} — ${who}` : `${a?.label ?? e.from} ${verb} ${b?.label ?? e.to}${count}${via}`;
}

function NodeShape({ n, b, focused, tabbable, drawFrom, target, refFn, onFocus, onClick, onKey }: {
  n: MapNode; b: Box; focused: boolean; tabbable: boolean; drawFrom?: boolean; target?: boolean;
  refFn: (el: SVGGElement | null) => void; onFocus: () => void; onClick: () => void; onKey: (e: KeyboardEvent) => void;
}) {
  const lines = wrap(n.label, 34, 2);
  const flags = n.flags.filter((f) => f !== "gap").map((f) => FLAG_WORD[f]);
  const meta = [n.kind === "claim" && n.claim_kind ? claimLabel(n.claim_kind) : KIND_WORD[n.kind], ...flags].join(" · ");
  return (
    <g ref={refFn} role="button" tabIndex={tabbable ? 0 : -1} aria-label={drawFrom ? `Drawing a link from here. ${nodeName(n)}` : target ? `${nodeName(n)} Can be linked: press Enter.` : nodeName(n)} className="fo-map-node"
      data-kind={n.kind} data-basis={n.basis ?? undefined} data-focused={focused ? "true" : undefined}
      data-drawfrom={drawFrom ? "true" : undefined} data-target={target ? "true" : undefined}
      data-tentative={n.flags.includes("tentative") ? "true" : undefined}
      data-alert={n.flags.includes("unanswered_challenge") || n.flags.includes("contested") ? "true" : undefined}
      transform={`translate(${b.x} ${b.y})`} onFocus={onFocus} onClick={onClick} onKeyDown={onKey}>
      <rect width={NODE_W} height={NODE_H} rx={8} className="fo-map-box" strokeDasharray={n.basis === "suggested" || n.flags.includes("tentative") ? "5 4" : undefined} />
      {n.flags.includes("gap") ? <circle cx={NODE_W - 9} cy={9} r={4} className="fo-map-gapdot" /> : null}
      {lines.map((l, i) => <text key={i} x={10} y={20 + i * 16} className="fo-map-label">{l}</text>)}
      <text x={10} y={NODE_H - 9} className="fo-map-meta">{wrap(meta, 40, 1)[0] ?? ""}</text>
    </g>
  );
}

function Details({ n, g, byId, p, onFocus, edit, onDraw, onProblem }: {
  n: MapNode | null; g: MapGraph; byId: Map<string, MapNode>; p: MapsProps; onFocus: (id: string) => void;
  edit?: MapEditApi | null; onDraw?: ((n: MapNode) => void) | undefined; onProblem?: (t: string) => void;
}) {
  if (!n) return <section className="fo-map-details fo-muted" aria-label="Selected item">Move to an item (Tab, then the arrow keys) to see what it connects to. Click or press Enter to open it.</section>;
  const open = opener(n, p);
  const links = g.edges.filter((e) => e.from === n.id || e.to === n.id);
  return (
    <section className="fo-map-details" aria-label="Selected item">
      <div className="fo-label">{KIND_WORD[n.kind]}{n.claim_kind ? ` · ${claimLabel(n.claim_kind)}` : ""}</div>
      <p className="fo-map-words">{n.label}</p>
      {n.detail ? <p className="fo-muted">{n.detail}</p> : null}
      {n.basis && !(n.kind === "concept" || n.kind === "definition" || n.kind === "question")
        ? <p className="fo-muted">{n.kind === "claim" ? "Kind: " : "Basis: "}{BASIS_WORD[n.basis]}</p> : null}
      {n.flags.length ? <div className="fo-ev-meta">{n.flags.map((f) => <span key={f} className="fo-tag" data-tone={tone(f)}>{FLAG_WORD[f]}</span>)}</div> : null}
      {n.gaps.length ? <ul className="fo-gaps">{n.gaps.map((x) => <li key={x}>{x}</li>)}</ul> : null}
      {open ? <button className="fo-primary" onClick={open}>{openWord(n)}</button>
        : <p className="fo-muted">{n.kind === "evidence" ? "Your own observation: there is no file to open."
          : n.kind === "concept" || n.kind === "definition" || n.kind === "question" ? "Open Learning in Project insights to see it." : "No file to open for this source."}</p>}
      {onDraw ? <button className="fo-secondary" onClick={() => onDraw(n)}>Draw a link from here <span className="fo-muted">(L)</span></button> : null}
      <div className="fo-label">Connections</div>
      {links.length === 0 ? <p className="fo-muted">None yet.</p> : (
        <ul className="fo-map-links">
          {links.map((e) => {
            const other = byId.get(e.from === n.id ? e.to : e.from);
            const verb = e.concept_relation ? (e.from === n.id ? RELATION_WORD[e.concept_relation] : RELATION_BACK[e.concept_relation])
              : e.from === n.id ? REL_OUT[e.relation] : REL_IN[e.relation];
            return (
              <li key={e.id} data-basis={e.basis}>
                <span className="fo-map-verb" style={{ color: RELATION_COLOUR[e.relation] }}>{verb}</span>{" "}
                {other ? <button className="fo-link" onClick={() => onFocus(other.id)}>{other.label}</button> : <span>{e.from === n.id ? e.to : e.from}</span>}
                {e.relation === "cites" && e.count > 1 ? <span className="fo-muted"> · {e.count} citations</span> : null}
                {e.via === "claim" ? <span className="fo-muted"> · through a cited claim</span> : e.via === "evidence" ? <span className="fo-muted"> · through cited evidence</span> : null}
                <span className={e.basis === "suggested" ? "fo-tag" : "fo-muted"} data-tone={e.basis === "suggested" ? "warn" : undefined}> {e.basis === "suggested" ? "Suggested by the assistant, not accepted" : `· ${e.drawn_by ? AUTHOR_WORD[e.drawn_by] : BASIS_WORD[e.basis]}`}</span>
                {edit && e.link_kind ? <EdgeControls e={e} label={edgeWords(e, byId)} api={edit} onProblem={onProblem ?? (() => {})} /> : null}
                {e.unanswered ? <span className="fo-tag" data-tone="danger"> Not answered yet</span> : null}
                {e.reason ? <div className="fo-muted">{e.relation === "mentions" ? "Counted by Folio: " : e.relation === "connected" ? "The assistant's statement: " : e.drawn_by === "assistant" || e.drawn_by === "assistant_accepted" ? "The assistant's words: " : "Reason given: "}{e.reason}</div> : null}
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function tone(f: MapFlag): string | undefined {
  if (f === "contested" || f === "unanswered_challenge" || f === "quote_not_found") return "danger";
  if (f === "tentative" || f === "gap" || f === "kind_suggested" || f === "proposed" || f === "not_cited" || f === "unused"
    || f === "open_question" || f === "uncertainty" || f === "no_source") return "warn";
  if (f === "quote_found") return "ok";
  return undefined;
}

function Legend({ tab }: { tab: Exclude<MapTab, "timeline"> }) {
  const rels: MapRelation[] = tab === "sources" ? ["cites", "contains"] : tab === "argument" ? ["supports", "challenges", "qualifies", "rests_on"]
    : tab === "knowledge" ? ["defines", "related", "mentions", "about", "connected", "taken_from"]
    : ["supports", "challenges", "qualifies", "rests_on", "taken_from"];
  return (
    <ul className="fo-map-legend" aria-label="Key">
      {rels.map((r) => (
        <li key={r}><svg width="26" height="10" aria-hidden="true"><line x1="0" y1="5" x2="26" y2="5" stroke={RELATION_COLOUR[r]} strokeWidth="2.5" /></svg><span style={{ color: RELATION_COLOUR[r] }}>{r === "rests_on" ? "rests on" : r === "taken_from" ? "taken from" : REL_OUT[r]}</span></li>
      ))}
      {tab !== "sources" ? <li><svg width="26" height="10" aria-hidden="true"><line x1="0" y1="5" x2="26" y2="5" stroke="#5f5850" strokeWidth="2" strokeDasharray="5 4" /></svg><span>suggested, not accepted</span></li> : null}
      {tab === "sources" ? <li><span>thicker line: more citations</span></li>
        : tab === "knowledge" ? <li><span>“occurs in”: counted by Folio in the source's text; thicker line: more often</span></li>
        : <li><span className="fo-map-dot" aria-hidden="true" /> <span>has gaps</span></li>}
    </ul>
  );
}

// ---------------------------------------------------------------------------------------------
// Contribution timeline

const LANE_H = 38;
const LANE_X = 150;
const TL_W = 960;

function originOf(i: MapTimelineItem): WritingOrigin | "mixed" {
  if (i.origins.length === 0) return "not_reported";
  if (i.origins.length === 1) return i.origins[0]!;
  return "mixed";
}

function when(t: number): string {
  return formatDate(new Date(t), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

function itemName(i: MapTimelineItem, names?: Map<string, string>): string {
  const bits = [`${LANE_WORD[i.lane]}, ${when(i.at)}`];
  const by = i.person ? names?.get(i.person) : undefined;
  if (by) bits.push(`by ${by}`);
  if (i.lane === "writing") {
    bits.push(`${i.change ?? "changed"}: ${i.label}`);
    bits.push(i.origins.length ? i.origins.map((o) => ORIGIN_WORD[o]).join(" and ") : ORIGIN_WORD.not_reported);
  } else bits.push(i.label);
  if (i.end_at != null && i.end_at > i.at) bits.push(`until ${when(i.end_at)}`);
  if (i.basis === "suggested") bits.push("suggested, not accepted");
  return sentences(bits);
}

function TimelineView({ t: full, p }: { t: MapTimeline; p: MapsProps }) {
  // In a group project: one person's part, or everyone's (ADR-0059).
  const [who, setWho] = useState("");
  const people = full.people ?? [];
  const names = useMemo(() => new Map(people.map((x) => [x.key, x.name])), [people]);
  const t = useMemo(() => (who ? { ...full, items: full.items.filter((i) => i.person === who) } : full), [full, who]);
  const lanes = useMemo(() => LANES.map((l) => t.items.map((it, k) => ({ it, k })).filter((x) => x.it.lane === l)), [t]);
  const columns = useMemo(() => lanes.map((xs) => xs.map((x) => String(x.k))), [lanes]);
  const x = timeScale(t.start ?? 0, t.end ?? 0, LANE_X + 8, TL_W - 16);
  const [focus, setFocus] = useState<string | null>(null);
  const refs = useRef(new Map<string, SVGGElement>());
  const tabStop = focus ?? columns.find((c) => c.length)?.[0] ?? null;
  const height = LANES.length * LANE_H + 34;
  const open = (i: MapTimelineItem): (() => void) | null => {
    if (i.lane === "writing" && i.document_id) return () => p.onOpenSection(i.document_id!, i.record_id);
    if ((i.lane === "sources" || i.lane === "evidence") && i.asset_id) return () => p.onOpenPassage(i.asset_id!, null);
    if (i.lane === "ai" && p.onOpenAssistant) return p.onOpenAssistant;
    return null;
  };
  const onKey = (e: KeyboardEvent, id: string, i: MapTimelineItem) => {
    if (e.key === "Enter" || e.key === " ") { e.preventDefault(); open(i)?.(); return; }
    const next = step(columns, id, e.key, "columns");
    if (next) { e.preventDefault(); setFocus(next); refs.current.get(next)?.focus(); }
  };
  const focused = focus != null ? t.items[Number(focus)] ?? null : null;
  const ticks = t.start != null && t.end != null && t.end > t.start ? [0, 0.25, 0.5, 0.75, 1].map((f) => t.start! + f * (t.end! - t.start!)) : t.start != null ? [t.start] : [];

  return (
    <div className="fo-map-wrap">
      {t.notes.length ? <ul className="fo-map-notes">{t.notes.map((n) => <li key={n}>{n}</li>)}</ul> : null}
      {people.length ? (
        <div className="fo-field fo-tl-person">
          <label htmlFor="fo-tl-person" className="fo-label">Person</label>
          <select id="fo-tl-person" value={who} onChange={(e) => { setWho(e.target.value); setFocus(null); }}>
            <option value="">Everyone ({full.items.length} items)</option>
            {people.map((x) => <option key={x.key} value={x.key}>{x.name} ({full.items.filter((i) => i.person === x.key).length} items)</option>)}
          </select>
          <span className="fo-muted">Who each item belongs to is what the record says: whose Folio recorded it.</span>
        </div>
      ) : null}
      <p className="fo-muted">{who ? "Recorded activity of the whole group" : "Recorded activity"}: {duration(t.active_ms)}. Where writing came from is what the editor reported; a change it did not report is shown as “origin not reported”, never guessed.</p>
      <ul className="fo-map-legend" aria-label="Writing by origin">
        {t.writing.length === 0 ? <li className="fo-muted">No writing recorded yet.</li> : t.writing.map((c) => (
          <li key={c.origin}>
            <svg width="12" height="12" aria-hidden="true"><rect x="1" y="1" width="10" height="10" rx="2" fill={c.origin === "not_reported" ? "#ffffff" : ORIGIN_COLOUR[c.origin]} stroke={ORIGIN_COLOUR[c.origin]} strokeWidth="2" /></svg>
            <span style={{ color: ORIGIN_COLOUR[c.origin] }}>{ORIGIN_WORD[c.origin]}</span><span className="fo-muted"> {c.changes} {c.changes === 1 ? "change" : "changes"}</span>
          </li>
        ))}
      </ul>
      <div className="fo-map-scroll">
        <svg className="fo-map-svg" role="group" width={TL_W} height={height} viewBox={`0 0 ${TL_W} ${height}`}
          aria-label={`Contribution timeline: ${t.items.length} recorded items in ${LANES.length} lanes. Left and right move along a lane, up and down change lanes, Enter opens.`}>
          {LANES.map((l, li) => (
            <g key={l} aria-hidden="true">
              <line x1={LANE_X} x2={TL_W - 8} y1={li * LANE_H + LANE_H / 2} y2={li * LANE_H + LANE_H / 2} className="fo-tl-lane" />
              <text x={8} y={li * LANE_H + LANE_H / 2 + 4} className="fo-map-label">{LANE_WORD[l]}</text>
            </g>
          ))}
          <g aria-hidden="true">
            {ticks.map((tk, k) => (
              <text key={k} x={x(tk)} y={LANES.length * LANE_H + 20} className="fo-map-meta" textAnchor={k === 0 ? "start" : k === ticks.length - 1 ? "end" : "middle"}>
                {formatDate(new Date(tk), { month: "short", day: "numeric" })}
              </text>
            ))}
          </g>
          {lanes.map((xs, li) => xs.map(({ it, k }) => {
            const id = String(k);
            const cy = li * LANE_H + LANE_H / 2;
            const x0 = x(it.at);
            const span = it.end_at != null && it.end_at > it.at ? Math.max(3, x(it.end_at) - x0) : 0;
            const colour = it.lane === "writing" ? (originOf(it) === "mixed" ? "#2a2724" : ORIGIN_COLOUR[originOf(it) as WritingOrigin]) : LANE_COLOUR[it.lane as Exclude<MapLane, "writing">];
            const hollow = (it.lane === "writing" && originOf(it) === "not_reported") || it.basis === "suggested";
            return (
              <g key={id} ref={(el) => { if (el) refs.current.set(id, el); else refs.current.delete(id); }}
                role="button" tabIndex={tabStop === id ? 0 : -1} aria-label={itemName(it, names)} className="fo-tl-item"
                data-focused={focus === id ? "true" : undefined} data-lane={it.lane}
                onFocus={() => setFocus(id)} onClick={() => { setFocus(id); open(it)?.(); }} onKeyDown={(e) => onKey(e, id, it)}>
                {span ? <rect x={x0} y={cy - 7} width={span} height={14} rx={3} fill={colour} fillOpacity={0.85} />
                  : <rect x={x0 - 4} y={cy - 8} width={8} height={16} rx={2} fill={hollow ? "#ffffff" : colour} stroke={colour} strokeWidth={2}
                    strokeDasharray={it.basis === "suggested" ? "3 2" : undefined} />}
              </g>
            );
          }))}
        </svg>
      </div>
      <p className="fo-map-focus" aria-live="polite">{focused ? itemName(focused, names) : "Move to an item (Tab, then the arrow keys) to read it here; Enter opens it."}</p>
    </div>
  );
}

/** After a view switch: bring a paper segment (or any element by id) into view and focus. */
export function scrollToSegment(segmentId: string | null, elementId?: string): void {
  setTimeout(() => {
    const el = elementId ? document.getElementById(elementId)
      : segmentId ? document.querySelector<HTMLElement>(`[data-segment-id="${CSS.escape(segmentId)}"]`) : null;
    el?.scrollIntoView?.({ block: "center" });
    if (elementId) el?.focus?.();
  }, 0);
}

/** After a source opened: bring the passage holding character `at` into view. */
export function scrollToPassage(at: number | null): void {
  if (at == null) return;
  setTimeout(() => {
    const paras = [...document.querySelectorAll<HTMLElement>(".fo-page [data-start]")];
    const hit = paras.filter((p) => Number(p.dataset.start) <= at).pop();
    hit?.scrollIntoView?.({ block: "center" });
  }, 0);
}

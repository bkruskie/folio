// Drawing and changing links on the maps (ADR-0062), by mouse, by keyboard, and with a plain
// list and form for screen-reader users. Each change is sent to the core as a command and lands
// in the record; who drew each link is shown as the record has it, and the assistant's
// suggestions are accepted or rejected here like anywhere else.
import { useId, useMemo, useState } from "react";
import { Link2, Unlink } from "lucide-react";
import { Button, Dialog, TextField } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import type { MapEdge } from "../../contracts/MapEdge";
import type { MapGraph } from "../../contracts/MapGraph";
import type { MapNode } from "../../contracts/MapNode";
import { failureText } from "../../data/transport.ts";
import { ReasonDialog } from "../ReasonDialog.tsx";
import { AUTHOR_WORD } from "../learning/relations.ts";
import { edgeActions, linkChoices, type EditTab, type MapEditApi } from "./linkEdit.ts";

/** Send a change; say what happened (screen readers hear it too). */
async function send(f: () => Promise<unknown>, done: string, onProblem: (t: string) => void): Promise<boolean> {
  try { await f(); announce(done); return true; } catch (e) { onProblem(failureText(e)); announce(failureText(e), "assertive"); return false; }
}

/** Choose how two things are linked, then save. */
export function LinkChooser({ tab, from, to, api, onClose }: {
  tab: EditTab; from: MapNode; to: MapNode; api: MapEditApi; onClose: () => void;
}) {
  const choices = useMemo(() => linkChoices(tab, from, to), [tab, from, to]);
  const [key, setKey] = useState(choices[0]?.key ?? "");
  const [reason, setReason] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const group = useId();
  const save = async () => {
    const c = choices.find((x) => x.key === key);
    if (!c) return;
    if (await send(() => c.make(api, reason.trim() || undefined), `Linked: ${c.label}. Drawn by you; kept in the record.`, setProblem)) onClose();
  };
  return (
    <Dialog title="Draw a link" isOpen onClose={onClose}
      actions={<><Button onPress={onClose}>Cancel</Button>{choices.length ? <Button variant="primary" onPress={() => void save()}>Save link</Button> : null}</>}>
      {choices.length === 0 ? <p>These two cannot be linked on this map. {whyNot(tab)}</p> : (
        <fieldset className="fo-map-choose">
          <legend>How are they linked?</legend>
          {choices.map((c) => (
            <label key={c.key}><input type="radio" name={group} checked={key === c.key} onChange={() => setKey(c.key)} /> {c.label}</label>
          ))}
        </fieldset>
      )}
      {choices.length ? <TextField label="Why (optional)" value={reason} onChange={setReason} maxLength={500}
        description="Kept with the link in the record." onSubmit={() => void save()} /> : null}
      {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
    </Dialog>
  );
}

function whyNot(tab: EditTab): string {
  return tab === "knowledge"
    ? "Links start from a concept (to another concept, a claim, a source or a passage that defines it) or from a question (about a concept, claim or source)."
    : tab === "argument" ? "On the argument map, a claim supports, challenges, qualifies or grounds another claim."
    : "On the evidence map, accepted evidence or a claim bears on a claim.";
}

/** The things the student can do to one link: change its relation, remove it, or decide on a suggestion. */
export function EdgeControls({ e, label, api, onProblem }: { e: MapEdge; label: string; api: MapEditApi; onProblem: (t: string) => void }) {
  const a = edgeActions(e);
  const [asking, setAsking] = useState<null | { kind: "remove" } | { kind: "relabel"; key: string } | { kind: "reject" }>(null);
  const [to, setTo] = useState("");
  const selectId = useId();
  if (!a) return null;
  const relabel = a.relabel.find((r) => r.key === to);
  const go = (f: () => Promise<unknown>, done: string) => void send(f, done, onProblem);
  return (
    <span className="fo-map-edge-tools">
      {a.decide ? <>
        <button className="fo-link" onClick={() => go(() => a.decide!(api, true), `Accepted: ${label}. It now counts; the record keeps that the assistant suggested it.`)}>Accept</button>
        <button className="fo-link" onClick={() => (a.rejectNeedsReason ? setAsking({ kind: "reject" }) : go(() => a.decide!(api, false), `Rejected: ${label}. Kept in the record, no longer drawn.`))}>Reject</button>
      </> : null}
      {a.relabel.length ? <>
        <label className="fo-sr-only" htmlFor={selectId}>Change how it links: {label}</label>
        <select id={selectId} value={to} onChange={(ev) => setTo(ev.target.value)}>
          <option value="">Change to…</option>
          {a.relabel.map((r) => <option key={r.key} value={r.key}>{r.word}</option>)}
        </select>
        <button className="fo-link" disabled={!relabel} onClick={() => relabel && (relabel.reasonRequired ? setAsking({ kind: "relabel", key: relabel.key })
          : go(() => relabel.run(api, ""), `Changed to “${relabel.word}”. The earlier link is kept in the record.`))}>Change</button>
      </> : null}
      {a.remove ? <button className="fo-iconbtn" aria-label={`Remove the link: ${label}`} onClick={() => setAsking({ kind: "remove" })}><Unlink size={13} aria-hidden="true" /></button> : null}
      <ReasonDialog isOpen={asking != null} required
        title={asking?.kind === "remove" ? "Remove this link?" : asking?.kind === "reject" ? "Reject the suggestion?" : "Change how it links?"}
        label={asking?.kind === "reject" ? "Why reject it?" : asking?.kind === "remove" ? "Why remove it?" : "Why change it?"}
        description="The link stays in the record with your reason."
        confirm={asking?.kind === "remove" ? "Remove link" : asking?.kind === "reject" ? "Reject" : "Change link"}
        onCancel={() => setAsking(null)}
        onConfirm={(reason) => {
          const ask = asking;
          setAsking(null);
          if (ask?.kind === "remove") go(() => a.remove!(api, reason), `Removed: ${label}. Kept in the record with your reason.`);
          else if (ask?.kind === "reject") go(() => a.decide!(api, false, reason), `Rejected: ${label}. Kept in the record.`);
          else if (ask?.kind === "relabel") {
            const r = a.relabel.find((x) => x.key === ask.key);
            if (r) go(() => r.run(api, reason), `Changed to “${r.word}”. The earlier link is kept in the record.`);
          }
        }} />
    </span>
  );
}

/** Every link on the map that the student can change, in a list, and a form to add one: the
 *  same as drawing on the map, without needing to see it. */
export function MapLinksPanel({ tab, g, api, words }: {
  tab: EditTab; g: MapGraph; api: MapEditApi; words: (e: MapEdge) => string;
}) {
  const [problem, setProblem] = useState<string | null>(null);
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [key, setKey] = useState("");
  const [reason, setReason] = useState("");
  const byId = useMemo(() => new Map(g.nodes.map((n) => [n.id, n])), [g]);
  const editable = g.edges.filter((e) => e.link_kind);
  const starts = useMemo(() => g.nodes.filter((a) => g.nodes.some((b) => linkChoices(tab, a, b).length)), [g, tab]);
  const a = byId.get(from), b = byId.get(to);
  const targets = a ? g.nodes.filter((n) => linkChoices(tab, a, n).length) : [];
  const choices = a && b ? linkChoices(tab, a, b) : [];
  const choice = choices.find((c) => c.key === key) ?? choices[0];
  const ids = { from: useId(), to: useId(), how: useId() };
  const add = async () => {
    if (!choice) return;
    if (await send(() => choice.make(api, reason.trim() || undefined), `Linked: ${choice.label}. Drawn by you; kept in the record.`, setProblem)) {
      setTo(""); setKey(""); setReason("");
    }
  };
  const label = (n: MapNode) => (n.label.length > 70 ? `${n.label.slice(0, 70)}…` : n.label);
  return (
    <section className="fo-map-linkpanel" aria-labelledby={`fo-map-links-${tab}`}>
      <h3 id={`fo-map-links-${tab}`}>Links you can change</h3>
      <p className="fo-muted">On the map: choose an item and press <kbd>L</kbd> (or “Draw a link from here”), then choose what it links to with the arrow keys and Enter, or click it. <kbd>Esc</kbd> stops. Or use this list.</p>
      {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
      {editable.length === 0 ? <p className="fo-muted">No links to change yet.</p> : (
        <ul className="fo-map-linklist">
          {editable.map((e) => {
            const w = words(e);
            return (
              <li key={e.id} data-basis={e.basis}>
                <span>{w}</span>
                {e.drawn_by ? <span className={e.basis === "suggested" ? "fo-tag" : "fo-muted"} data-tone={e.basis === "suggested" ? "warn" : undefined}> {AUTHOR_WORD[e.drawn_by]}</span> : null}
                <EdgeControls e={e} label={w} api={api} onProblem={setProblem} />
              </li>
            );
          })}
        </ul>
      )}
      <form className="fo-map-addlink" aria-label="Add a link" onSubmit={(e) => { e.preventDefault(); void add(); }}>
        <label htmlFor={ids.from}>From</label>
        <select id={ids.from} value={from} onChange={(e) => { setFrom(e.target.value); setTo(""); setKey(""); }}>
          <option value="">Choose…</option>
          {starts.map((n) => <option key={n.id} value={n.id}>{label(n)}</option>)}
        </select>
        <label htmlFor={ids.to}>To</label>
        <select id={ids.to} value={to} disabled={!a} onChange={(e) => { setTo(e.target.value); setKey(""); }}>
          <option value="">Choose…</option>
          {targets.map((n) => <option key={n.id} value={n.id}>{label(n)}</option>)}
        </select>
        <label htmlFor={ids.how}>How</label>
        <select id={ids.how} value={choice?.key ?? ""} disabled={!choices.length} onChange={(e) => setKey(e.target.value)}>
          {choices.map((c) => <option key={c.key} value={c.key}>{c.label}</option>)}
        </select>
        <TextField label="Why (optional)" value={reason} onChange={setReason} maxLength={500} />
        <button type="submit" className="fo-secondary" disabled={!choice}><Link2 size={13} aria-hidden="true" />Add link</button>
      </form>
    </section>
  );
}

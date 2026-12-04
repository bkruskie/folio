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
import { t, useT } from "../../i18n/index.ts";

/** Send a change; say what happened (screen readers hear it too). */
async function send(f: () => Promise<unknown>, done: string, onProblem: (tx: string) => void): Promise<boolean> {
  try { await f(); announce(done); return true; } catch (e) { onProblem(failureText(e)); announce(failureText(e), "assertive"); return false; }
}

/** Choose how two things are linked, then save. */
export function LinkChooser({ tab, from, to, api, onClose }: {
  tab: EditTab; from: MapNode; to: MapNode; api: MapEditApi; onClose: () => void;
}) {
  const t = useT();
  const choices = useMemo(() => linkChoices(tab, from, to), [tab, from, to]);
  const [key, setKey] = useState(choices[0]?.key ?? "");
  const [reason, setReason] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const group = useId();
  const save = async () => {
    const c = choices.find((x) => x.key === key);
    if (!c) return;
    if (await send(() => c.make(api, reason.trim() || undefined), t("maplinks.linked", { label: c.label }), setProblem)) onClose();
  };
  return (
    <Dialog title={t("maplinks.drawALink")} isOpen onClose={onClose}
      actions={<><Button onPress={onClose}>{t("maplinks.cancel")}</Button>{choices.length ? <Button variant="primary" onPress={() => void save()}>{t("maplinks.saveLink")}</Button> : null}</>}>
      {choices.length === 0 ? <p>{t("maplinks.theseTwoCannotBeLinked")}{" "}{whyNot(tab)}</p> : (
        <fieldset className="fo-map-choose">
          <legend>{t("maplinks.howAreTheyLinked")}</legend>
          {choices.map((c) => (
            <label key={c.key}><input type="radio" name={group} checked={key === c.key} onChange={() => setKey(c.key)} /> {c.label}</label>
          ))}
        </fieldset>
      )}
      {choices.length ? <TextField label={t("maplinks.whyOptional")} value={reason} onChange={setReason} maxLength={500}
        description={t("maplinks.keptWithTheLinkIn")} onSubmit={() => void save()} /> : null}
      {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
    </Dialog>
  );
}

function whyNot(tab: EditTab): string {
  return tab === "knowledge"
    ? t("maplinks.linksStartFromAConcept")
    : tab === "argument" ? t("maplinks.onTheArgumentMapA")
    : t("maplinks.onTheEvidenceMapAccepted");
}

/** The things the student can do to one link: change its relation, remove it, or decide on a suggestion. */
export function EdgeControls({ e, label, api, onProblem }: { e: MapEdge; label: string; api: MapEditApi; onProblem: (tx: string) => void }) {
  const t = useT();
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
        <button className="fo-quiet" onClick={() => go(() => a.decide!(api, true), t("maplinks.acceptedLabel", { label }))}>{t("maplinks.accept")}</button>
        <button className="fo-quiet" onClick={() => (a.rejectNeedsReason ? setAsking({ kind: "reject" }) : go(() => a.decide!(api, false), t("maplinks.rejectedNoLongerDrawn", { label })))}>{t("maplinks.reject")}</button>
      </> : null}
      {a.relabel.length ? <>
        <label className="fo-sr-only" htmlFor={selectId}>{t("maplinks.changeHowItLinks", { label })}</label>
        <select id={selectId} value={to} onChange={(ev) => setTo(ev.target.value)}>
          <option value="">{t("maplinks.changeTo")}</option>
          {a.relabel.map((r) => <option key={r.key} value={r.key}>{r.word}</option>)}
        </select>
        <button className="fo-quiet" disabled={!relabel} onClick={() => relabel && (relabel.reasonRequired ? setAsking({ kind: "relabel", key: relabel.key })
          : go(() => relabel.run(api, ""), t("maplinks.changedTo", { word: relabel.word })))}>{t("maplinks.change")}</button>
      </> : null}
      {a.remove ? <button className="fo-iconbtn" aria-label={t("maplinks.removeTheLink", { label })} onClick={() => setAsking({ kind: "remove" })}><Unlink size={13} aria-hidden="true" /></button> : null}
      <ReasonDialog isOpen={asking != null} required
        title={asking?.kind === "remove" ? t("maplinks.removeThisLink") : asking?.kind === "reject" ? t("maplinks.rejectTheSuggestion") : t("maplinks.changeHowItLinks2")}
        label={asking?.kind === "reject" ? t("maplinks.whyRejectIt") : asking?.kind === "remove" ? t("maplinks.whyRemoveIt") : t("maplinks.whyChangeIt")}
        description={t("maplinks.theLinkStaysInThe")}
        confirm={asking?.kind === "remove" ? t("maplinks.removeLink") : asking?.kind === "reject" ? t("maplinks.reject") : t("maplinks.changeLink")}
        onCancel={() => setAsking(null)}
        onConfirm={(reason) => {
          const ask = asking;
          setAsking(null);
          if (ask?.kind === "remove") go(() => a.remove!(api, reason), t("maplinks.removedLabel", { label }));
          else if (ask?.kind === "reject") go(() => a.decide!(api, false, reason), t("maplinks.rejectedLabel", { label }));
          else if (ask?.kind === "relabel") {
            const r = a.relabel.find((x) => x.key === ask.key);
            if (r) go(() => r.run(api, reason), t("maplinks.changedTo", { word: r.word }));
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
  const t = useT();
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
    if (await send(() => choice.make(api, reason.trim() || undefined), t("maplinks.linked", { label: choice.label }), setProblem)) {
      setTo(""); setKey(""); setReason("");
    }
  };
  const label = (n: MapNode) => (n.label.length > 70 ? `${n.label.slice(0, 70)}…` : n.label);
  return (
    <section className="fo-map-linkpanel" aria-labelledby={`fo-map-links-${tab}`}>
      <h3 id={`fo-map-links-${tab}`}>{t("maplinks.linksYouCanChange")}</h3>
      <p className="fo-muted">{t("maplinks.onTheMapChooseAn")}{" "}<kbd>L</kbd>{" "}{t("maplinks.orDrawALinkFrom")}{" "}<kbd>{t("maplinks.esc")}</kbd>{" "}{t("maplinks.stopsOrUseThisList")}</p>
      {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
      {editable.length === 0 ? <p className="fo-muted">{t("maplinks.noLinksToChangeYet")}</p> : (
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
      <form className="fo-map-addlink" aria-label={t("maplinks.addALink")} onSubmit={(e) => { e.preventDefault(); void add(); }}>
        <label htmlFor={ids.from}>{t("maplinks.from")}</label>
        <select id={ids.from} value={from} onChange={(e) => { setFrom(e.target.value); setTo(""); setKey(""); }}>
          <option value="">{t("maplinks.choose")}</option>
          {starts.map((n) => <option key={n.id} value={n.id}>{label(n)}</option>)}
        </select>
        <label htmlFor={ids.to}>{t("maplinks.to")}</label>
        <select id={ids.to} value={to} disabled={!a} onChange={(e) => { setTo(e.target.value); setKey(""); }}>
          <option value="">{t("maplinks.choose")}</option>
          {targets.map((n) => <option key={n.id} value={n.id}>{label(n)}</option>)}
        </select>
        <label htmlFor={ids.how}>{t("maplinks.how")}</label>
        <select id={ids.how} value={choice?.key ?? ""} disabled={!choices.length} onChange={(e) => setKey(e.target.value)}>
          {choices.map((c) => <option key={c.key} value={c.key}>{c.label}</option>)}
        </select>
        <TextField label={t("maplinks.whyOptional")} value={reason} onChange={setReason} maxLength={500} />
        <button type="submit" className="fo-secondary" disabled={!choice}><Link2 size={13} aria-hidden="true" />{t("maplinks.addLink")}</button>
      </form>
    </section>
  );
}

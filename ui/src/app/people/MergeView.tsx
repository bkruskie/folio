// Combining two copies that both changed (ADR-0060): every passage changed on both sides is shown
// side by side — the words when the copies parted, yours, theirs, and who changed each — and the
// student chooses one, or writes their own; items changed on both sides are chosen the same way.
// What changed on one side only is listed and taken as it is. Nothing is combined until every
// decision is made; both records are kept whole. Native radios in fieldsets, labelled for screen
// readers; tokens and the shared system classes only.
import { useMemo, useState } from "react";
import { GitMerge } from "lucide-react";
import type { MergeChoice } from "../../contracts/MergeChoice";
import type { MergeDecision } from "../../contracts/MergeDecision";
import type { MergeOutcome } from "../../contracts/MergeOutcome";
import type { MergePassage } from "../../contracts/MergePassage";
import type { MergePlan } from "../../contracts/MergePlan";
import { Button, Dialog } from "../../components/index.tsx";
import "./merge.css";

export function outcomeWords(o: MergeOutcome, from: string): string {
  switch (o) {
    case "ours": return "Changed in your copy only: kept";
    case "theirs": return `Changed in ${from}'s copy only: taken from it`;
    case "added_ours": return "Written in your copy only: kept";
    case "added_theirs": return `Written in ${from}'s copy only: taken in`;
    case "deleted_ours": return "Deleted in your copy, unchanged in theirs: stays deleted";
    case "deleted_theirs": return `Deleted in ${from}'s copy, unchanged in yours: deleted`;
    case "conflict": return "Changed in both copies: your choice";
  }
}

type Choice = { choice: MergeChoice; text: string };

function Words({ label, text, by }: { label: string; text: string | null | undefined; by?: string[] }) {
  return (
    <div className="fo-merge-side">
      <div className="fo-label">{label}{by && by.length ? <span className="fo-muted"> — {by.join(", ")}</span> : null}</div>
      {text == null ? <p className="fo-muted fo-merge-words">(not there: deleted or not yet written)</p> : <p className="fo-merge-words">{text || "(empty)"}</p>}
    </div>
  );
}

function Conflict({ p, n, from, value, onChange }: {
  p: MergePassage; n: number; from: string; value: Choice | undefined; onChange: (c: Choice) => void;
}) {
  const name = `fo-merge-${p.key}`;
  const textId = `${name}-text`;
  const pick = (choice: MergeChoice) => onChange({ choice, text: value?.text ?? (choice === "edited" ? (p.ours ?? p.theirs ?? "") : "") });
  return (
    <fieldset className="fo-merge-conflict">
      <legend>Passage {n}: changed in both copies</legend>
      <div className="fo-merge-sides">
        <Words label="When the copies parted" text={p.base} />
        <Words label="Your copy" text={p.ours} by={p.ours_by} />
        <Words label={`${from}'s copy`} text={p.theirs} by={p.theirs_by} />
      </div>
      <div className="fo-merge-choices">
        <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "ours"} onChange={() => pick("ours")} />
          <span>{p.ours == null ? "Keep it deleted (as in your copy)" : "Keep your version"}</span></label>
        <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "theirs"} onChange={() => pick("theirs")} />
          <span>{p.theirs == null ? `Delete it (as in ${from}'s copy)` : `Take ${from}'s version`}</span></label>
        {p.editable ? (
          <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "edited"} onChange={() => pick("edited")} />
            <span>Write your own words</span></label>
        ) : <p className="fo-muted">This passage holds citations, notes or a figure: choose one of the two versions.</p>}
      </div>
      {value?.choice === "edited" ? (
        <>
          <label htmlFor={textId} className="fo-muted">Your words for passage {n} (recorded as yours)</label>
          <textarea id={textId} rows={4} maxLength={20000} value={value.text} onChange={(e) => onChange({ choice: "edited", text: e.target.value })} />
        </>
      ) : null}
    </fieldset>
  );
}

export function MergeView({ plan, isOpen, busy, onCombine, onCancel }: {
  plan: MergePlan; isOpen: boolean; busy: boolean;
  onCombine: (decisions: MergeDecision[]) => void; onCancel: () => void;
}) {
  const [chosen, setChosen] = useState<Record<string, Choice>>({});
  const from = plan.from_name;
  const needed = useMemo(() => [
    ...plan.documents.flatMap((d) => d.passages.filter((p) => p.outcome === "conflict").map((p) => p.key)),
    ...plan.item_conflicts.map((c) => c.key),
  ], [plan]);
  const done = needed.filter((k) => { const c = chosen[k]; return !!c && (c.choice !== "edited" || c.text.trim().length > 0); }).length;
  const left = needed.length - done;
  const set = (k: string, c: Choice) => setChosen((x) => ({ ...x, [k]: c }));
  const combine = () => onCombine(needed.flatMap((key) => {
    const c = chosen[key];
    return c ? [{ key, choice: c.choice, text: c.choice === "edited" ? c.text : null }] : [];
  }));
  let n = 0;
  return (
    <Dialog title={`Combine ${from}'s copy with yours`} isOpen={isOpen} onClose={onCancel}
      actions={<>
        <Button onPress={onCancel}>Not now</Button>
        <Button variant="primary" onPress={combine} isPending={busy}
          disabledReason={left > 0 ? `Choose for ${left} more passage${left === 1 ? "" : "s"} or item${left === 1 ? "" : "s"} first.` : undefined}>
          <GitMerge size={14} aria-hidden="true" /> Combine the copies
        </Button>
      </>}>
      <div className="fo-people fo-merge" tabIndex={0} role="group" aria-label="What combining the two copies does">
        <p>{plan.explanation}</p>
        <p className="fo-muted">You share the first {plan.base_events} recorded actions; since then your copy has {plan.ours_new} and {from}'s {plan.theirs_new}.</p>
        <p role="status" aria-live="polite" className={left ? "fo-warn" : "fo-people-ok"}>
          {needed.length === 0 ? "Nothing was changed in both copies: nothing to choose." : `${done} of ${needed.length} decision${needed.length === 1 ? "" : "s"} made.`}
        </p>

        {plan.documents.map((d) => {
          const conflicts = d.passages.filter((p) => p.outcome === "conflict");
          const oneSided = d.passages.filter((p) => p.outcome !== "conflict");
          const head = `fo-merge-doc-${d.document_id}`;
          return (
            <section key={d.document_id} aria-labelledby={head}>
              <h3 id={head} className="fo-label">{d.title || "Paper"}{d.new_from_theirs ? ` — a new paper from ${from}'s copy, taken in whole` : ""}</h3>
              {conflicts.map((p) => { n += 1; return <Conflict key={p.key} p={p} n={n} from={from} value={chosen[p.key]} onChange={(c) => set(p.key, c)} />; })}
              {oneSided.length ? (
                <details className="fo-merge-auto">
                  <summary>{oneSided.length} passage{oneSided.length === 1 ? "" : "s"} changed in one copy only (taken as they are)</summary>
                  <ul className="fo-people-passages">
                    {oneSided.map((p) => (
                      <li key={p.key}>
                        <div className="fo-muted">{outcomeWords(p.outcome, from)}{(p.outcome === "theirs" || p.outcome === "added_theirs") && p.theirs_by.length ? ` — ${p.theirs_by.join(", ")}` : ""}</div>
                        <div>{(p.outcome.endsWith("ours") && p.outcome !== "deleted_ours" ? p.ours : p.theirs) ?? p.base ?? ""}</div>
                      </li>
                    ))}
                  </ul>
                </details>
              ) : null}
            </section>
          );
        })}

        {plan.items.length ? (
          <section aria-labelledby="fo-merge-items">
            <h3 id="fo-merge-items" className="fo-label">Sources, evidence, claims, comments and more</h3>
            <table className="fo-people-table">
              <caption className="fo-muted">Joined by identity: what is only in {from}'s copy is added; what only they changed is taken.</caption>
              <thead><tr><th scope="col">Kind</th><th scope="col">Added</th><th scope="col">Taken from {from}'s copy</th></tr></thead>
              <tbody>{plan.items.map((c) => <tr key={c.kind}><th scope="row">{c.kind}</th><td>{c.added}</td><td>{c.taken}</td></tr>)}</tbody>
            </table>
          </section>
        ) : null}

        {plan.item_conflicts.map((c) => {
          const name = `fo-merge-${c.key}`;
          const v = chosen[c.key];
          return (
            <fieldset key={c.key} className="fo-merge-conflict">
              <legend>{c.kind}: {c.label} — changed in both copies</legend>
              <label className="fo-check"><input type="radio" name={name} checked={v?.choice === "ours"} onChange={() => set(c.key, { choice: "ours", text: "" })} />
                <span>Keep yours: {c.ours}</span></label>
              <label className="fo-check"><input type="radio" name={name} checked={v?.choice === "theirs"} onChange={() => set(c.key, { choice: "theirs", text: "" })} />
                <span>Take {from}'s: {c.theirs}</span></label>
            </fieldset>
          );
        })}
      </div>
    </Dialog>
  );
}

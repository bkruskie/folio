// Combining two copies that both changed (ADR-0060): every passage changed on both sides is shown
// side by side — the words when the copies parted, yours, theirs, and who changed each — and the
// student chooses one, or writes their own; items changed on both sides are chosen the same way.
// What changed on one side only is listed and taken as it is. Nothing is combined until every
// decision is made; both records are kept whole. Native radios in fieldsets, labelled for screen
// readers; tokens and the shared system classes only.
import { useMemo, useState } from "react";
import { GitMerge, KeyRound, MessageSquareQuote, Pin } from "lucide-react";
import { InfoTip } from "../chrome/InfoTip.tsx";
import type { MergeChoice } from "../../contracts/MergeChoice";
import type { MergeDecision } from "../../contracts/MergeDecision";
import type { MergeOutcome } from "../../contracts/MergeOutcome";
import type { MergePassage } from "../../contracts/MergePassage";
import type { MergePlan } from "../../contracts/MergePlan";
import { Button, Dialog } from "../../components/index.tsx";
import { formatDate, t, useT } from "../../i18n/index.ts";
import type { MessageId } from "../../i18n/en.ts";
import "./merge.css";

export function outcomeWords(o: MergeOutcome, from: string): string {
  switch (o) {
    case "ours": return t("people.changedInYourCopyOnly");
    case "theirs": return t("people.mergeTheirs", { from });
    case "added_ours": return t("people.writtenInYourCopyOnly");
    case "added_theirs": return t("people.mergeAddedTheirs", { from });
    case "deleted_ours": return t("people.deletedInYourCopyUnchanged");
    case "deleted_theirs": return t("people.mergeDeletedTheirs", { from });
    case "conflict": return t("people.changedInBothCopiesYour");
  }
}

type Choice = { choice: MergeChoice; text: string };

// Kinds of records a combination joins (ADR-0079), by their stable key; the English words the
// record keeps are shown if a key is new to this window.
const KINDS: Record<string, MessageId> = {
  member_keys: "combine.kind.member_keys", members: "combine.kind.members",
  key_replacements: "combine.kind.key_replacements", key_breaks: "combine.kind.key_breaks",
  member_departures: "combine.kind.member_departures", handoffs: "combine.kind.handoffs",
  handoff_receipts: "combine.kind.handoff_receipts", merges: "combine.kind.merges",
  merged_events: "combine.kind.merged_events", files: "combine.kind.files", sources: "combine.kind.sources",
  source_marks: "combine.kind.source_marks", evidence: "combine.kind.evidence", figures: "combine.kind.figures",
  claims: "combine.kind.claims", claim_links: "combine.kind.claim_links", highlights: "combine.kind.highlights",
  source_notes: "combine.kind.source_notes", ai_sessions: "combine.kind.ai_sessions",
  ai_suggestions: "combine.kind.ai_suggestions", concepts: "combine.kind.concepts",
  questions: "combine.kind.questions", learning_links: "combine.kind.learning_links",
  connection_suggestions: "combine.kind.connection_suggestions",
  position_suggestions: "combine.kind.position_suggestions", learning_entries: "combine.kind.learning_entries",
  milestones: "combine.kind.milestones", work_sessions: "combine.kind.work_sessions",
  work_activity: "combine.kind.work_activity", recording_pauses: "combine.kind.recording_pauses",
  research_activity: "combine.kind.research_activity", code_runs: "combine.kind.code_runs",
  feedback_imports: "combine.kind.feedback_imports", paper_comments: "combine.kind.paper_comments",
  paper_comment_replies: "combine.kind.paper_comment_replies", paper_comment_edits: "combine.kind.paper_comment_edits",
  paper_comment_reply_edits: "combine.kind.paper_comment_reply_edits", paper_title: "combine.kind.paper_title",
  paper_settings: "combine.kind.paper_settings",
};

export function kindName(key: string | undefined, kind: string): string {
  const id = key ? KINDS[key] : undefined;
  return id ? t(id) : kind;
}

function Words({ label, text, by }: { label: string; text: string | null | undefined; by?: string[] }) {
  const t = useT();
  return (
    <div className="fo-merge-side">
      <div className="fo-label">{label}{by && by.length ? <span className="fo-muted"> — {by.join(", ")}</span> : null}</div>
      {text == null ? <p className="fo-muted fo-merge-words">{t("people.notThereDeletedOrNot")}</p> : <p className="fo-merge-words">{text || t("people.empty")}</p>}
    </div>
  );
}

function Conflict({ p, n, from, value, onChange }: {
  p: MergePassage; n: number; from: string; value: Choice | undefined; onChange: (c: Choice) => void;
}) {
  const t = useT();
  const name = `fo-merge-${p.key}`;
  const textId = `${name}-text`;
  const pick = (choice: MergeChoice) => onChange({ choice, text: value?.text ?? (choice === "edited" ? (p.ours ?? p.theirs ?? "") : "") });
  return (
    <fieldset className="fo-merge-conflict">
      <legend>{t("people.passageChangedInBothCopies", { n })}</legend>
      <div className="fo-merge-sides">
        <Words label={t("people.whenTheCopiesParted")} text={p.base} />
        <Words label={t("people.yourCopy")} text={p.ours} by={p.ours_by} />
        <Words label={t("people.sCopy", { from })} text={p.theirs} by={p.theirs_by} />
      </div>
      <div className="fo-merge-choices">
        <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "ours"} onChange={() => pick("ours")} />
          <span>{p.ours == null ? t("people.keepItDeletedAsIn") : t("people.keepYourVersion")}</span></label>
        <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "theirs"} onChange={() => pick("theirs")} />
          <span>{p.theirs == null ? t("people.deleteItAsInS", { from }) : t("people.takeSVersion", { from })}</span></label>
        {p.editable ? (
          <label className="fo-check"><input type="radio" name={name} checked={value?.choice === "edited"} onChange={() => pick("edited")} />
            <span>{t("people.writeYourOwnWords")}</span></label>
        ) : <p className="fo-muted">{t("people.thisPassageHoldsCitationsNotes")}</p>}
      </div>
      {value?.choice === "edited" ? (
        <>
          <label htmlFor={textId} className="fo-muted">{t("people.yourWordsForPassageRecorded", { n })}</label>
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
  const t = useT();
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
    <Dialog title={t("people.combineSCopyWithYours", { from })} isOpen={isOpen} onClose={onCancel}
      actions={<>
        <Button onPress={onCancel}>{t("people.notNow")}</Button>
        <Button variant="primary" onPress={combine} isPending={busy}
          disabledReason={left > 0 ? t("people.chooseForMorePassageOr", { left }) : undefined}>
          <GitMerge size={14} aria-hidden="true" />{" "}{t("people.combineTheCopies2")}
        </Button>
      </>}>
      <div className="fo-people fo-merge" tabIndex={0} role="group" aria-label={t("people.whatCombiningTheTwoCopies")}>
        <p>{plan.explanation}</p>
        <p className="fo-muted">{t("people.youShareTheFirstRecorded", { base_events: plan.base_events, ours_new: plan.ours_new, from, theirs_new: plan.theirs_new })}</p>
        <p role="status" aria-live="polite" className={left ? "fo-warn" : "fo-people-ok"}>
          {needed.length === 0 ? t("people.nothingWasChangedInBoth") : t("people.ofDecisionMade", { done, neededCount: needed.length })}
        </p>

        {plan.carried?.length ? (
          // Key breaks and instructor feedback are carried across whole and shown (ADR-0073).
          <section aria-labelledby="fo-merge-carried" className="fo-merge-carried">
            <h3 id="fo-merge-carried" className="fo-label">{t("people.carriedTitle")}
              {" "}<InfoTip title={t("people.carriedTitle")} text={t("people.carriedTip")} anchor="combine-carried" /></h3>
            <ul className="fo-people-passages">
              {plan.carried.map((c) => (
                <li key={c.id} data-kind={c.kind}>
                  {c.kind === "key_break" ? <KeyRound size={14} aria-hidden="true" /> : <MessageSquareQuote size={14} aria-hidden="true" />}{" "}
                  {c.kind === "key_break"
                    ? t("people.carriedBreak", { name: c.name, from, fingerprint: c.fingerprint, reason: c.reason, at: formatDate(new Date(c.at), { dateStyle: "medium" }) })
                    : t("people.carriedFeedback", { name: c.name, from, fingerprint: c.fingerprint, count: c.comments })}
                  {c.already_here ? <div className="fo-muted">{t("people.carriedAlreadyHere")}</div> : null}
                </li>
              ))}
            </ul>
          </section>
        ) : null}

        {plan.documents.map((d) => {
          const conflicts = d.passages.filter((p) => p.outcome === "conflict");
          const oneSided = d.passages.filter((p) => p.outcome !== "conflict");
          const head = `fo-merge-doc-${d.document_id}`;
          return (
            <section key={d.document_id} aria-labelledby={head}>
              <h3 id={head} className="fo-label">{d.title || t("people.paper")}{d.new_from_theirs ? t("people.aNewPaperFromS", { from }) : ""}</h3>
              {conflicts.map((p) => { n += 1; return <Conflict key={p.key} p={p} n={n} from={from} value={chosen[p.key]} onChange={(c) => set(p.key, c)} />; })}
              {oneSided.length ? (
                <details className="fo-merge-auto">
                  <summary>{t("people.changedInOneCopyOnly", { count: oneSided.length })}</summary>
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
            <h3 id="fo-merge-items" className="fo-label">{t("combine.itemsTitle")}
              {" "}<InfoTip title={t("combine.itemsTitle")} text={t("combine.itemsTip")} anchor="combine-kinds" /></h3>
            <table className="fo-people-table">
              <caption className="fo-muted">{t("people.joinedByIdentityWhatIs", { from })}</caption>
              <thead><tr>
                <th scope="col">{t("people.kind")}</th><th scope="col">{t("people.added")}</th>
                <th scope="col">{t("people.takenFromSCopy", { from })}</th><th scope="col">{t("combine.keptColumn")}</th>
                <th scope="col">{t("combine.madeBy")}</th>
              </tr></thead>
              <tbody>{plan.items.map((c) => (
                <tr key={c.kind_key || c.kind} data-kind={c.kind_key}>
                  <th scope="row">{kindName(c.kind_key, c.kind)}</th><td>{c.added}</td><td>{c.taken}</td><td>{c.kept}</td>
                  <td>{c.authors.join(", ")}</td>
                </tr>
              ))}</tbody>
            </table>
          </section>
        ) : null}

        {plan.item_conflicts.length ? (
          <section aria-labelledby="fo-merge-item-conflicts">
            <h3 id="fo-merge-item-conflicts" className="fo-label">{t("combine.conflictsTitle", { count: plan.item_conflicts.length })}</h3>
            {plan.item_conflicts.map((c) => {
              const name = `fo-merge-${c.key}`;
              const v = chosen[c.key];
              // One version removed it (ADR-0079): the choice is keeping it or removing it.
              const oursLabel = c.removed_in === "ours" ? t("combine.keepRemoved")
                : c.removed_in === "theirs" ? t("combine.keepChanged", { ours: c.ours }) : t("people.keepYours", { ours: c.ours });
              const theirsLabel = c.removed_in === "ours" ? t("combine.takeReplacement", { from, theirs: c.theirs })
                : c.removed_in === "theirs" ? t("combine.removeAsIn", { from }) : t("people.takeS", { from, theirs: c.theirs });
              return (
                <fieldset key={c.key} className="fo-merge-conflict" data-removed-in={c.removed_in ?? undefined}>
                  <legend>{t("people.changedInBothCopies", { kind: kindName(c.kind_key, c.kind), label: c.label })}</legend>
                  {c.removed_in === "ours" ? <p className="fo-muted">{c.ours}</p> : null}
                  {c.removed_in === "theirs" ? <p className="fo-muted">{t("combine.removedThere", { from })}: {c.theirs}</p> : null}
                  <label className="fo-check"><input type="radio" name={name} checked={v?.choice === "ours"} onChange={() => set(c.key, { choice: "ours", text: "" })} />
                    <span>{oursLabel}</span></label>
                  <label className="fo-check"><input type="radio" name={name} checked={v?.choice === "theirs"} onChange={() => set(c.key, { choice: "theirs", text: "" })} />
                    <span>{theirsLabel}</span></label>
                </fieldset>
              );
            })}
          </section>
        ) : null}

        {plan.kept?.length ? (
          <section aria-labelledby="fo-merge-kept" className="fo-merge-carried">
            <h3 id="fo-merge-kept" className="fo-label">{t("combine.keptTitle")} ({t("combine.keptCount", { count: plan.kept.length })})
              {" "}<InfoTip title={t("combine.keptTitle")} text={t("combine.itemsTip")} anchor="combine-kinds" /></h3>
            <ul className="fo-people-passages">
              {plan.kept.map((k, i) => (
                <li key={`${k.kind_key}-${i}`} data-kind={k.kind_key}>
                  <Pin size={14} aria-hidden="true" />{" "}<strong>{kindName(k.kind_key, k.kind)}</strong>{" "}{k.label}
                  <div className="fo-muted">{k.why}</div>
                </li>
              ))}
            </ul>
          </section>
        ) : null}
      </div>
    </Dialog>
  );
}

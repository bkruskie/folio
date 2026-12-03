// The learning review: the spec's questions ("What have I learned so far?" …) answered from the
// record with counts and lists that open the record they name. A learning aid, never a score or a
// mastery grade. The student writes reflections here and chooses whether the review goes into the
// provenance and instructor reports.
import { useCallback, useEffect, useState } from "react";
import { ClipboardCheck, NotebookPen } from "lucide-react";
import { PanelHeader, announce } from "../../components/guide.tsx";
import type { LearningReview as Review } from "../../contracts/LearningReview";
import type { ReviewItem } from "../../contracts/ReviewItem";
import type { ReviewTopic } from "../../contracts/ReviewTopic";
import type { LearningApi } from "../../data/learning.ts";
import type { ProvenanceApi } from "../../data/provenance.ts";
import { claimLabel } from "../../data/research.ts";
import { failureText } from "../../data/transport.ts";
import { peopleApi } from "../../data/people.ts";
import { Why } from "../Guide.tsx";
import "./learning.css";
import { formatDate } from "../../i18n/index.ts";

export interface LearningReviewProps {
  learning: LearningApi;
  provenance: ProvenanceApi;
  projectId: string;
  /** Open a concept or question in Learning. */
  onOpenLearning?: ((id: string) => void) | undefined;
  onOpenClaim?: ((id: string) => void) | undefined;
  onOpenPassage?: ((assetId: string, charStart: number | null) => void) | undefined;
  /** Open the paper at a passage (where a concept is used). */
  onOpenSection?: ((segmentId: string) => void) | undefined;
}

const MORE = 8;
const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

export function LearningReviewPanel({ learning, provenance, projectId, onOpenLearning, onOpenClaim, onOpenPassage, onOpenSection }: LearningReviewProps) {
  const [r, setR] = useState<Review | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [text, setText] = useState("");
  /** The choice as clicked, until the core's answer arrives (so the box follows the click). */
  const [choosing, setChoosing] = useState<boolean | null>(null);
  /** In a group project: whose learning to review (null: everyone's; ADR-0059). */
  const [person, setPerson] = useState<string | null>(null);
  const load = useCallback(async () => {
    const people = peopleApi();
    try { setR(person && people ? await people.review(person) : await learning.review()); } catch (e) { setProblem(failureText(e)); }
  }, [learning, person]);
  useEffect(() => { void load(); }, [load]);
  useEffect(() => { const stop = learning.watch(() => void load()); return () => stop(); }, [learning, load]);

  if (!r) return problem ? <p className="fo-map-problem" role="alert">{problem}</p> : <p className="fo-muted">Reading the record…</p>;
  const share = async (include: boolean) => {
    setProblem(null);
    setChoosing(include);
    try {
      await learning.shareReview(projectId, include);
      announce(include ? "The learning review will be included in your reports." : "The learning review is left out of your reports.");
      await load();
    } catch (e) { setProblem(failureText(e)); }
    setChoosing(null);
  };
  const reflect = async () => {
    setProblem(null);
    try { await provenance.record(projectId, "reflection", text.trim()); setText(""); announce("Reflection saved."); await load(); }
    catch (e) { setProblem(failureText(e)); }
  };
  const open = (i: ReviewItem): (() => void) | null => {
    switch (i.kind) {
      case "concept": case "question": case "entry": return onOpenLearning ? () => onOpenLearning(i.id) : null;
      case "claim": return onOpenClaim ? () => onOpenClaim(i.id) : null;
      case "source": return i.asset_id && onOpenPassage ? () => onOpenPassage(i.asset_id!, null) : null;
      // A link opens what it starts from: a claim, or a concept or question in Learning.
      case "link": {
        const to = i.opens;
        if (!to) return null;
        if (to.startsWith("clm_")) return onOpenClaim ? () => onOpenClaim(to) : null;
        return onOpenLearning ? () => onOpenLearning(to) : null;
      }
      default: return null;
    }
  };
  const where = (i: ReviewItem): (() => void) | null =>
    i.segment_id && onOpenSection ? () => onOpenSection(i.segment_id!) : null;
  return (
    <div className="fo-learn-review">
      <PanelHeader icon={ClipboardCheck} title="Learning review" level={3} help={<Why concept="learningReview" />} />
      <p className="fo-muted">Answered from your own records and links, with the rule for each. A learning aid: Folio never scores or grades what you have learned.</p>
      {problem ? <p className="fo-map-problem" role="alert">{problem}</p> : null}
      {(r.people ?? []).length > 1 && peopleApi() ? (
        <div className="fo-field fo-tl-person">
          <label htmlFor="fo-learn-person" className="fo-label">Whose learning</label>
          <select id="fo-learn-person" value={person ?? ""} onChange={(e) => setPerson(e.target.value || null)}>
            <option value="">Everyone in the group</option>
            {(r.people ?? []).map((x) => <option key={x.key} value={x.key}>{x.name}</option>)}
          </select>
          <span className="fo-muted">Each person's part is what their own Folio recorded. Not a comparison and not a grade.</span>
        </div>
      ) : null}
      <div className="fo-learn-share">
        <label><input type="checkbox" checked={choosing ?? r.shared_in_reports} aria-describedby="fo-learn-share-hint" onChange={(e) => void share(e.target.checked)} /> Include this review in my provenance and instructor reports</label>
        <p className="fo-muted" id="fo-learn-share-hint">{(choosing ?? r.shared_in_reports) ? "Included. Your reflections are included too." : "Left out unless you choose. The choice is kept in the record."}</p>
      </div>
      {r.sections.map((s) => <Section key={s.topic} topic={s.topic} question={s.question} summary={s.summary} rule={s.rule} items={s.items} open={open} where={where} />)}
      <section aria-labelledby="fo-learn-refl-title">
        <PanelHeader icon={NotebookPen} title="Your reflections" level={3} id="fo-learn-refl-title" />
        {r.reflections.length === 0 ? <p className="fo-muted">None yet. What surprised you? What would you look into next?</p> : (
          <ul className="fo-evidence">
            {[...r.reflections].reverse().map((e) => (
              <li key={e.id} className="fo-ev"><div className="fo-muted">{when(e.created_at)}</div><div className="fo-ev-words">{e.text}</div></li>
            ))}
          </ul>
        )}
        <form className="fo-claim-form" onSubmit={(e) => { e.preventDefault(); void reflect(); }}>
          <label className="fo-field"><span>Write a reflection</span>
            <textarea value={text} rows={3} maxLength={8000} onChange={(e) => setText(e.target.value)} placeholder="In your own words" /></label>
          <button type="submit" className="fo-primary" disabled={!text.trim()}>Save reflection</button>
        </form>
      </section>
    </div>
  );
}

function Section({ topic, question, summary, rule, items, open, where }: {
  topic: ReviewTopic; question: string; summary: string; rule: string; items: ReviewItem[]; open: (i: ReviewItem) => (() => void) | null;
  where?: ((i: ReviewItem) => (() => void) | null) | undefined;
}) {
  const [all, setAll] = useState(false);
  const shown = all ? items : items.slice(0, MORE);
  return (
    <section className="fo-learn-section" aria-labelledby={`fo-review-${topic}`} data-topic={topic}>
      <h4 id={`fo-review-${topic}`}>{question}</h4>
      <p>{summary}</p>
      <p className="fo-muted">How Folio answered: {rule}</p>
      {items.length ? (
        <ul className="fo-learn-items">
          {shown.map((i) => {
            const go = open(i);
            return (
              <li key={`${i.kind}-${i.id}`}>
                {go ? <button className="fo-link" onClick={go}>{i.text}</button> : <span>{i.text}</span>}
                {i.claim_kind ? <span className="fo-tag">{claimLabel(i.claim_kind)}</span> : null}
                {i.detail ? <div className="fo-muted">{i.detail}</div> : null}
                {where?.(i) ? <button className="fo-link fo-learn-where" onClick={where(i)!} aria-label={`Show “${i.text}” in your paper`}>Show in your paper</button> : null}
              </li>
            );
          })}
        </ul>
      ) : null}
      {items.length > MORE ? <button className="fo-link" aria-expanded={all} onClick={() => setAll(!all)}>{all ? "Show fewer" : `Show all ${items.length}`}</button> : null}
    </section>
  );
}

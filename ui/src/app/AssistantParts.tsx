// Parts of the assistant panel for streaming, Learning and Review. An answer that is still
// arriving is shown as arriving and unchecked; a stopped answer is shown as partial and never
// checked; Review findings and Learning questions keep the labels Folio checked them with.
import type { ExchangeOutcome } from "../contracts/ExchangeOutcome";
import type { LearningQuestion } from "../contracts/LearningQuestion";
import type { PaperContext } from "../contracts/PaperContext";
import type { RetrievalNote } from "../contracts/RetrievalNote";
import type { ReviewFinding } from "../contracts/ReviewFinding";
import { useState } from "react";
import { FINDING_KIND, QUESTION_KIND, SEVERITY, arrivingText, retrievalText } from "../data/assistant.ts";
import { t, useT } from "../i18n/index.ts";
import "./assist.css";

/** The answer as it arrives, before Folio has checked anything in it. */
export function Arriving({ raw, streams, onStop }: { raw: string; streams: boolean; onStop: () => void }) {
  const t = useT();
  const readable = arrivingText(raw);
  return (
    <div className="fo-answer fo-arriving" aria-live="polite" aria-busy="true">
      <div className="fo-ev-meta">
        <span className="fo-tag" data-tone="info">{streams ? t("assistant.arrivingNotCheckedYet") : t("assistant.waitingForTheModel")}</span>
        <span className="fo-grow" />
        <button type="button" className="fo-secondary" onClick={onStop}>{t("assistant.stop")}</button>
      </div>
      {raw ? <pre className="fo-raw" data-testid="arriving" tabIndex={0}>{readable || raw}</pre> : null}
    </div>
  );
}

/** A stopped exchange: what arrived, kept as partial, never checked. */
export function Stopped({ content }: { content: string | null }) {
  const t = useT();
  return (
    <div className="fo-answer">
      <div className="fo-notfound" role="note">{t("assistant.stoppedWhatArrivedIsPartial")}</div>
      {content ? (
        <details><summary className="fo-muted">{t("assistant.whatArrivedBeforeYouStopped")}</summary><pre className="fo-raw">{arrivingText(content) || content}</pre></details>
      ) : <div className="fo-muted">{t("assistant.nothingHadArrivedYet")}</div>}
    </div>
  );
}

export function outcomeOf(o: ExchangeOutcome | undefined): ExchangeOutcome { return o ?? "complete"; }

/** Learning mode: the questions for the student. Answering them is the student's work. */
export function LearningQuestions({ questions }: { questions: LearningQuestion[] }) {
  const t = useT();
  if (!questions.length) return null;
  return (
    <section className="fo-learning" aria-label={t("assistant.questionsForYou")}>
      <div className="fo-label">{t("assistant.questionsForYou")}</div>
      <ol className="fo-statements">
        {questions.map((q, i) => (
          <li key={i} className="fo-statement">
            <div>{q.text}</div>
            <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">{QUESTION_KIND[q.kind]}</span></div>
          </li>
        ))}
      </ol>
      <p className="fo-muted fo-assist-hint">{t("assistant.learningModeExplainsAndAsks")}</p>
    </section>
  );
}

/** What the review was read against, in words. */
export function reviewedAgainst(paper: PaperContext): string {
  if (!paper.instructions) return ", with no assignment instructions (add them under Project details)";
  if (paper.instructions_from === "question") return " against the instructions you typed for this question";
  if (paper.instructions_from === "project") return " against your project's assignment details";
  return " against your assignment instructions";
}

/** Review mode: labelled findings about the paper as it was read. Nothing in the paper changes.
 *  Findings about a paragraph can become comments the assistant proposes on that paragraph;
 *  they stay suggestions until the student keeps them. */
export function Findings({ findings, paper, onShowPassage, shown, onComment }: {
  findings: ReviewFinding[];
  paper: PaperContext | undefined;
  onShowPassage: (n: number) => void;
  shown: number | null;
  /** Propose these findings (indices) as comments; resolves to a sentence saying what happened. */
  onComment?: ((indices: number[]) => Promise<string>) | undefined;
}) {
  const t = useT();
  const [said, setSaid] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const onParagraph = findings.map((f, i) => (f.segment_id ? i : -1)).filter((i) => i >= 0);
  const propose = async (indices: number[]) => {
    if (!onComment || busy) return;
    setBusy(true);
    try { setSaid(await onComment(indices)); } finally { setBusy(false); }
  };
  return (
    <section aria-label={t("assistant.reviewFindings")}>
      {paper ? (
        <p className="fo-muted fo-assist-hint">
          {t("assistant.reviewedAsSavedVersionParagraphs", { document_name: paper.document_name, revision: paper.revision, paragraphsCount: paper.paragraphs.length })}{paper.omitted ? t("assistant.laterParagraphsLeftOutFor", { omitted: paper.omitted }) : ""}){reviewedAgainst(paper)}{t("assistant.theseAreTheAssistantS")}
        </p>
      ) : null}
      {findings.length === 0 ? <div className="fo-muted">{t("assistant.theReviewReportedNoFindings")}</div> : null}
      <ul className="fo-statements">
        {findings.map((f, i) => (
          <li key={i} className="fo-statement fo-finding">
            <div>{f.text}</div>
            {f.quote ? <div className="fo-quote">“{f.quote}”</div> : null}
            <div className="fo-ev-meta">
              <span className="fo-tag" data-tone={SEVERITY[f.severity].tone}>{SEVERITY[f.severity].word}</span>
              <span className="fo-tag" data-tone="info">{FINDING_KIND[f.kind]}</span>
              <span className="fo-tag">{f.paragraph != null ? t("assistant.paragraph", { paragraph: f.paragraph }) : t("assistant.wholePaper")}</span>
              {f.quote_found === true ? <span className="fo-tag" data-tone="ok">{t("assistant.quoteFoundWordForWord")}</span> : null}
              {f.quote_found === false ? <span className="fo-tag" data-tone="danger">{t("assistant.quoteNotFound")}</span> : null}
              {f.passages.map((n) => (
                <button key={n} className="fo-passref" aria-pressed={shown === n} aria-label={t("assistant.passage", { n })} onClick={() => onShowPassage(n)}>[{n}]</button>
              ))}
              {onComment && f.segment_id ? (
                <button className="fo-link" disabled={busy} onClick={() => void propose([i])}>{t("assistant.suggestAsAComment")}</button>
              ) : null}
            </div>
            {f.problems.length ? <ul className="fo-gaps">{f.problems.map((p) => <li key={p}>{p}</li>)}</ul> : null}
          </li>
        ))}
      </ul>
      {onComment && onParagraph.length > 1 ? (
        <button className="fo-secondary" disabled={busy} onClick={() => void propose(onParagraph)}>
          {t("assistant.suggestAllParagraphFindingsAs", { onParagraphCount: onParagraph.length })}</button>
      ) : null}
      {said ? <p className="fo-muted" role="status">{said}</p> : null}
    </section>
  );
}

/** Under each answer: how its passages were found (and, without embeddings, that it was by words). */
export function RetrievalFooter({ note }: { note: RetrievalNote | undefined }) {
  if (!note) return null;
  return <div className="fo-muted fo-retrieval" data-testid="retrieval">{retrievalText(note)}</div>;
}

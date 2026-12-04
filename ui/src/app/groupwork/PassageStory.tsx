// A passage of the final paper, told from the record (ADR-0069): who wrote it, the sources and
// evidence it cites, AI suggestions that went into it and what the student did with them, and its
// changes one by one. Used in Replay and in the paper's passage history (also in review mode).
import { useEffect, useState } from "react";
import { BookOpen, Bot, PenLine, Quote, X } from "lucide-react";
import type { PassageStory } from "../../contracts/PassageStory";
import type { SegmentChange } from "../../contracts/SegmentChange";
import type { GroupworkApi } from "../../data/groupwork.ts";
import { failureText } from "../../data/transport.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";
import "./groupwork.css";

const STATE_WORD: Record<string, string> = {
  get proposed() { return t("story.s.proposed"); }, get viewed() { return t("story.s.viewed"); }, get accepted() { return t("story.s.accepted"); },
  get partially_accepted() { return t("story.s.partial"); }, get modified() { return t("story.s.modified"); }, get rejected() { return t("story.s.rejected"); },
  get incorporated() { return t("story.s.incorporated"); },
};

const CHANGE_WORD: Record<SegmentChange, string> = {
  get created() { return t("paper.written"); }, get edited() { return t("paper.edited2"); }, get moved() { return t("paper.moved2"); }, get split() { return t("paper.splitFromAnotherPassage"); },
  get merged() { return t("paper.joinedIntoThePassageBefore"); }, get deleted() { return t("paper.deleted"); },
};

function when(ms: number): string {
  return formatDate(new Date(ms), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/** The parts of a story that passage history does not already show (writers, sources, AI). */
export function StoryFacts({ s }: { s: PassageStory }) {
  const t = useT();
  return (
    <div className="fo-story-facts">
      <div className="fo-story-row"><PenLine size={14} aria-hidden="true" /><span>
        {s.writers.length ? t("story.writtenBy", { names: s.writers.join(", ") }) : t("story.noWriter")}</span></div>
      {s.sources.length || s.evidence.length ? <>
        {s.sources.map((x) => (
          <div key={x.source_id} className="fo-story-row"><BookOpen size={14} aria-hidden="true" /><span>{t("story.cites", { title: x.title })}{x.locator ? ` (${x.locator})` : ""}</span></div>
        ))}
        {s.evidence.map((x) => (
          <div key={x.evidence_id} className="fo-story-row"><Quote size={14} aria-hidden="true" /><span>
            {x.excerpt ? `“${x.excerpt.slice(0, 240)}”` : t("story.evidenceNoText")}{" "}
            <span className="fo-muted">{x.source_title}{x.page != null ? `, ${t("story.page", { page: x.page })}` : ""}</span></span></div>
        ))}
      </> : <div className="fo-story-row fo-muted"><BookOpen size={14} aria-hidden="true" /><span>{t("story.noSources")}</span></div>}
      {s.suggestions.length ? s.suggestions.map((g) => (
        <div key={g.suggestion_id} className="fo-story-row"><Bot size={14} aria-hidden="true" /><span>
          {t("story.ai", { model: g.model || t("story.aModel"), state: STATE_WORD[g.state] ?? g.state, when: when(g.at) })}
          {g.later_edits ? ` ${t("story.laterEdits", { count: g.later_edits })}` : ""}
          {g.modified_text ? <span className="fo-muted"> {t("story.theirVersion", { text: g.modified_text.slice(0, 200) })}</span> : null}
        </span></div>
      )) : <div className="fo-story-row fo-muted"><Bot size={14} aria-hidden="true" /><span>{t("story.noAi")}</span></div>}
      {s.comments ? <div className="fo-story-row fo-muted"><span>{t("story.comments", { count: s.comments })}</span></div> : null}
    </div>
  );
}

/** The facts for one passage, loaded on demand (for the paper's passage history panel). */
export function StoryFactsFor({ api, documentId, segmentId, revision }: { api: GroupworkApi; documentId: string; segmentId: string; revision: number }) {
  const [s, setS] = useState<PassageStory | null>(null);
  useEffect(() => {
    let live = true;
    api.story(documentId, segmentId).then((x) => { if (live) setS(x); }, () => { if (live) setS(null); });
    return () => { live = false; };
  }, [api, documentId, segmentId, revision]);
  return s ? <StoryFacts s={s} /> : null;
}

export function PassageStoryView({ api, documentId, segmentId, onClose, onProblem }: {
  api: GroupworkApi; documentId: string; segmentId: string; onClose: () => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [s, setS] = useState<PassageStory | null>(null);
  useEffect(() => {
    let live = true;
    setS(null);
    api.story(documentId, segmentId).then((x) => { if (live) setS(x); }, (e) => onProblem(failureText(e)));
    return () => { live = false; };
  }, [api, documentId, segmentId, onProblem]);
  return (
    <section className="fo-story" aria-labelledby="fo-story-h">
      <div className="fo-story-head">
        <h3 id="fo-story-h">{t("story.title")}</h3>
        <button type="button" className="fo-iconbtn" aria-label={t("story.close")} data-tip={t("story.close")} onClick={onClose}><X size={14} aria-hidden="true" /></button>
      </div>
      {!s ? <p className="fo-muted" role="status">{t("people.readingTheRecord")}</p> : <>
        <StoryFacts s={s} />
        <ol className="fo-hist">
          {[...s.history.versions].reverse().map((v) => (
            <li key={`${v.revision}:${v.change}`}>
              <div className="fo-hist-head"><strong>{CHANGE_WORD[v.change]} · v{v.revision}</strong><span className="fo-muted">{when(v.at)}{v.by ? ` · ${v.by}` : ""}</span></div>
              <div className="fo-hist-text">{v.text || <span className="fo-muted">{t("paper.empty")}</span>}</div>
            </li>
          ))}
        </ol>
      </>}
    </section>
  );
}

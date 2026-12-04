// Comments on the paper, beside it: the student's own, and the assistant's suggestions (which
// count for nothing until kept). Each shows the words it is on as Folio read them; when those
// words moved or are gone, it says so instead of moving silently. Nothing is deleted: comments
// are resolved, suggestions dismissed. Clicking a comment scrolls to its words.
import { useEffect, useState } from "react";
import type { Editor } from "@tiptap/core";
import type { DocumentsApi } from "../../data/documents.ts";
import type { CommentView } from "../../data/review.ts";
import { commentKey, rangeOf, type Mark } from "./review.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";

const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

/** Highlights for the comments that are still on words in the paper. */
export function commentMarks(list: CommentView[], active: string | null): Mark[] {
  return list
    .filter((c) => c.status !== "dismissed" && c.status !== "resolved" && c.anchor.segment_id && c.anchor.start != null && c.anchor.end != null)
    .map((c) => ({
      id: c.id, segmentId: c.anchor.segment_id!, start: c.anchor.start!, end: c.anchor.end!,
      active: c.id === active, suggested: c.status === "suggested",
    }));
}

export function CommentsPanel({ api, projectId, documentId, editor, refresh, onProblem }: {
  api: DocumentsApi; projectId: string; documentId: string; editor: Editor;
  /** Changes whenever the paper was saved or a comment was added (reload). */
  refresh: number;
  onProblem: (e: unknown) => void;
}) {
  const t = useT();
  const [list, setList] = useState<CommentView[] | null>(null);
  const [active, setActive] = useState<string | null>(null);
  const [showResolved, setShowResolved] = useState(false);
  const [own, setOwn] = useState(0);

  useEffect(() => {
    let live = true;
    api.comments(documentId).then((l) => { if (live) setList(l); }, (e) => { if (live) { setList([]); onProblem(e); } });
    return () => { live = false; };
  }, [api, documentId, refresh, own, onProblem]);

  useEffect(() => {
    if (!list || editor.isDestroyed) return;
    editor.view.dispatch(editor.state.tr.setMeta(commentKey, commentMarks(list, active)).setMeta("addToHistory", false));
  }, [editor, list, active]);
  useEffect(() => () => { if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(commentKey, [])); }, [editor]);

  const replace = (c: CommentView) => { setList((l) => (l ?? []).map((x) => (x.id === c.id ? c : x))); setOwn((n) => n + 1); };
  const act = async (c: CommentView, action: "resolve" | "reopen" | "keep" | "dismiss") => {
    try { replace(await api.setCommentState(projectId, c, action)); } catch (e) { onProblem(e); }
  };
  const reply = async (c: CommentView, text: string) => {
    try { replace(await api.reply(projectId, c, text)); } catch (e) { onProblem(e); }
  };
  const go = (c: CommentView) => {
    setActive(c.id);
    const a = c.anchor;
    if (!a.segment_id || a.start == null || a.end == null) return;
    const r = rangeOf(editor.state.doc, a.segment_id, a.start, a.end);
    if (!r) return;
    editor.commands.setTextSelection(r);
    const el = editor.view.domAtPos(r.from).node;
    (el instanceof Element ? el : el.parentElement)?.scrollIntoView?.({ block: "center" });
  };

  if (!list) return <aside className="fo-side" aria-label={t("paper.comments")}><div className="fo-label">{t("paper.comments")}</div><p className="fo-muted">{t("paper.loading")}</p></aside>;
  const suggested = list.filter((c) => c.status === "suggested");
  const open = list.filter((c) => c.status === "open");
  const resolved = list.filter((c) => c.status === "resolved");
  const dismissed = list.filter((c) => c.status === "dismissed").length;
  const item = (c: CommentView) => <CommentItem key={c.id} c={c} active={c.id === active} onGo={() => go(c)} onAct={(a) => void act(c, a)} onReply={(tx) => void reply(c, tx)} />;
  return (
    <aside className="fo-side" aria-label={t("paper.comments")}>
      <div className="fo-label">{t("paper.comments")}</div>
      <p className="fo-muted">{t("paper.selectWordsInThePaper")}</p>
      {suggested.length ? <>
        <div className="fo-label">{t("paper.suggestedByTheAssistant")}</div>
        <p className="fo-muted">{t("paper.notYoursUntilYouKeep")}</p>
        <ol className="fo-hist">{suggested.map(item)}</ol>
      </> : null}
      {open.length ? <ol className="fo-hist" aria-label={t("paper.openComments")}>{open.map(item)}</ol>
        : !suggested.length ? <p className="fo-muted">{t("paper.noOpenComments")}</p> : null}
      {resolved.length ? <>
        <button className="fo-quiet" aria-expanded={showResolved} onClick={() => setShowResolved((s) => !s)}>
          {showResolved ? t("paper.hideResolved", { count: resolved.length }) : t("paper.showResolved", { count: resolved.length })}
        </button>
        {showResolved ? <ol className="fo-hist" aria-label={t("paper.resolvedComments")}>{resolved.map(item)}</ol> : null}
      </> : null}
      {dismissed ? <p className="fo-muted">{dismissed === 1 ? t("paper.1DismissedSuggestionIs") : t("paper.dismissedSuggestionsAre", { dismissed })}{" "}{t("paper.keptOnRecord")}</p> : null}
    </aside>
  );
}

const ANCHOR_WORDS: Record<string, string> = {
  exact: "", get shifted() { return t("paper.movedWithinItsPassage"); }, get followed() { return t("paper.followedItsWords"); }, get detached() { return t("paper.itsWordsAreGone"); },
};

function CommentItem({ c, active, onGo, onAct, onReply }: {
  c: CommentView; active: boolean; onGo: () => void;
  onAct: (a: "resolve" | "reopen" | "keep" | "dismiss") => void; onReply: (tx: string) => void;
}) {
  const t = useT();
  const [replying, setReplying] = useState(false);
  const [text, setText] = useState("");
  const gone = c.anchor.state === "detached";
  return (
    <li className="fo-comment" data-active={active || undefined} data-status={c.status}>
      <button className="fo-comment-quote" onClick={onGo} disabled={gone}
        aria-label={gone ? t("paper.commentOnWordsThatAre", { quote: c.quote }) : t("paper.goTo", { quote: c.quote })}>
        “{c.quote.length > 80 ? `${c.quote.slice(0, 80)}…` : c.quote}”
      </button>
      {c.anchor.state !== "exact" ? (
        <div className="fo-ev-meta"><span className="fo-tag" data-tone={gone ? "warn" : "info"}>{ANCHOR_WORDS[c.anchor.state]}</span>
          <span className="fo-muted">{c.anchor.note}</span></div>
      ) : null}
      <div className="fo-hist-text">{c.text}</div>
      <div className="fo-muted">{c.author === "assistant" ? (c.status === "suggested" ? t("paper.suggestedByTheAssistant") : t("paper.suggestedByTheAssistantKept")) : t("paper.you")} · {when(c.created_at)}</div>
      {c.replies.length ? (
        <ol className="fo-replies">{c.replies.map((r) => <li key={r.seq}><span>{r.text}</span> <span className="fo-muted">{when(r.at)}</span></li>)}</ol>
      ) : null}
      <div className="fo-comment-actions">
        {c.status === "suggested" ? <>
          <button onClick={() => onAct("keep")}>{t("paper.keep")}</button>
          <button onClick={() => onAct("dismiss")}>{t("paper.dismiss")}</button>
        </> : null}
        {c.status === "open" ? <>
          <button onClick={() => setReplying((r) => !r)}>{t("paper.reply")}</button>
          <button onClick={() => onAct("resolve")}>{t("paper.resolve")}</button>
        </> : null}
        {c.status === "resolved" ? <button onClick={() => onAct("reopen")}>{t("paper.reopen")}</button> : null}
      </div>
      {replying ? (
        <form className="fo-reply" onSubmit={(e) => { e.preventDefault(); if (text.trim()) { onReply(text.trim()); setText(""); setReplying(false); } }}>
          <textarea aria-label={t("paper.reply")} value={text} maxLength={4000} rows={2} onChange={(e) => setText(e.target.value)} autoFocus />
          <button type="submit" disabled={!text.trim()}>{t("paper.reply")}</button>
        </form>
      ) : null}
    </li>
  );
}

/** The bar under the toolbar where a new comment is written for the selected words. */
export function CommentBar({ quote, onSubmit, onCancel }: { quote: string; onSubmit: (text: string) => void; onCancel: () => void }) {
  const t = useT();
  const [text, setText] = useState("");
  return (
    <form className="fo-findbar" onSubmit={(e) => { e.preventDefault(); if (text.trim()) onSubmit(text.trim()); }}>
      <span className="fo-muted">{t("paper.onQuote", { quote: quote.length > 40 ? `${quote.slice(0, 40)}…` : quote })}</span>
      <input aria-label={t("paper.comment")} autoFocus value={text} maxLength={4000} placeholder={t("paper.yourComment")} onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === "Escape") onCancel(); }} />
      <button type="submit" disabled={!text.trim()}>{t("paper.addComment")}</button>
      <button type="button" className="fo-quiet" onClick={onCancel}>{t("paper.cancel")}</button>
    </form>
  );
}

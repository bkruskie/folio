// Comments on the paper, beside it: the student's own, and the assistant's suggestions (which
// count for nothing until kept). Each shows the words it is on as Folio read them; when those
// words moved or are gone, it says so instead of moving silently. Nothing is deleted: comments
// are resolved, suggestions dismissed, and a writer's own comment is withdrawn (kept on record).
// Clicking a comment scrolls to its words. Each card is the same as a margin balloon (ADR-0066).
import { InfoTip } from "../chrome/InfoTip.tsx";
import { useCallback, useEffect, useMemo, useState } from "react";
import type { Editor } from "@tiptap/core";
import type { DocumentsApi } from "../../data/documents.ts";
import type { CommentView } from "../../data/review.ts";
import { commentKey, rangeOf, type Mark } from "./review.ts";
import { t, useT } from "../../i18n/index.ts";
import { CommentCard, writerName, type CommentAction, type Member } from "../comments/CommentCard.tsx";
import { commentColour } from "../comments/colours.ts";
import { marginMarks, shownComments } from "../comments/MarginComments.tsx";
import { setActiveComment, useActiveComment, useCommentPrefs } from "../comments/prefs.ts";

/** Highlights for the comments that are still on words in the paper. */
export function commentMarks(list: CommentView[], active: string | null): Mark[] {
  return list
    .filter((c) => c.status !== "dismissed" && c.status !== "resolved" && c.anchor.segment_id && c.anchor.start != null && c.anchor.end != null)
    .map((c) => ({
      id: c.id, segmentId: c.anchor.segment_id!, start: c.anchor.start!, end: c.anchor.end!,
      active: c.id === active, suggested: c.status === "suggested",
    }));
}

export function CommentsPanel({ api, projectId, documentId, editor, refresh, onProblem, readOnly }: {
  api: DocumentsApi; projectId: string; documentId: string; editor: Editor;
  /** Changes whenever the paper was saved or a comment was added (reload). */
  refresh: number;
  onProblem: (e: unknown) => void;
  readOnly?: boolean | undefined;
}) {
  const t = useT();
  const prefs = useCommentPrefs();
  const [list, setList] = useState<CommentView[] | null>(null);
  const active = useActiveComment();
  const [showResolved, setShowResolved] = useState(false);
  const [own, setOwn] = useState(0);
  const [members, setMembers] = useState<Member[]>([]);
  const [owner, setOwner] = useState<string | null>(null);
  const [me, setMe] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.comments(documentId).then((l) => { if (live) setList(l); }, (e) => { if (live) { setList([]); onProblem(e); } });
    return () => { live = false; };
  }, [api, documentId, refresh, own, onProblem]);
  useEffect(() => {
    let live = true;
    api.members?.().then((m) => { if (!live) return; setMembers(m); setOwner(m.find((x) => x.role === "owner")?.person_id ?? null); }, () => {});
    api.me?.().then((id) => { if (live) setMe(id); }, () => {});
    return () => { live = false; };
  }, [api]);
  const colour = useCallback((c: CommentView) => commentColour(c, prefs.colourBy, owner), [prefs.colourBy, owner]);
  // Numbers as in the margin: the comments still on words, in reading order.
  const numbers = useMemo(() => new Map(shownComments(list ?? [], true).map((c, i) => [c.id, i + 1])), [list]);

  useEffect(() => {
    if (!list || editor.isDestroyed) return;
    const shown = shownComments(list, false);
    const marks = marginMarks(shown, active, colour, (c) => t("comments.anchorLabel", { n: numbers.get(c.id) ?? 0, name: writerName(c) }));
    editor.view.dispatch(editor.state.tr.setMeta(commentKey, marks).setMeta("addToHistory", false));
  }, [editor, list, active, colour, numbers, t]);
  useEffect(() => () => { if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(commentKey, [])); }, [editor]);

  const replace = (c: CommentView) => { setList((l) => (l ?? []).map((x) => (x.id === c.id ? c : x))); setOwn((n) => n + 1); };
  const act = async (c: CommentView, action: CommentAction) => {
    try { replace(await api.setCommentState(projectId, c, action)); } catch (e) { onProblem(e); }
  };
  const reply = async (c: CommentView, text: string, mentions: string[]) => {
    try { replace(await api.reply(projectId, c, text, mentions)); } catch (e) { onProblem(e); }
  };
  const edit = async (c: CommentView, text: string) => {
    if (!api.editComment) return;
    try { replace(await api.editComment(projectId, c, text)); } catch (e) { onProblem(e); }
  };
  const editReply = async (c: CommentView, seq: number, text: string) => {
    if (!api.editReply) return;
    try { replace(await api.editReply(projectId, c, seq, text)); } catch (e) { onProblem(e); }
  };
  const withdraw = async (c: CommentView) => {
    if (!api.withdrawComment) return;
    try { replace(await api.withdrawComment(projectId, c)); } catch (e) { onProblem(e); }
  };
  const go = (c: CommentView) => {
    setActiveComment(c.id);
    const a = c.anchor;
    if (!a.segment_id || a.start == null || a.end == null) return;
    const r = rangeOf(editor.state.doc, a.segment_id, a.start, a.end);
    if (!r) return;
    editor.commands.setTextSelection(r);
    const el = editor.view.domAtPos(r.from).node;
    (el instanceof Element ? el : el.parentElement)?.scrollIntoView?.({ block: "center" });
  };

  if (!list) return <aside className="fo-side" aria-label={t("paper.comments")}><div className="fo-label">{t("paper.comments")}</div><p className="fo-muted">{t("paper.loading")}</p></aside>;
  const live = list.filter((c) => c.withdrawn_at == null);
  const suggested = live.filter((c) => c.status === "suggested");
  const open = live.filter((c) => c.status === "open");
  const resolved = live.filter((c) => c.status === "resolved");
  const dismissed = live.filter((c) => c.status === "dismissed").length;
  const withdrawn = list.length - live.length;
  const item = (c: CommentView) => (
    <CommentItem key={c.id} c={c} number={numbers.get(c.id) ?? 0} colour={colour(c)} by={prefs.colourBy} active={c.id === active} members={members} me={me} readOnly={readOnly}
      onGo={() => go(c)} onAct={(a) => void act(c, a)} onReply={(tx, m) => void reply(c, tx, m)} onEdit={(tx) => void edit(c, tx)} onEditReply={(seq, tx) => void editReply(c, seq, tx)} onWithdraw={() => void withdraw(c)} />
  );
  return (
    <aside className="fo-side" aria-label={t("paper.comments")}>
      <div className="fo-label">{t("paper.comments")} <InfoTip title={t("paper.comments")} text={t("paper.selectWordsInThePaper")} anchor="comments" /></div>
      {suggested.length ? <>
        <div className="fo-label">{t("paper.suggestedByTheAssistant")}</div>
        <p className="fo-muted">{t("paper.notYoursUntilYouKeep")}</p>
        <ol className="fo-cmt-panel-list">{suggested.map(item)}</ol>
      </> : null}
      {open.length ? <ol className="fo-cmt-panel-list" aria-label={t("paper.openComments")}>{open.map(item)}</ol>
        : !suggested.length ? <p className="fo-muted">{t("paper.noOpenComments")}</p> : null}
      {resolved.length ? <>
        <button className="fo-secondary" aria-expanded={showResolved} onClick={() => setShowResolved((s) => !s)}>
          {showResolved ? t("paper.hideResolved", { count: resolved.length }) : t("paper.showResolved", { count: resolved.length })}
        </button>
        {showResolved ? <ol className="fo-cmt-panel-list" aria-label={t("paper.resolvedComments")}>{resolved.map(item)}</ol> : null}
      </> : null}
      {dismissed ? <p className="fo-muted">{dismissed === 1 ? t("paper.1DismissedSuggestionIs") : t("paper.dismissedSuggestionsAre", { dismissed })}{" "}{t("paper.keptOnRecord")}</p> : null}
      {withdrawn ? <p className="fo-muted">{t("comments.withdrawnCount", { count: withdrawn })}</p> : null}
    </aside>
  );
}

const ANCHOR_WORDS: Record<string, string> = {
  exact: "", get shifted() { return t("paper.movedWithinItsPassage"); }, get followed() { return t("paper.followedItsWords"); }, get detached() { return t("paper.itsWordsAreGone"); },
};

function CommentItem({ c, number, colour, by, active, members, me, readOnly, onGo, onAct, onReply, onEdit, onEditReply, onWithdraw }: {
  c: CommentView; number: number; colour: string; by: "author" | "kind"; active: boolean; members: Member[]; me: string | null; readOnly?: boolean | undefined;
  onGo: () => void; onAct: (a: CommentAction) => void; onReply: (tx: string, m: string[]) => void; onEdit: (tx: string) => void; onEditReply: (seq: number, tx: string) => void; onWithdraw: () => void;
}) {
  const t = useT();
  const gone = c.anchor.state === "detached";
  return (
    <li className="fo-cmt-panel-item" data-active={active || undefined} data-status={c.status}>
      <button className="fo-comment-quote" onClick={onGo} disabled={gone}
        aria-label={gone ? t("paper.commentOnWordsThatAre", { quote: c.quote }) : t("paper.goTo", { quote: c.quote })}>
        {/* The words as quoted, without the spaces a selection picked up at its ends. */}
        “{c.quote.trim().length > 80 ? `${c.quote.trim().slice(0, 80).trimEnd()}…` : c.quote.trim()}”
      </button>
      {c.anchor.state !== "exact" ? (
        <div className="fo-ev-meta"><span className="fo-tag" data-tone={gone ? "warn" : "info"}>{ANCHOR_WORDS[c.anchor.state]}</span>
          <span className="fo-muted">{c.anchor.note}</span></div>
      ) : null}
      <CommentCard c={c} number={number} colour={colour} by={by} active={active} members={members} me={me} readOnly={readOnly}
        onActivate={() => setActiveComment(c.id)} onGo={gone ? undefined : onGo} onAct={onAct} onReply={onReply} onEdit={onEdit} onEditReply={onEditReply} onWithdraw={onWithdraw} />
    </li>
  );
}

// Comments in the page's margin, as in Word (ADR-0066). Each open comment is a numbered balloon
// beside the line its words are on, joined to its highlight by a thin line in its colour; balloons
// never overlap (pushed down, the active one at its line); the active comment's highlight and
// balloon stand out. The canvas makes room for the margin (and Auto zoom fits both). The
// balloons are a list a screen reader can walk; each highlight says "comment N by X" at its end.
//
// Also keeps the highlights when comments are hidden or shown in the side panel (closed), and
// gives the ribbon's Previous, Next and Delete what they act on. Nothing here changes the paper.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { Editor } from "@tiptap/core";
import type { DocumentsApi } from "../../data/documents.ts";
import type { CommentKind, CommentView } from "../../data/review.ts";
import { announce } from "../../components/guide.tsx";
import { useT } from "../../i18n/index.ts";
import { commentKey, rangeOf, type Mark, type Selected } from "../paper/review.ts";
import { CommentCard, CommentComposer, writerName, type CommentAction, type Member } from "./CommentCard.tsx";
import { commentColour } from "./colours.ts";
import { setActiveComment, setCommentsController, setMarginRoom, useActiveComment, useCommentPrefs } from "./prefs.ts";
import { stack, stackHeight } from "./stack.ts";
import { forgetDeleted, onUndoKey, rememberDeleted, type Step } from "./undo.ts";
import "./comments.css";

/** The margin's width and its distance from the page (CSS px, not zoomed). */
export const MARGIN_W = 264;
const GAP = 18;
const DRAFT = "__draft__";
/** The narrowest canvas that shows the margin: half a page (Auto zoom's least) and the margin. */
const MIN_ROOM = 760;

/** The comments a view shows, in reading order: not dismissed or withdrawn, resolved ones only
 *  when asked, and only those still on words (the side panel lists the others). */
export function shownComments(list: CommentView[], resolved: boolean): CommentView[] {
  return list.filter((c) => c.status !== "dismissed" && c.withdrawn_at == null && (resolved || c.status !== "resolved")
    && c.anchor.segment_id && c.anchor.start != null && c.anchor.end != null);
}

/** Highlights for the comments shown, coloured and labelled for screen readers. */
export function marginMarks(shown: CommentView[], active: string | null, colour: (c: CommentView) => string, label: (c: CommentView, n: number) => string): Mark[] {
  return shown.map((c, i) => ({
    id: c.id, segmentId: c.anchor.segment_id!, start: c.anchor.start!, end: c.anchor.end!,
    active: c.id === active, suggested: c.status === "suggested", colour: colour(c), label: label(c, i + 1),
  }));
}

interface Geo {
  anchors: Map<string, { top: number; mid: number; x0: number; x1: number }>;
  colLeft: number;
  edge: number;
  width: number;
  height: number;
}

export function MarginComments({ api, projectId, documentId, editor, refresh, panelOpen, commenting, onAdd, onCancelNew, readOnly, onlyOwn, onProblem, onCount }: {
  api: DocumentsApi; projectId: string; documentId: string; editor: Editor;
  /** Changes when the paper was saved or a comment was added elsewhere (reload). */
  refresh: number;
  /** The side panel shows the comments: it draws their highlights; this draws nothing. */
  panelOpen: boolean;
  /** Words being commented on now (the new comment is written in the margin). */
  commenting: Selected | null;
  onAdd: (text: string, kind: CommentKind | null, mentions: string[]) => void;
  onCancelNew: () => void;
  readOnly?: boolean | undefined;
  /** Only the person's own comments take actions (an instructor's feedback in review, ADR-0070). */
  onlyOwn?: boolean | undefined;
  onProblem: (e: unknown) => void;
  /** How many comments are shown (the paper offers the margin only when there are some). */
  onCount?: ((n: number) => void) | undefined;
}) {
  const t = useT();
  const prefs = useCommentPrefs();
  const active = useActiveComment();
  const [list, setList] = useState<CommentView[]>([]);
  const [own, setOwn] = useState(0);
  const [members, setMembers] = useState<Member[]>([]);
  const [owner, setOwner] = useState<string | null>(null);
  const [me, setMe] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.comments(documentId).then((l) => { if (live) setList(l); }, (e) => { if (live) onProblem(e); });
    return () => { live = false; };
  }, [api, documentId, refresh, own, onProblem]);
  useEffect(() => {
    const stop = api.onCommentsChanged?.(() => setOwn((n) => n + 1));
    return typeof stop === "function" ? stop : undefined;
  }, [api]);
  useEffect(() => {
    let live = true;
    api.members?.().then((m) => { if (!live) return; setMembers(m); setOwner(m.find((x) => x.role === "owner")?.person_id ?? null); }, () => {});
    api.me?.().then((id) => { if (live) setMe(id); }, () => {});
    return () => { live = false; };
  }, [api, refresh]);

  const shown = useMemo(() => shownComments(list, prefs.resolved), [list, prefs.resolved]);
  useEffect(() => { onCount?.(shown.length); }, [shown.length, onCount]);
  const colour = useCallback((c: CommentView) => commentColour(c, prefs.colourBy, owner), [prefs.colourBy, owner]);
  const label = useCallback((c: CommentView, n: number) => t("comments.anchorLabel", { n, name: writerName(c) }), [t]);
  // A narrow window has no room beside the page: the highlights stay, and the side panel (Show
  // comments ▾) lists them; the margin comes back when the window is wide enough.
  const [roomy, setRoomy] = useState(true);
  useEffect(() => {
    if (editor.isDestroyed) return;
    const scroller = (editor.view.dom as HTMLElement).closest<HTMLElement>(".fo-paper-scroll");
    if (!scroller || typeof ResizeObserver === "undefined") return;
    const check = () => { const ok = scroller.clientWidth === 0 || scroller.clientWidth >= MIN_ROOM; setRoomy(ok); setMarginRoom(ok); };
    check();
    const ro = new ResizeObserver(check);
    ro.observe(scroller);
    return () => ro.disconnect();
  }, [editor]);
  const margin = prefs.mode === "margin" && !panelOpen && roomy && (shown.length > 0 || !!commenting);

  // The highlights (not while the side panel draws its own).
  useEffect(() => {
    if (panelOpen || editor.isDestroyed) return;
    const marks = prefs.mode === "hidden" && !prefs.highlights ? [] : marginMarks(shown, active, colour, label);
    editor.view.dispatch(editor.state.tr.setMeta(commentKey, marks).setMeta("addToHistory", false));
  }, [editor, shown, active, colour, label, panelOpen, prefs.mode, prefs.highlights]);
  useEffect(() => () => { if (!editor.isDestroyed) editor.view.dispatch(editor.state.tr.setMeta(commentKey, [])); }, [editor]);

  // The comment the cursor is in becomes the active one.
  useEffect(() => {
    const onSel = () => {
      const at = editor.state.selection.from;
      const hit = shown.find((c) => { const r = rangeOf(editor.state.doc, c.anchor.segment_id!, c.anchor.start!, c.anchor.end!); return r && r.from <= at && at <= r.to; });
      if (hit && hit.id !== active) setActiveComment(hit.id);
    };
    editor.on("selectionUpdate", onSel);
    return () => { editor.off("selectionUpdate", onSel); };
  }, [editor, shown, active]);

  const replace = (c: CommentView) => { setList((l) => l.map((x) => (x.id === c.id ? c : x))); setOwn((n) => n + 1); };
  const act = async (c: CommentView, a: CommentAction) => {
    try { replace(await api.setCommentState(projectId, c, a)); announce(t(`comments.done.${a}`)); } catch (e) { onProblem(e); }
  };
  const reply = async (c: CommentView, text: string, mentions: string[]) => {
    try { replace(await api.reply(projectId, c, text, mentions)); announce(t("comments.done.reply")); } catch (e) { onProblem(e); }
  };
  const edit = async (c: CommentView, text: string) => {
    if (!api.editComment) return;
    try { replace(await api.editComment(projectId, c, text)); announce(t("comments.done.edit")); } catch (e) { onProblem(e); }
  };
  const editReply = async (c: CommentView, seq: number, text: string) => {
    if (!api.editReply) return;
    try { replace(await api.editReply(projectId, c, seq, text)); } catch (e) { onProblem(e); }
  };
  // Delete, and Undo after it as in Word (ADR-0072): each step returns the one that undoes it;
  // putting a comment back is recorded as `comment.restored`.
  const deleteStep = useCallback((c: CommentView): Step => async () => {
    if (!api.withdrawComment) return null;
    try {
      const gone = await api.withdrawComment(projectId, c);
      replace(gone);
      setActiveComment(null);
      if (!api.restoreComment) { announce(t("comments.done.withdraw")); return null; }
      announce(t("refs.cmt.deleted"));
      const restore: Step = async () => {
        try {
          const back = await api.restoreComment!(projectId, gone);
          replace(back);
          setActiveComment(back.id);
          announce(t("refs.cmt.restored"));
          return stepRef.current(back);
        } catch (e) { onProblem(e); return null; }
      };
      return restore;
    } catch (e) { onProblem(e); return null; }
  }, [api, projectId, onProblem, t]);
  const stepRef = useRef(deleteStep);
  stepRef.current = deleteStep;
  const withdraw = useCallback(async (c: CommentView) => {
    const undo = await deleteStep(c)();
    if (undo) rememberDeleted(undo);
  }, [deleteStep]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => onUndoKey(e, editor);
    window.addEventListener("keydown", key);
    return () => { window.removeEventListener("keydown", key); forgetDeleted(); };
  }, [editor]);

  // Select a comment's words in the paper (and bring them into view).
  const go = useCallback((c: CommentView, focusText = false) => {
    const r = rangeOf(editor.state.doc, c.anchor.segment_id!, c.anchor.start!, c.anchor.end!);
    if (!r) return;
    // Focus at once (TipTap's focus command waits for the next frame, so a screen reader or the
    // next key could still find focus on the balloon after Esc).
    if (focusText) { editor.commands.setTextSelection(r); editor.view.focus(); }
    else editor.commands.setTextSelection(r);
    const el = editor.view.domAtPos(r.from).node;
    (el instanceof Element ? el : el.parentElement)?.scrollIntoView?.({ block: "center" });
  }, [editor]);

  // Previous, Next and Delete for the ribbon.
  const balloons = useRef(new Map<string, HTMLLIElement>());
  const move = useCallback((step: 1 | -1) => {
    if (!shown.length) return;
    const at = shown.findIndex((c) => c.id === active);
    let target: number;
    if (at >= 0) target = (at + step + shown.length) % shown.length;
    else {
      // From the cursor: the first comment at or after it (Next), or the last before it (Previous).
      const pos = editor.state.selection.from;
      const starts = shown.map((c) => rangeOf(editor.state.doc, c.anchor.segment_id!, c.anchor.start!, c.anchor.end!)?.from ?? 0);
      if (step > 0) { const i = starts.findIndex((st) => st >= pos); target = i < 0 ? 0 : i; }
      else { let i = -1; starts.forEach((st, k) => { if (st < pos) i = k; }); target = i < 0 ? shown.length - 1 : i; }
    }
    const next = shown[target]!;
    setActiveComment(next.id);
    if (margin) {
      const li = balloons.current.get(next.id);
      li?.scrollIntoView?.({ block: "nearest" });
      li?.querySelector<HTMLButtonElement>(".fo-cmt-go")?.focus();
      go(next);
    } else go(next, true);
    announce(t("comments.anchorLabel", { n: shown.indexOf(next) + 1, name: writerName(next) }));
  }, [shown, active, editor, margin, go, t]);
  const activeComment = shown.find((c) => c.id === active) ?? null;
  useEffect(() => {
    setCommentsController({
      count: shown.length, active: activeComment?.id ?? null, activeIsMine: !!activeComment?.mine && activeComment.author === "student",
      next: () => move(1), prev: () => move(-1),
      withdrawActive: () => { if (activeComment?.mine) void withdraw(activeComment); },
    });
    return () => setCommentsController(null);
  }, [shown.length, activeComment, move, withdraw]);

  // ---- Geometry: where the margin goes and where each balloon wants to be. -----------------
  const [geo, setGeo] = useState<Geo | null>(null);
  const frame = useRef(0);
  const measure = useCallback(() => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => {
      if (editor.isDestroyed) return;
      const dom = editor.view.dom as HTMLElement;
      const scroller = dom.closest<HTMLElement>(".fo-paper-scroll");
      const sheet = dom.closest<HTMLElement>(".fo-sheet");
      if (!scroller || !sheet) return;
      const sr = scroller.getBoundingClientRect();
      const shr = sheet.getBoundingClientRect();
      const X = (x: number) => x - sr.left + scroller.scrollLeft;
      const Y = (y: number) => y - sr.top + scroller.scrollTop;
      const anchors = new Map<string, { top: number; mid: number; x0: number; x1: number }>();
      for (const c of shown) {
        const spans = dom.querySelectorAll(`.fo-c-${CSS.escape(c.id)}`);
        const el = spans[0];
        const first = el?.getClientRects()[0];
        if (!el || !first) continue;
        const lastRects = spans[spans.length - 1]!.getClientRects();
        const last = lastRects[lastRects.length - 1] ?? first;
        anchors.set(c.id, { top: Y(first.top), mid: Y(first.bottom) + 1, x0: X(first.left), x1: X(last.top === first.top ? last.right : first.right) });
      }
      if (commenting) {
        const r = rangeOf(editor.state.doc, commenting.segmentId, commenting.start, commenting.end);
        if (r) {
          try {
            const a = editor.view.coordsAtPos(r.from);
            const b = editor.view.coordsAtPos(r.to);
            anchors.set(DRAFT, { top: Y(a.top), mid: Y(a.bottom) + 1, x0: X(a.left), x1: X(b.top === a.top ? b.right : a.right) });
          } catch { /* not laid out yet */ }
        }
      }
      const right = prefs.side === "right";
      const edge = right ? X(shr.right) : X(shr.left);
      const colLeft = right ? edge + GAP : edge - GAP - MARGIN_W;
      // The lines' drawing reaches the margin's far side only (never wider, so it cannot keep the
      // canvas wide after the window narrows).
      setGeo({ anchors, edge, colLeft, width: Math.max(edge, colLeft + MARGIN_W), height: Math.max(scroller.scrollHeight - 1, 0) });
    });
  }, [editor, shown, commenting, prefs.side]);

  // The canvas makes room for the margin (Auto zoom fits the page and the margin).
  useLayoutEffect(() => {
    if (editor.isDestroyed) return;
    const scroller = (editor.view.dom as HTMLElement).closest<HTMLElement>(".fo-paper-scroll");
    if (!scroller) return;
    if (margin) scroller.dataset.margin = prefs.side;
    else delete scroller.dataset.margin;
    window.dispatchEvent(new Event("folio:refit"));
    return () => { delete scroller.dataset.margin; window.dispatchEvent(new Event("folio:refit")); };
  }, [editor, margin, prefs.side]);

  useEffect(() => {
    if (!margin || editor.isDestroyed) return;
    measure();
    const dom = editor.view.dom as HTMLElement;
    const sheet = dom.closest<HTMLElement>(".fo-sheet");
    const scroller = dom.closest<HTMLElement>(".fo-paper-scroll");
    editor.on("update", measure);
    editor.on("transaction", measure);
    window.addEventListener("resize", measure);
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(measure) : null;
    if (sheet) ro?.observe(sheet);
    if (scroller) ro?.observe(scroller);
    void document.fonts?.ready.then(measure);
    return () => {
      editor.off("update", measure); editor.off("transaction", measure);
      window.removeEventListener("resize", measure); ro?.disconnect(); cancelAnimationFrame(frame.current);
    };
  }, [margin, editor, measure, active]);

  // Heights of the balloons as drawn, then where each goes.
  const [heights, setHeights] = useState<Map<string, number>>(new Map());
  useLayoutEffect(() => {
    if (!margin) return;
    const next = new Map<string, number>();
    for (const [id, li] of balloons.current) next.set(id, li.offsetHeight);
    let same = next.size === heights.size;
    if (same) for (const [k, v] of next) if (heights.get(k) !== v) { same = false; break; }
    if (!same) setHeights(next);
  });
  const placed = useMemo(() => {
    if (!geo) return new Map<string, number>();
    const items = [...(commenting ? [DRAFT] : []), ...shown.map((c) => c.id)]
      .filter((id) => geo.anchors.has(id))
      .map((id) => ({ id, anchor: geo.anchors.get(id)!.top - 6, height: heights.get(id) ?? 80 }));
    return new Map(stack(items, 8, commenting ? DRAFT : active, 0).map((p) => [p.id, p.top]));
  }, [geo, shown, heights, active, commenting]);

  if (!margin) return null;
  const right = prefs.side === "right";
  const lineFor = (id: string, col: string, on: boolean) => {
    const a = geo?.anchors.get(id);
    const top = placed.get(id);
    if (!a || top == null || !geo) return null;
    const bx = right ? geo.colLeft : geo.colLeft + MARGIN_W;
    const by = top + 14;
    // The active comment's line runs from its words; the others from the page's edge.
    const from = on ? `M ${right ? a.x1 : a.x0} ${a.mid} H ${geo.edge}` : `M ${geo.edge} ${a.mid}`;
    // Dotted along the line, under the words (as Word's), so it never reads as struck-through text.
    return <path key={id} d={`${from} L ${bx} ${by}`} stroke={col} strokeWidth={on ? 1.5 : 1} fill="none" strokeDasharray={on ? "1 2.5" : "3 2"} strokeLinecap="round" />;
  };
  const total = geo ? Math.max(geo.height, stackHeight([...placed].map(([id, top]) => ({ id, top })), heights) + 40) : 0;
  return (
    <>
      {geo ? (
        <svg className="fo-margin-lines" aria-hidden="true" focusable="false" width={geo.width} height={total} style={{ height: total }}>
          {shown.map((c) => lineFor(c.id, colour(c), c.id === active))}
          {commenting ? lineFor(DRAFT, "var(--fo-accent)", true) : null}
        </svg>
      ) : null}
      <section className="fo-margin" data-side={prefs.side} aria-label={t("comments.marginLabel")}
        style={{ left: geo?.colLeft ?? 0, width: MARGIN_W, height: total, visibility: geo ? "visible" : "hidden" }}>
        <ol className="fo-margin-list" aria-label={t("comments.marginList", { count: shown.length })}>
          {commenting ? (
            <li key={DRAFT} ref={(el) => { if (el) balloons.current.set(DRAFT, el); else balloons.current.delete(DRAFT); }}
              className="fo-margin-item" data-active="" style={{ top: placed.get(DRAFT) ?? 0 }}>
              <CommentComposer quote={commenting.quote} members={members} me={me} onSubmit={onAdd} onCancel={() => { onCancelNew(); editor.commands.focus(); }} />
            </li>
          ) : null}
          {shown.map((c, i) => (
            <li key={c.id} ref={(el) => { if (el) balloons.current.set(c.id, el); else balloons.current.delete(c.id); }}
              className="fo-margin-item" data-active={c.id === active || undefined}
              style={{ top: placed.get(c.id) ?? geo?.anchors.get(c.id)?.top ?? 0, visibility: placed.has(c.id) ? "visible" : "hidden" }}>
              <CommentCard c={c} number={i + 1} colour={colour(c)} by={prefs.colourBy} active={c.id === active} members={members} me={me}
                readOnly={readOnly || (onlyOwn && !c.mine)} onActivate={() => { if (active !== c.id) setActiveComment(c.id); }} onGo={() => go(c)}
                onAct={(a) => void act(c, a)} onReply={(tx, m) => void reply(c, tx, m)} onEdit={(tx) => void edit(c, tx)} onEditReply={(seq, tx) => void editReply(c, seq, tx)}
                onWithdraw={() => void withdraw(c)} onEscape={() => go(c, true)} />
            </li>
          ))}
        </ol>
      </section>
    </>
  );
}

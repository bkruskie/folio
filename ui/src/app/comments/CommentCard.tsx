// One comment and its thread (ADR-0066), as a margin balloon or a card in the side panel: who
// wrote it (initials chip, or the kind's icon and word), its number, the words it is on, its
// text (marked "edited" when its writer changed it; the earlier words stay in the record), the
// replies, and the actions the person may take: reply (with @mentions of group members), resolve
// or reopen, edit or withdraw their own comment, keep or dismiss an assistant suggestion. Nothing
// here changes the paper.
import { useEffect, useId, useRef, useState } from "react";
import { AtSign, Check, CornerDownRight, Pencil, RotateCcw, Trash2, X } from "lucide-react";
import type { CommentKind, CommentView } from "../../data/review.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";
import { KIND_ICON, KINDS, NO_KIND_ICON, initials, kindLabel } from "./colours.ts";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;
export const when = (ms: number) => formatDate(new Date(ms), { dateStyle: "medium", timeStyle: "short" });

export interface Member { person_id: string; display_name: string }

/** The name shown for a comment's writer. */
export function writerName(c: Pick<CommentView, "author" | "status" | "author_name" | "mine">): string {
  if (c.author === "assistant") return c.status === "suggested" ? t("comments.assistantSuggests") : t("comments.assistantKept");
  return c.author_name || (c.mine ? t("comments.you") : t("comments.student"));
}

const focusVisible = (el: EventTarget): boolean => {
  try { return el instanceof Element && el.matches(":focus-visible"); } catch { return false; }
};

export type CommentAction = "resolve" | "reopen" | "keep" | "dismiss";

export interface CommentCardProps {
  c: CommentView;
  number: number;
  /** The comment's colour (a token). */
  colour: string;
  by: "author" | "kind";
  active: boolean;
  members: Member[];
  /** This computer's person (to leave them out of mentions). */
  me: string | null;
  readOnly?: boolean | undefined;
  onActivate: () => void;
  onGo?: (() => void) | undefined;
  onAct: (a: CommentAction) => void;
  onReply: (text: string, mentions: string[]) => void;
  onEdit: (text: string) => void;
  /** Edit one of this person's own replies (ADR-0073). */
  onEditReply?: ((seq: number, text: string) => void) | undefined;
  onWithdraw: () => void;
  /** Esc: back to the paper's words. */
  onEscape?: (() => void) | undefined;
}

export function CommentCard(p: CommentCardProps) {
  const t = useT();
  const { c } = p;
  const [replying, setReplying] = useState(false);
  const [editing, setEditing] = useState(false);
  const [editingReply, setEditingReply] = useState<number | null>(null);
  const [confirm, setConfirm] = useState(false);
  const name = writerName(c);
  const withdrawn = c.withdrawn_at != null;
  const kind = c.kind ?? null;
  const KindIcon = kind ? KIND_ICON[kind] : NO_KIND_ICON;
  const edited = (c.edits?.length ?? 0) > 0;
  const gone = c.anchor.state === "detached";
  // An instructor's own feedback, still being written in review mode, has no thread yet (ADR-0070).
  const draft = !!c.mine && c.source === "instructor_feedback";
  const headId = useId();
  return (
    <article className="fo-cmt" data-active={p.active || undefined} data-status={c.status} data-withdrawn={withdrawn || undefined}
      style={{ "--fo-c": p.colour } as React.CSSProperties} aria-labelledby={headId}
      // Activated after a click has done its work (activating moves the balloon to its line, which
      // must not happen between a button's press and release), or when the keyboard brings focus.
      onClick={p.onActivate}
      onFocus={(e) => { if (focusVisible(e.target)) p.onActivate(); }}
      onKeyDown={(e) => { if (e.key === "Escape" && !e.defaultPrevented && p.onEscape) { e.preventDefault(); e.stopPropagation(); p.onEscape(); } }}>
      <header className="fo-cmt-head">
        {p.by === "kind" ? (
          <span className="fo-cmt-chip fo-cmt-chip-kind" aria-hidden="true"><KindIcon {...I} /></span>
        ) : (
          <span className="fo-cmt-chip" aria-hidden="true">{c.author === "assistant" ? t("comments.aiInitials") : initials(c.author_name ?? (c.mine ? t("comments.you") : ""))}</span>
        )}
        <h2 id={headId} className="fo-cmt-title">
          <button type="button" className="fo-cmt-go" onClick={() => { p.onActivate(); p.onGo?.(); }} disabled={gone || !p.onGo}
            aria-label={t("comments.balloonLabel", { n: p.number, name })}>
            <span className="fo-cmt-num">{p.number}</span> <span className="fo-cmt-who">{name}</span>
          </button>
        </h2>
        <span className="fo-cmt-when">{when(c.created_at)}</span>
      </header>
      {kind ? <div className="fo-cmt-kind"><KindIcon {...I} /><span>{kindLabel(kind)}</span></div> : null}
      {c.source === "member" ? <span className="fo-cmt-src">{t("comments.fromMember")}</span> : null}
      {c.source === "instructor_feedback" ? <span className="fo-cmt-src">{t("comments.fromInstructor")}</span> : null}
      {withdrawn ? <p className="fo-cmt-note">{t("comments.withdrawnNote")}</p> : null}
      {editing ? (
        <TextForm initial={c.text} label={t("comments.editLabel")} submit={t("comments.save")} onCancel={() => setEditing(false)}
          onSubmit={(tx) => { setEditing(false); if (tx !== c.text) p.onEdit(tx); }} />
      ) : (
        <p className="fo-cmt-text">{c.text}{edited ? <span className="fo-cmt-edited" title={t("comments.editedTip", { count: c.edits!.length })}> · {t("comments.edited")}</span> : null}</p>
      )}
      {edited ? <Earlier first={c.original_text ?? ""} edits={c.edits ?? []} instructor={c.source === "instructor_feedback"} /> : null}
      {c.mentions?.length ? <p className="fo-cmt-mentions"><AtSign {...I} />{c.mentions.map((m) => m.name).join(", ")}</p> : null}
      {c.replies.length ? (
        <ol className="fo-cmt-replies" aria-label={t("comments.replies", { count: c.replies.length })}>
          {c.replies.map((r) => (
            <li key={r.seq}>
              <span className="fo-cmt-reply-who"><CornerDownRight {...I} />{r.author_name || t("comments.student")}</span>
              <span className="fo-cmt-when">{when(r.at)}</span>
              {editingReply === r.seq ? (
                <TextForm initial={r.text} label={t("comments.editReplyLabel")} submit={t("comments.save")} onCancel={() => setEditingReply(null)}
                  onSubmit={(tx) => { setEditingReply(null); if (tx !== r.text) p.onEditReply?.(r.seq, tx); }} />
              ) : <>
                <span className="fo-cmt-reply-text">{r.text}{r.edits?.length ? <span className="fo-cmt-edited" title={t("comments.editedTip", { count: r.edits.length })}> · {t("comments.edited")}</span> : null}</span>
                {r.mine && p.onEditReply && !p.readOnly && !withdrawn ? (
                  <button type="button" className="fo-iconbtn" aria-label={t("comments.editReply")} data-tip={t("comments.editReply")}
                    onClick={() => { p.onActivate(); setEditingReply(r.seq); }}><Pencil {...I} /></button>
                ) : null}
                {r.edits?.length ? <Earlier first={r.original_text ?? ""} edits={r.edits} instructor={false} /> : null}
              </>}
            </li>
          ))}
        </ol>
      ) : null}
      {p.readOnly || withdrawn ? null : (
        <div className="fo-cmt-actions">
          {c.status === "suggested" ? <>
            <button type="button" className="fo-secondary" onClick={() => p.onAct("keep")}><Check {...I} />{t("comments.keep")}</button>
            <button type="button" className="fo-secondary" onClick={() => p.onAct("dismiss")}><X {...I} />{t("comments.dismiss")}</button>
          </> : null}
          {(c.status === "open" || c.status === "resolved") && !draft ? (
            <button type="button" className="fo-secondary" aria-expanded={replying} onClick={() => { p.onActivate(); setReplying((r) => !r); }}>
              <CornerDownRight {...I} />{t("comments.reply")}</button>
          ) : null}
          {c.status === "open" && !draft ? <button type="button" className="fo-secondary" onClick={() => p.onAct("resolve")}><Check {...I} />{t("comments.resolve")}</button> : null}
          {c.status === "resolved" ? <button type="button" className="fo-secondary" onClick={() => p.onAct("reopen")}><RotateCcw {...I} />{t("comments.reopen")}</button> : null}
          {c.mine && c.source !== "instructor_feedback" && (c.status === "open" || c.status === "resolved") && !editing ? (
            <button type="button" className="fo-iconbtn" aria-label={t("comments.edit")} data-tip={t("comments.edit")} onClick={() => { p.onActivate(); setEditing(true); }}><Pencil {...I} /></button>
          ) : null}
          {c.mine && c.author === "student" ? (
            <button type="button" className="fo-iconbtn" aria-label={t("comments.withdraw")} data-tip={t("comments.withdrawTip")} onClick={() => setConfirm(true)}><Trash2 {...I} /></button>
          ) : null}
        </div>
      )}
      {confirm ? (
        <div className="fo-cmt-confirm" role="alertdialog" aria-label={t("comments.withdrawAsk")}>
          <p>{t("comments.withdrawAsk")}</p>
          <div className="fo-cmt-actions">
            <button type="button" className="fo-secondary" autoFocus onClick={() => { setConfirm(false); p.onWithdraw(); }}><Trash2 {...I} />{t("comments.withdraw")}</button>
            <button type="button" className="fo-secondary" onClick={() => setConfirm(false)}>{t("comments.cancel")}</button>
          </div>
        </div>
      ) : null}
      {replying ? (
        <TextForm label={t("comments.reply")} submit={t("comments.reply")} placeholder={t("comments.replyPlaceholder")} members={p.members} me={p.me}
          onCancel={() => setReplying(false)} onSubmit={(tx, m) => { setReplying(false); p.onReply(tx, m); }} />
      ) : null}
    </article>
  );
}

/** A text box with Submit and Cancel (Ctrl+Enter submits; Esc cancels), and an @ button to
 *  mention a group member. */
export function TextForm({ initial = "", label, submit, placeholder, members, me, onSubmit, onCancel, autoFocus = true }: {
  initial?: string; label: string; submit: string; placeholder?: string | undefined;
  members?: Member[] | undefined; me?: string | null | undefined;
  onSubmit: (text: string, mentions: string[]) => void; onCancel: () => void; autoFocus?: boolean;
}) {
  const t = useT();
  const [text, setText] = useState(initial);
  const [picked, setPicked] = useState<Member[]>([]);
  const [picking, setPicking] = useState(false);
  const box = useRef<HTMLTextAreaElement>(null);
  const others = (members ?? []).filter((m) => m.person_id !== me);
  const send = () => {
    const tx = text.trim();
    if (!tx) return;
    // Only mentions whose name is still in the words count.
    onSubmit(tx, picked.filter((m) => tx.includes(`@${m.display_name}`)).map((m) => m.person_id));
  };
  const mention = (m: Member) => {
    setPicked((p) => (p.some((x) => x.person_id === m.person_id) ? p : [...p, m]));
    setText((tx) => `${tx}${tx && !tx.endsWith(" ") ? " " : ""}@${m.display_name} `);
    setPicking(false);
    box.current?.focus();
  };
  return (
    <form className="fo-cmt-form" onSubmit={(e) => { e.preventDefault(); send(); }}
      onKeyDown={(e) => {
        if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); if (picking) setPicking(false); else onCancel(); }
        if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(); }
      }}>
      <textarea ref={box} aria-label={label} value={text} maxLength={4000} rows={2} placeholder={placeholder} autoFocus={autoFocus}
        onChange={(e) => setText(e.target.value)} />
      <div className="fo-cmt-actions">
        <button type="submit" className="fo-primary" disabled={!text.trim()}>{submit}</button>
        <button type="button" className="fo-secondary" onClick={onCancel}>{t("comments.cancel")}</button>
        {members ? (
          <button type="button" className="fo-iconbtn" aria-label={t("comments.mention")} data-tip={t("comments.mention")} aria-expanded={picking}
            onClick={() => setPicking((x) => !x)}><AtSign {...I} /></button>
        ) : null}
      </div>
      {picking ? (
        others.length ? (
          <ul className="fo-cmt-mention-list" aria-label={t("comments.mention")}>
            {others.map((m) => <li key={m.person_id}><button type="button" className="fo-quiet" onClick={() => mention(m)}>
              <span className="fo-cmt-chip" aria-hidden="true">{initials(m.display_name)}</span>{m.display_name}</button></li>)}
          </ul>
        ) : <p className="fo-muted">{t("comments.noMembers")}</p>
      ) : null}
    </form>
  );
}

/** Writing a new comment: the words it is on, its kind (optional, icon and word), the text and
 *  mentions. Used as a balloon in the margin and as the bar above the page. */
export function CommentComposer({ quote, members, me, onSubmit, onCancel, bar }: {
  quote: string; members?: Member[] | undefined; me?: string | null | undefined; bar?: boolean;
  onSubmit: (text: string, kind: CommentKind | null, mentions: string[]) => void; onCancel: () => void;
}) {
  const t = useT();
  const [kind, setKind] = useState<CommentKind | null>(null);
  const groupId = useId();
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => { root.current?.querySelector("textarea")?.focus(); }, []);
  return (
    <div ref={root} className={bar ? "fo-cmt-compose fo-findbar" : "fo-cmt fo-cmt-compose"} role="group" aria-label={t("comments.newOn", { quote: quote.length > 40 ? `${quote.slice(0, 40)}…` : quote })}>
      <span className="fo-muted fo-cmt-on">{t("comments.on", { quote: quote.trim().length > 40 ? `${quote.trim().slice(0, 40).trimEnd()}…` : quote.trim() })}</span>
      <div className="fo-cmt-kinds" role="group" aria-labelledby={groupId}>
        <span id={groupId} className="fo-muted">{t("comments.kindLabel")}</span>
        {KINDS.map((k) => {
          const Icon = KIND_ICON[k];
          return (
            <button key={k} type="button" aria-pressed={kind === k} className="fo-cmt-kindbtn" data-kind={k}
              onClick={() => setKind(kind === k ? null : k)}><Icon {...I} />{kindLabel(k)}</button>
          );
        })}
      </div>
      <TextForm label={t("comments.newLabel")} submit={t("comments.add")} placeholder={t("comments.placeholder")} members={members} me={me}
        autoFocus={false} onCancel={onCancel} onSubmit={(tx, m) => onSubmit(tx, kind, m)} />
    </div>
  );
}

/** The earlier words of an edited comment or reply, oldest first: never lost (ADR-0073). */
function Earlier({ first, edits, instructor }: { first: string; edits: { seq: number; text: string; at: number }[]; instructor: boolean }) {
  const t = useT();
  // The words before each edit: the first words, then every edit but the last (which is shown).
  const before = [first, ...edits.slice(0, -1).map((e) => e.text)];
  return (
    <details className="fo-cmt-earlier">
      <summary>{t("comments.earlierWords", { count: before.length })}</summary>
      {instructor ? <p className="fo-muted">{t("comments.earlierInstructor")}</p> : null}
      <ol>
        {before.map((w, i) => <li key={i}><span className="fo-cmt-when">{i === 0 ? t("comments.firstWords") : when(edits[i - 1]!.at)}</span> {w}</li>)}
      </ol>
    </details>
  );
}

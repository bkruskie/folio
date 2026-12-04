// Replay (ADR-0069): play or scrub the paper's history version by version, with markers for what
// happened in between (research, AI sessions, hand-offs, checkpoints, code runs, key changes and
// breaks). Pause on any version to see it beside the final paper, passage by passage; click a
// passage of the final paper to see its story (who wrote it, sources and evidence behind it, AI
// suggestions and what happened to them). Space plays or pauses, the arrows step, Home and End
// jump; every step is announced; with reduced motion the replay steps without animating.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Bot, ChevronLeft, ChevronRight, ChevronsLeft, ChevronsRight, FlaskConical, KeyRound, Pause, Play, Search, Send, ShieldAlert, Stamp } from "lucide-react";
import type { DocumentSummary } from "../../contracts/DocumentSummary";
import type { MarkerKind } from "../../contracts/MarkerKind";
import type { ReplayMarker } from "../../contracts/ReplayMarker";
import type { ReplayTimeline } from "../../contracts/ReplayTimeline";
import type { DocumentsApi } from "../../data/documents.ts";
import type { GroupworkApi } from "../../data/groupwork.ts";
import type { Comparison } from "../../data/review.ts";
import { failureText } from "../../data/transport.ts";
import { Button, Dialog } from "../../components/index.tsx";
import { announce } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { Pieces } from "../paper/ComparePanel.tsx";
import { motion } from "../../motion/manager.ts";
import { formatDate, t, useT } from "../../i18n/index.ts";
import { PassageStoryView } from "./PassageStory.tsx";
import "./groupwork.css";

/** How long each version stays on screen while playing. */
export const STEP_MS = 1400;

const MARKER_ICON: Record<MarkerKind, typeof Bot> = { research: Search, ai: Bot, handoff: Send, checkpoint: Stamp, code_run: FlaskConical, key: KeyRound };
const MARKER_WORD: Record<MarkerKind, string> = {
  get research() { return t("replay.m.research"); }, get ai() { return t("replay.m.ai"); }, get handoff() { return t("replay.m.handoff"); },
  get checkpoint() { return t("replay.m.checkpoint"); }, get code_run() { return t("replay.m.code"); }, get key() { return t("replay.m.key"); },
};

function when(ms: number): string {
  return formatDate(new Date(ms), { year: "numeric", month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
}

/** Markers that happened after version `i` was saved and before the next (index into versions). */
export function markersAt(tl: ReplayTimeline, i: number): ReplayMarker[] {
  const rev = tl.versions[i]?.revision ?? 0;
  const first = i === 0;
  return tl.markers.filter((m) => m.after_revision === rev || (first && m.after_revision === 0));
}

/** The words announced for a step. */
export function stepWords(tl: ReplayTimeline, i: number): string {
  const v = tl.versions[i];
  if (!v) return "";
  const ms = markersAt(tl, i);
  const kinds = [...new Set(ms.map((m) => m.kind))].map((k) => `${MARKER_WORD[k]} (${ms.filter((m) => m.kind === k).length})`).join(", ");
  return [
    t("replay.step", { n: i + 1, count: tl.versions.length, when: when(v.at), words: v.words }),
    v.by ? t("replay.savedBy", { by: v.by }) : "",
    kinds ? t("replay.then", { kinds }) : "",
  ].filter(Boolean).join(" ");
}

export function Replay({ api, documents, review, onClose, onProblem }: {
  api: GroupworkApi; documents: DocumentsApi; review: boolean; onClose: () => void; onProblem: (tx: string) => void;
}) {
  const t = useT();
  const [docs, setDocs] = useState<DocumentSummary[]>([]);
  const [docId, setDocId] = useState<string | null>(null);
  const [tl, setTl] = useState<ReplayTimeline | null>(null);
  const [i, setI] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [cmp, setCmp] = useState<Comparison | null>(null);
  const [story, setStory] = useState<string | null>(null);
  const pane = useRef<HTMLDivElement>(null);

  useEffect(() => {
    documents.list().then((d) => { setDocs(d); setDocId((x) => x ?? d[0]?.id ?? null); }, (e) => onProblem(failureText(e)));
  }, [documents, onProblem]);
  useEffect(() => {
    if (!docId) return;
    let live = true;
    setTl(null); setPlaying(false); setStory(null);
    api.timeline(docId).then((x) => { if (!live) return; setTl(x); setI(Math.max(0, x.versions.length - 1)); }, (e) => onProblem(failureText(e)));
    return () => { live = false; };
  }, [api, docId, onProblem]);
  const last = tl ? tl.versions.length - 1 : 0;
  const final = tl?.versions[last]?.revision ?? null;
  const at = tl?.versions[i]?.revision ?? null;
  // The version beside the final one (rebuilt and compared by the core).
  useEffect(() => {
    if (!docId || at == null || final == null) return;
    let live = true;
    documents.compare(docId, at, final).then((c) => {
      if (!live) return;
      setCmp(c);
      // Under reduced or no motion the manager does nothing: the replay steps, it never slides.
      if (pane.current) motion.play(pane.current, "content.appear");
    }, (e) => { if (live) onProblem(failureText(e)); });
    return () => { live = false; };
  }, [documents, docId, at, final, onProblem]);
  // Each step is said once.
  useEffect(() => { if (tl && tl.versions.length) announce(stepWords(tl, i)); }, [tl, i]);
  // Playing steps forward until the final version.
  useEffect(() => {
    if (!playing || !tl) return;
    if (i >= last) { setPlaying(false); return; }
    const id = setTimeout(() => setI((x) => Math.min(last, x + 1)), STEP_MS);
    return () => clearTimeout(id);
  }, [playing, i, last, tl]);
  const go = useCallback((n: number) => { setPlaying(false); setI(Math.max(0, Math.min(last, n))); }, [last]);
  const toggle = useCallback(() => {
    if (!tl || tl.versions.length < 2) return;
    setPlaying((p) => { if (!p && i >= last) setI(0); return !p; });
  }, [tl, i, last]);
  const onKey = (e: React.KeyboardEvent) => {
    const tag = (e.target as HTMLElement).tagName;
    if (tag === "TEXTAREA" || tag === "SELECT" || (tag === "INPUT" && (e.target as HTMLInputElement).type !== "range")) return;
    if (e.key === " " && tag !== "BUTTON") { e.preventDefault(); toggle(); }
    else if (e.key === "ArrowRight" && tag !== "INPUT") { e.preventDefault(); go(i + 1); }
    else if (e.key === "ArrowLeft" && tag !== "INPUT") { e.preventDefault(); go(i - 1); }
    else if (e.key === "Home" && tag !== "INPUT") { e.preventDefault(); go(0); }
    else if (e.key === "End" && tag !== "INPUT") { e.preventDefault(); go(last); }
  };
  const here = useMemo(() => (tl ? markersAt(tl, i) : []), [tl, i]);
  const passages = cmp?.passages ?? [];
  const v = tl?.versions[i];

  return (
    <Dialog title={t("replay.title")} isOpen onClose={onClose} actions={<Button onPress={onClose}>{t("people.close")}</Button>}>
      <div className="fo-replay" onKeyDown={onKey}>
        <p className="fo-gw-lead">{review ? t("replay.leadReview") : t("replay.lead")}{" "}<InfoTip title={t("replay.title")} text={t("replay.tip")} anchor="replay" /></p>
        {docs.length > 1 ? (
          <div className="fo-people-row">
            <label htmlFor="fo-replay-doc" className="fo-muted">{t("replay.paper")}</label>
            <select id="fo-replay-doc" value={docId ?? ""} onChange={(e) => setDocId(e.target.value)}>
              {docs.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
            </select>
          </div>
        ) : null}
        {!tl ? <p className="fo-muted" role="status">{t("people.readingTheRecord")}</p> : !tl.versions.length ? (
          <p className="fo-gw-empty"><Play size={16} aria-hidden="true" />{t("replay.none")}</p>
        ) : <>
          {tl.key_breaks.map((b) => <p key={b.id} className="fo-gw-break" role="note"><ShieldAlert size={16} aria-hidden="true" /><span>{b.words}</span></p>)}
          <div className="fo-replay-controls" role="group" aria-label={t("replay.controls")}>
            <button type="button" className="fo-iconbtn" aria-label={t("replay.first")} data-tip={t("replay.firstTip")} disabled={i === 0} onClick={() => go(0)}><ChevronsLeft size={16} aria-hidden="true" /></button>
            <button type="button" className="fo-iconbtn" aria-label={t("replay.back")} data-tip={t("replay.backTip")} disabled={i === 0} onClick={() => go(i - 1)}><ChevronLeft size={16} aria-hidden="true" /></button>
            <button type="button" className="fo-primary fo-replay-play" aria-pressed={playing} disabled={tl.versions.length < 2} onClick={toggle} data-tip={t("replay.playTip")}>
              {playing ? <Pause size={16} aria-hidden="true" /> : <Play size={16} aria-hidden="true" />}{playing ? t("replay.pause") : t("replay.play")}</button>
            <button type="button" className="fo-iconbtn" aria-label={t("replay.next")} data-tip={t("replay.nextTip")} disabled={i >= last} onClick={() => go(i + 1)}><ChevronRight size={16} aria-hidden="true" /></button>
            <button type="button" className="fo-iconbtn" aria-label={t("replay.last")} data-tip={t("replay.lastTip")} disabled={i >= last} onClick={() => go(last)}><ChevronsRight size={16} aria-hidden="true" /></button>
            <label htmlFor="fo-replay-scrub" className="fo-sr-only">{t("replay.scrub")}</label>
            <input id="fo-replay-scrub" type="range" min={0} max={last} step={1} value={i} className="fo-replay-scrub"
              aria-valuetext={t("replay.valueText", { n: i + 1, count: tl.versions.length, when: v ? when(v.at) : "" })}
              onChange={(e) => go(Number(e.target.value))} />
            <span className="fo-muted fo-replay-pos">{t("replay.pos", { n: i + 1, count: tl.versions.length })}</span>
          </div>
          <ol className="fo-replay-track" aria-label={t("replay.track")}>
            {tl.versions.map((x, k) => {
              const ms = markersAt(tl, k);
              const kinds = [...new Set(ms.map((m) => m.kind))];
              return (
                <li key={x.revision} data-current={k === i ? "" : undefined}>
                  <button type="button" className="fo-replay-tick" aria-current={k === i ? "step" : undefined} onClick={() => go(k)}
                    aria-label={t("replay.tickLabel", { n: k + 1, when: when(x.at), marks: kinds.map((kk) => MARKER_WORD[kk]).join(", ") || t("replay.noMarks") })}>
                    <span className="fo-replay-dot" aria-hidden="true" />
                    {kinds.map((kk) => { const I = MARKER_ICON[kk]; return <I key={kk} size={12} aria-hidden="true" data-kind={kk} />; })}
                  </button>
                </li>
              );
            })}
          </ol>
          <div className="fo-replay-now">
            <strong>{t("replay.version", { n: i + 1, revision: v?.revision ?? 0 })}</strong>
            <span className="fo-muted">{v ? `${when(v.at)} · ${t("replay.words", { count: v.words })}${v.by ? ` · ${t("replay.savedBy", { by: v.by })}` : ""}` : ""}</span>
          </div>
          {here.length ? (
            <ul className="fo-replay-marks" aria-label={t("replay.between")}>
              {here.map((m, k) => { const I = MARKER_ICON[m.kind]; return (
                <li key={`${m.event_type}-${m.at}-${k}`} data-kind={m.kind}><I size={14} aria-hidden="true" /><span>{MARKER_WORD[m.kind]}{m.label ? `: ${m.label}` : ""}</span><span className="fo-muted">{m.by} · {when(m.at)}</span></li>
              ); })}
            </ul>
          ) : null}
          <div className="fo-replay-sides" ref={pane}>
            <section aria-labelledby="fo-replay-then"><h3 id="fo-replay-then">{t("replay.thisVersion", { n: i + 1 })}</h3>
              {passages.filter((p) => p.old_text != null).map((p) => (
                <p key={`o-${p.segment_id}`} className="fo-replay-p" data-status={p.status}><Pieces pieces={p.pieces} side="old" /></p>
              ))}
              {!passages.some((p) => p.old_text != null) ? <p className="fo-muted">{t("replay.emptyVersion")}</p> : null}
            </section>
            <section aria-labelledby="fo-replay-final"><h3 id="fo-replay-final">{t("replay.final")}</h3>
              <p className="fo-muted">{t("replay.clickPassage")}</p>
              {passages.filter((p) => p.new_text != null).map((p) => (
                <button key={`n-${p.segment_id}`} type="button" className="fo-replay-p fo-replay-pbtn" data-status={p.status} aria-pressed={story === p.segment_id}
                  aria-label={t("replay.passageLabel", { status: p.status === "same" ? t("replay.same") : p.status === "inserted" ? t("replay.added") : t("replay.changed"), text: (p.new_text ?? "").slice(0, 80) })}
                  onClick={() => setStory(story === p.segment_id ? null : p.segment_id)}><Pieces pieces={p.pieces} side="new" /></button>
              ))}
            </section>
          </div>
          {story && docId ? <PassageStoryView api={api} documentId={docId} segmentId={story} onClose={() => setStory(null)} onProblem={onProblem} /> : null}
        </>}
      </div>
    </Dialog>
  );
}

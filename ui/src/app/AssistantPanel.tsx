// The assistant, in the right panel. Every answer shown here is the core's checked record of
// it: each statement keeps the model's label, the passages it rests on, and what Folio found when
// it checked them. Suggestions change nothing until the student accepts them.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { AiMessageView } from "../contracts/AiMessageView";
import type { AiSessionView } from "../contracts/AiSessionView";
import type { AssetSummary } from "../contracts/AssetSummary";
import type { AssistMode } from "../contracts/AssistMode";
import type { CheckedAnswer } from "../contracts/CheckedAnswer";
import type { Passage } from "../contracts/Passage";
import type { SuggestionView } from "../contracts/SuggestionView";
import { BACKEND_WORD, LABELS, MODES, usageText, whyText, type AssistantApi } from "../data/assistant.ts";
import { Arriving, Findings, LearningQuestions, RetrievalFooter, Stopped, outcomeOf } from "./AssistantParts.tsx";
import { useConceptStore } from "./learning/conceptStore.ts";
import { namedConcepts } from "./learning/terms.ts";
import { failureText } from "../data/transport.ts";
import { ModelsPanel } from "./ModelsPanel.tsx";
import { keptWords, usePaperTarget } from "./paper/paperTarget.ts";
import { askRequests } from "./learning/bus.ts";

export interface AssistantPanelProps {
  api: AssistantApi;
  projectId: string;
  assets: AssetSummary[];
  /** Open a source in the reader (from a passage reference). */
  onOpenSource?: ((assetId: string) => void) | undefined;
}

const open = (s: AiSessionView) => s.ended_at == null && s.deleted_at == null;

export function AssistantPanel({ api, projectId, assets, onOpenSource }: AssistantPanelProps) {
  const [mode, setMode] = useState<AssistMode>("research");
  const [sessions, setSessions] = useState<AiSessionView[]>([]);
  const [suggestions, setSuggestions] = useState<SuggestionView[]>([]);
  const [question, setQuestion] = useState("");
  const [scope, setScope] = useState("");
  const [busy, setBusy] = useState(false);
  /** The question being answered now, its session, and what has arrived of the answer. */
  const [pending, setPending] = useState<{ question: string; sessionId: string | null; raw: string } | null>(null);
  const [instructions, setInstructions] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [showModels, setShowModels] = useState(false);
  const [confirmDelete, setConfirmDelete] = useState(false);

  // Something elsewhere (Learning) asks to discuss a question: choose its mode and type it in.
  useEffect(() => {
    const take = (r: { mode: AssistMode; question: string }) => {
      askRequests.take(); setMode(r.mode); setQuestion(r.question);
      setTimeout(() => document.getElementById("fo-ask")?.focus(), 0);
    };
    const first = askRequests.take();
    if (first) take(first);
    return askRequests.on(take);
  }, []);

  const load = useCallback(async () => {
    try {
      const [s, g] = await Promise.all([api.sessions(), api.suggestions()]);
      setSessions(s);
      setSuggestions(g);
    } catch (e) { setProblem(failureText(e)); }
  }, [api]);

  useEffect(() => {
    void load();
    const sub = api.watch(() => void load());
    return () => sub();
  }, [api, load]);

  const current = useMemo(
    () => [...sessions].reverse().find((s) => s.mode === mode && open(s)) ?? null,
    [sessions, mode],
  );

  const review = mode === "review";
  const ask = async () => {
    const q = question.trim() || (review ? "Review my paper against the assignment and my evidence." : "");
    if (!q || busy) return;
    setBusy(true);
    setProblem(null);
    setPending({ question: q, sessionId: null, raw: "" });
    try {
      const s = current ?? (await api.start(projectId, mode));
      setPending((p) => (p ? { ...p, sessionId: s.id } : p));
      const extra = review ? { instructions: instructions.trim() } : undefined;
      await api.ask(projectId, s.id, q, scope ? [scope] : [], extra,
        (t) => setPending((p) => (p ? { ...p, raw: p.raw + t } : p)));
      setQuestion("");
      await load();
    } catch (e) { setProblem(failureText(e)); }
    finally { setBusy(false); setPending(null); }
  };
  const stop = () => {
    const sid = pending?.sessionId;
    if (!sid) return;
    api.stop(projectId, sid).catch((e) => setProblem(failureText(e)));
  };

  // Review findings become comments the assistant proposes; the student keeps or dismisses them
  // in the paper's Comments panel.
  const proposeComments = async (sessionId: string, messageId: string, ix: number[]): Promise<string> => {
    try {
      const r = await api.reviewComments(projectId, sessionId, messageId, ix);
      const n = r.proposed.length;
      const head = n ? `${n === 1 ? "1 comment" : `${n} comments`} suggested on your paper. Keep or dismiss ${n === 1 ? "it" : "them"} in the paper's Comments panel.` : "No comment was suggested.";
      return r.refused.length ? `${head} ${r.refused.map((x) => x.reason).join(" ")}` : head;
    } catch (e) { return failureText(e); }
  };

  // A statement that draws on passages of two or more sources can become a suggested connection,
  // which the student accepts or rejects in Learning.
  // A statement naming two or more of the student's concepts can become suggested links between
  // them (ADR-0062), accepted or rejected in Learning or on the knowledge map.
  const proposeConceptLinks = async (sessionId: string, messageId: string, ix: number): Promise<string> => {
    try {
      const r = await api.proposeConceptLinks!(projectId, sessionId, messageId, [ix]);
      const n = r.proposed.reduce((k, p) => k + (p.suggested?.length ?? 0), 0);
      return n ? `${n === 1 ? "1 link" : `${n} links`} between your concepts suggested. Accept or reject ${n === 1 ? "it" : "them"} on the knowledge map or in Learning.` : r.refused.map((x) => x.reason).join(" ");
    } catch (e) { return failureText(e); }
  };
  const proposeConnection = async (sessionId: string, messageId: string, ix: number): Promise<string> => {
    try {
      const r = await api.proposeConnections!(projectId, sessionId, messageId, [ix]);
      return r.proposed.length ? "Suggested as a connection. Accept or reject it in Project insights › Learning." : r.refused.map((x) => x.reason).join(" ");
    } catch (e) { return failureText(e); }
  };

  const act = async (f: () => Promise<unknown>) => {
    setProblem(null);
    try { await f(); await load(); } catch (e) { setProblem(failureText(e)); }
  };

  if (showModels) return <ModelsPanel api={api} onClose={() => setShowModels(false)} />;

  // Learning and Review never make suggestions; nothing is offered to accept there.
  const suggesting = mode !== "learning" && mode !== "review";
  const mine = current && suggesting ? suggestions.filter((g) => g.session_id === current.id) : [];
  const pairs = current ? exchanges(current.messages) : [];
  const last = pairs.length ? pairs[pairs.length - 1]!.reply : null;

  return (
    <section className="fo-assist" aria-label="Assistant">
      <div className="fo-assist-head">
        <span className="fo-label">Assistant</span>
        <button className="fo-link" onClick={() => setShowModels(true)}>Models</button>
      </div>
      <div role="tablist" aria-label="Mode" className="fo-modes">
        {MODES.map((m) => (
          <button key={m.mode} role="tab" aria-selected={m.mode === mode} title={m.hint} className="fo-mode" onClick={() => { setMode(m.mode); setConfirmDelete(false); }}>
            {m.label}
          </button>
        ))}
      </div>
      <p className="fo-muted fo-assist-hint">{MODES.find((m) => m.mode === mode)!.hint}. Answers come only from your sources and are checked by Folio.</p>
      {review ? <p className="fo-muted fo-assist-hint">Review reads your most recently saved paper, as saved.</p> : null}

      {problem ? <div className="fo-assist-problem" role="alert">{problem}</div> : null}

      <ol className="fo-thread" aria-label="Conversation">
        {pairs.map(({ asked, reply }) => (
          <li key={asked.id} className="fo-turn">
            <div className="fo-asked">{asked.content ?? "(deleted)"}</div>
            {reply ? <Reply msg={reply} onOpenSource={onOpenSource} sessionId={current?.id}
              onConceptLinks={current && api.proposeConceptLinks && open(current) ? (ix) => proposeConceptLinks(current.id, reply.id, ix) : undefined}
              onComment={current && reply.paper ? (ix) => proposeComments(current.id, reply.id, ix) : undefined}
              onConnect={current && api.proposeConnections && open(current) ? (ix) => proposeConnection(current.id, reply.id, ix) : undefined} /> : null}
          </li>
        ))}
        {pending ? (
          <li className="fo-turn">
            <div className="fo-asked">{pending.question}</div>
            <Arriving raw={pending.raw} streams={api.streams} onStop={stop} />
          </li>
        ) : null}
      </ol>

      {mine.filter((g) => g.state !== "rejected" && g.state !== "incorporated").map((g) => (
        <Suggestion key={g.id} s={g} onStep={(to, extra) => act(() => api.step(projectId, g, to, extra))} />
      ))}

      <form className="fo-composer" onSubmit={(e) => { e.preventDefault(); void ask(); }}>
        <label htmlFor="fo-ask" className="fo-sr">Ask about your sources</label>
        <textarea id="fo-ask" rows={3} value={question} maxLength={4000} placeholder={review ? "What should the review look at? (optional)" : "Ask about your sources…"}
          onChange={(e) => setQuestion(e.target.value)}
          onKeyDown={(e) => { if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void ask(); } }} />
        {review ? (
          <div className="fo-review-input">
            <label htmlFor="fo-instructions" className="fo-muted">Other instructions for this question only (optional). Left empty, Review uses your Project details.</label>
            <textarea id="fo-instructions" rows={3} maxLength={8000} value={instructions} onChange={(e) => setInstructions(e.target.value)} />
          </div>
        ) : null}
        <div className="fo-composer-row">
          <label className="fo-muted" htmlFor="fo-scope">Search</label>
          <select id="fo-scope" value={scope} onChange={(e) => setScope(e.target.value)}>
            <option value="">All sources</option>
            {assets.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
          </select>
          <span className="fo-grow" />
          {busy && pending?.sessionId ? <button type="button" className="fo-secondary" onClick={stop}>Stop</button> : null}
          <button type="submit" className="fo-primary" disabled={(!question.trim() && !review) || busy}>{busy ? "Asking…" : review ? "Review my paper" : "Ask"}</button>
        </div>
      </form>

      <footer className="fo-assist-foot" data-testid="assist-footer">
        {current ? (
          <>
            <span>{current.model.model} · {BACKEND_WORD[current.model.backend]}</span>
            <span>{last?.usage ? usageText(last.usage) : usageText({ prompt_tokens: null, completion_tokens: null })}</span>
            <span className="fo-grow" />
            <button className="fo-link" onClick={() => void act(() => api.end(projectId, current))}>New session</button>
            {confirmDelete ? (
              <button className="fo-link fo-danger-link" onClick={() => { setConfirmDelete(false); void act(() => api.remove(projectId, current)); }}>
                Delete its contents for good
              </button>
            ) : (
              <button className="fo-link" onClick={() => setConfirmDelete(true)}>Delete session…</button>
            )}
          </>
        ) : <span>No session yet. Asking starts one with the model assigned in Models.</span>}
      </footer>
    </section>
  );
}

/** Messages as question-and-answer pairs, in order. */
function exchanges(messages: AiMessageView[]): { asked: AiMessageView; reply: AiMessageView | null }[] {
  const out: { asked: AiMessageView; reply: AiMessageView | null }[] = [];
  for (const m of messages) {
    if (m.role === "student") out.push({ asked: m, reply: null });
    else if (out.length) out[out.length - 1]!.reply = m;
  }
  return out;
}

function Reply({ msg, onOpenSource, onComment, onConnect, onConceptLinks, sessionId }: {
  msg: AiMessageView;
  /** The session the answer belongs to: selecting a term in it can mark a concept met here. */
  sessionId?: string | undefined;
  onConceptLinks?: ((index: number) => Promise<string>) | undefined;
  onOpenSource?: ((assetId: string) => void) | undefined;
  onComment?: ((indices: number[]) => Promise<string>) | undefined;
  onConnect?: ((index: number) => Promise<string>) | undefined;
}) {
  const [shown, setShown] = useState<number | null>(null);
  const [connected, setConnected] = useState<Record<number, string>>({});
  const [linked, setLinked] = useState<Record<number, string>>({});
  const { concepts } = useConceptStore();
  const terms = concepts.map((c) => ({ id: c.id, term: c.term }));
  if (msg.content == null) return <div className="fo-muted">Deleted. The record keeps only that this exchange happened.</div>;
  if (outcomeOf(msg.outcome) === "cancelled") return <><Stopped content={msg.content} /><RetrievalFooter note={msg.retrieval} /></>;
  if (msg.error) return <div className="fo-assist-problem">The model did not answer: {msg.error}</div>;
  const a: CheckedAnswer | null = msg.answer;
  if (!a || a.unreadable) {
    return (
      <div className="fo-answer">
        <div className="fo-notfound">Folio could not read this answer in the required form, so nothing in it is shown as checked.</div>
        <details><summary className="fo-muted">What the model wrote</summary><pre className="fo-raw">{msg.content}</pre></details>
        <RetrievalFooter note={msg.retrieval} />
      </div>
    );
  }
  const passage = shown == null ? null : msg.context.find((p) => p.n === shown) ?? null;
  const toggle = (n: number) => setShown(shown === n ? null : n);
  const isReview = msg.paper != null || (a.findings?.length ?? 0) > 0;
  return (
    <div className="fo-answer" data-ai-message={msg.id} data-ai-session={sessionId}>
      {isReview ? (
        <Findings findings={a.findings ?? []} paper={msg.paper} onShowPassage={toggle} shown={shown} onComment={onComment} />
      ) : (
        <>
          {a.not_found ? <div className="fo-notfound" role="note">Not found in your sources.</div> : null}
          <ul className="fo-statements">
            {a.statements.map((s, i) => (
              <li key={i} className="fo-statement" data-supported={s.supported}>
                <div>{s.text}</div>
                {s.quote ? <div className="fo-quote">“{s.quote}”</div> : null}
                <div className="fo-ev-meta">
                  <span className="fo-tag" data-tone={LABELS[s.label].tone}>{LABELS[s.label].word}</span>
                  {s.quote_found === true ? <span className="fo-tag" data-tone="ok">Quote found word for word</span> : null}
                  {s.quote_found === false ? <span className="fo-tag" data-tone="danger">Quote not in the cited passage</span> : null}
                  {!s.supported ? <span className="fo-tag" data-tone="warn">Not supported by your sources</span> : null}
                  {s.passages.map((n) => (
                    <button key={n} className="fo-passref" aria-pressed={shown === n} aria-label={`Passage ${n}`} onClick={() => toggle(n)}>[{n}]</button>
                  ))}
                </div>
                {s.problems.length ? <ul className="fo-gaps">{s.problems.map((p) => <li key={p}>{p}</li>)}</ul> : null}
                {onConnect && new Set(s.passages.map((n) => msg.context.find((p) => p.n === n)?.asset_id).filter(Boolean)).size >= 2 ? (
                  connected[i] ? <div className="fo-muted" role="status">{connected[i]}</div>
                    : <button className="fo-link" onClick={() => void onConnect(i).then((t) => setConnected((c) => ({ ...c, [i]: t })))}>Suggest as a connection between these sources</button>
                ) : null}
                {onConceptLinks && namedConcepts(s.text, terms).length >= 2 ? (
                  linked[i] ? <div className="fo-muted" role="status">{linked[i]}</div>
                    : <button className="fo-link" onClick={() => void onConceptLinks(i).then((t) => setLinked((c) => ({ ...c, [i]: t })))}>
                      Suggest links between your concepts named here ({namedConcepts(s.text, terms).map((id) => concepts.find((c) => c.id === id)?.term).join(", ")})</button>
                ) : null}
              </li>
            ))}
          </ul>
          <LearningQuestions questions={a.questions ?? []} />
        </>
      )}
      {passage ? <PassageCard p={passage} onOpenSource={onOpenSource} /> : null}
      <RetrievalFooter note={msg.retrieval} />
    </div>
  );
}

function PassageCard({ p, onOpenSource }: { p: Passage; onOpenSource?: ((assetId: string) => void) | undefined }) {
  const place = p.locator.page != null ? `page ${p.locator.page}` : p.locator.line_start === p.locator.line_end ? `line ${p.locator.line_start}` : `lines ${p.locator.line_start}–${p.locator.line_end}`;
  return (
    <figure className="fo-passage" aria-label={`Passage ${p.n}`}>
      <blockquote>{p.text}</blockquote>
      <figcaption className="fo-muted">
        [{p.n}] {p.asset_name}, {place}
        {p.why ? <> · {whyText(p.why)}</> : null}
        {onOpenSource ? <> · <button className="fo-link" onClick={() => onOpenSource(p.asset_id)}>Open source</button></> : null}
      </figcaption>
    </figure>
  );
}

const STATE_WORD: Record<SuggestionView["state"], string> = {
  generated: "New", viewed: "Suggested", accepted: "Accepted", partially_accepted: "Partly accepted",
  modified: "Accepted, your edit", rejected: "Rejected", incorporated: "In your paper",
};

function Suggestion({ s, onStep }: {
  s: SuggestionView;
  onStep: (to: "viewed" | "accepted" | "partially_accepted" | "modified" | "rejected" | "incorporated", extra?: { span?: [number, number]; text?: string }) => Promise<void>;
}) {
  const box = useRef<HTMLTextAreaElement>(null);
  const [picking, setPicking] = useState(false);
  const marked = useRef(false);
  useEffect(() => {
    // Seeing it is a step of its own in the record.
    if (s.state === "generated" && !marked.current) { marked.current = true; void onStep("viewed"); }
  }, [s.state, onStep]);
  if (s.text == null) return null;
  const text = s.text;
  const keepSelected = () => {
    const el = box.current;
    if (!el || el.selectionStart === el.selectionEnd) return;
    // The core counts characters, not UTF-16 units.
    const a = Array.from(text.slice(0, el.selectionStart)).length;
    const b = Array.from(text.slice(0, el.selectionEnd)).length;
    setPicking(false);
    void onStep("partially_accepted", { span: [a, b] });
  };
  const decided = s.state !== "generated" && s.state !== "viewed";
  const kept = s.state === "accepted" || s.state === "partially_accepted" || s.state === "modified";
  return (
    <section className="fo-suggestion" aria-label="Suggestion">
      <div className="fo-ev-meta"><span className="fo-tag" data-tone="info">Suggestion · {STATE_WORD[s.state]}</span></div>
      <textarea ref={box} readOnly aria-label="Suggested wording" value={text} rows={Math.min(6, 1 + Math.ceil(text.length / 48))} />
      {s.accepted_span ? <div className="fo-muted">You kept: “{Array.from(text).slice(s.accepted_span[0], s.accepted_span[1]).join("")}”</div> : null}
      {!decided ? (
        picking ? (
          <div className="fo-composer-row">
            <span className="fo-muted">Select the words to keep, then</span>
            <button className="fo-primary" onClick={keepSelected}>Keep the selected part</button>
            <button className="fo-link" onClick={() => setPicking(false)}>Cancel</button>
          </div>
        ) : (
          <div className="fo-composer-row">
            <button className="fo-primary" onClick={() => void onStep("accepted")}>Accept</button>
            <button className="fo-secondary" onClick={() => { setPicking(true); box.current?.focus(); }}>Accept part</button>
            <button className="fo-secondary" onClick={() => void onStep("rejected")}>Reject</button>
          </div>
        )
      ) : null}
      {kept ? <InsertIntoPaper s={s} /> : null}
    </section>
  );
}

/** Put the words the student kept into the open paper, at the cursor, as a new paragraph. The
 *  paper declares them as inserted from this suggestion; the core records the suggestion as
 *  incorporated, with the paragraph's id, when that save is accepted. */
function InsertIntoPaper({ s }: { s: SuggestionView }) {
  const paper = usePaperTarget();
  const [done, setDone] = useState<string | null>(null);
  const words = keptWords(s);
  if (!words) return null;
  if (done) return <p className="fo-muted" role="status">{done}</p>;
  return (
    <div className="fo-composer-row">
      <button className="fo-primary" disabled={!paper}
        onClick={() => {
          if (!paper) return;
          const ids = paper.insert(words, s.id);
          setDone(ids.length
            ? `Inserted into “${paper.name}” after the paragraph with your cursor. The paper records where these words came from when it saves.`
            : "There was nothing to insert.");
        }}>
        Insert into paper
      </button>
      {!paper ? <span className="fo-muted">Open your paper in the Paper tab to insert these words.</span> : null}
    </div>
  );
}

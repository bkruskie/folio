// Search everything in the project (ADR-0063): one box, results grouped by kind (the student's
// own material first), each opening exactly where it was found. Filters narrow by kind, source,
// person and date; earlier versions of the paper only when asked. AI conversations are always
// labelled as AI. The number of results is announced to screen readers; arrow keys move from the
// box through the results.
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { Dialog as AriaDialog, Heading, Modal, ModalOverlay } from "react-aria-components";
import { Bot, Search, X } from "lucide-react";
import type { AssetSummary } from "../../contracts/AssetSummary";
import type { FindHit } from "../../contracts/FindHit";
import type { FindKind } from "../../contracts/FindKind";
import type { FindQuery } from "../../contracts/FindQuery";
import type { FindResults } from "../../contracts/FindResults";
import { snippetParts, type SearchApi } from "../../data/search.ts";
import { failureText } from "../../data/transport.ts";
import { announce, Badge } from "../../components/guide.tsx";
import "./search.css";

export const KIND_LABEL: Record<FindKind, string> = {
  paper: "Your paper", note: "Your notes", highlight: "Your highlights", evidence: "Evidence and quotations",
  claim: "Claims", comment: "Comments", concept: "Concepts", question: "Questions", learning: "Learning entries",
  source_text: "Source text", source: "Source details", capture: "Captured web pages",
  ai: "AI conversations", code: "Code runs", paper_version: "Earlier versions of your paper",
};

export function Snippet({ text }: { text: string }) {
  return <>{snippetParts(text).map((p, i) => (p.match ? <mark key={i} className="fo-find-mark">{p.text}</mark> : <span key={i}>{p.text}</span>))}</>;
}

function place(h: FindHit): string {
  const bits: string[] = [];
  if (h.place.page != null) bits.push(`page ${h.place.page}`);
  if (h.place.revision != null) bits.push(`version ${h.place.revision}`);
  if (h.at != null) bits.push(new Date(h.at).toLocaleDateString());
  return bits.join(" · ");
}

const dayMs = (d: string) => (d ? new Date(`${d}T00:00:00`).getTime() : undefined);

export function SearchPanel({ api, open, onClose, onOpen, assets }: {
  api: SearchApi; open: boolean; onClose: () => void; onOpen: (h: FindHit) => void; assets: AssetSummary[];
}) {
  const [text, setText] = useState("");
  const [kind, setKind] = useState<FindKind | "">("");
  const [source, setSource] = useState("");
  const [person, setPerson] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [versions, setVersions] = useState(false);
  const [people, setPeople] = useState<{ id: string; name: string }[]>([]);
  const [results, setResults] = useState<FindResults | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const resultsRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const hintId = useId();
  const filtersId = useId();

  useEffect(() => { if (open) api.people().then(setPeople, () => setPeople([])); }, [api, open]);
  useEffect(() => {
    if (!open) return;
    if (!text.trim()) { setResults(null); return; }
    let live = true;
    const timer = setTimeout(() => {
      const q: FindQuery = { text, kinds: kind ? [kind] : [], versions, per_group: kind ? 50 : 8 };
      if (source) q.source = source;
      if (person) q.person = person;
      const f = dayMs(from); const t = dayMs(to);
      if (f != null) q.from = f;
      if (t != null) q.to = t + 86_400_000;
      api.everything(q).then((r) => {
        if (!live) return;
        setResults(r); setProblem(null);
        announce(r.total === 0 ? `No results for ${text}.` : `${r.total} ${r.total === 1 ? "result" : "results"} in ${r.groups.length} ${r.groups.length === 1 ? "group" : "groups"}.`);
      }, (e) => { if (live) { setProblem(failureText(e)); setResults(null); } });
    }, 150);
    return () => { live = false; clearTimeout(timer); };
  }, [api, open, text, kind, source, person, from, to, versions]);

  /** Arrow keys: from the box into the results, and between results. */
  const keys = (e: KeyboardEvent<HTMLElement>) => {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp" && e.key !== "Home" && e.key !== "End") return;
    const hits = [...(resultsRef.current?.querySelectorAll<HTMLButtonElement>(".fo-find-hit") ?? [])];
    if (!hits.length) return;
    const at = hits.indexOf(document.activeElement as HTMLButtonElement);
    if (at < 0 && e.target !== inputRef.current) return;
    e.preventDefault();
    if (e.key === "Home") { hits[0]!.focus(); return; }
    if (e.key === "End") { hits[hits.length - 1]!.focus(); return; }
    if (e.key === "ArrowUp" && at <= 0) { inputRef.current?.focus(); return; }
    hits[Math.min(hits.length - 1, at < 0 ? 0 : at + (e.key === "ArrowDown" ? 1 : -1))]!.focus();
  };
  const go = (h: FindHit) => { onClose(); setTimeout(() => onOpen(h), 0); };

  return (
    <ModalOverlay className="bp-modal-overlay fo-palette-overlay" isOpen={open} isDismissable onOpenChange={(o) => { if (!o) onClose(); }}>
      <Modal className="fo-find-modal">
        <AriaDialog className="fo-find" aria-labelledby="fo-find-title">
          <div onKeyDown={keys}>
            <div className="fo-find-head">
              <Heading slot="title" id="fo-find-title" className="fo-find-title">Search this project</Heading>
              <button type="button" className="fo-quiet" aria-label="Close search" onClick={onClose}><X size={16} aria-hidden="true" /></button>
            </div>
            <div className="fo-find-box">
              <Search size={16} aria-hidden="true" focusable="false" />
              <input ref={inputRef} autoFocus type="search" aria-label="Search everything in this project" aria-describedby={hintId}
                placeholder="Words, a “quoted phrase”, or the start of a word*" value={text} onChange={(e) => setText(e.target.value)} />
            </div>
            <p id={hintId} className="fo-muted">Searches your paper, notes, evidence, claims, comments, concepts, sources, captures, AI conversations and code runs. Accents and capitals do not matter. Press ↓ to move through the results.</p>
            <fieldset className="fo-find-filters" aria-describedby={filtersId}>
              <legend className="fo-label">Narrow the search</legend>
              <label className="fo-field">
                <span>Kind</span>
                <select value={kind} onChange={(e) => setKind(e.target.value as FindKind | "")}>
                  <option value="">Everything</option>
                  {(Object.keys(KIND_LABEL) as FindKind[]).map((k) => <option key={k} value={k}>{KIND_LABEL[k]}</option>)}
                </select>
              </label>
              <label className="fo-field">
                <span>Source</span>
                <select value={source} onChange={(e) => setSource(e.target.value)}>
                  <option value="">Any source</option>
                  {assets.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
                </select>
              </label>
              <label className="fo-field">
                <span>Written by</span>
                <select value={person} onChange={(e) => setPerson(e.target.value)}>
                  <option value="">Anyone</option>
                  <option value="student">You</option>
                  <option value="assistant">The assistant (AI)</option>
                  {people.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </select>
              </label>
              <label className="fo-field"><span>From</span><input type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></label>
              <label className="fo-field"><span>Until</span><input type="date" value={to} onChange={(e) => setTo(e.target.value)} /></label>
              <label className="fo-field fo-field-inline fo-find-check">
                <input type="checkbox" checked={versions} onChange={(e) => setVersions(e.target.checked)} />
                <span>Include earlier versions of the paper</span>
              </label>
              <span id={filtersId} className="fo-sr-only">Results update as you change a filter.</span>
            </fieldset>
            {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
            <div ref={resultsRef} className="fo-find-results" aria-label="Search results" role="region">
              {results && results.total === 0 ? <p className="fo-muted">Nothing in this project matches “{results.query}”.</p> : null}
              {results?.groups.map((g) => (
                <section key={g.kind} className="fo-find-group" aria-labelledby={`fo-find-g-${g.kind}`}>
                  <h3 id={`fo-find-g-${g.kind}`} className="fo-find-ghead">
                    {g.kind === "ai" ? <Bot size={14} aria-hidden="true" /> : null}
                    {KIND_LABEL[g.kind]} <span className="fo-muted">({g.total})</span>
                    {g.total > g.hits.length && !kind ? <button type="button" className="fo-link fo-find-more" onClick={() => setKind(g.kind)}>Show all {g.total}</button> : null}
                  </h3>
                  <ul className="fo-find-list">
                    {g.hits.map((h, i) => (
                      <li key={`${h.place.record_id ?? ""}-${i}`}>
                        <button type="button" className="fo-find-hit" onClick={() => go(h)}>
                          <span className="fo-find-hit-title">{h.title}</span>
                          {h.ai ? <Badge kind="ai">AI</Badge> : null}
                          <span className="fo-find-snippet"><Snippet text={h.snippet} /></span>
                          {place(h) ? <span className="fo-muted fo-find-place">{place(h)}</span> : null}
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
              {results && results.total > 0 ? <p className="fo-muted">Searched on this computer in {results.elapsed_ms} ms.</p> : null}
            </div>
          </div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

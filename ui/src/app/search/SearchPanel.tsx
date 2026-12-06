// Search everything in the project (ADR-0064): one box, results grouped by kind (the student's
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
import { t, useT, type MessageId } from "../../i18n/index.ts";
import "./search.css";

const KIND_ID: Record<FindKind, MessageId> = {
  paper: "search.kind.paper", note: "search.kind.note", highlight: "search.kind.highlight", evidence: "search.kind.evidence",
  claim: "search.kind.claim", comment: "search.kind.comment", concept: "search.kind.concept", question: "search.kind.question",
  learning: "search.kind.learning", source_text: "search.kind.sourceText", source: "search.kind.source", capture: "search.kind.capture",
  ai: "search.kind.ai", code: "search.kind.code", paper_version: "search.kind.paperVersion",
};
export const KINDS = Object.keys(KIND_ID) as FindKind[];
/** A group's heading, in the interface's language. */
export const kindLabel = (k: FindKind): string => t(KIND_ID[k]);

export function Snippet({ text }: { text: string }) {
  return <>{snippetParts(text).map((p, i) => (p.match ? <mark key={i} className="fo-find-mark">{p.text}</mark> : <span key={i}>{p.text}</span>))}</>;
}

function place(h: FindHit): string {
  const bits: string[] = [];
  if (h.place.page != null) bits.push(t("search.page", { page: h.place.page }));
  if (h.place.revision != null) bits.push(t("search.version", { revision: h.place.revision }));
  if (h.at != null) bits.push(new Date(h.at).toLocaleDateString());
  return bits.join(" · ");
}

const dayMs = (d: string) => (d ? new Date(`${d}T00:00:00`).getTime() : undefined);

export function SearchPanel({ api, open, onClose, onOpen, assets }: {
  api: SearchApi; open: boolean; onClose: () => void; onOpen: (h: FindHit) => void; assets: AssetSummary[];
}) {
  const t = useT();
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
      const f = dayMs(from); const until = dayMs(to);
      if (f != null) q.from = f;
      if (until != null) q.to = until + 86_400_000;
      api.everything(q).then((r) => {
        if (!live) return;
        setResults(r); setProblem(null);
        announce(r.total === 0 ? t("search.noResultsFor", { text }) : t("search.resultsAnnounced", { count: r.total, groups: r.groups.length }));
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
              <Heading slot="title" id="fo-find-title" className="fo-find-title">{t("search.title")}</Heading>
              <button type="button" className="fo-quiet" aria-label={t("search.close")} onClick={onClose}><X size={16} aria-hidden="true" /></button>
            </div>
            <div className="fo-find-box">
              <Search size={16} aria-hidden="true" focusable="false" />
              <input ref={inputRef} autoFocus type="search" aria-label={t("search.boxLabel")} aria-describedby={hintId}
                placeholder={t("search.placeholder")} value={text} onChange={(e) => setText(e.target.value)} />
            </div>
            <p id={hintId} className="fo-muted">{t("search.hint")}</p>
            <fieldset className="fo-find-filters" aria-describedby={filtersId}>
              <legend className="fo-label">{t("search.narrow")}</legend>
              <label className="fo-field">
                <span>{t("search.filterKind")}</span>
                <select value={kind} onChange={(e) => setKind(e.target.value as FindKind | "")}>
                  <option value="">{t("search.everything")}</option>
                  {KINDS.map((k) => <option key={k} value={k}>{kindLabel(k)}</option>)}
                </select>
              </label>
              <label className="fo-field">
                <span>{t("search.filterSource")}</span>
                <select value={source} onChange={(e) => setSource(e.target.value)}>
                  <option value="">{t("search.anySource")}</option>
                  {assets.map((a) => <option key={a.id} value={a.id}>{a.name}</option>)}
                </select>
              </label>
              <label className="fo-field">
                <span>{t("search.filterPerson")}</span>
                <select value={person} onChange={(e) => setPerson(e.target.value)}>
                  <option value="">{t("search.anyone")}</option>
                  <option value="student">{t("search.you")}</option>
                  <option value="assistant">{t("search.theAssistant")}</option>
                  {people.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
                </select>
              </label>
              <label className="fo-field"><span>{t("search.from")}</span><input type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></label>
              <label className="fo-field"><span>{t("search.until")}</span><input type="date" value={to} onChange={(e) => setTo(e.target.value)} /></label>
              <label className="fo-field fo-field-inline fo-find-check">
                <input type="checkbox" checked={versions} onChange={(e) => setVersions(e.target.checked)} />
                <span>{t("search.includeVersions")}</span>
              </label>
              <span id={filtersId} className="fo-sr-only">{t("search.filtersUpdate")}</span>
            </fieldset>
            {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
            <div ref={resultsRef} className="fo-find-results" aria-label={t("search.results")} role="region">
              {results && results.total === 0 ? <p className="fo-muted">{t("search.nothingMatches", { query: results.query })}</p> : null}
              {results?.groups.map((g) => (
                <section key={g.kind} className="fo-find-group" aria-labelledby={`fo-find-g-${g.kind}`}>
                  <h3 id={`fo-find-g-${g.kind}`} className="fo-find-ghead">
                    {g.kind === "ai" ? <Bot size={14} aria-hidden="true" /> : null}
                    {kindLabel(g.kind)} <span className="fo-muted">({g.total})</span>
                    {g.total > g.hits.length && !kind ? <button type="button" className="fo-quiet fo-find-more" onClick={() => setKind(g.kind)}>{t("search.showAll", { count: g.total })}</button> : null}
                  </h3>
                  <ul className="fo-find-list">
                    {g.hits.map((h, i) => (
                      <li key={`${h.place.record_id ?? ""}-${i}`}>
                        <button type="button" className="fo-find-hit" onClick={() => go(h)}>
                          <span className="fo-find-hit-title">{h.title}</span>
                          {h.ai ? <Badge kind="ai">{t("search.aiBadge")}</Badge> : null}
                          <span className="fo-find-snippet"><Snippet text={h.snippet} /></span>
                          {place(h) ? <span className="fo-muted fo-find-place">{place(h)}</span> : null}
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
              {results && results.total > 0 ? <p className="fo-muted">{t("search.searchedIn", { ms: results.elapsed_ms })}</p> : null}
            </div>
          </div>
        </AriaDialog>
      </Modal>
    </ModalOverlay>
  );
}

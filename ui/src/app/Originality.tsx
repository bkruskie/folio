// The originality check of a paper: every match with the project's own files (and the student's
// other papers), both texts side by side with the differing words marked, the exact place in the
// file, and what Folio's record says about it — quoted and cited, not cited, too close, an AI
// suggestion or paste — with how to fix it. Counts are words by recorded category, never one
// score. Meaning-level matches come from the embedding model and are shown apart, labelled.
// Folio never rewrites the paper: the fixes are the student's to make.
import { useCallback, useEffect, useMemo, useState } from "react";
import { Why } from "./Guide.tsx";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { MarkedPiece } from "../contracts/MarkedPiece";
import type { MatchJudgement } from "../contracts/MatchJudgement";
import type { MeaningReport } from "../contracts/MeaningReport";
import type { OriginalityMatch } from "../contracts/OriginalityMatch";
import type { OriginalityReport } from "../contracts/OriginalityReport";
import { JUDGEMENT, KIND_WORD, placeWords, type OriginalityApi } from "../data/originality.ts";
import { failureText } from "../data/transport.ts";
import "./originality.css";
import { formatDateTime } from "../i18n/index.ts";

export interface OriginalityProps {
  api: OriginalityApi;
  projectId: string;
  /** The paper's body as stored now, for the highlight view (by document id). */
  paperBody?: ((documentId: string) => Promise<unknown>) | undefined;
  onClose: () => void;
  /** Open the paper at a passage. */
  onOpenSection?: ((segmentId: string) => void) | undefined;
  /** Open a file at a character. */
  onOpenPassage?: ((assetId: string, charStart: number) => void) | undefined;
}

const ORDER: MatchJudgement[] = ["not_cited", "ai_or_paste", "cited_not_quoted", "quoted_not_cited", "quoted_cited", "own_writing", "common_phrase"];
const SEVERITY: Record<MatchJudgement, number> = {
  not_cited: 6, ai_or_paste: 5, cited_not_quoted: 4, quoted_not_cited: 3, own_writing: 2, common_phrase: 1, quoted_cited: 0,
};

const ARRIVAL: Record<string, string> = {
  ai_suggestion: "an AI suggestion you accepted",
  pasted_external: "a paste from outside Folio (the pasted words are not recorded)",
  pasted_evidence: "a paste of saved evidence",
  pasted_paper: "a paste from a paper",
};

const MARK_WORD = { same: "", form: "same word, another form", different: "not in the other text", plain: "" } as const;

/** Text with its word marks: changed words are underlined and named for screen readers. */
export function Marked({ pieces }: { pieces: MarkedPiece[] }) {
  return (
    <>
      {pieces.map((p, i) => p.mark === "different" || p.mark === "form"
        ? <mark key={i} className="fo-or-word" data-mark={p.mark} title={MARK_WORD[p.mark]}>{p.text}<span className="fo-sr"> ({MARK_WORD[p.mark]})</span></mark>
        : <span key={i}>{p.text}</span>)}
    </>
  );
}

/** Text blocks of a ProseMirror body as the core reads them (citations and notes take no text). */
export function paperBlocks(body: unknown): { segmentId: string; text: string }[] {
  const out: { segmentId: string; text: string }[] = [];
  const inline = (n: any): string => n?.type === "text" ? String(n.text ?? "") : n?.type === "hardBreak" ? "\n"
    : n?.type === "citation" || n?.type === "footnote" ? "" : (n?.content ?? []).map(inline).join("");
  const walk = (n: any) => {
    if (!n || typeof n !== "object") return;
    if (["paragraph", "heading", "caption"].includes(n.type)) {
      out.push({ segmentId: String(n.attrs?.segmentId ?? ""), text: (n.content ?? []).map(inline).join("") });
      return;
    }
    (n.content ?? []).forEach(walk);
  };
  walk(body);
  return out;
}

/** One passage with its matched characters marked by their most serious category. */
function HighlightedPassage({ text, matches }: { text: string; matches: OriginalityMatch[] }) {
  const chars = Array.from(text);
  const by: (MatchJudgement | null)[] = chars.map(() => null);
  for (const m of matches) {
    for (let i = m.paper_start; i < Math.min(m.paper_end, chars.length); i++) {
      const cur = by[i];
      if (cur == null || SEVERITY[m.judgement] > SEVERITY[cur]) by[i] = m.judgement;
    }
  }
  const runs: { j: MatchJudgement | null; text: string }[] = [];
  chars.forEach((c, i) => {
    const last = runs[runs.length - 1];
    if (last && last.j === by[i]) last.text += c;
    else runs.push({ j: by[i] ?? null, text: c });
  });
  return (
    <p className="fo-or-passage">
      {runs.map((r, i) => r.j
        ? <mark key={i} className="fo-or-hl" data-tone={JUDGEMENT[r.j].tone} title={JUDGEMENT[r.j].label}>{r.text}<span className="fo-sr"> ({JUDGEMENT[r.j].label})</span></mark>
        : <span key={i}>{r.text}</span>)}
    </p>
  );
}

function MatchCard({ m, onOpenSection, onOpenPassage }: { m: OriginalityMatch; onOpenSection?: OriginalityProps["onOpenSection"]; onOpenPassage?: OriginalityProps["onOpenPassage"] }) {
  const j = JUDGEMENT[m.judgement];
  return (
    <li className="fo-or-match" data-tone={j.tone}>
      <div className="fo-or-match-head">
        <span className="fo-or-badge" data-tone={j.tone}>{j.label}</span>
        <span className="fo-muted">{KIND_WORD[m.kind]} · {m.words} words · {placeWords(m.place)}</span>
      </div>
      <div className="fo-or-sides">
        <figure>
          <figcaption>Your paper</figcaption>
          <blockquote><Marked pieces={m.paper} /></blockquote>
        </figure>
        <figure>
          <figcaption>{m.place.kind === "paper" ? `Your paper “${m.place.name}”` : m.place.name}</figcaption>
          <blockquote><Marked pieces={m.source} /></blockquote>
        </figure>
      </div>
      {m.similarity ? <p className="fo-or-measure">{m.similarity.description}</p> : null}
      <p className="fo-or-why">{m.explanation}</p>
      <p className="fo-or-fix"><strong>What you can do: </strong>{m.fix}</p>
      {m.arrived.length ? (
        <p className="fo-muted fo-or-arrived">
          How these words came in, from the record: {m.arrived.map((a) => `${ARRIVAL[a.kind] ?? a.kind}${a.words_in_it ? " (these words were in it)" : ""}`).join("; ")}.
        </p>
      ) : null}
      <div className="fo-row-actions">
        {onOpenSection ? <button className="fo-link" onClick={() => onOpenSection(m.segment_id)}>Go to the passage</button> : null}
        {onOpenPassage && m.place.asset_id ? <button className="fo-link" onClick={() => onOpenPassage(m.place.asset_id!, m.place.char_start)}>Open the source there</button> : null}
      </div>
    </li>
  );
}

type Tab = "matches" | "paper" | "sources" | "flags" | "meaning";

export function Originality({ api, projectId, paperBody, onClose, onOpenSection, onOpenPassage }: OriginalityProps) {
  const [papers, setPapers] = useState<DocumentSummary[]>([]);
  const [doc, setDoc] = useState<string | null>(null);
  const [report, setReport] = useState<OriginalityReport | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [tab, setTab] = useState<Tab>("matches");
  const [body, setBody] = useState<unknown>(null);
  const [meaning, setMeaning] = useState<MeaningReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    api.papers().then((p) => {
      const active = p.filter((d) => d.status === "active");
      setPapers(active);
      setDoc((d) => d ?? active[0]?.id ?? null);
    }, (e) => setProblem(failureText(e)));
  }, [api]);

  const load = useCallback(async () => {
    if (!doc) return;
    try {
      setReport(await api.report(doc));
      setLoaded(true);
    } catch (e) { setProblem(failureText(e)); }
  }, [api, doc]);
  useEffect(() => { setLoaded(false); setMeaning(null); void load(); }, [load]);
  useEffect(() => {
    const stop = api.watch(() => void load());
    return () => stop();
  }, [api, load]);
  useEffect(() => {
    if (tab !== "paper" || !doc || !paperBody) return;
    paperBody(doc).then(setBody, (e) => setProblem(failureText(e)));
  }, [tab, doc, paperBody, report]);

  const checkNow = async () => {
    if (!doc) return;
    try {
      await api.check(projectId, doc);
      setNotice("The check is running in the background; this page updates when it is done.");
    } catch (e) { setProblem(failureText(e)); }
  };
  const byMeaning = async () => {
    if (!doc) return;
    setBusy(true);
    try { setMeaning(await api.meaning(projectId, doc)); } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  const download = async (fmt: "md" | "html") => {
    if (!doc) return;
    try {
      const r = await api.export(doc);
      const blob = new Blob([fmt === "md" ? r.markdown : r.html], { type: fmt === "md" ? "text/markdown" : "text/html" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `originality-check.${fmt}`;
      a.click();
      URL.revokeObjectURL(url);
    } catch (e) { setProblem(failureText(e)); }
  };

  const grouped = useMemo(() => {
    const g = new Map<MatchJudgement, OriginalityMatch[]>();
    for (const m of report?.matches ?? []) g.set(m.judgement, [...(g.get(m.judgement) ?? []), m]);
    return ORDER.filter((j) => g.has(j)).map((j) => [j, g.get(j)!] as const);
  }, [report]);

  return (
    <section className="fo-or" aria-labelledby="fo-or-title">
      <div className="fo-or-top">
        <h2 id="fo-or-title">Originality check</h2>
        <Why concept="originality" />
        {papers.length > 1 ? (
          <label>Paper{" "}
            <select value={doc ?? ""} onChange={(e) => setDoc(e.target.value)}>
              {papers.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </label>
        ) : null}
        <button className="fo-secondary" onClick={() => void checkNow()} disabled={!doc}>Check now</button>
        <button className="fo-link" onClick={onClose}>Close</button>
      </div>
      <p className="fo-muted fo-or-intro">
        Your paper compared, on this computer, with the files in this project and your other papers here. Each match says what Folio's record shows — quotation marks, citations, how the words came in — and how to fix it. Folio does not judge writing style or guess who wrote anything.
      </p>
      {problem ? <p className="fo-or-problem" role="alert">{problem} <button className="fo-link" onClick={() => setProblem(null)}>Dismiss</button></p> : null}
      {notice ? <p className="fo-cc-notice" role="status">{notice}</p> : null}
      {!doc ? <p className="fo-muted">No paper yet. Write in the Paper tab; each save is checked.</p>
        : !loaded ? <p className="fo-muted">Reading the last check…</p>
        : !report ? <p className="fo-muted">Not checked yet. Folio checks the paper each time it is saved, or now with “Check now”.</p>
        : (
          <>
            <p className="fo-or-status">
              {report.stale ? "The paper has been saved since this check; a new one runs after each save. " : null}
              Checked {formatDateTime(new Date(report.computed_at))} (version {report.revision}) against {report.corpus.files} file{report.corpus.files === 1 ? "" : "s"} and {report.corpus.other_papers} other paper{report.corpus.other_papers === 1 ? "" : "s"}, in {report.duration_ms} ms; {report.passages_checked} passage{report.passages_checked === 1 ? "" : "s"} matched again, {report.passages_reused} unchanged.
            </p>
            <table className="fo-or-counts">
              <caption>{report.matched_words} of the paper's {report.paper_words} words are in a match. Each word is counted once, under the most serious category that covers it.</caption>
              <thead><tr><th scope="col">What the record shows</th><th scope="col">Words</th><th scope="col">Share of the paper</th><th scope="col">Matches</th></tr></thead>
              <tbody>
                {report.categories.map((c) => (
                  <tr key={c.judgement}>
                    <th scope="row"><span className="fo-or-dot" data-tone={JUDGEMENT[c.judgement].tone} aria-hidden="true" />{JUDGEMENT[c.judgement].label}</th>
                    <td>{c.words}</td><td>{c.share_percent.toFixed(1)} %</td><td>{c.matches}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <details className="fo-or-details">
              <summary>What these numbers are not</summary>
              <ul>{report.caveats.map((c, i) => <li key={i}>{c}</li>)}</ul>
            </details>
            <details className="fo-or-details">
              <summary>How matches are found</summary>
              <ul>{report.measure.map((c, i) => <li key={i}>{c}</li>)}</ul>
            </details>
            <details className="fo-or-details">
              <summary>How to paraphrase</summary>
              <ol>{report.paraphrase_note.map((c, i) => <li key={i}>{c}</li>)}</ol>
            </details>
            <div className="fo-row-actions">
              <button className="fo-link" onClick={() => void download("md")}>Save for your instructor (Markdown)</button>
              <button className="fo-link" onClick={() => void download("html")}>Save for your instructor (HTML)</button>
            </div>

            <div role="tablist" aria-label="Originality views" className="fo-or-tabs">
              {([["matches", `Matches (${report.matches.length})`], ["paper", "In the paper"], ["sources", `By source (${report.sources.length})`],
                ["flags", `Also to check (${report.flags.length})`], ["meaning", "Similar in meaning"]] as [Tab, string][]).map(([t, l]) => (
                <button key={t} role="tab" aria-selected={tab === t} onClick={() => setTab(t)}>{l}</button>
              ))}
            </div>

            {tab === "matches" ? (
              report.matches.length === 0 ? <p className="fo-muted">No matches with your project's files.</p> : grouped.map(([j, ms]) => (
                <div key={j}>
                  <h3>{JUDGEMENT[j].label} ({ms.length})</h3>
                  <ul className="fo-or-list">{ms.map((m) => <MatchCard key={m.id} m={m} onOpenSection={onOpenSection} onOpenPassage={onOpenPassage} />)}</ul>
                </div>
              ))
            ) : tab === "paper" ? (
              report.stale ? <p className="fo-muted">The highlights are shown once the check is up to date with the saved paper.</p>
                : !body ? <p className="fo-muted">Reading the paper…</p>
                : (
                  <div className="fo-or-paper">
                    <p className="fo-or-legend">
                      {ORDER.map((j) => <span key={j}><mark className="fo-or-hl" data-tone={JUDGEMENT[j].tone}>{JUDGEMENT[j].short}</mark> </span>)}
                    </p>
                    {paperBlocks(body).filter((b) => b.text.trim()).map((b) => (
                      <HighlightedPassage key={b.segmentId} text={b.text} matches={report.matches.filter((m) => m.segment_id === b.segmentId)} />
                    ))}
                  </div>
                )
            ) : tab === "sources" ? (
              report.sources.length === 0 ? <p className="fo-muted">No source matched.</p> : (
                <table className="fo-or-counts">
                  <thead><tr><th scope="col">File or paper</th><th scope="col">Words matched</th><th scope="col">Matches</th><th scope="col">To review</th></tr></thead>
                  <tbody>{report.sources.map((s) => (
                    <tr key={`${s.place_kind}:${s.asset_id ?? s.document_id}`}><th scope="row">{s.place_kind === "paper" ? `Your paper “${s.name}”` : s.name}</th><td>{s.words}</td><td>{s.matches}</td><td>{s.to_review}</td></tr>
                  ))}</tbody>
                </table>
              )
            ) : tab === "flags" ? (
              report.flags.length === 0 ? <p className="fo-muted">Nothing else to check: cited pages hold the words, quotations match their sources, and figures are credited.</p> : (
                <ul className="fo-or-list">{report.flags.map((f, i) => (
                  <li key={i} className="fo-or-match" data-tone="warn">
                    <p className="fo-or-why">{f.message}</p>
                    {f.paper.length || f.source.length ? (
                      <div className="fo-or-sides">
                        {f.paper.length ? <figure><figcaption>Your paper</figcaption><blockquote><Marked pieces={f.paper} /></blockquote></figure> : null}
                        {f.source.length ? <figure><figcaption>The source</figcaption><blockquote><Marked pieces={f.source} /></blockquote></figure> : null}
                      </div>
                    ) : null}
                    <p className="fo-or-fix"><strong>What you can do: </strong>{f.fix}</p>
                    {onOpenSection && f.segment_id ? <button className="fo-link" onClick={() => onOpenSection(f.segment_id!)}>Go to the passage</button> : null}
                  </li>
                ))}</ul>
              )
            ) : (
              <div className="fo-or-meaning">
                <p className="fo-muted">
                  An embedding model (assigned in Models) can find sentences close in meaning to a source passage even when the words differ. This is the model's judgement, not Folio's word matching: it is shown here only and never counted above.
                </p>
                <button className="fo-secondary" onClick={() => void byMeaning()} disabled={busy}>{busy ? "Comparing…" : "Compare by meaning"}</button>
                {meaning ? (
                  <>
                    <p className="fo-or-status">{meaning.model ? `Judged by ${meaning.model}; similarity at least ${meaning.threshold.toFixed(2)} (cosine).` : null} {meaning.note}</p>
                    {meaning.model && meaning.matches.length === 0 ? <p className="fo-muted">No sentence was that close to a source passage.</p> : null}
                    <ul className="fo-or-list">{meaning.matches.map((m, i) => (
                      <li key={i} className="fo-or-match" data-tone="info">
                        <div className="fo-or-match-head"><span className="fo-or-badge" data-tone="info">Similar in meaning ({m.similarity.toFixed(2)})</span><span className="fo-muted">{placeWords(m.place)}</span></div>
                        <div className="fo-or-sides">
                          <figure><figcaption>Your paper</figcaption><blockquote>{m.sentence}</blockquote></figure>
                          <figure><figcaption>{m.place.name}</figcaption><blockquote>{m.passage}</blockquote></figure>
                        </div>
                        <p className="fo-or-fix">If the idea comes from this source, cite it, even in your own words.</p>
                      </li>
                    ))}</ul>
                  </>
                ) : null}
              </div>
            )}
          </>
        )}
    </section>
  );
}

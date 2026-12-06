// The originality check of a paper: every match with the project's own files (and the student's
// other papers), both texts side by side with the differing words marked, the exact place in the
// file, and what Folio's record says about it — quoted and cited, not cited, too close, an AI
// suggestion or paste — with how to fix it. Counts are words by recorded category, never one
// score. Meaning-level matches come from the embedding model and are shown apart, labelled.
// Folio never rewrites the paper: the fixes are the student's to make.
import { useCallback, useEffect, useMemo, useState } from "react";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { EmptyState } from "../components/guide.tsx";
import { ArrowLeft, ExternalLink, FileText, RefreshCw, Download, ScanSearch, Sparkles, X, CircleCheck } from "lucide-react";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { MarkedPiece } from "../contracts/MarkedPiece";
import type { MatchJudgement } from "../contracts/MatchJudgement";
import type { MeaningReport } from "../contracts/MeaningReport";
import type { OriginalityMatch } from "../contracts/OriginalityMatch";
import type { OriginalityReport } from "../contracts/OriginalityReport";
import { JUDGEMENT, KIND_WORD, placeWords, type OriginalityApi } from "../data/originality.ts";
import { failureText } from "../data/transport.ts";
import "./originality.css";
import { formatDateTime, formatNumber, t, useT } from "../i18n/index.ts";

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
  get ai_suggestion() { return t("orig.arrival.ai"); },
  get pasted_external() { return t("orig.arrival.external"); },
  get pasted_evidence() { return t("orig.arrival.evidence"); },
  get pasted_paper() { return t("orig.arrival.paper"); },
};

const MARK_WORD = { same: "", get form() { return t("orig.mark.form"); }, get different() { return t("orig.mark.different"); }, plain: "" };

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
        <span className="fo-muted">{t("orig.matchWords", { kind: KIND_WORD[m.kind], words: m.words, place: placeWords(m.place) })}</span>
      </div>
      <div className="fo-or-sides">
        <figure>
          <figcaption>{t("orig.yourPaper")}</figcaption>
          <blockquote><Marked pieces={m.paper} /></blockquote>
        </figure>
        <figure>
          <figcaption>{m.place.kind === "paper" ? t("orig.yourOtherPaper", { name: m.place.name }) : m.place.name}</figcaption>
          <blockquote><Marked pieces={m.source} /></blockquote>
        </figure>
      </div>
      {m.similarity ? <p className="fo-or-measure">{m.similarity.description}</p> : null}
      <p className="fo-or-why">{m.explanation}</p>
      <p className="fo-or-fix"><strong>{t("orig.whatToDo")} </strong>{m.fix}</p>
      {m.arrived.length ? (
        <p className="fo-muted fo-or-arrived">
          {t("orig.arrived", { list: m.arrived.map((a) => `${ARRIVAL[a.kind] ?? a.kind}${a.words_in_it ? t("orig.wordsInIt") : ""}`).join("; ") })}
        </p>
      ) : null}
      <div className="fo-row-actions">
        {onOpenSection ? <button type="button" className="fo-secondary" onClick={() => onOpenSection(m.segment_id)}><FileText size={14} aria-hidden="true" focusable="false" />{t("orig.goTo")}</button> : null}
        {onOpenPassage && m.place.asset_id ? <button type="button" className="fo-secondary" aria-label={t("orig.openSourceLong")} onClick={() => onOpenPassage(m.place.asset_id!, m.place.char_start)}><ExternalLink size={14} aria-hidden="true" focusable="false" />{t("orig.openSource")}</button> : null}
      </div>
    </li>
  );
}

type Tab = "matches" | "paper" | "sources" | "flags" | "meaning";

export function Originality({ api, projectId, paperBody, onClose, onOpenSection, onOpenPassage }: OriginalityProps) {
  useT();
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
      setNotice(t("orig.running"));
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
        <ScanSearch size={18} aria-hidden="true" focusable="false" />
        <h2 id="fo-or-title">{t("orig.title")}</h2>
        <InfoTip title={t("orig.title")} text={t("orig.about")} anchor="originality" />
        {papers.length > 1 ? (
          <label>{t("orig.paper")}{" "}
            <select value={doc ?? ""} onChange={(e) => setDoc(e.target.value)}>
              {papers.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
            </select>
          </label>
        ) : null}
        <button type="button" className="fo-secondary" onClick={() => void checkNow()} disabled={!doc}><RefreshCw size={14} aria-hidden="true" focusable="false" />{t("orig.checkNow")}</button>
        <span className="fo-grow" />
        <button type="button" className="fo-iconbtn" aria-label={t("orig.close")} data-tip={t("orig.close")} onClick={onClose}><X size={16} aria-hidden="true" focusable="false" /></button>
      </div>
      {problem ? <p className="fo-or-problem" role="alert">{problem} <button type="button" className="fo-iconbtn" aria-label={t("orig.dismiss")} data-tip={t("orig.dismiss")} onClick={() => setProblem(null)}><X size={14} aria-hidden="true" focusable="false" /></button></p> : null}
      {notice ? <p className="fo-cc-notice" role="status">{notice}</p> : null}
      {!doc ? <EmptyState icon={FileText} title={t("orig.noPaper")} action={{ label: t("maps.back"), icon: ArrowLeft, onClick: onClose }} />
        : !loaded ? <p className="fo-muted">{t("orig.reading")}</p>
        : !report ? <EmptyState icon={ScanSearch} title={t("orig.notChecked")} action={{ label: t("orig.checkNow"), icon: RefreshCw, onClick: () => void checkNow() }} />
        : (
          <>
            <p className="fo-or-status">
              {report.stale ? t("orig.stale") : null}
              {t("orig.checked", { when: formatDateTime(new Date(report.computed_at)), revision: report.revision, files: report.corpus.files, papers: report.corpus.other_papers,
                ms: report.duration_ms, checked: report.passages_checked, reused: report.passages_reused })}
            </p>
            <table className="fo-or-counts">
              <caption>{t("orig.caption", { matched: report.matched_words, total: report.paper_words })}</caption>
              <thead><tr><th scope="col">{t("orig.colRecord")}</th><th scope="col">{t("orig.colWords")}</th><th scope="col">{t("orig.colShare")}</th><th scope="col">{t("orig.colMatches")}</th></tr></thead>
              <tbody>
                {report.categories.map((c) => (
                  <tr key={c.judgement}>
                    <th scope="row"><span className="fo-or-dot" data-tone={JUDGEMENT[c.judgement].tone} aria-hidden="true" />{JUDGEMENT[c.judgement].label}</th>
                    <td>{c.words}</td><td>{formatNumber(c.share_percent, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} %</td><td>{c.matches}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            <details className="fo-or-details">
              <summary>{t("orig.notNumbers")}</summary>
              <ul>{report.caveats.map((c, i) => <li key={i}>{c}</li>)}</ul>
            </details>
            <details className="fo-or-details">
              <summary>{t("orig.howFound")}</summary>
              <ul>{report.measure.map((c, i) => <li key={i}>{c}</li>)}</ul>
            </details>
            <details className="fo-or-details">
              <summary>{t("orig.howParaphrase")}</summary>
              <ol>{report.paraphrase_note.map((c, i) => <li key={i}>{c}</li>)}</ol>
            </details>
            <div className="fo-row-actions">
              <span className="fo-muted">{t("orig.saveFor")}</span>
              <button type="button" className="fo-secondary" aria-label={t("orig.saveMdLong")} onClick={() => void download("md")}><Download size={14} aria-hidden="true" focusable="false" />{t("orig.saveMd")}</button>
              <button type="button" className="fo-secondary" aria-label={t("orig.saveHtmlLong")} onClick={() => void download("html")}><Download size={14} aria-hidden="true" focusable="false" />{t("orig.saveHtml")}</button>
            </div>

            <div role="tablist" aria-label={t("orig.views")} className="fo-or-tabs">
              {([["matches", t("orig.tabMatches", { count: report.matches.length })], ["paper", t("orig.tabPaper")], ["sources", t("orig.tabSources", { count: report.sources.length })],
                ["flags", t("orig.tabFlags", { count: report.flags.length })], ["meaning", t("orig.tabMeaning")]] as [Tab, string][]).map(([id, l]) => (
                <button key={id} role="tab" aria-selected={tab === id} onClick={() => setTab(id)}>{l}</button>
              ))}
            </div>

            {tab === "matches" ? (
              report.matches.length === 0 ? <EmptyState icon={CircleCheck} title={t("orig.noMatches")} /> : grouped.map(([j, ms]) => (
                <div key={j}>
                  <h3>{JUDGEMENT[j].label} ({ms.length})</h3>
                  <ul className="fo-or-list">{ms.map((m) => <MatchCard key={m.id} m={m} onOpenSection={onOpenSection} onOpenPassage={onOpenPassage} />)}</ul>
                </div>
              ))
            ) : tab === "paper" ? (
              report.stale ? <p className="fo-muted">{t("orig.paperStale")}</p>
                : !body ? <p className="fo-muted">{t("orig.readingPaper")}</p>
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
              report.sources.length === 0 ? <p className="fo-muted">{t("orig.noSource")}</p> : (
                <table className="fo-or-counts">
                  <thead><tr><th scope="col">{t("orig.colFile")}</th><th scope="col">{t("orig.colMatched")}</th><th scope="col">{t("orig.colMatches")}</th><th scope="col">{t("orig.colReview")}</th></tr></thead>
                  <tbody>{report.sources.map((s) => (
                    <tr key={`${s.place_kind}:${s.asset_id ?? s.document_id}`}><th scope="row">{s.place_kind === "paper" ? t("orig.yourOtherPaper", { name: s.name }) : s.name}</th><td>{s.words}</td><td>{s.matches}</td><td>{s.to_review}</td></tr>
                  ))}</tbody>
                </table>
              )
            ) : tab === "flags" ? (
              report.flags.length === 0 ? <EmptyState icon={CircleCheck} title={t("orig.noFlags")} /> : (
                <ul className="fo-or-list">{report.flags.map((f, i) => (
                  <li key={i} className="fo-or-match" data-tone="warn">
                    <p className="fo-or-why">{f.message}</p>
                    {f.paper.length || f.source.length ? (
                      <div className="fo-or-sides">
                        {f.paper.length ? <figure><figcaption>{t("orig.yourPaper")}</figcaption><blockquote><Marked pieces={f.paper} /></blockquote></figure> : null}
                        {f.source.length ? <figure><figcaption>{t("orig.theSource")}</figcaption><blockquote><Marked pieces={f.source} /></blockquote></figure> : null}
                      </div>
                    ) : null}
                    <p className="fo-or-fix"><strong>{t("orig.whatToDo")} </strong>{f.fix}</p>
                    {onOpenSection && f.segment_id ? <button type="button" className="fo-secondary" onClick={() => onOpenSection(f.segment_id!)}><FileText size={14} aria-hidden="true" focusable="false" />{t("orig.goTo")}</button> : null}
                  </li>
                ))}</ul>
              )
            ) : (
              <div className="fo-or-meaning">
                <p className="fo-or-meaning-head"><InfoTip title={t("orig.meaningTitle")} text={t("orig.meaningAbout")} anchor="originality" />
                <button type="button" className="fo-secondary" onClick={() => void byMeaning()} disabled={busy}><Sparkles size={14} aria-hidden="true" focusable="false" />{busy ? t("orig.comparing") : t("orig.compare")}</button></p>
                {meaning ? (
                  <>
                    <p className="fo-or-status">{meaning.model ? t("orig.judged", { model: meaning.model, threshold: meaning.threshold.toFixed(2) }) : null} {meaning.note}</p>
                    {meaning.model && meaning.matches.length === 0 ? <p className="fo-muted">{t("orig.noClose")}</p> : null}
                    <ul className="fo-or-list">{meaning.matches.map((m, i) => (
                      <li key={i} className="fo-or-match" data-tone="info">
                        <div className="fo-or-match-head"><span className="fo-or-badge" data-tone="info">{t("orig.similar", { value: m.similarity.toFixed(2) })}</span><span className="fo-muted">{placeWords(m.place)}</span></div>
                        <div className="fo-or-sides">
                          <figure><figcaption>{t("orig.yourPaper")}</figcaption><blockquote>{m.sentence}</blockquote></figure>
                          <figure><figcaption>{m.place.name}</figcaption><blockquote>{m.passage}</blockquote></figure>
                        </div>
                        <p className="fo-or-fix">{t("orig.citeIdea")}</p>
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

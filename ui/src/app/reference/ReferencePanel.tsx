// The Reference panel (ADR-0052): look up a word or topic in Folio's built-in dictionary and
// thesaurus (WordNet 3.1), in installed dictionary packs (such as Wiktionary, with slang and
// regional labels) and encyclopedias (Kiwix ZIM files), all on this computer; or open it online
// (Urban Dictionary, Wiktionary, Wikipedia) in your own browser when you ask. Every entry names
// its source, licence and attribution, and any entry can be kept as a citable source.
import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, ArrowLeft, BookOpen, ExternalLink, Globe, Library, Lightbulb, Package, Quote, Search } from "lucide-react";
import type { ArticleSearch } from "../../contracts/ArticleSearch";
import type { ArticleSection } from "../../contracts/ArticleSection";
import type { ArticleTextSearch } from "../../contracts/ArticleTextSearch";
import type { ArticleView } from "../../contracts/ArticleView";
import type { CiteEntry } from "../../contracts/CiteEntry";
import type { DictionaryLookup } from "../../contracts/DictionaryLookup";
import type { PackLookup } from "../../contracts/PackLookup";
import type { PacksOverview } from "../../contracts/PacksOverview";
import type { ReferenceWork } from "../../contracts/ReferenceWork";
import type { WordSense } from "../../contracts/WordSense";
import { conceptRequests } from "../learning/bus.ts";
import { INFORMAL_LABELS, currentPaper, onLookup, takeLookup, type ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { PacksScreen } from "./PacksScreen.tsx";
import { ArticlePictureView, WholeArticles } from "../search/ZimExtras.tsx";
import { t, useT } from "../../i18n/index.ts";
import "./reference.css";

export interface ReferencePanelProps {
  api: ReferenceApi;
  /** The open project (entries are kept as its sources). */
  projectId: string | null;
  /** The paper whose spelling check packs may join (Packs screen). */
  documentId?: string | null;
  initial?: string;
}

type Results = {
  term: string;
  dictionary: DictionaryLookup;
  packs: PackLookup[];
  articles: ArticleSearch[];
  texts: ArticleTextSearch[];
  problems: string[];
};

export function ReferencePanel({ api, projectId, documentId, initial }: ReferencePanelProps) {
  const t = useT();
  const [term, setTerm] = useState(initial ?? "");
  const [results, setResults] = useState<Results | null>(null);
  const [overview, setOverview] = useState<PacksOverview | null>(null);
  // The article shown, and the ones it was reached from by following links (Back returns).
  const [trail, setTrail] = useState<ArticleView[]>([]);
  const article = trail.length ? trail[trail.length - 1]! : null;
  const setArticle = (a: ArticleView | null) => setTrail(a ? [a] : []);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [packsOpen, setPacksOpen] = useState(false);

  const loadOverview = useCallback(async () => {
    try { setOverview(await api.packs(documentId ?? null)); } catch (e) { setProblem(failureText(e)); }
  }, [api, documentId]);
  useEffect(() => { void loadOverview(); }, [loadOverview]);

  const lookUp = useCallback(async (raw: string) => {
    const q = raw.trim();
    if (!q) return;
    setTerm(q);
    setBusy(true);
    setArticle(null);
    setNotice(null);
    setProblem(null);
    try {
      const o = overview ?? await api.packs(documentId ?? null);
      if (!overview) setOverview(o);
      const usable = o.installed.filter((p) => !p.problem);
      const problems: string[] = [];
      const settle = async <T,>(p: Promise<T>): Promise<T | null> => { try { return await p; } catch (e) { problems.push(failureText(e)); return null; } };
      const encyclopedias = usable.filter((p) => p.kind === "encyclopedia");
      const [dictionary, packs, articles, texts] = await Promise.all([
        api.define(q),
        Promise.all(usable.filter((p) => p.kind === "dictionary").map((p) => settle(api.lookupInPack(p.id, q)))),
        Promise.all(encyclopedias.map((p) => settle(api.searchArticles(p.id, q)))),
        api.searchArticleText ? Promise.all(encyclopedias.map((p) => settle(api.searchArticleText!(p.id, q)))) : Promise.resolve([]),
      ]);
      setResults({ term: q, dictionary, packs: packs.filter((x): x is PackLookup => !!x), articles: articles.filter((x): x is ArticleSearch => !!x),
        texts: texts.filter((x): x is ArticleTextSearch => !!x), problems });
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  }, [api, documentId, overview]);

  useEffect(() => onLookup((r) => { takeLookup(); void lookUp(r.term); }), [lookUp]);
  useEffect(() => {
    const first = takeLookup()?.term ?? initial;
    if (first) void lookUp(first);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const keep = async (entry: CiteEntry, what: string) => {
    if (!api.keep) return;
    setNotice(t("reference.keepingAsASource", { what }));
    try {
      await api.keep(entry);
      setNotice(t("reference.isNowASourceIn", { what }));
    } catch (e) { setNotice(null); setProblem(failureText(e)); }
  };
  const openOnline = async (service: string, name: string) => {
    setProblem(null);
    try {
      await api.openOnline(service, results?.term ?? term);
      setNotice(t("reference.openedInYourBrowserTo", { name }));
    } catch (e) { setProblem(failureText(e)); }
  };
  const openArticle = async (packId: string, path: string) => {
    try { setArticle(await api.article(packId, path)); } catch (e) { setProblem(failureText(e)); }
  };
  // A link inside an article opens the linked article; Back returns to the one before.
  const followLink = async (packId: string, path: string) => {
    setProblem(null);
    try { const next = await api.article(packId, path); setTrail((tx) => [...tx, next]); } catch (e) { setProblem(failureText(e)); }
  };
  const canKeep = !!api.keep && !!projectId;

  return (
    <div className="fo-refpanel" aria-label={t("reference.reference")}>
      <form className="fo-ref-search" role="search" onSubmit={(e) => { e.preventDefault(); void lookUp(term); }}>
        <label htmlFor="fo-ref-q" className="fo-label">{t("reference.lookUp")}</label>
        <input id="fo-ref-q" value={term} maxLength={100} placeholder={t("reference.aWordPhraseOrTopic")} onChange={(e) => setTerm(e.target.value)} />
        <button type="submit" className="fo-primary" disabled={!term.trim() || busy} aria-label={t("reference.lookUp")}><Search size={14} aria-hidden="true" />{t("reference.lookUp")}</button>
      </form>
      <div className="fo-ref-row">
        <button type="button" className="fo-secondary" onClick={() => setPacksOpen(true)}><Package size={14} aria-hidden="true" />{" "}{t("reference.packs")}{overview ? ` (${overview.installed.length})` : ""}</button>
        {results && projectId && results.dictionary.entries.length ? <button type="button" className="fo-secondary"
          onClick={() => conceptRequests.request({ term: results.term, reference: { type: "dictionary", word: results.term } })}>
          <Lightbulb size={14} aria-hidden="true" /> {" "}{t("reference.markAsAConcept", { term: results.term })}</button> : null}
      </div>
      <div aria-live="polite">
        {busy ? <p className="fo-muted">{t("reference.lookingUp")}</p> : null}
        {notice ? <p className="fo-ref-notice" role="status">{notice}</p> : null}
      </div>
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
      {article ? <Article picture={api.picture ? (path) => api.picture!(article.pack.id, path) : undefined} view={article} from={trail.length > 1 ? trail[trail.length - 2]!.title : null}
          onBack={() => setTrail((tx) => tx.slice(0, -1))} onLink={(path) => void followLink(article.pack.id, path)}
          onKeep={canKeep ? () => void keep({ type: "article", pack_id: article.pack.id, path: article.path }, `“${article.title}”`) : undefined} />
        : results ? <>
          <Dictionary d={results.dictionary} onLook={(w) => void lookUp(w)}
            onKeep={canKeep && results.dictionary.entries.length ? () => void keep({ type: "dictionary", word: results.term }, t("reference.wordnetEntryFor", { term: results.term })) : undefined} />
          {results.packs.map((p) => <PackResult key={p.pack.id} r={p}
            onKeep={canKeep && p.entries.length ? () => void keep({ type: "pack_entry", pack_id: p.pack.id, word: results.term }, t("reference.packEntryFor", { pack: p.pack.name, term: results.term })) : undefined} />)}
          {results.articles.map((a) => {
            const words = results.texts.find((x) => x.pack.id === a.pack.id);
            const extra = words?.hits.filter((h) => !a.hits.some((tx) => tx.path === h.path)) ?? [];
            return (
              <section key={a.pack.id} className="fo-ref-section" aria-labelledby={`fo-ref-enc-${a.pack.id}`}>
                <h3 id={`fo-ref-enc-${a.pack.id}`}><Library size={15} aria-hidden="true" /> {a.pack.name}</h3>
                <h4>{t("reference.titles")}</h4>
                {a.hits.length === 0 ? <p className="fo-muted">{t("reference.noArticleTitlesStartWith", { query: a.query })}</p> : (
                  <ul className="fo-ref-list">
                    {a.hits.map((h) => <li key={h.path}><button type="button" className="fo-quiet" onClick={() => void openArticle(a.pack.id, h.path)}>{h.title}</button></li>)}
                  </ul>
                )}
                {a.more ? <p className="fo-muted">{t("reference.moreTitlesStartThisWay")}</p> : null}
                {words ? <>
                  <h4>{t("reference.articlesThatUseTheseWords")}</h4>
                  {extra.length === 0 ? <p className="fo-muted">{words.hits.length ? t("reference.onlyTheArticlesAbove") : t("reference.noArticleUses", { query: words.query })}</p> : (
                    <ul className="fo-ref-list">
                      {extra.map((h) => (
                        <li key={h.path}>
                          <button type="button" className="fo-quiet" onClick={() => void openArticle(a.pack.id, h.path)}>{h.title}</button>
                          <p className="fo-ref-snippet"><Snippet text={h.snippet} /></p>
                        </li>
                      ))}
                    </ul>
                  )}
                  {words.more ? <p className="fo-muted">{t("reference.moreArticlesUseTheseWords")}</p> : null}
                  <p className="fo-ref-attr">{t("reference.searchedOnThisComputerIn", { coverage: words.coverage })}</p>
                  {api.fullTextStatus && api.indexWholeArticles ? <WholeArticles api={api} packId={a.pack.id} /> : null}
                </> : null}
                <Attribution licence={a.pack.licence} attribution={a.pack.attribution} />
              </section>
            );
          })}
          {results.problems.map((p) => <p key={p} className="fo-ref-problem" role="alert">{p}</p>)}
        </> : <p className="fo-muted">{t("reference.lookUpAWordFor")}</p>}
      {overview && (results || article) ? <Online overview={overview} term={results?.term ?? term} onOpen={openOnline} /> : null}
      {packsOpen ? <PacksScreen api={api} projectId={projectId} documentId={documentId ?? currentPaper()} onClose={() => { setPacksOpen(false); void loadOverview(); }} /> : null}
    </div>
  );
}

function Attribution({ work, licence, attribution }: { work?: ReferenceWork; licence?: string; attribution?: string }) {
  const t = useT();
  const l = work?.licence ?? licence;
  const a = work?.attribution ?? attribution;
  return <p className="fo-ref-attr">{a}{l ? t("reference.licence", { l }) : ""}</p>;
}

function Words({ label, words, onLook }: { label: string; words: string[]; onLook: (w: string) => void }) {
  const t = useT();
  if (!words.length) return null;
  return (
    <div className="fo-ref-row" role="group" aria-label={label}>
      <span className="fo-ref-rowlabel">{label}</span>
      {words.map((w) => <button key={w} type="button" className="fo-ref-chip" onClick={() => onLook(w)} aria-label={t("reference.lookItUp", { label, w })}>{w}</button>)}
    </div>
  );
}

function Sense({ s, onLook }: { s: WordSense; onLook: (w: string) => void }) {
  const t = useT();
  return (
    <li>
      <span className="fo-ref-def">{s.definition}</span>{" "}
      {s.category ? <span className="fo-ref-tag">{s.category}</span> : null}{" "}
      {s.labels.map((l) => <span key={l.kind + l.text} className="fo-ref-tag" data-tone={l.kind === "usage" ? "warn" : "info"}>{l.kind === "region" ? t("reference.region", { text: l.text }) : l.kind === "topic" ? t("reference.field", { text: l.text }) : l.text}</span>)}
      {s.examples.map((x) => <q key={x} className="fo-ref-ex">{x}</q>)}
      <Words label={t("reference.synonyms")} words={s.synonyms} onLook={onLook} />
      <Words label={t("reference.similar")} words={s.similar} onLook={onLook} />
      <Words label={t("reference.opposites")} words={s.antonyms} onLook={onLook} />
      <Words label={t("reference.broader")} words={s.broader} onLook={onLook} />
      <Words label={t("reference.narrower")} words={s.narrower} onLook={onLook} />
      <Words label={t("reference.related")} words={s.related} onLook={onLook} />
    </li>
  );
}

function Dictionary({ d, onLook, onKeep }: { d: DictionaryLookup; onLook: (w: string) => void; onKeep?: (() => void) | undefined }) {
  const t = useT();
  return (
    <section className="fo-ref-section" aria-labelledby="fo-ref-dict">
      <h3 id="fo-ref-dict"><BookOpen size={15} aria-hidden="true" /> {" "}{t("reference.dictionaryAndThesaurus", { name: d.work.name, edition: d.work.edition })}</h3>
      {d.spelling ? <p className="fo-muted">{t("reference.spellingAmerican")}{" "}<strong>{d.spelling.us}</strong>{" "}{t("reference.british")}{" "}<strong>{d.spelling.uk}</strong></p> : null}
      {d.entries.length === 0 ? <>
        <p className="fo-muted">{t("reference.theBuiltInDictionaryHas", { query: d.query })}</p>
        {d.did_you_mean.length ? <Words label={t("reference.didYouMean")} words={d.did_you_mean} onLook={onLook} /> : null}
      </> : d.entries.map((e) => (
        <article key={`${e.lemma}-${e.class}`} className="fo-ref-entry" aria-label={`${e.lemma}, ${e.class}`}>
          <h4>{e.lemma} <span className="fo-muted">{e.class}</span></h4>
          {e.form_of ? <p className="fo-muted">{t("reference.isThe", { query: d.query, form_of: e.form_of })}</p> : null}
          {e.inflections.length ? <p className="fo-muted">{e.inflections.map((i) => `${i.label}: ${i.form}`).join(" · ")}</p> : null}
          <ol>{e.senses.map((s) => <Sense key={s.id} s={s} onLook={onLook} />)}</ol>
        </article>
      ))}
      <Attribution work={d.work} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" />{" "}{t("reference.keepAsASource")}</button> : null}
    </section>
  );
}

function PackResult({ r, onKeep }: { r: PackLookup; onKeep?: (() => void) | undefined }) {
  const t = useT();
  return (
    <section className="fo-ref-section" aria-labelledby={`fo-ref-pack-${r.pack.id}`}>
      <h3 id={`fo-ref-pack-${r.pack.id}`}><Package size={15} aria-hidden="true" /> {r.pack.name}</h3>
      {r.entries.length === 0 ? <p className="fo-muted">{t("reference.noEntryFor", { query: r.query })}</p> : r.entries.map((e, i) => (
        <article key={i} className="fo-ref-entry" aria-label={`${e.word}${e.pos ? `, ${e.pos}` : ""}`}>
          <h4>{e.word} {e.pos ? <span className="fo-muted">{e.pos}</span> : null} {e.pronunciations.length ? <span className="fo-muted">{e.pronunciations.join(", ")}</span> : null}</h4>
          <ol>{e.senses.map((s, k) => (
            <li key={k}>
              {s.labels.map((l) => <span key={l} className="fo-ref-tag" data-tone={INFORMAL_LABELS.has(l) ? "warn" : "info"}>{l}</span>)}{" "}
              <span className="fo-ref-def">{s.glosses.join("; ")}</span>
              {s.examples.map((x) => <q key={x} className="fo-ref-ex">{x}</q>)}
            </li>
          ))}</ol>
          {e.etymology ? <p className="fo-muted">{t("reference.etymology", { etymology: e.etymology })}</p> : null}
          {e.forms.length ? <p className="fo-muted">{t("reference.forms", { eFormsJoin: e.forms.join(", ") })}</p> : null}
        </article>
      ))}
      <Attribution licence={r.pack.licence} attribution={r.pack.attribution + (r.pack.data_date ? t("reference.dataOf", { data_date: r.pack.data_date }) : "")} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" />{" "}{t("reference.keepAsASource")}</button> : null}
    </section>
  );
}

/** Words around a full-text match: the matched words (between U+0002 and U+0003) marked. */
export function Snippet({ text }: { text: string }) {
  const parts = text.split(/(\u0002[^\u0003]*\u0003)/u);
  return <>{parts.map((p, i) => p.startsWith("\u0002") ? <mark key={i} className="fo-ref-hit">{p.slice(1, -1)}</mark> : <span key={i}>{p}</span>)}</>;
}

/** A paragraph with its links to other articles of the same file as buttons. */
export function LinkedParagraph({ text, links, onLink }: { text: string; links: ArticleSection["links"]; onLink: (path: string) => void }) {
  const t = useT();
  const chars = Array.from(text);
  const sorted = [...links].sort((a, b) => a.start - b.start);
  const out: React.ReactNode[] = [];
  let at = 0;
  sorted.forEach((l, i) => {
    if (l.start < at || l.end > chars.length || l.end <= l.start) return;
    if (l.start > at) out.push(chars.slice(at, l.start).join(""));
    const words = chars.slice(l.start, l.end).join("");
    out.push(<button key={i} type="button" className="fo-ref-inlink" onClick={() => onLink(l.path)}
      aria-label={t("reference.openThisArticle", { words })}>{words}</button>);
    at = l.end;
  });
  if (at < chars.length) out.push(chars.slice(at).join(""));
  return <p>{out}</p>;
}

function Article({ view, from, onBack, onLink, onKeep, picture }: { view: ArticleView; from: string | null; onBack: () => void;
  onLink: (path: string) => void; onKeep?: (() => void) | undefined;
  picture?: ((path: string) => Promise<import("../../contracts/ArticlePicture").ArticlePicture>) | undefined }) {
  const t = useT();
  return (
    <article className="fo-ref-section fo-ref-article" aria-labelledby="fo-ref-article-title">
      <button type="button" className="fo-secondary" onClick={onBack}><ArrowLeft size={14} aria-hidden="true" /> {from ? t("reference.backTo", { from }) : t("reference.backToResults")}</button>
      <h3 id="fo-ref-article-title"><Library size={15} aria-hidden="true" /> {view.title}</h3>
      {view.redirected_from ? <p className="fo-muted">{t("reference.reachedFrom", { redirected_from: view.redirected_from })}</p> : null}
      <p className="fo-muted">{t("reference.snapshotRevision", { name: view.pack.name, date: view.snapshot_date ?? t("reference.dateNotStated"), revision: view.revision ?? t("reference.notRecordedInFile") })}</p>
      {view.sections.map((s, i) => (
        <div key={i}>
          {s.heading ? <h4>{s.heading}</h4> : null}
          {s.paragraphs.map((p, k) => <div key={k}>
            {picture ? (s.images ?? []).filter((im) => im.before_paragraph === k).map((im, j) => <ArticlePictureView key={j} image={im} load={picture} />) : null}
            <LinkedParagraph text={p} links={(s.links ?? []).filter((l) => l.paragraph === k)} onLink={onLink} />
          </div>)}
          {picture ? (s.images ?? []).filter((im) => im.before_paragraph >= s.paragraphs.length).map((im, j) => <ArticlePictureView key={`e${j}`} image={im} load={picture} />) : null}
        </div>
      ))}
      {view.truncated ? <p className="fo-muted">{t("reference.theArticleIsLongerFolio")}</p> : null}
      {view.url ? <p className="fo-ref-attr">{t("reference.originalAddress")}{" "}<span className="fo-ref-mono">{view.url}</span></p> : null}
      <Attribution licence={view.pack.licence} attribution={view.pack.attribution} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" />{" "}{t("reference.keepAsASource")}</button> : null}
    </article>
  );
}

function Online({ overview, term, onOpen }: { overview: PacksOverview; term: string; onOpen: (service: string, name: string) => void }) {
  const t = useT();
  const strict = overview.strict_isolation;
  return (
    <section className="fo-ref-section" aria-labelledby="fo-ref-online">
      <h3 id="fo-ref-online"><Globe size={15} aria-hidden="true" />{" "}{t("reference.onlineInYourBrowser")}</h3>
      {strict ? <p className="fo-muted" id="fo-ref-strict">{t("reference.strictNetworkIsolationIsOn")}</p> : null}
      <ul className="fo-ref-list">
        {overview.online.map((s) => (
          <li key={s.id}>
            <button type="button" className="fo-secondary" disabled={strict || !term.trim()} aria-describedby={`fo-ref-caution-${s.id}${strict ? " fo-ref-strict" : ""}`}
              onClick={() => onOpen(s.id, s.name)}><ExternalLink size={14} aria-hidden="true" /> {" "}{t("reference.openIn", { term, name: s.name })}</button>
            <p className={s.kind === "slang" ? "fo-ref-caution" : "fo-ref-attr"} id={`fo-ref-caution-${s.id}`}>
              {s.kind === "slang" ? <AlertTriangle size={14} aria-hidden="true" /> : null}<span>{s.caution} {s.how}</span>
            </p>
          </li>
        ))}
      </ul>
    </section>
  );
}

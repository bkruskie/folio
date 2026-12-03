// The Reference panel (ADR-0052): look up a word or topic in Folio's built-in dictionary and
// thesaurus (WordNet 3.1), in installed dictionary packs (such as Wiktionary, with slang and
// regional labels) and encyclopedias (Kiwix ZIM files), all on this computer; or open it online
// (Urban Dictionary, Wiktionary, Wikipedia) in your own browser when you ask. Every entry names
// its source, licence and attribution, and any entry can be kept as a citable source.
import { useCallback, useEffect, useState } from "react";
import { AlertTriangle, ArrowLeft, BookOpen, ExternalLink, Globe, Library, Package, Quote, Search } from "lucide-react";
import type { ArticleSearch } from "../../contracts/ArticleSearch";
import type { ArticleView } from "../../contracts/ArticleView";
import type { CiteEntry } from "../../contracts/CiteEntry";
import type { DictionaryLookup } from "../../contracts/DictionaryLookup";
import type { PackLookup } from "../../contracts/PackLookup";
import type { PacksOverview } from "../../contracts/PacksOverview";
import type { ReferenceWork } from "../../contracts/ReferenceWork";
import type { WordSense } from "../../contracts/WordSense";
import { INFORMAL_LABELS, currentPaper, onLookup, takeLookup, type ReferenceApi } from "../../data/reference.ts";
import { failureText } from "../../data/transport.ts";
import { PacksScreen } from "./PacksScreen.tsx";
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
  problems: string[];
};

export function ReferencePanel({ api, projectId, documentId, initial }: ReferencePanelProps) {
  const [term, setTerm] = useState(initial ?? "");
  const [results, setResults] = useState<Results | null>(null);
  const [overview, setOverview] = useState<PacksOverview | null>(null);
  const [article, setArticle] = useState<ArticleView | null>(null);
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
      const [dictionary, packs, articles] = await Promise.all([
        api.define(q),
        Promise.all(usable.filter((p) => p.kind === "dictionary").map((p) => settle(api.lookupInPack(p.id, q)))),
        Promise.all(usable.filter((p) => p.kind === "encyclopedia").map((p) => settle(api.searchArticles(p.id, q)))),
      ]);
      setResults({ term: q, dictionary, packs: packs.filter((x): x is PackLookup => !!x), articles: articles.filter((x): x is ArticleSearch => !!x), problems });
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  }, [api, documentId, overview]);

  useEffect(() => onLookup((r) => { takeLookup(); void lookUp(r.term); }), [lookUp]);
  useEffect(() => {
    const first = takeLookup()?.term ?? initial;
    if (first) void lookUp(first);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const keep = async (entry: CiteEntry, what: string) => {
    if (!api.keep) return;
    setNotice(`Keeping ${what} as a source…`);
    try {
      await api.keep(entry);
      setNotice(`${what} is now a source in this project, with a copy you can quote from. Check its details under Sources.`);
    } catch (e) { setNotice(null); setProblem(failureText(e)); }
  };
  const openOnline = async (service: string, name: string) => {
    setProblem(null);
    try {
      await api.openOnline(service, results?.term ?? term);
      setNotice(`Opened in your browser (${name}). To cite it, keep the page with Folio Capture, then set its kind to dictionary entry.`);
    } catch (e) { setProblem(failureText(e)); }
  };
  const openArticle = async (packId: string, path: string) => {
    try { setArticle(await api.article(packId, path)); } catch (e) { setProblem(failureText(e)); }
  };
  const canKeep = !!api.keep && !!projectId;

  return (
    <div className="fo-refpanel" aria-label="Reference">
      <form className="fo-ref-search" role="search" onSubmit={(e) => { e.preventDefault(); void lookUp(term); }}>
        <label htmlFor="fo-ref-q" className="fo-label">Look up</label>
        <input id="fo-ref-q" value={term} maxLength={100} placeholder="A word, phrase or topic" onChange={(e) => setTerm(e.target.value)} />
        <button type="submit" className="fo-primary" disabled={!term.trim() || busy} aria-label="Look up"><Search size={14} aria-hidden="true" />Look up</button>
      </form>
      <div className="fo-ref-row">
        <button type="button" className="fo-secondary" onClick={() => setPacksOpen(true)}><Package size={14} aria-hidden="true" /> Packs{overview ? ` (${overview.installed.length})` : ""}</button>
      </div>
      <div aria-live="polite">
        {busy ? <p className="fo-muted">Looking up…</p> : null}
        {notice ? <p className="fo-ref-notice" role="status">{notice}</p> : null}
      </div>
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
      {article ? <Article view={article} onBack={() => setArticle(null)}
          onKeep={canKeep ? () => void keep({ type: "article", pack_id: article.pack.id, path: article.path }, `“${article.title}”`) : undefined} />
        : results ? <>
          <Dictionary d={results.dictionary} onLook={(w) => void lookUp(w)}
            onKeep={canKeep && results.dictionary.entries.length ? () => void keep({ type: "dictionary", word: results.term }, `The WordNet entry for “${results.term}”`) : undefined} />
          {results.packs.map((p) => <PackResult key={p.pack.id} r={p}
            onKeep={canKeep && p.entries.length ? () => void keep({ type: "pack_entry", pack_id: p.pack.id, word: results.term }, `The ${p.pack.name} entry for “${results.term}”`) : undefined} />)}
          {results.articles.map((a) => (
            <section key={a.pack.id} className="fo-ref-section" aria-labelledby={`fo-ref-enc-${a.pack.id}`}>
              <h3 id={`fo-ref-enc-${a.pack.id}`}><Library size={15} aria-hidden="true" /> {a.pack.name}</h3>
              {a.hits.length === 0 ? <p className="fo-muted">No article titles start with “{a.query}”. (Folio searches titles, not full text.)</p> : (
                <ul className="fo-ref-list">
                  {a.hits.map((h) => <li key={h.path}><button type="button" className="fo-link" onClick={() => void openArticle(a.pack.id, h.path)}>{h.title}</button></li>)}
                </ul>
              )}
              {a.more ? <p className="fo-muted">More titles start this way; type more of the title.</p> : null}
              <Attribution licence={a.pack.licence} attribution={a.pack.attribution} />
            </section>
          ))}
          {results.problems.map((p) => <p key={p} className="fo-ref-problem" role="alert">{p}</p>)}
        </> : <p className="fo-muted">Look up a word for its meanings, synonyms and forms, or a topic in an installed encyclopedia. Select a word in your paper and choose Synonyms to replace it.</p>}
      {overview && (results || article) ? <Online overview={overview} term={results?.term ?? term} onOpen={openOnline} /> : null}
      {packsOpen ? <PacksScreen api={api} projectId={projectId} documentId={documentId ?? currentPaper()} onClose={() => { setPacksOpen(false); void loadOverview(); }} /> : null}
    </div>
  );
}

function Attribution({ work, licence, attribution }: { work?: ReferenceWork; licence?: string; attribution?: string }) {
  const l = work?.licence ?? licence;
  const a = work?.attribution ?? attribution;
  return <p className="fo-ref-attr">{a}{l ? ` · Licence: ${l}` : ""}</p>;
}

function Words({ label, words, onLook }: { label: string; words: string[]; onLook: (w: string) => void }) {
  if (!words.length) return null;
  return (
    <div className="fo-ref-row" role="group" aria-label={label}>
      <span className="fo-ref-rowlabel">{label}</span>
      {words.map((w) => <button key={w} type="button" className="fo-ref-chip" onClick={() => onLook(w)} aria-label={`${label}: ${w}. Look it up`}>{w}</button>)}
    </div>
  );
}

function Sense({ s, onLook }: { s: WordSense; onLook: (w: string) => void }) {
  return (
    <li>
      <span className="fo-ref-def">{s.definition}</span>{" "}
      {s.category ? <span className="fo-ref-tag">{s.category}</span> : null}{" "}
      {s.labels.map((l) => <span key={l.kind + l.text} className="fo-ref-tag" data-tone={l.kind === "usage" ? "warn" : "info"}>{l.kind === "region" ? `Region: ${l.text}` : l.kind === "topic" ? `Field: ${l.text}` : l.text}</span>)}
      {s.examples.map((x) => <q key={x} className="fo-ref-ex">{x}</q>)}
      <Words label="Synonyms" words={s.synonyms} onLook={onLook} />
      <Words label="Similar" words={s.similar} onLook={onLook} />
      <Words label="Opposites" words={s.antonyms} onLook={onLook} />
      <Words label="Broader" words={s.broader} onLook={onLook} />
      <Words label="Narrower" words={s.narrower} onLook={onLook} />
      <Words label="Related" words={s.related} onLook={onLook} />
    </li>
  );
}

function Dictionary({ d, onLook, onKeep }: { d: DictionaryLookup; onLook: (w: string) => void; onKeep?: (() => void) | undefined }) {
  return (
    <section className="fo-ref-section" aria-labelledby="fo-ref-dict">
      <h3 id="fo-ref-dict"><BookOpen size={15} aria-hidden="true" /> Dictionary and thesaurus · {d.work.name} {d.work.edition}</h3>
      {d.spelling ? <p className="fo-muted">Spelling: American <strong>{d.spelling.us}</strong> · British <strong>{d.spelling.uk}</strong></p> : null}
      {d.entries.length === 0 ? <>
        <p className="fo-muted">The built-in dictionary has no entry for “{d.query}”. It may be recent, slang or a name: try an installed pack or an online dictionary below.</p>
        {d.did_you_mean.length ? <Words label="Did you mean" words={d.did_you_mean} onLook={onLook} /> : null}
      </> : d.entries.map((e) => (
        <article key={`${e.lemma}-${e.class}`} className="fo-ref-entry" aria-label={`${e.lemma}, ${e.class}`}>
          <h4>{e.lemma} <span className="fo-muted">{e.class}</span></h4>
          {e.form_of ? <p className="fo-muted">“{d.query}” is the {e.form_of}.</p> : null}
          {e.inflections.length ? <p className="fo-muted">{e.inflections.map((i) => `${i.label}: ${i.form}`).join(" · ")}</p> : null}
          <ol>{e.senses.map((s) => <Sense key={s.id} s={s} onLook={onLook} />)}</ol>
        </article>
      ))}
      <Attribution work={d.work} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" /> Keep as a source</button> : null}
    </section>
  );
}

function PackResult({ r, onKeep }: { r: PackLookup; onKeep?: (() => void) | undefined }) {
  return (
    <section className="fo-ref-section" aria-labelledby={`fo-ref-pack-${r.pack.id}`}>
      <h3 id={`fo-ref-pack-${r.pack.id}`}><Package size={15} aria-hidden="true" /> {r.pack.name}</h3>
      {r.entries.length === 0 ? <p className="fo-muted">No entry for “{r.query}”.</p> : r.entries.map((e, i) => (
        <article key={i} className="fo-ref-entry" aria-label={`${e.word}${e.pos ? `, ${e.pos}` : ""}`}>
          <h4>{e.word} {e.pos ? <span className="fo-muted">{e.pos}</span> : null} {e.pronunciations.length ? <span className="fo-muted">{e.pronunciations.join(", ")}</span> : null}</h4>
          <ol>{e.senses.map((s, k) => (
            <li key={k}>
              {s.labels.map((l) => <span key={l} className="fo-ref-tag" data-tone={INFORMAL_LABELS.has(l) ? "warn" : "info"}>{l}</span>)}{" "}
              <span className="fo-ref-def">{s.glosses.join("; ")}</span>
              {s.examples.map((x) => <q key={x} className="fo-ref-ex">{x}</q>)}
            </li>
          ))}</ol>
          {e.etymology ? <p className="fo-muted">Etymology: {e.etymology}</p> : null}
          {e.forms.length ? <p className="fo-muted">Forms: {e.forms.join(", ")}</p> : null}
        </article>
      ))}
      <Attribution licence={r.pack.licence} attribution={`${r.pack.attribution}${r.pack.data_date ? ` · data of ${r.pack.data_date}` : ""}`} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" /> Keep as a source</button> : null}
    </section>
  );
}

function Article({ view, onBack, onKeep }: { view: ArticleView; onBack: () => void; onKeep?: (() => void) | undefined }) {
  return (
    <article className="fo-ref-section fo-ref-article" aria-labelledby="fo-ref-article-title">
      <button type="button" className="fo-secondary" onClick={onBack}><ArrowLeft size={14} aria-hidden="true" /> Back to results</button>
      <h3 id="fo-ref-article-title"><Library size={15} aria-hidden="true" /> {view.title}</h3>
      {view.redirected_from ? <p className="fo-muted">Reached from “{view.redirected_from}”.</p> : null}
      <p className="fo-muted">{view.pack.name} · snapshot {view.snapshot_date ?? "date not stated"} · revision {view.revision ?? "not recorded in the file"}</p>
      {view.sections.map((s, i) => (
        <div key={i}>
          {s.heading ? <h4>{s.heading}</h4> : null}
          {s.paragraphs.map((p, k) => <p key={k}>{p}</p>)}
        </div>
      ))}
      {view.truncated ? <p className="fo-muted">The article is longer; Folio shows its first part.</p> : null}
      {view.url ? <p className="fo-ref-attr">Original address: <span className="fo-ref-mono">{view.url}</span></p> : null}
      <Attribution licence={view.pack.licence} attribution={view.pack.attribution} />
      {onKeep ? <button type="button" className="fo-secondary" onClick={onKeep}><Quote size={14} aria-hidden="true" /> Keep as a source</button> : null}
    </article>
  );
}

function Online({ overview, term, onOpen }: { overview: PacksOverview; term: string; onOpen: (service: string, name: string) => void }) {
  const strict = overview.strict_isolation;
  return (
    <section className="fo-ref-section" aria-labelledby="fo-ref-online">
      <h3 id="fo-ref-online"><Globe size={15} aria-hidden="true" /> Online, in your browser</h3>
      {strict ? <p className="fo-muted" id="fo-ref-strict">Strict network isolation is on, so Folio opens nothing online. Turn it off in the Offline menu if you want to.</p> : null}
      <ul className="fo-ref-list">
        {overview.online.map((s) => (
          <li key={s.id}>
            <button type="button" className="fo-secondary" disabled={strict || !term.trim()} aria-describedby={`fo-ref-caution-${s.id}${strict ? " fo-ref-strict" : ""}`}
              onClick={() => onOpen(s.id, s.name)}><ExternalLink size={14} aria-hidden="true" /> Open “{term}” in {s.name}</button>
            <p className={s.kind === "slang" ? "fo-ref-caution" : "fo-ref-attr"} id={`fo-ref-caution-${s.id}`}>
              {s.kind === "slang" ? <AlertTriangle size={14} aria-hidden="true" /> : null}<span>{s.caution} {s.how}</span>
            </p>
          </li>
        ))}
      </ul>
    </section>
  );
}

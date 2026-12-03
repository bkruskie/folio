// Search across projects from the library (ADR-0064): only the projects the student included
// are searched, each read in place (nothing is copied between projects). Opening a result opens
// its project.
import { useCallback, useEffect, useId, useState } from "react";
import { Search } from "lucide-react";
import type { LibrarySearch as Results } from "../../contracts/LibrarySearch";
import type { ProjectSummary } from "../../contracts/ProjectSummary";
import type { SearchApi } from "../../data/search.ts";
import { failureText } from "../../data/transport.ts";
import { announce } from "../../components/guide.tsx";
import { kindLabel, Snippet } from "./SearchPanel.tsx";
import { useT } from "../../i18n/index.ts";
import "./search.css";

export function LibrarySearch({ api, projects, onOpenProject }: {
  api: SearchApi; projects: ProjectSummary[]; onOpenProject: (id: string) => void;
}) {
  const t = useT();
  const [text, setText] = useState("");
  const [shared, setShared] = useState<string[]>([]);
  const [results, setResults] = useState<Results | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const hintId = useId();
  const loadShared = useCallback(() => { api.shared().then(setShared, () => setShared([])); }, [api]);
  useEffect(loadShared, [loadShared]);
  useEffect(() => {
    if (!text.trim()) { setResults(null); return; }
    let live = true;
    const timer = setTimeout(() => {
      api.library(text).then((r) => {
        if (!live) return;
        setResults(r); setProblem(null);
        announce(r.projects.length === 0 ? t("search.lib.noneMatch") : t("search.lib.projectsMatch", { count: r.projects.length }));
      }, (e) => { if (live) setProblem(failureText(e)); });
    }, 200);
    return () => { live = false; clearTimeout(timer); };
  }, [api, text, shared]);
  const toggle = async (id: string, on: boolean) => {
    try { await api.share(id, on); loadShared(); } catch (e) { setProblem(failureText(e)); }
  };
  const active = projects.filter((p) => p.status === "active");
  return (
    <section className="fo-libsearch" aria-labelledby="fo-libsearch-title">
      <h2 id="fo-libsearch-title" className="fo-label">{t("search.lib.title")}</h2>
      <div className="fo-find-box">
        <Search size={14} aria-hidden="true" focusable="false" />
        <input type="search" aria-label={t("search.lib.boxLabel")} aria-describedby={hintId} value={text}
          onChange={(e) => setText(e.target.value)} placeholder={t("search.lib.placeholder")} />
      </div>
      <p id={hintId} className="fo-muted">{shared.length === 0 ? t("search.lib.noneIncluded") : t("search.lib.searchesIncluded", { count: shared.length })}</p>
      {problem ? <p className="fo-ref-problem" role="alert">{problem}</p> : null}
      {results ? (
        <ul className="fo-find-list" aria-label={t("search.lib.matches")}>
          {results.projects.map((p) => (
            <li key={p.project_id} className="fo-libsearch-project">
              <button type="button" className="fo-find-hit" onClick={() => onOpenProject(p.project_id)}>
                <span className="fo-find-hit-title">{p.project_name}</span>
                <span className="fo-muted">{p.name_matched ? t("search.lib.titleMatches") : ""}{t("search.lib.matchesInside", { count: p.total })}</span>
                {p.hits.slice(0, 3).map((h, i) => (
                  <span key={i} className="fo-find-snippet"><span className="fo-muted">{t("search.lib.kindPrefix", { kind: kindLabel(h.kind) })}</span><Snippet text={h.snippet} /></span>
                ))}
                {p.problem ? <span className="fo-muted">{p.problem}</span> : null}
              </button>
            </li>
          ))}
          {results.not_shared > 0 ? <li className="fo-muted">{t("search.lib.notIncluded", { count: results.not_shared })}</li> : null}
        </ul>
      ) : null}
      <details className="fo-libsearch-which">
        <summary>{t("search.lib.which")}</summary>
        <ul className="fo-libsearch-choices">
          {active.map((p) => (
            <li key={p.id}>
              <label className="fo-field fo-field-inline">
                <input type="checkbox" checked={shared.includes(p.id)} onChange={(e) => void toggle(p.id, e.target.checked)} />
                <span>{p.name}</span>
              </label>
            </li>
          ))}
        </ul>
      </details>
    </section>
  );
}

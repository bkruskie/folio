// The writing summary in Project insights: what Folio's checker found in each saved version of a
// paper and what stopped being flagged, by kind, with the suggestions the student applied. A
// learning record of how the writing changed — never a grade, a score or a percentage.
import { useCallback, useEffect, useState } from "react";
import type { WritingCategory } from "../../contracts/WritingCategory";
import type { WritingCategoryCount } from "../../contracts/WritingCategoryCount";
import type { WritingSummary } from "../../contracts/WritingSummary";
import { CATEGORY_WORDS, type WritingApi } from "../../data/writing.ts";
import { t, useT } from "../../i18n/index.ts";
import "./writing.css";

const ORDER: WritingCategory[] = ["spelling", "grammar", "punctuation", "evidence", "style", "consistency", "readability"];
const n = (list: WritingCategoryCount[], c: WritingCategory) => list.find((x) => x.category === c)?.count ?? 0;
const total = (list: WritingCategoryCount[]) => list.reduce((a, x) => a + x.count, 0);
const when = (ms: number) => new Date(ms).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

export function WritingSummaryView({ api, onProblem }: { api: WritingApi; onProblem: (e: unknown) => void }) {
  const t = useT();
  const [s, setS] = useState<WritingSummary | null>(null);
  const load = useCallback(async () => {
    try { setS(await api.summary()); } catch (e) { onProblem(e); }
  }, [api, onProblem]);
  useEffect(() => { void load(); }, [load]);
  if (!s) return <p className="fo-muted">{t("writing.readingTheRecord")}</p>;
  const found = ORDER.map((c) => ({ c, found: s.points.reduce((a, p) => a + n(p.new_found, c), 0), gone: s.points.reduce((a, p) => a + n(p.no_longer_flagged, c), 0), applied: n(s.applied, c) }))
    .filter((r) => r.found || r.gone || r.applied);
  const most = Math.max(1, ...found.map((r) => r.found));
  return (
    <div className="fo-ws">
      <p className="fo-muted">
        {t("writing.whatFolioSWritingCheck")}
      </p>
      {!s.points.length ? <p className="fo-muted">{t("writing.nothingRecordedYetFolioRecords")}</p> : (
        <>
          <table aria-label={t("writing.issuesByKind")}>
            <thead><tr><th scope="col">{t("writing.kind")}</th><th scope="col">{t("writing.found")}</th><th scope="col">{t("writing.noLongerFlagged")}</th><th scope="col">{t("writing.fixedWithASuggestionYou")}</th></tr></thead>
            <tbody>
              {found.map((r) => (
                <tr key={r.c}>
                  <th scope="row">{CATEGORY_WORDS[r.c]}</th>
                  <td><span className="fo-ws-bar" style={{ width: `${Math.round((r.found / most) * 80)}px` }} aria-hidden="true" />{r.found}</td>
                  <td>{r.gone}</td>
                  <td>{r.applied}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="fo-muted">{t("writing.noLongerFlaggedCountsIssues")}</p>
          <div className="fo-label">{t("writing.overTime")}</div>
          <table aria-label={t("writing.recordedChecks")}>
            <thead><tr><th scope="col">{t("writing.when")}</th><th scope="col">{t("writing.paper")}</th><th scope="col">{t("writing.words")}</th><th scope="col">{t("writing.open")}</th><th scope="col">{t("writing.new")}</th><th scope="col">{t("writing.gone")}</th></tr></thead>
            <tbody>
              {[...s.points].reverse().slice(0, 50).map((p) => (
                <tr key={`${p.document_id}:${p.revision}`}>
                  <td>{when(p.at)}</td><td>{p.document_name} (v{p.revision})</td><td>{p.words}</td>
                  <td>{total(p.open)}</td><td>{total(p.new_found)}</td><td>{total(p.no_longer_flagged)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </>
      )}
      {s.applied_rules.length ? (
        <>
          <div className="fo-label">{t("writing.suggestionsYouAppliedByRule")}</div>
          <ul>{s.applied_rules.map((r) => <li key={r.rule}>{r.rule.replace(/^harper:/, "").replace(/_/g, " ")}: {r.count}</li>)}</ul>
        </>
      ) : null}
      <p className="fo-muted">
        {t("writing.ignoredOnceWordsAddedTo", { ignored: s.ignored, words_added: s.words_added })}{" "}{s.rules_off.length ? s.rules_off.map((r) => r.rule).join(", ") : t("writing.none")}.
      </p>
    </div>
  );
}

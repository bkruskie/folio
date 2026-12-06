// The writing check beside the paper: issues found by Folio's deterministic checker (on this
// computer, no AI), each explained in plain words with why it matters in academic writing. Fixes
// are never automatic: the student applies a suggestion with a click (recorded in the passage
// history as a writing-check change), ignores it once, or turns its rule off for this paper.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { CheckCheck, Eye, EyeOff, Settings2 } from "lucide-react";
import type { Editor } from "@tiptap/react";
import type { WritingCategory } from "../../contracts/WritingCategory";
import type { WritingDialect } from "../../contracts/WritingDialect";
import type { WritingIssue } from "../../contracts/WritingIssue";
import type { WritingReport } from "../../contracts/WritingReport";
import type { WritingRuleInfo } from "../../contracts/WritingRuleInfo";
import type { WritingSettingsView } from "../../contracts/WritingSettingsView";
import { CATEGORY_LINE, CATEGORY_WORDS, type WritingApi } from "../../data/writing.ts";
import { failureText } from "../../data/transport.ts";
import { applyAll, applySuggestion, fixGroups, groupKey, issueElement, issueRange, paperSegments, shownText, writingKey, type CheckedState } from "./writingText.ts";
import { ApplyAllDialog } from "./ApplyAllDialog.tsx";
import { t, useT } from "../../i18n/index.ts";
import "./writing.css";

const ORDER: WritingCategory[] = ["spelling", "grammar", "punctuation", "evidence", "style", "consistency", "readability"];

export interface WritingCheck {
  report: WritingReport | null;
  status: "checking" | "ready" | "failed";
  error: string | null;
  active: string | null;
  hidden: boolean;
  setActive: (key: string | null) => void;
  setHidden: (h: boolean) => void;
  recheck: () => void;
}

function publish(editor: Editor, st: CheckedState) {
  if (editor.isDestroyed) return;
  editor.view.dispatch(editor.state.tr.setMeta(writingKey, st).setMeta("addToHistory", false));
}

/** Check the paper as the student writes (after a pause): the fast pass first, then the deeper
 *  grammar pass. Only passages whose text changed are checked again (the core caches the rest). */
export function useWritingCheck(editor: Editor, api: WritingApi | null | undefined, projectId: string, documentId: string,
  onOpenIssue?: (key: string) => void): WritingCheck {
  const [report, setReport] = useState<WritingReport | null>(null);
  const [status, setStatus] = useState<WritingCheck["status"]>("checking");
  const [error, setError] = useState<string | null>(null);
  const [active, setActiveState] = useState<string | null>(null);
  const [hidden, setHiddenState] = useState(false);
  const gen = useRef(0);
  const texts = useRef(new Map<string, string>());
  const view = useRef({ active, hidden, issues: [] as WritingIssue[] });

  const draw = useCallback(() => {
    publish(editor, { issues: view.current.issues, texts: texts.current, active: view.current.active, hidden: view.current.hidden });
  }, [editor]);

  const run = useCallback(async () => {
    if (!api || editor.isDestroyed) return;
    const g = ++gen.current;
    const segments = paperSegments(editor.state.doc);
    const checked = new Map(segments.map((s) => [s.segment_id, s.text]));
    setStatus("checking");
    try {
      for (const deep of [false, true]) {
        const r = await api.check({ document_id: documentId, segments, deep });
        if (g !== gen.current) return;
        texts.current = checked;
        view.current.issues = r.issues;
        setReport(r);
        draw();
      }
      setStatus("ready");
      setError(null);
    } catch (e) {
      if (g === gen.current) { setStatus("failed"); setError(failureText(e)); }
    }
  }, [api, editor, documentId, draw]);

  useEffect(() => {
    if (!api) return;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const changed = () => { if (timer) clearTimeout(timer); timer = setTimeout(() => void run(), 600); };
    editor.on("update", changed);
    void run();
    return () => { editor.off("update", changed); if (timer) clearTimeout(timer); gen.current += 1; };
  }, [api, editor, run]);

  // The writing summary: Folio checks the saved paper now and then (once per saved version).
  useEffect(() => {
    if (!api) return;
    const record = () => { void api.record(projectId, documentId).catch(() => {}); };
    record();
    const tx = setInterval(record, 3 * 60_000);
    return () => { clearInterval(tx); record(); };
  }, [api, projectId, documentId]);

  // Clicking an underline opens its issue.
  useEffect(() => {
    const dom = editor.view.dom as HTMLElement;
    const click = (e: MouseEvent) => {
      const el = (e.target as HTMLElement | null)?.closest?.("[data-wc]");
      const key = el?.getAttribute("data-wc");
      if (key) { view.current.active = key; setActiveState(key); draw(); onOpenIssue?.(key); }
    };
    dom.addEventListener("click", click);
    return () => dom.removeEventListener("click", click);
  }, [editor, draw, onOpenIssue]);

  return {
    report, status, error, active, hidden,
    setActive: (key) => { view.current.active = key; setActiveState(key); draw(); },
    setHidden: (h) => { view.current.hidden = h; setHiddenState(h); draw(); },
    recheck: () => void run(),
  };
}

export function WritingPanel({ editor, api, check, projectId, documentId, segment, onProblem, settingsAsked }: {
  editor: Editor; api: WritingApi; check: WritingCheck; projectId: string; documentId: string; segment: string | null;
  onProblem: (e: unknown) => void;
  /** Changes when the ribbon's Proofing launcher asks for the settings (ADR-0065). */
  settingsAsked?: number | undefined;
}) {
  const t = useT();
  const { report } = check;
  const [filter, setFilter] = useState<WritingCategory | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(!!settingsAsked);
  useEffect(() => { if (settingsAsked) setSettingsOpen(true); }, [settingsAsked]);
  const [notice, setNotice] = useState<string | null>(null);
  const [applyGroup, setApplyGroup] = useState<WritingIssue[] | null>(null);
  const issues = report?.issues ?? [];
  const groups = useMemo(() => fixGroups(issues), [issues]);
  const rules = useMemo(() => new Map((report?.rules ?? []).map((r) => [r.id, r])), [report]);
  const counts = useMemo(() => {
    const m = new Map<WritingCategory, number>();
    for (const i of issues) m.set(i.category, (m.get(i.category) ?? 0) + 1);
    return m;
  }, [issues]);
  // Findings Folio is sure of first; "worth a look" ones (low confidence) after them.
  const shown = issues.filter((i) => !filter || i.category === filter)
    .sort((a, b) => Number(a.confidence === "low") - Number(b.confidence === "low"));
  const maybeCount = issues.filter((i) => i.confidence === "low").length;
  void segment;

  const act = async (f: () => Promise<unknown>, done: string) => {
    try { await f(); setNotice(done); check.recheck(); } catch (e) { onProblem(e); }
  };
  const apply = (i: WritingIssue, text: string) => {
    const st = writingKey.getState(editor.state);
    const tr = st ? applySuggestion(editor.state, st, i, text) : null;
    if (!tr) { setNotice(t("writing.thePassageChangedSinceIt")); check.recheck(); return; }
    editor.view.dispatch(tr);
    editor.commands.focus();
    check.setActive(null);
    setNotice(text ? t("writing.changedToUndoPutsIt", { text }) : t("writing.removedUndoPutsItBack"));
  };
  const applyChosen = (chosen: WritingIssue[]) => {
    setApplyGroup(null);
    const st = writingKey.getState(editor.state);
    const out = st ? applyAll(editor.state, st, chosen) : null;
    if (!out?.tr) { setNotice(t("writing.thePassageChangedSinceIt")); check.recheck(); return; }
    editor.view.dispatch(out.tr);
    editor.commands.focus();
    check.setActive(null);
    setNotice(out.skipped ? t("writing.appliedSomeSkipped", { applied: out.applied, skipped: out.skipped }) : t("writing.appliedAll", { applied: out.applied }));
  };
  const select = (i: WritingIssue) => {
    check.setActive(check.active === i.key ? null : i.key);
    const st = writingKey.getState(editor.state);
    if (!st || !issueRange(editor.state.doc, st, i)) return;
    // The underline itself (drawn again with the active class just now), else its passage.
    issueElement(editor.view, editor.state.doc, i)?.scrollIntoView?.({ block: "center" });
  };

  return (
    <aside className="fo-side fo-wc-panel" aria-label={t("writing.writingCheck")}>
      <div className="fo-wc-head">
        <div className="fo-label">{t("writing.writingCheck")}</div>
        <span className="fo-grow" />
        <button className="fo-quiet" aria-pressed={check.hidden} data-tip={check.hidden ? t("ribbon.writing.showTip") : t("ribbon.writing.hideTip")}
          onClick={() => check.setHidden(!check.hidden)}>
          {check.hidden ? <Eye size={14} aria-hidden="true" /> : <EyeOff size={14} aria-hidden="true" />}{check.hidden ? t("writing.showUnderlines") : t("writing.hideUnderlines")}</button>
        <button className="fo-quiet" aria-expanded={settingsOpen} data-tip={t("ribbon.writing.settingsTip")} onClick={() => setSettingsOpen((o) => !o)}>
          <Settings2 size={14} aria-hidden="true" />{t("writing.settings")}</button>
      </div>
      <p className="fo-muted fo-wc-note" role="status" aria-live="polite">
        {check.status === "failed" ? t("writing.couldNotCheck", { why: check.error ?? t("writing.unknownReason") })
          : check.status === "checking" && !report ? t("writing.checkingOnThisComputer")
          : report ? [t("writing.toLookAt", { count: issues.length }), maybeCount ? t("writing.onlyWorthALook", { count: maybeCount }) : "", report.hidden ? t("writing.hiddenByChoices", { count: report.hidden }) : "", ". ", report.deep ? t("writing.grammarCheckedInDepth") : t("writing.checkingGrammarInDepth")].join("") : ""}
      </p>
      <p className="fo-muted fo-wc-note">{t("ribbon.writing.note")} <InfoTip title={t("ribbon.writing.title")} text={t("ribbon.writing.about")} anchor="writing-check" /></p>
      {notice ? <p className="fo-wc-notice" role="status">{notice} <button className="fo-secondary" onClick={() => setNotice(null)}>{t("writing.close")}</button></p> : null}
      {settingsOpen ? <WritingSettings api={api} projectId={projectId} documentId={documentId} onChanged={check.recheck} onProblem={onProblem} /> : null}
      <div className="fo-wc-filters" role="group" aria-label={t("writing.showIssuesOfOneKind")}>
        <button aria-pressed={filter === null} onClick={() => setFilter(null)}>{t("writing.all", { issuesCount: issues.length })}</button>
        {ORDER.filter((c) => counts.get(c)).map((c) => (
          <button key={c} aria-pressed={filter === c} onClick={() => setFilter(filter === c ? null : c)}>
            <span className={`fo-wc-swatch fo-wc-${c}`} aria-hidden="true">ab</span> {CATEGORY_WORDS[c]} {counts.get(c)}
          </button>
        ))}
      </div>
      {report && !shown.length ? <p className="fo-muted">{issues.length ? t("writing.nothingOfThisKind") : t("writing.nothingFoundTheCheckerCan")}</p> : null}
      <ol className="fo-wc-list">
        {shown.map((i) => {
          const r = rules.get(i.rule);
          const open = check.active === i.key;
          return (
            <li key={i.key} className="fo-wc-item" data-open={open}>
              <button className="fo-wc-summary" aria-expanded={open} onClick={() => select(i)}>
                <span className="fo-wc-cat"><span className={`fo-wc-swatch fo-wc-${i.category}`} aria-hidden="true">ab</span>{CATEGORY_WORDS[i.category]}{i.severity === "info" ? t("writing.information") : ""}{i.confidence === "low" ? <span className="fo-wc-maybe-tag">{" "}{t("writing.worthALook")}</span> : null}</span>
                {i.flagged ? <span className="fo-wc-change"><s className="fo-wc-flagged">{shownText(i.flagged)}</s>
                  {i.suggestions.length ? <> <span aria-hidden="true">→</span><span className="fo-sr-only">{t("ribbon.writing.suggested")}</span> <ins className="fo-wc-fix">{i.suggestions[0] || t("ribbon.writing.remove")}</ins></> : null}</span> : null}
                <span className="fo-wc-msg">{shownText(i.message)}</span>
              </button>
              {!open && i.previews?.[0] ? <span className="fo-wc-preview fo-wc-preview-short">{shownText(i.previews[0])}</span> : null}
              {!open ? (
                <div className="fo-wc-quick">
                  {i.suggestions.length ? <button className="fo-primary" aria-label={i.suggestions[0] ? t("ribbon.writing.applyUse", { word: i.suggestions[0] }) : t("ribbon.writing.applyRemove")} onClick={() => apply(i, i.suggestions[0]!)}>{t("ribbon.writing.apply")}</button> : null}
                  {groups.has(groupKey(i)) ? <button className="fo-secondary" data-tip={t("writing.applyAllTip")} onClick={() => setApplyGroup(groups.get(groupKey(i))!)}>
                    <CheckCheck size={14} aria-hidden="true" />{t("writing.applyAllButton", { count: groups.get(groupKey(i))!.length })}</button> : null}
                  <button aria-label={t("ribbon.writing.ignoreOnce", { word: shownText(i.flagged) })} onClick={() => void act(() => api.ignore(projectId, documentId, i), t("writing.ignoredHereItComesBack"))}>{t("ribbon.writing.ignore")}</button>
                  {r ? <InfoTip title={r.title} text={r.explanation} anchor="writing-check" /> : null}
                </div>
              ) : null}
              {open ? (
                <div className="fo-wc-detail">
                  {i.confidence === "low" ? <p className="fo-muted">{t("writing.folioIsNotSureHere")}</p> : null}
                  {r ? <>
                    <p><strong>{r.title}.</strong> {r.explanation}</p>
                    <p className="fo-wc-why"><strong>{t("writing.whyItMatters")}</strong> {r.why}</p>
                    {r.engine === "harper" ? <p className="fo-muted">{t("writing.ruleFromHarperOpenSource")}</p> : null}
                  </> : null}
                  {i.suggestions.length ? (
                    // At most three fixes, best first; each shows the whole sentence it makes.
                    <ol className="fo-wc-fixes" aria-label={i.suggestions.length > 1 ? t("writing.fixesBestFirst") : t("writing.fix")}>
                      {i.suggestions.map((s, n) => (
                        <li key={n}>
                          <button className={n === 0 ? "fo-primary" : "fo-secondary"} onClick={() => apply(i, s)}
                            aria-describedby={i.previews?.[n] ? `${i.key}-fix-${n}` : undefined}>{s ? t("writing.use", { s }) : t("writing.remove")}</button>
                          {i.previews?.[n] ? <span id={`${i.key}-fix-${n}`} className="fo-wc-preview">{shownText(i.previews[n]!)}</span> : null}
                        </li>
                      ))}
                    </ol>
                  ) : null}
                  <div className="fo-wc-actions">
                    {!i.suggestions.length && i.category === "evidence" ? <span className="fo-muted">{t("writing.useCiteInTheToolbar")}</span> : null}
                    <button onClick={() => void act(() => api.ignore(projectId, documentId, i), t("writing.ignoredHereItComesBack"))}>{t("writing.ignoreOnce")}</button>
                    <button onClick={() => void act(() => api.setRule(projectId, documentId, i.rule, false), t("writing.ruleOff", { rule: r?.title ?? i.rule }))}>{t("writing.turnOffThisRule")}</button>
                    {i.rule === "spelling" ? (
                      <button onClick={() => void act(() => api.addWord(projectId, i.flagged), t("writing.wordAdded", { word: i.flagged }))}>{t("writing.addToDictionary")}</button>
                    ) : null}
                  </div>
                </div>
              ) : null}
            </li>
          );
        })}
      </ol>
      {applyGroup ? <ApplyAllDialog issues={applyGroup} onApply={applyChosen} onCancel={() => setApplyGroup(null)} /> : null}
      <details className="fo-wc-legend">
        <summary>{t("writing.whatTheUnderlinesMean")}</summary>
        <ul>
          {ORDER.map((c) => <li key={c}><span className={`fo-wc-swatch fo-wc-${c}`} aria-hidden="true">ab</span> {CATEGORY_WORDS[c]}: {CATEGORY_LINE[c]}</li>)}
          <li><span className="fo-wc-swatch fo-wc-grammar fo-wc-maybe" aria-hidden="true">ab</span>{" "}{t("writing.aThinLineWorthA")}</li>
        </ul>
        {report ? <p className="fo-muted">{report.engine}.</p> : null}
      </details>
    </aside>
  );
}

const DIALECTS: { value: WritingDialect; label: string }[] = [
  { value: "auto", get label() { return t("writing.followThePaperWhicheverIt"); } },
  { value: "us", get label() { return t("writing.usEnglish"); } },
  { value: "uk", get label() { return t("writing.ukEnglish"); } },
];

function WritingSettings({ api, projectId, documentId, onChanged, onProblem }: {
  api: WritingApi; projectId: string; documentId: string; onChanged: () => void; onProblem: (e: unknown) => void;
}) {
  const t = useT();
  const [s, setS] = useState<WritingSettingsView | null>(null);
  const [rules, setRules] = useState<WritingRuleInfo[]>([]);
  const load = useCallback(async () => {
    try {
      const [st, rs] = await Promise.all([api.settings(documentId), api.rules(documentId)]);
      setS(st);
      setRules(rs);
    } catch (e) { onProblem(e); }
  }, [api, documentId, onProblem]);
  useEffect(() => { void load(); }, [load]);
  const run = async (f: () => Promise<unknown>) => {
    try { await f(); await load(); onChanged(); } catch (e) { onProblem(e); }
  };
  if (!s) return <p className="fo-muted">{t("writing.openingSettings")}</p>;
  const isOn = (r: WritingRuleInfo) => (s.rules_off.includes(r.id) ? false : s.rules_on.includes(r.id) ? true : r.default_on);
  const harperOff = s.rules_off.filter((r) => r.startsWith("harper:"));
  return (
    <div className="fo-wc-settings">
      <label className="fo-label" htmlFor="fo-wc-dialect">{t("writing.paperLanguage")}</label>
      <select id="fo-wc-dialect" value={s.dialect} onChange={(e) => void run(() => api.setDialect(projectId, documentId, e.target.value as WritingDialect))}>
        {DIALECTS.map((d) => <option key={d.value} value={d.value}>{d.label}</option>)}
      </select>
      <p className="fo-muted">{t("writing.englishOnly")}</p>
      <fieldset className="fo-wc-rules">
        <legend className="fo-label">{t("writing.rulesForThisPaper")}</legend>
        {rules.map((r) => (
          <label key={r.id} className="fo-wc-rule">
            <input type="checkbox" checked={isOn(r)} onChange={(e) => void run(() => api.setRule(projectId, documentId, r.id, e.target.checked))} />
            <span>{r.title}<span className="fo-muted"> · {CATEGORY_WORDS[r.category]}{r.default_on ? "" : r.id === "learner_tip" ? t("writing.offUnlessYouTurnIt") : t("writing.offByDefaultForThis")}</span></span>
          </label>
        ))}
        {harperOff.map((id) => (
          <label key={id} className="fo-wc-rule">
            <input type="checkbox" checked={false} onChange={() => void run(() => api.setRule(projectId, documentId, id, true))} />
            <span>{id.slice(7).replace(/([a-z])([A-Z])/g, "$1 $2")}<span className="fo-muted">{" "}{t("writing.harperGrammarRule")}</span></span>
          </label>
        ))}
      </fieldset>
      <div className="fo-label">{t("writing.thisProjectSDictionary")}</div>
      <p className="fo-muted">{t("writing.wordsFromYourSourcesAre", { source_words: s.source_words })}</p>
      {s.words.length ? (
        <ul className="fo-wc-words">
          {s.words.map((w) => <li key={w}>{w} <button className="fo-quiet" aria-label={t("writing.removeFromTheDictionary", { w })} onClick={() => void run(() => api.removeWord(projectId, w))}>{t("writing.remove")}</button></li>)}
        </ul>
      ) : <p className="fo-muted">{t("writing.noWordsAddedYet")}</p>}
    </div>
  );
}

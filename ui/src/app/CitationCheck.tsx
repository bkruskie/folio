// The citation check: each citation's six steps (✓ done, ! needs attention, ○ waiting), what to
// fix and how, the student's own relevance decision, and the reference list in the chosen style.
// Folio's checks fill steps 1–4 and 6; step 5 is the student's alone. An assistant suggestion is
// shown as a suggestion and never completes it.
import { MarkBadges } from "./SourceMarks.tsx";
import { useCallback, useEffect, useState } from "react";
import { InfoTip } from "./chrome/InfoTip.tsx";
import { EmptyState } from "../components/guide.tsx";
import { BookOpenCheck, Check as CheckIcon, Copy, FileOutput, Quote, Save, X } from "lucide-react";
import type { CitationCheck as Check } from "../contracts/CitationCheck";
import type { CitationStyle } from "../contracts/CitationStyle";
import type { DocumentSummary } from "../contracts/DocumentSummary";
import type { CitationUnit } from "../contracts/CitationUnit";
import type { ReferenceEntry } from "../contracts/ReferenceEntry";
import { EXPORT_FORMATS, STEP_MARK, STYLES, type CitationsApi } from "../data/citations.ts";
import { failureText, type ExportFormat } from "../data/transport.ts";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import { citationStyleOf } from "./SourceDetails.tsx";
import "./citations.css";
import { useT } from "../i18n/index.ts";
import { commentPrefs } from "./comments/prefs.ts";

const DOC_STYLE_LABEL: Record<DocumentStyle, string> = { apa7: "APA 7", mla9: "MLA 9", chicago17: "Chicago 17", ieee: "IEEE" };
const styleLabel = (s: DocumentStyle) => DOC_STYLE_LABEL[s] ?? s;

export function StepMarks({ unit }: { unit: CitationUnit }) {
  const t = useT();
  return (
    <ol className="fo-steps" aria-label={t("citecheck.sixSteps")}>
      {unit.steps.map((s) => {
        const m = STEP_MARK[s.status];
        return (
          <li key={s.step} data-tone={m.tone} title={t("citecheck.stepTitle", { step: s.step, name: s.name, word: m.word, detail: s.detail })}>
            <span className="fo-step-mark" aria-hidden="true">{m.mark}</span>
            <span className="fo-sr">{t("citecheck.stepSr", { step: s.step, name: s.name, word: m.word })}</span>
          </li>
        );
      })}
    </ol>
  );
}

function Relevance({ unit, onDecide }: { unit: CitationUnit; onDecide: (supports: boolean, note?: string) => Promise<void> }) {
  const t = useT();
  const [rejecting, setRejecting] = useState(false);
  const [note, setNote] = useState("");
  const suggestion = unit.relevance_suggested && !unit.relevance
    ? (unit.relevance_suggested === "supports" ? t("citecheck.suggestsYes") : t("citecheck.suggestsNo"))
    : null;
  return (
    <div className="fo-relevance">
      {suggestion ? <p className="fo-cc-suggest">{suggestion}</p> : null}
      <span className="fo-muted">{t("citecheck.question")}</span>
      {!rejecting ? (
        <div className="fo-row-actions">
          <button className="fo-primary" onClick={() => void onDecide(true)}><CheckIcon size={14} aria-hidden="true" focusable="false" />{t("citecheck.supports")}</button>
          <button className="fo-secondary" onClick={() => setRejecting(true)}><X size={14} aria-hidden="true" focusable="false" />{t("citecheck.doesNot")}</button>
        </div>
      ) : (
        <form className="fo-row-actions" onSubmit={(e) => { e.preventDefault(); if (note.trim()) void onDecide(false, note.trim()); }}>
          <label className="fo-sr" htmlFor={`why-${unit.claim_id}-${unit.evidence_id}`}>{t("citecheck.whyNot")}</label>
          <input id={`why-${unit.claim_id}-${unit.evidence_id}`} value={note} onChange={(e) => setNote(e.target.value)} placeholder={t("citecheck.whyNotPlaceholder")} maxLength={2000} />
          <button type="submit" className="fo-primary" disabled={!note.trim()}><Save size={14} aria-hidden="true" focusable="false" />{t("citecheck.record")}</button>
          <button type="button" className="fo-quiet" onClick={() => setRejecting(false)}>{t("citecheck.cancel")}</button>
        </form>
      )}
    </div>
  );
}

export function ReferenceList({ refs }: { refs: ReferenceEntry[] }) {
  const t = useT();
  const listed = refs.filter((r) => r.listed);
  if (listed.length === 0) return <p className="fo-muted">{t("citecheck.noSources")}</p>;
  return (
    <ul className="fo-refs">
      {listed.map((r) => (
        <li key={r.source_id}>
          {r.number != null ? `[${r.number}] ` : null}
          {r.runs.map((run, i) => (run.italic ? <em key={i}>{run.text}</em> : <span key={i}>{run.text}</span>))}
          {r.missing.length ? <span className="fo-ref-missing"> {t("citecheck.missing", { fields: r.missing.join(", ") })}</span> : null}
          {r.marks?.length ? <span className="fo-ref-marks"> <MarkBadges marks={r.marks} />
            <span className="fo-muted"> {r.marks.includes("user_generated") ? t("citecheck.ugAdvice") : t("citecheck.contestedAdvice")}</span></span> : null}
        </li>
      ))}
    </ul>
  );
}

export function CitationCheck({ api, projectId, projectName, documentId, onClose, onCite }: {
  api: CitationsApi; projectId: string; projectName: string; documentId?: string; onClose: () => void;
  /** Insert a citation in the paper (the empty state's button). */
  onCite?: (() => void) | undefined;
}) {
  const t = useT();
  const [style, setStyle] = useState<CitationStyle>("apa7");
  const [check, setCheck] = useState<Check | null>(null);
  const [refs, setRefs] = useState<ReferenceEntry[]>([]);
  const [problem, setProblem] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Which paper to export: the one given, else the project's active papers (chosen when several).
  const [papers, setPapers] = useState<DocumentSummary[]>([]);
  const [exported, setExported] = useState<string | null>(null);
  const [paperId, setPaperId] = useState<string | null>(documentId ?? null);
  useEffect(() => {
    if (documentId || !api.papers || !api.exportDocument) return;
    let live = true;
    api.papers().then((all) => {
      if (!live) return;
      const active = all.filter((d) => d.status === "active").sort((a, b) => b.updated_at - a.updated_at);
      setPapers(active);
      setPaperId((cur) => cur && active.some((d) => d.id === cur) ? cur : active[0]?.id ?? null);
    }, () => { if (live) setPapers([]); });
    return () => { live = false; };
  }, [api, documentId]);
  // The file is written after the save dialog closes; say what happened when it has.
  useEffect(() => {
    if (!api.onExported) return;
    const stop = api.onExported((r) => setExported(r.ok
      ? t("citecheck.saved", { name: r.file_name, bytes: r.bytes })
      : t("citecheck.notExported", { summary: r.summary })));
    return () => stop();
  }, [api]);

  // Open in the style the paper is written in (not always APA), and say when the assignment asks
  // for another one: a student who picked the wrong style finds out here, before handing it in.
  const [styles, setStyles] = useState<{ paper: DocumentStyle | null; assignment: DocumentStyle | null } | null>(null);
  useEffect(() => {
    if (!api.styles) return;
    let live = true;
    api.styles(paperId).then((s) => {
      if (!live) return;
      setStyles(s);
      if (s.paper || s.assignment) setStyle(citationStyleOf(s.paper ?? s.assignment));
    }, () => {});
    return () => { live = false; };
  }, [api, paperId]);
  const mismatch = styles?.paper && styles.assignment && styles.paper !== styles.assignment
    ? t("citecheck.mismatch", { assignment: styleLabel(styles.assignment), paper: styleLabel(styles.paper) })
    : null;

  const load = useCallback(async () => {
    try {
      const [c, r] = await Promise.all([api.check(style), api.references(style)]);
      setCheck(c);
      setRefs(r);
      setProblem(null);
    } catch (e) { setProblem(failureText(e)); }
  }, [api, style]);
  useEffect(() => { void load(); }, [load]);

  const decide = async (u: CitationUnit, supports: boolean, note?: string) => {
    if (!u.claim_id || !u.evidence_id) return;
    try {
      await api.decide(projectId, u.claim_id, u.evidence_id, supports ? "supports" : "does_not_support", note);
      await load();
    } catch (e) { setProblem(failureText(e)); }
  };

  const [withComments, setWithComments] = useState(false);
  const doExport = async (f: ExportFormat) => {
    if (!api.exportDocument || !paperId) return;
    // Comments go into DOCX, PDF and HTML only (ADR-0066); Markdown and text stay clean.
    const comments = withComments && (f === "docx" || f === "pdf" || f === "html") ? commentPrefs().colourBy : null;
    try { setExported(null); await api.exportDocument(paperId, f, comments); } catch (e) { setExported(failureText(e)); }
  };

  const copyReport = async () => {
    try {
      const text = await api.report(style, "markdown", projectName);
      await navigator.clipboard?.writeText(text);
      setNotice(t("citecheck.copied"));
    } catch (e) { setNotice(failureText(e)); }
  };

  return (
    <section className="fo-cc" aria-labelledby="fo-cc-title">
      <div className="fo-ins-head">
        <BookOpenCheck size={18} aria-hidden="true" focusable="false" />
        <h2 id="fo-cc-title">{t("citecheck.title")}</h2>
        <InfoTip title={t("citecheck.title")} text={t("citecheck.about")} anchor="citation-check" />
        <label className="fo-muted" htmlFor="fo-cc-style">{t("citecheck.style")}</label>
        <select id="fo-cc-style" value={style} onChange={(e) => setStyle(e.target.value as CitationStyle)}>
          {STYLES.map((s) => <option key={s.id} value={s.id}>{s.label}</option>)}
        </select>
        <button type="button" className="fo-quiet" data-tip={t("citecheck.copyLong")} onClick={() => void copyReport()}><Copy size={14} aria-hidden="true" focusable="false" />{t("citecheck.copy")}</button>
        <span className="fo-grow" />
        <button type="button" className="fo-iconbtn" aria-label={t("citecheck.close")} data-tip={t("citecheck.close")} onClick={onClose}><X size={16} aria-hidden="true" focusable="false" /></button>
      </div>
      <p className="fo-muted" aria-hidden="true">{t("citecheck.legend")}</p>
      {problem ? <p className="fo-banner" role="alert">{problem}</p> : null}
      {mismatch ? <p className="fo-cc-notice" role="status" data-testid="style-mismatch">{mismatch}</p> : null}
      {notice ? <p className="fo-cc-notice" role="status">{notice}</p> : null}
      {check ? (
        <>
          <p className="fo-cc-summary">
            {t("citecheck.summary", { count: check.units.length, checked: check.fully_checked, waiting: check.waiting_for_you })}
          </p>
          {check.findings.length ? (
            <div className="fo-cc-findings">
              <h3>{t("citecheck.toFix")}</h3>
              <ul>
                {check.findings.map((f, i) => (
                  <li key={i} data-tone={f.severity === "problem" ? "danger" : "warn"}>
                    <strong>{f.severity === "problem" ? t("citecheck.problem") : t("citecheck.attention")}:</strong> {f.message} <span className="fo-cc-fix">{t("citecheck.fix", { fix: f.fix })}</span>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
          <h3>{t("citecheck.citations")}</h3>
          {check.units.length === 0 ? <EmptyState icon={Quote} title={t("citecheck.none")} action={onCite ? { label: t("citecheck.cite"), icon: Quote, onClick: onCite } : undefined} /> : null}
          <ul className="fo-cc-units">
            {check.units.map((u, i) => (
              <li key={i} className="fo-cc-unit">
                <div className="fo-cc-unit-head">
                  <span className="fo-cc-claim">{u.claim_text ?? u.evidence_text ?? t("citecheck.inPaper")}</span>
                  {u.in_text ? <span className="fo-cc-intext">{u.in_text}</span> : null}
                </div>
                <StepMarks unit={u} />
                <ul className="fo-cc-details">
                  {u.steps.filter((s) => s.status !== "done").map((s) => (
                    <li key={s.step}><span className="fo-muted">{s.step}. {s.name}:</span> {s.detail}</li>
                  ))}
                </ul>
                {u.claim_id && u.evidence_id && u.steps[4]?.status === "waiting"
                  ? <Relevance unit={u} onDecide={(ok, note) => decide(u, ok, note)} /> : null}
              </li>
            ))}
          </ul>
          <h3>{t("citecheck.references")}</h3>
          <ReferenceList refs={refs} />
          {api.exportDocument && paperId ? (
            <div className="fo-row-actions" role="group" aria-label={t("citecheck.exportGroup")}>
              {papers.length > 1 ? <>
                <label className="fo-muted" htmlFor="fo-cc-paper">{t("citecheck.paper")}</label>
                <select id="fo-cc-paper" value={paperId} onChange={(e) => setPaperId(e.target.value)}>
                  {papers.map((d) => <option key={d.id} value={d.id}>{d.name}</option>)}
                </select>
              </> : null}
              <label className="fo-cc-with-comments" title={t("comments.export.tip")}>
                <input type="checkbox" checked={withComments} onChange={(e) => setWithComments(e.target.checked)} />{t("comments.export.with")}
              </label>
              {EXPORT_FORMATS.map((f) => <button key={f.id} className="fo-secondary" onClick={() => void doExport(f.id)}><FileOutput size={14} aria-hidden="true" focusable="false" />{t("citecheck.export", { format: f.label })}</button>)}
              <span className="fo-cc-exported" role="status">{exported}</span>
            </div>
          ) : api.exportDocument && !documentId && api.papers ? <p className="fo-muted">{t("citecheck.startPaper")}</p> : null}
        </>
      ) : !problem ? <p className="fo-muted">{t("citecheck.checking")}</p> : null}
    </section>
  );
}

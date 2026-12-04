// "Change citation style" (ADR-0067), References › Citations ↘ and every Style ▾ choice (through
// `requestStyleChange()`): before the paper's style changes, every in-text citation and reference
// as it reads now and as it will read, how many places change (each one a button to its place),
// what the new style needs that sources lack, citations typed by hand that are not linked to a
// source (each linked only when the student confirms), and what changes in the layout. Apply or
// Cancel; the change is recorded with the style it replaced and can be switched back.
import { useCallback, useEffect, useState } from "react";
import { ArrowLeftRight, ArrowRight, Link2, MapPin, TriangleAlert, Undo2 } from "lucide-react";
import type { DocumentStyle } from "../../contracts/DocumentStyle";
import type { SourceView } from "../../contracts/SourceView";
import type { StylePreview } from "../../contracts/StylePreview";
import type { TextRun } from "../../contracts/TextRun";
import type { SourceMgrApi } from "../../data/sourcemgr.ts";
import { failureText } from "../../data/transport.ts";
import { announce } from "../../components/guide.tsx";
import { useT } from "../../i18n/index.ts";
import type { PaperChrome } from "../chrome/paperBridge.ts";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { titleOf } from "./words.ts";
import "./sources.css";

export const PAPER_STYLES: DocumentStyle[] = ["apa7", "mla9", "chicago17", "ieee"];

const Runs = ({ runs }: { runs: TextRun[] }) => <>{runs.map((r, i) => (r.italic ? <i key={i}>{r.text}</i> : <span key={i}>{r.text}</span>))}</>;

export function StyleChangeDialog({ api, projectId, paper, initial, sources, onClose, onGoTo }: {
  api: SourceMgrApi; projectId: string; paper: PaperChrome; initial: DocumentStyle; sources: SourceView[];
  onClose: () => void; onGoTo: (segmentId: string | null) => void;
}) {
  const t = useT();
  const from = paper.settings.style;
  const [to, setTo] = useState<DocumentStyle>(initial === from ? (PAPER_STYLES.find((s) => s !== from) ?? "mla9") : initial);
  const [p, setP] = useState<StylePreview | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [all, setAll] = useState(false);
  const [links, setLinks] = useState<Record<number, string>>({});
  const [applied, setApplied] = useState<DocumentStyle | null>(null);
  const [busy, setBusy] = useState(false);
  const load = useCallback(async () => {
    try { setP(await api.stylePreview(paper.documentId, to)); setProblem(null); } catch (e) { setProblem(failureText(e)); }
  }, [api, paper.documentId, to]);
  useEffect(() => { if (!applied) void load(); }, [load, applied]);
  const titleFor = (id: string | null | undefined) => titleOf(sources.find((s) => s.id === id));
  const styleName = (s: DocumentStyle) => t("stylechg.style", { style: s });
  const rewrite = async (run: (revision: number) => Promise<unknown>) => {
    if (paper.rewrite) await paper.rewrite(run); else await run(-1);
  };
  const apply = async () => {
    if (!p) return;
    setBusy(true);
    try {
      await rewrite((rev) => api.changeStyle(projectId, paper.documentId, rev, to, p.changed));
      setApplied(from);
      announce(t("stylechg.changed", { style: styleName(to) }));
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  const back = async () => {
    if (!applied) return;
    setBusy(true);
    try {
      await rewrite((rev) => api.changeStyle(projectId, paper.documentId, rev, applied, 0));
      announce(t("stylechg.changed", { style: styleName(applied) }));
      onClose();
    } catch (e) { setProblem(failureText(e)); } finally { setBusy(false); }
  };
  const link = async (i: number) => {
    const c = p?.typed[i];
    const source = links[i] ?? c?.candidates[0];
    if (!c || !source) return;
    try {
      await rewrite((rev) => api.linkTyped(projectId, paper.documentId, rev, { segment_id: c.segment_id, text: c.text, occurrence: c.occurrence, source_id: source, locator: c.page }));
      announce(t("stylechg.linked", { text: c.text }));
      setLinks({});
      await load();
    } catch (e) { setProblem(failureText(e)); }
  };
  const go = (seg: string | null | undefined) => { onGoTo(seg ?? null); };
  // Esc closes it wherever the focus is (a linked citation's row goes away under the focus).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.defaultPrevented) { e.preventDefault(); onClose(); } };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);
  // The reference heading is the paper's own words; the other changes are said in the interface's language.
  const layoutWord = (key: string, v: string) => (key === "reference_heading" ? `“${v}”` : t("stylechg.layoutCode", { code: v }));

  if (applied) {
    return (
      <div className="fo-dialog-backdrop">
        <div className="fo-dialog" role="dialog" aria-modal="true" aria-labelledby="fo-sc-done">
          <h2 id="fo-sc-done">{t("stylechg.changed", { style: styleName(to) })}</h2>
          <p>{t("stylechg.recorded", { from: styleName(applied) })}</p>
          {problem ? <p role="alert" className="fo-muted">{problem}</p> : null}
          <div className="fo-dialog-actions">
            <button type="button" className="fo-secondary" disabled={busy} onClick={() => void back()}><Undo2 size={14} aria-hidden="true" />{t("stylechg.switchBack", { style: styleName(applied) })}</button>
            <button type="button" className="fo-primary" autoFocus onClick={onClose}>{t("stylechg.done")}</button>
          </div>
        </div>
      </div>
    );
  }
  const shown = p ? (all ? p.citations : p.citations.filter((c) => c.changed)) : [];
  const refs = p ? (all ? p.references : p.references.filter((r) => r.changed)) : [];
  return (
    <div className="fo-dialog-backdrop">
      <div className="fo-dialog fo-sc" role="dialog" aria-modal="true" aria-labelledby="fo-sc-title">
        <div className="fo-sm-head">
          <ArrowLeftRight size={18} aria-hidden="true" />
          <h2 id="fo-sc-title">{t("stylechg.title")}</h2>
          <InfoTip title={t("stylechg.aboutTitle")} text={t("stylechg.about")} anchor="style-change" />
        </div>
        <div className="fo-sc-pick">
          <span>{styleName(from)}</span><ArrowRight size={14} aria-label={t("stylechg.to")} />
          <select aria-label={t("stylechg.newStyle")} value={to} autoFocus onChange={(e) => setTo(e.target.value as DocumentStyle)}>
            {PAPER_STYLES.filter((s) => s !== from).map((s) => <option key={s} value={s}>{styleName(s)}</option>)}
          </select>
          {p ? <strong role="status">{t("stylechg.placesChange", { count: p.changed })}</strong> : null}
        </div>
        {problem ? <p className="fo-sm-problem" role="alert"><TriangleAlert size={14} aria-hidden="true" />{problem}</p> : null}
        {!p ? <p className="fo-muted">{t("srcmgr.loading")}</p> : (
          <div className="fo-sc-body">
            <section aria-labelledby="fo-sc-cites">
              <h3 id="fo-sc-cites">{t("stylechg.inText", { count: p.citations.length })}</h3>
              <label className="fo-check"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />{t("stylechg.showUnchanged")}</label>
              {shown.length ? <ul className="fo-sc-list">
                {shown.map((c, i) => (
                  <li key={c.citation_id ?? i}>
                    <button type="button" className="fo-quiet" onClick={() => go(c.segment_id)} aria-label={t("stylechg.citationAt", { before: c.before, after: c.after, where: c.snippet })}>
                      <MapPin size={13} aria-hidden="true" /><span className="fo-sc-before">{c.before}</span><ArrowRight size={12} aria-hidden="true" /><span className="fo-sc-after">{c.after}</span>
                      <span className="fo-muted fo-sc-snippet">{c.snippet}</span>
                    </button>
                  </li>
                ))}
              </ul> : <p className="fo-muted">{p.citations.length ? t("stylechg.noneChange") : t("stylechg.noCitations")}</p>}
            </section>
            <section aria-labelledby="fo-sc-refs">
              <h3 id="fo-sc-refs">{t("stylechg.referenceList", { count: p.references.length })}</h3>
              {refs.length ? <ul className="fo-sc-refs">
                {refs.map((r) => (
                  <li key={r.source_id}><p className="fo-sc-before"><Runs runs={r.before} /></p><p className="fo-sc-after"><ArrowRight size={12} aria-hidden="true" /> <Runs runs={r.after} /></p></li>
                ))}
              </ul> : <p className="fo-muted">{p.references.length ? t("stylechg.noneChange") : t("stylechg.noCitations")}</p>}
            </section>
            {p.needs.length ? (
              <section aria-labelledby="fo-sc-needs">
                <h3 id="fo-sc-needs">{t("stylechg.needs", { style: styleName(to) })}</h3>
                <ul className="fo-sc-list">
                  {p.needs.map((n, i) => (
                    <li key={i}>{n.kind === "page" ? (
                      <button type="button" className="fo-quiet" onClick={() => go(n.segment_id)}><MapPin size={13} aria-hidden="true" />{t("stylechg.needPage", { title: n.title })}</button>
                    ) : <span><TriangleAlert size={13} aria-hidden="true" /> {t("stylechg.needField", { title: n.title, what: n.what })}</span>}</li>
                  ))}
                </ul>
                <p className="fo-muted">{t("stylechg.neverInvented")}</p>
              </section>
            ) : null}
            {p.typed.length ? (
              <section aria-labelledby="fo-sc-typed">
                <h3 id="fo-sc-typed">{t("stylechg.typed", { count: p.typed.length })}</h3>
                <p className="fo-muted">{t("stylechg.typedIntro")}</p>
                <ul className="fo-sc-typed">
                  {p.typed.map((c, i) => {
                    const choice = links[i] ?? c.candidates[0] ?? "";
                    const others = sources.filter((s) => !c.candidates.includes(s.id));
                    return (
                      <li key={`${c.segment_id}-${c.text}-${c.occurrence}`}>
                        <button type="button" className="fo-quiet" onClick={() => go(c.segment_id)}><MapPin size={13} aria-hidden="true" /><strong>{c.text}</strong> <span className="fo-muted">{c.snippet}</span></button>
                        <span className="fo-sc-linkrow">
                          <select aria-label={t("stylechg.linkTo", { text: c.text })} value={choice} onChange={(e) => setLinks((l) => ({ ...l, [i]: e.target.value }))}>
                            <option value="">{t("stylechg.chooseSource")}</option>
                            {c.candidates.length ? <optgroup label={t("stylechg.matching")}>{c.candidates.map((id) => <option key={id} value={id}>{titleFor(id)}</option>)}</optgroup> : null}
                            <optgroup label={t("stylechg.allSources")}>{others.map((s) => <option key={s.id} value={s.id}>{titleOf(s)}</option>)}</optgroup>
                          </select>
                          <button type="button" className="fo-secondary" disabled={!choice || paper.readOnly} onClick={() => void link(i)}><Link2 size={14} aria-hidden="true" />{t("stylechg.link")}</button>
                        </span>
                        {c.narrative ? <span className="fo-muted">{t("stylechg.narrativeNote")}</span> : null}
                      </li>
                    );
                  })}
                </ul>
              </section>
            ) : null}
            {p.layout.length ? (
              <section aria-labelledby="fo-sc-layout">
                <h3 id="fo-sc-layout">{t("stylechg.layout")}</h3>
                <ul className="fo-sc-list">
                  {p.layout.map((l) => <li key={l.key}>{t("stylechg.layoutChange", { key: l.key, before: layoutWord(l.key, l.before), after: layoutWord(l.key, l.after) })}</li>)}
                </ul>
                {p.notes_on_export ? <p className="fo-muted">{t("stylechg.notesOnExport")}</p> : null}
              </section>
            ) : null}
          </div>
        )}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-secondary" onClick={onClose}>{t("stylechg.cancel")}</button>
          <button type="button" className="fo-primary" disabled={!p || busy || paper.readOnly} onClick={() => void apply()}>{t("stylechg.apply", { style: styleName(to) })}</button>
        </div>
      </div>
    </div>
  );
}

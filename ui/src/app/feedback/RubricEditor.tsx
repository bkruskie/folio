// The rubric (ADR-0070): criteria with levels and points, the instructor's own fields (an overall
// comment, a late penalty, a custom score), templates reused across a class, and links from a
// criterion to where the paper addresses it. A draft comes from the assignment's instructions by a
// plain split the instructor edits. The instructor chooses every level; Folio adds up the points
// chosen and never scores.
import { useEffect, useState } from "react";
import { BookmarkPlus, ClipboardList, FilePlus2, Link2, ListPlus, Plus, Save, Trash2, X } from "lucide-react";
import type { Criterion, FeedbackApi, FieldKind, Rubric, RubricField, Submission, Template } from "../../data/feedback.ts";
import { formatNumber, useT } from "../../i18n/index.ts";
import { EmptyState } from "../../components/guide.tsx";
import { InfoTip } from "../chrome/InfoTip.tsx";
import { usePaperChrome } from "../chrome/paperBridge.ts";
import { selectedRange } from "../paper/review.ts";

const I = { size: 14, "aria-hidden": true, focusable: false } as const;
let seq = 0;
const newId = (p: string) => `${p}${Date.now().toString(36)}${(seq++).toString(36)}`;

export function totalOf(r: Rubric): { chosen: number; possible: number; adjustments: number; total: number; assessed: number } {
  let chosen = 0, possible = 0, adjustments = 0, assessed = 0;
  for (const c of r.criteria) {
    possible += c.levels.reduce((m, l) => Math.max(m, l.points), 0);
    const l = c.levels.find((x) => x.id === c.chosen);
    if (l) { chosen += l.points; assessed += 1; }
  }
  for (const f of r.fields) if (f.counts && f.kind === "number" && typeof f.value === "number") adjustments += f.value;
  return { chosen, possible, adjustments, total: chosen + adjustments, assessed };
}

export function RubricEditor({ api, sub, onSaved, onProblem, onNotice }: {
  api: FeedbackApi; sub: Submission | null;
  onSaved: (s: Submission) => void; onProblem: (e: unknown) => void; onNotice: (s: string) => void;
}) {
  const t = useT();
  const paper = usePaperChrome();
  const [r, setR] = useState<Rubric | null>(sub?.rubric ?? null);
  const [dirty, setDirty] = useState(false);
  const [templates, setTemplates] = useState<Template[]>([]);
  const [naming, setNaming] = useState<string | null>(null);
  const [editLevels, setEditLevels] = useState<string | null>(null);
  useEffect(() => { if (!dirty) setR(sub?.rubric ?? null); }, [sub, dirty]);
  useEffect(() => { api.templates().then(setTemplates, () => {}); }, [api]);
  const change = (next: Rubric) => { setR(next); setDirty(true); };
  const crit = (id: string, f: (c: Criterion) => Criterion) => r && change({ ...r, criteria: r.criteria.map((c) => (c.id === id ? f(c) : c)) });
  const field = (id: string, f: (x: RubricField) => RubricField) => r && change({ ...r, fields: r.fields.map((x) => (x.id === id ? f(x) : x)) });
  const save = async (next: Rubric | null = r) => {
    try {
      const { ensureSubmission } = await import("./session.ts");
      const s = sub ?? await ensureSubmission(api);
      const done = await api.setRubric(s, next);
      setDirty(false);
      onSaved(done);
      onNotice(t("feedback.rubric.saved"));
    } catch (e) { onProblem(e); }
  };
  const draft = async () => {
    try {
      const d = await api.draftRubric();
      // The draft's starting words in the interface language (the instructor edits them all).
      const level: Record<string, string> = { excellent: t("feedback.rubric.level.excellent"), good: t("feedback.rubric.level.good"), developing: t("feedback.rubric.level.developing"), beginning: t("feedback.rubric.level.beginning") };
      change({
        ...d.rubric,
        criteria: d.rubric.criteria.map((c) => ({ ...c, name: c.name === "Criterion 1" ? t("feedback.rubric.newCriterion") : c.name, levels: c.levels.map((l) => ({ ...l, label: level[l.id] ?? l.label })) })),
        fields: d.rubric.fields.map((f) => (f.id === "f_overall" ? { ...f, label: t("feedback.rubric.overall") } : f)),
      });
      onNotice(d.from_instructions ? t("feedback.rubric.drafted", { count: d.rubric.criteria.length }) : t("feedback.rubric.noInstructions"));
    } catch (e) { onProblem(e); }
  };
  const fromTemplate = (id: string) => { const tp = templates.find((x) => x.id === id); if (tp) change(structuredClone(tp.rubric)); };
  const blank = () => change({ title: "", criteria: [{ id: newId("c"), name: t("feedback.rubric.newCriterion"), levels: defaultLevels(t), chosen: null, comment: "", passages: [] }], fields: [] });
  const linkSelection = (c: Criterion) => {
    const ed = paper?.editor;
    if (!ed) return;
    const sel = selectedRange(ed.state.doc, ed.state.selection.from, ed.state.selection.to);
    if (typeof sel === "string") { onNotice(t("feedback.selectFirst")); return; }
    crit(c.id, (x) => ({ ...x, passages: [...(x.passages ?? []), { segment_id: sel.segmentId, quote: sel.quote.slice(0, 200) }] }));
  };

  if (!r) {
    return (
      <EmptyState icon={ClipboardList} title={t("feedback.rubric.none")} action={{ label: t("feedback.rubric.draft"), onClick: () => void draft(), icon: FilePlus2 }}
        secondary={<div className="fo-fb-row">
          <button type="button" className="fo-secondary" onClick={blank}><Plus {...I} />{t("feedback.rubric.blank")}</button>
          {templates.length ? (
            <label className="fo-fb-inline">{t("feedback.rubric.template")}
              <select value="" onChange={(e) => fromTemplate(e.target.value)}>
                <option value="">{t("feedback.rubric.choose")}</option>
                {templates.map((tp) => <option key={tp.id} value={tp.id}>{tp.name}</option>)}
              </select>
            </label>
          ) : null}
        </div>} />
    );
  }
  const total = totalOf(r);
  return (
    <div className="fo-rubric">
      <div className="fo-fb-row">
        <label className="fo-fb-grow">{t("feedback.rubric.title")}
          <input value={r.title} maxLength={200} onChange={(e) => change({ ...r, title: e.target.value })} />
        </label>
        <InfoTip title={t("feedback.rubric.name")} text={t("feedback.rubric.info")} anchor="feedback-rubric" />
      </div>
      <ol className="fo-rubric-list">
        {r.criteria.map((c, ci) => (
          <li key={c.id} className="fo-rubric-crit">
            <fieldset>
              <legend className="fo-sr-only">{t("feedback.rubric.criterionN", { n: ci + 1, name: c.name })}</legend>
              <div className="fo-fb-row">
                <label className="fo-fb-grow">{t("feedback.rubric.criterion")}
                  <input value={c.name} maxLength={200} onChange={(e) => crit(c.id, (x) => ({ ...x, name: e.target.value }))} />
                </label>
                <button type="button" className="fo-iconbtn" aria-label={t("feedback.rubric.removeCriterion", { name: c.name })} data-tip={t("feedback.rubric.removeCriterionTip")}
                  onClick={() => change({ ...r, criteria: r.criteria.filter((x) => x.id !== c.id) })}><Trash2 {...I} /></button>
              </div>
              <div role="radiogroup" aria-label={t("feedback.rubric.levelsOf", { name: c.name })} className="fo-rubric-levels">
                {c.levels.map((l) => (
                  <label key={l.id} className="fo-rubric-level" data-chosen={c.chosen === l.id || undefined}>
                    <input type="radio" name={`lvl-${c.id}`} checked={c.chosen === l.id} onChange={() => crit(c.id, (x) => ({ ...x, chosen: l.id }))} />
                    <span>{l.label}</span><span className="fo-muted">{t("feedback.rubric.points", { points: formatNumber(l.points) })}</span>
                  </label>
                ))}
                {c.chosen ? <button type="button" className="fo-quiet" onClick={() => crit(c.id, (x) => ({ ...x, chosen: null }))}><X {...I} />{t("feedback.rubric.unset")}</button> : null}
                <button type="button" className="fo-quiet" aria-expanded={editLevels === c.id} onClick={() => setEditLevels(editLevels === c.id ? null : c.id)}>{t("feedback.rubric.editLevels")}</button>
              </div>
              {editLevels === c.id ? (
                <div className="fo-rubric-leveledit">
                  {c.levels.map((l) => (
                    <div key={l.id} className="fo-fb-row">
                      <label className="fo-fb-grow">{t("feedback.rubric.levelName")}
                        <input value={l.label} maxLength={200} onChange={(e) => crit(c.id, (x) => ({ ...x, levels: x.levels.map((y) => (y.id === l.id ? { ...y, label: e.target.value } : y)) }))} />
                      </label>
                      <label className="fo-fb-num">{t("feedback.rubric.pointsLabel")}
                        <input type="number" step="0.5" value={l.points} onChange={(e) => crit(c.id, (x) => ({ ...x, levels: x.levels.map((y) => (y.id === l.id ? { ...y, points: Number(e.target.value) || 0 } : y)) }))} />
                      </label>
                      <button type="button" className="fo-iconbtn" aria-label={t("feedback.rubric.removeLevel", { name: l.label })} data-tip={t("feedback.rubric.removeLevel", { name: l.label })}
                        onClick={() => crit(c.id, (x) => ({ ...x, levels: x.levels.filter((y) => y.id !== l.id), chosen: x.chosen === l.id ? null : x.chosen ?? null }))}><Trash2 {...I} /></button>
                    </div>
                  ))}
                  <button type="button" className="fo-secondary" onClick={() => crit(c.id, (x) => ({ ...x, levels: [...x.levels, { id: newId("l"), label: t("feedback.rubric.newLevel"), points: 0 }] }))}><Plus {...I} />{t("feedback.rubric.addLevel")}</button>
                </div>
              ) : null}
              <label>{t("feedback.rubric.comment")}
                <textarea rows={2} maxLength={4000} value={c.comment ?? ""} onChange={(e) => crit(c.id, (x) => ({ ...x, comment: e.target.value }))} />
              </label>
              <div className="fo-rubric-passages">
                {(c.passages ?? []).map((p, i) => (
                  <span key={`${p.segment_id}-${i}`} className="fo-tag fo-rubric-passage">“{p.quote}”
                    <button type="button" className="fo-iconbtn" aria-label={t("feedback.rubric.unlink", { quote: p.quote })} data-tip={t("feedback.rubric.unlinkTip")}
                      onClick={() => crit(c.id, (x) => ({ ...x, passages: (x.passages ?? []).filter((_, k) => k !== i) }))}><X {...I} /></button>
                  </span>
                ))}
                <button type="button" className="fo-secondary" data-tip={t("feedback.rubric.linkTip")} onMouseDown={(e) => e.preventDefault()} onClick={() => linkSelection(c)}><Link2 {...I} />{t("feedback.rubric.link")}</button>
              </div>
            </fieldset>
          </li>
        ))}
      </ol>
      <button type="button" className="fo-secondary" onClick={() => change({ ...r, criteria: [...r.criteria, { id: newId("c"), name: t("feedback.rubric.newCriterion"), levels: defaultLevels(t), chosen: null, comment: "", passages: [] }] })}>
        <ListPlus {...I} />{t("feedback.rubric.addCriterion")}</button>
      <h3 className="fo-fb-h">{t("feedback.rubric.fields")}</h3>
      <ul className="fo-rubric-fields">
        {r.fields.map((f) => (
          <li key={f.id} className="fo-fb-row">
            <label className="fo-fb-grow">{t("feedback.rubric.fieldName")}
              <input value={f.label} maxLength={200} onChange={(e) => field(f.id, (x) => ({ ...x, label: e.target.value }))} />
            </label>
            <label>{t("feedback.rubric.fieldKind")}
              <select value={f.kind} onChange={(e) => field(f.id, (x) => ({ ...x, kind: e.target.value as FieldKind, value: null, counts: false }))}>
                <option value="text">{t("feedback.rubric.kind.text")}</option>
                <option value="number">{t("feedback.rubric.kind.number")}</option>
                <option value="checkbox">{t("feedback.rubric.kind.checkbox")}</option>
              </select>
            </label>
            {f.kind === "text" ? (
              <label className="fo-fb-grow">{t("feedback.rubric.value")}
                <textarea rows={2} maxLength={4000} value={typeof f.value === "string" ? f.value : ""} onChange={(e) => field(f.id, (x) => ({ ...x, value: e.target.value }))} />
              </label>
            ) : f.kind === "number" ? <>
              <label className="fo-fb-num">{t("feedback.rubric.value")}
                <input type="number" step="0.5" value={typeof f.value === "number" ? f.value : ""} onChange={(e) => field(f.id, (x) => ({ ...x, value: e.target.value === "" ? null : Number(e.target.value) }))} />
              </label>
              <label className="fo-fb-check"><input type="checkbox" checked={!!f.counts} onChange={(e) => field(f.id, (x) => ({ ...x, counts: e.target.checked }))} />{t("feedback.rubric.counts")}</label>
            </> : (
              <label className="fo-fb-check"><input type="checkbox" checked={f.value === true} onChange={(e) => field(f.id, (x) => ({ ...x, value: e.target.checked }))} />{t("feedback.rubric.yes")}</label>
            )}
            <button type="button" className="fo-iconbtn" aria-label={t("feedback.rubric.removeField", { name: f.label })} data-tip={t("feedback.rubric.removeField", { name: f.label })}
              onClick={() => change({ ...r, fields: r.fields.filter((x) => x.id !== f.id) })}><Trash2 {...I} /></button>
          </li>
        ))}
      </ul>
      <button type="button" className="fo-secondary" onClick={() => change({ ...r, fields: [...r.fields, { id: newId("f"), label: t("feedback.rubric.newField"), kind: "text", value: null, counts: false }] })}>
        <Plus {...I} />{t("feedback.rubric.addField")}</button>
      <p className="fo-rubric-total" role="status">
        {t("feedback.rubric.total", { chosen: formatNumber(total.chosen), possible: formatNumber(total.possible), adjustments: formatNumber(total.adjustments), total: formatNumber(total.total), assessed: total.assessed, criteria: r.criteria.length })}
      </p>
      <p className="fo-muted">{t("feedback.rubric.neverScores")}</p>
      <div className="fo-fb-row">
        <button type="button" className="fo-primary" disabled={!dirty} onClick={() => void save()}><Save {...I} />{t("feedback.rubric.save")}</button>
        {naming == null ? (
          <button type="button" className="fo-secondary" onClick={() => setNaming(r.title || "")}><BookmarkPlus {...I} />{t("feedback.rubric.saveTemplate")}</button>
        ) : (
          <form className="fo-fb-row" onSubmit={(e) => { e.preventDefault(); const name = naming.trim(); if (!name) return;
            api.saveTemplate(name, r).then((tp) => { setTemplates((l) => [...l.filter((x) => x.id !== tp.id), tp]); setNaming(null); onNotice(t("feedback.rubric.templateSaved", { name })); }, onProblem); }}>
            <label>{t("feedback.rubric.templateName")}<input autoFocus value={naming} maxLength={120} onChange={(e) => setNaming(e.target.value)} /></label>
            <button type="submit" className="fo-secondary" disabled={!naming.trim()}><Save {...I} />{t("feedback.rubric.saveTemplateShort")}</button>
            <button type="button" className="fo-quiet" onClick={() => setNaming(null)}>{t("feedback.cancel")}</button>
          </form>
        )}
        <button type="button" className="fo-quiet" onClick={() => { setR(null); void save(null); }}><Trash2 {...I} />{t("feedback.rubric.clear")}</button>
      </div>
      {templates.length ? (
        <details className="fo-fb-details">
          <summary>{t("feedback.rubric.templates", { count: templates.length })}</summary>
          <ul>
            {templates.map((tp) => (
              <li key={tp.id} className="fo-fb-row">
                <span className="fo-fb-grow">{tp.name}</span>
                <button type="button" className="fo-secondary" onClick={() => fromTemplate(tp.id)}>{t("feedback.rubric.use")}</button>
                <button type="button" className="fo-iconbtn" aria-label={t("feedback.rubric.removeTemplate", { name: tp.name })} data-tip={t("feedback.rubric.removeTemplate", { name: tp.name })}
                  onClick={() => api.removeTemplate(tp.id).then(() => setTemplates((l) => l.filter((x) => x.id !== tp.id)), onProblem)}><Trash2 {...I} /></button>
              </li>
            ))}
          </ul>
        </details>
      ) : null}
    </div>
  );
}

function defaultLevels(t: ReturnType<typeof useT>) {
  return [
    { id: "excellent", label: t("feedback.rubric.level.excellent"), points: 4 },
    { id: "good", label: t("feedback.rubric.level.good"), points: 3 },
    { id: "developing", label: t("feedback.rubric.level.developing"), points: 2 },
    { id: "beginning", label: t("feedback.rubric.level.beginning"), points: 1 },
  ];
}

// Project details: what the assignment asks, written once for the project — instructions,
// research question, discipline, required citation style and formatting notes. Kept in the
// project (and its .folio package), saved through `assignment.set` (audited). Review reads the
// stored instructions by default; new papers start in the required style. Empty stays empty.
import { useEffect, useState } from "react";
import type { AssignmentDetails } from "../contracts/AssignmentDetails";
import type { DocumentStyle } from "../contracts/DocumentStyle";
import type { DocumentsApi } from "../data/documents.ts";
import { failureText } from "../data/transport.ts";
import { STYLE_NAMES } from "./paper/TitlePageDialog.tsx";

/** The details as the student typed them: trimmed; empty kept empty. */
export function cleanDetails(d: AssignmentDetails): AssignmentDetails {
  return {
    instructions: d.instructions.trim(), research_question: d.research_question.trim(),
    discipline: d.discipline.trim(), citation_style: d.citation_style ?? null, formatting: d.formatting.trim(),
  };
}

const EMPTY: AssignmentDetails = { instructions: "", research_question: "", discipline: "", citation_style: null, formatting: "" };

export function ProjectDetailsDialog({ api, projectId, onClose, onProblem }: {
  api: Pick<DocumentsApi, "assignment" | "setAssignment">;
  projectId: string;
  onClose: () => void;
  onProblem?: (e: unknown) => void;
}) {
  const [d, setD] = useState<AssignmentDetails | null>(null);
  const [revision, setRevision] = useState(0);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api.assignment().then((v) => { if (live) { setD(v.details); setRevision(v.revision); } },
      (e) => { if (live) { setD(EMPTY); setError(failureText(e)); onProblem?.(e); } });
    return () => { live = false; };
  }, [api, onProblem]);

  const save = async () => {
    if (!d) return;
    setSaving(true);
    setError(null);
    try {
      await api.setAssignment(projectId, cleanDetails(d), revision);
      onClose();
    } catch (e) { setError(failureText(e)); } finally { setSaving(false); }
  };
  const text = (key: "research_question" | "discipline", label: string) => (
    <label className="fo-field">
      <span>{label}</span>
      <input value={d?.[key] ?? ""} maxLength={1000} onChange={(e) => d && setD({ ...d, [key]: e.target.value })} />
    </label>
  );
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
      <div className="fo-dialog" role="dialog" aria-modal="true" aria-labelledby="fo-details-h">
      <form className="fo-dialog-form" onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <h2 id="fo-details-h">Project details</h2>
        <p className="fo-muted">What your assignment asks, in your words. Review reads these instructions unless you type others for one question; new papers start in the required style. What you leave empty stays empty.</p>
        {!d ? <p className="fo-muted">Loading…</p> : <>
          <label className="fo-field">
            <span>Assignment instructions</span>
            <textarea value={d.instructions} maxLength={8000} rows={5} autoFocus
              onChange={(e) => setD({ ...d, instructions: e.target.value })} />
          </label>
          {text("research_question", "Research question")}
          {text("discipline", "Discipline")}
          <label className="fo-field">
            <span>Required citation style</span>
            <select value={d.citation_style ?? ""} onChange={(e) => setD({ ...d, citation_style: (e.target.value || null) as DocumentStyle | null })}>
              <option value="">Not stated</option>
              {(Object.keys(STYLE_NAMES) as DocumentStyle[]).map((k) => <option key={k} value={k}>{STYLE_NAMES[k]}</option>)}
            </select>
          </label>
          <p className="fo-muted">Papers you already started keep their own style (change it under Title page…).</p>
          <label className="fo-field">
            <span>Formatting requirements</span>
            <textarea value={d.formatting} maxLength={4000} rows={2} placeholder="e.g. 12-point font, double spaced, 1,500–2,000 words"
              onChange={(e) => setD({ ...d, formatting: e.target.value })} />
          </label>
        </>}
        {error ? <p className="fo-muted" role="alert">{error}</p> : null}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-link" onClick={onClose}>Cancel</button>
          <button type="submit" className="fo-primary" disabled={saving || !d}>{saving ? "Saving…" : "Save"}</button>
        </div>
      </form>
      </div>
    </div>
  );
}

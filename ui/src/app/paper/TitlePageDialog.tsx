// Title page and style: the paper's `DocumentSettings`, saved through `document.settings.set`.
// Empty fields stay empty (nothing is filled in for the student); an empty running head is none.
import { useState } from "react";
import type { DocumentSettings } from "../../contracts/DocumentSettings";
import type { DocumentStyle } from "../../contracts/DocumentStyle";
import { t, useT } from "../../i18n/index.ts";

export const STYLE_NAMES: Record<DocumentStyle, string> = {
  apa7: "APA 7", mla9: "MLA 9", chicago17: "Chicago 17 (author-date)", ieee: "IEEE",
};

/** The settings as the student typed them: trimmed, empty kept empty, no running head when blank. */
export function cleanSettings(s: DocumentSettings): DocumentSettings {
  const head = (s.running_head ?? "").trim();
  return {
    style: s.style, title: s.title.trim(), author: s.author.trim(), course: s.course.trim(),
    instructor: s.instructor.trim(), date: s.date.trim(), running_head: head ? head : null,
    // The page setup and styles are kept as they are.
    ...(s.layout ? { layout: s.layout } : {}),
  };
}

export function TitlePageDialog({ settings, onSave, onClose }: {
  settings: DocumentSettings;
  onSave: (s: DocumentSettings) => Promise<void>;
  onClose: () => void;
}) {
  const t = useT();
  const [s, setS] = useState<DocumentSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const field = (key: "title" | "author" | "course" | "instructor" | "date", label: string, hint?: string) => (
    <label className="fo-field">
      <span>{label}</span>
      <input value={s[key]} maxLength={500} onChange={(e) => setS({ ...s, [key]: e.target.value })} />
      {hint ? <span className="fo-muted">{hint}</span> : null}
    </label>
  );
  const save = async () => {
    setSaving(true);
    setError(null);
    try { await onSave(cleanSettings(s)); onClose(); }
    catch (e) { setError(e instanceof Error ? e.message : (e as { summary?: string }).summary ?? t("paper.notSaved")); }
    finally { setSaving(false); }
  };
  return (
    <div className="fo-dialog-backdrop" onKeyDown={(e) => { if (e.key === "Escape") onClose(); }}>
      <div role="dialog" aria-modal="true" aria-labelledby="fo-titlepage-h">
      <form className="fo-dialog"
        onSubmit={(e) => { e.preventDefault(); void save(); }}>
        <h2 id="fo-titlepage-h">{t("paper.titlePageAndStyle")}</h2>
        <p className="fo-muted">{t("paper.whatYouLeaveEmptyStays")}</p>
        <label className="fo-field">
          <span>{t("paper.citationStyle")}</span>
          <select value={s.style} onChange={(e) => setS({ ...s, style: e.target.value as DocumentStyle })} autoFocus>
            {(Object.keys(STYLE_NAMES) as DocumentStyle[]).map((k) => <option key={k} value={k}>{STYLE_NAMES[k]}</option>)}
          </select>
        </label>
        {field("title", t("paper.title"))}
        {field("author", t("paper.author"))}
        {field("course", t("paper.course"))}
        {field("instructor", t("paper.instructor"))}
        {field("date", t("paper.date"), t("paper.asItShouldBePrinted"))}
        <label className="fo-field">
          <span>{t("paper.runningHeadOptional")}</span>
          <input value={s.running_head ?? ""} maxLength={100} onChange={(e) => setS({ ...s, running_head: e.target.value })} />
          <span className="fo-muted">{t("paper.apa7StudentPapersNeed")}</span>
        </label>
        {error ? <p className="fo-muted" role="alert">{error}</p> : null}
        <div className="fo-dialog-actions">
          <button type="button" className="fo-quiet" onClick={onClose}>{t("paper.cancel")}</button>
          <button type="submit" className="fo-primary" disabled={saving}>{saving ? t("paper.saving") : t("paper.save")}</button>
        </div>
      </form>
      </div>
    </div>
  );
}
